//! The CSV databases of a Notion export: which file is each, the rows parsed from it,
//! and the Markdown file of each row, matched by its title.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use fvoci_model::new_id;

use super::super::bundle::SafeBundle;
use super::super::notion_csv::{ParsedCsvDatabase, ParsedCsvRow, parse_notion_csv_bounded};
use super::super::summary::{BundleLimits, ImportSummary, ImportWarningCode};
use super::{
    CsvDatabaseSpec, LogicalEntry, PlannedCsvDatabases, is_csv_path, is_markdown_path,
    normalize_match_key, strip_extension, strip_notion_id, too_many_notion_items,
};
use crate::error::AppError;

pub(super) async fn plan_csv_databases<'a>(
    csv_specs: Vec<CsvDatabaseSpec<'a>>,
    logical_entries: &[LogicalEntry<'a>],
    bundle: &SafeBundle,
    limits: &BundleLimits,
) -> Result<PlannedCsvDatabases<'a>, AppError> {
    let mut claimed_mds: HashSet<String> = HashSet::new();
    let mut parsed_dbs = Vec::with_capacity(csv_specs.len());
    let mut md_to_block_id: HashMap<String, String> = HashMap::new();
    let mut card_ids_per_db = Vec::with_capacity(csv_specs.len());
    let mut planned_items: u64 = 0;

    for spec in csv_specs {
        planned_items = planned_items.saturating_add(2);
        if planned_items > limits.max_entries {
            return Err(too_many_notion_items(limits.max_entries));
        }
        let remaining =
            usize::try_from(limits.max_entries.saturating_sub(planned_items)).unwrap_or(usize::MAX);
        let csv_text = bundle
            .read_text(spec.entry, limits.max_text_entry_bytes)
            .await?;
        let limits_copy = *limits;
        let parsed = tokio::task::spawn_blocking(move || {
            parse_notion_csv_bounded(&csv_text, &limits_copy, remaining)
        })
        .await
        .map_err(|error| AppError::internal(format_args!("CSV parse task failed: {error}")))??;

        planned_items =
            planned_items.saturating_add(u64::try_from(parsed.rows.len()).unwrap_or(u64::MAX));
        if planned_items > limits.max_entries {
            return Err(too_many_notion_items(limits.max_entries));
        }

        let row_mds = match_row_markdowns(&spec.companion_dir, &parsed, logical_entries);
        let mut card_ids = Vec::with_capacity(parsed.rows.len());
        for matched_md in &row_mds {
            let card_id = new_id();
            if let Some(md_path) = matched_md {
                claimed_mds.insert(md_path.clone());
                md_to_block_id.insert(md_path.clone(), card_id.clone());
            }
            card_ids.push(card_id);
        }
        card_ids_per_db.push(card_ids);
        parsed_dbs.push((spec, parsed, row_mds));
    }

    Ok(PlannedCsvDatabases {
        parsed_dbs,
        card_ids_per_db,
        claimed_mds,
        md_to_block_id,
        planned_items,
    })
}

/// Collects CSV databases, preferring `<name>_all.csv` when Notion exports both a default
/// view `.csv` and a complete `_all.csv` alongside each other.
pub(super) fn collect_csv_databases<'a>(
    entries: &[LogicalEntry<'a>],
    summary: &mut ImportSummary,
) -> Vec<CsvDatabaseSpec<'a>> {
    let mut by_key: BTreeMap<String, (bool, &LogicalEntry<'a>)> = BTreeMap::new();
    for item in entries {
        if !is_csv_path(&item.logical_path) {
            continue;
        }
        let stem_no_ext = strip_extension(&item.logical_path);
        let (key, is_all) = match stem_no_ext.strip_suffix("_all") {
            Some(base) => (base.to_owned(), true),
            None => (stem_no_ext.to_owned(), false),
        };
        match by_key.get(&key) {
            Some((existing_is_all, existing_item)) => {
                if is_all && !existing_is_all {
                    summary.push_warning(
                        ImportWarningCode::UnsupportedEntrySkipped,
                        &existing_item.logical_path,
                        "skipped partial CSV view in favor of complete `_all.csv`",
                    );
                    by_key.insert(key, (true, item));
                } else {
                    summary.push_warning(
                        ImportWarningCode::UnsupportedEntrySkipped,
                        &item.logical_path,
                        "skipped duplicate CSV export for same database",
                    );
                }
            }
            None => {
                by_key.insert(key, (is_all, item));
            }
        }
    }

    by_key
        .into_iter()
        .map(|(companion_dir, (_, item))| {
            let file_stem = companion_dir.rsplit('/').next().unwrap_or(&companion_dir);
            let title = strip_notion_id(file_stem);
            CsvDatabaseSpec {
                entry: item.entry,
                title,
                companion_dir,
            }
        })
        .collect()
}

/// Matches each CSV row to a companion `.md` file inside `companion_dir/` by cleaned title
/// in amortized O(rows + entries) time.
fn match_row_markdowns(
    companion_dir: &str,
    db: &ParsedCsvDatabase,
    entries: &[LogicalEntry<'_>],
) -> Vec<Option<String>> {
    let prefix = format!("{companion_dir}/");
    let mut candidates: Vec<(String, String, String)> = entries
        .iter()
        .filter_map(|item| {
            let rest = item.logical_path.strip_prefix(&prefix)?;
            if !is_markdown_path(&item.logical_path) || rest.contains('/') {
                return None;
            }
            let stem = strip_extension(rest);
            let clean = strip_notion_id(stem);
            let norm = normalize_match_key(&clean);
            Some((item.logical_path.clone(), clean, norm))
        })
        .collect();
    candidates.sort_by(|a, b| a.0.cmp(&b.0));

    let mut by_clean: HashMap<&str, VecDeque<usize>> = HashMap::with_capacity(candidates.len());
    let mut by_norm: HashMap<&str, VecDeque<usize>> = HashMap::with_capacity(candidates.len());
    for (idx, (_, clean, norm)) in candidates.iter().enumerate() {
        by_clean.entry(clean.as_str()).or_default().push_back(idx);
        if !norm.is_empty() {
            by_norm.entry(norm.as_str()).or_default().push_back(idx);
        }
    }

    let mut used = vec![false; candidates.len()];
    let mut matched = vec![None; db.rows.len()];
    match_exact_titles(
        &db.rows,
        &candidates,
        &mut by_clean,
        &mut used,
        &mut matched,
    );
    match_normalized_titles(&db.rows, &candidates, &mut by_norm, &mut used, &mut matched);
    matched
}

/// Gives each row the file (of `candidates`: its path, cleaned title and normalized
/// title) whose cleaned title is the row's. This goes first, so that a normalized
/// match on an earlier row cannot take the file that is the exact match of a later one.
fn match_exact_titles(
    rows: &[ParsedCsvRow],
    candidates: &[(String, String, String)],
    by_clean: &mut HashMap<&str, VecDeque<usize>>,
    used: &mut [bool],
    matched: &mut [Option<String>],
) {
    for (slot, row) in matched.iter_mut().zip(rows) {
        if let Some(idx) = pop_unused(by_clean, row.title.trim(), used) {
            *slot = Some(candidates[idx].0.clone());
        }
    }
}

/// Gives each row still without a file the one whose title is the row's but for case
/// and punctuation.
fn match_normalized_titles(
    rows: &[ParsedCsvRow],
    candidates: &[(String, String, String)],
    by_norm: &mut HashMap<&str, VecDeque<usize>>,
    used: &mut [bool],
    matched: &mut [Option<String>],
) {
    for (slot, row) in matched.iter_mut().zip(rows) {
        if slot.is_some() {
            continue;
        }
        let row_norm = normalize_match_key(row.title.trim());
        if !row_norm.is_empty()
            && let Some(idx) = pop_unused(by_norm, &row_norm, used)
        {
            *slot = Some(candidates[idx].0.clone());
        }
    }
}

fn pop_unused(
    index: &mut HashMap<&str, VecDeque<usize>>,
    key: &str,
    used: &mut [bool],
) -> Option<usize> {
    let queue = index.get_mut(key)?;
    while let Some(idx) = queue.pop_front() {
        if !used[idx] {
            used[idx] = true;
            return Some(idx);
        }
    }
    None
}
