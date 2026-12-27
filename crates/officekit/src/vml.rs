//! What a VML opacity, miter limit, colour, dash style, line style, arrow and gradient fill state,
//! each in the terms officekit uses for the `DrawingML` one.
//!
//! Also what a stroke's own fill and a fill's picture state, and what a shadow states, of any VML
//! element.
//!
//! Also whether a VML shape is filled and stroked, what a shape takes from its shapetype, the
//! outline its path draws, and the outline or the points of each element that draws one of its
//! own: an oval, a rounded rectangle, an arc, a line, a polyline and a curve.
//!
//! ECMA-376 Part 4, sections 19.1.2.1, 19.1.2.3 to 19.1.2.6, 19.1.2.12 to 19.1.2.15, 19.1.2.17,
//! 19.1.2.18 to 19.1.2.21 and 20.1.2.3.
//!
//! Also the VML shape of a slide's or a sheet's legacy drawing that an embedded object or a control
//! names by its legacy shape id (Part 4, section 16.4.1; Part 1, section 18.3.1.59).
//!
//! Also, of a sheet's VML shape, the anchor, the checked state and the print toggle its
//! `x:ClientData` states (Part 4, sections 19.4.2.3, 19.4.2.11 and 19.4.2.48), and the text
//! of a form control, which Excel writes as HTML.

#[cfg(test)]
mod tests;

use core::{iter, mem};

use officekit_markup::common_simple_types::{
    BooleanValue, BooleanValueMember, BooleanValueWithBlankFalseStateMember,
};
use officekit_markup::drawing::{
    CompoundLineTypeMember, LineEndLength, LineEndLengthMember, LineEndType, LineEndTypeMember,
    LineEndWidth, LineEndWidthMember,
};
use officekit_markup::vml::read::{shape_definition, shape_template};
use officekit_markup::vml::{
    ArcSegmentWith, BezierCurveWith, DocumentBackgroundWith, ImageDataWith, ImageFileWith,
    LineStrokeSettingsWith, LineWith, MultiplePathLineContentWith, MultiplePathLineWith, OvalWith,
    RectangleWith, RoundedRectangleWith, SetOfFormulasWith, ShadowEffectWith, ShapeDefinition,
    ShapeDefinitionContentWith, ShapeDefinitionWith, ShapeElementContentWith,
    ShapeFillPropertiesWith, ShapeGroupContentWith, ShapeGroupWith, ShapePathWith, ShapeTemplate,
    ShapeTemplateWith, TextBoxContentWith, TextBoxWith, TextLayoutPathWith,
};
use officekit_markup::vml_spreadsheet_drawing::{
    AttachedObjectDataContentWith, AttachedObjectDataWith,
};
use officekit_markup::{Spelling as _, UserData};
use officekit_xml::conformance::ConformanceClass;
use officekit_xml::element::{Element, Node, XmlError};
use officekit_xml::name::Namespace;
use officekit_xml::packaging::error::PackageError;
use officekit_xml::packaging::package::{OpenOptions, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelatedPart, Target};
use officekit_xml::parse::parse;
use officekit_xml::values::Measure;
use officekit_xml::values::parse::measure;

use crate::docx::lines::Stated;
use crate::drawing::color::Rgba;
use crate::drawing::geometry::{
    ONE, OutlinePath, PathCommand, PathFill, Place, Point, SCALE, TURN, angle, ellipse_arc,
    ellipse_point, modulus, parameter, sine_cosine, square_root, unit,
};
use crate::drawing::shape::{DashStop, GradientStop};
use crate::parts::vml_drawing::RELATIONSHIP_TYPE;

/// `FillToggle` and `FillSource` for elements whose `v:fill` children are items of `$content`.
macro_rules! fill_toggles {
    ($($kind:ident => $content:ident),+ $(,)?) => {$(
        impl<X: UserData> FillToggle for $kind<X> {
            fn fill_toggle(&self) -> Toggle {
                let child = self.content.iter().find_map(|item| {
                    if let $content::ShapeFillProperties(fill) = item {
                        Some(Child::On(true_false(fill.on.as_ref())))
                    } else {
                        None
                    }
                });
                toggle(true_false(self.filled.as_ref()), child.unwrap_or(Child::Absent))
            }
        }

        impl<X: UserData> FillSource for $kind<X> {
            type User = X;

            fn fill_colors(&self) -> [Option<&str>; 2] {
                [self.fillcolor.as_deref(), None]
            }

            fn fill_layers(&self) -> [Option<&ShapeFillPropertiesWith<X>>; 2] {
                let own = self.content.iter().find_map(|item| {
                    if let $content::ShapeFillProperties(fill) = item {
                        Some::<&ShapeFillPropertiesWith<X>>(fill)
                    } else {
                        None
                    }
                });
                [own, None]
            }
        }
    )+};
}

/// `StrokeToggle` for elements whose `v:stroke` children are items of `$content`.
macro_rules! stroke_toggles {
    ($($kind:ident => $content:ident),+ $(,)?) => {$(
        impl<X: UserData> StrokeToggle for $kind<X> {
            fn stroke_toggle(&self) -> Toggle {
                let child = self.content.iter().find_map(|item| {
                    if let $content::LineStrokeSettings(stroke) = item {
                        Some(Child::On(true_false(stroke.on.as_ref())))
                    } else {
                        None
                    }
                });
                toggle(true_false(self.stroked.as_ref()), child.unwrap_or(Child::Absent))
            }
        }
    )+};
}

/// `ShadowSource` for elements whose `v:shadow` children are items of `$content`.
macro_rules! shadow_sources {
    ($($kind:ident => $content:ident),+ $(,)?) => {$(
        impl<X: UserData> ShadowSource for $kind<X> {
            type User = X;

            fn shadow_layers(&self) -> [Option<&ShadowEffectWith<X>>; 2] {
                let own = self.content.iter().find_map(|item| {
                    if let $content::ShadowEffect(shadow) = item {
                        Some::<&ShadowEffectWith<X>>(shadow)
                    } else {
                        None
                    }
                });
                [own, None]
            }
        }
    )+};
}

/// `StrokeSource` for elements with a `strokecolor` whose `v:stroke` children are items of
/// `$content`.
macro_rules! stroke_sources {
    ($($kind:ident => $content:ident),+ $(,)?) => {$(
        impl<X: UserData> StrokeSource for $kind<X> {
            type User = X;

            fn stroke_colors(&self) -> [Option<&str>; 2] {
                [self.strokecolor.as_deref(), None]
            }

            fn stroke_layers(&self) -> [Option<&LineStrokeSettingsWith<X>>; 2] {
                let own = self.content.iter().find_map(|item| {
                    if let $content::LineStrokeSettings(stroke) = item {
                        Some::<&LineStrokeSettingsWith<X>>(stroke)
                    } else {
                        None
                    }
                });
                [own, None]
            }
        }
    )+};
}

/// The namespace of the VML elements.
const VML_NAMESPACE: &str = "urn:schemas-microsoft-com:vml";

/// The namespace of the `r:id` attributes that name a relationship.
const RELATIONSHIP_NAMESPACE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The start of the legacy shape ids Office writes: `_x0000_s` and the number.
const LEGACY_ID_PREFIX: &str = "_x0000_s";

/// The adjust values a formula can name, `#0` to `#7` (Part 4, section 19.1.2.4).
const ADJUST_VALUES: usize = 8;

/// Each CSS `text-align` keyword a form control's paragraph is read with.
const ALIGNMENTS: [(&str, ControlAlignment); 4] = [
    ("center", ControlAlignment::Center),
    ("justify", ControlAlignment::Justify),
    ("left", ControlAlignment::Left),
    ("right", ControlAlignment::Right),
];

/// Each arrow type of `ST_StrokeArrowType` but `none` with the `ST_LineEndType` it is drawn as.
const ARROW_KINDS: [(&str, LineEndTypeMember); 5] = [
    ("block", LineEndTypeMember::Triangle),
    ("classic", LineEndTypeMember::Stealth),
    ("diamond", LineEndTypeMember::Diamond),
    ("oval", LineEndTypeMember::Oval),
    ("open", LineEndTypeMember::Arrow),
];

/// Each value of `ST_StrokeArrowLength` with its `ST_LineEndLength`.
const ARROW_LENGTHS: [(&str, LineEndLengthMember); 3] = [
    ("short", LineEndLengthMember::Sm),
    ("medium", LineEndLengthMember::Med),
    ("long", LineEndLengthMember::Lg),
];

/// Each value of `ST_StrokeArrowWidth` with its `ST_LineEndWidth`.
const ARROW_WIDTHS: [(&str, LineEndWidthMember); 3] = [
    ("narrow", LineEndWidthMember::Sm),
    ("medium", LineEndWidthMember::Med),
    ("wide", LineEndWidthMember::Lg),
];

/// Each name of `ST_FillType` with its kind.
const FILL_KINDS: [(&str, VmlFillKind); 6] = [
    ("frame", VmlFillKind::Frame),
    ("gradient", VmlFillKind::Gradient),
    ("gradientRadial", VmlFillKind::GradientRadial),
    ("pattern", VmlFillKind::Pattern),
    ("solid", VmlFillKind::Solid),
    ("tile", VmlFillKind::Tile),
];

/// Each name of `ST_ImageAspect` with its aspect.
const IMAGE_ASPECTS: [(&str, VmlImageAspect); 3] = [
    ("atLeast", VmlImageAspect::AtLeast),
    ("atMost", VmlImageAspect::AtMost),
    ("ignore", VmlImageAspect::Ignore),
];

/// Each name of `ST_StrokeLineStyle` with the `ST_CompoundLine` member it is drawn as.
const LINE_STYLES: [(&str, CompoundLineTypeMember); 5] = [
    ("single", CompoundLineTypeMember::Sng),
    ("thickBetweenThin", CompoundLineTypeMember::Tri),
    ("thickThin", CompoundLineTypeMember::ThickThin),
    ("thinThick", CompoundLineTypeMember::ThinThick),
    ("thinThin", CompoundLineTypeMember::Dbl),
];

/// Each name of `ST_ShadowType` with its kind.
const SHADOW_KINDS: [(&str, VmlShadowKind); 4] = [
    ("double", VmlShadowKind::Double),
    ("emboss", VmlShadowKind::Emboss),
    ("perspective", VmlShadowKind::Perspective),
    ("single", VmlShadowKind::Single),
];

/// An `arcsize` of 100%, which "forms circular corners", in thousandths of a percent.
const CIRCULAR_ARC_SIZE: i128 = 100_000;

/// The sixteen named colours of `ST_ColorType` with the value Part 4 gives each, in its order
/// (section 20.1.2.3).
const COLOR_NAMES: [(&str, &str); 16] = [
    ("Black", "#000000"),
    ("Silver", "#C0C0C0"),
    ("Gray", "#808080"),
    ("White", "#FFFFFF"),
    ("Maroon", "#800000"),
    ("Red", "#FF0000"),
    ("Purple", "#800080"),
    ("Fuchsia", "#FF00FF"),
    ("Green", "#008000"),
    ("Lime", "#00FF00"),
    ("Olive", "#808000"),
    ("Yellow", "#FFFF00"),
    ("Navy", "#000080"),
    ("Blue", "#0000FF"),
    ("Teal", "#008080"),
    ("Aqua", "#00FFFF"),
];

/// The eleven `dashstyle` names in Part 4's order, each with the pattern of the `MSOLINEDASHING`
/// value of its place, 0 to 10 ([MS-ODRAW] section 2.4.15).
const DASH_PATTERNS: [(&str, &str); 11] = [
    ("solid", "1"),
    ("shortdash", "1110"),
    ("shortdot", "10"),
    ("shortdashdot", "111010"),
    ("shortdashdotdot", "11101010"),
    ("dot", "1000"),
    ("dash", "1111000"),
    ("longdash", "11111111000"),
    ("dashdot", "11110001000"),
    ("longdashdot", "111111110001000"),
    ("longdashdotdot", "1111111100010001000"),
];

/// The share of a whole that is its middle, in thousandths of a percent, as a pair.
const CENTER_SHARE: VmlSharePair = VmlSharePair {
    x: 50_000,
    y: 50_000,
};

/// The `arcsize` of a rounded rectangle that states none, "Default is 20%", in thousandths of a
/// percent (Part 4, section 19.1.2.17).
const DEFAULT_ARC_SIZE: i128 = 20_000;

/// A thousandth of a degree as a guide's value.
const DEGREE_THOUSANDTH: i128 = TURN / 360_000;

/// One in the 16.16 fixed form of an opacity with "a trailing f".
const FIXED_ONE: i128 = 1 << 16;

/// An `fd`, a 65536th of a degree, in the angle units of a guide's value: 65536ths of a 60000th of
/// a degree.
const FRACTIONAL_DEGREE: i128 = 60_000;

/// The place of a gradient's last stop, `color2`'s, in thousandths of a percent.
const GRADIENT_END: u32 = 100_000;

/// One line width, in the thousandths of a percent of the line's width a [`DashStop`] is in.
const LINE_WIDTH: u32 = 100_000;

/// An opaque opacity, in the thousandths of a percent `Rgba::opacity` gives a `DrawingML` one in.
const OPAQUE: u32 = 100_000;

/// The parts of one a square root is worked out to in `cosatan2`, `sinatan2` and `ellipse`.
const ROOT_PARTS: i128 = 1 << 30;

/// The share of a shape's width or height an offset or an origin of a shadow may state, "from -50%
/// to 50%", in thousandths of a percent.
const SHADOW_SHARE_LIMIT: i64 = 50_000;

/// The size of a shadow's absent `offset`, "Default is "2pt,2pt"", in thousandths of a point.
const SHADOW_OFFSET: i64 = 2_000;

/// A shape's `v:fill` or `v:stroke` child, as `filled` and `stroked` read it.
#[derive(Clone, Copy)]
enum Child {
    /// The shape has no such child.
    Absent,
    /// The child, with the truth of its `on` when it states one.
    On(Option<bool>),
}

/// A command of a VML path (Part 4, section 19.1.2.14), or one of the editing commands `Ha` to `Hi`
/// that [MS-OI29500] lets a reader ignore.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Command {
    /// `al`: `ae` after a move to the arc's start.
    AngleEllipse,
    /// `ae`: an arc of the ellipse of a centre and two radii from an angle through a turn.
    AngleEllipseTo,
    /// `ar`: `at` after a move to the arc's start.
    Arc,
    /// `at`: a counterclockwise arc of the ellipse in a box between two rays from its centre.
    ArcTo,
    /// `wr`: `ar` drawn clockwise.
    ClockwiseArc,
    /// `wa`: `at` drawn clockwise.
    ClockwiseArcTo,
    /// `x`.
    Close,
    /// `c`.
    CurveTo,
    /// `Ha` to `Hi`, which draw nothing.
    Edit,
    /// `e`: the end of a set of sub-paths.
    End,
    /// `l`.
    LineTo,
    /// `m`.
    MoveTo,
    /// `nf`.
    NoFill,
    /// `ns`.
    NoStroke,
    /// `qx`: quarters of an ellipse, the first starting horizontal.
    QuadrantX,
    /// `qy`: quarters of an ellipse, the first starting vertical.
    QuadrantY,
    /// `qb`.
    QuadraticBezier,
    /// `v`.
    RelativeCurveTo,
    /// `r`.
    RelativeLineTo,
    /// `t`.
    RelativeMoveTo,
}

/// What a shape gives the operands of its formulas (Part 4, section 19.1.2.4).
#[derive(Clone, Copy, Debug)]
struct Inputs<'text> {
    adjust: [i64; ADJUST_VALUES],
    filled: bool,
    limo: Option<&'text str>,
    origin: Point,
    size: Point,
    stroked: bool,
}

/// The VML shape of a legacy drawing that a legacy shape id names, with the part it is in and the
/// part's shapetypes.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct LegacyShape {
    /// The name of the VML drawing part, which resolves the shape's `v:imagedata` relationship.
    pub name: PartName,
    /// The `v:shape`.
    pub shape: ShapeDefinition,
    /// Every `v:shapetype` of the part, for [`TypedShape::new`].
    pub shapetypes: Vec<ShapeTemplate>,
}

impl LegacyShape {
    /// Whether the legacy shape id `id` of an embedded object or a control names the shape, by its
    /// `id` or its `o:spid`: the same text, or `id` as the number after the `_x0000_s` of either.
    /// Part 4 says a legacy shape id "is unique throughout the entire document" and does not state
    /// how it is written in a shape's `id`; the rule is what was read in files Office saved: a
    /// slide's `spid` is `_x0000_s` and the number, the shape's `id` or its `o:spid`; a control's
    /// `spid` is the bare number, the shape's `o:spid`; a sheet's `shapeId` is the number after the
    /// `_x0000_s` of the shape's `id`, or the shape's `o:spid` for an `ActiveX` control.
    #[must_use = "this only returns the answer"]
    pub fn is_named(&self, id: &str) -> bool {
        [self.shape.id.as_deref(), self.shape.spid.as_deref()]
            .into_iter()
            .flatten()
            .any(|shape_id| matches(shape_id, id))
    }
}

/// The shapes of the VML drawing parts a sheet's `legacyDrawingHF` elements name, as
/// [`header_footer_shapes`] gives them.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct HeaderFooterShapes {
    /// The `v:shape` elements of every readable part, in order, each with its part and shapetypes.
    pub shapes: Vec<LegacyShape>,
    /// How many of the named parts gave no shape: a relationship with no part, a part that is
    /// missing and a part that is not XML.
    pub unreadable: usize,
}

/// The place of a sheet's VML shape that its `x:Anchor` states (Part 4, section 19.4.2.3): each
/// corner a column, a row and offsets from the start of the cell.
///
/// Columns and rows count from 0, and offsets are in pixels, as the section states. The section's
/// table measures the bottom offset from the bottom edge of the bottom row, its example from the
/// top edge.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct ClientAnchor {
    /// `LeftColumn`, the column of the left edge.
    pub from_column: u32,
    /// `LeftOffset`, the left edge's distance from the left edge of `from_column`.
    pub from_column_offset: u32,
    /// `TopRow`, the row of the top edge.
    pub from_row: u32,
    /// `TopOffset`, the top edge's distance from the top edge of `from_row`.
    pub from_row_offset: u32,
    /// `RightColumn`, the column of the right edge.
    pub to_column: u32,
    /// `RightOffset`, the right edge's distance from the left edge of `to_column`.
    pub to_column_offset: u32,
    /// `BottomRow`, the row of the bottom edge.
    pub to_row: u32,
    /// `BottomOffset`, the bottom edge's distance from an edge of `to_row` (see above).
    pub to_row_offset: u32,
}

/// The CSS `text-align` of a paragraph of a form control's text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ControlAlignment {
    /// `center`.
    Center,
    /// `justify`.
    Justify,
    /// `left`.
    Left,
    /// `right`.
    Right,
}

/// Whether a check box is checked or an option button selected, as `x:Checked` states it (Part 4,
/// section 19.4.2.11).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ControlState {
    /// `1`, checked or selected.
    Checked,
    /// `2`, a mixed selection.
    Mixed,
    /// `0`, unchecked or unselected.
    Unchecked,
}

/// The `color` of a run of a form control's text.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ControlColor {
    /// `auto`, which names no colour.
    Auto,
    /// A colour, read as [`color`] reads a VML one.
    Rgb(Rgba),
}

/// A paragraph of a form control's text: one `div`.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct ControlParagraph {
    /// The `text-align` of the `div`'s `style`; `None` when it states none of the four.
    pub alignment: Option<ControlAlignment>,
    /// The runs in order, neighbours of one font joined; none for a `div` with no text.
    pub runs: Vec<ControlRun>,
}

/// A run of a form control's text: text with the font the `font` elements around it state, an
/// inner one's attribute over an outer one's.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct ControlRun {
    /// `color`; `None` when no `font` states one that reads.
    pub color: Option<ControlColor>,
    /// `face`, the font's name as written; `None` when no `font` states one.
    pub face: Option<String>,
    /// `size` in twentieths of a point, as Excel writes it: `160` is 8 points. `None` when no
    /// `font` states a whole number.
    pub size: Option<u32>,
    /// The text; a `br` ends a line and is a line feed.
    pub text: String,
}

/// The text of a spreadsheet form control, as [`control_text`] reads it.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct ControlText {
    /// One paragraph for each `div`, in order.
    pub paragraphs: Vec<ControlParagraph>,
}

/// The font of a run of a form control's text, as [`ControlRun`] holds it.
#[derive(Clone, Copy, Debug, Default)]
struct Font<'text> {
    color: Option<ControlColor>,
    face: Option<&'text str>,
    size: Option<u32>,
}

/// The runs of a paragraph of a form control's text as they are read.
#[derive(Debug, Default)]
struct Runs {
    runs: Vec<ControlRun>,
}

/// A line's end in the terms of `DrawingML`: what `a:headEnd` and `a:tailEnd` state (Part 1,
/// section 20.1.8.38).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct LineEnd {
    /// The shape of the end.
    pub kind: LineEndType,
    /// The end's length against the line's width.
    pub length: LineEndLength,
    /// The end's width against the line's width.
    pub width: LineEndWidth,
}

/// A parameter of a path or a text rectangle, before the formulas are worked out.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Parameter {
    /// `#n`, the adjust value `n`.
    Adjust(usize),
    /// `@n`, the value of the formula `n`.
    Formula(usize),
    /// A whole number.
    Number(i64),
}

/// The drawing of a path: the sets of sub-paths `e` ended, the set being drawn, and the pen.
#[derive(Debug)]
struct Pen {
    commands: Vec<PathCommand>,
    filled: bool,
    open: bool,
    paths: Vec<OutlinePath>,
    place: Place,
    start: Place,
    stroked: bool,
    /// The `MoveTo` of a sub-path `qb` began, which takes the sub-path's last point.
    unstarted: Option<usize>,
}

/// A command of a path with its parameters.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Step {
    command: Command,
    parameters: Vec<Parameter>,
}

/// Whether a VML shape is filled or stroked: its own `filled` or `stroked`, which its child's `on`
/// "overrides"; each "Default is true" (Part 4, sections 19.1.2.5, 19.1.2.19 and 19.1.2.21).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Toggle {
    /// What the standard decides: the child's `on` when stated, else the shape's attribute.
    Decided(bool),
    /// The child states no `on`, whose default is `child`, and the shape states `shape`: Part 4
    /// does not say whether an absent `on` overrides the shape's attribute.
    Open {
        /// The default of the child's absent `on`.
        child: bool,
        /// The shape's own `filled` or `stroked`.
        shape: bool,
    },
}

/// A `v:shape` with the `v:shapetype` its `type` names, whose properties the shape's own override
/// one by one (Part 4, sections 19.1.2.19 and 19.1.2.20).
#[derive(Clone, Copy, Debug)]
pub struct TypedShape<'node, X: UserData> {
    shape: &'node ShapeDefinitionWith<X>,
    shapetype: Option<&'node ShapeTemplateWith<X>>,
}

/// A coordinate of a point of a VML line, polyline or curve: a number with the unit it was written
/// with.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct VmlCoordinate {
    /// The number in thousandths of `unit`, to the nearest: `1.5in` is 1500.
    pub thousandths: i64,
    /// The unit written after the number.
    pub unit: VmlUnit,
}

/// The kind of fill a `v:fill` or a stroke states with `type` or `filltype` (Part 4, sections
/// 19.1.2.5 and 19.1.2.21).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum VmlFillKind {
    /// `frame`: "The fill image becomes a border for the shape."
    Frame,
    /// `gradient`; only a `v:fill` states it.
    Gradient,
    /// `gradientradial`; only a `v:fill` states it.
    GradientRadial,
    /// `pattern`: "The fill image is stretched to form a pattern."
    Pattern,
    /// `solid`: "The fill pattern is solid."
    Solid,
    /// `tile`: "The fill image is tiled."
    Tile,
}

/// How the image of a fill or of a stroke keeps its aspect ratio (Part 4, sections 19.1.2.5 and
/// 19.1.2.21).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum VmlImageAspect {
    /// `atleast`: "Image is at least as big as imagesize."
    AtLeast,
    /// `atmost`: "Image is no bigger than imagesize."
    AtMost,
    /// `ignore`: "Ignore aspect issues."
    Ignore,
}

/// The picture a `v:fill` or a stroke fills with, and the colours of a pattern (Part 4, sections
/// 19.1.2.5 and 19.1.2.21).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct VmlImageFill {
    /// `alignshape` of a fill, `imagealignshape` of a stroke: "If true, the image is aligned with
    /// the shape. Otherwise, it is aligned with the containing scope. Default is true."
    pub aligned_with_shape: bool,
    /// `aspect` of a fill, `imageaspect` of a stroke: "Default is ignore."
    pub aspect: VmlImageAspect,
    /// The colour that replaces the picture's coloured parts: of a stroke "the stroke color is
    /// used in colored parts of the source image", the stroke's `color`, else the shape's
    /// `strokecolor`, "Default is black"; of a fill `color`, else the shape's `fillcolor`,
    /// "Default is white".
    pub color: Rgba,
    /// The colour that replaces the picture's black parts when the kind is `Pattern`: "The color2
    /// defines an alternate color to use in place of black in the source image". Of a stroke
    /// "Default is no value", of a fill "Default is white".
    pub color2: Option<Rgba>,
    /// `filltype` of a stroke, `type` of a fill: "Default is solid." A stroke's `gradient` and
    /// `gradientradial` are no value of its list, so they read as `Solid`.
    pub kind: VmlFillKind,
    /// `o:href`: "the URL to the original image file. Used only if the picture has been linked and
    /// embedded. Default is no value."
    pub original: Option<String>,
    /// `r:id`, else `o:relid`: the relationship "to the image". Default is no value.
    pub relationship: Option<String>,
    /// `size` of a fill, `imagesize` of a stroke, as written: "Default is the size of the image",
    /// so `None` is the picture's own size, and so is a size that cannot be read.
    pub size: Option<VmlPoint>,
    /// `src`: "the source image to load". Default is no value.
    pub source: Option<String>,
}

/// The centre rectangle of a radial gradient: each number a share of the shape's width or height
/// in thousandths of a percent, so a quarter is 25000 (Part 4, section 19.1.2.5).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct VmlFocusRectangle {
    /// The share of the shape's height, from `focussize`; 0 when absent.
    pub height: i64,
    /// The share of the shape's width from its left edge, from `focusposition`; 0 when absent.
    pub left: i64,
    /// The share of the shape's height from its top edge, from `focusposition`; 0 when absent.
    pub top: i64,
    /// The share of the shape's width, from `focussize`; 0 when absent.
    pub width: i64,
}

/// One side of the `size` of a fill image (Part 4, section 19.1.2.5).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum VmlFillLength {
    /// A number with its unit as written, such as `25pt`; with no unit, a pixel.
    Length(VmlCoordinate),
    /// "Default is the native image pixel size."
    Native,
    /// A percent, in thousandths of a percent: the picture's or the shape's, which the caller
    /// chooses.
    Share(i64),
}

/// The size of the first tile of a fill image.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct VmlFillSize {
    /// The height; native when `size` is absent.
    pub height: VmlFillLength,
    /// The width; native when `size` is absent.
    pub width: VmlFillLength,
}

/// A point as shares of a width and a height, each in thousandths of a percent.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct VmlSharePair {
    /// The share of the width.
    pub x: i64,
    /// The share of the height.
    pub y: i64,
}

/// The placement of the picture of a tile, pattern or frame fill (Part 4, section 19.1.2.5).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct VmlFillPlacement {
    /// `alignshape`, read as [`fill_image`] reads it: "Default is true."
    pub aligned_with_shape: bool,
    /// `aspect`, read as [`fill_image`] reads it: "Default is ignore."
    pub aspect: VmlImageAspect,
    /// `origin`: the image's origin as shares of the image's width and height from its top left
    /// corner, "Default is the center of the image", 50000 and 50000.
    pub origin: VmlSharePair,
    /// `position`: where the origin lies as shares of the shape's width and height from its top
    /// left corner. Part 4 gives no default: absent, 0 and 0.
    pub position: VmlSharePair,
    /// `size`: the size of the first tile.
    pub size: VmlFillSize,
}

/// A VML gradient fill in the terms of a `DrawingML` one (Part 4, section 19.1.2.5).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct VmlGradient {
    /// `angle` in 60000ths of a degree, counter-clockwise from a vector from left to right; 0 when
    /// absent.
    pub angle: i64,
    /// `focus` in percent, from -100 to 100; 0 when absent. It is not applied to `stops`.
    pub focus: i32,
    /// The centre rectangle of a radial gradient, from `focusposition` and `focussize`.
    pub focus_rectangle: VmlFocusRectangle,
    /// Whether the type is `gradientRadial`.
    pub radial: bool,
    /// The colours in the order of their places, from `color` at 0 to `color2` at 100000.
    pub stops: Vec<GradientStop>,
}

/// The outline of a VML shape in its own coordinate space (Part 4, sections 19.1.2.4, 19.1.2.6 and
/// 19.1.2.14): each set of sub-paths that `e` ends, with every `@n` and `#n` worked out.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct VmlOutline {
    /// `coordorigin`: the coordinate at the top left of the shape's frame; absent, "0,0".
    pub origin: Point,
    /// The sets of sub-paths, in the path's order; a set with `nf` is not filled, one with `ns`
    /// not stroked.
    pub paths: Vec<OutlinePath>,
    /// `coordsize`: how many units the shape's frame is across and down; absent, "1000,1000".
    pub size: Point,
    /// The `textboxrect` of the shape's `v:path`, else of its shapetype's: each rectangle's left,
    /// top, right and bottom, read as a path's parameters, the sets of four separated by
    /// semicolons (section 19.1.2.14). With no `textboxrect`, the one rectangle of the coordinate
    /// space, `origin` to `origin` plus `size`; none when it cannot be read.
    pub text_rectangles: Vec<[i64; 4]>,
}

/// A point of a VML line, polyline or curve, as the file writes it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct VmlPoint {
    /// The distance across.
    pub x: VmlCoordinate,
    /// The distance down.
    pub y: VmlCoordinate,
}

/// The points a VML line, polyline or curve states, each coordinate with the unit it was written
/// with, and how they are joined (Part 4, sections 19.1.2.3, 19.1.2.12 and 19.1.2.15).
///
/// A unit is kept as written: "If the parent is not a VML element, the default unit is a pixel",
/// so a number with no unit is a pixel or a unit of the parent's coordinate space, which the
/// caller knows.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct VmlPoints {
    /// A move to the first point, then a line to each next point, or one cubic curve.
    pub steps: Vec<VmlStep>,
}

/// What a `v:shadow` states, each attribute with Part 4's default when it is absent or cannot be
/// read (section 19.1.2.18).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct VmlShadow {
    /// `color`: "the color of the primary shadow. Default is gray (RGB 128,128,128)", with the
    /// shadow's `opacity`.
    pub color: Rgba,
    /// `color2`: "the color of the second shadow, or highlight in an embossed or engraved shadow.
    /// Default is light gray (RGB 203,203,203)", with the shadow's `opacity`.
    pub color2: Rgba,
    /// `type`: "Default is single."
    pub kind: VmlShadowKind,
    /// `matrix`: "sxx , sxy , syx , syy , px , py", each number in billionths, `None` where the
    /// place is empty or no number; the whole is `None` when the attribute is absent, "Default is
    /// no value", or does not hold six places. "If the offset attribute is in absolute units then
    /// px , py are in 1/EMU units; otherwise they are an inverse fraction of the shape size."
    pub matrix: Option<[Option<i64>; 6]>,
    /// `obscured`: "If true, the shadow is transparent if there is no fill on the shape." Default
    /// is false.
    pub obscured: bool,
    /// `offset`: "the primary shadow's x,y offset from the shape's location. Default is "2pt,2pt"".
    pub offset: VmlShadowOffset,
    /// `offset2`: "the secondary shadow's x,y offset from the shape's location. Default is
    /// "-2pt,-2pt""; for an emboss, the offset turned round, as Word draws it.
    pub offset2: VmlShadowOffset,
    /// `on`: "Specifies whether to show a shadow. Default is true."
    pub on: bool,
    /// `origin`: "the center of the shadow relative to the shape's origin", a share of the
    /// shape's width and of its height, each in thousandths of a percent, from -50% to 50%; each is
    /// written as a percent or as a fraction. "Default is "0,0"".
    pub origin: [i64; 2],
}

/// One distance of a shadow's offset: "either an absolute measurement or a fractional value of the
/// shape dimensions, from -50% to 50%" (Part 4, section 19.1.2.18).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum VmlShadowDistance {
    /// An absolute measurement, in thousandths of a point; a number with no unit is a pixel.
    Points(i64),
    /// A share of the shape's width, for an x, or of its height, for a y, in thousandths of a
    /// percent.
    Share(i64),
}

/// The kind of shadow `type` states (Part 4, sections 19.1.2.18 and 19.1.3.6).
///
/// The attribute's table also lists `shaperelative` and `drawingrelative`, which the type
/// `ST_ShadowType` does not hold, so they read as `Single`, the default.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum VmlShadowKind {
    /// `double`: "color2 and offset2 are used for the second shadow's color and offset."
    Double,
    /// `emboss`: "The shadow has an embossed look. Similar to double."
    Emboss,
    /// `perspective`: "Perspective shadow."
    Perspective,
    /// `single`: "Single shadow."
    Single,
}

/// A shadow's x and y offset.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct VmlShadowOffset {
    /// The distance across.
    pub x: VmlShadowDistance,
    /// The distance down.
    pub y: VmlShadowDistance,
}

/// One step of a VML line, polyline or curve.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum VmlStep {
    /// A cubic curve from the pen.
    Cubic {
        /// The first control point.
        control_1: VmlPoint,
        /// The second control point.
        control_2: VmlPoint,
        /// Where the curve ends.
        end: VmlPoint,
    },
    /// A line from the pen.
    Line(VmlPoint),
    /// Where the pen starts.
    Move(VmlPoint),
}

/// The unit of a coordinate of a VML line, polyline or curve: "Allowed units are in, cm, mm, pt,
/// pc and px" (Part 4, sections 19.1.2.3, 19.1.2.12 and 19.1.2.15).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum VmlUnit {
    /// `cm`.
    Cm,
    /// `in`.
    In,
    /// `mm`.
    Mm,
    /// No unit: a pixel, or a unit of the parent's coordinate space when the parent is a VML
    /// element.
    None,
    /// `pc`.
    Pc,
    /// `pt`.
    Pt,
    /// `px`.
    Px,
}

/// Whether a shape is displayed, as the `visibility` property of its style states it (Part 4,
/// section 19.1.2.19): "Only inherit and hidden are used; any other values are mapped to inherit."
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Visibility {
    /// "The shape is not visible, but is still part of the flow of the objects in the browser."
    Hidden,
    /// "The visibility state is inherited from the parent of the shape." The parent's state is
    /// the caller's to know: [`visibility`] reads one style.
    Inherit,
}

/// A VML element with `filled` and `v:fill` children; the first `v:fill` is the one read.
pub trait FillToggle {
    /// Whether the element is filled: its `filled` and its `v:fill` child's `on` together.
    fn fill_toggle(&self) -> Toggle;
}

/// A VML element with a `fillcolor` and `v:fill` children; the first `v:fill` is the one read.
/// A `v:shape` also has its shapetype's, read where its own states nothing.
pub trait FillSource {
    /// What the `v:fill` nodes hold in `user_data`.
    type User: UserData;

    /// The element's own `fillcolor`, then its shapetype's, each if stated.
    fn fill_colors(&self) -> [Option<&str>; 2];

    /// The element's own `v:fill`, then its shapetype's, each if there is one.
    fn fill_layers(&self) -> [Option<&ShapeFillPropertiesWith<Self::User>>; 2];
}

/// A VML element with `v:shadow` children; the first `v:shadow` is the one read. A `v:shape` also
/// has its shapetype's, read where it has none of its own.
pub trait ShadowSource {
    /// What the `v:shadow` nodes hold in `user_data`.
    type User: UserData;

    /// The element's own `v:shadow`, then its shapetype's, each if there is one.
    fn shadow_layers(&self) -> [Option<&ShadowEffectWith<Self::User>>; 2];
}

/// A VML element with a `strokecolor` and `v:stroke` children; the first `v:stroke` is the one
/// read. A `v:shape` also has its shapetype's, read where its own states nothing.
pub trait StrokeSource {
    /// What the `v:stroke` nodes hold in `user_data`.
    type User: UserData;

    /// The element's own `strokecolor`, then its shapetype's, each if stated.
    fn stroke_colors(&self) -> [Option<&str>; 2];

    /// The element's own `v:stroke`, then its shapetype's, each if there is one.
    fn stroke_layers(&self) -> [Option<&LineStrokeSettingsWith<Self::User>>; 2];
}

/// A VML shape with `stroked` and `v:stroke` children; the first `v:stroke` is the one read.
pub trait StrokeToggle {
    /// Whether the shape is stroked: its `stroked` and its `v:stroke` child's `on` together.
    fn stroke_toggle(&self) -> Toggle;
}

impl<X: UserData> FillToggle for DocumentBackgroundWith<X> {
    fn fill_toggle(&self) -> Toggle {
        let child = self
            .shape_fill_properties
            .as_ref()
            .map_or(Child::Absent, |fill| {
                Child::On(true_false(fill.on.as_ref()))
            });
        toggle(true_false(self.filled.as_ref()), child)
    }
}

/// A `v:group` has no `strokecolor`, so its stroke's colour is the `v:stroke`'s own or the default.
impl<X: UserData> StrokeSource for ShapeGroupWith<X> {
    type User = X;

    fn stroke_colors(&self) -> [Option<&str>; 2] {
        [None, None]
    }

    fn stroke_layers(&self) -> [Option<&LineStrokeSettingsWith<X>>; 2] {
        let own = self.content.iter().find_map(|item| {
            if let ShapeGroupContentWith::LineStrokeSettings(stroke) = item {
                Some::<&LineStrokeSettingsWith<X>>(stroke)
            } else {
                None
            }
        });
        [own, None]
    }
}

impl<'node, X: UserData> TypedShape<'node, X> {
    /// The shape's first `v:fill`, else its shapetype's, whole and never merged.
    ///
    /// "Attributes defined in the shape override any that appear in the
    /// shapetype" (Part 4, 19.1.2.20).
    #[must_use = "this only returns the value"]
    pub fn fill(&self) -> Option<&'node ShapeFillPropertiesWith<X>> {
        shape_child(self.shape, |item| {
            if let ShapeDefinitionContentWith::ShapeFillProperties(found) = item {
                Some::<&ShapeFillPropertiesWith<X>>(found)
            } else {
                None
            }
        })
        .or_else(|| {
            let kind = self.shapetype?;
            shapetype_child(kind, |item| {
                if let ShapeElementContentWith::ShapeFillProperties(found) = item {
                    Some::<&ShapeFillPropertiesWith<X>>(found)
                } else {
                    None
                }
            })
        })
    }

    /// An attribute of the shape's first `v:fill`, else of its shapetype's (Part 4, 19.1.2.20).
    pub fn fill_attribute<T, F>(&self, attribute: F) -> Option<&'node T>
    where
        T: ?Sized,
        F: Fn(&'node ShapeFillPropertiesWith<X>) -> Option<&'node T>,
    {
        shape_fill(self.shape)
            .and_then(&attribute)
            .or_else(|| self.shapetype.and_then(shapetype_fill).and_then(attribute))
    }

    /// The shape's `fillcolor`, else its shapetype's.
    ///
    /// "Attributes defined in the shape override any that appear in the
    /// shapetype" (Part 4, 19.1.2.20).
    #[must_use = "this only returns the value"]
    pub fn fill_color(&self) -> Option<&'node str> {
        self.shape
            .fillcolor
            .as_deref()
            .or_else(|| self.shapetype?.fillcolor.as_deref())
    }

    /// The `blacklevel` of the shape's `v:imagedata`, else its shapetype's, as a
    /// number (see [`image_level`]).
    ///
    /// "Attributes defined in the shape override any that appear in the
    /// shapetype" (Part 4, 19.1.2.20).
    #[must_use = "this only returns the value"]
    pub fn image_black_level(&self) -> Option<f64> {
        self.image_level(|data| data.blacklevel.as_deref())
    }

    /// The shape's first `v:imagedata`, else its shapetype's, whole and never merged.
    ///
    /// "Attributes defined in the shape override any that appear in the
    /// shapetype" (Part 4, 19.1.2.20).
    #[must_use = "this only returns the value"]
    pub fn image_data(&self) -> Option<&'node ImageDataWith<X>> {
        shape_child(self.shape, |item| {
            if let ShapeDefinitionContentWith::ImageData(found) = item {
                Some::<&ImageDataWith<X>>(found)
            } else {
                None
            }
        })
        .or_else(|| {
            let kind = self.shapetype?;
            shapetype_child(kind, |item| {
                if let ShapeElementContentWith::ImageData(found) = item {
                    Some::<&ImageDataWith<X>>(found)
                } else {
                    None
                }
            })
        })
    }

    /// The `gain` of the shape's `v:imagedata`, else its shapetype's, as a number (see
    /// [`image_level`]).
    ///
    /// "Attributes defined in the shape override any that appear in the
    /// shapetype" (Part 4, 19.1.2.20).
    #[must_use = "this only returns the value"]
    pub fn image_gain(&self) -> Option<f64> {
        self.image_level(|data| data.gain.as_deref())
    }

    /// The `gamma` of the shape's `v:imagedata`, else its shapetype's, as a number (see
    /// [`image_level`]).
    ///
    /// "Attributes defined in the shape override any that appear in the
    /// shapetype" (Part 4, 19.1.2.20).
    #[must_use = "this only returns the value"]
    pub fn image_gamma(&self) -> Option<f64> {
        self.image_level(|data| data.gamma.as_deref())
    }

    /// One level attribute of the shape's `v:imagedata`, else of its shapetype's, read by
    /// [`image_level`].
    fn image_level<D>(&self, from_data: D) -> Option<f64>
    where
        D: Fn(&'node ImageDataWith<X>) -> Option<&'node str>,
    {
        let own = shape_child(self.shape, |item| {
            if let ShapeDefinitionContentWith::ImageData(data) = item {
                from_data(data)
            } else {
                None
            }
        });
        let text = own.or_else(|| {
            shapetype_child(self.shapetype?, |item| {
                if let ShapeElementContentWith::ImageData(data) = item {
                    from_data(data)
                } else {
                    None
                }
            })
        });
        image_level(text)
    }

    /// `shape` with the first of `shapetypes` its `type` names (see `shapetype`).
    #[must_use = "this only returns the value"]
    pub fn new<I>(shape: &'node ShapeDefinitionWith<X>, shapetypes: I) -> Self
    where
        I: IntoIterator<Item = &'node ShapeTemplateWith<X>>,
    {
        Self {
            shape,
            shapetype: shapetype(shape, shapetypes),
        }
    }

    /// The shape's first `v:shadow`, else its shapetype's, whole and never merged.
    ///
    /// "Attributes defined in the shape override any that appear in the
    /// shapetype" (Part 4, 19.1.2.20).
    #[must_use = "this only returns the value"]
    pub fn shadow(&self) -> Option<&'node ShadowEffectWith<X>> {
        shape_child(self.shape, |item| {
            if let ShapeDefinitionContentWith::ShadowEffect(found) = item {
                Some::<&ShadowEffectWith<X>>(found)
            } else {
                None
            }
        })
        .or_else(|| {
            let kind = self.shapetype?;
            shapetype_child(kind, |item| {
                if let ShapeElementContentWith::ShadowEffect(found) = item {
                    Some::<&ShadowEffectWith<X>>(found)
                } else {
                    None
                }
            })
        })
    }

    /// The `v:shape`.
    #[must_use = "this only returns the value"]
    pub const fn shape(&self) -> &'node ShapeDefinitionWith<X> {
        self.shape
    }

    /// The `v:shapetype` the shape's `type` names, if any.
    #[must_use = "this only returns the value"]
    pub const fn shapetype(&self) -> Option<&'node ShapeTemplateWith<X>> {
        self.shapetype
    }

    /// The shape's first `v:stroke`, else its shapetype's, whole and never merged.
    ///
    /// "Attributes defined in the shape override any that appear in the
    /// shapetype" (Part 4, 19.1.2.20).
    #[must_use = "this only returns the value"]
    pub fn stroke(&self) -> Option<&'node LineStrokeSettingsWith<X>> {
        shape_child(self.shape, |item| {
            if let ShapeDefinitionContentWith::LineStrokeSettings(found) = item {
                Some::<&LineStrokeSettingsWith<X>>(found)
            } else {
                None
            }
        })
        .or_else(|| {
            let kind = self.shapetype?;
            shapetype_child(kind, |item| {
                if let ShapeElementContentWith::LineStrokeSettings(found) = item {
                    Some::<&LineStrokeSettingsWith<X>>(found)
                } else {
                    None
                }
            })
        })
    }

    /// An attribute of the shape's first `v:stroke`, else of its shapetype's (Part 4, 19.1.2.20).
    pub fn stroke_attribute<T, F>(&self, attribute: F) -> Option<&'node T>
    where
        T: ?Sized,
        F: Fn(&'node LineStrokeSettingsWith<X>) -> Option<&'node T>,
    {
        shape_stroke(self.shape).and_then(&attribute).or_else(|| {
            self.shapetype
                .and_then(shapetype_stroke)
                .and_then(attribute)
        })
    }

    /// The shape's `strokecolor`, else its shapetype's.
    ///
    /// "Attributes defined in the shape override any that appear in the
    /// shapetype" (Part 4, 19.1.2.20).
    #[must_use = "this only returns the value"]
    pub fn stroke_color(&self) -> Option<&'node str> {
        self.shape
            .strokecolor
            .as_deref()
            .or_else(|| self.shapetype?.strokecolor.as_deref())
    }

    /// The shape's `strokeweight`, else its shapetype's.
    ///
    /// "Attributes defined in the shape override any that appear in the
    /// shapetype" (Part 4, 19.1.2.20).
    #[must_use = "this only returns the value"]
    pub fn stroke_weight(&self) -> Option<&'node str> {
        self.shape
            .strokeweight
            .as_deref()
            .or_else(|| self.shapetype?.strokeweight.as_deref())
    }

    /// The shape's first `v:textbox`, else its shapetype's, whole and never merged.
    ///
    /// "Attributes defined in the shape override any that appear in the
    /// shapetype" (Part 4, 19.1.2.20).
    #[must_use = "this only returns the value"]
    pub fn text_box(&self) -> Option<&'node TextBoxWith<X>> {
        shape_child(self.shape, |item| {
            if let ShapeDefinitionContentWith::TextBox(found) = item {
                Some::<&TextBoxWith<X>>(found)
            } else {
                None
            }
        })
        .or_else(|| {
            let kind = self.shapetype?;
            shapetype_child(kind, |item| {
                if let ShapeElementContentWith::TextBox(found) = item {
                    Some::<&TextBoxWith<X>>(found)
                } else {
                    None
                }
            })
        })
    }

    /// The shape's first `v:textpath`, else its shapetype's, whole and never merged.
    ///
    /// "Attributes defined in the shape override any that appear in the
    /// shapetype" (Part 4, 19.1.2.20).
    #[must_use = "this only returns the value"]
    pub fn text_path(&self) -> Option<&'node TextLayoutPathWith<X>> {
        shape_child(self.shape, |item| {
            if let ShapeDefinitionContentWith::TextLayoutPath(found) = item {
                Some::<&TextLayoutPathWith<X>>(found)
            } else {
                None
            }
        })
        .or_else(|| {
            let kind = self.shapetype?;
            shapetype_child(kind, |item| {
                if let ShapeElementContentWith::TextLayoutPath(found) = item {
                    Some::<&TextLayoutPathWith<X>>(found)
                } else {
                    None
                }
            })
        })
    }

    /// An attribute (`fitshape`, `fitpath`, `trim`, `xscale`, `on`, `string` or `style`) of the
    /// shape's first `v:textpath`, else of its shapetype's.
    ///
    /// "Attributes defined in the shape override any that appear in the
    /// shapetype" (Part 4, 19.1.2.20).
    pub fn text_path_attribute<T, F>(&self, attribute: F) -> Option<&'node T>
    where
        T: ?Sized,
        F: Fn(&'node TextLayoutPathWith<X>) -> Option<&'node T>,
    {
        shape_text_path(self.shape)
            .and_then(&attribute)
            .or_else(|| {
                self.shapetype
                    .and_then(shapetype_text_path)
                    .and_then(attribute)
            })
    }
}

impl<X: UserData> FillToggle for TypedShape<'_, X> {
    fn fill_toggle(&self) -> Toggle {
        layered_toggle(
            [
                (self.shape.filled.as_ref(), shape_fill(self.shape)),
                self.shapetype.map_or((None, None), |template| {
                    (template.filled.as_ref(), shapetype_fill(template))
                }),
            ],
            |fill| fill.on.as_ref(),
        )
    }
}

impl<X: UserData> FillSource for TypedShape<'_, X> {
    type User = X;

    fn fill_colors(&self) -> [Option<&str>; 2] {
        [
            self.shape.fillcolor.as_deref(),
            self.shapetype.and_then(|kind| kind.fillcolor.as_deref()),
        ]
    }

    fn fill_layers(&self) -> [Option<&ShapeFillPropertiesWith<X>>; 2] {
        [
            shape_fill(self.shape),
            self.shapetype.and_then(shapetype_fill),
        ]
    }
}

impl<X: UserData> ShadowSource for TypedShape<'_, X> {
    type User = X;

    fn shadow_layers(&self) -> [Option<&ShadowEffectWith<X>>; 2] {
        [
            shape_child(self.shape, |item| {
                if let ShapeDefinitionContentWith::ShadowEffect(found) = item {
                    Some::<&ShadowEffectWith<X>>(found)
                } else {
                    None
                }
            }),
            self.shapetype.and_then(|kind| {
                shapetype_child(kind, |item| {
                    if let ShapeElementContentWith::ShadowEffect(found) = item {
                        Some::<&ShadowEffectWith<X>>(found)
                    } else {
                        None
                    }
                })
            }),
        ]
    }
}

impl<X: UserData> StrokeSource for TypedShape<'_, X> {
    type User = X;

    fn stroke_colors(&self) -> [Option<&str>; 2] {
        [
            self.shape.strokecolor.as_deref(),
            self.shapetype.and_then(|kind| kind.strokecolor.as_deref()),
        ]
    }

    fn stroke_layers(&self) -> [Option<&LineStrokeSettingsWith<X>>; 2] {
        [
            shape_stroke(self.shape),
            self.shapetype.and_then(shapetype_stroke),
        ]
    }
}

impl<X: UserData> StrokeToggle for TypedShape<'_, X> {
    fn stroke_toggle(&self) -> Toggle {
        layered_toggle(
            [
                (self.shape.stroked.as_ref(), shape_stroke(self.shape)),
                self.shapetype.map_or((None, None), |template| {
                    (template.stroked.as_ref(), shapetype_stroke(template))
                }),
            ],
            |stroke| stroke.on.as_ref(),
        )
    }
}

impl Command {
    /// The command `letters` spells.
    fn named(letters: &str) -> Option<Self> {
        if let [b'H' | b'h', b'a'..=b'i'] = letters.as_bytes() {
            return Some(Self::Edit);
        }
        Some(match letters {
            "ae" => Self::AngleEllipseTo,
            "al" => Self::AngleEllipse,
            "ar" => Self::Arc,
            "at" => Self::ArcTo,
            "c" => Self::CurveTo,
            "e" => Self::End,
            "l" => Self::LineTo,
            "m" => Self::MoveTo,
            "nf" => Self::NoFill,
            "ns" => Self::NoStroke,
            "qb" => Self::QuadraticBezier,
            "qx" => Self::QuadrantX,
            "qy" => Self::QuadrantY,
            "r" => Self::RelativeLineTo,
            "t" => Self::RelativeMoveTo,
            "v" => Self::RelativeCurveTo,
            "wa" => Self::ClockwiseArcTo,
            "wr" => Self::ClockwiseArc,
            "x" => Self::Close,
            _ => return None,
        })
    }

    /// The command `text` starts with, two letters before one, and the text after it.
    fn read(text: &str) -> Option<(Self, &str)> {
        text.get(..2)
            .and_then(Self::named)
            .zip(text.get(2..))
            .or_else(|| Self::named(text.get(..1)?).zip(text.get(1..)))
    }

    /// Whether the command takes `count` parameters: its group exactly, or for a command the table
    /// marks repeatable, one group or more; `qb` takes two points or more.
    const fn takes(self, count: usize) -> bool {
        let group = match self {
            Self::Close | Self::Edit | Self::End | Self::NoFill | Self::NoStroke => {
                return count == 0;
            }
            Self::MoveTo => return count == 2,
            Self::QuadraticBezier => return count >= 4 && count.is_multiple_of(2),
            Self::LineTo
            | Self::QuadrantX
            | Self::QuadrantY
            | Self::RelativeLineTo
            | Self::RelativeMoveTo => 2,
            Self::AngleEllipse | Self::AngleEllipseTo | Self::CurveTo | Self::RelativeCurveTo => 6,
            Self::Arc | Self::ArcTo | Self::ClockwiseArc | Self::ClockwiseArcTo => 8,
        };
        count > 0 && count.is_multiple_of(group)
    }
}

impl<'text> Font<'text> {
    /// Whether `run` is in this font.
    fn holds(&self, run: &ControlRun) -> bool {
        run.color == self.color && run.face.as_deref() == self.face && run.size == self.size
    }

    /// The font of the text a `font` element holds: each attribute it states that reads, over
    /// this one's.
    fn within(self, element: &'text Element) -> Self {
        let attribute = |name: &str| element.attribute(&Namespace::None, name);
        Self {
            color: attribute("color").and_then(control_color).or(self.color),
            face: attribute("face").or(self.face),
            size: attribute("size").and_then(whole_number).or(self.size),
        }
    }
}

impl Inputs<'_> {
    /// The value of the operand `token` of a formula that follows the formulas `earlier`: a number,
    /// `#n`, `@n` of an earlier formula, or a name.
    fn argument(&self, token: &str, earlier: &[i64]) -> Option<i64> {
        match path_parameter(token) {
            Some(Parameter::Adjust(index)) => self.adjust.get(index).copied(),
            Some(Parameter::Formula(index)) => earlier.get(index).copied(),
            Some(Parameter::Number(number)) => Some(number),
            None => self.name(token),
        }
    }

    /// The value of a name section 19.1.2.4 lists, in any case, as the standard's own examples
    /// write `pixelWidth`, and of `lineDrawn`, which the list does not hold but the standard's
    /// own shapetype `_x0000_t75` writes: it says whether the line is drawn, as `hasstroke` does,
    /// so it is `hasstroke`'s value. The outline has no device and no frame: a pixel and an EMU are each one
    /// unit of the coordinate space, a line is one pixel wide, and a half rounds down.
    fn name(&self, written: &str) -> Option<i64> {
        let half = |length: i64| length.div_euclid(2);
        let limo = || pair(self.limo.unwrap_or("0,0"));
        Some(match written.to_ascii_lowercase().as_str() {
            "emuheight" | "height" | "pixelheight" => self.size.y,
            "emuheight2" => half(self.size.y),
            "emuwidth" | "pixelwidth" | "width" => self.size.x,
            "emuwidth2" => half(self.size.x),
            "hasfill" => i64::from(self.filled),
            "hasstroke" | "linedrawn" => i64::from(self.stroked),
            "pixellinewidth" => 1,
            "xcenter" => self.origin.x + half(self.size.x),
            "xlimo" => limo()?.x,
            "ycenter" => self.origin.y + half(self.size.y),
            "ylimo" => limo()?.y,
            _ => return None,
        })
    }
}

impl Pen {
    /// One group of `al`, `moved`, or `ae`: a centre, the two radii [MS-ODRAW] gives the binary
    /// form's angle ellipse, a start angle and how far the arc turns from it, as Word draws it,
    /// in the fd [MS-OI29500] gives, counterclockwise on the page from the x axis.
    fn angle_ellipse(
        &mut self,
        [x, y, width, height, start, turn]: [i128; 6],
        moved: bool,
    ) -> Option<()> {
        let radii = (width.abs() * SCALE, height.abs() * SCALE);
        let turned = |fd: i128| -fd * FRACTIONAL_DEGREE;
        self.arc(
            place(x, y),
            radii,
            (turned(start), turned(start + turn)),
            moved,
        )
    }

    /// The ellipse of `centre` and `radii` from its own angle `begin` to `end`, after a move or a
    /// line to its start.
    fn arc(
        &mut self,
        centre: Place,
        radii: (i128, i128),
        (begin, end): (i128, i128),
        moved: bool,
    ) -> Option<()> {
        let first = ellipse_point(centre, radii, begin)?;
        if moved {
            self.move_to(first);
        } else {
            self.line_to(first);
        }
        for [control_1, control_2, to] in ellipse_arc(centre, radii, begin, end)? {
            self.cubic_to(control_1, control_2, to);
        }
        Some(())
    }

    /// One group of `at`, `ar`, `wa` or `wr`: the ellipse in the box `left`, `top`, `right` and
    /// `bottom`, from where the ray from its centre through the start point meets it to where the
    /// ray through the end point does; a whole turn when the two rays are one.
    fn bounded_arc(
        &mut self,
        [left, top, right, bottom, start_x, start_y, end_x, end_y]: [i128; 8],
        clockwise: bool,
        moved: bool,
    ) -> Option<()> {
        let centre = ((left + right) * SCALE / 2, (top + bottom) * SCALE / 2);
        let radii = (
            (right - left).abs() * SCALE / 2,
            (bottom - top).abs() * SCALE / 2,
        );
        let ray = |x: i128, y: i128| angle(x * SCALE - centre.0, y * SCALE - centre.1);
        let begin = parameter(ray(start_x, start_y), radii)?;
        let towards = parameter(ray(end_x, end_y), radii)?;
        let apart = if clockwise {
            towards - begin
        } else {
            begin - towards
        };
        let span = match apart.rem_euclid(TURN) {
            0 => TURN,
            within => within,
        };
        let end = if clockwise {
            begin + span
        } else {
            begin - span
        };
        self.arc(centre, radii, (begin, end), moved)
    }

    /// `x`: a line back to the sub-path's start.
    fn close(&mut self) {
        self.starts();
        self.commands.push(PathCommand::Close);
        self.place = self.start;
        self.open = false;
    }

    fn cubic_to(&mut self, control_1: Place, control_2: Place, end: Place) {
        self.commands.push(PathCommand::CubicTo {
            control_1: point(control_1),
            control_2: point(control_2),
            end: point(end),
        });
        self.place = end;
        self.open = true;
    }

    /// `e`: the set drawn so far becomes a path, unless it is empty.
    fn end_set(&mut self) {
        self.settle();
        if !self.commands.is_empty() {
            self.paths.push(OutlinePath {
                commands: mem::take(&mut self.commands),
                fill: if self.filled {
                    PathFill::Norm
                } else {
                    PathFill::None
                },
                stroke: self.stroked,
            });
        }
        self.filled = true;
        self.stroked = true;
    }

    /// The paths, the set after the last `e` among them.
    fn finish(mut self) -> Vec<OutlinePath> {
        self.end_set();
        self.paths
    }

    fn line_to(&mut self, to: Place) {
        self.commands.push(PathCommand::LineTo(point(to)));
        self.place = to;
        self.open = true;
    }

    fn move_to(&mut self, to: Place) {
        self.settle();
        self.commands.push(PathCommand::MoveTo(point(to)));
        self.place = to;
        self.start = to;
        self.open = true;
    }

    const fn new() -> Self {
        Self {
            commands: Vec::new(),
            filled: true,
            open: false,
            paths: Vec::new(),
            place: (0, 0),
            start: (0, 0),
            stroked: true,
            unstarted: None,
        }
    }

    fn quad_to(&mut self, control: Place, end: Place) {
        self.commands.push(PathCommand::QuadTo {
            control: point(control),
            end: point(end),
        });
        self.place = end;
        self.open = true;
    }

    /// A quarter of the ellipse whose axes run through the pen and `end`, starting along the x
    /// axis when `horizontal`, else along the y axis.
    fn quadrant(&mut self, end: Place, horizontal: bool) -> Option<()> {
        let from = self.place;
        let quarter = TURN / 4;
        let half = TURN / 2;
        let (centre, begin, finish) = if horizontal {
            (
                (from.0, end.1),
                if from.1 < end.1 { -quarter } else { quarter },
                if end.0 < from.0 { half } else { 0 },
            )
        } else {
            (
                (end.0, from.1),
                if from.0 < end.0 { half } else { 0 },
                if end.1 < from.1 { -quarter } else { quarter },
            )
        };
        let radii = ((end.0 - from.0).abs(), (end.1 - from.1).abs());
        let span = (finish - begin + half).rem_euclid(TURN) - half;
        for [control_1, control_2, to] in ellipse_arc(centre, radii, begin, begin + span)? {
            self.cubic_to(control_1, control_2, to);
        }
        Some(())
    }

    /// `qb` of `points`, the last the end and the others control points, each curve ending
    /// halfway to the next control point as in an `OpenType` outline. With no sub-path started, it
    /// starts one that is closed and begins at its own last point.
    fn quadratic(&mut self, points: &[[i128; 2]]) -> Option<()> {
        let (&[last_x, last_y], controls) = points.split_last()?;
        if !self.open {
            self.unstarted = Some(self.commands.len());
            self.commands.push(PathCommand::MoveTo(point(self.place)));
            self.open = true;
        }
        for (index, &[x, y]) in controls.iter().enumerate() {
            let control = place(x, y);
            let to = controls.get(index + 1).map_or_else(
                || place(last_x, last_y),
                |&[next_x, next_y]| {
                    let next = place(next_x, next_y);
                    (
                        i128::midpoint(control.0, next.0),
                        i128::midpoint(control.1, next.1),
                    )
                },
            );
            self.quad_to(control, to);
        }
        Some(())
    }

    /// The end of a sub-path: one `qb` began unstarted is closed.
    fn settle(&mut self) {
        if self.starts() {
            self.commands.push(PathCommand::Close);
        }
        self.open = false;
    }

    /// Whether a sub-path `qb` began unstarted was open, which then begins at the pen.
    fn starts(&mut self) -> bool {
        let Some(index) = self.unstarted.take() else {
            return false;
        };
        if let Some(slot) = self.commands.get_mut(index) {
            *slot = PathCommand::MoveTo(point(self.place));
        }
        self.start = self.place;
        true
    }
}

impl Runs {
    /// The last character read; `None` before the first.
    fn last(&self) -> Option<char> {
        let run = self.runs.last()?;
        run.text.chars().next_back()
    }

    /// A `br`: the line ends without its last space, and a line feed follows.
    fn line_break(&mut self, font: Font<'_>) {
        self.trim_end();
        self.push('\n', font);
    }

    /// `character` in `font`: in the last run when it is in that font, else in a new one.
    fn push(&mut self, character: char, font: Font<'_>) {
        if let Some(run) = self.runs.last_mut()
            && font.holds(run)
        {
            run.text.push(character);
            return;
        }
        self.runs.push(ControlRun {
            color: font.color,
            face: font.face.map(ToOwned::to_owned),
            size: font.size,
            text: String::from(character),
        });
    }

    /// `text` in `font` as HTML lays it out: a sequence of whitespace is one space, and none starts
    /// a line.
    fn text(&mut self, text: &str, font: Font<'_>) {
        for character in text.chars() {
            if character.is_ascii_whitespace() {
                if !matches!(self.last(), None | Some(' ' | '\n')) {
                    self.push(' ', font);
                }
            } else {
                self.push(character, font);
            }
        }
    }

    /// Drop the space that ends the text, and the run it leaves empty.
    fn trim_end(&mut self) {
        if let Some(run) = self.runs.last_mut()
            && run.text.ends_with(' ')
        {
            run.text.pop();
            if run.text.is_empty() {
                self.runs.pop();
            }
        }
    }
}

fill_toggles!(
    ArcSegmentWith => ShapeElementContentWith,
    BezierCurveWith => ShapeElementContentWith,
    ImageFileWith => ShapeElementContentWith,
    LineWith => ShapeElementContentWith,
    MultiplePathLineWith => MultiplePathLineContentWith,
    OvalWith => ShapeElementContentWith,
    RectangleWith => ShapeElementContentWith,
    RoundedRectangleWith => ShapeElementContentWith,
    ShapeDefinitionWith => ShapeDefinitionContentWith,
    ShapeGroupWith => ShapeGroupContentWith,
    ShapeTemplateWith => ShapeElementContentWith,
);

stroke_toggles!(
    ArcSegmentWith => ShapeElementContentWith,
    BezierCurveWith => ShapeElementContentWith,
    ImageFileWith => ShapeElementContentWith,
    LineWith => ShapeElementContentWith,
    MultiplePathLineWith => MultiplePathLineContentWith,
    OvalWith => ShapeElementContentWith,
    RectangleWith => ShapeElementContentWith,
    RoundedRectangleWith => ShapeElementContentWith,
    ShapeDefinitionWith => ShapeDefinitionContentWith,
    ShapeTemplateWith => ShapeElementContentWith,
);

shadow_sources!(
    ArcSegmentWith => ShapeElementContentWith,
    BezierCurveWith => ShapeElementContentWith,
    ImageFileWith => ShapeElementContentWith,
    LineWith => ShapeElementContentWith,
    MultiplePathLineWith => MultiplePathLineContentWith,
    OvalWith => ShapeElementContentWith,
    RectangleWith => ShapeElementContentWith,
    RoundedRectangleWith => ShapeElementContentWith,
    ShapeDefinitionWith => ShapeDefinitionContentWith,
    ShapeGroupWith => ShapeGroupContentWith,
    ShapeTemplateWith => ShapeElementContentWith,
);

stroke_sources!(
    ArcSegmentWith => ShapeElementContentWith,
    BezierCurveWith => ShapeElementContentWith,
    ImageFileWith => ShapeElementContentWith,
    LineWith => ShapeElementContentWith,
    MultiplePathLineWith => MultiplePathLineContentWith,
    OvalWith => ShapeElementContentWith,
    RectangleWith => ShapeElementContentWith,
    RoundedRectangleWith => ShapeElementContentWith,
    ShapeDefinitionWith => ShapeDefinitionContentWith,
    ShapeTemplateWith => ShapeElementContentWith,
);

/// Each adjust value `#0` to `#7`: the shape's `own`, else its shapetype's `template`, else 0;
/// `None` when a stated value is no 32-bit integer.
fn adjust_values(own: Option<&str>, template: Option<&str>) -> Option<[i64; ADJUST_VALUES]> {
    let listed = |text: Option<&str>| {
        text.map_or_else(
            || Some(Vec::new()),
            |written| {
                written
                    .split(',')
                    .map(|field| match field.trim() {
                        "" => Some(None),
                        number => number
                            .parse::<i32>()
                            .ok()
                            .map(|found| Some(i64::from(found))),
                    })
                    .collect::<Option<Vec<_>>>()
            },
        )
    };
    let own_values = listed(own)?;
    let template_values = listed(template)?;
    let mut values = [0; ADJUST_VALUES];
    for (index, slot) in values.iter_mut().enumerate() {
        *slot = own_values
            .get(index)
            .copied()
            .flatten()
            .or_else(|| template_values.get(index).copied().flatten())
            .unwrap_or_default();
    }
    Some(values)
}

/// The outline of a `v:arc` in a box of `width` by `height` (Part 4, section 19.1.2.1): an open
/// path, not filled and stroked.
///
/// The arc is "a segment of an oval" whose "angles are calculated on the basis of a circle (width
/// equal to height) which is then scaled anisotropically to the desired width and height". `start`
/// and `end` are `startAngle` and `endAngle`, each "measured in degrees clockwise from the
/// vertical"; absent or no decimal, the start angle "Default is 0" and the end angle "Default is
/// 90". The path is cubic curves from the start angle clockwise to the end angle, the whole oval
/// when the two are one; no commands for a size too large to work out.
#[must_use = "this only returns the value"]
pub fn arc(start: Option<&str>, end: Option<&str>, width: i64, height: i64) -> OutlinePath {
    let first = arc_angle(start, 0);
    let span = match (arc_angle(end, 90_000) - first).rem_euclid(TURN) {
        0 => TURN,
        within => within,
    };
    let begin = first.rem_euclid(TURN) - TURN / 4;
    let radii = (
        i128::from(width) * SCALE / 2,
        i128::from(height) * SCALE / 2,
    );
    pen_path(false, |pen| {
        pen.arc(radii, radii, (begin, begin + span), true)
    })
}

/// The outline of the `v:arc` `node` in a box of `width` by `height`, by [`arc`] with its angles.
///
/// Each angle is the schema's attribute (`startAngle`, `endAngle`), else the one of the same name
/// in lower case that the section's examples write, `<v:arc … startangle="90" endangle="270">`
/// and `<v:arc … startangle="45" … >`. With both spellings the schema's is used.
#[must_use = "this only returns the value"]
pub fn arc_of<X>(node: &ArcSegmentWith<X>, width: i64, height: i64) -> OutlinePath
where
    X: UserData,
{
    let lower = |name: &str| {
        let unknown = node.unknown.as_deref()?;
        unknown
            .attributes
            .iter()
            .find(|attribute| {
                attribute.name.namespace == Namespace::None && &*attribute.name.local == name
            })
            .map(|attribute| attribute.value.as_str())
    };
    arc(
        node.start_angle.as_deref().or_else(|| lower("startangle")),
        node.end_angle.as_deref().or_else(|| lower("endangle")),
        width,
        height,
    )
}

/// The angle an arc's `text` states, an `xsd:decimal` of degrees, as a guide's value; `default`
/// thousandths of a degree when absent or no decimal.
fn arc_angle(text: Option<&str>, default: i64) -> i128 {
    i128::from(text.and_then(signed_thousandths).unwrap_or(default)) * DEGREE_THOUSANDTH
}

/// The end a VML `startarrow` or `endarrow` states with its width and its length (Part 4, section
/// 19.1.2.21); `None` for `none`, for no arrow and for a type that is no value.
///
/// Each name is read in any letter case. The standard says in words neither which VML arrow is
/// which `DrawingML` end nor which size is which; the pairs are by name and by the pictures of
/// Part 4 and of Part 1, section 20.1.10.33: `block` is `triangle`, `classic` `stealth`, `diamond`
/// `diamond`, `oval` `oval` and `open` `arrow`; `narrow`, `medium` and `wide` are `sm`, `med` and
/// `lg`, and `short`, `medium` and `long` the same. An absent width or length is `medium`, its
/// default, and so is one that is no value.
#[must_use = "this only returns the value"]
pub fn arrow(kind: Option<&str>, width: Option<&str>, length: Option<&str>) -> Option<LineEnd> {
    let shape = named(&ARROW_KINDS, kind?)?;
    Some(LineEnd {
        kind: LineEndType::from(shape),
        length: LineEndLength::from(
            length
                .and_then(|text| named(&ARROW_LENGTHS, text))
                .unwrap_or(LineEndLengthMember::Med),
        ),
        width: LineEndWidth::from(
            width
                .and_then(|text| named(&ARROW_WIDTHS, text))
                .unwrap_or(LineEndWidthMember::Med),
        ),
    })
}

/// A VML colour, opaque, as Part 4 writes `ST_ColorType` (section 20.1.2.3).
///
/// "Colors are specified in one of three ways - named color, hexadecimal RGB or color palette
/// entry. An optional index can be stored in square brackets following the color and a space."
/// A named colour is one of the section's sixteen, in any letter case. A hexadecimal one is
/// `#rrggbb`, or `#rgb` with each digit doubled. What follows the colour and a space is not read.
/// A palette entry such as `buttonFace [67]`, whose value the file does not hold, and any other
/// text are `None`.
#[must_use = "this only returns the value"]
pub fn color(text: &str) -> Option<Rgba> {
    let word = text.split_whitespace().next()?;
    let digits = named(&COLOR_NAMES, word)
        .unwrap_or(word)
        .strip_prefix('#')?;
    if !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let six = match digits.len() {
        3 => digits.chars().flat_map(|digit| [digit, digit]).collect(),
        6 => String::from(digits),
        _ => return None,
    };
    let channel = |from: usize| u8::from_str_radix(six.get(from..from + 2)?, 16).ok();
    Some(Rgba::new(channel(0)?, channel(2)?, channel(4)?, OPAQUE))
}

/// A number with an optional unit, such as `10`, `-1.5in` or `20pt`; `None` for a number that is
/// no decimal or a unit not in the list.
fn coordinate(token: &str) -> Option<VmlCoordinate> {
    let split = token
        .find(|character: char| character.is_ascii_alphabetic())
        .unwrap_or(token.len());
    let unit = match token.get(split..)? {
        "" => VmlUnit::None,
        "cm" => VmlUnit::Cm,
        "in" => VmlUnit::In,
        "mm" => VmlUnit::Mm,
        "pc" => VmlUnit::Pc,
        "pt" => VmlUnit::Pt,
        "px" => VmlUnit::Px,
        _ => return None,
    };
    Some(VmlCoordinate {
        thousandths: signed_thousandths(token.get(..split)?)?,
        unit,
    })
}

/// The points of `text`, two coordinates each; `None` for an odd count or a coordinate that cannot
/// be read.
fn coordinate_pairs(text: &str) -> Option<Vec<VmlPoint>> {
    let found = coordinates(text)?;
    let (pairs, rest) = found.as_chunks::<2>();
    rest.is_empty()
        .then(|| pairs.iter().map(|&[x, y]| VmlPoint { x, y }).collect())
}

/// The coordinates of `text`, separated by commas or spaces: "While commas are not required, they
/// should be used for easier readability"; `None` when a place between commas holds no number or a
/// coordinate cannot be read.
fn coordinates(text: &str) -> Option<Vec<VmlCoordinate>> {
    let mut found = Vec::new();
    for field in text.split(',') {
        let before = found.len();
        for token in field.split_whitespace() {
            found.push(coordinate(token)?);
        }
        if found.len() == before {
            return None;
        }
    }
    Some(found)
}

/// The points of a `v:curve` (Part 4, section 19.1.2.3): a move to `from`, then one cubic curve
/// through `control_1` and `control_2` to `to`; `None` when one is not two coordinates.
///
/// Absent, `from` "Default is "0,0"", `control1` "Default is "10,10"", `control2` "Default is
/// "20,0"" and `to` "Default is "30,20"".
#[must_use = "this only returns the value"]
pub fn curve(
    from: Option<&str>,
    control_1: Option<&str>,
    control_2: Option<&str>,
    to: Option<&str>,
) -> Option<VmlPoints> {
    Some(VmlPoints {
        steps: vec![
            VmlStep::Move(single_point(from.unwrap_or("0,0"))?),
            VmlStep::Cubic {
                control_1: single_point(control_1.unwrap_or("10,10"))?,
                control_2: single_point(control_2.unwrap_or("20,0"))?,
                end: single_point(to.unwrap_or("30,20"))?,
            },
        ],
    })
}

/// The dashes of a VML `dashstyle`, in thousandths of a percent of the line's width (Part 4,
/// section 19.1.2.21).
///
/// None for an absent style, `solid`, a name Part 4 does not list, and a series with a number that
/// cannot be read. A name, in any letter case, takes the pattern of `MSOLINEDASHING` ([MS-ODRAW]
/// section 2.4.15), whose values 0 to 10 are Part 4's eleven names in its order: "Each style
/// corresponds to a precise binary representation of the repeating dash style. Each 1 corresponds
/// to a line segment, and each 0 corresponds to a space." Each digit is one line width, each run
/// of 1s a dash and the run of 0s after it its space.
///
/// A series is unsigned decimals separated by spaces, each a number of line widths, read in pairs
/// of a dash and its space: "if it contains an odd number of numbers the last is disregarded", and
/// a dash of 0 is a dot.
#[must_use = "this only returns the value"]
pub fn dash_stops(text: Option<&str>) -> Vec<DashStop> {
    let Some(written) = text.map(str::trim) else {
        return Vec::new();
    };
    named(&DASH_PATTERNS, written)
        .map_or_else(|| series_stops(written).unwrap_or_default(), pattern_stops)
}

/// The sets of sub-paths `steps` draw, each parameter worked out by `value`; `None` when one has
/// no value. Repeated `qx` and `qy` groups turn between the axes, as each quarter ends along the
/// other axis.
fn drawn<F>(steps: &[Step], value: F) -> Option<Vec<OutlinePath>>
where
    F: Fn(Parameter) -> Option<i64>,
{
    let mut pen = Pen::new();
    for step in steps {
        let numbers = step
            .parameters
            .iter()
            .map(|&found| value(found).map(i128::from))
            .collect::<Option<Vec<_>>>()?;
        let (pairs, _) = numbers.as_chunks::<2>();
        let (sixes, _) = numbers.as_chunks::<6>();
        let (eights, _) = numbers.as_chunks::<8>();
        match step.command {
            Command::AngleEllipse | Command::AngleEllipseTo => {
                for &group in sixes {
                    pen.angle_ellipse(group, step.command == Command::AngleEllipse)?;
                }
            }
            Command::Arc | Command::ArcTo | Command::ClockwiseArc | Command::ClockwiseArcTo => {
                let clockwise = matches!(
                    step.command,
                    Command::ClockwiseArc | Command::ClockwiseArcTo
                );
                let moved = matches!(step.command, Command::Arc | Command::ClockwiseArc);
                for &group in eights {
                    pen.bounded_arc(group, clockwise, moved)?;
                }
            }
            Command::Close => pen.close(),
            Command::CurveTo => {
                for &[x_1, y_1, x_2, y_2, x, y] in sixes {
                    pen.cubic_to(place(x_1, y_1), place(x_2, y_2), place(x, y));
                }
            }
            Command::Edit => {}
            Command::End => pen.end_set(),
            Command::LineTo => {
                for &[x, y] in pairs {
                    pen.line_to(place(x, y));
                }
            }
            Command::MoveTo => {
                for &[x, y] in pairs {
                    pen.move_to(place(x, y));
                }
            }
            Command::NoFill => pen.filled = false,
            Command::NoStroke => pen.stroked = false,
            Command::QuadrantX | Command::QuadrantY => {
                for (index, &[x, y]) in pairs.iter().enumerate() {
                    let horizontal =
                        (step.command == Command::QuadrantX) == index.is_multiple_of(2);
                    pen.quadrant(place(x, y), horizontal)?;
                }
            }
            Command::QuadraticBezier => pen.quadratic(pairs)?,
            Command::RelativeCurveTo => {
                for &[x_1, y_1, x_2, y_2, x, y] in sixes {
                    let from = pen.place;
                    pen.cubic_to(
                        offset(from, x_1, y_1),
                        offset(from, x_2, y_2),
                        offset(from, x, y),
                    );
                }
            }
            Command::RelativeLineTo => {
                for &[x, y] in pairs {
                    pen.line_to(offset(pen.place, x, y));
                }
            }
            Command::RelativeMoveTo => {
                for &[x, y] in pairs {
                    pen.move_to(offset(pen.place, x, y));
                }
            }
        }
    }
    Some(pen.finish())
}

/// `ellipse` (section 19.1.2.4): `height` times the square root of 1 - (`across` / `radius`)²,
/// rounded down; 0 where `across` is past the radius, `None` for a radius of 0.
fn ellipse(across: i128, radius: i128, height: i128) -> Option<i128> {
    let square = radius * radius - across * across;
    let root = square_root(square.checked_mul(ROOT_PARTS * ROOT_PARTS)?);
    floor_divide(height.checked_mul(root)?, radius.abs() * ROOT_PARTS)
}

/// The picture a shape's `v:fill` fills with, else its shapetype's, and the colours of a pattern
/// (Part 4, section 19.1.2.5); `None` when the shape has no `v:fill`.
///
/// `type` is "Default is solid"; `alignshape` "Default is true"; `aspect` "Default is ignore";
/// `size` "Default is the native image pixel size". `color` "Default is white" and "overrides the
/// shape's fillcolor"; "color2 ... used when a fill type is a pattern or a gradient. Default is
/// white." A value outside its type's list or one that cannot be read reads as omitted.
#[must_use = "this only returns the value"]
pub fn fill_image<S>(shape: &S) -> Option<VmlImageFill>
where
    S: FillSource + ?Sized,
{
    shape.fill_layers().into_iter().flatten().next()?;
    let white = Rgba::new(0xFF, 0xFF, 0xFF, OPAQUE);
    let primary = [
        fill_value(shape, |fill| fill.color.as_deref()),
        shape.fill_colors().into_iter().flatten().next(),
    ];
    Some(VmlImageFill {
        aligned_with_shape: true_false(fill_value(shape, |fill| fill.alignshape.as_ref()))
            .unwrap_or(true),
        aspect: fill_value(shape, |fill| fill.aspect.as_ref())
            .and_then(|found| {
                named(
                    &IMAGE_ASPECTS,
                    &found.spelling(ConformanceClass::Transitional),
                )
            })
            .unwrap_or(VmlImageAspect::Ignore),
        color: primary
            .into_iter()
            .flatten()
            .find_map(color)
            .unwrap_or(white),
        color2: Some(
            fill_value(shape, |fill| fill.color2.as_deref())
                .and_then(color)
                .unwrap_or(white),
        ),
        kind: fill_value(shape, |fill| fill.r#type.as_ref())
            .and_then(|found| named(&FILL_KINDS, &found.spelling(ConformanceClass::Transitional)))
            .unwrap_or(VmlFillKind::Solid),
        original: written(fill_value(shape, |fill| fill.href.as_deref())),
        relationship: written(
            fill_value(shape, |fill| fill.r_id.as_deref())
                .or_else(|| fill_value(shape, |fill| fill.relid.as_deref())),
        ),
        size: fill_value(shape, |fill| fill.size.as_deref()).and_then(single_point),
        source: written(fill_value(shape, |fill| fill.src.as_deref())),
    })
}

/// Whether `shape` is filled: `filled` "is overridden by the fill on attribute", and `on` "overrides
/// the shape's fill attribute"; each "Default is true" (Part 4, sections 19.1.2.19 and 19.1.2.5).
#[must_use = "this only returns the value"]
pub fn filled<S>(shape: &S) -> Toggle
where
    S: FillToggle + ?Sized,
{
    shape.fill_toggle()
}

/// `numerator` / `denominator` rounded down; `None` for a denominator of 0.
fn floor_divide(numerator: i128, denominator: i128) -> Option<i128> {
    if denominator < 0 {
        numerator
            .checked_neg()?
            .checked_div_euclid(denominator.checked_neg()?)
    } else {
        numerator.checked_div_euclid(denominator)
    }
}

/// The value of each formula of `equations` in order, each `eqn` an operation and up to three
/// operands (section 19.1.2.4); `None` when one cannot be read or worked out, names a formula that
/// is not before it, or has a value that is no 32-bit integer.
fn formulas(equations: &[&str], inputs: &Inputs<'_>) -> Option<Vec<i64>> {
    let mut values = Vec::with_capacity(equations.len());
    for equation in equations {
        let mut tokens = equation.split_whitespace();
        let name = tokens.next()?;
        let mut operands = [0; 3];
        for slot in &mut operands {
            if let Some(token) = tokens.next() {
                *slot = i128::from(inputs.argument(token, &values)?);
            }
        }
        if tokens.next().is_some() {
            return None;
        }
        let found = i32::try_from(operation(name, operands)?).ok()?;
        values.push(i64::from(found));
    }
    Some(values)
}

/// The VML gradient `source` fills with, each attribute its own, else its shapetype's (Part 4,
/// sections 19.1.2.5 and 19.1.2.20).
///
/// `None` unless the `type` is `gradient` or `gradientRadial`, in any letter case, as the
/// section's own examples write `gradientradial`. The stops are the primary colour at 0 with the
/// opacity of `opacity`, the entries of the `colors` list, opaque, in the order of their places,
/// and `color2` at 100000 with the opacity of `o:opacity2`.
///
/// The primary colour is `color`, else the element's `fillcolor`, else white. Of `color` the
/// section says "This attribute overrides the shape's fillcolor", and of `colors`, "The primary
/// color, specified either by the fillcolor attribute of the shape element (§19.1.2.19) or the
/// color attribute of the fill element (§19.1.2.5), is used at the 0% endpoint." `color2` is white
/// when absent, the section's default. A colour that cannot be read makes a stop with no colour, a
/// list entry with no place from 0 to 100% is left out, and an `angle`, `focus` or opacity that
/// cannot be read counts as absent.
///
/// The focus rectangle is read as [`focus_rectangle`] does.
#[must_use = "this only returns the value"]
pub fn gradient<S>(source: &S) -> Option<VmlGradient>
where
    S: FillSource + ?Sized,
{
    let kind =
        fill_value(source, |fill| fill.r#type.as_ref())?.spelling(ConformanceClass::Transitional);
    let radial = if kind.eq_ignore_ascii_case("gradientRadial") {
        true
    } else if kind.eq_ignore_ascii_case("gradient") {
        false
    } else {
        return None;
    };
    let end = |written: Option<&str>, opacity_text: Option<&str>, place: u32| {
        let stated_opacity = match opacity(opacity_text) {
            Stated::Value(value) => value,
            Stated::Unstated => OPAQUE,
        };
        let rgba = color(written.unwrap_or("white"))
            .map(|found| Rgba::new(found.red, found.green, found.blue, stated_opacity));
        GradientStop::new(rgba, Some(place))
    };
    let primary = fill_value(source, |fill| fill.color.as_deref())
        .or_else(|| source.fill_colors().into_iter().flatten().next());
    let mut stops = vec![end(
        primary,
        fill_value(source, |fill| fill.opacity.as_deref()),
        0,
    )];
    if let Some(list) = fill_value(source, |fill| fill.colors.as_deref()) {
        stops.extend(listed_stops(list));
    }
    stops.push(end(
        fill_value(source, |fill| fill.color2.as_deref()),
        fill_value(source, |fill| fill.opacity2.as_deref()),
        GRADIENT_END,
    ));
    Some(VmlGradient {
        angle: fill_value(source, |fill| fill.angle.as_deref())
            .and_then(gradient_angle)
            .unwrap_or_default(),
        focus: fill_value(source, |fill| fill.focus.as_deref())
            .and_then(gradient_focus)
            .unwrap_or_default(),
        focus_rectangle: focus_rectangle(source),
        radial,
        stops,
    })
}

/// The first `pick` finds among the `v:fill` layers of `source`, its own before its shapetype's.
fn fill_value<'source, S, T, F>(source: &'source S, pick: F) -> Option<&'source T>
where
    S: FillSource + ?Sized,
    T: ?Sized,
    F: Fn(&'source ShapeFillPropertiesWith<S::User>) -> Option<&'source T>,
{
    source.fill_layers().into_iter().flatten().find_map(pick)
}

/// The centre rectangle of a radial gradient, as shares of the shape.
///
/// `focusposition`: "The vector is a fraction of the width and height of the shape. The first is a
/// percentage of the fill to the left edge; the second is a percentage of the fill to the top.
/// Default is 0,0." It gives `left` and `top`. `focussize`: "The vector is a fraction of the width
/// and height of the shape ... Default is 0,0." It gives `width` and `height`. Each is two shares
/// separated by a comma, each written as a fraction, a percent or in 65536ths with a trailing `f`;
/// a pair that cannot be read counts as absent.
#[must_use = "this only returns the value"]
pub fn focus_rectangle<S>(source: &S) -> VmlFocusRectangle
where
    S: FillSource + ?Sized,
{
    let position = fill_value(source, |fill| fill.focusposition.as_deref())
        .and_then(share_pair)
        .unwrap_or_default();
    let size = fill_value(source, |fill| fill.focussize.as_deref())
        .and_then(share_pair)
        .unwrap_or_default();
    VmlFocusRectangle {
        height: size.y,
        left: position.x,
        top: position.y,
        width: size.x,
    }
}

/// How the picture of a tile, pattern or frame fill is placed (Part 4, section 19.1.2.5).
///
/// Built on [`fill_image`], so `type`, `alignshape` and `aspect` are read once. `None` unless the
/// kind is `tile`, `pattern` or `frame`. Each attribute is its own, else its shapetype's; one that is absent, outside its list or unreadable reads as
/// absent and takes the default Part 4 gives.
#[must_use = "this only returns the value"]
pub fn fill_placement<S>(source: &S) -> Option<VmlFillPlacement>
where
    S: FillSource + ?Sized,
{
    let image = fill_image(source)?;
    if !matches!(
        image.kind,
        VmlFillKind::Frame | VmlFillKind::Pattern | VmlFillKind::Tile
    ) {
        return None;
    }
    Some(VmlFillPlacement {
        aligned_with_shape: image.aligned_with_shape,
        aspect: image.aspect,
        origin: fill_value(source, |fill| fill.origin.as_deref())
            .and_then(share_pair)
            .unwrap_or(CENTER_SHARE),
        position: fill_value(source, |fill| fill.position.as_deref())
            .and_then(share_pair)
            .unwrap_or_default(),
        size: fill_value(source, |fill| fill.size.as_deref())
            .and_then(fill_size)
            .unwrap_or(VmlFillSize {
                height: VmlFillLength::Native,
                width: VmlFillLength::Native,
            }),
    })
}

/// The `size` of a fill image: two lengths separated by a comma, each a number with an optional
/// unit or a percent.
fn fill_size(text: &str) -> Option<VmlFillSize> {
    let (width, height) = text.split_once(',')?;
    let length = |part: &str| {
        let written = part.trim();
        if let Some(percent) = written.strip_suffix('%') {
            Some(VmlFillLength::Share(
                i64::try_from(signed_scaled(percent, 3)?).ok()?,
            ))
        } else {
            coordinate(written).map(VmlFillLength::Length)
        }
    };
    Some(VmlFillSize {
        height: length(height)?,
        width: length(width)?,
    })
}

/// A share of a whole in thousandths of a percent, written as a fraction (`.25`), a percent
/// (`25%`) or in 65536ths with a trailing `f` (`16384f`), each with an optional sign.
fn share(text: &str) -> Option<i64> {
    let written = text.trim();
    let (negative, magnitude) = written.strip_prefix('-').map_or_else(
        || (false, written.strip_prefix('+').unwrap_or(written)),
        |rest| (true, rest),
    );
    let found = i64::try_from(opacity_thousandths(magnitude)?).ok()?;
    Some(if negative { -found } else { found })
}

/// Two shares separated by a comma, across then down.
fn share_pair(text: &str) -> Option<VmlSharePair> {
    let (across, down) = text.split_once(',')?;
    Some(VmlSharePair {
        x: share(across)?,
        y: share(down)?,
    })
}

/// A gradient's `angle`, an `xsd:decimal` of degrees, in 60000ths of a degree, worked out to the
/// nearest ten-thousandth of a degree.
fn gradient_angle(text: &str) -> Option<i64> {
    i64::try_from(signed_scaled(text, 4)?.checked_mul(6)?).ok()
}

/// A gradient's `focus` in whole percent, with or without its `%`, to the nearest; `None` past
/// "the range 100% to -100%".
fn gradient_focus(text: &str) -> Option<i32> {
    let percent = i32::try_from(signed_scaled(text.strip_suffix('%').unwrap_or(text), 0)?).ok()?;
    (-100..=100).contains(&percent).then_some(percent)
}

/// `numerator` / `denominator` to the nearest whole number, an exact half up, as section 19.1.2.4
/// requires of `product`; `None` for a denominator of 0.
fn half_up(numerator: i128, denominator: i128) -> Option<i128> {
    let below = denominator.abs();
    floor_divide(
        (numerator * denominator.signum()).checked_mul(2)? + below,
        below.checked_mul(2)?,
    )
}

/// The toggle from `layers` of attribute and child, each property taken from the first layer that
/// states it; the child is present when any layer has one.
fn layered_toggle<C, const N: usize>(
    layers: [(Option<&BooleanValue>, Option<&C>); N],
    on: impl Fn(&C) -> Option<&BooleanValue>,
) -> Toggle {
    let attribute = layers
        .iter()
        .find_map(|&(attribute, _)| true_false(attribute));
    let child = if layers.iter().any(|(_, child)| child.is_some()) {
        Child::On(layers.iter().find_map(|&(_, child)| true_false(on(child?))))
    } else {
        Child::Absent
    };
    toggle(attribute, child)
}

/// The `v:shape` and `v:shapetype` elements of `element` and what it holds, in document order,
/// read as typed nodes.
fn collect_shapes(
    element: &Element,
    vml: &Namespace,
    shapes: &mut Vec<ShapeDefinition>,
    shapetypes: &mut Vec<ShapeTemplate>,
) {
    for child in element.child_elements() {
        if child.name.namespace == *vml && &*child.name.local == "shape" {
            shapes.push(shape_definition(child));
        } else if child.name.namespace == *vml && &*child.name.local == "shapetype" {
            shapetypes.push(shape_template(child));
        } else {
            collect_shapes(child, vml, shapes, shapetypes);
        }
    }
}

/// The VML drawing part a relationship targets, `None` for any other relationship.
fn drawing_part(related: &RelatedPart) -> Option<PartName> {
    let kind = RELATIONSHIP_TYPE;
    if related.type_uri != kind.transitional && related.type_uri != kind.strict {
        return None;
    }
    if let Target::Part(name) = &related.target {
        Some(name.clone())
    } else {
        None
    }
}

/// The shape of the VML drawing part `name` that `id` names, with the part's shapetypes; `None`
/// when the part is missing or holds no such shape.
fn find_shape(
    package: &Package,
    name: &PartName,
    id: &str,
    options: OpenOptions,
) -> Result<Option<LegacyShape>, PackageError> {
    Ok(shapes_of(package, name, options)?
        .into_iter()
        .find(|shape| shape.is_named(id)))
}

/// Every shape of the VML drawing part `name`, each with the part and its shapetypes; empty when
/// the part is missing.
fn shapes_of(
    package: &Package,
    name: &PartName,
    options: OpenOptions,
) -> Result<Vec<LegacyShape>, PackageError> {
    if !package.contains(name) {
        return Ok(Vec::new());
    }
    let xml = |error: XmlError| PackageError::Xml {
        error,
        part: name.clone(),
    };
    let bytes = without_conditional_markers(&package.part_bytes(name)?);
    let mut document = parse(&bytes).map_err(xml)?;
    document
        .process_markup_compatibility(options.markup_compatibility)
        .map_err(xml)?;
    let vml = Namespace::from_uri(VML_NAMESPACE);
    let mut shapes = Vec::new();
    let mut shapetypes = Vec::new();
    collect_shapes(&document.root, &vml, &mut shapes, &mut shapetypes);
    Ok(shapes
        .into_iter()
        .map(|shape| LegacyShape {
            name: name.clone(),
            shape,
            shapetypes: shapetypes.clone(),
        })
        .collect())
}

/// The relationship ids of `holder`'s `legacyDrawingHF` elements, the part of the header and footer
/// pictures.
fn header_footer_ids(package: &Package, holder: &PartName) -> Result<Vec<String>, PackageError> {
    let document = parse(&package.part_bytes(holder)?).map_err(|error| PackageError::Xml {
        error,
        part: holder.clone(),
    })?;
    let relationships = Namespace::from_uri(RELATIONSHIP_NAMESPACE);
    Ok(document
        .root
        .children
        .iter()
        .filter_map(|node| {
            let Node::Element(child) = node else {
                return None;
            };
            if &*child.name.local != "legacyDrawingHF" {
                return None;
            }
            child.attribute(&relationships, "id").map(ToOwned::to_owned)
        })
        .collect())
}

/// The VML shape of a legacy drawing of `holder` that the legacy shape id `id` names (Part 4,
/// section 16.4.1, for a slide; Part 1, section 18.3.1.59, for a sheet).
///
/// The result has the name of the part the shape is in. The legacy drawings are the VML drawing
/// parts `holder` relates to but the one of its `legacyDrawingHF` element, each read once; the
/// shape is the first whose `id` or `o:spid` matches (see `matches`). `None` when `holder` has no
/// legacy drawing, when no shape matches and when a legacy drawing part is missing. A relationship
/// whose target is not a valid part name is not taken for a legacy drawing.
///
/// # Errors
///
/// [`PackageError::MissingPart`] when `holder` is missing; [`PackageError::Xml`] for `holder` or a
/// legacy drawing part that is not XML once the conditional-comment markers of VML are removed.
pub fn legacy_shape(
    package: &Package,
    holder: &PartName,
    id: &str,
    options: OpenOptions,
) -> Result<Option<LegacyShape>, PackageError> {
    let drawings: Vec<(String, PartName)> = package
        .relationships_of(Some(holder))
        .into_iter()
        .filter_map(Result::ok)
        .filter_map(|related| drawing_part(&related).map(|name| (related.id, name)))
        .collect();
    if drawings.is_empty() {
        return Ok(None);
    }
    let header_footer = header_footer_ids(package, holder)?;
    let mut searched: Vec<&PartName> = Vec::new();
    for (relationship, name) in &drawings {
        if header_footer.contains(relationship) || searched.contains(&name) {
            continue;
        }
        searched.push(name);
        if let Some(found) = find_shape(package, name, id, options)? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// Like `legacy_shape`, in the one VML drawing part that the relationship `relationship_id` of
/// `holder` targets, as the `r:id` of a sheet's `legacyDrawing` element names it.
///
/// The result is `None` when `holder` has no such relationship, when it is not of the VML drawing
/// type, when no shape matches and when the part is missing.
///
/// # Errors
///
/// [`PackageError::Xml`] for a legacy drawing part that is not XML once the conditional-comment
/// markers of VML are removed.
pub fn legacy_shape_of(
    package: &Package,
    holder: &PartName,
    relationship_id: &str,
    id: &str,
    options: OpenOptions,
) -> Result<Option<LegacyShape>, PackageError> {
    let name = package
        .relationships_of(Some(holder))
        .into_iter()
        .filter_map(Result::ok)
        .find(|related| related.id == relationship_id)
        .and_then(|related| drawing_part(&related));
    name.map_or(Ok(None), |part| find_shape(package, &part, id, options))
}

/// Like `legacy_shape_of`, every shape of the part, in the order `legacy_shape_of` searches them.
///
/// Each shape carries its own copy of the part's shapetypes. The list is empty when `holder` has no
/// such relationship, when it is not of the VML drawing type and when the part is missing.
///
/// # Errors
///
/// [`PackageError::Xml`] for a legacy drawing part that is not XML once the conditional-comment
/// markers of VML are removed.
pub fn legacy_shapes_of(
    package: &Package,
    holder: &PartName,
    relationship_id: &str,
    options: OpenOptions,
) -> Result<Vec<LegacyShape>, PackageError> {
    let name = package
        .relationships_of(Some(holder))
        .into_iter()
        .filter_map(Result::ok)
        .find(|related| related.id == relationship_id)
        .and_then(|related| drawing_part(&related));
    name.map_or(Ok(Vec::new()), |part| shapes_of(package, &part, options))
}

/// The place of a sheet's VML shape: the first `x:Anchor` of its first `x:ClientData` (Part 4,
/// section 19.4.2.3), "a comma-separated list" of eight numbers.
///
/// `None` when there is none, and unless its text is eight whole numbers written in decimal digits
/// that fit a `u32`, each with any whitespace around it.
#[must_use = "this only returns the value"]
pub fn client_anchor<X>(shape: &ShapeDefinitionWith<X>) -> Option<ClientAnchor>
where
    X: UserData,
{
    let text = client_data(shape)?.content.iter().find_map(|item| {
        if let AttachedObjectDataContentWith::Anchor(anchor) = item {
            Some(&anchor.value)
        } else {
            None
        }
    })?;
    let numbers: Vec<u32> = text.split(',').map(whole_number).collect::<Option<_>>()?;
    let [
        from_column,
        from_column_offset,
        from_row,
        from_row_offset,
        to_column,
        to_column_offset,
        to_row,
        to_row_offset,
    ] = <[u32; 8]>::try_from(numbers).ok()?;
    Some(ClientAnchor {
        from_column,
        from_column_offset,
        from_row,
        from_row_offset,
        to_column,
        to_column_offset,
        to_row,
        to_row_offset,
    })
}

/// The state the first `x:Checked` of a sheet's VML shape states (Part 4, section 19.4.2.11).
///
/// "This element specifies that the checkbox is checked or the radio button is selected. This
/// element is used for checkboxes and radio buttons. Permitted values are: 0 Unchecked /
/// unselected, 1 Checked / selected, 2 Mixed selection", and "The possible values for this element
/// are defined by the W3C XML Schema integer datatype."
///
/// It is read from the first `x:ClientData`. `None` when there is no such element, since the
/// section states no default, and for a text that is no `xsd:integer` or is an integer other than
/// 0, 1 and 2. The shape's kind is not looked at.
#[must_use = "this only returns the value"]
pub fn control_state<X>(shape: &ShapeDefinitionWith<X>) -> Option<ControlState>
where
    X: UserData,
{
    let text = client_data(shape)?.content.iter().find_map(|item| {
        if let AttachedObjectDataContentWith::Checked(checked) = item {
            Some(&checked.value)
        } else {
            None
        }
    })?;
    match text
        .trim_matches([' ', '\t', '\r', '\n'])
        .parse::<i64>()
        .ok()?
    {
        0 => Some(ControlState::Unchecked),
        1 => Some(ControlState::Checked),
        2 => Some(ControlState::Mixed),
        _ => None,
    }
}

/// The first `x:ClientData` of a `v:shape`.
fn client_data<X>(shape: &ShapeDefinitionWith<X>) -> Option<&AttachedObjectDataWith<X>>
where
    X: UserData,
{
    shape.content.iter().find_map(|item| {
        if let ShapeDefinitionContentWith::AttachedObjectData(data) = item {
            Some::<&AttachedObjectDataWith<X>>(data)
        } else {
            None
        }
    })
}

/// The `color` of a `font`: `auto`, else a VML colour; `None` for one [`color`] does not read.
fn control_color(text: &str) -> Option<ControlColor> {
    if text.trim().eq_ignore_ascii_case("auto") {
        Some(ControlColor::Auto)
    } else {
        color(text).map(ControlColor::Rgb)
    }
}

/// A paragraph of a form control's text from its `div`.
fn control_paragraph(div: &Element) -> ControlParagraph {
    let mut runs = Runs::default();
    html_text(div, Font::default(), &mut runs);
    runs.trim_end();
    ControlParagraph {
        alignment: div
            .attribute(&Namespace::None, "style")
            .and_then(text_align),
        runs: runs.runs,
    }
}

/// The text of a spreadsheet form control: the HTML Excel writes in the first `v:textbox` of its
/// shape, one paragraph for each `div` the text box holds.
///
/// ```text
/// <div style='text-align:center'><font face="Tahoma" size="160">Button 1</font></div>
/// ```
///
/// A `font` states the `face`, `size` and `color` of the text it holds, and one inside another
/// states its own over the outer one's; any other element is read for its text. Text is read as
/// HTML lays it out: a sequence of whitespace is one space, and no space starts or ends a line.
/// `None` when the shape has no `v:textbox`, when its text box holds `w:txbxContent`, and when it
/// holds no `div`.
#[must_use = "this only returns the value"]
pub fn control_text<X>(shape: &ShapeDefinitionWith<X>) -> Option<ControlText>
where
    X: UserData,
{
    let text_box = shape.content.iter().find_map(|item| {
        if let ShapeDefinitionContentWith::TextBox(text_box) = item {
            Some::<&TextBoxWith<X>>(text_box)
        } else {
            None
        }
    })?;
    let content = match text_box.content.as_deref() {
        Some(TextBoxContentWith::RichTextBoxContentContainer(_)) => return None,
        Some(TextBoxContentWith::Other(node)) => Some(&**node),
        None => None,
    };
    // A read puts the first `div` in the text box's one child and every other node in `unknown`.
    let extras = text_box
        .unknown
        .as_deref()
        .map_or(&[][..], |unknown| unknown.children.as_slice());
    let before = extras.iter().filter(|extra| extra.after == 0);
    let after = extras.iter().filter(|extra| extra.after > 0);
    let paragraphs: Vec<ControlParagraph> = before
        .map(|extra| &extra.node)
        .chain(content)
        .chain(after.map(|extra| &extra.node))
        .filter_map(|node| {
            if let Node::Element(div) = node
                && div.name.local.eq_ignore_ascii_case("div")
            {
                Some(control_paragraph(div))
            } else {
                None
            }
        })
        .collect();
    (!paragraphs.is_empty()).then_some(ControlText { paragraphs })
}

/// Read the text of the HTML `element` holds, in `font`, into `runs`.
fn html_text<'text>(element: &'text Element, font: Font<'text>, runs: &mut Runs) {
    for node in &element.children {
        if let Node::CData(text) | Node::Text(text) = node {
            runs.text(text, font);
        }
        if let Node::Element(child) = node {
            let name = &*child.name.local;
            if name.eq_ignore_ascii_case("br") {
                runs.line_break(font);
            } else if name.eq_ignore_ascii_case("font") {
                html_text(child, font.within(child), runs);
            } else {
                html_text(child, font, runs);
            }
        }
    }
}

/// Whether the object of a sheet's VML shape prints: the first `x:PrintObject` of its first
/// `x:ClientData` (Part 4, section 19.4.2.48).
///
/// "If omitted, it is assumed the object prints when the document is printed." "If this element is
/// specified without a value, it is assumed to be true": this follows the section there over the
/// element's type, `ST_TrueFalseBlank`, whose blank is "Logical false" (section 20.1.2.6). A text
/// that is no value of the type counts as omitted.
#[must_use = "this only returns the value"]
pub fn prints<X>(shape: &ShapeDefinitionWith<X>) -> bool
where
    X: UserData,
{
    let stated = client_data(shape)
        .and_then(|data| {
            data.content.iter().find_map(|item| {
                if let AttachedObjectDataContentWith::PrintToggle(toggle) = item {
                    Some(&toggle.value)
                } else {
                    None
                }
            })
        })
        .and_then(|value| value.value().ok());
    !matches!(
        stated,
        Some(
            BooleanValueWithBlankFalseStateMember::F
                | BooleanValueWithBlankFalseStateMember::False4
                | BooleanValueWithBlankFalseStateMember::False7
        )
    )
}

/// The `text-align` of a CSS `style`: the last declaration that names one of [`ALIGNMENTS`].
fn text_align(style: &str) -> Option<ControlAlignment> {
    style.split(';').rev().find_map(|declaration| {
        let (name, value) = declaration.split_once(':')?;
        if name.trim().eq_ignore_ascii_case("text-align") {
            named(&ALIGNMENTS, value.trim())
        } else {
            None
        }
    })
}

/// A whole number written in decimal digits, with any whitespace around it; `None` past `u32`.
fn whole_number(text: &str) -> Option<u32> {
    let digits = text.trim();
    if digits.bytes().all(|byte| byte.is_ascii_digit()) {
        digits.parse().ok()
    } else {
        None
    }
}

/// Every shape of the VML drawing parts that the `legacyDrawingHF` elements of `holder` name (Part
/// 4, section 15.4.1.2), each part read once.
///
/// A worksheet and a chart sheet (section 18.1.2.1) name them the same way. A relationship that
/// names no part, a part that is missing and a part that is not XML are counted in
/// [`HeaderFooterShapes::unreadable`], not an error.
///
/// # Errors
///
/// [`PackageError::MissingPart`] when `holder` is missing; [`PackageError::Xml`] when `holder` is
/// not XML.
pub fn header_footer_shapes(
    package: &Package,
    holder: &PartName,
    options: OpenOptions,
) -> Result<HeaderFooterShapes, PackageError> {
    let ids = header_footer_ids(package, holder)?;
    let mut found = HeaderFooterShapes::default();
    let mut read: Vec<PartName> = Vec::new();
    for id in &ids {
        let related = package
            .relationships_of(Some(holder))
            .into_iter()
            .filter_map(Result::ok)
            .find(|related| &related.id == id);
        let Some(name) = related.as_ref().and_then(drawing_part) else {
            found.unreadable += 1;
            continue;
        };
        if read.contains(&name) {
            continue;
        }
        read.push(name.clone());
        match all_shapes(package, &name, options) {
            Some(shapes) => found.shapes.extend(shapes),
            None => found.unreadable += 1,
        }
    }
    Ok(found)
}

/// Every shape of the VML drawing part `name`; `None` when the part is missing or is not XML.
fn all_shapes(
    package: &Package,
    name: &PartName,
    options: OpenOptions,
) -> Option<Vec<LegacyShape>> {
    if !package.contains(name) {
        return None;
    }
    let bytes = without_conditional_markers(&package.part_bytes(name).ok()?);
    let mut document = parse(&bytes).ok()?;
    document
        .process_markup_compatibility(options.markup_compatibility)
        .ok()?;
    let vml = Namespace::from_uri(VML_NAMESPACE);
    let mut shapes = Vec::new();
    let mut shapetypes = Vec::new();
    collect_shapes(&document.root, &vml, &mut shapes, &mut shapetypes);
    Some(
        shapes
            .into_iter()
            .map(|shape| LegacyShape {
                name: name.clone(),
                shape,
                shapetypes: shapetypes.clone(),
            })
            .collect(),
    )
}

/// The length of the CSS declaration `property` of a VML `style` (Part 4, section 19.1.2.19).
///
/// `None` when the style has no such declaration or its value is not a number with `cm`, `in`,
/// `mm`, `pc`, `pt`, `px` or no unit. A pixel, and a number with no unit, is given in points at 96
/// pixels to the inch, worked out in decimal digits.
#[must_use = "this only returns the value"]
pub fn style_length(style: Option<&str>, property: &str) -> Option<Measure> {
    let value = style?.split(';').find_map(|declaration| {
        let (name, value) = declaration.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case(property)
            .then(|| value.trim())
    })?;
    let pixels = value.strip_suffix("px").unwrap_or(value);
    if pixels
        .bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b'.')
    {
        return measure(&points_of_pixels(pixels)?);
    }
    measure(value)
}

/// The visibility a VML `style` states.
///
/// The last `visibility` declaration counts, name and value compared without regard to case.
/// `Hidden` for `hidden`; any other value, no declaration and no
/// style give `Inherit`, which is the default.
#[must_use = "this only returns the value"]
pub fn visibility(style: Option<&str>) -> Visibility {
    let hidden = style
        .into_iter()
        .flat_map(|text| text.split(';'))
        .filter_map(|declaration| declaration.split_once(':'))
        .rfind(|(name, _)| name.trim().eq_ignore_ascii_case("visibility"))
        .is_some_and(|(_, value)| value.trim().eq_ignore_ascii_case("hidden"));
    if hidden {
        Visibility::Hidden
    } else {
        Visibility::Inherit
    }
}

/// `pixels`, digits with an optional fraction, at 0.75 points to the pixel, spelled as a measure in
/// points; `None` for more than 15 digits or no digit.
fn points_of_pixels(pixels: &str) -> Option<String> {
    let (whole, fraction) = pixels.split_once('.').unwrap_or((pixels, ""));
    let digits = format!("{whole}{fraction}");
    if digits.is_empty() || digits.len() > 15 || fraction.contains('.') {
        return None;
    }
    let scaled = digits.parse::<u64>().ok()?.checked_mul(75)?;
    let places = fraction.len() + 2;
    let padded = format!("{scaled:0>width$}", width = places + 1);
    let (integer, decimals) = padded.split_at(padded.len() - places);
    Some(format!("{integer}.{decimals}pt"))
}

/// The points of a `v:line` (Part 4, section 19.1.2.12): a move to `from`, then a line to `to`;
/// `None` when one is not two coordinates. Absent, `from` "Default is "0,0"" and `to` "Default is
/// "10,10"".
#[must_use = "this only returns the value"]
pub fn line(from: Option<&str>, to: Option<&str>) -> Option<VmlPoints> {
    Some(VmlPoints {
        steps: vec![
            VmlStep::Move(single_point(from.unwrap_or("0,0"))?),
            VmlStep::Line(single_point(to.unwrap_or("10,10"))?),
        ],
    })
}

/// The compound line a VML `linestyle` is in the terms of `DrawingML` (Part 4, section 19.1.2.21;
/// Part 1, section 20.1.8.13).
///
/// "Specifies the line style of the stroke. Default is single." The standard does not pair the
/// two lists but by their words: `single` is `sng`, `thinThin` `dbl`, `thinThick` `thinThick`,
/// `thickThin` `thickThin` and `thickBetweenThin` `tri`. Each name is read in any letter case; a
/// name outside the list is `Unstated`.
#[must_use = "this only returns the value"]
pub fn line_style(text: Option<&str>) -> Stated<CompoundLineTypeMember> {
    text.map_or(Stated::Value(CompoundLineTypeMember::Sng), |written| {
        stated(named(&LINE_STYLES, written.trim()))
    })
}

/// The stops of a `colors` list, opaque, in the order of their places: "comma-separated
/// percentage-color pairs" (section 19.1.2.5). A place is a percent, a fraction of one, or 65536ths
/// with a trailing `f`, as an opacity is; an entry with no place from 0 to 100% is left out.
fn listed_stops(text: &str) -> Vec<GradientStop> {
    let mut stops: Vec<GradientStop> = text
        .split(',')
        .filter_map(|entry| {
            let trimmed = entry.trim();
            let (place, written) = trimmed
                .split_once(char::is_whitespace)
                .unwrap_or((trimmed, ""));
            let position = u32::try_from(opacity_thousandths(place)?)
                .ok()
                .filter(|&found| found <= GRADIENT_END)?;
            Some(GradientStop::new(color(written), Some(position)))
        })
        .collect();
    stops.sort_by_key(|stop| stop.position);
    stops
}

/// Whether the shape id `shape_id` is the one the legacy shape id `legacy` names.
fn matches(shape_id: &str, legacy: &str) -> bool {
    shape_id == legacy || shape_id.strip_prefix(LEGACY_ID_PREFIX) == Some(legacy)
}

/// The VML `miterlimit` of `v:stroke` in thousandths of the line's thickness, an `xsd:decimal`;
/// absent, "Default is 8" (Part 4, section 19.1.2.21); `Unstated` when the text is no decimal.
#[must_use = "this only returns the value"]
pub fn miter_limit(text: Option<&str>) -> Stated<i64> {
    text.map_or(Stated::Value(8000), |written| {
        stated(signed_thousandths(written))
    })
}

/// The value `table` gives the name `text`, in any letter case.
fn named<T>(table: &[(&str, T)], text: &str) -> Option<T>
where
    T: Copy,
{
    table
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(text))
        .map(|&(_, value)| value)
}

/// `from` moved by `x` and `y` units.
const fn offset(from: Place, x: i128, y: i128) -> Place {
    (from.0 + x * SCALE, from.1 + y * SCALE)
}

/// One of the 18 operations of section 19.1.2.4 on `value`, `first` and `second` (v, P1 and P2),
/// `product` also spelled `prod` as the standard's own examples in sections 14.6.1 and 19.1.2.4
/// write it. An exact one is exact, `product` rounds to nearest, `mid` toward zero, and every other
/// operation down; angles are in fd. `None` for no such operation or a division by zero.
fn operation(name: &str, [value, first, second]: [i128; 3]) -> Option<i128> {
    let sine_cosine_of = |fd: i128| sine_cosine(fd * FRACTIONAL_DEGREE);
    let squares = first * first + second * second;
    match name {
        "abs" => Some(value.abs()),
        "atan2" => floor_divide(angle(value, first), FRACTIONAL_DEGREE),
        "cos" => floor_divide(value * sine_cosine_of(first).1, ONE),
        "cosatan2" if squares == 0 => Some(value),
        "cosatan2" => over_root(value * first, squares),
        "ellipse" => ellipse(value, first, second),
        "if" => Some(if value > 0 { first } else { second }),
        "max" => Some(value.max(first)),
        "mid" => Some(i128::midpoint(value, first)),
        "min" => Some(value.min(first)),
        "mod" => modulus([value, first, second]),
        "prod" | "product" => half_up(value * first, second),
        "sin" => floor_divide(value * sine_cosine_of(first).0, ONE),
        "sinatan2" if squares == 0 => Some(0),
        "sinatan2" => over_root(value * second, squares),
        "sqrt" => Some(square_root(value)),
        "sum" => Some(value + first - second),
        "sumangle" => Some(value + (first - second) * (1 << 16)),
        "tan" => {
            let (sine, cosine) = sine_cosine_of(first);
            floor_divide(value * sine, cosine)
        }
        "val" => Some(value),
        _ => None,
    }
}

/// The outline `shape` states, its own over its shapetype's (Part 4, section 19.1.2.20); `None`
/// when it states no path, or its path, a formula, `coordsize`, `coordorigin` or `adj` cannot be
/// read or worked out.
///
/// The path is the `v` of the shape's first `v:path`, else the shape's `path`, else the `v` of
/// the shapetype's first `v:path`, else its `path`: section 19.1.2.20 puts the shape's attributes
/// over its shapetype's, and sections 19.1.2.14 and 19.1.2.19 give no order between `path` and
/// `v`, so Microsoft's VML reference decides: "If a shape contains the Path element, the path
/// commands of the Path element take precedence over the shape attribute value."
/// `coordsize`, `coordorigin` and `v:formulas` are the shape's, else its shapetype's; each adjust
/// value is the shape's, else its shapetype's, else 0.
#[must_use = "this only returns the value"]
pub fn outline<X>(shape: &TypedShape<'_, X>) -> Option<VmlOutline>
where
    X: UserData,
{
    let own = shape.shape();
    let template = shape.shapetype();
    let own_path = shape_path(own);
    let template_path = template.and_then(shapetype_path);
    let text = own_path
        .and_then(|path| path.v.as_deref())
        .or(own.path.as_deref())
        .or_else(|| template_path?.v.as_deref())
        .or_else(|| template?.path.as_deref())?;
    let steps = path_steps(text)?;
    let size = own
        .coordsize
        .as_deref()
        .or_else(|| template?.coordsize.as_deref())
        .map_or(Some(Point { x: 1000, y: 1000 }), pair)?;
    let origin = own
        .coordorigin
        .as_deref()
        .or_else(|| template?.coordorigin.as_deref())
        .map_or(Some(Point { x: 0, y: 0 }), pair)?;
    let adjust = adjust_values(
        own.adj.as_deref(),
        template.and_then(|found| found.adj.as_deref()),
    )?;
    let equations: Vec<&str> = shape_formulas(own)
        .or_else(|| template.and_then(shapetype_formulas))
        .map_or_else(Vec::new, |list| {
            list.single_formula
                .iter()
                .map(|formula| formula.eqn.as_deref().unwrap_or_default())
                .collect()
        });
    let inputs = Inputs {
        adjust,
        filled: turned_on(filled(shape)),
        limo: own_path
            .and_then(|path| path.limo.as_deref())
            .or_else(|| template_path?.limo.as_deref()),
        origin,
        size,
        stroked: turned_on(stroked(shape)),
    };
    let values = formulas(&equations, &inputs)?;
    let value = |found: Parameter| match found {
        Parameter::Adjust(index) => adjust.get(index).copied(),
        Parameter::Formula(index) => values.get(index).copied(),
        Parameter::Number(number) => Some(number),
    };
    let paths = drawn(&steps, value)?;
    let rectangles = own_path
        .and_then(|path| path.textboxrect.as_deref())
        .or_else(|| template_path?.textboxrect.as_deref());
    Some(VmlOutline {
        origin,
        paths,
        size,
        text_rectangles: text_rectangles(rectangles, origin, size, value),
    })
}

/// `numerator` / the square root of `square`, rounded down, the root worked out to
/// [`ROOT_PARTS`]ths; `None` for a square of 0 or below.
fn over_root(numerator: i128, square: i128) -> Option<i128> {
    let root = square_root(square.checked_mul(ROOT_PARTS * ROOT_PARTS)?);
    floor_divide(numerator.checked_mul(ROOT_PARTS)?, root)
}

/// The outline of a `v:oval` in a box of `width` by `height` (Part 4, section 19.1.2.13), filled
/// and stroked.
///
/// The oval is "sized according to the CSS2 style content width and height": four cubic curves
/// clockwise from the middle of the right edge, closed; no commands for a size too large to work
/// out.
#[must_use = "this only returns the value"]
pub fn oval(width: i64, height: i64) -> OutlinePath {
    let radii = (
        i128::from(width) * SCALE / 2,
        i128::from(height) * SCALE / 2,
    );
    pen_path(true, |pen| {
        pen.arc(radii, radii, (0, TURN), true)?;
        pen.close();
        Some(())
    })
}

/// The place of `needle` in `haystack`.
fn position(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// The two numbers of a `coordsize`, a `coordorigin` or a `limo`, read as a path's parameters.
fn pair(text: &str) -> Option<Point> {
    let found = path_parameters(text)?;
    let [Parameter::Number(x), Parameter::Number(y)] = *found.as_slice() else {
        return None;
    };
    Some(Point { x, y })
}

/// A number, `@n` or `#n`; `None` for anything else, or a number that is no 32-bit integer.
fn path_parameter(token: &str) -> Option<Parameter> {
    let index = |digits: &str| {
        digits
            .bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| digits.parse().ok())
            .flatten()
    };
    if let Some(digits) = token.strip_prefix('@') {
        return index(digits).map(Parameter::Formula);
    }
    if let Some(digits) = token.strip_prefix('#') {
        return index(digits).map(Parameter::Adjust);
    }
    token
        .parse::<i32>()
        .ok()
        .map(|number| Parameter::Number(i64::from(number)))
}

/// The parameters of one command, `text`: commas or spaces delimit them, `@` and `#` start one,
/// and in a text with a comma a place with no parameter between commas is an omitted 0.
fn path_parameters(text: &str) -> Option<Vec<Parameter>> {
    let commas = text.contains(',');
    let mut found = Vec::new();
    for field in text.split(',') {
        let before = found.len();
        for token in field.split_whitespace() {
            let mut rest = token;
            while !rest.is_empty() {
                let cut = rest
                    .get(1..)
                    .and_then(|after| after.find(['@', '#']))
                    .map_or(rest.len(), |index| index + 1);
                found.push(path_parameter(rest.get(..cut)?)?);
                rest = rest.get(cut..)?;
            }
        }
        if commas && found.len() == before {
            found.push(Parameter::Number(0));
        }
    }
    Some(found)
}

/// The commands of the path `text` with their parameters (section 19.1.2.14); `None` when a
/// command is not in the table, a parameter cannot be read, or a command takes a different number
/// of parameters.
fn path_steps(text: &str) -> Option<Vec<Step>> {
    let mut steps = Vec::new();
    let mut rest = text.trim_start();
    while !rest.is_empty() {
        let (command, after) = Command::read(rest)?;
        let end = after
            .find(|character: char| character.is_ascii_alphabetic())
            .unwrap_or(after.len());
        let parameters = path_parameters(after.get(..end)?)?;
        if !command.takes(parameters.len()) {
            return None;
        }
        steps.push(Step {
            command,
            parameters,
        });
        rest = after.get(end..)?;
    }
    Some(steps)
}

/// The dashes of a pattern of 1s and 0s, each digit one line width; a run of 1s with no 0 after
/// it is an unbroken line.
fn pattern_stops(pattern: &str) -> Vec<DashStop> {
    let widths = |run: &[u8]| -> u32 { run.iter().map(|_| LINE_WIDTH).sum() };
    let runs: Vec<&[u8]> = pattern
        .as_bytes()
        .chunk_by(|left, right| left == right)
        .collect();
    let (pairs, _) = runs.as_chunks::<2>();
    pairs
        .iter()
        .map(|&[dash, space]| DashStop::new(widths(dash), widths(space)))
        .collect()
}

/// The one path `draw` gives a pen, filled when `filled`, and stroked; no commands when `draw`
/// meets a value that does not fit.
fn pen_path<F>(filled: bool, draw: F) -> OutlinePath
where
    F: FnOnce(&mut Pen) -> Option<()>,
{
    let mut pen = Pen::new();
    OutlinePath {
        commands: draw(&mut pen).map_or_else(Vec::new, |()| pen.commands),
        fill: if filled {
            PathFill::Norm
        } else {
            PathFill::None
        },
        stroke: true,
    }
}

/// The place of the coordinate `x`, `y`.
const fn place(x: i128, y: i128) -> Place {
    (x * SCALE, y * SCALE)
}

/// A place rounded to the nearest unit.
fn point((x, y): Place) -> Point {
    Point {
        x: unit(x),
        y: unit(y),
    }
}

/// The points of a `v:polyline` (Part 4, section 19.1.2.15): a move to the first of `points`, then
/// a line to each next one.
///
/// Absent, `points` "Default is "0,0 10,10"". `None` for an odd count of coordinates, an empty
/// place between commas or a coordinate that cannot be read.
#[must_use = "this only returns the value"]
pub fn polyline(points: Option<&str>) -> Option<VmlPoints> {
    let found = coordinate_pairs(points.unwrap_or("0,0 10,10"))?;
    let (&first, rest) = found.split_first()?;
    Some(VmlPoints {
        steps: iter::once(VmlStep::Move(first))
            .chain(rest.iter().copied().map(VmlStep::Line))
            .collect(),
    })
}

/// A `gain`, `blacklevel` or `gamma` of a `v:imagedata` as a number.
///
/// Part 4 (19.1.2.11) types it as a string; it is read as an opacity is: a plain decimal, a
/// percent, or a number with a trailing `f` as 65536ths (sections 19.1.2.5, 19.1.2.19,
/// 19.1.2.21). A leading `-` is kept; absent or in no form, `None`.
#[must_use = "this only returns the value"]
pub fn image_level(text: Option<&str>) -> Option<f64> {
    let written = text?.trim();
    let (negative, magnitude) = written
        .strip_prefix('-')
        .map_or((false, written), |rest| (true, rest));
    let (digits, divisor) = if let Some(percent) = magnitude.strip_suffix('%') {
        (percent, 100.0_f64)
    } else if let Some(units) = magnitude.strip_suffix('f') {
        if !units.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        (units, 65_536.0_f64)
    } else {
        (magnitude, 1.0_f64)
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let plain = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if (whole.is_empty() && fraction.is_empty()) || !plain(whole) || !plain(fraction) {
        return None;
    }
    let value = digits.parse::<f64>().ok()? / divisor;
    Some(if negative { -value } else { value })
}

/// A VML `opacity` in thousandths of a percent, from ".25", "50%" or "52429f" (65536ths); absent,
/// "Default is 1.0" (Part 4, sections 19.1.2.5, 19.1.2.19, 19.1.2.21); past 0 to 1, `Unstated`.
#[must_use = "this only returns the value"]
pub fn opacity(text: Option<&str>) -> Stated<u32> {
    text.map_or(Stated::Value(OPAQUE), |written| {
        stated(
            opacity_thousandths(written)
                .and_then(|value| u32::try_from(value).ok())
                .filter(|&value| value <= OPAQUE),
        )
    })
}

/// The thousandths of a percent an opacity's `text` states in any of its three forms.
fn opacity_thousandths(text: &str) -> Option<i128> {
    if let Some(percent) = text.strip_suffix('%') {
        return scaled(percent, 3);
    }
    let Some(units) = text.strip_suffix('f') else {
        return scaled(text, 5);
    };
    if !units.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let half = FIXED_ONE / 2;
    scaled(units, 0)?
        .checked_mul(i128::from(OPAQUE))?
        .checked_add(half)?
        .checked_div(FIXED_ONE)
}

/// The outline of a `v:roundrect` in a box of `width` by `height` (Part 4, section 19.1.2.17),
/// filled and stroked.
///
/// The path runs from the end of the top left corner clockwise, closed, each corner a quarter
/// circle whose radius is `arcsize` of half the smaller of `width` and `height`. `arcsize` is "a
/// percentage of half the smaller dimension", read as an opacity is, as a fraction, a percent or
/// 65536ths with "a trailing "f""; absent or in no form, "Default is 20%"; past 100%, which "forms
/// circular corners", 100%. An edge or a corner of no length is left out; no commands for a size
/// too large to work out.
#[must_use = "this only returns the value"]
pub fn round_rectangle(arcsize: Option<&str>, width: i64, height: i64) -> OutlinePath {
    let size = arcsize
        .and_then(opacity_thousandths)
        .map_or(DEFAULT_ARC_SIZE, |found| found.min(CIRCULAR_ARC_SIZE));
    let right = i128::from(width) * SCALE;
    let bottom = i128::from(height) * SCALE;
    let radius = half_up(size * right.min(bottom), 2 * CIRCULAR_ARC_SIZE).unwrap_or_default();
    pen_path(true, |pen| {
        pen.move_to((radius, 0));
        for (edge_end, corner_end, horizontal) in [
            ((right - radius, 0), (right, radius), true),
            ((right, bottom - radius), (right - radius, bottom), false),
            ((radius, bottom), (0, bottom - radius), true),
            ((0, radius), (radius, 0), false),
        ] {
            if pen.place != edge_end {
                pen.line_to(edge_end);
            }
            if radius != 0 {
                pen.quadrant(corner_end, horizontal)?;
            }
        }
        pen.close();
        Some(())
    })
}

/// The unsigned decimal `text`, `[0-9]*(\.[0-9]*)?` with a digit, times ten to `places`, to the
/// nearest whole number, a half up.
fn scaled(text: &str, places: usize) -> Option<i128> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    if (whole.is_empty() && fraction.is_empty()) || !digits(whole) || !digits(fraction) {
        return None;
    }
    let kept = fraction.bytes().chain(iter::repeat(b'0')).take(places);
    let mut number: i128 = 0;
    for byte in whole.bytes().chain(kept) {
        number = number
            .checked_mul(10)?
            .checked_add(i128::from(byte - b'0'))?;
    }
    let round_up = fraction
        .as_bytes()
        .get(places)
        .is_some_and(|&byte| byte >= b'5');
    number.checked_add(i128::from(round_up))
}

/// The dashes of a series of numbers, each a number of line widths, read in pairs of a dash and its
/// space, an odd last number disregarded; `None` when a number cannot be read.
fn series_stops(text: &str) -> Option<Vec<DashStop>> {
    let lengths = text
        .split_whitespace()
        .map(|number| u32::try_from(scaled(number, 5)?).ok())
        .collect::<Option<Vec<_>>>()?;
    let (pairs, _) = lengths.as_chunks::<2>();
    Some(
        pairs
            .iter()
            .map(|&[dash, space]| DashStop::new(dash, space))
            .collect(),
    )
}

/// What the element's first `v:shadow`, else its shapetype's, states, whole and never merged
/// (Part 4, section 19.1.2.18); `None` when the element has no `v:shadow`.
///
/// Each attribute is read as its field says, and one that is absent, outside its type's list or
/// cannot be read is the default Part 4 gives, but for the `offset2` of an emboss, whose default is
/// Word's: the offset turned round. `opacity` ("Default is 1", also in 65536ths with
/// a trailing "f") is the opacity of both colours. The standard's `on` default is true although a
/// reader may draw no shadow where `on` is absent.
#[must_use = "this only returns the value"]
pub fn shadow<S>(source: &S) -> Option<VmlShadow>
where
    S: ShadowSource + ?Sized,
{
    let found = source.shadow_layers().into_iter().flatten().next()?;
    let alpha = match opacity(found.opacity.as_deref()) {
        Stated::Value(value) => value,
        Stated::Unstated => OPAQUE,
    };
    let tint = |written: Option<&str>, grey: u8| {
        let base = written
            .and_then(color)
            .unwrap_or_else(|| Rgba::new(grey, grey, grey, OPAQUE));
        Rgba::new(base.red, base.green, base.blue, alpha)
    };
    let default_offset = |sign: i64| {
        let distance = VmlShadowDistance::Points(sign * SHADOW_OFFSET);
        VmlShadowOffset {
            x: distance,
            y: distance,
        }
    };
    let kind = found
        .r#type
        .as_ref()
        .and_then(|written| {
            named(
                &SHADOW_KINDS,
                &written.spelling(ConformanceClass::Transitional),
            )
        })
        .unwrap_or(VmlShadowKind::Single);
    let offset = found
        .offset
        .as_deref()
        .and_then(shadow_offset)
        .unwrap_or_else(|| default_offset(1));
    Some(VmlShadow {
        color: tint(found.color.as_deref(), 128),
        color2: tint(found.color2.as_deref(), 203),
        kind,
        matrix: found.matrix.as_deref().and_then(shadow_matrix),
        obscured: true_false(found.obscured.as_ref()).unwrap_or(false),
        offset,
        offset2: found
            .offset2
            .as_deref()
            .and_then(shadow_offset)
            .unwrap_or_else(|| {
                if kind == VmlShadowKind::Emboss {
                    turned_round(offset)
                } else {
                    default_offset(-1)
                }
            }),
        on: true_false(found.on.as_ref()).unwrap_or(true),
        origin: found
            .origin
            .as_deref()
            .and_then(shadow_origin)
            .unwrap_or_default(),
    })
}

/// The six numbers of a shadow's `matrix`, each in billionths; `None` unless it holds six places
/// between commas.
fn shadow_matrix(text: &str) -> Option<[Option<i64>; 6]> {
    let places: Vec<&str> = text.split(',').collect();
    let [first, second, third, fourth, fifth, sixth] = <[&str; 6]>::try_from(places).ok()?;
    let number = |place: &str| {
        let value = signed_scaled(place.trim(), 9)?;
        i64::try_from(value).ok()
    };
    Some([first, second, third, fourth, fifth, sixth].map(number))
}

/// A shadow's `offset` or `offset2`: two distances between a comma.
fn shadow_offset(text: &str) -> Option<VmlShadowOffset> {
    let (across, down) = text.split_once(',')?;
    Some(VmlShadowOffset {
        x: shadow_distance(across.trim())?,
        y: shadow_distance(down.trim())?,
    })
}

/// A shadow's distance: a percent from -50% to 50%, else an absolute measurement.
fn shadow_distance(token: &str) -> Option<VmlShadowDistance> {
    if let Some(percent) = token.strip_suffix('%') {
        return shadow_share(signed_scaled(percent, 3)?).map(VmlShadowDistance::Share);
    }
    let found = coordinate(token)?;
    let (numerator, denominator) = match found.unit {
        VmlUnit::Cm => (7_200, 254),
        VmlUnit::In => (72, 1),
        VmlUnit::Mm => (720, 254),
        VmlUnit::None | VmlUnit::Px => (3, 4),
        VmlUnit::Pc => (12, 1),
        VmlUnit::Pt => (1, 1),
    };
    let points = half_up(
        i128::from(found.thousandths).checked_mul(numerator)?,
        denominator,
    )?;
    i64::try_from(points).ok().map(VmlShadowDistance::Points)
}

/// A shadow's `origin`: two shares between a comma, each a percent or a fraction.
fn shadow_origin(text: &str) -> Option<[i64; 2]> {
    let (across, down) = text.split_once(',')?;
    let share = |token: &str| {
        let trimmed = token.trim();
        let thousandths = trimmed.strip_suffix('%').map_or_else(
            || signed_scaled(trimmed, 5),
            |percent| signed_scaled(percent, 3),
        )?;
        shadow_share(thousandths)
    };
    Some([share(across)?, share(down)?])
}

/// `thousandths` of a percent when it is "from -50% to 50%".
fn shadow_share(thousandths: i128) -> Option<i64> {
    i64::try_from(thousandths)
        .ok()
        .filter(|share| share.abs() <= SHADOW_SHARE_LIMIT)
}

/// The first `v:formulas` of a `v:shape`.
fn shape_formulas<X>(shape: &ShapeDefinitionWith<X>) -> Option<&SetOfFormulasWith<X>>
where
    X: UserData,
{
    shape.content.iter().find_map(|item| {
        if let ShapeDefinitionContentWith::SetOfFormulas(formulas) = item {
            Some::<&SetOfFormulasWith<X>>(formulas)
        } else {
            None
        }
    })
}

/// The first `v:path` of a `v:shape`.
fn shape_path<X>(shape: &ShapeDefinitionWith<X>) -> Option<&ShapePathWith<X>>
where
    X: UserData,
{
    shape.content.iter().find_map(|item| {
        if let ShapeDefinitionContentWith::ShapePath(path) = item {
            Some::<&ShapePathWith<X>>(path)
        } else {
            None
        }
    })
}

/// The first `v:fill` of a `v:shape`.
fn shape_fill<X>(shape: &ShapeDefinitionWith<X>) -> Option<&ShapeFillPropertiesWith<X>>
where
    X: UserData,
{
    shape.content.iter().find_map(|item| {
        if let ShapeDefinitionContentWith::ShapeFillProperties(fill) = item {
            Some::<&ShapeFillPropertiesWith<X>>(fill)
        } else {
            None
        }
    })
}

/// The first `v:textpath` of a `v:shape`.
fn shape_text_path<X>(shape: &ShapeDefinitionWith<X>) -> Option<&TextLayoutPathWith<X>>
where
    X: UserData,
{
    shape.content.iter().find_map(|item| {
        if let ShapeDefinitionContentWith::TextLayoutPath(path) = item {
            Some::<&TextLayoutPathWith<X>>(path)
        } else {
            None
        }
    })
}

/// The first `v:textpath` of a `v:shapetype`.
fn shapetype_text_path<X>(template: &ShapeTemplateWith<X>) -> Option<&TextLayoutPathWith<X>>
where
    X: UserData,
{
    template.content.iter().find_map(|item| {
        if let ShapeElementContentWith::TextLayoutPath(path) = item {
            Some::<&TextLayoutPathWith<X>>(path)
        } else {
            None
        }
    })
}

/// The first `v:stroke` of a `v:shape`.
fn shape_stroke<X>(shape: &ShapeDefinitionWith<X>) -> Option<&LineStrokeSettingsWith<X>>
where
    X: UserData,
{
    shape.content.iter().find_map(|item| {
        if let ShapeDefinitionContentWith::LineStrokeSettings(stroke) = item {
            Some::<&LineStrokeSettingsWith<X>>(stroke)
        } else {
            None
        }
    })
}

/// The first of `shapetypes` whose `id` the `type` of `shape` names, as `#_x0000_t202` or with no
/// `#` (Part 4, section 19.1.2.19); `None` when `shape` has no `type` or it names none of them.
#[must_use = "this only returns the value"]
pub fn shapetype<'node, X, I>(
    shape: &ShapeDefinitionWith<X>,
    shapetypes: I,
) -> Option<&'node ShapeTemplateWith<X>>
where
    X: UserData,
    I: IntoIterator<Item = &'node ShapeTemplateWith<X>>,
{
    let named = shape.r#type.as_deref()?;
    let id = named.strip_prefix('#').unwrap_or(named);
    shapetypes
        .into_iter()
        .find(|template| template.id.as_deref() == Some(id))
}

/// The first `v:formulas` of a `v:shapetype`.
fn shapetype_formulas<X>(template: &ShapeTemplateWith<X>) -> Option<&SetOfFormulasWith<X>>
where
    X: UserData,
{
    template.content.iter().find_map(|item| {
        if let ShapeElementContentWith::SetOfFormulas(formulas) = item {
            Some::<&SetOfFormulasWith<X>>(formulas)
        } else {
            None
        }
    })
}

/// The first `v:path` of a `v:shapetype`.
fn shapetype_path<X>(template: &ShapeTemplateWith<X>) -> Option<&ShapePathWith<X>>
where
    X: UserData,
{
    template.content.iter().find_map(|item| {
        if let ShapeElementContentWith::ShapePath(path) = item {
            Some::<&ShapePathWith<X>>(path)
        } else {
            None
        }
    })
}

/// The first child of `shape` that `pick` takes.
fn shape_child<'node, X, T, F>(shape: &'node ShapeDefinitionWith<X>, pick: F) -> Option<&'node T>
where
    X: UserData,
    T: ?Sized,
    F: Fn(&'node ShapeDefinitionContentWith<X>) -> Option<&'node T>,
{
    shape.content.iter().find_map(pick)
}

/// The first child of `template` that `pick` takes.
fn shapetype_child<'node, X, T, F>(
    template: &'node ShapeTemplateWith<X>,
    pick: F,
) -> Option<&'node T>
where
    X: UserData,
    T: ?Sized,
    F: Fn(&'node ShapeElementContentWith<X>) -> Option<&'node T>,
{
    template.content.iter().find_map(pick)
}

/// The first `v:fill` of a `v:shapetype`.
fn shapetype_fill<X>(template: &ShapeTemplateWith<X>) -> Option<&ShapeFillPropertiesWith<X>>
where
    X: UserData,
{
    template.content.iter().find_map(|item| {
        if let ShapeElementContentWith::ShapeFillProperties(fill) = item {
            Some::<&ShapeFillPropertiesWith<X>>(fill)
        } else {
            None
        }
    })
}

/// The first `v:stroke` of a `v:shapetype`.
fn shapetype_stroke<X>(template: &ShapeTemplateWith<X>) -> Option<&LineStrokeSettingsWith<X>>
where
    X: UserData,
{
    template.content.iter().find_map(|item| {
        if let ShapeElementContentWith::LineStrokeSettings(stroke) = item {
            Some::<&LineStrokeSettingsWith<X>>(stroke)
        } else {
            None
        }
    })
}

/// The `xsd:decimal` `text`, signed, times ten to `places`, to the nearest whole number.
fn signed_scaled(text: &str, places: usize) -> Option<i128> {
    let (negative, digits) = text.strip_prefix('-').map_or_else(
        || (false, text.strip_prefix('+').unwrap_or(text)),
        |rest| (true, rest),
    );
    let magnitude = scaled(digits, places)?;
    Some(if negative { -magnitude } else { magnitude })
}

/// The `xsd:decimal` `text`, signed, in thousandths, to the nearest whole number.
fn signed_thousandths(text: &str) -> Option<i64> {
    i64::try_from(signed_scaled(text, 3)?).ok()
}

/// The one point of `text`; `None` when it is not two coordinates.
fn single_point(text: &str) -> Option<VmlPoint> {
    let [found] = <[VmlPoint; 1]>::try_from(coordinate_pairs(text)?).ok()?;
    Some(found)
}

/// `Value` of what was read, `Unstated` when nothing was.
fn stated<T>(value: Option<T>) -> Stated<T> {
    value.map_or(Stated::Unstated, Stated::Value)
}

/// The picture an element's `v:stroke` fills the stroke with, and the colours of a pattern (Part 4,
/// section 19.1.2.21); `None` when the element has no `v:stroke`.
///
/// Each attribute is the element's own, else its shapetype's (section 19.1.2.20). `filltype` is "Default is solid" and states `solid`, `tile`, `pattern` or `frame`;
/// `imagealignshape` "Default is true"; `imageaspect` "Default is ignore"; `imagesize` "Default is
/// the size of the image". `color` "Default is black" and "Overrides the strokecolor attribute of a
/// shape", else the element's `strokecolor`; "color2 ... used when filltype is pattern. Default is
/// no value." A value outside its type's list or one that cannot be read reads as omitted.
#[must_use = "this only returns the value"]
pub fn stroke_fill<S>(source: &S) -> Option<VmlImageFill>
where
    S: StrokeSource + ?Sized,
{
    source.stroke_layers().into_iter().flatten().next()?;
    let primary = [
        stroke_value(source, |stroke| stroke.color.as_deref()),
        source.stroke_colors().into_iter().flatten().next(),
    ];
    Some(VmlImageFill {
        aligned_with_shape: true_false(stroke_value(source, |stroke| {
            stroke.imagealignshape.as_ref()
        }))
        .unwrap_or(true),
        aspect: stroke_value(source, |stroke| stroke.imageaspect.as_ref())
            .and_then(|found| {
                named(
                    &IMAGE_ASPECTS,
                    &found.spelling(ConformanceClass::Transitional),
                )
            })
            .unwrap_or(VmlImageAspect::Ignore),
        color: primary
            .into_iter()
            .flatten()
            .find_map(color)
            .unwrap_or_else(|| Rgba::new(0, 0, 0, OPAQUE)),
        color2: stroke_value(source, |stroke| stroke.color2.as_deref()).and_then(color),
        kind: stroke_value(source, |stroke| stroke.filltype.as_ref())
            .and_then(|found| named(&FILL_KINDS, &found.spelling(ConformanceClass::Transitional)))
            .filter(|kind| !matches!(kind, VmlFillKind::Gradient | VmlFillKind::GradientRadial))
            .unwrap_or(VmlFillKind::Solid),
        original: written(stroke_value(source, |stroke| stroke.href.as_deref())),
        relationship: written(
            stroke_value(source, |stroke| stroke.r_id.as_deref())
                .or_else(|| stroke_value(source, |stroke| stroke.relid.as_deref())),
        ),
        size: stroke_value(source, |stroke| stroke.imagesize.as_deref()).and_then(single_point),
        source: written(stroke_value(source, |stroke| stroke.src.as_deref())),
    })
}

/// The first `pick` finds among the `v:stroke` layers of `source`, its own before its shapetype's.
fn stroke_value<'source, S, T, F>(source: &'source S, pick: F) -> Option<&'source T>
where
    S: StrokeSource + ?Sized,
    T: ?Sized,
    F: Fn(&'source LineStrokeSettingsWith<S::User>) -> Option<&'source T>,
{
    source.stroke_layers().into_iter().flatten().find_map(pick)
}

/// Whether `shape` is stroked: `stroked` is overridden by "The on attribute of the stroke element",
/// and `on` "overrides the shape's stroke attribute"; each "Default is true" (Part 4, 19.1.2.21).
#[must_use = "this only returns the value"]
pub fn stroked<S>(shape: &S) -> Toggle
where
    S: StrokeToggle + ?Sized,
{
    shape.stroke_toggle()
}

/// The rectangles of the `textboxrect` `text` (see [`VmlOutline::text_rectangles`]), each
/// parameter worked out by `value`.
fn text_rectangles<F>(text: Option<&str>, origin: Point, size: Point, value: F) -> Vec<[i64; 4]>
where
    F: Fn(Parameter) -> Option<i64>,
{
    let Some(written) = text else {
        return vec![[origin.x, origin.y, origin.x + size.x, origin.y + size.y]];
    };
    written
        .split(';')
        .map(|set| {
            let [left, top, right, bottom] =
                <[Parameter; 4]>::try_from(path_parameters(set)?).ok()?;
            Some([value(left)?, value(top)?, value(right)?, value(bottom)?])
        })
        .collect::<Option<_>>()
        .unwrap_or_default()
}

/// The toggle from the truth of a shape's own `filled` or `stroked`, `shape`, and its `child`; a
/// text that is no `ST_TrueFalse` value counts as absent.
fn toggle(shape: Option<bool>, child: Child) -> Toggle {
    match child {
        Child::On(on) => match (on, shape) {
            (Some(stated_on), _) => Toggle::Decided(stated_on),
            (None, Some(false)) => Toggle::Open {
                child: true,
                shape: false,
            },
            (None, Some(true) | None) => Toggle::Decided(true),
        },
        Child::Absent => Toggle::Decided(shape.unwrap_or(true)),
    }
}

/// Whether `toggle` turns a fill or a stroke on, as `hasfill` and `hasstroke` read it from "the on
/// attribute" (section 19.1.2.4): a child's absent `on` is its default.
const fn turned_on(toggle: Toggle) -> bool {
    match toggle {
        Toggle::Decided(on) => on,
        Toggle::Open {
            child,
            shape: _attribute,
        } => child,
    }
}

/// `offset` with the signs of its x and y changed, each in its own unit.
fn turned_round(offset: VmlShadowOffset) -> VmlShadowOffset {
    let turned = |distance| match distance {
        VmlShadowDistance::Points(points) => VmlShadowDistance::Points(points.saturating_neg()),
        VmlShadowDistance::Share(share) => VmlShadowDistance::Share(share.saturating_neg()),
    };
    VmlShadowOffset {
        x: turned(offset.x),
        y: turned(offset.y),
    }
}

/// `text` as written, `None` when it is absent or only spaces.
fn written(text: Option<&str>) -> Option<String> {
    text.filter(|found| !found.trim().is_empty())
        .map(str::to_owned)
}

/// `bytes` without the conditional-comment markers Office writes in a VML part, `<![if ...]>` and
/// `<![endif]>`, which are not well-formed XML; a CDATA section stays.
fn without_conditional_markers(bytes: &[u8]) -> Vec<u8> {
    let mut kept = Vec::with_capacity(bytes.len());
    let mut rest = bytes;
    while let Some(start) = position(rest, b"<![") {
        let (before, marker) = rest.split_at_checked(start).unwrap_or_default();
        kept.extend_from_slice(before);
        let cdata = marker.starts_with(b"<![CDATA[");
        let length = if cdata {
            position(marker, b"]]>").map_or(marker.len(), |end| end.saturating_add(3))
        } else {
            marker
                .iter()
                .position(|&byte| byte == b'>')
                .map_or(marker.len(), |end| end.saturating_add(1))
        };
        let (taken, after) = marker.split_at_checked(length).unwrap_or_default();
        if cdata {
            kept.extend_from_slice(taken);
        }
        rest = after;
    }
    kept.extend_from_slice(rest);
    kept
}

/// The truth an `ST_TrueFalse` attribute states (Part 4, section 20.1.2.5); `None` when it is
/// absent or no value.
fn true_false(value: Option<&BooleanValue>) -> Option<bool> {
    match value?.value().ok()? {
        BooleanValueMember::T | BooleanValueMember::True => Some(true),
        BooleanValueMember::F | BooleanValueMember::False => Some(false),
        _ => None,
    }
}
