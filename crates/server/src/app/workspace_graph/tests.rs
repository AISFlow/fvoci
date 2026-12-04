use std::collections::{BTreeMap, HashSet};

use fvoci_model::{
    BlockType, Container, ContainerKind, GraphEdgeKind, GraphKinds, GraphNodeKind, JsonMap,
    RelationKind,
};
use fvoci_store::{GraphBlock, GraphLink};
use serde_json::json;

use super::{Candidates, choose, relation_edges};

fn container(id: &str, kind: ContainerKind) -> Container {
    Container {
        id: id.to_owned(),
        kind,
        title: format!("{id} title"),
        ..Container::default()
    }
}

fn containers(all: &[(&str, ContainerKind)]) -> BTreeMap<String, Container> {
    all.iter()
        .map(|(id, kind)| ((*id).to_owned(), container(id, *kind)))
        .collect()
}

fn block(id: &str, on: &str, block_type: BlockType, updated_at: i64) -> GraphBlock {
    GraphBlock {
        id: id.to_owned(),
        container_id: on.to_owned(),
        block_type,
        title: format!("{id} title"),
        updated_at,
    }
}

fn link(source: &str, target: &str, target_type: BlockType, on: &str) -> GraphLink {
    GraphLink {
        source_id: source.to_owned(),
        target_id: target.to_owned(),
        target_type,
        target_container_id: on.to_owned(),
    }
}

fn ids(nodes: &[fvoci_model::GraphNode]) -> Vec<&str> {
    nodes.iter().map(|node| node.id.as_str()).collect()
}

#[test]
fn the_most_linked_blocks_come_first_and_the_limit_cuts_the_rest() {
    let read = containers(&[("b", ContainerKind::Board), ("w", ContainerKind::Wiki)]);
    let links = [
        link("c1", "p1", BlockType::Page, "w"),
        link("c2", "p1", BlockType::Page, "w"),
    ];
    let blocks = vec![
        block("c1", "b", BlockType::Card, 1),
        block("c2", "b", BlockType::Card, 2),
        block("c3", "b", BlockType::Card, 9),
        block("p1", "w", BlockType::Page, 3),
    ];
    let chosen = choose(&Candidates {
        containers: &read,
        blocks,
        links: &links,
        kinds: GraphKinds::ALL,
        center: None,
        limit: 5,
    });
    assert!(chosen.truncated, "c3 did not fit");
    let graph = chosen.into_graph(&read, &links, &[]);
    assert_eq!(ids(&graph.nodes), ["p1", "c1", "c2", "b", "w"]);
    assert_eq!(graph.nodes[0].degree, 2);
    assert_eq!(graph.edges.len(), 2);
    assert!(graph.truncated);
}

#[test]
fn an_edge_needs_both_ends_shown_and_a_view_named_is_its_board() {
    let read = containers(&[("b", ContainerKind::Board), ("w", ContainerKind::Wiki)]);
    let links = [
        link("p1", "v1", BlockType::View, "b"),
        link("p1", "hidden", BlockType::Card, "elsewhere"),
        link("p1", "p1", BlockType::Page, "w"),
    ];
    let blocks = vec![block("p1", "w", BlockType::Page, 1)];
    let chosen = choose(&Candidates {
        containers: &read,
        blocks,
        links: &links,
        kinds: GraphKinds::ALL,
        center: None,
        limit: 10,
    });
    assert!(!chosen.truncated);
    let graph = chosen.into_graph(&read, &links, &[]);
    assert_eq!(graph.edges.len(), 1, "{:?}", graph.edges);
    let edge = &graph.edges[0];
    assert_eq!(
        (edge.source_id.as_str(), edge.target_id.as_str()),
        ("p1", "b")
    );
    assert_eq!(edge.kind, GraphEdgeKind::BodyLink);
    assert!(!ids(&graph.nodes).contains(&"hidden"));
}

#[test]
fn blocks_of_a_container_not_read_are_never_nodes() {
    let read = containers(&[("b", ContainerKind::Board)]);
    let blocks = vec![
        block("c1", "b", BlockType::Card, 1),
        block("e1", "diary", BlockType::Entry, 2),
        block("c2", "private", BlockType::Card, 3),
        block("v1", "b", BlockType::View, 4),
    ];
    let graph = choose(&Candidates {
        containers: &read,
        blocks,
        links: &[],
        kinds: GraphKinds::ALL,
        center: None,
        limit: 10,
    })
    .into_graph(&read, &[], &[]);
    assert_eq!(ids(&graph.nodes), ["b", "c1"]);
}

#[test]
fn kinds_without_containers_spend_nothing_on_them() {
    let read = containers(&[("b", ContainerKind::Board)]);
    let blocks = vec![
        block("c1", "b", BlockType::Card, 1),
        block("c2", "b", BlockType::Card, 2),
    ];
    let kinds: GraphKinds = [GraphNodeKind::Card].into_iter().collect();
    let chosen = choose(&Candidates {
        containers: &read,
        blocks,
        links: &[],
        kinds,
        center: None,
        limit: 2,
    });
    assert!(!chosen.truncated);
    let graph = chosen.into_graph(&read, &[], &[]);
    assert_eq!(ids(&graph.nodes), ["c1", "c2"]);
    assert!(
        graph
            .nodes
            .iter()
            .all(|node| node.kind == GraphNodeKind::Card)
    );
}

#[test]
fn a_centered_graph_starts_with_its_center_and_adds_no_other_container_alone() {
    let read = containers(&[
        ("b", ContainerKind::Board),
        ("w", ContainerKind::Wiki),
        ("other", ContainerKind::Course),
    ]);
    let links = [link("c1", "p1", BlockType::Page, "w")];
    let blocks = vec![
        block("c1", "b", BlockType::Card, 1),
        block("p1", "w", BlockType::Page, 2),
    ];
    let graph = choose(&Candidates {
        containers: &read,
        blocks,
        links: &links,
        kinds: GraphKinds::ALL,
        center: Some("b"),
        limit: 10,
    })
    .into_graph(&read, &links, &[]);
    let shown = ids(&graph.nodes);
    assert!(shown.contains(&"b") && shown.contains(&"w"), "{shown:?}");
    assert!(!shown.contains(&"other"), "{shown:?}");
}

#[test]
fn a_centered_graph_takes_in_a_container_a_chosen_node_links_to_while_it_fits() {
    let read = containers(&[
        ("w", ContainerKind::Wiki),
        ("b", ContainerKind::Board),
        ("other", ContainerKind::Board),
    ]);
    // A page of the wiki shows a view of the board.
    let links = [link("p1", "v1", BlockType::View, "b")];
    let candidates = |limit| Candidates {
        containers: &read,
        blocks: vec![block("p1", "w", BlockType::Page, 1)],
        links: &links,
        kinds: GraphKinds::ALL,
        center: Some("w"),
        limit,
    };
    let chosen = choose(&candidates(10));
    assert!(!chosen.truncated);
    let graph = chosen.into_graph(&read, &links, &[]);
    assert_eq!(ids(&graph.nodes), ["b", "p1", "w"]);
    let edges: Vec<(&str, &str)> = graph
        .edges
        .iter()
        .map(|edge| (edge.source_id.as_str(), edge.target_id.as_str()))
        .collect();
    assert_eq!(edges, [("p1", "b")]);

    let cut = choose(&candidates(2));
    assert!(cut.truncated, "the board did not fit");
    let graph = cut.into_graph(&read, &links, &[]);
    assert_eq!(ids(&graph.nodes), ["w", "p1"]);
    assert_eq!(graph.edges, Vec::<fvoci_model::GraphEdge>::new());
}

#[test]
fn relation_edges_name_chosen_cards_of_relation_properties_alone() {
    let fields: JsonMap = serde_json::from_value(json!({
        "properties": {
            "dep": [
                {"card": "c2", "kind": "ss", "lagDays": 0},
                {"card": "hidden", "kind": "fs", "lagDays": 0},
                {"card": "c1", "kind": "fs", "lagDays": 0},
            ],
            "text": [{"card": "c2", "kind": "fs", "lagDays": 0}],
        }
    }))
    .expect("fields");
    let relations: HashSet<&str> = ["dep"].into_iter().collect();
    let chosen: HashSet<String> = ["c1", "c2"].into_iter().map(str::to_owned).collect();
    let edges = relation_edges("c1", &fields, &relations, &chosen);
    assert_eq!(edges.len(), 1, "{edges:?}");
    assert_eq!(edges[0].target_id, "c2");
    assert_eq!(edges[0].relation_kind, Some(RelationKind::Ss));
    assert_eq!(edges[0].kind, GraphEdgeKind::CardRelation);
}
