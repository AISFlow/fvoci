//! Notion export ZIP converter.
//!
//! Converts a validated [`SafeBundle`] from a Notion export into one or more fvoci
//! containers inside a [`StagedArchive`]:
//!
//! - Markdown page hierarchies become a `ContainerKind::Wiki` with parent/child pages,
//!   ordering (`PAGE_ORDER_FIELD`), internal links rewritten to `reference` nodes, B1
//!   `table` nodes, and bundle-local images/files attached to the wiki.
//! - CSV databases plus their companion Markdown row files become `ContainerKind::Board`
//!   containers with inferred property types (`select`, `multiSelect`, `date`, `checkbox`,
//!   `number`, `url`, `text`), default views, card bodies, and bundle-local assets.
//! - External URLs are never fetched (SSRF blocked); paths outside the bundle are refused.

mod boards;
mod bodies;
mod databases;
mod wiki;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use fvoci_model::{BLOCK_TITLE_MAX_CHARS, PageLimits};

use super::bundle::{BundleEntry, SafeBundle};
use super::markdown_nodes::BodyBudget;
use super::notion_csv::ParsedCsvDatabase;
use super::staged::StagedArchive;
use super::summary::{
    BundleLimits, ImportFormat, ImportSummary, ImportWarningCode, truncate_chars,
};
use crate::error::{AppError, Reason};
use boards::build_board_container;
use databases::{collect_csv_databases, plan_csv_databases};
use wiki::{build_wiki_container, build_wiki_plan};

/// File extensions treated as inline `image` blocks rather than `file` download blocks.
const IMAGE_EXTENSIONS: [&str; 9] = [
    "png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "ico", "avif",
];

/// A discovered CSV database entry and its companion directory prefix.
struct CsvDatabaseSpec<'a> {
    entry: &'a BundleEntry,
    title: String,
    companion_dir: String,
}

/// A Markdown entry mapped to its logical path (after stripping an optional root wrapper).
#[derive(Clone)]
struct LogicalEntry<'a> {
    logical_path: String,
    entry: &'a BundleEntry,
}

/// Shared owned lookup maps passed across `spawn_blocking` for off-runtime Markdown conversion.
struct AssetLookup {
    by_logical: HashMap<String, BundleEntry>,
    md_to_block_id: HashMap<String, String>,
}

/// Pre-parsed Notion CSV databases along with claimed companion Markdown paths and item count.
struct PlannedCsvDatabases<'a> {
    parsed_dbs: Vec<(CsvDatabaseSpec<'a>, ParsedCsvDatabase, Vec<Option<String>>)>,
    card_ids_per_db: Vec<Vec<String>>,
    claimed_mds: HashSet<String>,
    md_to_block_id: HashMap<String, String>,
    planned_items: u64,
}

/// Converts a validated Notion [`SafeBundle`] into a [`StagedArchive`].
///
/// # Errors
///
/// Returns 400 or 413 if the bundle holds no Notion Markdown/CSV files, or if any
/// Markdown/CSV entry violates parsing, depth, or size limits.
pub(crate) async fn convert_notion_bundle(
    bundle: &SafeBundle,
    limits: &BundleLimits,
    page_limits: PageLimits,
) -> Result<StagedArchive, AppError> {
    let (wrapper_title, logical_entries) = strip_single_wrapper(bundle.entries());
    let mut summary = ImportSummary::new(ImportFormat::Notion);

    let csv_specs = collect_csv_databases(&logical_entries, &mut summary);
    let PlannedCsvDatabases {
        parsed_dbs,
        card_ids_per_db,
        claimed_mds,
        mut md_to_block_id,
        planned_items,
    } = plan_csv_databases(csv_specs, &logical_entries, bundle, limits).await?;

    let wiki_mds: Vec<&LogicalEntry<'_>> = logical_entries
        .iter()
        .filter(|item| {
            is_markdown_path(&item.logical_path) && !claimed_mds.contains(&item.logical_path)
        })
        .collect();

    if wiki_mds.is_empty() && parsed_dbs.is_empty() {
        return Err(AppError::bad_request(
            "Notion export contains no Markdown pages or CSV databases",
        ));
    }

    let wiki_plan = build_wiki_plan(
        &wiki_mds,
        &mut md_to_block_id,
        &mut summary,
        planned_items,
        limits.max_entries,
        page_limits,
    )?;

    let lookup = Arc::new(AssetLookup {
        by_logical: logical_entries
            .iter()
            .map(|item| (item.logical_path.clone(), item.entry.clone()))
            .collect(),
        md_to_block_id,
    });
    let mut containers = Vec::new();
    let mut body_budget = BodyBudget::default();
    let mut conversion = Conversion {
        bundle,
        lookup: &lookup,
        limits,
        body_budget: &mut body_budget,
        summary: &mut summary,
    };

    if !wiki_plan.pages.is_empty() {
        let wiki_title = wrapper_title.as_deref().unwrap_or("Notion Import");
        let wiki = build_wiki_container(wiki_title, &wiki_plan, &mut conversion).await?;
        containers.push(wiki);
    }

    for ((spec, parsed, row_mds), card_ids) in parsed_dbs.into_iter().zip(card_ids_per_db) {
        let board =
            build_board_container(&spec, parsed, &row_mds, &card_ids, &mut conversion).await?;
        containers.push(board);
    }

    Ok(StagedArchive {
        containers,
        summary,
    })
}

fn too_many_notion_items(limit: u64) -> AppError {
    AppError::too_large(
        format_args!("Notion export exceeds maximum of {limit} items"),
        limit,
    )
    .with_reason(Reason::ArchiveTooLarge)
}

/// Strips a single redundant top-level directory wrapper if every entry in the bundle
/// resides inside it (e.g. `Export/Home.md`, `Export/Tasks.csv`).
fn strip_single_wrapper(entries: &[BundleEntry]) -> (Option<String>, Vec<LogicalEntry<'_>>) {
    let mut root: Option<&str> = None;
    let mut all_under_one = !entries.is_empty();
    for entry in entries {
        let Some((first, _)) = entry.path.split_once('/') else {
            all_under_one = false;
            break;
        };
        match root {
            None => root = Some(first),
            Some(prev) if prev == first => {}
            Some(_) => {
                all_under_one = false;
                break;
            }
        }
    }
    if all_under_one && let Some(prefix) = root {
        let title = strip_notion_id(prefix);
        let stripped = entries
            .iter()
            .filter_map(|entry| {
                let rest = entry.path.strip_prefix(prefix)?.strip_prefix('/')?;
                Some(LogicalEntry {
                    logical_path: rest.to_owned(),
                    entry,
                })
            })
            .collect();
        return (Some(title), stripped);
    }
    let mapped = entries
        .iter()
        .map(|entry| LogicalEntry {
            logical_path: entry.path.clone(),
            entry,
        })
        .collect();
    (None, mapped)
}

struct PlannedPage<'a> {
    id: String,
    parent_id: String,
    title: String,
    order: String,
    source: Option<&'a LogicalEntry<'a>>,
}

struct WikiPlan<'a> {
    pages: Vec<PlannedPage<'a>>,
}

/// What the bodies of an export's pages are made with: the bundle and the assets in it,
/// the limits, and the budget of bodies and the summary they are counted in.
struct Conversion<'a> {
    bundle: &'a SafeBundle,
    lookup: &'a Arc<AssetLookup>,
    limits: &'a BundleLimits,
    body_budget: &'a mut BodyBudget,
    summary: &'a mut ImportSummary,
}

/// Strips Notion's trailing `" <32 lowercase hex chars>"` export suffix from a name.
pub(crate) fn strip_notion_id(name: &str) -> String {
    let trimmed = name.trim();
    if let Some((head, tail)) = trimmed.rsplit_once(' ')
        && tail.len() == 32
        && tail
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
        && !head.trim().is_empty()
    {
        return head.trim().to_owned();
    }
    if trimmed.is_empty() {
        "Untitled".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn normalize_match_key(text: &str) -> String {
    text.chars()
        .map(|ch| {
            if matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                ' '
            } else {
                ch.to_ascii_lowercase()
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn strip_extension(path: &str) -> &str {
    match path.rsplit_once('.') {
        Some((stem, ext)) if !ext.contains('/') => stem,
        _ => path,
    }
}

fn is_markdown_path(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
}

fn is_csv_path(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("csv"))
}

fn is_image_path(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|ext| {
            IMAGE_EXTENSIONS
                .iter()
                .any(|known| ext.eq_ignore_ascii_case(known))
        })
}

fn truncate_title(raw: &str, summary: &mut ImportSummary) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "Untitled".to_owned();
    }
    if trimmed.chars().count() > BLOCK_TITLE_MAX_CHARS {
        summary.push_warning(
            ImportWarningCode::ContentTruncated,
            truncate_chars(trimmed, 80),
            format!("title truncated to {BLOCK_TITLE_MAX_CHARS} characters"),
        );
        return truncate_chars(trimmed, BLOCK_TITLE_MAX_CHARS);
    }
    trimmed.to_owned()
}
