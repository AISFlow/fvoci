//! What a copy of a board, a wiki or a course takes from its source, said once for every
//! copy: one inside a workspace (`duplicateContainer`, which the store makes), the
//! welcome board (a copy of a built-in template) and one to another workspace. The store
//! and the server read the source and write the copy; they ask here what the copy is:
//! the container as it starts ([`Container::make_copy`]), the shared schedule of a
//! course's copy ([`Container::copied_schedule`]) and the days its blocks move
//! ([`move_copied_days`]). What a copy does with its attachments is
//! [`drop_attachments`](crate::drop_attachments).

use thiserror::Error;

use crate::block::{Block, BlockType};
use crate::board_ops::DuplicateAs;
use crate::card_property::CardPropertyDefinition;
use crate::container::{Container, ContainerKind, ContainerVisibility};
use crate::course_schedule::{
    CourseSchedule, CourseScheduleUpdate, TEMPLATE_SCHEDULE_PROPERTY, ValidatedCourseSchedule,
    shift_unit_scheduled_date,
};
use crate::date_value::{date_property_ids, move_dates};

/// How a copy of a container is made ([`Container::make_copy`]).
#[derive(Debug, Clone, Copy)]
pub struct ContainerCopy<'a> {
    /// Who makes it: its creator, to whom it is private.
    pub by: &'a str,
    /// What it is made as: an ordinary copy, or a template.
    pub made_as: DuplicateAs,
    /// The properties it is made without: a built-in template's marks.
    pub without_properties: &'a [&'a str],
    /// Its title.
    pub title: CopyTitle<'a>,
}

/// The title of a copy ([`ContainerCopy::title`]).
#[derive(Debug, Clone, Copy)]
pub enum CopyTitle<'a> {
    /// The source's own: the welcome board has its template's.
    Kept,
    /// The one the request gives, trimmed and not empty.
    Given(&'a str),
    /// By the rule of copies, in the language of its maker: `copy_of` the source's title
    /// for a copy made as what its source is (a board of a board, a template of a
    /// template), `new_template` for a template made of a board, and the source's own
    /// for a board made of a template.
    Ruled {
        /// The title of a copy made as what its source is, of the source's title.
        copy_of: fn(&str) -> String,
        /// The title of a template made of a board.
        new_template: &'a str,
    },
}

impl Container {
    /// Makes the container the copy of itself that `copy` says, as it is before it is
    /// stored: without the properties it is made without, under its title, private to
    /// its maker, who made it, a template if it is made as one, and none of the
    /// system's (a built-in template's copy is its maker's). What the place it is
    /// stored in gives it (an identifier, a workspace, times) is not said here.
    ///
    /// Asked of the source after what is asked of the source as it is: whether it is
    /// built in ([`Self::copied_schedule`]).
    pub fn make_copy(&mut self, copy: &ContainerCopy<'_>) {
        for name in copy.without_properties {
            self.properties.remove(*name);
        }
        let as_template = copy.made_as == DuplicateAs::Template;
        match copy.title {
            CopyTitle::Kept => {}
            CopyTitle::Given(title) => title.clone_into(&mut self.title),
            CopyTitle::Ruled {
                copy_of,
                new_template,
            } => {
                if as_template == self.is_template {
                    self.title = copy_of(&self.title);
                } else if as_template {
                    new_template.clone_into(&mut self.title);
                }
            }
        }
        self.visibility = ContainerVisibility::Private;
        self.is_template = as_template;
        self.is_builtin = false;
        copy.by.clone_into(&mut self.created_by);
    }

    /// The shared schedule a copy of the course is made with, `days_later` days after
    /// its source's, and the days its units' dates move by. A built-in template's is
    /// the example among its properties (`templateSchedule`); any other course's is its
    /// own stored schedule, `stored`, which an organization reads of its own courses
    /// only (a `templateSchedule` another course was given is no schedule of it).
    ///
    /// One that is malformed or invalid is none: the copy is made without it, as
    /// [`CopiedSchedule::note`] says, and is never refused for it, as what a template
    /// file or an older server wrote is no fault of the copier. One that cannot be
    /// moved (out of the calendar, or to a window without a study day) keeps its dates,
    /// and the units keep theirs. Of what is no course, none. The copy assigns no dates
    /// itself: its units have theirs, moved.
    #[must_use]
    pub fn copied_schedule(
        &self,
        stored: Option<&CourseSchedule>,
        days_later: i64,
    ) -> CopiedSchedule {
        let without = |note| CopiedSchedule {
            schedule: None,
            unit_days: days_later,
            note,
        };
        if self.kind != ContainerKind::Course {
            return without(None);
        }
        let source = if self.is_builtin {
            let Some(raw) = self.properties.get(TEMPLATE_SCHEDULE_PROPERTY) else {
                return without(None);
            };
            let update: CourseScheduleUpdate = match serde_json::from_value(raw.clone()) {
                Ok(update) => update,
                Err(error) => {
                    return without(Some(ScheduleNote::MalformedTemplate(error.to_string())));
                }
            };
            match update.check_request() {
                Ok(validated) => validated,
                Err(error) => {
                    return without(Some(ScheduleNote::InvalidTemplate(error.to_string())));
                }
            }
        } else {
            let Some(stored) = stored else {
                return without(None);
            };
            match stored.to_validated() {
                Some(validated) => validated,
                None => return without(Some(ScheduleNote::MalformedStored)),
            }
        };
        let source = ValidatedCourseSchedule {
            auto_assign: false,
            ..source
        };
        match source.try_shifted(days_later) {
            Some(moved) => CopiedSchedule {
                schedule: Some(moved),
                unit_days: days_later,
                note: None,
            },
            None => CopiedSchedule {
                schedule: Some(source),
                unit_days: 0,
                note: Some(ScheduleNote::NotMoved(days_later)),
            },
        }
    }
}

/// The shared schedule of a course's copy ([`Container::copied_schedule`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopiedSchedule {
    /// The schedule the copy is stored with, if any.
    pub schedule: Option<ValidatedCourseSchedule>,
    /// How many days later the copy's units are scheduled than its source's.
    pub unit_days: i64,
    /// What of the source's schedule the copy does not take as it is: for the log.
    pub note: Option<ScheduleNote>,
}

/// Why a course's copy does not take its source's schedule as it is
/// ([`CopiedSchedule::note`]).
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ScheduleNote {
    /// A built-in template's `templateSchedule` is no schedule: the copy has none.
    #[error("the built-in template's templateSchedule is malformed: {0}")]
    MalformedTemplate(String),
    /// A built-in template's `templateSchedule` is refused: the copy has none.
    #[error("the built-in template's templateSchedule is invalid: {0}")]
    InvalidTemplate(String),
    /// The stored schedule is no schedule: the copy has none.
    #[error("the stored course schedule is malformed")]
    MalformedStored,
    /// The schedule cannot be moved by that many days: it keeps its dates.
    #[error("the schedule cannot be moved by {0} days and keeps its dates")]
    NotMoved(i64),
}

/// Moves the days of `blocks`, the copies of a container's blocks: the date values of the
/// cards and the days the views filter dates by, `days` later, by the date properties
/// among `card_properties` ([`move_dates`]); and the shared dates of the units,
/// `unit_days` later ([`CopiedSchedule::unit_days`]). Earlier for a negative number.
pub fn move_copied_days(
    blocks: &mut [Block],
    card_properties: &[CardPropertyDefinition],
    days: i64,
    unit_days: i64,
) {
    let dates = date_property_ids(card_properties);
    for block in blocks {
        move_dates(&mut block.fields, &dates, days);
        if block.block_type == BlockType::Unit {
            shift_unit_scheduled_date(&mut block.fields, unit_days);
        }
    }
}

#[cfg(test)]
mod tests;
