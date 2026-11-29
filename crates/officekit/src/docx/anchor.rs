//! The room text keeps around a floating drawing (ECMA-376 Part 1, sections 20.4.2.3 and 20.4.2.15
//! to 20.4.2.20).
//!
//! Which element states each value is worked out here: the lengths a caller adds to the drawing's
//! extent to find the rectangle text keeps away from.

#[cfg(test)]
mod tests;

use officekit_markup::Spelling as _;
use officekit_markup::UserData;
use officekit_markup::drawing::{Coordinate, CoordinateMember};
use officekit_markup::wordprocessing_drawing::{
    AnchorContentWith, AnchorForFloatingDrawingMLObjectWith, DistanceFromText,
    ObjectExtentsIncludingEffectsWith,
};
use officekit_xml::conformance::ConformanceClass;

use super::lines::universal_emu;

/// How far around a floating drawing's extent text is kept, in English Metric Units.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct WrapRoom {
    /// The distances from text, left, top, right and bottom (`ST_WrapDistance`, unsigned).
    pub distances: [u64; 4],
    /// The effect extent's sides, left, top, right and bottom (`ST_Coordinate`, may be negative).
    pub effects: [i64; 4],
}

impl WrapRoom {
    /// The room of `distances` and `effects`, each left, top, right and bottom.
    #[must_use = "this only builds the value"]
    pub const fn new(distances: [u64; 4], effects: [i64; 4]) -> Self {
        Self { distances, effects }
    }
}

/// The distances a wrapping element states, left, top, right and bottom; a side it cannot state
/// is `None`.
type Own<'dist> = [Option<&'dist DistanceFromText>; 4];

/// The room text keeps around `anchor` by its wrapping, `None` for `wp:wrapNone` and for a
/// wrapping officekit does not know.
///
/// Each distance is the wrapping element's when it states one, else the anchor's, else 0: "If the
/// wrapping element ... present as a child element also has a distance from text, then this value
/// shall be ignored" (section 20.4.2.3). A distance a wrapping element cannot state is the
/// anchor's: `wp:wrapTight` and `wp:wrapThrough` state the left and the right alone, and
/// `wp:wrapTopAndBottom` the top and the bottom alone.
///
/// Each side of the effect extent is read from the wrapping element's `wp:effectExtent` when it
/// has one, else from the anchor's, else 0: "The bounds of the wrapping rectangle shall be dictated
/// by the extents including the addition of the effectExtent element as a child of this element
/// (if present) or the effectExtent present on the parent element" (section 20.4.2.17).
/// `wp:wrapTight` and `wp:wrapThrough` have no `wp:effectExtent`, so the anchor's is read.
///
/// A distance or a side that is no value of its type is as if absent; a side in a universal
/// measure is converted to English Metric Units.
#[must_use = "this only returns the value"]
pub fn wrap_room<X>(anchor: &AnchorForFloatingDrawingMLObjectWith<X>) -> Option<WrapRoom>
where
    X: UserData,
{
    let (own, extent): (Own<'_>, _) = match &*anchor.content {
        AnchorContentWith::SquareWrapping(wrapping) => (
            [
                wrapping.dist_l.as_ref(),
                wrapping.dist_t.as_ref(),
                wrapping.dist_r.as_ref(),
                wrapping.dist_b.as_ref(),
            ],
            wrapping.object_extents_including_effects.as_deref(),
        ),
        AnchorContentWith::ThroughWrapping(wrapping) => (
            [
                wrapping.dist_l.as_ref(),
                None,
                wrapping.dist_r.as_ref(),
                None,
            ],
            None,
        ),
        AnchorContentWith::TightWrapping(wrapping) => (
            [
                wrapping.dist_l.as_ref(),
                None,
                wrapping.dist_r.as_ref(),
                None,
            ],
            None,
        ),
        AnchorContentWith::TopAndBottomWrapping(wrapping) => (
            [
                None,
                wrapping.dist_t.as_ref(),
                None,
                wrapping.dist_b.as_ref(),
            ],
            wrapping.object_extents_including_effects.as_deref(),
        ),
        AnchorContentWith::NoTextWrapping(_) | AnchorContentWith::Other(_) | _ => return None,
    };
    let stated = [
        anchor.dist_l.as_ref(),
        anchor.dist_t.as_ref(),
        anchor.dist_r.as_ref(),
        anchor.dist_b.as_ref(),
    ];
    let distances = [0, 1, 2, 3].map(|side| distance(own[side], stated[side]));
    let effects = effects(extent.or(anchor.extents_including_effects.as_deref()));
    Some(WrapRoom::new(distances, effects))
}

/// The distance `own` states, else the one `stated` does, else 0.
fn distance(own: Option<&DistanceFromText>, stated: Option<&DistanceFromText>) -> u64 {
    own.and_then(value)
        .or_else(|| stated.and_then(value))
        .unwrap_or(0)
}

/// The distance a `ST_WrapDistance` states; `None` for a text that is no value.
fn value(found: &DistanceFromText) -> Option<u64> {
    u64::try_from(found.value().ok()?).ok()
}

/// The four sides of `extent`, left, top, right and bottom; 0 for a side it does not state.
fn effects<X>(extent: Option<&ObjectExtentsIncludingEffectsWith<X>>) -> [i64; 4]
where
    X: UserData,
{
    extent.map_or([0; 4], |found| {
        [&found.l, &found.t, &found.r, &found.b]
            .map(|side| side.as_ref().and_then(coordinate).unwrap_or(0))
    })
}

/// A `ST_Coordinate` in English Metric Units; `None` for a text that is no value.
fn coordinate(found: &Coordinate) -> Option<i64> {
    match found.value().ok()? {
        CoordinateMember::StCoordinateUnqualified(units) => Some(units),
        CoordinateMember::UniversalMeasurement(measure) => universal_emu(
            &found.spelling(ConformanceClass::Transitional),
            measure.unit,
        ),
        _ => None,
    }
}
