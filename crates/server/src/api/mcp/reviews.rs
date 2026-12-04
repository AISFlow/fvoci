//! Personal spaced-repetition course unit review tools (`list_unit_reviews`,
//! `record_unit_review`).
//!
//! Both tools enter the workspace with [`ContainerKinds::COURSES`] and operate strictly on
//! the calling learner's own reviews, matching the HTTP routes under
//! `/w/{workspaceId}/courses/{courseId}/reviews` and
//! `/w/{workspaceId}/learning/reviews/today`.

use fvoci_model::{
    ApiTokenScope, CompleteUnitReview, ContainerKinds, ReviewStatusFilter, ScheduleUnitReview,
    course_review_intervals, is_id,
};
use serde_json::{Value, json};

use super::arguments::{ListUnitReviewsArguments, RecordUnitReviewArguments};
use super::reads::to_json;
use super::tools::{ToolError, enter};
use crate::api::unit_progress::course_view_access;
use crate::app::{App, Caller, ContainerAccess, Device};
use crate::error::AppError;

pub(super) async fn list_unit_reviews(
    app: &App,
    caller: &Caller,
    arguments: ListUnitReviewsArguments,
) -> Result<Value, ToolError> {
    if arguments.course_id.is_none() && (arguments.unit_id.is_some() || arguments.status.is_some())
    {
        return Err(ToolError::arguments(
            "unitId and status filter reviews within a course: send courseId with them",
        ));
    }
    let ws = enter(
        app,
        caller,
        &arguments.workspace_id,
        ApiTokenScope::Read,
        ContainerKinds::COURSES,
    )
    .await?;
    let user_id = ws.caller.user_id.as_str();
    if let Some(course_id) = arguments.course_id {
        let access = course_view_access(
            &ws.app,
            user_id,
            &course_id,
            "access denied to course reviews",
        )
        .await?;
        if !access.has_membership() || arguments.unit_id.as_deref().is_some_and(|id| !is_id(id)) {
            return Ok(json!({ "reviews": [] }));
        }
        let status = arguments
            .status
            .map_or(ReviewStatusFilter::All, ReviewStatusFilter::from);
        let reviews = ws
            .app
            .list_my_course_reviews(&course_id, user_id, status, arguments.unit_id.as_deref())
            .await?;
        Ok(json!({ "reviews": reviews }))
    } else {
        let now = ws.app.schedule_now_millis();
        let today = ws.app.user_today(user_id, now, &Device::default()).await?;
        let reviews = ws
            .app
            .workspace_today_reviews(&ws.workspace_id, user_id, &today)
            .await?;
        Ok(json!({ "today": today, "reviews": reviews }))
    }
}

pub(super) async fn record_unit_review(
    app: &App,
    caller: &Caller,
    arguments: RecordUnitReviewArguments,
) -> Result<Value, ToolError> {
    match (arguments.review_id, arguments.unit_id) {
        (Some(review_id), None) => {
            if arguments.interval_days.is_some() || arguments.scheduled_date.is_some() {
                return Err(ToolError::arguments(
                    "intervalDays and scheduledDate schedule a new review for unitId, not complete \
                     reviewId",
                ));
            }
            complete_review(
                app,
                caller,
                &arguments.workspace_id,
                &arguments.course_id,
                &review_id,
                arguments.schedule_next_interval_days,
            )
            .await
        }
        (None, Some(unit_id)) => {
            if arguments.schedule_next_interval_days.is_some() {
                return Err(ToolError::arguments(
                    "scheduleNextIntervalDays is sent when completing reviewId, not scheduling \
                     unitId",
                ));
            }
            schedule_review(
                app,
                caller,
                &arguments.workspace_id,
                &arguments.course_id,
                &unit_id,
                arguments.interval_days,
                arguments.scheduled_date,
            )
            .await
        }
        _ => Err(ToolError::arguments(
            "reviewId completes a scheduled review and unitId schedules one: send one of them",
        )),
    }
}

async fn complete_review(
    app: &App,
    caller: &Caller,
    workspace_id: &str,
    course_id: &str,
    review_id: &str,
    schedule_next_interval_days: Option<u32>,
) -> Result<Value, ToolError> {
    let ws = enter(
        app,
        caller,
        workspace_id,
        ApiTokenScope::Write,
        ContainerKinds::COURSES,
    )
    .await?;
    let user_id = ws.caller.user_id.as_str();
    let access = course_view_access(
        &ws.app,
        user_id,
        course_id,
        "access denied to complete unit review",
    )
    .await?;
    require_enrolled_member(&access, "join the course before completing reviews")?;
    let request = CompleteUnitReview {
        schedule_next_interval_days,
    };
    let now = ws.app.schedule_now_millis();
    let next = if request.schedule_next_interval_days.is_some() {
        let today = ws.app.user_today(user_id, now, &Device::default()).await?;
        request.check_request(&today).map_err(AppError::from)?
    } else {
        None
    };
    let intervals = course_review_intervals(&access.container.properties);
    let completed = ws
        .app
        .complete_unit_review(
            course_id,
            review_id,
            user_id,
            &intervals,
            next.as_ref(),
            Some(now),
        )
        .await?;
    Ok(to_json(&completed)?)
}

async fn schedule_review(
    app: &App,
    caller: &Caller,
    workspace_id: &str,
    course_id: &str,
    unit_id: &str,
    interval_days: Option<u32>,
    scheduled_date: Option<String>,
) -> Result<Value, ToolError> {
    let ws = enter(
        app,
        caller,
        workspace_id,
        ApiTokenScope::Write,
        ContainerKinds::COURSES,
    )
    .await?;
    let user_id = ws.caller.user_id.as_str();
    let access = course_view_access(
        &ws.app,
        user_id,
        course_id,
        "access denied to schedule unit review",
    )
    .await?;
    require_enrolled_member(&access, "join the course before scheduling reviews")?;
    let request = ScheduleUnitReview {
        interval_days,
        scheduled_date,
    };
    let now = ws.app.schedule_now_millis();
    let today = ws.app.user_today(user_id, now, &Device::default()).await?;
    let new = request.check_request(&today).map_err(AppError::from)?;
    let review = ws
        .app
        .schedule_unit_review(course_id, unit_id, user_id, &new, Some(now))
        .await?;
    Ok(json!({ "review": review }))
}

fn require_enrolled_member(access: &ContainerAccess, denial: &str) -> Result<(), AppError> {
    if !access.has_membership() {
        return Err(AppError::forbidden(denial));
    }
    Ok(())
}
