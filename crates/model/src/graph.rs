//! The knowledge graph of a workspace (`GET /w/{workspaceId}/graph`): the boards, wikis
//! and courses a reader reads there, the cards, pages and units on them, and what links
//! them: what their bodies name ([`GraphEdgeKind::BodyLink`]) and what a card relation
//! of a card names ([`GraphEdgeKind::CardRelation`]).
//!
//! A diary or a trip is never in it, nor is anything of a container the reader does not
//! read: a node is what the reader is told of anyway, and an edge is between two such
//! nodes.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::block::BlockType;
use crate::container::ContainerKind;
use crate::relation::RelationKind;

/// How many nodes a graph has at most when the request does not say.
pub const GRAPH_DEFAULT_LIMIT: usize = 250;

/// The most nodes a graph has: a request for more is refused.
pub const GRAPH_MAX_LIMIT: usize = 500;

/// What a node of the graph is.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    utoipa::ToSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum GraphNodeKind {
    /// A board.
    Board,
    /// A card of a board.
    Card,
    /// A wiki.
    Wiki,
    /// A page of a wiki.
    Page,
    /// A course.
    Course,
    /// A unit of a course.
    Unit,
}

impl GraphNodeKind {
    /// Every kind of node, in wire order.
    pub const ALL: [Self; 6] = [
        Self::Board,
        Self::Card,
        Self::Wiki,
        Self::Page,
        Self::Course,
        Self::Unit,
    ];

    /// The wire spelling.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Board => "board",
            Self::Card => "card",
            Self::Wiki => "wiki",
            Self::Page => "page",
            Self::Course => "course",
            Self::Unit => "unit",
        }
    }

    /// The node a container of `kind` is; none for a diary or a trip, which no graph
    /// shows.
    #[must_use]
    pub const fn of_container(kind: ContainerKind) -> Option<Self> {
        match kind {
            ContainerKind::Board => Some(Self::Board),
            ContainerKind::Wiki => Some(Self::Wiki),
            ContainerKind::Course => Some(Self::Course),
            ContainerKind::Diary | ContainerKind::Trip => None,
        }
    }

    /// The node a block of `block_type` is: a card, a page or a unit, and nothing else.
    #[must_use]
    pub const fn of_block(block_type: BlockType) -> Option<Self> {
        match block_type {
            BlockType::Card => Some(Self::Card),
            BlockType::Page => Some(Self::Page),
            BlockType::Unit => Some(Self::Unit),
            _ => None,
        }
    }

    /// The kind of the container a node of this kind is, or is on.
    #[must_use]
    pub const fn container_kind(self) -> GraphContainerKind {
        match self {
            Self::Board | Self::Card => GraphContainerKind::Board,
            Self::Wiki | Self::Page => GraphContainerKind::Wiki,
            Self::Course | Self::Unit => GraphContainerKind::Course,
        }
    }

    /// The type of the blocks of this kind; none for a container.
    #[must_use]
    pub const fn block_type(self) -> Option<BlockType> {
        match self {
            Self::Card => Some(BlockType::Card),
            Self::Page => Some(BlockType::Page),
            Self::Unit => Some(BlockType::Unit),
            Self::Board | Self::Wiki | Self::Course => None,
        }
    }

    /// The bit of this kind in a [`GraphKinds`]: one of its own for each kind.
    const fn bit(self) -> u8 {
        match self {
            Self::Board => 1,
            Self::Card => 1 << 1,
            Self::Wiki => 1 << 2,
            Self::Page => 1 << 3,
            Self::Course => 1 << 4,
            Self::Unit => 1 << 5,
        }
    }
}

impl fmt::Display for GraphNodeKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The kind of a container a graph shows: a [`ContainerKind`] other than a diary or a
/// trip, which no graph names, so that no node can say it is of one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum GraphContainerKind {
    /// A board.
    Board,
    /// A wiki.
    Wiki,
    /// A course.
    Course,
}

impl GraphContainerKind {
    /// The kind a graph shows a container of `kind` as; none for a diary or a trip.
    #[must_use]
    pub const fn of(kind: ContainerKind) -> Option<Self> {
        match kind {
            ContainerKind::Board => Some(Self::Board),
            ContainerKind::Wiki => Some(Self::Wiki),
            ContainerKind::Course => Some(Self::Course),
            ContainerKind::Diary | ContainerKind::Trip => None,
        }
    }
}

/// A word of `kinds` that names no kind of node.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{0:?} is no kind of graph node: kinds are board, card, wiki, page, course and unit")]
pub struct ParseGraphNodeKindError(String);

impl FromStr for GraphNodeKind {
    type Err = ParseGraphNodeKindError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.as_str() == text)
            .ok_or_else(|| ParseGraphNodeKindError(text.to_owned()))
    }
}

/// The kinds of node a graph is asked for: a set of [`GraphNodeKind`]s.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GraphKinds(u8);

impl GraphKinds {
    /// Every kind of node.
    pub const ALL: Self = Self(0b11_1111);

    /// Whether the set holds `kind`.
    #[must_use]
    pub const fn contains(self, kind: GraphNodeKind) -> bool {
        self.0 & kind.bit() != 0
    }

    /// Whether the graph shows anything of a container of `kind`: the container, or
    /// what is on it.
    #[must_use]
    pub fn reaches(self, kind: ContainerKind) -> bool {
        GraphContainerKind::of(kind).is_some_and(|kind| {
            GraphNodeKind::ALL
                .into_iter()
                .any(|node| self.contains(node) && node.container_kind() == kind)
        })
    }

    /// The types of the blocks the set holds, in wire order.
    #[must_use]
    pub fn block_types(self) -> Vec<BlockType> {
        GraphNodeKind::ALL
            .into_iter()
            .filter(|kind| self.contains(*kind))
            .filter_map(GraphNodeKind::block_type)
            .collect()
    }
}

impl Default for GraphKinds {
    fn default() -> Self {
        Self::ALL
    }
}

impl FromIterator<GraphNodeKind> for GraphKinds {
    fn from_iter<I: IntoIterator<Item = GraphNodeKind>>(kinds: I) -> Self {
        Self(kinds.into_iter().fold(0, |set, kind| set | kind.bit()))
    }
}

impl FromStr for GraphKinds {
    type Err = ParseGraphNodeKindError;

    /// Reads a comma-separated list of kinds (`board,card`); an empty one is every kind.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text.trim().is_empty() {
            return Ok(Self::ALL);
        }
        text.split(',')
            .map(|word| word.trim().parse::<GraphNodeKind>())
            .collect()
    }
}

/// What an edge of the graph stands for.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    utoipa::ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum GraphEdgeKind {
    /// The body of the source, or of a comment on it, names the target: by a
    /// reference, or by a board view of one of the target board's views.
    BodyLink,
    /// A card relation of the source card names the target card.
    CardRelation,
}

/// A node of the graph: a board, a wiki or a course, or a card, a page or a unit on one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GraphNode {
    /// The identifier of the container or of the block.
    pub id: String,
    /// What it is.
    pub kind: GraphNodeKind,
    /// Its title; empty for one without.
    pub title: String,
    /// The board, wiki or course it is, or is on: for a container, its own identifier.
    pub container_id: String,
    /// The title of that container.
    pub container_title: String,
    /// The kind of that container: never a diary or a trip.
    pub container_kind: GraphContainerKind,
    /// How many edges of this graph start or end at it.
    pub degree: u32,
}

/// An edge of the graph, between two of its nodes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GraphEdge {
    /// The node that links: whose body names, or whose card relation does.
    pub source_id: String,
    /// The node linked to.
    pub target_id: String,
    /// What the edge stands for.
    pub kind: GraphEdgeKind,
    /// The dependency kind of a card relation; absent for a body link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    pub relation_kind: Option<RelationKind>,
}

/// The knowledge graph of a workspace as the reader is told of it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceGraph {
    /// The nodes: the most linked first.
    pub nodes: Vec<GraphNode>,
    /// The edges between the nodes, each once.
    pub edges: Vec<GraphEdge>,
    /// Whether there was more to show than the limit let in: a narrower graph (a
    /// container, fewer kinds) shows more of what is there.
    pub truncated: bool,
}

#[cfg(test)]
mod tests {
    use super::{GraphKinds, GraphNodeKind};
    use crate::block::BlockType;
    use crate::container::ContainerKind;

    #[test]
    fn kinds_read_a_comma_separated_list() {
        let kinds: GraphKinds = "board, card".parse().expect("kinds");
        assert!(kinds.contains(GraphNodeKind::Board));
        assert!(kinds.contains(GraphNodeKind::Card));
        assert!(!kinds.contains(GraphNodeKind::Page));
        assert!(kinds.reaches(ContainerKind::Board));
        assert!(!kinds.reaches(ContainerKind::Wiki));
        assert_eq!(kinds.block_types(), vec![BlockType::Card]);
        assert_eq!("".parse::<GraphKinds>(), Ok(GraphKinds::ALL));
        assert!("board,diary".parse::<GraphKinds>().is_err());
        assert!("entry".parse::<GraphKinds>().is_err());
    }

    #[test]
    fn a_diary_or_a_trip_is_no_node_and_an_entry_is_none() {
        assert_eq!(GraphNodeKind::of_container(ContainerKind::Diary), None);
        assert_eq!(GraphNodeKind::of_container(ContainerKind::Trip), None);
        assert_eq!(GraphNodeKind::of_block(BlockType::Entry), None);
        assert_eq!(GraphNodeKind::of_block(BlockType::Comment), None);
        assert!(!GraphKinds::ALL.reaches(ContainerKind::Diary));
        assert!(!GraphKinds::ALL.reaches(ContainerKind::Trip));
    }
}
