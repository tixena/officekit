//! The fill and the line a shape is drawn with: its own properties over its style's references
//! into the theme (ECMA-376 Part 1, sections 20.1.2.2.24, 20.1.4.2.10 and 20.1.4.2.19).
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
    AlignmentType, BottomBorderLineProperties, BottomLeftToTopRightBorderLineProperties,
    ColorContent, CompoundLineType, CompoundLineTypeMember, EndLineCap, EndLineCapMember,
    FillPropertiesContent, FillReference, FormatScheme, GradientFill, GradientFillContent,
    LeftBorderLineProperties, LineDashContent, LineFillContent, LineHeadEndStyle, LineJoinContent,
    LineReference, LineWidth, Outline, PatternFill, PictureFill, PositivePercentageValueWithSign,
    PresetLineDashValueMember, PresetPatternValue, RightBorderLineProperties, SolidFill,
    StyleMatrixColumnIndex, TableCellProperties, TailLineEndStyle, TopBorderLineProperties,
    TopLeftToBottomRightBorderLineProperties,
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

use super::color::{Rgba, color, positive_fixed_percentage, positive_percentage};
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

/// The properties of a shape: an `spPr` of any namespace.
pub trait ShapeFormat {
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
    let base = reference.and_then(|line_reference| {
        formats
            .scheme?
            .line_style_list
            .outline
            .get(index(line_reference.idx.as_ref())?.checked_sub(1)?)
    });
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

/// A vector along which the colour of `fill`'s `a:lin` changes in a region `width` by `height`
/// English Metric Units (section 20.1.8.41); `None` when there is no `a:lin` or no length.
///
/// x grows to the right and y downward, so a growing `ang` turns clockwise as the page is seen.
/// Only the vector's direction means anything.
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
            i128::from(width).checked_mul(cosine)?,
            i128::from(height).checked_mul(sine)?,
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

/// The fill `content` states, with `placeholder` for `phClr`; a node the schemas do not declare
/// is no fill.
fn read_fill(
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
fn reference_color(content: Option<&ColorContent>, formats: Formats<'_>) -> Option<Rgba> {
    color(content?, formats.colors, None)
}

/// The fill style `reference` names: 0 and 1000 none, 1 to 999 a fill style, 1001 and above a
/// background fill style (section 20.1.4.2.10). `None` too past the list's end or with no theme.
fn referenced_fill(reference: &FillReference, formats: Formats<'_>) -> Option<Fill> {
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
