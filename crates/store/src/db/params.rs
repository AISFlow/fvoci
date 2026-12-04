//! The values bound to the placeholders of a statement ([`Param`]), and identifiers
//! ([`Id`], [`OptId`]) and times ([`Time`], [`OptTime`]), which bind as the database
//! keeps them ([`Bound`]).

use fvoci_model::is_id;
use sqlx::types::Uuid;

use crate::error::StoreError;

/// A query parameter.
#[derive(Debug, Clone)]
pub(crate) enum Param {
    Text(String),
    Int(i64),
    Float(f64),
    Bool(bool),
    /// JSON text bound to a `jsonb` column.
    Jsonb(String),
    /// An identifier, bound to a `uuid` column. `None` binds `NULL`.
    Id(Option<Uuid>),
    /// JSON text for a `jsonb` column that may be `NULL`. `None` binds `NULL`.
    OptJsonb(Option<String>),
    /// A floating-point number that may be `NULL`.
    OptFloat(Option<f64>),
    /// An integer that may be `NULL`.
    OptInt(Option<i64>),
    /// Text that may be `NULL`.
    OptText(Option<String>),
    /// Bytes, bound to a `bytea` column.
    Bytes(Vec<u8>),
    /// A time in milliseconds since the Unix epoch, bound to a `timestamptz` column.
    /// Made by [`Time`].
    Time(i64),
    /// A time that may be `NULL`, as [`Self::Time`]. Made by [`OptTime`].
    OptTime(Option<i64>),
}

/// An identifier as a query parameter.
///
/// The value is whatever a caller was given: text that is not an identifier (see
/// [`fvoci_model::is_id`]) names nothing. A statement that reads then finds no row
/// under it, and one that writes is refused with [`StoreError::InvalidId`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct Id<'a>(pub(crate) &'a str);

/// A reference that may be absent, as a query parameter: the empty string binds `NULL`,
/// anything else is bound as [`Id`] binds it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct OptId<'a>(pub(crate) &'a str);

/// A time as a query parameter: the milliseconds since the Unix epoch, bound to a
/// `timestamptz` column.
///
/// `i64::MAX` and `i64::MIN`, after and before every time, are PostgreSQL's `infinity`
/// and `-infinity`. Any other time it does not hold (outside
/// [`super::time::EARLIEST_MILLIS`]`..=`[`super::time::LATEST_MILLIS`]) is refused:
/// the statement does not run, and
/// [`StoreError::TimeOutOfRange`] says which.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Time(pub(crate) i64);

/// A time that may be absent, as a query parameter: `None` binds `NULL`, a time is bound
/// as [`Time`] binds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OptTime(pub(crate) Option<i64>);

/// A parameter of a statement, and whether it carried text that is no identifier where
/// one was needed, or a time that no database holds.
#[derive(Debug, Clone)]
pub(crate) struct Bound {
    pub(super) param: Param,
    pub(super) invalid_id: Option<String>,
    pub(super) invalid_time: Option<i64>,
}

impl<T: Into<Param>> From<T> for Bound {
    fn from(value: T) -> Self {
        Self {
            param: value.into(),
            invalid_id: None,
            invalid_time: None,
        }
    }
}

impl From<Time> for Bound {
    fn from(Time(millis): Time) -> Self {
        Self::from(OptTime(Some(millis)))
    }
}

impl From<OptTime> for Bound {
    fn from(OptTime(millis): OptTime) -> Self {
        match millis {
            Some(millis) if !super::time::holds(millis) => Self {
                // Never sent: the statement is refused for it.
                param: Param::OptTime(None),
                invalid_id: None,
                invalid_time: Some(millis),
            },
            Some(millis) => Self {
                param: Param::Time(millis),
                invalid_id: None,
                invalid_time: None,
            },
            None => Self {
                param: Param::OptTime(None),
                invalid_id: None,
                invalid_time: None,
            },
        }
    }
}

impl From<Id<'_>> for Bound {
    fn from(id: Id<'_>) -> Self {
        // Read once: what is bound, and whether the text was an identifier at all.
        let parsed = id.parsed();
        Self {
            param: Param::Id(Some(parsed.unwrap_or_else(Uuid::nil))),
            invalid_id: parsed.is_none().then(|| id.0.to_owned()),
            invalid_time: None,
        }
    }
}

impl Id<'_> {
    /// The identifier, if the text is one ([`fvoci_model::is_id`]).
    fn parsed(self) -> Option<Uuid> {
        Some(self.0)
            .filter(|text| is_id(text))
            .and_then(|text| Uuid::try_parse(text).ok())
    }

    /// The identifier as it is bound, by a statement and by a checked read alike: the
    /// nil identifier for text that is none. No row has it: it is no identifier itself,
    /// so no write stores it, and a query bound to it matches nothing.
    pub(crate) fn uuid(self) -> Uuid {
        self.parsed().unwrap_or_else(Uuid::nil)
    }
}

impl From<&Id<'_>> for Bound {
    fn from(id: &Id<'_>) -> Self {
        Self::from(*id)
    }
}

impl From<OptId<'_>> for Bound {
    fn from(OptId(text): OptId<'_>) -> Self {
        if text.is_empty() {
            Self {
                param: Param::Id(None),
                invalid_id: None,
                invalid_time: None,
            }
        } else {
            Self::from(Id(text))
        }
    }
}

impl From<&str> for Param {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<&String> for Param {
    fn from(value: &String) -> Self {
        Self::Text(value.clone())
    }
}

impl From<String> for Param {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<i64> for Param {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

impl From<f64> for Param {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}

impl From<bool> for Param {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl Param {
    /// A JSON value for a `jsonb` column that may be `NULL`: `None` binds `NULL`.
    pub(crate) fn opt_jsonb<T: serde::Serialize>(value: Option<&T>) -> Result<Self, StoreError> {
        Ok(Self::OptJsonb(value.map(to_json_text).transpose()?))
    }

    /// A JSON value for a `jsonb` column.
    pub(crate) fn jsonb(value: &impl serde::Serialize) -> Result<Self, StoreError> {
        Ok(Self::Jsonb(to_json_text(value)?))
    }
}

pub(crate) fn to_json_text(value: &impl serde::Serialize) -> Result<String, StoreError> {
    serde_json::to_string(value).map_err(|error| StoreError::Corrupt {
        column: "(parameter)",
        reason: error.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::super::time::{EARLIEST_MILLIS, LATEST_MILLIS};
    use super::{Bound, OptTime, Param, Time};

    /// A time the database does not hold is caught as it is bound, and never sent: the
    /// statement is refused for it. A time it holds, and the two ends that are no
    /// time, are bound as they are.
    #[test]
    fn a_time_no_database_holds_is_caught_as_it_is_bound() {
        for millis in [
            EARLIEST_MILLIS - 1,
            LATEST_MILLIS + 1,
            i64::MIN + 1,
            i64::MAX - 1,
        ] {
            for bound in [
                Bound::from(Time(millis)),
                Bound::from(OptTime(Some(millis))),
            ] {
                assert_eq!(bound.invalid_time, Some(millis), "{millis} is refused");
                assert!(
                    matches!(bound.param, Param::OptTime(None)),
                    "{millis} is not sent"
                );
            }
        }
        for millis in [0, -1, EARLIEST_MILLIS, LATEST_MILLIS, i64::MIN, i64::MAX] {
            for bound in [
                Bound::from(Time(millis)),
                Bound::from(OptTime(Some(millis))),
            ] {
                assert_eq!(bound.invalid_time, None, "{millis} is held");
                assert!(
                    matches!(bound.param, Param::Time(sent) if sent == millis),
                    "{millis} is sent as it is"
                );
            }
        }
        let none = Bound::from(OptTime(None));
        assert_eq!(none.invalid_time, None, "no time is NULL");
        assert!(matches!(none.param, Param::OptTime(None)));
    }
}
