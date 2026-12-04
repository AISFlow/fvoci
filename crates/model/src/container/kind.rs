//! What a container is for, [`ContainerKind`], and sets of kinds, [`ContainerKinds`].

use std::str::FromStr;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// What a container of a workspace is for: a board holds cards and their views, a wiki
/// holds pages, a diary holds the entries of its days, a course holds chapters and
/// units, and a trip holds travel plans, bookings, expenses and checklists. A container
/// is of one kind from when it is made and never of another.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, utoipa::ToSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum ContainerKind {
    /// A board: cards, their views and their comments.
    #[default]
    Board,
    /// A wiki: a tree of pages.
    Wiki,
    /// A diary: one entry a day ([`crate::DiaryEntry`]). Only a user's own space has
    /// any, and nobody is on one but its owner: it has no members to manage, no link
    /// and no copy.
    Diary,
    /// A course: an outline of chapters and units ([`crate::Unit`]).
    Course,
    /// A trip: a 4-tab travel planner with itinerary stops, bookings, multi-currency
    /// expenses, and pre-departure checklists.
    Trip,
}

impl ContainerKind {
    /// Every kind there is.
    pub const ALL: [Self; 5] = [
        Self::Board,
        Self::Wiki,
        Self::Diary,
        Self::Course,
        Self::Trip,
    ];

    /// Returns the wire and database form.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Board => "board",
            Self::Wiki => "wiki",
            Self::Diary => "diary",
            Self::Course => "course",
            Self::Trip => "trip",
        }
    }
}

impl std::fmt::Display for ContainerKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Error returned when a string names no kind of board.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0:?} is no kind of board")]
pub struct ParseContainerKindError(String);

impl FromStr for ContainerKind {
    type Err = ParseContainerKindError;

    /// Reads the wire and database form ([`ContainerKind::as_str`]), exactly.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.as_str() == text)
            .ok_or_else(|| ParseContainerKindError(text.to_owned()))
    }
}

/// The kinds of container something reaches: a set of [`ContainerKind`]s telling what an
/// operation is for and what a list holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ContainerKinds(u8);

impl ContainerKinds {
    const BOARD: u8 = 1 << 0;
    const WIKI: u8 = 1 << 1;
    const DIARY: u8 = 1 << 2;
    const COURSE: u8 = 1 << 3;
    const TRIP: u8 = 1 << 4;

    /// Boards alone.
    pub const BOARDS: Self = Self(Self::BOARD);
    /// Wikis alone.
    pub const WIKIS: Self = Self(Self::WIKI);
    /// Diaries alone.
    pub const DIARIES: Self = Self(Self::DIARY);
    /// Courses alone.
    pub const COURSES: Self = Self(Self::COURSE);
    /// Trips alone.
    pub const TRIPS: Self = Self(Self::TRIP);
    /// Boards, wikis, courses and trips: what people work on together, with members,
    /// groups and invitations. A diary is its owner's alone and has none of those.
    pub const SHARED: Self = Self(Self::BOARD | Self::WIKI | Self::COURSE | Self::TRIP);
    /// Boards, wikis, courses and trips: what may be shared by a public link or named by
    /// a reference. A diary is never shared or referenced.
    pub const LINKED: Self = Self(Self::BOARD | Self::WIKI | Self::COURSE | Self::TRIP);
    /// Boards, wikis, courses and trips: what may be copied whole (`duplicateContainer`).
    pub const COPIED: Self = Self(Self::BOARD | Self::WIKI | Self::COURSE | Self::TRIP);
    /// Boards, wikis, courses and trips: open containers that whoever works in the
    /// workspace reads and searches without joining.
    pub const OPEN_TO_READ: Self = Self(Self::BOARD | Self::WIKI | Self::COURSE | Self::TRIP);
    /// Every kind: what is the same for any container (the container itself, its files,
    /// its place in the sidebar and in the trash, its archive).
    pub const EVERY: Self =
        Self(Self::BOARD | Self::WIKI | Self::DIARY | Self::COURSE | Self::TRIP);

    const fn bit(kind: ContainerKind) -> u8 {
        match kind {
            ContainerKind::Board => Self::BOARD,
            ContainerKind::Wiki => Self::WIKI,
            ContainerKind::Diary => Self::DIARY,
            ContainerKind::Course => Self::COURSE,
            ContainerKind::Trip => Self::TRIP,
        }
    }

    /// A set of one kind.
    #[must_use]
    pub const fn of(kind: ContainerKind) -> Self {
        Self(Self::bit(kind))
    }

    /// Both sets together.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// The kinds that are in both sets.
    #[must_use]
    pub const fn intersection(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    /// Whether the set holds no kind.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Whether a container of `kind` is among them.
    #[must_use]
    pub const fn holds(self, kind: ContainerKind) -> bool {
        (self.0 & Self::bit(kind)) != 0
    }

    /// The kinds that are among them, in the order of [`ContainerKind::ALL`].
    pub fn iter(self) -> impl Iterator<Item = ContainerKind> {
        ContainerKind::ALL
            .into_iter()
            .filter(move |kind| self.holds(*kind))
    }

    /// The one kind they are, if they are one.
    #[must_use]
    pub const fn only(self) -> Option<ContainerKind> {
        match self.0 {
            Self::BOARD => Some(ContainerKind::Board),
            Self::WIKI => Some(ContainerKind::Wiki),
            Self::DIARY => Some(ContainerKind::Diary),
            Self::COURSE => Some(ContainerKind::Course),
            Self::TRIP => Some(ContainerKind::Trip),
            _ => None,
        }
    }
}

/// The kinds that are `kind` alone: what reaches a board reaches nothing else.
impl From<ContainerKind> for ContainerKinds {
    fn from(kind: ContainerKind) -> Self {
        Self::of(kind)
    }
}
