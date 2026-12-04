//! The members of a canvas view's `fields` ([`crate::ViewType::Canvas`]): where each
//! card stands on the board's infinite canvas (`canvasPositions`) and where the canvas
//! was last looked at (`canvasViewport`).
//!
//! A position is a point of the canvas in its own units, which the client draws at its
//! zoom. A card the view names no position for stands where the client places it, and a
//! position of a card that is no longer on the board is nothing to anybody: it is kept
//! until the next write of the member, which writes the positions of the cards there are.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::id::is_id;

/// The member of a canvas view that holds the positions of its cards, by card.
pub const CANVAS_POSITIONS_FIELD: &str = "canvasPositions";

/// The member of a canvas view that holds where its canvas was last looked at.
pub const CANVAS_VIEWPORT_FIELD: &str = "canvasViewport";

/// The most cards one canvas view holds a position for: past the cards a board shows
/// at once, and a member of a few hundred kilobytes at most.
pub const CANVAS_POSITIONS_MAX: usize = 5000;

/// The farthest a point of the canvas is from its origin, on either axis: a million
/// units, thousands of screens away, and well inside what a number of JSON keeps exact.
pub const CANVAS_COORDINATE_MAX: f64 = 1_000_000.0;

/// The smallest zoom a canvas view keeps: a tenth of the cards' size.
pub const CANVAS_ZOOM_MIN: f64 = 0.1;

/// The largest zoom a canvas view keeps: four times the cards' size.
pub const CANVAS_ZOOM_MAX: f64 = 4.0;

/// A point of the canvas: where the top left corner of a card stands.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CanvasPoint {
    /// Rightwards from the origin, from `-1000000` to `1000000`.
    pub x: f64,
    /// Downwards from the origin, from `-1000000` to `1000000`.
    pub y: f64,
}

/// Where a canvas was last looked at: the point of the canvas at the top left corner of
/// the screen, and the zoom.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CanvasViewport {
    /// The point of the canvas at the left edge of the screen.
    pub x: f64,
    /// The point of the canvas at the top edge of the screen.
    pub y: f64,
    /// How large the cards are drawn, from `0.1` to `4`; `1` is their own size.
    pub zoom: f64,
}

/// Whether `value` is a number a coordinate of the canvas may be: finite, and no
/// farther from the origin than [`CANVAS_COORDINATE_MAX`].
fn is_coordinate(value: Option<&Value>) -> bool {
    value
        .and_then(Value::as_f64)
        .is_some_and(|n| n.is_finite() && n.abs() <= CANVAS_COORDINATE_MAX)
}

/// Whether `value` is a [`CanvasPoint`]: an object of `x` and `y` and nothing else.
fn is_point(value: &Value) -> bool {
    value.as_object().is_some_and(|point| {
        point.len() == 2 && is_coordinate(point.get("x")) && is_coordinate(point.get("y"))
    })
}

/// Whether `value` is what `canvasPositions` holds: an object of at most
/// [`CANVAS_POSITIONS_MAX`] members, each named by the identifier of a card, whose
/// values are [`CanvasPoint`]s.
pub(crate) fn is_canvas_positions(value: &Value) -> bool {
    value.as_object().is_some_and(|positions| {
        positions.len() <= CANVAS_POSITIONS_MAX
            && positions
                .iter()
                .all(|(card, point)| is_id(card) && is_point(point))
    })
}

/// Whether `value` is what `canvasViewport` holds: a [`CanvasViewport`].
pub(crate) fn is_canvas_viewport(value: &Value) -> bool {
    value.as_object().is_some_and(|viewport| {
        viewport.len() == 3
            && is_coordinate(viewport.get("x"))
            && is_coordinate(viewport.get("y"))
            && viewport
                .get("zoom")
                .and_then(Value::as_f64)
                .is_some_and(|zoom| (CANVAS_ZOOM_MIN..=CANVAS_ZOOM_MAX).contains(&zoom))
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Map, json};

    use super::{CANVAS_POSITIONS_MAX, is_canvas_positions, is_canvas_viewport};
    use crate::new_id;

    #[test]
    fn positions_name_cards_by_identifier_and_hold_points() {
        let card = new_id();
        assert!(is_canvas_positions(&json!({})));
        assert!(is_canvas_positions(
            &json!({ card.clone(): { "x": -40.5, "y": 1_000_000 } })
        ));
        for refused in [
            json!([]),
            json!({ "not an id": { "x": 0, "y": 0 } }),
            json!({ card.clone(): { "x": 0 } }),
            json!({ card.clone(): { "x": 0, "y": 0, "z": 0 } }),
            json!({ card.clone(): { "x": "0", "y": 0 } }),
            json!({ card.clone(): { "x": 1_000_001, "y": 0 } }),
            json!({ card.clone(): { "x": 0, "y": -1e300 } }),
            json!({ card: [0, 0] }),
        ] {
            assert!(!is_canvas_positions(&refused), "{refused}");
        }
    }

    #[test]
    fn positions_hold_at_most_the_limit() {
        let point = json!({ "x": 0, "y": 0 });
        let mut positions: Map<String, serde_json::Value> = (0..CANVAS_POSITIONS_MAX)
            .map(|_| (new_id(), point.clone()))
            .collect();
        assert!(is_canvas_positions(&positions.clone().into()));
        positions.insert(new_id(), point);
        assert!(!is_canvas_positions(&positions.into()));
    }

    #[test]
    fn a_viewport_is_a_point_and_a_zoom_in_range() {
        assert!(is_canvas_viewport(
            &json!({ "x": 0, "y": -10.5, "zoom": 1 })
        ));
        assert!(is_canvas_viewport(&json!({ "x": 0, "y": 0, "zoom": 0.1 })));
        assert!(is_canvas_viewport(&json!({ "x": 0, "y": 0, "zoom": 4 })));
        for refused in [
            json!({ "x": 0, "y": 0 }),
            json!({ "x": 0, "y": 0, "zoom": 0.05 }),
            json!({ "x": 0, "y": 0, "zoom": 4.5 }),
            json!({ "x": 2_000_000, "y": 0, "zoom": 1 }),
            json!({ "x": 0, "y": 0, "zoom": 1, "w": 1 }),
            json!("1"),
        ] {
            assert!(!is_canvas_viewport(&refused), "{refused}");
        }
    }
}
