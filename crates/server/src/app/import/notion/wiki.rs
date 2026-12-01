//! The wiki of a Notion export: the tree of its Markdown pages, with the folder pages
//! it lacks, held to the limits before any body is read, and the pages made from it.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use fvoci_model::{
    Block, BlockError, BlockType, Container, ContainerKind, ContainerVisibility, JsonMap,
    PAGE_ORDER_FIELD, PageLimits, new_id, order_between,
};
use fvoci_store::StoreError;
use serde_json::Value;

use super::super::staged::StagedContainer;
use super::super::summary::{ImportSummary, ImportWarningCode};
use super::bodies::convert_markdown_off_thread;
use super::{
    Conversion, LogicalEntry, PlannedPage, WikiPlan, strip_extension, strip_notion_id,
    too_many_notion_items, truncate_title,
};
use crate::app::pages::refused_without_member;
use crate::error::AppError;

fn check_planned_wiki_pages(
    page_count: usize,
    planned_items: u64,
    max_entries: u64,
    page_limits: PageLimits,
) -> Result<(), AppError> {
    if page_count == 0 {
        return Ok(());
    }
    let total_items = planned_items
        .saturating_add(1)
        .saturating_add(u64::try_from(page_count).unwrap_or(u64::MAX));
    if total_items > max_entries {
        return Err(too_many_notion_items(max_entries));
    }
    if usize::try_from(page_limits.pages).is_ok_and(|most| page_count > most) {
        return Err(refused_without_member(StoreError::InvalidBlock {
            id: String::new(),
            source: BlockError::TooManyPages {
                limit: page_limits.pages,
            },
        }));
    }
    Ok(())
}

/// Builds the Wiki page hierarchy from unclaimed Markdown entries, synthesizing folder
/// pages when a subfolder has no matching `<folder>.md` sibling, and enforcing item and
/// wiki page count limits before any Markdown body is parsed.
pub(super) fn build_wiki_plan<'a>(
    wiki_mds: &[&'a LogicalEntry<'a>],
    md_to_block_id: &mut HashMap<String, String>,
    summary: &mut ImportSummary,
    planned_items: u64,
    max_entries: u64,
    page_limits: PageLimits,
) -> Result<WikiPlan<'a>, AppError> {
    let mut nodes_by_key: BTreeMap<String, (String, Option<&'a LogicalEntry<'a>>)> =
        BTreeMap::new();
    for item in wiki_mds {
        let key = strip_extension(&item.logical_path).to_owned();
        if nodes_by_key.contains_key(&key) {
            summary.push_skipped(
                ImportWarningCode::UnsupportedEntrySkipped,
                &item.logical_path,
                "skipped duplicate Markdown page sharing the same path stem",
            );
            continue;
        }
        check_planned_wiki_pages(
            nodes_by_key.len().saturating_add(1),
            planned_items,
            max_entries,
            page_limits,
        )?;
        let id = new_id();
        md_to_block_id.insert(item.logical_path.clone(), id.clone());
        nodes_by_key.insert(key, (id, Some(*item)));
    }
    // Ensure every ancestor directory has a page node so tree parent_ids always resolve.
    let existing_keys: Vec<String> = nodes_by_key.keys().cloned().collect();
    for key in existing_keys {
        let mut current = key.as_str();
        while let Some((parent, _)) = current.rsplit_once('/') {
            if !nodes_by_key.contains_key(parent) {
                check_planned_wiki_pages(
                    nodes_by_key.len().saturating_add(1),
                    planned_items,
                    max_entries,
                    page_limits,
                )?;
                nodes_by_key.insert(parent.to_owned(), (new_id(), None));
            }
            current = parent;
        }
    }

    let mut children_by_parent: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for key in nodes_by_key.keys() {
        let parent_key = key.rsplit_once('/').map_or("", |(p, _)| p).to_owned();
        children_by_parent
            .entry(parent_key)
            .or_default()
            .push(key.clone());
    }

    let mut pages = Vec::with_capacity(nodes_by_key.len());
    let mut queue = vec![String::new()];
    while let Some(parent_key) = queue.pop() {
        let Some(children) = children_by_parent.get(&parent_key) else {
            continue;
        };
        let parent_id = if parent_key.is_empty() {
            String::new()
        } else {
            nodes_by_key
                .get(&parent_key)
                .map_or_else(String::new, |(id, _)| id.clone())
        };
        let mut last_order: Option<String> = None;
        for child_key in children {
            let (id, source) = &nodes_by_key[child_key];
            let order =
                order_between(last_order.as_deref(), None).unwrap_or_else(|_| "V".to_owned());
            let stem = child_key.rsplit('/').next().unwrap_or(child_key);
            let title = strip_notion_id(stem);
            pages.push(PlannedPage {
                id: id.clone(),
                parent_id: parent_id.clone(),
                title,
                order: order.clone(),
                source: *source,
            });
            last_order = Some(order);
            queue.push(child_key.clone());
        }
    }
    Ok(WikiPlan { pages })
}

pub(super) async fn build_wiki_container(
    wiki_title: &str,
    plan: &WikiPlan<'_>,
    conversion: &mut Conversion<'_>,
) -> Result<StagedContainer, AppError> {
    let (bundle, lookup, limits) = (conversion.bundle, conversion.lookup, conversion.limits);
    let wiki_id = new_id();
    let mut staged_files = Vec::new();
    let mut file_placeholders: HashMap<String, String> = HashMap::new();
    let mut blocks = Vec::with_capacity(plan.pages.len());

    for page in &plan.pages {
        let body = if let Some(source) = page.source {
            let md_text = bundle
                .read_text(source.entry, limits.max_text_entry_bytes)
                .await?;
            let base_dir = source
                .logical_path
                .rsplit_once('/')
                .map_or("", |(dir, _)| dir)
                .to_owned();
            let (body, notices, next_placeholders, next_files) = convert_markdown_off_thread(
                md_text,
                base_dir,
                limits.max_markdown_depth,
                Arc::clone(lookup),
                file_placeholders,
                staged_files,
            )
            .await?;
            conversion.body_budget.charge(body.as_ref())?;
            file_placeholders = next_placeholders;
            staged_files = next_files;
            for notice in notices {
                conversion
                    .summary
                    .push_warning(notice.code, &source.logical_path, notice.reason);
            }
            body
        } else {
            None
        };

        let mut fields = JsonMap::new();
        fields.insert(
            PAGE_ORDER_FIELD.to_owned(),
            Value::String(page.order.clone()),
        );
        blocks.push(Block {
            id: page.id.clone(),
            container_id: wiki_id.clone(),
            parent_id: page.parent_id.clone(),
            block_type: BlockType::Page,
            title: truncate_title(&page.title, conversion.summary),
            fields,
            body,
            ..Block::default()
        });
    }

    let container = Container {
        id: wiki_id,
        visibility: ContainerVisibility::Private,
        kind: ContainerKind::Wiki,
        title: truncate_title(wiki_title, conversion.summary),
        ..Container::default()
    };
    Ok(StagedContainer {
        container,
        blocks,
        files: staged_files,
    })
}
