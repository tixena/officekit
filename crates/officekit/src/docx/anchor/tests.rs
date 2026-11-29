use officekit_markup::drawing::Coordinate;
use officekit_markup::wordprocessing_drawing::{
    AnchorContent, AnchorForFloatingDrawingMLObject, DistanceFromText, NoTextWrapping,
    ObjectExtentsIncludingEffects, SquareWrapping, TightWrapping, TopAndBottomWrapping,
};

use super::{WrapRoom, wrap_room};

/// A distance of `units` English Metric Units.
fn dist(units: u32) -> DistanceFromText {
    DistanceFromText::from(units.to_string())
}

/// An effect extent whose four sides are the coordinates spelled in `sides`, left, top, right and
/// bottom.
fn extent(sides: [&str; 4]) -> ObjectExtentsIncludingEffects {
    let [left, top, right, bottom] = sides.map(|text| Coordinate::from(text.to_owned()));
    let mut element = ObjectExtentsIncludingEffects::default();
    element.l = Some(left);
    element.t = Some(top);
    element.r = Some(right);
    element.b = Some(bottom);
    element
}

/// An anchor around `content` that states no distance and no effect extent.
fn anchor(content: AnchorContent) -> AnchorForFloatingDrawingMLObject {
    let mut element = AnchorForFloatingDrawingMLObject::default();
    element.content = Box::new(content);
    element
}

/// A `wp:wrapSquare` that states nothing.
fn square() -> SquareWrapping {
    SquareWrapping::default()
}

/// The anchor's distances: left 114300, top 57150, right 114300 and bottom 28575.
fn with_anchor_distances(anchor: &mut AnchorForFloatingDrawingMLObject) {
    anchor.dist_l = Some(dist(114_300));
    anchor.dist_t = Some(dist(57_150));
    anchor.dist_r = Some(dist(114_300));
    anchor.dist_b = Some(dist(28_575));
}

#[test]
fn an_anchor_that_states_nothing_around_a_square_gives_no_room() {
    let found = wrap_room(&anchor(AnchorContent::SquareWrapping(Box::new(square()))));
    assert_eq!(found, Some(WrapRoom::new([0; 4], [0; 4])));
}

#[test]
fn the_anchors_distances_alone_are_the_room() {
    let mut element = anchor(AnchorContent::SquareWrapping(Box::new(square())));
    with_anchor_distances(&mut element);
    assert_eq!(
        wrap_room(&element),
        Some(WrapRoom::new([114_300, 57_150, 114_300, 28_575], [0; 4]))
    );
}

#[test]
fn a_squares_distance_wins_over_the_anchors() {
    let mut wrapping = square();
    wrapping.dist_r = Some(dist(228_600));
    let mut element = anchor(AnchorContent::SquareWrapping(Box::new(wrapping)));
    element.dist_r = Some(dist(114_300));
    element.dist_l = Some(dist(114_300));
    assert_eq!(
        wrap_room(&element),
        Some(WrapRoom::new([114_300, 0, 228_600, 0], [0; 4]))
    );
}

#[test]
fn a_tight_wrapping_takes_the_anchors_top() {
    let mut wrapping = TightWrapping::default();
    wrapping.dist_l = Some(dist(12_700));
    let mut element = anchor(AnchorContent::TightWrapping(Box::new(wrapping)));
    with_anchor_distances(&mut element);
    assert_eq!(
        wrap_room(&element),
        Some(WrapRoom::new([12_700, 57_150, 114_300, 28_575], [0; 4]))
    );
}

#[test]
fn a_top_and_bottom_wrapping_takes_the_anchors_left() {
    let mut wrapping = TopAndBottomWrapping::default();
    wrapping.dist_b = Some(dist(457_200));
    let mut element = anchor(AnchorContent::TopAndBottomWrapping(Box::new(wrapping)));
    with_anchor_distances(&mut element);
    assert_eq!(
        wrap_room(&element),
        Some(WrapRoom::new([114_300, 57_150, 114_300, 457_200], [0; 4]))
    );
}

#[test]
fn the_anchors_effect_extent_is_read_when_the_wrapping_has_none() {
    let mut element = anchor(AnchorContent::SquareWrapping(Box::new(square())));
    element.extents_including_effects = Some(Box::new(extent(["63500"; 4])));
    assert_eq!(
        wrap_room(&element),
        Some(WrapRoom::new([0; 4], [63_500; 4]))
    );
}

#[test]
fn a_tight_wrapping_reads_the_anchors_effect_extent() {
    let mut element = anchor(AnchorContent::TightWrapping(Box::default()));
    element.extents_including_effects = Some(Box::new(extent(["63500"; 4])));
    assert_eq!(
        wrap_room(&element),
        Some(WrapRoom::new([0; 4], [63_500; 4]))
    );
}

#[test]
fn a_squares_own_effect_extent_wins_over_the_anchors() {
    let mut wrapping = square();
    wrapping.object_extents_including_effects = Some(Box::new(extent(["12700"; 4])));
    let mut element = anchor(AnchorContent::SquareWrapping(Box::new(wrapping)));
    element.extents_including_effects = Some(Box::new(extent(["63500"; 4])));
    assert_eq!(
        wrap_room(&element),
        Some(WrapRoom::new([0; 4], [12_700; 4]))
    );
}

#[test]
fn a_side_the_chosen_effect_extent_does_not_state_is_zero() {
    let mut wrapping = square();
    let mut own = ObjectExtentsIncludingEffects::default();
    own.l = Some(Coordinate::from("-12700".to_owned()));
    wrapping.object_extents_including_effects = Some(Box::new(own));
    let mut element = anchor(AnchorContent::SquareWrapping(Box::new(wrapping)));
    element.extents_including_effects = Some(Box::new(extent(["63500"; 4])));
    assert_eq!(
        wrap_room(&element),
        Some(WrapRoom::new([0; 4], [-12_700, 0, 0, 0]))
    );
}

#[test]
fn a_universal_measure_is_converted_to_english_metric_units() {
    let mut element = anchor(AnchorContent::SquareWrapping(Box::new(square())));
    element.extents_including_effects = Some(Box::new(extent(["1in", "0.5cm", "-2pt", "1pc"])));
    assert_eq!(
        wrap_room(&element),
        Some(WrapRoom::new(
            [0; 4],
            [914_400, 360_000 / 2, -2 * 12_700, 152_400]
        ))
    );
}

#[test]
fn a_value_that_is_no_value_is_as_if_absent() {
    let mut wrapping = square();
    wrapping.dist_l = Some(DistanceFromText::from("wide".to_owned()));
    wrapping.dist_r = Some(DistanceFromText::from("-1".to_owned()));
    let mut element = anchor(AnchorContent::SquareWrapping(Box::new(wrapping)));
    element.dist_l = Some(dist(114_300));
    element.dist_r = Some(dist(57_150));
    element.extents_including_effects = Some(Box::new(extent(["wide", "63500", "1in", "x"])));
    assert_eq!(
        wrap_room(&element),
        Some(WrapRoom::new(
            [114_300, 0, 57_150, 0],
            [0, 63_500, 914_400, 0]
        ))
    );
}

#[test]
fn no_text_wrapping_gives_none() {
    let mut element = anchor(AnchorContent::NoTextWrapping(NoTextWrapping::default()));
    with_anchor_distances(&mut element);
    assert_eq!(wrap_room(&element), None);
}
