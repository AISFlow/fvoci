//! Personal time tracking tools (`list_time_entries`, `save_time_entry`,
//! `delete_time_entry`).
//!
//! Every tool enters its workspace through [`enter`] with [`ContainerKinds::SHARED`] and
//! operates strictly on the calling token owner's own entries within that workspace under
//! `org_wall` RLS.

use fvoci_model::{
    ApiTokenScope, ContainerKinds, CreateTimeEntryRequest, MAX_TIME_MILLIS, TimeEntryPatch,
};
use serde_json::{Value, json};

use super::arguments::{
    DeleteTimeEntryArguments, ListTimeEntriesArguments, SaveTimeEntryArguments,
};
use super::reads::{from_one, text, to_json};
use super::tools::{ToolError, enter};
use crate::api::query::PagingQuery;
use crate::app::{App, Caller, TimeEntryQuery};
use crate::error::AppError;

pub(super) async fn list_time_entries(
    app: &App,
    caller: &Caller,
    arguments: ListTimeEntriesArguments,
) -> Result<Value, ToolError> {
    let ws = enter(
        app,
        caller,
        &arguments.workspace_id,
        ApiTokenScope::Read,
        ContainerKinds::SHARED,
    )
    .await?;
    check_window(arguments.from, arguments.to)?;
    let page = PagingQuery {
        page: text(from_one(arguments.page)?),
        per_page: text(arguments.per_page),
    }
    .into_list_page()?;
    let query = TimeEntryQuery {
        from: arguments.from,
        to: arguments.to,
        kind: arguments.kind,
        block_id: arguments.block_id.as_deref(),
        container_id: arguments.container_id.as_deref(),
    };
    let list = ws
        .app
        .list_workspace_time_entries(&ws.caller.user_id, &ws.workspace_id, &query, page)
        .await?;
    Ok(to_json(&list)?)
}

pub(super) async fn save_time_entry(
    app: &App,
    caller: &Caller,
    mut arguments: SaveTimeEntryArguments,
) -> Result<Value, ToolError> {
    match arguments.entry_id.take() {
        None => create_time_entry(app, caller, arguments).await,
        Some(entry_id) => edit_time_entry(app, caller, &entry_id, arguments).await,
    }
}

async fn create_time_entry(
    app: &App,
    caller: &Caller,
    arguments: SaveTimeEntryArguments,
) -> Result<Value, ToolError> {
    let (Some(kind), Some(started_at), Some(ended_at)) =
        (arguments.kind, arguments.started_at, arguments.ended_at)
    else {
        return Err(ToolError::arguments(
            "creating a time entry requires kind, startedAt and endedAt",
        ));
    };
    let ws = enter(
        app,
        caller,
        &arguments.workspace_id,
        ApiTokenScope::Write,
        ContainerKinds::SHARED,
    )
    .await?;
    let request = CreateTimeEntryRequest {
        workspace_id: Some(ws.workspace_id.clone()),
        container_id: arguments.container_id,
        block_id: arguments.block_id,
        kind,
        started_at,
        ended_at,
        note: arguments.note.unwrap_or_default(),
    };
    let created = ws
        .app
        .create_workspace_time_entry(&ws.caller.user_id, &ws.workspace_id, ws.role, &request)
        .await?;
    Ok(to_json(&created)?)
}

async fn edit_time_entry(
    app: &App,
    caller: &Caller,
    entry_id: &str,
    arguments: SaveTimeEntryArguments,
) -> Result<Value, ToolError> {
    if arguments.container_id.is_some() || arguments.block_id.is_some() {
        return Err(ToolError::arguments(
            "containerId and blockId are set when creating a time entry; an existing entry keeps \
             its target",
        ));
    }
    let patch = TimeEntryPatch {
        kind: arguments.kind,
        started_at: arguments.started_at,
        ended_at: arguments.ended_at,
        note: arguments.note,
    };
    if patch == TimeEntryPatch::default() {
        return Err(ToolError::arguments("there is nothing to change"));
    }
    let ws = enter(
        app,
        caller,
        &arguments.workspace_id,
        ApiTokenScope::Write,
        ContainerKinds::SHARED,
    )
    .await?;
    let updated = ws
        .app
        .patch_workspace_time_entry(&ws.caller.user_id, &ws.workspace_id, entry_id, &patch)
        .await?;
    Ok(to_json(&updated)?)
}

pub(super) async fn delete_time_entry(
    app: &App,
    caller: &Caller,
    arguments: DeleteTimeEntryArguments,
) -> Result<Value, ToolError> {
    let ws = enter(
        app,
        caller,
        &arguments.workspace_id,
        ApiTokenScope::Write,
        ContainerKinds::SHARED,
    )
    .await?;
    ws.app
        .delete_workspace_time_entry(&ws.caller.user_id, &ws.workspace_id, &arguments.entry_id)
        .await?;
    Ok(json!({ "deleted": true, "id": arguments.entry_id }))
}

fn check_window(from: Option<i64>, to: Option<i64>) -> Result<(), AppError> {
    if let Some(value) = from
        && !(0..=MAX_TIME_MILLIS).contains(&value)
    {
        return Err(
            AppError::bad_request("invalid `from` parameter: out of range").with_parameter("from"),
        );
    }
    if let Some(value) = to
        && !(0..=MAX_TIME_MILLIS).contains(&value)
    {
        return Err(
            AppError::bad_request("invalid `to` parameter: out of range").with_parameter("to"),
        );
    }
    if let (Some(from_ms), Some(to_ms)) = (from, to)
        && to_ms < from_ms
    {
        return Err(
            AppError::bad_request("`to` must be greater than or equal to `from`")
                .with_parameter("to"),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorKind;

    #[test]
    fn time_window_validates_bounds_and_order() {
        assert!(check_window(None, None).is_ok());
        assert!(check_window(Some(0), Some(MAX_TIME_MILLIS)).is_ok());
        assert!(check_window(Some(1000), Some(1000)).is_ok());

        for (from, to) in [
            (Some(-1), None),
            (Some(i64::MIN), None),
            (Some(MAX_TIME_MILLIS + 1), None),
            (Some(i64::MAX), None),
            (None, Some(-1)),
            (None, Some(MAX_TIME_MILLIS + 1)),
            (Some(2000), Some(1000)),
        ] {
            let err = check_window(from, to).expect_err("invalid window must fail");
            assert_eq!(err.kind(), ErrorKind::BadRequest, "from={from:?} to={to:?}");
        }
    }
}
