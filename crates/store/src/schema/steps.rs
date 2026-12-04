//! Ordered schema migration steps.

/// One migration: its version, its name, and its SQL.
pub(crate) struct Step {
    pub(super) version: i64,
    pub(super) description: &'static str,
    pub(super) sql: &'static str,
}

/// Every migration, oldest first. Applied ones are never edited: add a new one.
pub(crate) const STEPS: [Step; 1] = [Step {
    version: 1,
    description: "baseline",
    sql: include_str!("../../schema/postgres/0001_baseline.sql"),
}];

/// A digest of every migration, which stands for the schema they make: builds whose
/// migrations are the same make the same tables. The template of the test databases is
/// named by it ([`crate::testing`]).
#[cfg(feature = "test-util")]
pub(crate) fn digest() -> [u8; 32] {
    use sha2::{Digest as _, Sha256};
    let mut digest = Sha256::new();
    for step in &STEPS {
        digest.update(step.version.to_be_bytes());
        digest.update(step.description.as_bytes());
        digest.update([0]);
        digest.update(step.sql.as_bytes());
        digest.update([0]);
    }
    digest.finalize().into()
}
