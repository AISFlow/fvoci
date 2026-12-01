//! A board made from a CSV database of a Notion export: a card for each row, with the
//! body of its Markdown file, and the view that shows them.

use std::collections::HashMap;
use std::sync::Arc;

use fvoci_model::{
    Block, BlockType, Container, ContainerKind, ContainerVisibility, JsonMap, new_id,
    spread_view_orders,
};
use fvoci_model::{CARD_VALUES_FIELD, CONTENT_ORDER_FIELD, PAGE_ORDER_FIELD};
use serde_json::{Value, json};

use super::super::notion_csv::ParsedCsvDatabase;
use super::super::staged::StagedContainer;
use super::bodies::convert_markdown_off_thread;
use super::{Conversion, CsvDatabaseSpec, truncate_title};
use crate::error::AppError;

pub(super) async fn build_board_container(
    spec: &CsvDatabaseSpec<'_>,
    parsed: ParsedCsvDatabase,
    row_mds: &[Option<String>],
    card_ids: &[String],
    conversion: &mut Conversion<'_>,
) -> Result<StagedContainer, AppError> {
    let (bundle, lookup, limits) = (conversion.bundle, conversion.lookup, conversion.limits);
    let board_id = new_id();
    let mut staged_files = Vec::new();
    let mut file_placeholders: HashMap<String, String> = HashMap::new();
    let mut blocks = Vec::with_capacity(1 + parsed.rows.len());

    let view = build_csv_view(
        &board_id,
        parsed.first_select.as_ref(),
        &parsed.all_property_ids,
    );
    blocks.push(view);

    // The cards' places on the board, in the order of the rows.
    let orders = spread_view_orders(card_ids.len());
    for (((row, card_id), matched_md), order) in parsed
        .rows
        .into_iter()
        .zip(card_ids.iter())
        .zip(row_mds.iter())
        .zip(orders)
    {
        let body = if let Some(md_path) = matched_md
            && let Some(entry) = lookup.by_logical.get(md_path.as_str())
        {
            let md_text = bundle.read_text(entry, limits.max_text_entry_bytes).await?;
            let base_dir = md_path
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
                    .push_warning(notice.code, md_path, notice.reason);
            }
            body
        } else {
            None
        };

        let mut fields = JsonMap::new();
        fields.insert(CARD_VALUES_FIELD.to_owned(), Value::Object(row.properties));
        fields.insert(CONTENT_ORDER_FIELD.to_owned(), Value::Array(Vec::new()));
        fields.insert(PAGE_ORDER_FIELD.to_owned(), Value::String(order));
        blocks.push(Block {
            id: card_id.clone(),
            container_id: board_id.clone(),
            block_type: BlockType::Card,
            title: truncate_title(&row.title, conversion.summary),
            fields,
            body,
            ..Block::default()
        });
    }

    let container = Container {
        id: board_id,
        visibility: ContainerVisibility::Private,
        kind: ContainerKind::Board,
        title: truncate_title(&spec.title, conversion.summary),
        card_properties: parsed.card_properties,
        ..Container::default()
    };
    Ok(StagedContainer {
        container,
        blocks,
        files: staged_files,
    })
}

fn build_csv_view(
    board_id: &str,
    first_select: Option<&(String, Vec<String>)>,
    all_property_ids: &[String],
) -> Block {
    let (title, fields) = match first_select {
        Some((group_id, option_ids)) => {
            let shown_props: Vec<&String> = all_property_ids
                .iter()
                .filter(|id| *id != group_id)
                .collect();
            (
                "Board",
                json!({
                    "viewType": "board",
                    "groupBy": group_id,
                    "visibleGroups": option_ids,
                    "hiddenGroups": [],
                    "collapsedGroups": [],
                    "shownProperties": shown_props,
                    "sort": [],
                    "filter": {"operation": "and", "filters": []},
                    "columnWidths": {},
                    "columnCalculations": {},
                    "groupCalculations": {},
                    "defaultTemplateId": "",
                }),
            )
        }
        None => (
            "Table",
            json!({
                "viewType": "table",
                "visibleGroups": [],
                "hiddenGroups": [],
                "collapsedGroups": [],
                "shownProperties": all_property_ids,
                "sort": [],
                "filter": {"operation": "and", "filters": []},
                "columnWidths": {},
                "columnCalculations": {},
                "groupCalculations": {},
                "defaultTemplateId": "",
            }),
        ),
    };
    let fields = match fields {
        Value::Object(map) => map,
        _ => JsonMap::new(),
    };
    Block {
        id: new_id(),
        container_id: board_id.to_owned(),
        block_type: BlockType::View,
        title: title.to_owned(),
        fields,
        ..Block::default()
    }
}
