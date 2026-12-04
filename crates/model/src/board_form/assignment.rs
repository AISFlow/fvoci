//! Drawing the option a [`RandomAssignment`] sets on a card.

use std::collections::BTreeMap;

use super::{AssignmentStrategy, RandomAssignment};
use crate::{CardPropertyDefinition, PropertyType};

impl RandomAssignment {
    /// Draws the option for the next card from the options the assignment names that
    /// its `select` property still has, with `rolls` as the source of randomness:
    /// `counts` is how many cards each option was drawn for so far, which the
    /// `balanced` strategy draws the least drawn of. `None` if the property is gone or
    /// none of the options is left, or if `rolls` ends before a draw is made.
    #[must_use]
    pub fn choose(
        &self,
        counts: &BTreeMap<String, u64>,
        definitions: &[CardPropertyDefinition],
        rolls: impl Iterator<Item = u64>,
    ) -> Option<&str> {
        let definition = definitions.iter().find(|definition| {
            definition.id == self.property_id && definition.property_type == PropertyType::Select
        })?;
        let live: Vec<&str> = self
            .option_ids
            .iter()
            .filter(|id| definition.options.iter().any(|option| option.id == **id))
            .map(String::as_str)
            .collect();
        let drawn = |id: &str| counts.get(id).copied().unwrap_or_default();
        let candidates: Vec<&str> = match self.strategy {
            AssignmentStrategy::Uniform => live,
            AssignmentStrategy::Balanced => {
                let least = live.iter().map(|id| drawn(id)).min()?;
                live.into_iter().filter(|id| drawn(id) == least).collect()
            }
        };
        let index = pick_index(candidates.len(), rolls)?;
        candidates.get(index).copied()
    }
}

/// An index below `len`, each as likely as another, from the first roll of `rolls`
/// that falls below the largest multiple of `len` a `u64` holds: the rolls above it are
/// passed over, so no index is favoured as the remainder of a division would favour
/// the low ones. `None` if `len` is zero or `rolls` ends first.
#[must_use]
pub fn pick_index(len: usize, rolls: impl Iterator<Item = u64>) -> Option<usize> {
    let count = u64::try_from(len).ok().filter(|count| *count > 0)?;
    let limit = u64::MAX - u64::MAX % count;
    rolls
        .take(64)
        .find(|roll| *roll < limit)
        .and_then(|roll| usize::try_from(roll % count).ok())
}
