//! How a form is held, read and written: its board held first, and its row as the
//! columns of [`FORM_COLUMNS`] hold it.

use fvoci_model::{BoardForm, BoardFormSettings, Container, ContainerKind};
use serde_json::Value;

use crate::containers;
use crate::db::{Id, OptId, Param, Row, Scope, Time};
use crate::error::StoreError;

/// The columns of a form, in the order [`form_of_row`] reads them.
pub(crate) const FORM_COLUMNS: &str = "id, container_id, token, title, description, enabled, \
     submit_label, thank_you_message, title_field_label, fields, default_properties, \
     consent_required, consent_text, random_assignment, assignment_counts, \
     submission_count, created_by, created_at, updated_at";

/// Holds the board `container_id`, as every write of a card does, and returns it as it
/// is then: a form is only of a board that is no template.
pub(super) async fn hold_board(
    scope: &mut Scope<'_>,
    container_id: &str,
) -> Result<Container, StoreError> {
    let not_found = || StoreError::not_found(format_args!("board ID={container_id}"));
    if containers::lock_container_of_kind(scope, container_id).await? != Some(ContainerKind::Board)
    {
        return Err(not_found());
    }
    let board = containers::find_container(scope, container_id)
        .await?
        .ok_or_else(not_found)?;
    if board.is_template {
        return Err(not_found());
    }
    Ok(board)
}

pub(super) async fn insert_form(scope: &mut Scope<'_>, form: &BoardForm) -> Result<(), StoreError> {
    let settings = &form.settings;
    let mut sql = scope.sql(["INSERT INTO board_forms (", FORM_COLUMNS, ") VALUES ("]);
    sql.bind(Id(&form.id))
        .push_bind(", ", Id(&form.board_id))
        .push_bind(", ", form.token.as_str());
    push_settings(&mut sql, settings, ", ")?;
    sql.push_bind(", ", Param::jsonb(&form.assignment_counts)?)
        .push_bind(", ", 0_i64)
        .push_bind(", ", OptId(&form.created_by))
        .push_bind(", ", Time(form.created_at))
        .push_bind(", ", Time(form.updated_at))
        .push(")");
    scope.execute(sql).await?;
    Ok(())
}

/// Binds the settings in the order of [`FORM_COLUMNS`], the first after `first` and
/// each other after a comma.
fn push_settings(
    sql: &mut crate::db::Sql,
    settings: &BoardFormSettings,
    first: &'static str,
) -> Result<(), StoreError> {
    let separator = ", ";
    sql.push_bind(first, settings.title.as_str())
        .push_bind(separator, settings.description.as_str())
        .push_bind(separator, settings.enabled)
        .push_bind(separator, settings.submit_label.as_str())
        .push_bind(separator, settings.thank_you_message.as_str())
        .push_bind(separator, settings.title_field_label.as_str())
        .push_bind(separator, Param::jsonb(&settings.fields)?)
        .push_bind(separator, Param::jsonb(&settings.default_properties)?)
        .push_bind(separator, settings.consent_required)
        .push_bind(separator, settings.consent_text.as_str())
        .push_bind(
            separator,
            Param::opt_jsonb(settings.random_assignment.as_ref())?,
        );
    Ok(())
}

/// Writes `settings` over those of a form, which were `before`: the counts of its draws
/// start anew where the property it draws for changes.
pub(super) async fn write_settings(
    scope: &mut Scope<'_>,
    form_id: &str,
    settings: &BoardFormSettings,
    before: &BoardFormSettings,
) -> Result<(), StoreError> {
    let drawn_for = |settings: &BoardFormSettings| {
        settings
            .random_assignment
            .as_ref()
            .map(|assignment| assignment.property_id.clone())
    };
    let mut sql = scope.sql(
        "UPDATE board_forms SET (title, description, enabled, \
         submit_label, thank_you_message, title_field_label, fields, default_properties, \
         consent_required, consent_text, random_assignment) = (",
    );
    push_settings(&mut sql, settings, "")?;
    sql.push(")");
    if drawn_for(before) != drawn_for(settings) {
        sql.push(", assignment_counts = '{}'::jsonb");
    }
    sql.push_bind(", updated_at = ", Time(scope.now_millis()))
        .push_bind(" WHERE id = ", Id(form_id));
    scope.execute(sql).await?;
    Ok(())
}

pub(crate) async fn find_form(
    scope: &mut Scope<'_>,
    container_id: &str,
    form_id: &str,
) -> Result<Option<BoardForm>, StoreError> {
    let mut sql = scope.sql(["SELECT ", FORM_COLUMNS, " FROM board_forms WHERE id = "]);
    sql.bind(Id(form_id))
        .push_bind(" AND container_id = ", Id(container_id));
    scope
        .fetch_optional(sql)
        .await?
        .as_ref()
        .map(form_of_row)
        .transpose()
}

fn from_json<T: serde::de::DeserializeOwned + Default>(
    value: Value,
    column: &'static str,
) -> Result<T, StoreError> {
    if value.is_null() {
        return Ok(T::default());
    }
    serde_json::from_value(value).map_err(|error| StoreError::Corrupt {
        column,
        reason: error.to_string(),
    })
}

pub(crate) fn form_of_row(row: &Row) -> Result<BoardForm, StoreError> {
    Ok(BoardForm {
        id: row.id(0)?,
        board_id: row.id(1)?,
        token: row.text(2)?,
        settings: BoardFormSettings {
            title: row.text(3)?,
            description: row.text(4)?,
            enabled: row.bool(5)?,
            submit_label: row.text(6)?,
            thank_you_message: row.text(7)?,
            title_field_label: row.text(8)?,
            fields: from_json(row.json(9, "fields")?, "fields")?,
            default_properties: row.json_map(10, "default_properties")?,
            consent_required: row.bool(11)?,
            consent_text: row.text(12)?,
            random_assignment: from_json(row.json(13, "random_assignment")?, "random_assignment")?,
        },
        assignment_counts: from_json(row.json(14, "assignment_counts")?, "assignment_counts")?,
        submission_count: u64::try_from(row.int(15)?).unwrap_or_default(),
        created_by: row.id(16)?,
        created_at: row.time(17)?,
        updated_at: row.time(18)?,
    })
}
