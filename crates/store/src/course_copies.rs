//! Copying a course whole (`duplicateContainer` for `ContainerKind::Course`).
//!
//! Copies the course container, its live chapters and units (preserving hierarchy,
//! sibling order, bodies, study `amount`/`amountUnit`, and shared `scheduledDate`),
//! remaps internal `[[` body references to the copied units, and copies the course's
//! shared schedule (`course_schedules`, or a built-in course template's example schedule
//! shifted to the copier's day).
//!
//! Personal learner data (`unit_progress`: completion, `last_position`, personal
//! `planned_date`), comments, trashed units, body versions, subscriptions, notifications,
//! other members, access groups, and public links are never copied.

use fvoci_model::{
    BlockError, BlockType, Container, ContainerCopy, ContainerKind, ContainerMember,
    ContainersAndBlocks, CopyTitle, CourseLimits, renew_containers_and_blocks_ids,
};

use crate::blocks::{BlockFilter, CopyChanges, CopyTitles};
use crate::containers_and_blocks::{NewContainers, create_whole};
use crate::db::Scope;
use crate::file_refs::NewBodyFiles;
use crate::{Store, StoreError, blocks, containers, course_schedules, workspace_membership};
use fvoci_model::DuplicateAs;

impl Store {
    /// Copies a course (or course template) with its live chapters, units, study amounts,
    /// shared unit dates, and shared `course_schedules` under fresh identifiers.
    ///
    /// Built-in course templates are read without taking a write lock (compatible with
    /// PostgreSQL read-only template RLS), have their template marks stripped via `changes`,
    /// and have both their example schedule and unit `scheduledDate` values shifted by
    /// `changes.days_later` days.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if there is no such course or `to_workspace` is
    /// outside this organization, [`StoreError::InvalidBlock`] if the course exceeds
    /// [`CourseLimits`], and [`StoreError::Database`] if a statement fails.
    pub async fn duplicate_course(
        &self,
        course_id: &str,
        user_id: &str,
        to_workspace: Option<&str>,
        duplicate_as: DuplicateAs,
        titles: &CopyTitles,
        changes: CopyChanges<'_>,
    ) -> Result<(ContainersAndBlocks, Vec<ContainerMember>), StoreError> {
        self.transaction(async |scope| {
            duplicate_course(
                scope,
                course_id,
                user_id,
                to_workspace,
                duplicate_as,
                titles,
                changes,
            )
            .await
        })
        .await
    }
}

async fn duplicate_course(
    scope: &mut Scope<'_>,
    course_id: &str,
    user_id: &str,
    to_workspace: Option<&str>,
    duplicate_as: DuplicateAs,
    titles: &CopyTitles,
    changes: CopyChanges<'_>,
) -> Result<(ContainersAndBlocks, Vec<ContainerMember>), StoreError> {
    let mut container = load_source_course(scope, course_id).await?;
    let is_builtin = container.is_builtin;
    // A built-in template's schedule is its example: an organization reads the stored
    // schedules of its own courses only (`course_schedules`).
    let stored = if is_builtin {
        None
    } else {
        let org = scope.org()?;
        course_schedules::fetch_course_schedule(scope, &container.id, org).await?
    };
    let schedule = container.copied_schedule(stored.as_ref(), changes.days_later);
    if let Some(note) = &schedule.note {
        tracing::warn!(
            course_id = %container.id,
            days_later = changes.days_later,
            %note,
            "the course is copied without its schedule as it stands"
        );
    }
    container.make_copy(&ContainerCopy {
        by: user_id,
        made_as: duplicate_as,
        without_properties: changes.without_properties,
        title: CopyTitle::Ruled {
            copy_of: titles.copy_of,
            new_template: titles.new_template,
        },
    });
    if is_builtin && to_workspace.is_none() {
        return Err(StoreError::not_found("workspace"));
    }
    if let Some(workspace_id) = to_workspace {
        if !workspace_membership::is_workspace_here(scope, workspace_id).await? {
            return Err(StoreError::not_found("workspace"));
        }
        workspace_id.clone_into(&mut container.workspace_id);
    }

    let mut blocks: Vec<_> = blocks::get_blocks(scope, &BlockFilter::container(course_id))
        .await?
        .into_iter()
        .filter(|block| matches!(block.block_type, BlockType::Chapter | BlockType::Unit))
        .collect();
    check_course_block_limits(course_id, &blocks, CourseLimits::DEFAULT)?;
    let days = changes.days_later;
    fvoci_model::move_copied_days(
        &mut blocks,
        &container.card_properties,
        days,
        schedule.unit_days,
    );

    let mut copies = renew_containers_and_blocks_ids(ContainersAndBlocks {
        containers: vec![container],
        blocks,
    });
    let made = NewContainers::whole(&mut copies).body_files(NewBodyFiles::Unchecked);
    let members = create_whole(scope, made, user_id).await?;

    if let (Some(schedule), Some(new_course)) = (schedule.schedule, copies.containers.first()) {
        let org = scope.org()?;
        course_schedules::upsert_schedule_row(scope, &new_course.id, &schedule, org).await?;
    }

    Ok((copies, members))
}

/// Loads the source course container, taking a row lock only for non-builtin courses
/// because PostgreSQL RLS grants SELECT-only access to built-in system templates.
async fn load_source_course(
    scope: &mut Scope<'_>,
    course_id: &str,
) -> Result<Container, StoreError> {
    let not_found = || StoreError::not_found(format_args!("course ID={course_id}"));
    let container = containers::get_container(scope, course_id).await?;
    if container.kind != ContainerKind::Course {
        return Err(not_found());
    }
    if container.is_builtin {
        return Ok(container);
    }
    if containers::lock_container_of_kind(scope, course_id).await? != Some(ContainerKind::Course) {
        return Err(not_found());
    }
    containers::get_container(scope, course_id).await
}

fn check_course_block_limits(
    course_id: &str,
    blocks: &[fvoci_model::Block],
    limits: CourseLimits,
) -> Result<(), StoreError> {
    let chapters = blocks
        .iter()
        .filter(|block| block.block_type == BlockType::Chapter)
        .count();
    if usize::try_from(limits.chapters).is_ok_and(|max| chapters > max) {
        return Err(StoreError::InvalidBlock {
            id: course_id.to_owned(),
            source: BlockError::TooManyChapters {
                limit: limits.chapters,
            },
        });
    }
    let units = blocks
        .iter()
        .filter(|block| block.block_type == BlockType::Unit)
        .count();
    if usize::try_from(limits.units).is_ok_and(|max| units > max) {
        return Err(StoreError::InvalidBlock {
            id: course_id.to_owned(),
            source: BlockError::TooManyUnits {
                limit: limits.units,
            },
        });
    }
    Ok(())
}
