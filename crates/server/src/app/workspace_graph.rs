//! The knowledge graph of a workspace, as its reader is told of it.
//!
//! Who reads what is asked as every route to a board asks it
//! ([`App::containers_read`], of each container the user holds a role on and of each
//! open one, as references do), in the workspace of the request and of the kinds of
//! container the handle reaches: never a diary. The store is given those containers
//! alone, and holds every statement to them, so a node is what the reader is told of
//! anyway, and an edge is between two nodes. What the graph leaves out for its limit is
//! chosen from that and nothing else: whether it is cut, and how many edges a node has,
//! say nothing of what the reader does not read.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use fvoci_model::{
    BlockType, Container, GraphContainerKind, GraphEdge, GraphEdgeKind, GraphKinds, GraphNode,
    GraphNodeKind, JsonMap, RelationKind, WorkspaceGraph, parse_relation_link,
    relation_property_ids,
};
use fvoci_store::{GraphBlock, GraphLink};

use super::App;
use crate::error::AppError;

/// How many links of the bodies one graph reads at most: as many as four times the most
/// nodes a graph has. A workspace whose bodies say more is shown in part (`truncated`).
const LINKS_READ_AT_MOST: usize = 4 * fvoci_model::GRAPH_MAX_LIMIT;

/// What a graph is asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphAsked {
    /// The kinds of node it shows.
    pub kinds: GraphKinds,
    /// The container it is centered on: what is on it, and what links with that.
    pub center: Option<String>,
    /// The most nodes it has.
    pub limit: usize,
}

impl App {
    /// The knowledge graph of the workspace as the user reads it; `None` for a center
    /// that is not a board, wiki or course of the workspace the user reads, of the kinds
    /// asked for: one of another workspace, a diary, one in the trash, one the user does
    /// not read and none at all are answered alike.
    ///
    /// # Errors
    ///
    /// Returns the store's error if a read fails.
    pub async fn workspace_graph(
        &self,
        user_id: &str,
        workspace_id: &str,
        asked: &GraphAsked,
    ) -> Result<Option<WorkspaceGraph>, AppError> {
        let held = self.containers_held(user_id, workspace_id).await?;
        let mut read = self.containers_read(user_id, held).await?;
        read.retain(|_, container| {
            GraphNodeKind::of_container(container.kind).is_some()
                && asked.kinds.reaches(container.kind)
        });
        let asked_ids: Vec<&str> = read.keys().map(String::as_str).collect();
        let shown = self
            .store()
            .graph_containers(workspace_id, &asked_ids)
            .await?;
        read.retain(|id, _| shown.contains(id));
        if let Some(center) = &asked.center
            && !read.contains_key(center)
        {
            return Ok(None);
        }
        let ids: Vec<&str> = read.keys().map(String::as_str).collect();
        let center = asked.center.as_deref();
        let links = self
            .store()
            .graph_links(&ids, center, LINKS_READ_AT_MOST)
            .await?;
        let types = asked.kinds.block_types();
        let mut named: Vec<&str> = links
            .links
            .iter()
            .flat_map(|link| [link.source_id.as_str(), link.target_id.as_str()])
            .collect();
        named.sort_unstable();
        named.dedup();
        let mut blocks = self.store().graph_blocks(&ids, &types, &named).await?;
        let recent_on = center.map_or_else(|| ids.clone(), |center| vec![center]);
        let recent = self
            .store()
            .graph_recent_blocks(&recent_on, &types, asked.limit.saturating_add(1))
            .await?;
        blocks.extend(recent);
        let mut chosen = choose(&Candidates {
            containers: &read,
            blocks,
            links: &links.links,
            kinds: asked.kinds,
            center,
            limit: asked.limit,
        });
        chosen.truncated |= links.more;
        let relations = self.relations_among(&read, &chosen).await?;
        Ok(Some(chosen.into_graph(&read, &links.links, &relations)))
    }

    /// The card relations between the cards chosen: read from the fields of those cards
    /// alone, on the boards that have a relation property.
    async fn relations_among(
        &self,
        containers: &BTreeMap<String, Container>,
        chosen: &Chosen,
    ) -> Result<Vec<GraphEdge>, AppError> {
        let relation_ids: HashMap<&str, HashSet<&str>> = containers
            .values()
            .map(|board| {
                (
                    board.id.as_str(),
                    relation_property_ids(&board.card_properties),
                )
            })
            .filter(|(_, ids)| !ids.is_empty())
            .collect();
        let cards: Vec<&str> = chosen
            .blocks
            .iter()
            .filter(|block| {
                block.block_type == BlockType::Card
                    && relation_ids.contains_key(block.container_id.as_str())
            })
            .map(|block| block.id.as_str())
            .collect();
        let boards: Vec<&str> = relation_ids.keys().copied().collect();
        let fields = self.store().graph_card_fields(&boards, &cards).await?;
        let board_of: HashMap<&str, &str> = chosen
            .blocks
            .iter()
            .map(|block| (block.id.as_str(), block.container_id.as_str()))
            .collect();
        let mut edges = Vec::new();
        for (card, fields) in &fields {
            let Some(relations) = board_of
                .get(card.as_str())
                .and_then(|board| relation_ids.get(board))
            else {
                continue;
            };
            edges.extend(relation_edges(card, fields, relations, &chosen.ids));
        }
        Ok(edges)
    }
}

/// The edges the relation values of `card` make to the cards among `chosen`.
fn relation_edges(
    card: &str,
    fields: &JsonMap,
    relations: &HashSet<&str>,
    chosen: &HashSet<String>,
) -> Vec<GraphEdge> {
    let Some(values) = fields
        .get(fvoci_model::CARD_VALUES_FIELD)
        .and_then(serde_json::Value::as_object)
    else {
        return Vec::new();
    };
    let mut edges = Vec::new();
    for (property, value) in values {
        if !relations.contains(property.as_str()) {
            continue;
        }
        for link in value.as_array().into_iter().flatten() {
            let Ok(link) = parse_relation_link(link) else {
                continue;
            };
            if link.card != card && chosen.contains(&link.card) {
                edges.push(GraphEdge {
                    source_id: card.to_owned(),
                    target_id: link.card,
                    kind: GraphEdgeKind::CardRelation,
                    relation_kind: Some(link.kind),
                });
            }
        }
    }
    edges
}

/// What a graph is chosen from: every container the reader reads of the kinds asked for,
/// the blocks on them the links name and those changed last, and the links.
struct Candidates<'a> {
    containers: &'a BTreeMap<String, Container>,
    blocks: Vec<GraphBlock>,
    links: &'a [GraphLink],
    kinds: GraphKinds,
    center: Option<&'a str>,
    limit: usize,
}

/// The nodes a graph shows: the containers and blocks chosen, in the order chosen.
#[derive(Debug, Default)]
struct Chosen {
    /// The containers, by identifier.
    containers: Vec<String>,
    /// The blocks.
    blocks: Vec<GraphBlock>,
    /// The identifiers of both.
    ids: HashSet<String>,
    /// Whether anything was left out for the limit.
    truncated: bool,
}

impl Chosen {
    /// Takes the node in if it fits; says whether it did, and marks the graph cut if not.
    fn fits(&mut self, cost: usize, limit: usize) -> bool {
        let fits = self.ids.len() + cost <= limit;
        self.truncated |= !fits;
        fits
    }

    /// The graph of the nodes chosen: the links and relations between them, each once,
    /// and how many each node has.
    fn into_graph(
        self,
        containers: &BTreeMap<String, Container>,
        links: &[GraphLink],
        relations: &[GraphEdge],
    ) -> WorkspaceGraph {
        let mut edges: BTreeSet<(String, String, GraphEdgeKind, Option<&'static str>)> =
            BTreeSet::new();
        for (source, target) in link_ends(links) {
            if source != target && self.ids.contains(source) && self.ids.contains(target) {
                edges.insert((
                    source.to_owned(),
                    target.to_owned(),
                    GraphEdgeKind::BodyLink,
                    None,
                ));
            }
        }
        for edge in relations {
            edges.insert((
                edge.source_id.clone(),
                edge.target_id.clone(),
                edge.kind,
                edge.relation_kind.map(RelationKind::as_str),
            ));
        }
        let mut degree: HashMap<&str, u32> = HashMap::new();
        for (source, target, ..) in &edges {
            *degree.entry(source.as_str()).or_default() += 1;
            *degree.entry(target.as_str()).or_default() += 1;
        }
        let mut nodes: Vec<GraphNode> = self
            .containers
            .iter()
            .filter_map(|id| container_node(containers.get(id)?))
            .chain(
                self.blocks
                    .iter()
                    .filter_map(|block| block_node(block, containers.get(&block.container_id)?)),
            )
            .collect();
        for node in &mut nodes {
            node.degree = degree.get(node.id.as_str()).copied().unwrap_or_default();
        }
        nodes.sort_by(|a, b| {
            b.degree
                .cmp(&a.degree)
                .then(a.kind.cmp(&b.kind))
                .then_with(|| a.title.cmp(&b.title))
                .then_with(|| a.id.cmp(&b.id))
        });
        let edges = edges
            .into_iter()
            .map(|(source_id, target_id, kind, relation)| GraphEdge {
                source_id,
                target_id,
                kind,
                relation_kind: relation.and_then(|kind| kind.parse().ok()),
            })
            .collect();
        WorkspaceGraph {
            nodes,
            edges,
            truncated: self.truncated,
        }
    }
}

/// The node of a container.
fn container_node(container: &Container) -> Option<GraphNode> {
    Some(GraphNode {
        id: container.id.clone(),
        kind: GraphNodeKind::of_container(container.kind)?,
        title: container.title.clone(),
        container_id: container.id.clone(),
        container_title: container.title.clone(),
        container_kind: GraphContainerKind::of(container.kind)?,
        degree: 0,
    })
}

/// The node of a block, on its container.
fn block_node(block: &GraphBlock, container: &Container) -> Option<GraphNode> {
    Some(GraphNode {
        id: block.id.clone(),
        kind: GraphNodeKind::of_block(block.block_type)?,
        title: block.title.clone(),
        container_id: container.id.clone(),
        container_title: container.title.clone(),
        container_kind: GraphContainerKind::of(container.kind)?,
        degree: 0,
    })
}

/// The ends of each link as nodes: a view named is its board.
fn link_ends(links: &[GraphLink]) -> impl Iterator<Item = (&str, &str)> {
    links.iter().map(|link| {
        let target = if link.target_type == BlockType::View {
            link.target_container_id.as_str()
        } else {
            link.target_id.as_str()
        };
        (link.source_id.as_str(), target)
    })
}

/// Chooses the nodes of the graph: the blocks the most linked first, then those changed
/// last, each with its container where containers are asked for, and then the other
/// containers: every one the reader reads, or, centred, those a link joins to a node
/// chosen (a board a page shows a view of); as many as the limit lets in, and no more
/// once one does not fit.
fn choose(candidates: &Candidates<'_>) -> Chosen {
    let mut blocks: Vec<&GraphBlock> = Vec::new();
    let mut seen: HashSet<&str> = HashSet::new();
    for block in &candidates.blocks {
        if GraphNodeKind::of_block(block.block_type).is_some()
            && candidates.containers.contains_key(&block.container_id)
            && seen.insert(block.id.as_str())
        {
            blocks.push(block);
        }
    }
    let wanted = |id: &str| seen.contains(id) || candidates.containers.contains_key(id);
    let mut linked: HashMap<&str, usize> = HashMap::new();
    let pairs: BTreeSet<(&str, &str)> = link_ends(candidates.links)
        .filter(|(source, target)| source != target && wanted(source) && wanted(target))
        .collect();
    for &(source, target) in &pairs {
        *linked.entry(source).or_default() += 1;
        *linked.entry(target).or_default() += 1;
    }
    let count = |id: &str| linked.get(id).copied().unwrap_or_default();
    blocks.sort_by(|a, b| {
        count(&b.id)
            .cmp(&count(&a.id))
            .then(b.updated_at.cmp(&a.updated_at))
            .then_with(|| a.id.cmp(&b.id))
    });
    let shows_container = |id: &str| {
        candidates.containers.get(id).is_some_and(|container| {
            GraphNodeKind::of_container(container.kind)
                .is_some_and(|kind| candidates.kinds.contains(kind))
        })
    };
    let mut chosen = Chosen::default();
    let limit = candidates.limit;
    if let Some(center) = candidates.center
        && shows_container(center)
        && chosen.fits(1, limit)
    {
        chosen.ids.insert(center.to_owned());
        chosen.containers.push(center.to_owned());
    }
    for block in blocks {
        let container = block.container_id.as_str();
        let with_container = shows_container(container) && !chosen.ids.contains(container);
        if !chosen.fits(1 + usize::from(with_container), limit) {
            break;
        }
        if with_container {
            chosen.ids.insert(container.to_owned());
            chosen.containers.push(container.to_owned());
        }
        chosen.ids.insert(block.id.clone());
        chosen.blocks.push(block.clone());
    }
    let joined = candidates
        .center
        .map(|_| joined_to_chosen(&pairs, &chosen.ids));
    let mut rest: Vec<&Container> = candidates
        .containers
        .values()
        .filter(|container| shows_container(&container.id))
        .filter(|container| !chosen.ids.contains(&container.id))
        .filter(|container| {
            joined
                .as_ref()
                .is_none_or(|joined| joined.contains(container.id.as_str()))
        })
        .collect();
    rest.sort_by(|a, b| {
        count(&b.id)
            .cmp(&count(&a.id))
            .then_with(|| a.title.cmp(&b.title))
            .then_with(|| a.id.cmp(&b.id))
    });
    for container in rest {
        if !chosen.fits(1, limit) {
            break;
        }
        chosen.ids.insert(container.id.clone());
        chosen.containers.push(container.id.clone());
    }
    chosen
}

/// The ends of `pairs` whose other end is `chosen`: what a link joins to a node chosen.
fn joined_to_chosen<'l>(
    pairs: &BTreeSet<(&'l str, &'l str)>,
    chosen: &HashSet<String>,
) -> HashSet<&'l str> {
    pairs
        .iter()
        .filter_map(|&(source, target)| {
            if chosen.contains(source) {
                Some(target)
            } else if chosen.contains(target) {
                Some(source)
            } else {
                None
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
