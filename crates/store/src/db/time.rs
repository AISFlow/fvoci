//! Times as the two databases keep them: a `timestamptz` on PostgreSQL, the milliseconds
//! since the Unix epoch in an `INTEGER` on SQLite. The model counts the milliseconds,
//! so a time crosses to PostgreSQL through [`PgTime`], which binds and reads them as a
//! `timestamptz` without loss; SQLite takes them as they are.
//!
//! A time either database holds lies in [`EARLIEST_MILLIS`]`..=`[`LATEST_MILLIS`], what
//! a `timestamptz` holds, or is one of its two ends: `i64::MAX`, after every time, is
//! PostgreSQL's `infinity`, and `i64::MIN`, before every time, its `-infinity`, whose
//! binary forms they are. [`super::Time`] refuses any other on both alike, so that the
//! two answer the same.

use sqlx::encode::IsNull;
use sqlx::error::BoxDynError;
use sqlx::postgres::types::Oid;
use sqlx::postgres::{PgArgumentBuffer, PgTypeInfo, PgValueFormat, PgValueRef, Postgres};
use sqlx::{Decode, Encode, Type};

/// The earliest time a `timestamptz` holds: midnight UTC of 24 November 4714 BC, the
/// first day of the Julian days PostgreSQL counts from.
pub(crate) const EARLIEST_MILLIS: i64 = -210_866_803_200_000;

/// The latest time a `timestamptz` holds: the last millisecond of 294276 AD, UTC.
pub(crate) const LATEST_MILLIS: i64 = 9_224_318_015_999_999;

/// Midnight UTC of 1 January 2000, from which PostgreSQL counts the microseconds of a
/// `timestamptz`, in milliseconds since the Unix epoch.
const POSTGRES_EPOCH_MILLIS: i64 = 946_684_800_000;

/// The type `timestamptz` of PostgreSQL, by its fixed identifier (`pg_type.oid`).
const TIMESTAMPTZ: Oid = Oid(1184);

/// Microseconds in a millisecond.
const MICROS_A_MILLI: i64 = 1000;

/// Whether `millis` is a time both databases hold: one of the range of a `timestamptz`,
/// or an end that is no time (`infinity`, `-infinity`).
pub(crate) fn holds(millis: i64) -> bool {
    is_an_end(millis) || (EARLIEST_MILLIS..=LATEST_MILLIS).contains(&millis)
}

/// Whether `value`, milliseconds or microseconds alike, is `infinity` or `-infinity`.
fn is_an_end(value: i64) -> bool {
    value == i64::MAX || value == i64::MIN
}

/// A time bound to or read from a `timestamptz` of PostgreSQL, in milliseconds since the
/// Unix epoch.
///
/// It is sent as PostgreSQL's binary form, the microseconds since 2000 in eight bytes,
/// and read from it: a time PostgreSQL made finer than a millisecond reads as the
/// millisecond it falls in. The two ends of the eight bytes are the two ends of the
/// milliseconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PgTime(pub(crate) i64);

impl Type<Postgres> for PgTime {
    fn type_info() -> PgTypeInfo {
        PgTypeInfo::with_oid(TIMESTAMPTZ)
    }
}

impl Encode<'_, Postgres> for PgTime {
    fn encode_by_ref(&self, buf: &mut PgArgumentBuffer) -> Result<IsNull, BoxDynError> {
        let micros = if is_an_end(self.0) {
            self.0
        } else {
            self.0
                .checked_sub(POSTGRES_EPOCH_MILLIS)
                .and_then(|millis| millis.checked_mul(MICROS_A_MILLI))
                .filter(|_| holds(self.0))
                .ok_or_else(|| format!("{} ms is no time a timestamptz holds", self.0))?
        };
        <i64 as Encode<'_, Postgres>>::encode_by_ref(&micros, buf)
    }

    fn size_hint(&self) -> usize {
        size_of::<i64>()
    }
}

impl Decode<'_, Postgres> for PgTime {
    fn decode(value: PgValueRef<'_>) -> Result<Self, BoxDynError> {
        // A statement with parameters answers in the binary form, and the store binds
        // every value.
        if !matches!(value.format(), PgValueFormat::Binary) {
            return Err("a timestamptz in text, which the store does not ask for".into());
        }
        let micros = <i64 as Decode<'_, Postgres>>::decode(value)?;
        if is_an_end(micros) {
            return Ok(Self(micros));
        }
        Ok(Self(
            micros.div_euclid(MICROS_A_MILLI) + POSTGRES_EPOCH_MILLIS,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{EARLIEST_MILLIS, LATEST_MILLIS, POSTGRES_EPOCH_MILLIS, holds};

    #[test]
    fn the_ends_are_those_of_a_timestamptz() {
        // PostgreSQL's MIN_TIMESTAMP and END_TIMESTAMP (exclusive), in microseconds
        // since 2000: Julian day 0, and 1 January 294277.
        let min_timestamp: i64 = -211_813_488_000_000_000;
        let end_timestamp: i64 = 9_223_371_331_200_000_000;
        assert_eq!(
            EARLIEST_MILLIS,
            min_timestamp / 1000 + POSTGRES_EPOCH_MILLIS
        );
        assert_eq!(
            LATEST_MILLIS,
            end_timestamp / 1000 + POSTGRES_EPOCH_MILLIS - 1
        );
        assert!(holds(0) && holds(EARLIEST_MILLIS) && holds(LATEST_MILLIS));
        assert!(!holds(EARLIEST_MILLIS - 1) && !holds(LATEST_MILLIS + 1));
        assert!(holds(i64::MAX) && holds(i64::MIN), "infinity and -infinity");
    }
}
