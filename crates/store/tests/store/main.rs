//! Integration tests for `fvoci-store`, exercising the store operations and schema on
//! PostgreSQL.
//!
//! `cargo xtask test` runs them on a PostgreSQL server it starts: each test works in a
//! database of its own, a copy of a template the superuser migrated. The two URLs they
//! need are described in `fvoci_store::testing`.

#![expect(
    clippy::disallowed_methods,
    reason = "integration tests use cross-organization helpers to set up and inspect fixtures"
)]

mod account_deletion;
mod account_erasure;
mod account_erasure_organizations;
mod account_erasure_tokens;
mod ai_attachments;
mod alone;
mod api_tokens;
mod attachment_search;
mod block_reads_and_patches;
mod blocks;
mod blocks_and_deletion;
mod board_forms;
mod board_kinds;
mod board_operations;
mod board_search;
mod board_spreadsheet;
mod boards;
mod boards_and_blocks;
mod body_docs;
mod body_links;
mod body_versions;
mod body_versions_budget;
mod builtin_templates;
mod calendar_feed;
mod card_events;
mod card_hierarchy;
mod card_numbers;
mod card_recurrence;
mod card_room;
mod categories;
mod category_boards;
mod common;
mod confirmed_password;
mod course_exams;
mod course_meetings;
mod course_schedules;
mod courses;
mod diaries;
mod diary_schema;
mod email_change;
mod email_revert;
mod favorites;
mod files;
mod foreign_key_indexes;
mod handles;
mod image_files;
mod instance_role_scope;
mod invitations;
mod last_comments;
mod link_lock_order;
mod lock_gate;
mod loose_objects;
mod notifications;
mod observe;
mod oidc;
mod oidc_audit;
mod oidc_former;
mod oidc_held;
mod oidc_pending;
mod oidc_trial_binding;
mod operator_compliance;
mod operator_password;
mod order;
mod org_admin;
mod org_ai;
mod org_leaving;
mod own_space;
mod page_copies;
mod page_moves;
mod page_trash;
mod pages;
mod password_reset;
mod person_names;
mod postgres_catalog_security;
mod provider_tokens;
mod public_links;
mod reactions;
mod registration;
mod restored_boards;
mod restored_dependencies;
mod revision_sources;
mod revisions;
mod search_outbox;
mod session_origin;
mod sessions;
mod setup;
mod signup_lock_order;
mod signups;
mod subscriptions;
mod table_owner;
mod tenancy;
mod tenancy_sources;
mod tenancy_tables;
mod time_entries;
mod trash;
mod trash_file_race;
mod unit_progress;
mod unit_reviews;
mod user_row_deletion;
mod users;
mod users_at_once;
mod welcome;
mod workspace_graph;
mod workspace_membership;
mod workspace_names;
mod workspaces;
