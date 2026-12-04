//! What the columns of a sheet are inferred as, its preview, and its rows made into
//! the rows of cards as the reader mapped its columns.

use std::collections::HashSet;

use fvoci_model::{
    Body, BodyChange, CardPropertyDefinition, ColumnMapping, ColumnTarget, ImportColumn, ImportRow,
    InferredColumn, PropertyType, SPREADSHEET_INFERENCE_ROWS, SPREADSHEET_MAX_CARD_BYTES,
    SPREADSHEET_PREVIEW_ROWS, SpreadsheetCards, SpreadsheetPreview, SpreadsheetWarningCode,
    SpreadsheetWarnings, choose_title_column, infer_column, is_importable_type, json_bytes,
};

use super::read::{Grid, MAX_HEADER_CHARS, too_large};
use crate::app::body_of_markdown;
use crate::error::AppError;

/// What each column of `grid` is inferred as: the cards' titles, or a new property of
/// the type its first rows' values fit.
pub(super) fn infer_columns(grid: &Grid) -> Vec<InferredColumn> {
    let sampled = &grid.rows[..grid.rows.len().min(SPREADSHEET_INFERENCE_ROWS)];
    let values: Vec<Vec<&str>> = (0..grid.headers.len())
        .map(|index| {
            sampled
                .iter()
                .map(|row| row.cell(index).trim())
                .filter(|value| !value.is_empty())
                .collect()
        })
        .collect();
    let title = choose_title_column(&grid.headers, &values);
    grid.headers
        .iter()
        .zip(&values)
        .enumerate()
        .map(|(index, (header, values))| {
            let column = u32::try_from(index).unwrap_or(u32::MAX);
            if Some(index) == title {
                return InferredColumn {
                    index: column,
                    header: header.clone(),
                    target: ColumnTarget::Title,
                    property_type: PropertyType::Text,
                    options: Vec::new(),
                };
            }
            // Nothing in any row read, past the rows sampled too: no property is made of it.
            if values.is_empty()
                && grid
                    .rows
                    .iter()
                    .all(|row| row.cell(index).trim().is_empty())
            {
                return InferredColumn {
                    index: column,
                    header: header.clone(),
                    target: ColumnTarget::Skip,
                    property_type: PropertyType::Text,
                    options: Vec::new(),
                };
            }
            let kind = infer_column(header, values);
            InferredColumn {
                index: column,
                header: header.clone(),
                target: ColumnTarget::NewProperty,
                property_type: kind.property_type,
                options: kind.options,
            }
        })
        .collect()
}

/// The preview of `grid`, read of the file `file_name`.
pub(super) fn preview_of(grid: Grid, file_name: String) -> SpreadsheetPreview {
    let inferred_columns = infer_columns(&grid);
    let width = grid.headers.len();
    let sample_rows = grid
        .rows
        .iter()
        .take(SPREADSHEET_PREVIEW_ROWS)
        .map(|row| (0..width).map(|index| row.cell(index).to_owned()).collect())
        .collect();
    SpreadsheetPreview {
        file_name,
        format: grid.format,
        encoding: grid.encoding,
        sheets: grid.sheets,
        selected_sheet: grid.selected_sheet,
        headers: grid.headers,
        sample_rows,
        inferred_columns,
        total_rows: u32::try_from(grid.rows.len()).unwrap_or(u32::MAX),
        warnings: grid.warnings.into_list(),
    }
}

/// The rows of cards of a sheet, and what was said of them.
#[derive(Debug)]
pub(super) struct MappedRows {
    pub(super) cards: SpreadsheetCards,
    /// The rows with nothing in the columns mapped, and those with nothing at all.
    pub(super) skipped_empty_rows: u32,
    pub(super) warnings: SpreadsheetWarnings,
}

/// Where the cards go: a new board, or one with these properties.
#[derive(Debug, Clone, Copy)]
pub(super) enum Destination<'a> {
    NewBoard,
    Board(&'a [CardPropertyDefinition]),
}

/// The pointer to the mapping of the `index`th column of the request's options.
fn at_column(index: usize) -> String {
    format!("/columns/{index}")
}

/// What a column is mapped to, checked.
#[derive(Debug, Clone)]
enum Mapped {
    Title,
    Body,
    Property(ImportColumn),
}

/// The columns' mappings as the request names them, or, where it names none, as they
/// are inferred.
fn mappings(grid: &Grid, asked: &[ColumnMapping]) -> Vec<ColumnMapping> {
    if !asked.is_empty() {
        return asked.to_vec();
    }
    infer_columns(grid)
        .into_iter()
        .map(|column| ColumnMapping {
            column: column.index,
            target: column.target,
            property_id: None,
            name: None,
            property_type: Some(column.property_type),
        })
        .collect()
}

/// Checks the mapping of the `index`th column and says what it maps the column to.
fn check_mapping(
    grid: &Grid,
    index: usize,
    mapping: &ColumnMapping,
    destination: Destination<'_>,
) -> Result<Option<Mapped>, AppError> {
    let refuse = |message: &str| Err(AppError::bad_request(message).with_pointer(at_column(index)));
    let column = mapping.column;
    let Some(header) = usize::try_from(column)
        .ok()
        .and_then(|at| grid.headers.get(at))
    else {
        return refuse("the sheet has no such column");
    };
    Ok(Some(match mapping.target {
        ColumnTarget::Skip => return Ok(None),
        ColumnTarget::Title => Mapped::Title,
        ColumnTarget::Body => Mapped::Body,
        ColumnTarget::Property => {
            let Destination::Board(properties) = destination else {
                return refuse("a new board has no properties to map a column to");
            };
            let Some(property_id) = mapping.property_id.as_deref() else {
                return refuse("a column mapped to a property names it by `propertyId`");
            };
            let Some(property) = properties.iter().find(|def| def.id == property_id) else {
                return refuse("the board has no property of that `propertyId`");
            };
            if !is_importable_type(property.property_type) {
                return refuse("a property of that type takes no values from a spreadsheet");
            }
            Mapped::Property(ImportColumn::Existing {
                column,
                property_id: property_id.to_owned(),
            })
        }
        ColumnTarget::NewProperty => {
            let property_type = mapping.property_type.unwrap_or(PropertyType::Text);
            if !is_importable_type(property_type) {
                return refuse("a property of that type takes no values from a spreadsheet");
            }
            let named = mapping.name.as_deref().map_or("", str::trim);
            let name = if named.is_empty() {
                header.as_str()
            } else {
                named
            };
            Mapped::Property(ImportColumn::New {
                column,
                name: name.chars().take(MAX_HEADER_CHARS).collect(),
                property_type,
            })
        }
    }))
}

/// The columns of the title, the body and the properties, as `asked` maps them.
struct Layout {
    title: Option<usize>,
    body: Option<usize>,
    properties: Vec<ImportColumn>,
}

fn layout_of(
    grid: &Grid,
    asked: &[ColumnMapping],
    destination: Destination<'_>,
) -> Result<Layout, AppError> {
    let mut layout = Layout {
        title: None,
        body: None,
        properties: Vec::new(),
    };
    let mut columns_seen = HashSet::new();
    let mut properties_seen = HashSet::new();
    for (index, mapping) in mappings(grid, asked).iter().enumerate() {
        let refuse = |message: &str| AppError::bad_request(message).with_pointer(at_column(index));
        if !columns_seen.insert(mapping.column) {
            return Err(refuse("the column is mapped twice"));
        }
        let column = usize::try_from(mapping.column).unwrap_or(usize::MAX);
        match check_mapping(grid, index, mapping, destination)? {
            None => {}
            Some(Mapped::Title) if layout.title.is_some() => {
                return Err(refuse("only one column is the cards' titles"));
            }
            Some(Mapped::Title) => layout.title = Some(column),
            Some(Mapped::Body) if layout.body.is_some() => {
                return Err(refuse("only one column is the cards' bodies"));
            }
            Some(Mapped::Body) => layout.body = Some(column),
            Some(Mapped::Property(property)) => {
                if let ImportColumn::Existing { property_id, .. } = &property
                    && !properties_seen.insert(property_id.clone())
                {
                    return Err(refuse("two columns are mapped to the same property"));
                }
                layout.properties.push(property);
            }
        }
    }
    Ok(layout)
}

/// The rows of cards `grid` makes as `asked` maps its columns into `destination`: a row
/// with nothing in the columns mapped makes no card. A body's Markdown that makes no
/// body leaves the card without one, with a warning.
///
/// # Errors
///
/// Returns 400 naming the column's mapping (`/columns/N`) for a mapping that names no
/// column of the sheet, maps one twice, maps two to the title, the body or one property,
/// or maps one to a property the board lacks, to one of a type a spreadsheet gives no
/// values of, or, for a new board, to any property it would have; and 422
/// `spreadsheet_too_large` at the first row whose body brings the bodies, as JSON, past
/// [`SPREADSHEET_MAX_CARD_BYTES`]: Markdown makes a body several times its size, and
/// the bodies are made here, before the cards are planned.
pub(super) fn map_rows(
    grid: Grid,
    asked: &[ColumnMapping],
    destination: Destination<'_>,
) -> Result<MappedRows, AppError> {
    let layout = layout_of(&grid, asked, destination)?;
    let property_columns: Vec<usize> = layout
        .properties
        .iter()
        .map(|property| match property {
            ImportColumn::Existing { column, .. } | ImportColumn::New { column, .. } => {
                usize::try_from(*column).unwrap_or(usize::MAX)
            }
        })
        .collect();
    let mut warnings = grid.warnings;
    let mut skipped_empty_rows = grid.skipped_empty_rows;
    let mut rows = Vec::with_capacity(grid.rows.len());
    let mut body_bytes: usize = 0;
    for row in grid.rows {
        let title = layout.title.map_or("", |at| row.cell(at).trim());
        let markdown = layout.body.map_or("", |at| row.cell(at).trim());
        let cells: Vec<String> = property_columns
            .iter()
            .map(|at| row.cell(*at).trim().to_owned())
            .collect();
        if title.is_empty() && markdown.is_empty() && cells.iter().all(String::is_empty) {
            skipped_empty_rows = skipped_empty_rows.saturating_add(1);
            continue;
        }
        let body = body_of_row(markdown, row.number, layout.body, &mut warnings);
        if let Some(body) = &body {
            body_bytes = body_bytes.saturating_add(json_bytes(body.document()));
            if body_bytes > SPREADSHEET_MAX_CARD_BYTES {
                return Err(too_large(format_args!(
                    "the bodies of the rows up to row {} hold more than \
                     {SPREADSHEET_MAX_CARD_BYTES} bytes: import fewer rows at a time",
                    row.number
                )));
            }
        }
        rows.push(ImportRow {
            row: row.number,
            title: title.to_owned(),
            body,
            cells,
        });
    }
    Ok(MappedRows {
        cards: SpreadsheetCards {
            columns: layout.properties,
            rows,
        },
        skipped_empty_rows,
        warnings,
    })
}

/// The body a row's Markdown makes, if any. An image or a file it names
/// (`fvoci-file://`) is a file of the board the Markdown was written of, which an import
/// brings no file of: its place is left empty, with a warning.
fn body_of_row(
    markdown: &str,
    row: u32,
    column: Option<usize>,
    warnings: &mut SpreadsheetWarnings,
) -> Option<Body> {
    if markdown.is_empty() {
        return None;
    }
    let column = column.and_then(|at| u32::try_from(at).ok());
    match body_of_markdown(None, markdown) {
        Ok(BodyChange::Set(body)) if !body.file_ids().is_empty() => {
            warnings.push(
                SpreadsheetWarningCode::BodyDropped,
                Some(row),
                column,
                "the images and files the Markdown names were left out: an import brings no files",
            );
            body.with_files_renamed(|_| None)
        }
        Ok(BodyChange::Set(body)) => Some(body),
        Ok(BodyChange::Clear | BodyChange::Keep) => None,
        Err(error) => {
            warnings.push(
                SpreadsheetWarningCode::BodyDropped,
                Some(row),
                column,
                format!("the Markdown makes no body: {error}"),
            );
            None
        }
    }
}
