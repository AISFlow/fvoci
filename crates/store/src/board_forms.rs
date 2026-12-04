//! The intake forms of boards (`board_forms`): what a board's admins set, and the
//! cards whoever holds a form's address sends.
//!
//! Every write of a form holds its board first ([`containers::lock_container_of_kind`]),
//! as every write of a card does, and so does every change of the board's properties,
//! which updates the board's row: what a form asks is checked against the board's
//! properties as they are while it is stored, and a card a form sends is checked
//! against the form, the board's properties and the organization's policy as they are
//! while it is stored, with the form's count of cards, in one transaction. Which form an
//! address opens, before its organization is known, is asked in [`crate::directory`].

use fvoci_model::{
    Block, BoardForm, BoardFormPatch, BoardFormSettings, Card, Container, ContainerKind,
    FORMS_PER_BOARD, FormSubmission, RefusalReason, Refusals,
};
use serde_json::Value;
use subtle::ConstantTimeEq as _;

use crate::Store;
use crate::blocks::insert_blocks;
use crate::card_room;
use crate::containers;
use crate::db::{Id, OptId, Param, Row, Scope, Time};
use crate::directory::IN_USE;
use crate::error::StoreError;
use crate::file_refs::NewBodyFiles;
use crate::notification_noting::Telling;

/// The columns of a form, in the order [`form_of_row`] reads them.
const FORM_COLUMNS: &str = "id, container_id, token, title, description, enabled, \
     submit_label, thank_you_message, title_field_label, fields, default_properties, \
     consent_required, consent_text, random_assignment, assignment_counts, \
     submission_count, created_by, created_at, updated_at";

/// What is sent to a form, as [`Store::submit_board_form`] checks it and stores its card.
pub struct FormCard<'a, R> {
    /// The form, by its identifier.
    pub form_id: &'a str,
    /// The board the form was found on.
    pub container_id: &'a str,
    /// The token the card came with: the form takes it only while it is the form's.
    pub token: &'a str,
    /// What was sent.
    pub submission: &'a FormSubmission,
    /// The identifier of the card it makes.
    pub card_id: &'a str,
    /// When it was sent, in milliseconds since the Unix epoch.
    pub at: i64,
    /// The source of randomness the form's assignment draws from.
    pub rolls: R,
}

impl<R> std::fmt::Debug for FormCard<'_, R> {
    /// Leaves out the token, what was sent and the source of randomness.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FormCard")
            .field("form_id", &self.form_id)
            .field("container_id", &self.container_id)
            .field("card_id", &self.card_id)
            .finish_non_exhaustive()
    }
}

/// The card a form took ([`Store::submit_board_form`]).
#[derive(Debug)]
pub struct FormTaken {
    /// The card, as stored.
    pub card: Block,
    /// The other cards of the board that the write numbered anew.
    pub renumbered: Vec<Block>,
    /// The workspace of the board.
    pub workspace_id: String,
    /// What the form shows once it was sent, as it was when the card was taken.
    pub thank_you_message: String,
}

impl Store {
    /// The forms of a board, the oldest first.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails.
    pub async fn board_forms(&self, container_id: &str) -> Result<Vec<BoardForm>, StoreError> {
        self.with_conn(async |scope| {
            let mut sql = scope.sql([
                "SELECT ",
                FORM_COLUMNS,
                " FROM board_forms WHERE container_id = ",
            ]);
            sql.bind(Id(container_id)).push(" ORDER BY created_at, id");
            let rows = scope.fetch_all(sql).await?;
            rows.iter().map(form_of_row).collect()
        })
        .await
    }

    /// A form of a board; `None` if the board has no such form.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::Database`] if the query fails.
    pub async fn board_form(
        &self,
        container_id: &str,
        form_id: &str,
    ) -> Result<Option<BoardForm>, StoreError> {
        self.with_conn(async |scope| find_form(scope, container_id, form_id).await)
            .await
    }

    /// Stores a new form of a board, `form.board_id`, whose settings are checked against
    /// the board's properties as it is held.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if there is no such board, or it is a template;
    /// [`StoreError::Refused`] for settings that do not fit the board
    /// ([`BoardFormSettings::check`]) or a board that has [`FORMS_PER_BOARD`] forms.
    pub async fn create_board_form(&self, form: &BoardForm) -> Result<BoardForm, StoreError> {
        self.transaction(async |scope| {
            let definitions = hold_board(scope, &form.board_id).await?.card_properties;
            form.settings.check(&definitions)?;
            let mut sql = scope.sql("SELECT count(*) FROM board_forms WHERE container_id = ");
            sql.bind(Id(&form.board_id));
            let held: i64 = scope.first(sql).await?.unwrap_or_default();
            if usize::try_from(held).unwrap_or(usize::MAX) >= FORMS_PER_BOARD {
                let mut refused = Refusals::new();
                refused.refuse_at(
                    "",
                    RefusalReason::TooLong,
                    format!("a board has at most {FORMS_PER_BOARD} forms"),
                );
                return Err(refused.into());
            }
            insert_form(scope, form).await?;
            find_form(scope, &form.board_id, &form.id)
                .await?
                .ok_or_else(|| StoreError::not_found(format_args!("form ID={}", form.id)))
        })
        .await
    }

    /// Changes the settings of a form of a board as `patch` says, checked against the
    /// board's properties as it is held. A patch that only turns the form on or off is
    /// not checked: what the form had stays as it was, even where a property it named
    /// went since. Any other is laid over what the form had less what no longer fits the
    /// board ([`BoardFormSettings::pruned`]), so that only what it sends is refused. A
    /// form whose assignment is of another property than before, or is taken away,
    /// starts counting its draws anew.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the board has no such form, and
    /// [`StoreError::Refused`] for settings that do not fit the board.
    pub async fn update_board_form(
        &self,
        container_id: &str,
        form_id: &str,
        patch: BoardFormPatch,
    ) -> Result<BoardForm, StoreError> {
        self.transaction(async |scope| {
            let definitions = hold_board(scope, container_id).await?.card_properties;
            let form = find_form(scope, container_id, form_id)
                .await?
                .ok_or_else(|| StoreError::not_found(format_args!("form ID={form_id}")))?;
            let turns_only = BoardFormPatch {
                enabled: patch.enabled,
                ..BoardFormPatch::default()
            } == patch;
            let settings = if turns_only {
                form.settings.clone().patched(patch)
            } else {
                let settings = form.settings.clone().pruned(&definitions).patched(patch);
                settings.check(&definitions)?;
                settings
            };
            write_settings(scope, form_id, &settings, &form.settings).await?;
            find_form(scope, container_id, form_id)
                .await?
                .ok_or_else(|| StoreError::not_found(format_args!("form ID={form_id}")))
        })
        .await
    }

    /// Gives a form of a board `token` as its new token: the address the form had opens
    /// nothing from then on.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the board has no such form.
    pub async fn set_board_form_token(
        &self,
        container_id: &str,
        form_id: &str,
        token: &str,
    ) -> Result<BoardForm, StoreError> {
        self.transaction(async |scope| {
            hold_board(scope, container_id).await?;
            let mut sql = scope.sql("UPDATE board_forms SET token = ");
            sql.bind(token)
                .push_bind(", updated_at = ", Time(scope.now_millis()))
                .push_bind(" WHERE id = ", Id(form_id))
                .push_bind(" AND container_id = ", Id(container_id));
            if scope.execute(sql).await? == 0 {
                return Err(StoreError::not_found(format_args!("form ID={form_id}")));
            }
            find_form(scope, container_id, form_id)
                .await?
                .ok_or_else(|| StoreError::not_found(format_args!("form ID={form_id}")))
        })
        .await
    }

    /// Deletes a form of a board: its address opens nothing from then on. The cards it
    /// made stay on the board.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the board has no such form.
    pub async fn delete_board_form(
        &self,
        container_id: &str,
        form_id: &str,
    ) -> Result<(), StoreError> {
        self.transaction(async |scope| {
            hold_board(scope, container_id).await?;
            let mut sql = scope.sql("DELETE FROM board_forms WHERE id = ");
            sql.bind(Id(form_id))
                .push_bind(" AND container_id = ", Id(container_id));
            if scope.execute(sql).await? == 0 {
                return Err(StoreError::not_found(format_args!("form ID={form_id}")));
            }
            Ok(())
        })
        .await
    }

    /// Checks what is sent to a form and stores the card it makes, made by nobody, with
    /// the option its assignment draws for it, and counts it as the form's, in one
    /// transaction; and returns it as stored with the other cards of the board the
    /// write numbered anew.
    ///
    /// Everything is read again in the transaction with the board held: the form takes
    /// the card only while it is on the board, takes cards, still has the token the
    /// card came with, and its organization is one that people work in together, in
    /// use, with its public links on. The answers are checked against the form's
    /// settings and the board's properties as they are then, and the card is made of
    /// those: what changed after the address was read is what counts.
    ///
    /// # Errors
    ///
    /// Returns [`StoreError::NotFound`] if the form takes no card under the token,
    /// [`StoreError::Refused`] with every member of the submission that is refused, and
    /// what [`Store::insert_blocks`] returns for the card.
    pub async fn submit_board_form<R>(
        &self,
        submitted: FormCard<'_, R>,
    ) -> Result<FormTaken, StoreError>
    where
        R: Iterator<Item = u64> + Send,
    {
        let FormCard {
            form_id,
            container_id,
            token,
            submission,
            card_id,
            at,
            rolls,
        } = submitted;
        self.transaction(async |scope| {
            let board = hold_board(scope, container_id).await?;
            let definitions = &board.card_properties;
            let form = taking_form(scope, container_id, form_id, token).await?;
            let made = Card {
                id: card_id.to_owned(),
                board_id: container_id.to_owned(),
                created_at: at,
                updated_at: at,
                ..Card::default()
            };
            let mut card = submission.card(&form.settings, definitions, made)?;
            let mut counts = form.assignment_counts;
            if let Some(assignment) = &form.settings.random_assignment
                && let Some(option) = assignment.choose(&counts, definitions, rolls)
            {
                card.properties.insert(
                    assignment.property_id.clone(),
                    Value::String(option.to_owned()),
                );
                *counts.entry(option.to_owned()).or_default() += 1;
            }
            let mut sql = scope.sql(
                "UPDATE board_forms SET submission_count = submission_count + 1, \
                 assignment_counts = ",
            );
            sql.bind(Param::jsonb(&counts)?)
                .push_bind(" WHERE id = ", Id(form_id));
            scope.execute(sql).await?;
            let mut blocks = [Block::from(card)];
            let telling = Telling::of(scope);
            insert_blocks(scope, &mut blocks, "", NewBodyFiles::Recorded, telling).await?;
            let renumbered = card_room::take_renumbered(scope, [blocks[0].id.as_str()]).await?;
            let [card] = blocks;
            Ok(FormTaken {
                card,
                renumbered,
                workspace_id: board.workspace_id,
                thank_you_message: form.settings.thank_you_message,
            })
        })
        .await
    }
}

/// Holds the board `container_id`, as every write of a card does, and returns it as it
/// is then: a form is only of a board that is no template.
async fn hold_board(scope: &mut Scope<'_>, container_id: &str) -> Result<Container, StoreError> {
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

/// The form of the board that takes cards under `token`, as it is with the board held,
/// in an organization that people work in together, in use, with its public links on;
/// [`StoreError::NotFound`] for any other. Every write of a form holds the board first,
/// so what is read is not changed before the transaction ends; a change of the
/// organization's policy after it is read is one made after the card was taken.
async fn taking_form(
    scope: &mut Scope<'_>,
    container_id: &str,
    form_id: &str,
    token: &str,
) -> Result<BoardForm, StoreError> {
    let mut sql = scope.sql([
        "SELECT ",
        FORM_COLUMNS,
        " FROM board_forms AS f WHERE f.id = ",
    ]);
    sql.bind(Id(form_id))
        .push_bind(" AND f.container_id = ", Id(container_id))
        .push(
            " AND EXISTS (SELECT 1 FROM containers AS b \
             JOIN workspaces AS t ON t.id = b.workspace_id \
             JOIN organizations AS o ON o.id = t.org_id WHERE b.id = f.container_id",
        )
        .push_bind(" AND o.kind = ", "shared")
        .push_bind(" AND o.public_links = ", true)
        .push(IN_USE)
        .push(&scope.same_organization(&[("f", "b"), ("b", "t")]))
        .push(")");
    let form = scope
        .fetch_optional(sql)
        .await?
        .as_ref()
        .map(form_of_row)
        .transpose()?;
    form.filter(|form| {
        let held: bool = form.token.as_bytes().ct_eq(token.as_bytes()).into();
        held && form.settings.enabled
    })
    .ok_or_else(|| StoreError::not_found(format_args!("form ID={form_id}")))
}

async fn insert_form(scope: &mut Scope<'_>, form: &BoardForm) -> Result<(), StoreError> {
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
async fn write_settings(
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

async fn find_form(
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

fn form_of_row(row: &Row) -> Result<BoardForm, StoreError> {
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
