//! `'Today'` integration queries for `Trip` containers:
//! - Active or upcoming (`D-7` .. `end_date`) readable trips with today's stops & check-ins.
//! - Free-cancellation deadlines (`free_cancel_until`) expiring within 3 days (`today` .. `today + 3d`).

use std::collections::BTreeMap;

use fvoci_model::{
    ContainerKind, ContainerVisibility, TODAY_SECTION_LIMIT, TodayTripCancelWarning,
    TodayTripCheckinSummary, TodayTripItem, TodayTripStopSummary, TodayWorkspaceMeta,
    TripBookingKind, WorkspaceRole, add_days, days_between,
};

use crate::Store;
use crate::containers::inherited_members_source;
use crate::db::{Id, Scope};
use crate::error::StoreError;

/// Output of [`Store::workspace_today_trips`].
pub(crate) struct WorkspaceTodayTrips {
    pub trips: Vec<TodayTripItem>,
    pub has_more_trips: bool,
    pub cancel_warnings: Vec<TodayTripCancelWarning>,
    pub has_more_cancel_warnings: bool,
}

impl Store {
    /// Reads active/upcoming (`D-7`..`end_date`) readable trips and 3-day `free_cancel_until`
    /// booking cancellation warnings for `user_id` inside `workspace_id`.
    pub(crate) async fn workspace_today_trips(
        &self,
        workspace_id: &str,
        workspace: &TodayWorkspaceMeta,
        user_id: &str,
        today_str: &str,
    ) -> Result<WorkspaceTodayTrips, StoreError> {
        let Some(upcoming_until) = add_days(today_str, 7) else {
            return Ok(empty_today_trips());
        };
        let Some(cancel_until) = add_days(today_str, 3) else {
            return Ok(empty_today_trips());
        };
        self.with_conn(async |scope| {
            let visible = list_readable_trips(scope, workspace_id, user_id).await?;
            if visible.is_empty() {
                return Ok(empty_today_trips());
            }
            let trip_ids: Vec<&str> = visible.iter().map(|t| t.id.as_str()).collect();
            let stops_today = load_today_stops(scope, &trip_ids, today_str).await?;
            let checkins_today = load_today_checkins(scope, &trip_ids, today_str).await?;
            let (trips, has_more_trips) = assemble_today_trips(
                &visible,
                workspace,
                today_str,
                &upcoming_until,
                &stops_today,
                &checkins_today,
            );
            let (cancel_warnings, has_more_cancel_warnings) =
                load_cancel_warnings(scope, &visible, workspace, today_str, &cancel_until).await?;
            Ok(WorkspaceTodayTrips {
                trips,
                has_more_trips,
                cancel_warnings,
                has_more_cancel_warnings,
            })
        })
        .await
    }
}

pub(crate) fn empty_today_trips() -> WorkspaceTodayTrips {
    WorkspaceTodayTrips {
        trips: Vec::new(),
        has_more_trips: false,
        cancel_warnings: Vec::new(),
        has_more_cancel_warnings: false,
    }
}

struct ReadableTripRow {
    id: String,
    title: String,
    icon: String,
    start_date: Option<String>,
    end_date: Option<String>,
}

async fn list_readable_trips(
    scope: &mut Scope<'_>,
    workspace_id: &str,
    user_id: &str,
) -> Result<Vec<ReadableTripRow>, StoreError> {
    let inherited = inherited_members_source(scope);
    let mut sql = scope.sql(["SELECT c.id, c.title, c.icon, s.start_date, s.end_date \
         FROM containers AS c \
         LEFT JOIN trip_settings AS s ON s.container_id = c.id"]);
    sql.push(&scope.same_organization(&[("s", "c")]))
        .push(" LEFT JOIN container_members AS cm ON cm.container_id = c.id")
        .push_bind(" AND cm.user_id = ", Id(user_id))
        .push(&scope.same_organization(&[("cm", "c")]))
        .push(" LEFT JOIN ")
        .push(&inherited)
        .push(" AS im ON im.container_id = c.id")
        .push_bind(" AND im.user_id = ", Id(user_id))
        .push(&scope.same_organization(&[("im", "c")]))
        .push(" LEFT JOIN workspace_members AS wm ON wm.workspace_id = c.workspace_id")
        .push_bind(" AND wm.user_id = ", Id(user_id))
        .push(&scope.same_organization(&[("wm", "c")]))
        .push_bind(" WHERE c.workspace_id = ", Id(workspace_id))
        .push_bind(" AND c.kind = ", ContainerKind::Trip.as_str())
        .push_bind(" AND c.is_template = ", false)
        .push(" AND (cm.user_id IS NOT NULL OR im.user_id IS NOT NULL OR (c.visibility = ")
        .bind(ContainerVisibility::Open.as_str())
        .push_bind(" AND wm.role IN (", WorkspaceRole::Admin.as_str())
        .push_bind(", ", WorkspaceRole::Member.as_str())
        .push("))) ORDER BY c.id ASC");

    let mut out = Vec::new();
    for row in scope.fetch_all(sql).await? {
        out.push(ReadableTripRow {
            id: row.id(0)?,
            title: row.text(1)?,
            icon: row.text(2)?,
            start_date: row.opt_text(3)?,
            end_date: row.opt_text(4)?,
        });
    }
    Ok(out)
}

async fn load_today_stops(
    scope: &mut Scope<'_>,
    trip_ids: &[&str],
    today_str: &str,
) -> Result<BTreeMap<String, Vec<TodayTripStopSummary>>, StoreError> {
    let mut sql = scope.sql(
        "SELECT container_id, id, title, place_name, arrive_time, depart_time \
         FROM trip_stops WHERE day_date = ",
    );
    sql.bind(today_str)
        .push_bind(" AND org_id = ", scope.org()?)
        .push(" AND container_id IN (")
        .bind_list(trip_ids.iter().copied().map(Id))
        .push(") ORDER BY container_id ASC, sort_order ASC, id ASC");
    let mut map: BTreeMap<String, Vec<TodayTripStopSummary>> = BTreeMap::new();
    for row in scope.fetch_all(sql).await? {
        let cid = row.id(0)?;
        map.entry(cid).or_default().push(TodayTripStopSummary {
            stop_id: row.id(1)?,
            title: row.text(2)?,
            place_name: row.text(3)?,
            arrive_time: row.opt_text(4)?,
            depart_time: row.opt_text(5)?,
        });
    }
    Ok(map)
}

async fn load_today_checkins(
    scope: &mut Scope<'_>,
    trip_ids: &[&str],
    today_str: &str,
) -> Result<BTreeMap<String, Vec<TodayTripCheckinSummary>>, StoreError> {
    let mut sql = scope.sql(
        "SELECT container_id, id, booking_kind, provider, confirmation_no, start_at \
         FROM trip_bookings WHERE org_id = ",
    );
    sql.bind(scope.org()?)
        .push(" AND container_id IN (")
        .bind_list(trip_ids.iter().copied().map(Id))
        .push(") ORDER BY container_id ASC, start_at ASC, sort_order ASC, id ASC");
    let mut map: BTreeMap<String, Vec<TodayTripCheckinSummary>> = BTreeMap::new();
    for row in scope.fetch_all(sql).await? {
        let start_at = row.text(5)?;
        if !start_at.starts_with(today_str) {
            continue;
        }
        let kind_str = row.text(2)?;
        let booking_kind: TripBookingKind = kind_str.parse().unwrap_or(TripBookingKind::Lodging);
        if !matches!(
            booking_kind,
            TripBookingKind::Flight | TripBookingKind::Lodging
        ) {
            continue;
        }
        let cid = row.id(0)?;
        map.entry(cid).or_default().push(TodayTripCheckinSummary {
            booking_id: row.id(1)?,
            booking_kind: kind_str,
            provider: row.text(3)?,
            confirmation_no: row.text(4)?,
            start_at,
        });
    }
    Ok(map)
}

fn assemble_today_trips(
    visible: &[ReadableTripRow],
    workspace: &TodayWorkspaceMeta,
    today_str: &str,
    upcoming_until: &str,
    stops_today: &BTreeMap<String, Vec<TodayTripStopSummary>>,
    checkins_today: &BTreeMap<String, Vec<TodayTripCheckinSummary>>,
) -> (Vec<TodayTripItem>, bool) {
    let mut items = Vec::new();
    for trip in visible {
        let stops = stops_today.get(&trip.id).cloned().unwrap_or_default();
        let checkins = checkins_today.get(&trip.id).cloned().unwrap_or_default();
        let in_window = match (trip.start_date.as_deref(), trip.end_date.as_deref()) {
            (Some(start), Some(end)) => start <= upcoming_until && end >= today_str,
            (Some(start), None) => start <= upcoming_until && start >= today_str,
            (None, Some(end)) => end >= today_str,
            (None, None) => !stops.is_empty() || !checkins.is_empty(),
        };
        if !in_window {
            continue;
        }
        let days_until_start = trip
            .start_date
            .as_deref()
            .and_then(|s| days_between(today_str, s))
            .and_then(|d| i32::try_from(d).ok())
            .unwrap_or(0);
        items.push(TodayTripItem {
            container_id: trip.id.clone(),
            trip_title: trip.title.clone(),
            trip_icon: trip.icon.clone(),
            start_date: trip.start_date.clone().unwrap_or_default(),
            end_date: trip.end_date.clone().unwrap_or_default(),
            days_until_start,
            today_stops: stops,
            today_checkins: checkins,
            workspace: workspace.clone(),
        });
    }
    items.sort_by(|a, b| {
        a.days_until_start
            .cmp(&b.days_until_start)
            .then_with(|| a.container_id.cmp(&b.container_id))
    });
    let has_more = items.len() > TODAY_SECTION_LIMIT;
    items.truncate(TODAY_SECTION_LIMIT);
    (items, has_more)
}

async fn load_cancel_warnings(
    scope: &mut Scope<'_>,
    visible: &[ReadableTripRow],
    workspace: &TodayWorkspaceMeta,
    today_str: &str,
    cancel_until: &str,
) -> Result<(Vec<TodayTripCancelWarning>, bool), StoreError> {
    let titles: BTreeMap<&str, &str> = visible
        .iter()
        .map(|t| (t.id.as_str(), t.title.as_str()))
        .collect();
    let trip_ids: Vec<&str> = visible.iter().map(|t| t.id.as_str()).collect();
    let mut sql = scope.sql(
        "SELECT id, container_id, booking_kind, provider, free_cancel_until \
         FROM trip_bookings WHERE org_id = ",
    );
    sql.bind(scope.org()?)
        .push(" AND container_id IN (")
        .bind_list(trip_ids.iter().copied().map(Id))
        .push(") AND free_cancel_until IS NOT NULL")
        .push_bind(" AND free_cancel_until >= ", today_str)
        .push_bind(" AND free_cancel_until <= ", cancel_until)
        .push(" ORDER BY free_cancel_until ASC, id ASC");

    let mut warnings = Vec::new();
    for row in scope.fetch_all(sql).await? {
        let booking_id = row.id(0)?;
        let trip_id = row.id(1)?;
        let booking_kind = row.text(2)?;
        let provider = row.text(3)?;
        let deadline = row.text(4)?;
        let days_left = days_between(today_str, &deadline)
            .and_then(|d| i32::try_from(d).ok())
            .unwrap_or(0);
        warnings.push(TodayTripCancelWarning {
            booking_id,
            container_id: trip_id.clone(),
            trip_title: (*titles.get(trip_id.as_str()).unwrap_or(&"")).to_owned(),
            booking_kind,
            provider,
            free_cancel_until: deadline,
            days_left,
            workspace: workspace.clone(),
        });
    }
    let has_more = warnings.len() > TODAY_SECTION_LIMIT;
    warnings.truncate(TODAY_SECTION_LIMIT);
    Ok((warnings, has_more))
}
