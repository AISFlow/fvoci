//! What every copy takes from its source ([`super`]). Each test says what one of the
//! copies made before the copies asked here: the store's `duplicate_container` and
//! `duplicate_course`, the welcome board of `onboarding`, and the copy to another
//! workspace (`cross_workspace_copy`).

use serde_json::{Value, json};

use super::*;
use crate::{CardPropertyDefinition, JsonMap, PropertyType, STUDY_DAYS_WEEKDAYS};

const MAKER: &str = "0197a5a0-0000-7000-8000-00000000000a";
const MARKS: [&str; 2] = ["templateKey", "templateSchedule"];

fn english() -> CopyTitle<'static> {
    CopyTitle::Ruled {
        copy_of: |title| format!("{title} copy"),
        new_template: "New board template",
    }
}

/// What a copy is made of: a container of the organization, or a built-in template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Own,
    BuiltIn,
}

fn source(kind: ContainerKind, of: Source) -> Container {
    let is_template = of == Source::BuiltIn;
    let properties = json!({"templateKey": "plan", "templateSchedule": {}, "kept": 1});
    Container {
        kind,
        title: "Plan".to_owned(),
        is_template,
        is_builtin: is_template,
        visibility: ContainerVisibility::Open,
        created_by: "0197a5a0-0000-7000-8000-00000000000b".to_owned(),
        template_version: 3,
        properties: properties.as_object().expect("an object").clone(),
        ..Container::default()
    }
}

fn copied(mut container: Container, made_as: DuplicateAs, title: CopyTitle<'_>) -> Container {
    container.make_copy(&ContainerCopy {
        by: MAKER,
        made_as,
        without_properties: &MARKS,
        title,
    });
    container
}

#[test]
fn a_copy_is_titled_by_what_it_is_made_of_and_as() {
    use DuplicateAs::{Copy, Template};
    for (of, made_as, title) in [
        (Source::Own, Copy, "Plan copy"),
        (Source::Own, Template, "New board template"),
        (Source::BuiltIn, Template, "Plan copy"),
        (Source::BuiltIn, Copy, "Plan"),
    ] {
        let copy = copied(source(ContainerKind::Board, of), made_as, english());
        assert_eq!(copy.title, title, "of {of:?}, as {made_as:?}");
        assert_eq!(copy.is_template, made_as == Template, "as {made_as:?}");
    }
    let given = copied(
        source(ContainerKind::Board, Source::Own),
        Copy,
        CopyTitle::Given("Mine"),
    );
    assert_eq!(given.title, "Mine", "the request's title");
    let welcome = copied(
        source(ContainerKind::Board, Source::BuiltIn),
        Copy,
        CopyTitle::Kept,
    );
    assert_eq!(
        welcome.title, "Plan",
        "the welcome board's is its template's"
    );
}

#[test]
fn a_copy_is_its_makers_private_one_without_the_marks() {
    let copy = copied(
        source(ContainerKind::Course, Source::BuiltIn),
        DuplicateAs::Copy,
        english(),
    );
    assert_eq!(copy.visibility, ContainerVisibility::Private);
    assert!(
        !copy.is_builtin,
        "a built-in template's copy is its maker's"
    );
    assert_eq!(copy.created_by, MAKER);
    assert_eq!(
        Value::Object(copy.properties),
        json!({"kept": 1}),
        "without the marks, with the rest"
    );
    assert_eq!(
        copy.template_version, 3,
        "what the place of the copy gives is not said"
    );
}

fn course(of: Source, template_schedule: Option<Value>) -> Container {
    let is_builtin = of == Source::BuiltIn;
    let mut properties = JsonMap::new();
    if let Some(schedule) = template_schedule {
        properties.insert(TEMPLATE_SCHEDULE_PROPERTY.to_owned(), schedule);
    }
    Container {
        kind: ContainerKind::Course,
        is_template: is_builtin,
        is_builtin,
        properties,
        ..Container::default()
    }
}

fn weekdays(start: &str, target: &str) -> Value {
    json!({"startDate": start, "targetDate": target, "studyDays": STUDY_DAYS_WEEKDAYS})
}

fn stored(start: &str, target: &str) -> CourseSchedule {
    CourseSchedule {
        start_date: start.to_owned(),
        target_date: target.to_owned(),
        study_days: STUDY_DAYS_WEEKDAYS,
        updated_at: 1,
    }
}

fn dates(copied: &CopiedSchedule) -> Option<(String, String)> {
    copied.schedule.map(|schedule| {
        (
            schedule.start_date.to_string(),
            schedule.target_date.to_string(),
        )
    })
}

#[test]
fn a_built_in_templates_example_schedule_moves_to_the_copiers_day() {
    let template = course(Source::BuiltIn, Some(weekdays("2026-01-05", "2026-02-27")));
    let copied = template.copied_schedule(None, 7);
    assert_eq!(
        dates(&copied),
        Some(("2026-01-12".to_owned(), "2026-03-06".to_owned()))
    );
    assert_eq!(copied.unit_days, 7, "and its units with it");
    assert_eq!(copied.note, None);
    assert!(
        copied
            .schedule
            .is_some_and(|schedule| !schedule.auto_assign),
        "a copy assigns no dates itself"
    );
}

#[test]
fn a_built_in_templates_schedule_that_is_none_is_left_out_and_the_copy_is_made() {
    for (raw, malformed) in [
        (json!("next week"), true),
        (json!({"startDate": "2026-01-05", "studyDays": 31}), true),
        (weekdays("2026-03-01", "2026-01-01"), false),
    ] {
        let copied = course(Source::BuiltIn, Some(raw.clone())).copied_schedule(None, 7);
        assert_eq!(copied.schedule, None, "{raw}");
        assert_eq!(copied.unit_days, 7, "the units move still: {raw}");
        assert!(
            matches!(
                (&copied.note, malformed),
                (Some(ScheduleNote::MalformedTemplate(_)), true)
                    | (Some(ScheduleNote::InvalidTemplate(_)), false)
            ),
            "{raw}: {:?}",
            copied.note
        );
    }
}

#[test]
fn a_course_of_the_organization_is_copied_with_its_stored_schedule_only() {
    let own = course(Source::Own, Some(weekdays("2026-01-05", "2026-02-27")));
    let copied = own.copied_schedule(Some(&stored("2026-04-06", "2026-05-29")), 0);
    assert_eq!(
        dates(&copied),
        Some(("2026-04-06".to_owned(), "2026-05-29".to_owned())),
        "its own, not a templateSchedule it was given"
    );
    let copied = own.copied_schedule(None, 0);
    assert_eq!(
        copied,
        CopiedSchedule {
            schedule: None,
            unit_days: 0,
            note: None
        }
    );
    // The copy to another workspace refused this one (400); it is left out now, as the
    // copy in the workspace left it out.
    let copied = own.copied_schedule(Some(&stored("2026-04-06", "soon")), 0);
    assert_eq!(copied.schedule, None);
    assert_eq!(copied.note, Some(ScheduleNote::MalformedStored));
}

#[test]
fn a_schedule_that_cannot_move_keeps_its_dates_and_so_do_the_units() {
    let template = course(Source::BuiltIn, Some(weekdays("9999-12-01", "9999-12-24")));
    let copied = template.copied_schedule(None, 30);
    assert_eq!(
        dates(&copied),
        Some(("9999-12-01".to_owned(), "9999-12-24".to_owned()))
    );
    assert_eq!(copied.unit_days, 0);
    assert_eq!(copied.note, Some(ScheduleNote::NotMoved(30)));
}

#[test]
fn what_is_no_course_has_no_schedule() {
    let mut board = course(Source::BuiltIn, Some(weekdays("2026-01-05", "2026-02-27")));
    board.kind = ContainerKind::Board;
    let copied = board.copied_schedule(Some(&stored("2026-04-06", "2026-05-29")), 7);
    assert_eq!(
        copied,
        CopiedSchedule {
            schedule: None,
            unit_days: 7,
            note: None
        }
    );
}

fn block(block_type: BlockType, fields: &Value) -> Block {
    Block {
        block_type,
        fields: fields.as_object().expect("an object").clone(),
        ..Block::default()
    }
}

#[test]
fn the_days_of_the_cards_views_and_units_of_a_copy_move() {
    let due = CardPropertyDefinition {
        id: "due".to_owned(),
        property_type: PropertyType::Date,
        ..CardPropertyDefinition::default()
    };
    let filter = json!({"operation": "and", "filters": [
        {"propertyId": "due", "condition": "isBefore", "values": ["2026-12-30"]},
    ]});
    let mut blocks = [
        block(
            BlockType::Card,
            &json!({"properties": {"due": {"from": "2026-12-30"}, "note": "2026-12-30"}}),
        ),
        block(BlockType::View, &json!({"filter": filter})),
        block(BlockType::Unit, &json!({"scheduledDate": "2026-12-30"})),
    ];
    move_copied_days(&mut blocks, &[due], 3, 2);
    assert_eq!(
        Value::Object(blocks[0].fields.clone()),
        json!({"properties": {"due": {"from": "2027-01-02"}, "note": "2026-12-30"}}),
        "the card's date, and nothing else of it"
    );
    assert_eq!(
        blocks[1].fields["filter"]["filters"][0]["values"],
        json!(["2027-01-02"]),
        "the day the view filters by"
    );
    assert_eq!(
        blocks[2].fields["scheduledDate"],
        json!("2027-01-01"),
        "the unit's date, by the days of its schedule"
    );
}
