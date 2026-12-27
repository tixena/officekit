//! The fill, the line and the effects a shape is drawn with: its own properties over its style's
//! references into the theme (ECMA-376 Part 1, sections 20.1.2.2.24 and 20.1.4.2).
//!
//! It also gives the fill a group of shapes states (sections 20.1.2.2.22 and 20.1.8.35), the line
//! a table cell states for each of its edges (section 21.1.3.17), the lengths of a line's dashes
//! (sections 20.1.8.21 and 20.1.10.49), a gradient's stops in the order of their places and the
//! direction of its `a:lin` (sections 20.1.8.36 and 20.1.8.41), and the cells of a preset pattern
//! (section 20.1.10.51).

mod patterns;
#[cfg(test)]
mod tests;

use officekit_markup::drawing::{
    AlignmentType, BlendMode, BlurEffect, BottomBorderLineProperties,
    BottomLeftToTopRightBorderLineProperties, ColorContent, CompoundLineType,
    CompoundLineTypeMember, EffectContainerContent, EffectContainerEffectLst, EffectContainerType,
    EffectContainerTypeMember, EffectEffectReference, EffectPropertiesContent, EffectReference,
    EffectStyle, EndLineCap, EndLineCapMember, FillOverlayEffect, FillPropertiesContent,
    FillReference, FixedAngle, FormatScheme, GlowEffect, GradientFill, GradientFillContent,
    InnerShadowEffect, LeftBorderLineProperties, LineDashContent, LineFillContent,
    LineHeadEndStyle, LineJoinContent, LineReference, LineWidth, OuterShadowEffect, Outline,
    PatternFill, Percentage, PictureFill, PositiveCoordinate, PositiveFixedAngle,
    PositiveFixedPercentage, PositivePercentageValueWithSign, PresetLineDashValueMember,
    PresetPatternValue, PresetShadow, PresetShadowTypeMember, RectangleAlignments,
    RectangleAlignmentsMember, ReflectionEffect, RightBorderLineProperties, SoftEdgeEffect,
    SolidFill, StyleMatrixColumnIndex, TableCellProperties, TailLineEndStyle,
    TopBorderLineProperties, TopLeftToBottomRightBorderLineProperties,
};
use officekit_markup::{
    Spelling as _, chart, chart_drawing, diagram, drawing, office_drawing_2007_8_2_chart,
    office_drawing_2008_diagram, office_drawing_2010_picture, office_drawing_2012_chart,
    office_drawing_2012_chart_style, office_drawing_2013_main_command, office_drawing_2014_chart,
    office_drawing_2014_chartex, office_drawing_2016_12_diagram, office_drawing_2017_model3d,
    office_word_2010_wordprocessing_group, office_word_2010_wordprocessing_shape, picture,
    presentation, spreadsheet_drawing, wordprocessing_drawing,
};
use officekit_xml::conformance::ConformanceClass;
use officekit_xml::values::parse::boolean;

use super::color::{Rgba, color, percentage, positive_fixed_percentage, positive_percentage};
use super::geometry::sine_cosine_of_angle;
use super::scheme::ThemeColors;
use patterns::PRESET_PATTERNS;

/// Implements [`GroupFormat`] for each `CT_GroupShapeProperties` node given.
macro_rules! group_format {
    ($($properties:ty),+ $(,)?) => {$(
        impl GroupFormat for $properties {
            fn fill(&self) -> Option<&FillPropertiesContent> {
                self.fill_properties_content.as_deref()
            }
        }
    )+};
}

/// Implements `From<&node>` for [`Stated`] for each `CT_LineProperties` node given.
macro_rules! line_properties {
    ($($node:ty),+ $(,)?) => {$(
        impl<'node> From<&'node $node> for Stated<'node> {
            fn from(node: &'node $node) -> Self {
                Self {
                    alignment: node.algn.as_ref(),
                    cap: node.cap.as_ref(),
                    compound: node.cmpd.as_ref(),
                    dash: node.line_dash_content.as_deref(),
                    fill: node.line_fill_content.as_deref(),
                    head_end: node.line_head_end_style.as_deref(),
                    join: node.line_join_content.as_deref(),
                    tail_end: node.tail_line_end_style.as_deref(),
                    width: node.w.as_ref(),
                }
            }
        }
    )+};
}

/// Implements [`ShapeFormat`] for each `CT_ShapeProperties` node given.
macro_rules! shape_format {
    ($($properties:ty),+ $(,)?) => {$(
        impl ShapeFormat for $properties {
            fn effects(&self) -> Option<&EffectPropertiesContent> {
                self.effect_properties_content.as_deref()
            }

            fn fill(&self) -> Option<&FillPropertiesContent> {
                self.fill_properties_content.as_deref()
            }

            fn outline(&self) -> Option<&Outline> {
                self.outline.as_deref()
            }
        }
    )+};
}

/// Implements [`StyleReferences`] for each `CT_ShapeStyle` node given.
macro_rules! style_references {
    ($($style:ty),+ $(,)?) => {$(
        impl StyleReferences for $style {
            fn effect_reference(&self) -> Option<&EffectReference> {
                Some(&self.effect_reference)
            }

            fn fill_reference(&self) -> Option<&FillReference> {
                Some(&self.fill_reference)
            }

            fn line_reference(&self) -> Option<&LineReference> {
                Some(&self.line_reference)
            }
        }
    )+};
}

/// One of the six lines a table cell states in its `a:tcPr` (section 21.1.3.17).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum CellEdge {
    /// `a:lnB`, the bottom edge.
    Bottom,
    /// `a:lnBlToTr`, the diagonal from the bottom left to the top right.
    BottomLeftToTopRight,
    /// `a:lnL`, the left edge.
    Left,
    /// `a:lnR`, the right edge.
    Right,
    /// `a:lnT`, the top edge.
    Top,
    /// `a:lnTlToBr`, the diagonal from the top left to the bottom right.
    TopLeftToBottomRight,
}

/// How the effects of a container apply, its `type` (section 20.1.10.22).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum ContainerKind {
    /// `sib`: each effect is separately applied to the parent object.
    Sibling,
    /// `tree`: each effect is applied to the result of the previous.
    Tree,
}

/// One dash of a line and the gap after it, each in thousandths of a percent of the line's
/// width: 100000 is one line width (sections 20.1.8.22 and 20.1.10.49).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct DashStop {
    /// The length of the dash.
    pub dash: u32,
    /// The length of the gap after it.
    pub gap: u32,
}

impl DashStop {
    /// A dash `dash` long and the gap `gap` long after it, in thousandths of a percent of the
    /// line's width.
    #[must_use = "this only builds the value"]
    pub const fn new(dash: u32, gap: u32) -> Self {
        Self { dash, gap }
    }
}

/// One effect a shape is drawn with (section 20.1.8).
///
/// Each length is in English Metric Units, each angle in 60000ths of a degree and each percent in
/// thousandths of a percent, as the file writes them. An attribute that is absent or no value of
/// its type has the schema's default.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Effect {
    /// `a:blur` (section 20.1.8.15).
    Blur {
        /// `grow`; `true` by default.
        grow: bool,
        /// `rad`; 0 by default.
        radius: i64,
    },
    /// `a:effectDag` or `a:cont`: effects applied side by side or one after the other (sections
    /// 20.1.8.25, 20.1.8.20 and 20.1.10.22).
    Container {
        /// The container's children, in the file's order.
        effects: Vec<Self>,
        /// `type`; [`ContainerKind::Sibling`] by default.
        kind: ContainerKind,
        /// `name`, as stated.
        name: Option<String>,
    },
    /// `a:fillOverlay`: a fill laid over the shape with a blend (section 20.1.8.29).
    FillOverlay {
        /// `blend`, which the schema requires.
        blend: BlendMode,
        /// The fill it states, read as a shape's.
        fill: Fill,
    },
    /// `a:glow` (section 20.1.8.32).
    Glow {
        /// The colour it states; `None` when nothing gives it.
        color: Option<Rgba>,
        /// `rad`; 0 by default.
        radius: i64,
    },
    /// `a:innerShdw` (section 20.1.8.40).
    InnerShadow {
        /// `blurRad`; 0 by default.
        blur: i64,
        /// The colour it states; `None` when nothing gives it.
        color: Option<Rgba>,
        /// `dir`; 0 by default.
        direction: i64,
        /// `dist`; 0 by default.
        distance: i64,
    },
    /// A node of an effect graph that changes pixels, as stated (section 20.1.8.25).
    Operation(EffectContainerContent),
    /// `a:outerShdw` (section 20.1.8.45).
    OuterShadow {
        /// `algn`; `b` by default.
        alignment: RectangleAlignments,
        /// `blurRad`; 0 by default.
        blur: i64,
        /// The colour it states; `None` when nothing gives it.
        color: Option<Rgba>,
        /// `dir`; 0 by default.
        direction: i64,
        /// `dist`; 0 by default.
        distance: i64,
        /// `rotWithShape`; `true` by default.
        rotates: bool,
        /// `sx`; 100000 by default.
        scale_x: i64,
        /// `sy`; 100000 by default.
        scale_y: i64,
        /// `kx`; 0 by default.
        skew_x: i64,
        /// `ky`; 0 by default.
        skew_y: i64,
    },
    /// `a:effect`: a reference to a container or to the shape's fill, line or children (section
    /// 20.1.8.24).
    Reference(EffectReferenceTarget),
    /// `a:reflection` (section 20.1.8.50).
    Reflection {
        /// `algn`; `b` by default.
        alignment: RectangleAlignments,
        /// `blurRad`; 0 by default.
        blur: i64,
        /// `dir`; 0 by default.
        direction: i64,
        /// `dist`; 0 by default.
        distance: i64,
        /// `endA`; 0 by default.
        end_opacity: u32,
        /// `endPos`; 100000 by default.
        end_position: u32,
        /// `fadeDir`; 5400000 by default.
        fade_direction: i64,
        /// `rotWithShape`; `true` by default.
        rotates: bool,
        /// `sx`; 100000 by default.
        scale_x: i64,
        /// `sy`; 100000 by default.
        scale_y: i64,
        /// `kx`; 0 by default.
        skew_x: i64,
        /// `ky`; 0 by default.
        skew_y: i64,
        /// `stA`; 100000 by default.
        start_opacity: u32,
        /// `stPos`; 0 by default.
        start_position: u32,
    },
    /// `a:softEdge` (section 20.1.8.53).
    SoftEdge {
        /// `rad`, which the schema requires.
        radius: i64,
    },
}

/// What an `a:effect` refers to, its `ref` (section 20.1.8.24).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum EffectReferenceTarget {
    /// `children`: the combined effects of the logical child shapes or text.
    Children,
    /// `fill`: the fill effect.
    Fill,
    /// `fillLine`: the combined fill and line effects.
    FillLine,
    /// `line`: the line effect.
    Line,
    /// The `name` of an effect container.
    Named(String),
}

/// The fill a shape is drawn with (section 20.1.8).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Fill {
    /// `a:gradFill`: its stops in the file's order, and the node for the rest.
    Gradient {
        /// The `a:gradFill` as the file states it.
        fill: GradientFill,
        /// Its `a:gs`, each with its colour worked out.
        stops: Vec<GradientStop>,
    },
    /// `a:grpFill`: the fill of the group the shape is in.
    Group,
    /// `a:noFill`, or no fill from the shape or its style.
    None,
    /// `a:pattFill`: its two colours, and the node for the pattern.
    Pattern {
        /// The colour of `a:bgClr`; `None` when nothing gives it.
        background: Option<Rgba>,
        /// The `a:pattFill` as the file states it.
        fill: PatternFill,
        /// The colour of `a:fgClr`; `None` when nothing gives it.
        foreground: Option<Rgba>,
    },
    /// `a:blipFill`.
    Picture(PictureFill),
    /// `a:solidFill`: one colour with its opacity; `None` inside when nothing gives the colour.
    Solid(Option<Rgba>),
}

/// What a fill and a line are worked out with: the theme's lists of styles and its colours.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Formats<'theme> {
    /// The colours of the scheme names.
    pub colors: &'theme ThemeColors,
    /// The theme's `a:fmtScheme`; `None` for a file with no theme part.
    pub scheme: Option<&'theme FormatScheme>,
}

impl<'theme> Formats<'theme> {
    /// The theme's colours and its `a:fmtScheme`, `None` for a file with no theme part.
    #[must_use = "this only builds the value"]
    pub const fn new(colors: &'theme ThemeColors, scheme: Option<&'theme FormatScheme>) -> Self {
        Self { colors, scheme }
    }
}

/// One stop of a gradient, an `a:gs` (section 20.1.8.36).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct GradientStop {
    /// The stop's colour; `None` when nothing gives it.
    pub color: Option<Rgba>,
    /// The stop's place in thousandths of a percent; `None` when `pos` is absent or no value.
    pub position: Option<u32>,
}

impl GradientStop {
    /// The stop of `color` at `position`, in thousandths of a percent.
    #[must_use = "this only builds the value"]
    pub const fn new(color: Option<Rgba>, position: Option<u32>) -> Self {
        Self { color, position }
    }
}

/// The properties of a group of shapes: a `grpSpPr` of any namespace (section 20.1.2.2.22).
pub trait GroupFormat {
    /// The fill the group states.
    fn fill(&self) -> Option<&FillPropertiesContent>;
}

/// The line a shape is drawn with: each thing from the shape's own `a:ln`, else from the theme's
/// line style its `a:lnRef` names (section 20.1.2.2.24).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Line {
    /// `algn` as stated; the standard states no default.
    pub alignment: Option<AlignmentType>,
    /// `cap`; `sq` when neither states it.
    pub cap: EndLineCap,
    /// `cmpd`; `sng` when neither states it.
    pub compound: CompoundLineType,
    /// `a:prstDash` or `a:custDash`, as stated.
    pub dash: Option<LineDashContent>,
    /// The line's fill, read as a shape's; [`Fill::None`] when neither states one.
    pub fill: Fill,
    /// `a:headEnd`, as stated.
    pub head_end: Option<LineHeadEndStyle>,
    /// `a:round`, `a:bevel` or `a:miter` with its `lim`, as stated.
    pub join: Option<LineJoinContent>,
    /// `a:tailEnd`, as stated.
    pub tail_end: Option<TailLineEndStyle>,
    /// `w` in English Metric Units; 0 when neither states one that is a value of `ST_LineWidth`.
    pub width: i64,
}

/// What a preset shadow's row of section 20.1.10.52 gives its outer shadow besides the preset
/// shadow's own colour, `dist` and `dir`.
#[derive(Clone, Copy)]
struct Perspective {
    alignment: RectangleAlignmentsMember,
    scale_x: i64,
    scale_y: i64,
    skew_x: i64,
    skew_y: i64,
}

/// The properties of a shape: an `spPr` of any namespace.
pub trait ShapeFormat {
    /// The shape's own `a:effectLst` or `a:effectDag`; `None` unless the type gives it.
    fn effects(&self) -> Option<&EffectPropertiesContent> {
        None
    }
    /// The fill the shape states.
    fn fill(&self) -> Option<&FillPropertiesContent>;
    /// The shape's own `a:ln`.
    fn outline(&self) -> Option<&Outline>;
}

/// What a `CT_LineProperties` node states: `a:ln`, or one of the six lines of a table cell.
#[derive(Clone, Copy)]
struct Stated<'node> {
    alignment: Option<&'node AlignmentType>,
    cap: Option<&'node EndLineCap>,
    compound: Option<&'node CompoundLineType>,
    dash: Option<&'node LineDashContent>,
    fill: Option<&'node LineFillContent>,
    head_end: Option<&'node LineHeadEndStyle>,
    join: Option<&'node LineJoinContent>,
    tail_end: Option<&'node TailLineEndStyle>,
    width: Option<&'node LineWidth>,
}

/// A shape's style: a `style` element of any namespace (section 20.1.2.2.37).
pub trait StyleReferences {
    /// The style's `a:effectRef`; `None` unless the type gives it.
    fn effect_reference(&self) -> Option<&EffectReference> {
        None
    }
    /// The style's `a:fillRef`.
    fn fill_reference(&self) -> Option<&FillReference>;
    /// The style's `a:lnRef`.
    fn line_reference(&self) -> Option<&LineReference>;
}

group_format!(
    chart_drawing::GroupShapeProperties,
    drawing::VisualGroupShapeProperties,
    office_drawing_2008_diagram::GrpSpPr,
    office_drawing_2013_main_command::GrpSpPrGroupShapeProperties,
    office_word_2010_wordprocessing_group::GrpSpPr,
    presentation::GroupShapeProperties,
    spreadsheet_drawing::GroupShapeProperties,
    wordprocessing_drawing::GroupShapeProperties,
);

line_properties!(
    Outline,
    BottomBorderLineProperties,
    BottomLeftToTopRightBorderLineProperties,
    LeftBorderLineProperties,
    RightBorderLineProperties,
    TopBorderLineProperties,
    TopLeftToBottomRightBorderLineProperties,
);

shape_format!(
    chart::ShapeProperties,
    chart_drawing::ShapeProperties,
    diagram::ShapeProperties,
    drawing::ShapeProperties,
    office_drawing_2007_8_2_chart::SpPr,
    office_drawing_2008_diagram::SpPr,
    office_drawing_2012_chart::SpPr,
    office_drawing_2012_chart_style::SpPr,
    office_drawing_2014_chart::SpPr,
    office_drawing_2014_chartex::SpPr,
    office_drawing_2016_12_diagram::SpPr,
    office_drawing_2017_model3d::SpPr,
    office_word_2010_wordprocessing_shape::SpPr,
    picture::ShapeProperties,
    presentation::ShapeProperties,
    spreadsheet_drawing::ShapeProperties,
    wordprocessing_drawing::ShapeProperties,
);

style_references!(
    chart_drawing::ShapeStyle,
    diagram::ShapeStyle,
    drawing::ShapeStyle,
    office_drawing_2008_diagram::Style,
    office_drawing_2010_picture::Style,
    office_word_2010_wordprocessing_shape::Style,
    presentation::ShapeStyle,
    spreadsheet_drawing::ShapeStyle,
    wordprocessing_drawing::ShapeStyle,
);

/// The member an `ST_RectAlignment` states; `b`, the schema's default, when it is absent or no
/// value.
fn alignment(value: Option<&RectangleAlignments>) -> RectangleAlignments {
    RectangleAlignments::from(
        value
            .and_then(|stated| stated.value().ok())
            .unwrap_or(RectangleAlignmentsMember::B),
    )
}

/// The 60000ths of a degree an `ST_PositiveFixedAngle` states; `default` when it is absent or no
/// value.
fn angle(value: Option<&PositiveFixedAngle>, default: i64) -> i64 {
    value
        .and_then(|stated| stated.value().ok())
        .unwrap_or(default)
}

/// The effect of an `a:blur`.
fn blur_effect(blur: &BlurEffect) -> Effect {
    Effect::Blur {
        grow: flag(blur.grow.as_deref()),
        radius: length(blur.rad.as_ref()),
    }
}

/// The line the table cell of `properties` states for `edge`, read as [`line`] reads a shape's
/// own `a:ln` (sections 21.1.3.5 to 21.1.3.10); `None` when the cell states none. No table style
/// is read.
#[must_use = "this only returns the value"]
pub fn cell_line(
    properties: &TableCellProperties,
    edge: CellEdge,
    formats: Formats<'_>,
) -> Option<Line> {
    let own = match edge {
        CellEdge::Bottom => properties
            .bottom_border_line_properties
            .as_deref()
            .map(Stated::from),
        CellEdge::BottomLeftToTopRight => properties
            .bottom_left_to_top_right_border_line_properties
            .as_deref()
            .map(Stated::from),
        CellEdge::Left => properties
            .left_border_line_properties
            .as_deref()
            .map(Stated::from),
        CellEdge::Right => properties
            .right_border_line_properties
            .as_deref()
            .map(Stated::from),
        CellEdge::Top => properties
            .top_border_line_properties
            .as_deref()
            .map(Stated::from),
        CellEdge::TopLeftToBottomRight => properties
            .top_left_to_bottom_right_border_line_properties
            .as_deref()
            .map(Stated::from),
    }?;
    Some(read_line(Some(own), None, formats.colors, None))
}

/// The container of an `a:effectDag` or an `a:cont` of `kind` and `name` whose children are
/// `content`, each child read as [`graph_node`] reads it (sections 20.1.8.20 and 20.1.8.25).
fn container(
    content: &[EffectContainerContent],
    kind: Option<&EffectContainerType>,
    name: Option<&str>,
    colors: &ThemeColors,
    placeholder: Option<Rgba>,
) -> Effect {
    let tree = kind.and_then(|stated| stated.value().ok()) == Some(EffectContainerTypeMember::Tree);
    Effect::Container {
        effects: content
            .iter()
            .flat_map(|node| graph_node(node, colors, placeholder))
            .collect(),
        kind: if tree {
            ContainerKind::Tree
        } else {
            ContainerKind::Sibling
        },
        name: name.map(String::from),
    }
}

/// The dashes of `dash`, each in thousandths of a percent of the line's width (sections 20.1.8.22
/// and 20.1.10.49).
///
/// An `a:custDash` gives its `a:ds` in order, leaving out one whose `d` or `sp` is absent or no
/// value. An `a:prstDash` gives the runs of the standard's row for its `val`: each run of ones a
/// dash and the run of zeros after it its gap, each one and each zero 100000. A solid line has
/// none, nor has an `a:prstDash` whose `val` is absent or no member, nor a node the schemas do not
/// declare.
///
/// The standard's rows: `dash` 1111000, `dashDot` 11110001000, `dot` 1000, `lgDash` 11111111000,
/// `lgDashDot` 111111110001000, `lgDashDotDot` 1111111100010001000, `solid` 1, `sysDash` 1110,
/// `sysDashDot` 111010, `sysDashDotDot` 11101010 and `sysDot` 10.
#[must_use = "this only returns the value"]
pub fn dash_stops(dash: &LineDashContent) -> Vec<DashStop> {
    match dash {
        LineDashContent::CustomDash(custom) => custom
            .stop
            .iter()
            .filter_map(|stop| {
                Some(DashStop::new(
                    dash_length(stop.d.as_ref())?,
                    dash_length(stop.sp.as_ref())?,
                ))
            })
            .collect(),
        LineDashContent::PresetDash(preset) => preset
            .val
            .as_ref()
            .and_then(|val| val.value().ok())
            .map_or_default(preset_stops)
            .to_vec(),
        LineDashContent::Other(_) | _ => Vec::new(),
    }
}

/// The thousandths of a percent an `a:ds`'s `d` or `sp` states; `None` when it is absent or no
/// value.
fn dash_length(length: Option<&PositivePercentageValueWithSign>) -> Option<u32> {
    positive_percentage(&length?.spelling(ConformanceClass::Transitional))
}

/// The effects of an `a:effectLst`, in the order of the schema's sequence: blur, fill overlay,
/// glow, inner shadow, outer shadow, preset shadow, reflection and soft edge (section 20.1.8.26).
fn effect_list(
    list: &EffectContainerEffectLst,
    colors: &ThemeColors,
    placeholder: Option<Rgba>,
) -> Vec<Effect> {
    let mut effects = Vec::new();
    effects.extend(list.blur_effect.as_deref().map(blur_effect));
    effects.extend(
        list.fill_overlay_effect
            .as_deref()
            .and_then(|overlay| fill_overlay(overlay, colors, placeholder)),
    );
    effects.extend(
        list.glow_effect
            .as_deref()
            .map(|glow| glow_effect(glow, colors, placeholder)),
    );
    effects.extend(
        list.inner_shadow_effect
            .as_deref()
            .map(|shadow| inner_shadow(shadow, colors, placeholder)),
    );
    effects.extend(
        list.outer_shadow_effect
            .as_deref()
            .map(|shadow| outer_shadow(shadow, colors, placeholder)),
    );
    if let Some(preset) = list.preset_shadow.as_deref() {
        effects.extend(preset_shadow(preset, colors, placeholder));
    }
    effects.extend(list.reflection_effect.as_deref().map(reflection_effect));
    effects.extend(list.soft_edge_effect.as_deref().and_then(soft_edge));
    effects
}

/// The effects of a shape whose properties are `properties` and whose style is `style`: its own
/// `a:effectLst` or `a:effectDag`, else the effect style its `a:effectRef` names.
///
/// Each effect has the schema's value for what it leaves out (sections 20.1.8.26, 20.1.8.25 and
/// 20.1.4.2.8). An `a:effectLst` with no child states that the shape has no effect. An
/// `a:effectDag` is one [`Effect::Container`], and an `a:prstShdw` the outer shadows its preset
/// stands for (section 20.1.10.52). An effect whose required attribute is absent or no value is
/// left out.
#[must_use = "this only returns the value"]
pub fn effects<P, S>(properties: &P, style: Option<&S>, formats: Formats<'_>) -> Vec<Effect>
where
    P: ShapeFormat + ?Sized,
    S: StyleReferences + ?Sized,
{
    if let Some(own) = properties
        .effects()
        .and_then(|content| read_effects(content, formats.colors, None))
    {
        return own;
    }
    style
        .and_then(StyleReferences::effect_reference)
        .and_then(|reference| referenced_effects(reference, formats))
        .unwrap_or_default()
}

/// The fill of a shape whose properties are `properties` and whose style is `style`: the shape's
/// own fill, else the fill style its `a:fillRef` names (section 20.1.4.2.10).
#[must_use = "this only returns the value"]
pub fn fill<P, S>(properties: &P, style: Option<&S>, formats: Formats<'_>) -> Fill
where
    P: ShapeFormat + ?Sized,
    S: StyleReferences + ?Sized,
{
    if let Some(own) = properties.fill() {
        return read_fill(own, formats.colors, None);
    }
    style
        .and_then(StyleReferences::fill_reference)
        .and_then(|reference| referenced_fill(reference, formats))
        .unwrap_or(Fill::None)
}

/// The effect of an `a:fillOverlay`, its fill's colours with `placeholder` for `phClr`; `None`
/// when its required `blend` is absent or no member.
fn fill_overlay(
    overlay: &FillOverlayEffect,
    colors: &ThemeColors,
    placeholder: Option<Rgba>,
) -> Option<Effect> {
    let blend = overlay.blend.as_ref()?.value().ok()?;
    Some(Effect::FillOverlay {
        blend: BlendMode::from(blend),
        fill: read_fill(&overlay.content, colors, placeholder),
    })
}

/// The `xsd:boolean` `value` states; `true`, the schema's default of `grow` and `rotWithShape`,
/// when it is absent or no value.
fn flag(value: Option<&str>) -> bool {
    value.and_then(boolean).unwrap_or(true)
}

/// The thousandths of a percent an `ST_PositiveFixedPercentage` states, in either class;
/// `default` when it is absent or no value.
fn fraction(value: Option<&PositiveFixedPercentage>, default: u32) -> u32 {
    value
        .and_then(|stated| {
            positive_fixed_percentage(&stated.spelling(ConformanceClass::Transitional))
        })
        .unwrap_or(default)
}

/// The effect of an `a:glow`, its colour with `placeholder` for `phClr`.
fn glow_effect(glow: &GlowEffect, colors: &ThemeColors, placeholder: Option<Rgba>) -> Effect {
    Effect::Glow {
        color: color(&glow.content, colors, placeholder),
        radius: length(glow.rad.as_ref()),
    }
}

/// The fill of an `a:gradFill`, each stop's colour with `placeholder` for `phClr`.
fn gradient_fill(gradient: &GradientFill, colors: &ThemeColors, placeholder: Option<Rgba>) -> Fill {
    let stops = gradient
        .gradient_stop_list
        .iter()
        .flat_map(|list| &list.gradient_stops)
        .map(|stop| GradientStop {
            color: color(&stop.content, colors, placeholder),
            position: stop.pos.as_ref().and_then(|pos| {
                positive_fixed_percentage(&pos.spelling(ConformanceClass::Transitional))
            }),
        })
        .collect();
    Fill::Gradient {
        fill: gradient.clone(),
        stops,
    }
}

/// The effects of one child of an effect graph, with `placeholder` for `phClr` (section 20.1.8.25).
///
/// Each child an `a:effectLst` can hold becomes its variant, a fill overlay included, and a preset
/// shadow its outer shadows; an `a:cont` is a container and an `a:effect` a reference. Any other
/// node the schemas declare is an [`Effect::Operation`] as stated. A node the schemas do not
/// declare is left out.
fn graph_node(
    node: &EffectContainerContent,
    colors: &ThemeColors,
    placeholder: Option<Rgba>,
) -> Vec<Effect> {
    match node {
        EffectContainerContent::BlurEffect(blur) => vec![blur_effect(blur)],
        EffectContainerContent::EffectContainerCont(nested) => vec![container(
            &nested.content,
            nested.r#type.as_ref(),
            nested.name.as_deref(),
            colors,
            placeholder,
        )],
        EffectContainerContent::EffectEffectReference(reference) => reference_target(reference)
            .map(Effect::Reference)
            .into_iter()
            .collect(),
        EffectContainerContent::FillOverlayEffect(overlay) => {
            fill_overlay(overlay, colors, placeholder)
                .into_iter()
                .collect()
        }
        EffectContainerContent::GlowEffect(glow) => vec![glow_effect(glow, colors, placeholder)],
        EffectContainerContent::InnerShadowEffect(shadow) => {
            vec![inner_shadow(shadow, colors, placeholder)]
        }
        EffectContainerContent::OuterShadowEffect(shadow) => {
            vec![outer_shadow(shadow, colors, placeholder)]
        }
        EffectContainerContent::PresetShadow(preset) => preset_shadow(preset, colors, placeholder),
        EffectContainerContent::ReflectionEffect(reflection) => {
            vec![reflection_effect(reflection)]
        }
        EffectContainerContent::SoftEdgeEffect(soft) => soft_edge(soft).into_iter().collect(),
        EffectContainerContent::Other(_) => Vec::new(),
        EffectContainerContent::AlphaBiLevelEffect(_)
        | EffectContainerContent::AlphaCeilingEffect(_)
        | EffectContainerContent::AlphaFloorEffect(_)
        | EffectContainerContent::AlphaInsetOutsetEffect(_)
        | EffectContainerContent::AlphaInverseEffect(_)
        | EffectContainerContent::AlphaModulateEffect(_)
        | EffectContainerContent::AlphaModulateFixedEffect(_)
        | EffectContainerContent::AlphaReplaceEffect(_)
        | EffectContainerContent::BiLevel(_)
        | EffectContainerContent::BlendEffect(_)
        | EffectContainerContent::ColorChangeEffect(_)
        | EffectContainerContent::DuotoneEffect(_)
        | EffectContainerContent::FillFillEffect(_)
        | EffectContainerContent::GrayScaleEffect(_)
        | EffectContainerContent::HueSaturationLuminanceEffect(_)
        | EffectContainerContent::LuminanceEffect(_)
        | EffectContainerContent::RelativeOffsetEffect(_)
        | EffectContainerContent::SolidColorReplacement(_)
        | EffectContainerContent::TintEffect(_)
        | EffectContainerContent::TransformEffect(_)
        | _ => vec![Effect::Operation(node.clone())],
    }
}

/// The fill the group of `properties` states, read as a shape's own fill is (section 20.1.8.35).
///
/// It is what a shape of the group that states `a:grpFill` is drawn with. A group that states
/// `a:grpFill` itself gives [`Fill::Group`].
#[must_use = "this only returns the value"]
pub fn group_fill<G>(properties: &G, formats: Formats<'_>) -> Fill
where
    G: GroupFormat + ?Sized,
{
    properties
        .fill()
        .map_or(Fill::None, |own| read_fill(own, formats.colors, None))
}

/// The 1-based `index` a style matrix reference states; `None` when it is absent or no value.
fn index(idx: Option<&StyleMatrixColumnIndex>) -> Option<usize> {
    usize::try_from(idx?.value().ok()?).ok()
}

/// The effect of an `a:innerShdw`, its colour with `placeholder` for `phClr`.
fn inner_shadow(
    shadow: &InnerShadowEffect,
    colors: &ThemeColors,
    placeholder: Option<Rgba>,
) -> Effect {
    Effect::InnerShadow {
        blur: length(shadow.blur_rad.as_ref()),
        color: color(&shadow.content, colors, placeholder),
        direction: angle(shadow.dir.as_ref(), 0),
        distance: length(shadow.dist.as_ref()),
    }
}

/// The English Metric Units an `ST_PositiveCoordinate` states; 0, the schema's default of every
/// such attribute of an effect, when it is absent or no value.
fn length(value: Option<&PositiveCoordinate>) -> i64 {
    value.and_then(|stated| stated.value().ok()).unwrap_or(0)
}

/// The line of a shape: its own `a:ln` over the line style its `a:lnRef` names, one thing at a
/// time (sections 20.1.2.2.24 and 20.1.4.2.19); `None` when there is neither.
#[must_use = "this only returns the value"]
pub fn line<P, S>(properties: &P, style: Option<&S>, formats: Formats<'_>) -> Option<Line>
where
    P: ShapeFormat + ?Sized,
    S: StyleReferences + ?Sized,
{
    let own = properties.outline();
    let reference = style.and_then(StyleReferences::line_reference);
    let base = reference.and_then(|line_reference| line_style(line_reference, formats));
    if own.is_none() && base.is_none() {
        return None;
    }
    let placeholder = reference_color(
        reference.and_then(|found| found.content.as_deref()),
        formats,
    );
    Some(read_line(
        own.map(Stated::from),
        base.map(Stated::from),
        formats.colors,
        placeholder,
    ))
}

/// The line style `reference` names, the 1-based `idx` into the theme's `a:lnStyleLst` (section
/// 20.1.4.2.19); `None` for 0, past the list's end or with no theme.
fn line_style<'theme>(
    reference: &LineReference,
    formats: Formats<'theme>,
) -> Option<&'theme Outline> {
    formats
        .scheme?
        .line_style_list
        .outline
        .get(index(reference.idx.as_ref())?.checked_sub(1)?)
}

/// A vector along which the colour of `fill`'s `a:lin` changes in a region `width` by `height`
/// English Metric Units (section 20.1.8.41); `None` when there is no `a:lin` or no length.
///
/// x grows to the right and y downward, so a growing `ang` turns clockwise as the page is seen.
/// Only the vector's direction means anything.
///
/// With `scaled` on, the vector is (`height` cos `ang`, `width` sin `ang`), as Office draws it: the
/// section multiplies the cosine by the width and the sine by the height. The lines of one colour
/// of a 45-degree gradient then run along the region's diagonal.
#[must_use = "this only returns the value"]
pub fn linear_direction(fill: &GradientFill, width: i64, height: i64) -> Option<(i128, i128)> {
    let GradientFillContent::LinearGradientFill(linear) = fill.content.as_deref()? else {
        return None;
    };
    let angle = linear
        .ang
        .as_ref()
        .and_then(|ang| ang.value().ok())
        .unwrap_or(0);
    let (sine, cosine) = sine_cosine_of_angle(angle);
    let scaled = linear.scaled.as_deref().and_then(boolean).unwrap_or(false);
    let direction = if scaled {
        (
            i128::from(height).checked_mul(cosine)?,
            i128::from(width).checked_mul(sine)?,
        )
    } else {
        (cosine, sine)
    };
    (direction != (0, 0)).then_some(direction)
}

/// `stops` in the order of their places: those with a colour and a place, sorted by place, two
/// of one place in the file's order (section 20.1.8.36).
#[must_use = "this only returns the value"]
pub fn ordered_stops(stops: &[GradientStop]) -> Vec<GradientStop> {
    let mut ordered: Vec<GradientStop> = stops
        .iter()
        .filter(|stop| stop.color.is_some() && stop.position.is_some())
        .copied()
        .collect();
    ordered.sort_by_key(|stop| stop.position);
    ordered
}

/// The effect of an `a:outerShdw`, its colour with `placeholder` for `phClr`.
fn outer_shadow(
    shadow: &OuterShadowEffect,
    colors: &ThemeColors,
    placeholder: Option<Rgba>,
) -> Effect {
    Effect::OuterShadow {
        alignment: alignment(shadow.algn.as_ref()),
        blur: length(shadow.blur_rad.as_ref()),
        color: color(&shadow.content, colors, placeholder),
        direction: angle(shadow.dir.as_ref(), 0),
        distance: length(shadow.dist.as_ref()),
        rotates: flag(shadow.rot_with_shape.as_deref()),
        scale_x: scale(shadow.sx.as_ref()),
        scale_y: scale(shadow.sy.as_ref()),
        skew_x: skew(shadow.kx.as_ref()),
        skew_y: skew(shadow.ky.as_ref()),
    }
}

/// The 8 rows of 8 cells of the preset pattern `preset`, from the top (section 20.1.10.51).
///
/// In each row bit 7 is the leftmost cell; a set bit is a cell in the foreground colour, `a:fgClr`,
/// and a clear bit one in the background colour, `a:bgClr`. `None` for a value the standard does
/// not list.
#[must_use = "this only returns the value"]
pub fn pattern_cells(preset: &PresetPatternValue) -> Option<[u8; 8]> {
    let name = preset.value().ok()?.as_str();
    let index = PRESET_PATTERNS
        .binary_search_by_key(&name, |&(text, _)| text)
        .ok()?;
    PRESET_PATTERNS.get(index).map(|&(_, cells)| cells)
}

/// The fill of an `a:pattFill`, its two colours with `placeholder` for `phClr`.
fn pattern_fill(pattern: &PatternFill, colors: &ThemeColors, placeholder: Option<Rgba>) -> Fill {
    Fill::Pattern {
        background: pattern
            .background_color
            .as_ref()
            .and_then(|background| color(&background.content, colors, placeholder)),
        fill: pattern.clone(),
        foreground: pattern
            .foreground_color
            .as_ref()
            .and_then(|foreground| color(&foreground.content, colors, placeholder)),
    }
}

/// What the row of section 20.1.10.52 for `member` gives its outer shadows; each parameter the row
/// does not name is the outer shadow's default.
const fn perspective(member: PresetShadowTypeMember) -> Perspective {
    use PresetShadowTypeMember as Preset;
    use RectangleAlignmentsMember::{B, Br, Tl};
    // 40.89 degrees in 60000ths of a degree.
    const SKEW: i64 = 2_453_400;
    let (alignment, scale_x, scale_y, skew_x, skew_y) = match member {
        // align = "tl", sx = 75%, sy = 75%
        Preset::Shdw9 => (Tl, 75_000, 75_000, 0, 0),
        // align = "br", sx = 125%, sy = 125%
        Preset::Shdw10 => (Br, 125_000, 125_000, 0, 0),
        // align = "b", ky = 40.89°, sy = 50%
        Preset::Shdw3 => (B, 100_000, 50_000, 0, SKEW),
        // align = "b", kx = 40.89°, sy = 50%
        Preset::Shdw11 => (B, 100_000, 50_000, SKEW, 0),
        // align = "b", kx = -40.89°, sy = 50%
        Preset::Shdw4 | Preset::Shdw12 => (B, 100_000, 50_000, -SKEW, 0),
        // align = "b", kx = 40.89°, sy = -50%
        Preset::Shdw7 | Preset::Shdw15 => (B, 100_000, -50_000, SKEW, 0),
        // align = "b", kx = -40.89°, sy = -50%
        Preset::Shdw8 | Preset::Shdw16 => (B, 100_000, -50_000, -SKEW, 0),
        // align = "b", sy = 50°: sy is an ST_Percentage, so 50%.
        Preset::Shdw19 => (B, 100_000, 50_000, 0, 0),
        // align = "b", sy = -100°: sy is an ST_Percentage, so -100%.
        Preset::Shdw20 => (B, 100_000, -100_000, 0, 0),
        // No additional attributes specified, for each shadow of the two of 13, 17 and 18.
        Preset::Shdw1
        | Preset::Shdw2
        | Preset::Shdw5
        | Preset::Shdw6
        | Preset::Shdw13
        | Preset::Shdw14
        | Preset::Shdw17
        | Preset::Shdw18
        | _ => (B, 100_000, 100_000, 0, 0),
    };
    Perspective {
        alignment,
        scale_x,
        scale_y,
        skew_x,
        skew_y,
    }
}

/// An outer shadow of a preset shadow: `color`, `direction` and `distance`, no blur, and
/// `perspective`.
fn preset_outer_shadow(
    perspective: Perspective,
    color: Option<Rgba>,
    direction: i64,
    distance: i64,
) -> Effect {
    Effect::OuterShadow {
        alignment: RectangleAlignments::from(perspective.alignment),
        blur: 0,
        color,
        direction,
        distance,
        rotates: true,
        scale_x: perspective.scale_x,
        scale_y: perspective.scale_y,
        skew_x: perspective.skew_x,
        skew_y: perspective.skew_y,
    }
}

/// The outer shadow or the two outer shadows `preset` stands for by its row of section
/// 20.1.10.52, its colour with `placeholder` for `phClr`; none when its required `prst` is absent
/// or no member (section 20.1.8.49).
fn preset_shadow(
    preset: &PresetShadow,
    colors: &ThemeColors,
    placeholder: Option<Rgba>,
) -> Vec<Effect> {
    // 180 and 360 degrees in 60000ths of a degree.
    const HALF_CIRCLE: i64 = 10_800_000;
    const FULL_CIRCLE: i64 = 21_600_000;
    let Some(member) = preset.prst.as_ref().and_then(|prst| prst.value().ok()) else {
        return Vec::new();
    };
    let parameters = perspective(member);
    let shadow_color = color(&preset.content, colors, placeholder);
    let direction = angle(preset.dir.as_ref(), 0);
    let distance = length(preset.dist.as_ref());
    let first = preset_outer_shadow(parameters, shadow_color, direction, distance);
    // Shadow 2: "color = min(1, shadow 1's color (0 <= r, g, b <= 1) + 102/255), per r, g, b".
    let lighter = shadow_color.map(|first_color| {
        Rgba::new(
            first_color.red.saturating_add(102),
            first_color.green.saturating_add(102),
            first_color.blue.saturating_add(102),
            first_color.opacity,
        )
    });
    match member {
        // dist = 2 * shadow 1's distance
        PresetShadowTypeMember::Shdw13 => vec![
            first,
            preset_outer_shadow(parameters, lighter, direction, distance.saturating_mul(2)),
        ],
        // dir = shadow 1's direction + 180°
        PresetShadowTypeMember::Shdw17 | PresetShadowTypeMember::Shdw18 => {
            let turned = (direction + HALF_CIRCLE).rem_euclid(FULL_CIRCLE);
            vec![
                first,
                preset_outer_shadow(parameters, lighter, turned, distance),
            ]
        }
        PresetShadowTypeMember::Shdw1
        | PresetShadowTypeMember::Shdw2
        | PresetShadowTypeMember::Shdw3
        | PresetShadowTypeMember::Shdw4
        | PresetShadowTypeMember::Shdw5
        | PresetShadowTypeMember::Shdw6
        | PresetShadowTypeMember::Shdw7
        | PresetShadowTypeMember::Shdw8
        | PresetShadowTypeMember::Shdw9
        | PresetShadowTypeMember::Shdw10
        | PresetShadowTypeMember::Shdw11
        | PresetShadowTypeMember::Shdw12
        | PresetShadowTypeMember::Shdw14
        | PresetShadowTypeMember::Shdw15
        | PresetShadowTypeMember::Shdw16
        | PresetShadowTypeMember::Shdw19
        | PresetShadowTypeMember::Shdw20
        | _ => vec![first],
    }
}

/// The dashes of the standard's row for `member`, each beside its row (section 20.1.10.49).
const fn preset_stops(member: PresetLineDashValueMember) -> &'static [DashStop] {
    const DASH: DashStop = DashStop::new(400_000, 300_000);
    const DOT: DashStop = DashStop::new(100_000, 300_000);
    const LARGE_DASH: DashStop = DashStop::new(800_000, 300_000);
    const SYSTEM_DASH: DashStop = DashStop::new(300_000, 100_000);
    const SYSTEM_DOT: DashStop = DashStop::new(100_000, 100_000);
    match member {
        // 1111000
        PresetLineDashValueMember::Dash => &[DASH],
        // 11110001000
        PresetLineDashValueMember::DashDot => &[DASH, DOT],
        // 1000
        PresetLineDashValueMember::Dot => &[DOT],
        // 11111111000
        PresetLineDashValueMember::LgDash => &[LARGE_DASH],
        // 111111110001000
        PresetLineDashValueMember::LgDashDot => &[LARGE_DASH, DOT],
        // 1111111100010001000
        PresetLineDashValueMember::LgDashDotDot => &[LARGE_DASH, DOT, DOT],
        // 1110
        PresetLineDashValueMember::SysDash => &[SYSTEM_DASH],
        // 111010
        PresetLineDashValueMember::SysDashDot => &[SYSTEM_DASH, SYSTEM_DOT],
        // 11101010
        PresetLineDashValueMember::SysDashDotDot => &[SYSTEM_DASH, SYSTEM_DOT, SYSTEM_DOT],
        // 10
        PresetLineDashValueMember::SysDot => &[SYSTEM_DOT],
        // 1: an unbroken line.
        PresetLineDashValueMember::Solid | _ => &[],
    }
}

/// The effects `content` states, with `placeholder` for `phClr`; `None` for a node the schemas do
/// not declare, which states neither list.
pub(super) fn read_effects(
    content: &EffectPropertiesContent,
    colors: &ThemeColors,
    placeholder: Option<Rgba>,
) -> Option<Vec<Effect>> {
    match content {
        EffectPropertiesContent::EffectContainerEffectDag(graph) => Some(vec![container(
            &graph.content,
            graph.r#type.as_ref(),
            graph.name.as_deref(),
            colors,
            placeholder,
        )]),
        EffectPropertiesContent::EffectContainerEffectLst(list) => {
            Some(effect_list(list, colors, placeholder))
        }
        EffectPropertiesContent::Other(_) | _ => None,
    }
}

/// The fill `content` states, with `placeholder` for `phClr`; a node the schemas do not declare
/// is no fill.
pub(super) fn read_fill(
    content: &FillPropertiesContent,
    colors: &ThemeColors,
    placeholder: Option<Rgba>,
) -> Fill {
    match content {
        FillPropertiesContent::GradientFill(gradient) => {
            gradient_fill(gradient, colors, placeholder)
        }
        FillPropertiesContent::GroupFill(_) => Fill::Group,
        FillPropertiesContent::PatternFill(pattern) => pattern_fill(pattern, colors, placeholder),
        FillPropertiesContent::PictureFill(picture) => Fill::Picture(PictureFill::clone(picture)),
        FillPropertiesContent::SolidFill(solid) => solid_fill(solid, colors, placeholder),
        FillPropertiesContent::NoFill(_) | FillPropertiesContent::Other(_) | _ => Fill::None,
    }
}

/// The line `own` states over `base`, one thing at a time, with the standard's defaults for what
/// neither states. `placeholder` stands for `phClr` in the fill of `base` only.
fn read_line(
    own: Option<Stated<'_>>,
    base: Option<Stated<'_>>,
    colors: &ThemeColors,
    placeholder: Option<Rgba>,
) -> Line {
    let fill = own
        .and_then(|node| node.fill)
        .map(|content| read_line_fill(content, colors, None))
        .or_else(|| {
            base.and_then(|node| node.fill)
                .map(|content| read_line_fill(content, colors, placeholder))
        })
        .unwrap_or(Fill::None);
    Line {
        alignment: stated(own, base, |node| node.alignment.cloned()),
        cap: stated(own, base, |node| node.cap.cloned())
            .unwrap_or_else(|| EndLineCap::from(EndLineCapMember::Sq)),
        compound: stated(own, base, |node| node.compound.cloned())
            .unwrap_or_else(|| CompoundLineType::from(CompoundLineTypeMember::Sng)),
        dash: stated(own, base, |node| node.dash.cloned()),
        fill,
        head_end: stated(own, base, |node| node.head_end.cloned()),
        join: stated(own, base, |node| node.join.cloned()),
        tail_end: stated(own, base, |node| node.tail_end.cloned()),
        width: stated(own, base, |node| node.width?.value().ok()).unwrap_or(0),
    }
}

/// The fill of a line `content` states, read as [`read_fill`] reads a shape's.
fn read_line_fill(
    content: &LineFillContent,
    colors: &ThemeColors,
    placeholder: Option<Rgba>,
) -> Fill {
    match content {
        LineFillContent::GradientFill(gradient) => gradient_fill(gradient, colors, placeholder),
        LineFillContent::PatternFill(pattern) => pattern_fill(pattern, colors, placeholder),
        LineFillContent::SolidFill(solid) => solid_fill(solid, colors, placeholder),
        LineFillContent::NoFill(_) | LineFillContent::Other(_) | _ => Fill::None,
    }
}

/// The colour a style matrix reference holds, which `phClr` stands for in the style it names.
pub(super) fn reference_color(
    content: Option<&ColorContent>,
    formats: Formats<'_>,
) -> Option<Rgba> {
    color(content?, formats.colors, None)
}

/// What an `a:effect` refers to; `None` when its required `ref` is absent.
fn reference_target(reference: &EffectEffectReference) -> Option<EffectReferenceTarget> {
    Some(match reference.r#ref.as_deref()? {
        "children" => EffectReferenceTarget::Children,
        "fill" => EffectReferenceTarget::Fill,
        "fillLine" => EffectReferenceTarget::FillLine,
        "line" => EffectReferenceTarget::Line,
        name => EffectReferenceTarget::Named(name.to_owned()),
    })
}

/// The effect style `reference` names, the 1-based `idx` into the theme's `a:effectStyleLst`
/// (section 20.1.4.2.8); `None` for 0, past the list's end or with no theme.
pub(super) fn referenced_effect_style<'theme>(
    reference: &EffectReference,
    formats: Formats<'theme>,
) -> Option<&'theme EffectStyle> {
    formats
        .scheme?
        .effect_style_list
        .effect_style
        .get(index(reference.idx.as_ref())?.checked_sub(1)?)
}

/// The effects of the effect style `reference` names, the 1-based `idx` into the theme's
/// `a:effectStyleLst` (section 20.1.4.2.8); `None` for 0, past the list's end or with no theme.
pub(super) fn referenced_effects(
    reference: &EffectReference,
    formats: Formats<'_>,
) -> Option<Vec<Effect>> {
    let style = referenced_effect_style(reference, formats)?;
    let placeholder = reference_color(reference.content.as_deref(), formats);
    read_effects(&style.content, formats.colors, placeholder)
}

/// The fill style `reference` names: 0 and 1000 none, 1 to 999 a fill style, 1001 and above a
/// background fill style (section 20.1.4.2.10). `None` too past the list's end or with no theme.
pub(super) fn referenced_fill(reference: &FillReference, formats: Formats<'_>) -> Option<Fill> {
    let scheme = formats.scheme?;
    let style = match index(reference.idx.as_ref())? {
        0 | 1000 => return None,
        position @ 1..=999 => scheme.fill_style_list.content.get(position - 1),
        position => scheme
            .background_fill_style_list
            .content
            .get(position - 1001),
    }?;
    let placeholder = reference_color(reference.content.as_deref(), formats);
    Some(read_fill(style, formats.colors, placeholder))
}

/// The line style `reference` names, read as [`line`] reads a shape's with the reference's colour
/// for `phClr`; `None` when it names no line style of the theme.
pub(super) fn referenced_line(reference: &LineReference, formats: Formats<'_>) -> Option<Line> {
    let base = line_style(reference, formats)?;
    let placeholder = reference_color(reference.content.as_deref(), formats);
    Some(read_line(
        None,
        Some(Stated::from(base)),
        formats.colors,
        placeholder,
    ))
}

/// The effect of an `a:reflection`.
fn reflection_effect(reflection: &ReflectionEffect) -> Effect {
    Effect::Reflection {
        alignment: alignment(reflection.algn.as_ref()),
        blur: length(reflection.blur_rad.as_ref()),
        direction: angle(reflection.dir.as_ref(), 0),
        distance: length(reflection.dist.as_ref()),
        end_opacity: fraction(reflection.end_a.as_ref(), 0),
        end_position: fraction(reflection.end_pos.as_ref(), 100_000),
        fade_direction: angle(reflection.fade_dir.as_ref(), 5_400_000),
        rotates: flag(reflection.rot_with_shape.as_deref()),
        scale_x: scale(reflection.sx.as_ref()),
        scale_y: scale(reflection.sy.as_ref()),
        skew_x: skew(reflection.kx.as_ref()),
        skew_y: skew(reflection.ky.as_ref()),
        start_opacity: fraction(reflection.st_a.as_ref(), 100_000),
        start_position: fraction(reflection.st_pos.as_ref(), 0),
    }
}

/// The thousandths of a percent an `ST_Percentage` states, in either class; 100000, the schema's
/// default of `sx` and `sy`, when it is absent or no value.
fn scale(value: Option<&Percentage>) -> i64 {
    value
        .and_then(|stated| percentage(&stated.spelling(ConformanceClass::Transitional)))
        .unwrap_or(100_000)
}

/// The 60000ths of a degree an `ST_FixedAngle` states; 0, the schema's default of `kx` and `ky`,
/// when it is absent or no value.
fn skew(value: Option<&FixedAngle>) -> i64 {
    value.and_then(|stated| stated.value().ok()).unwrap_or(0)
}

/// The effect of an `a:softEdge`; `None` when its required `rad` is absent or no value.
fn soft_edge(soft: &SoftEdgeEffect) -> Option<Effect> {
    Some(Effect::SoftEdge {
        radius: soft.rad.as_ref()?.value().ok()?,
    })
}

/// The fill of an `a:solidFill`, with `placeholder` for `phClr`.
fn solid_fill(solid: &SolidFill, colors: &ThemeColors, placeholder: Option<Rgba>) -> Fill {
    Fill::Solid(
        solid
            .content
            .as_deref()
            .and_then(|content| color(content, colors, placeholder)),
    )
}

/// What `field` reads from `own`, else from `base`.
fn stated<'node, T>(
    own: Option<Stated<'node>>,
    base: Option<Stated<'node>>,
    field: impl Fn(Stated<'node>) -> Option<T>,
) -> Option<T> {
    own.and_then(&field).or_else(|| base.and_then(field))
}

/// The line an `a:ln` states, read as [`line`] reads a shape's own.
pub(super) fn stated_line(outline: &Outline, colors: &ThemeColors) -> Line {
    read_line(Some(Stated::from(outline)), None, colors, None)
}
