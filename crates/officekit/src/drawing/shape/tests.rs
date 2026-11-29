use officekit_markup::common_simple_types::HexadecimalColorValue;
use officekit_markup::drawing::{
    AlignmentType, AlignmentTypeMember, BackgroundColor, BottomBorderLineProperties,
    BottomLeftToTopRightBorderLineProperties, ColorContent, ColorScheme, CompoundLineType,
    CompoundLineTypeMember, CustomDash, EndLineCap, EndLineCapMember, FillPropertiesContent,
    FillReference, ForegroundColor, FormatScheme, GradientFill, GradientFillContent,
    GradientStopList, GradientStops, GroupFill, LeftBorderLineProperties, LineDashContent,
    LineEndType, LineEndTypeMember, LineFillContent, LineHeadEndStyle, LineJoinBevel,
    LineJoinContent, LineReference, LineWidth, LinearGradientFill, MiterLineJoin, NoFill, Outline,
    PathGradient, PatternFill, PictureFill, PositiveFixedAngle, PositiveFixedPercentage,
    PositivePercentageValueWithSign, PresetDash, PresetLineDashValue, PresetLineDashValueMember,
    PresetPatternValue, PresetPatternValueMember, RGBColorModelHexVariant,
    RightBorderLineProperties, SchemeColor, SolidFill, StSchemeColorVal, StSchemeColorValMember,
    StyleMatrixColumnIndex, TableCellProperties, TailLineEndStyle, TopBorderLineProperties,
    TopLeftToBottomRightBorderLineProperties,
};
use officekit_markup::{
    chart, chart_drawing, diagram, drawing, office_drawing_2007_8_2_chart,
    office_drawing_2008_diagram, office_drawing_2010_picture, office_drawing_2012_chart,
    office_drawing_2012_chart_style, office_drawing_2013_main_command, office_drawing_2014_chart,
    office_drawing_2014_chartex, office_drawing_2016_12_diagram, office_drawing_2017_model3d,
    office_word_2010_wordprocessing_group, office_word_2010_wordprocessing_shape, picture,
    presentation, spreadsheet_drawing, wordprocessing_drawing,
};
use officekit_xml::element::Node;

use super::{
    CellEdge, DashStop, Fill, Formats, GradientStop, GroupFormat, Line, ShapeFormat,
    StyleReferences, cell_line, dash_stops, fill, group_fill, line, linear_direction,
    ordered_stops, pattern_cells,
};
use crate::drawing::color::Rgba;
use crate::drawing::scheme::{SchemeMap, ThemeColors};

/// For each `grpSpPr` type given: a node stating a solid fill of `accent2`, checked by
/// [`group_answer`].
macro_rules! check_groups {
    ($($group:ty),+ $(,)?) => {$({
        let mut group = <$group>::default();
        group.fill_properties_content = Some(Box::new(accent_solid_fill()));
        group_answer(stringify!($group), &group);
    })+};
}

/// For each `spPr` type given: a node stating `a:noFill` and an `a:ln`, checked by
/// [`properties_answer`].
macro_rules! check_properties {
    ($($properties:ty),+ $(,)?) => {$({
        let mut stating = <$properties>::default();
        stating.fill_properties_content = Some(Box::new(no_fill()));
        stating.outline = Some(Box::new(width_outline("25400")));
        properties_answer(stringify!($properties), &stating);
    })+};
}

/// For each `style` type given: a node with the references of scenario 1, checked by
/// [`style_answer`].
macro_rules! check_styles {
    ($($style:ty),+ $(,)?) => {$({
        let mut style = <$style>::default();
        *style.fill_reference = accent_fill_reference(2);
        *style.line_reference = accent_line_reference(2);
        style_answer(stringify!($style), &style);
    })+};
}

/// A boxed line of a cell, of type `$line`, stating `w` and nothing more.
macro_rules! width_line {
    ($line:ty, $width:literal) => {{
        let mut line = <$line>::default();
        line.w = Some(LineWidth::from($width.to_owned()));
        Some(Box::new(line))
    }};
}

/// The six edges, in the order of [`CellEdge`]'s variants.
const EDGES: [CellEdge; 6] = [
    CellEdge::Bottom,
    CellEdge::BottomLeftToTopRight,
    CellEdge::Left,
    CellEdge::Right,
    CellEdge::Top,
    CellEdge::TopLeftToBottomRight,
];

/// The share that stands for 1 in the sine and the cosine of a gradient's direction.
const ONE: i128 = 1 << 60;

/// The 54 values of `ST_PresetPatternVal`.
const EVERY_PATTERN: [PresetPatternValueMember; 54] = [
    PresetPatternValueMember::Pct5,
    PresetPatternValueMember::Pct10,
    PresetPatternValueMember::Pct20,
    PresetPatternValueMember::Pct25,
    PresetPatternValueMember::Pct30,
    PresetPatternValueMember::Pct40,
    PresetPatternValueMember::Pct50,
    PresetPatternValueMember::Pct60,
    PresetPatternValueMember::Pct70,
    PresetPatternValueMember::Pct75,
    PresetPatternValueMember::Pct80,
    PresetPatternValueMember::Pct90,
    PresetPatternValueMember::Horz,
    PresetPatternValueMember::Vert,
    PresetPatternValueMember::LtHorz,
    PresetPatternValueMember::LtVert,
    PresetPatternValueMember::DkHorz,
    PresetPatternValueMember::DkVert,
    PresetPatternValueMember::NarHorz,
    PresetPatternValueMember::NarVert,
    PresetPatternValueMember::DashHorz,
    PresetPatternValueMember::DashVert,
    PresetPatternValueMember::Cross,
    PresetPatternValueMember::DnDiag,
    PresetPatternValueMember::UpDiag,
    PresetPatternValueMember::LtDnDiag,
    PresetPatternValueMember::LtUpDiag,
    PresetPatternValueMember::DkDnDiag,
    PresetPatternValueMember::DkUpDiag,
    PresetPatternValueMember::WdDnDiag,
    PresetPatternValueMember::WdUpDiag,
    PresetPatternValueMember::DashDnDiag,
    PresetPatternValueMember::DashUpDiag,
    PresetPatternValueMember::DiagCross,
    PresetPatternValueMember::SmCheck,
    PresetPatternValueMember::LgCheck,
    PresetPatternValueMember::SmGrid,
    PresetPatternValueMember::LgGrid,
    PresetPatternValueMember::DotGrid,
    PresetPatternValueMember::SmConfetti,
    PresetPatternValueMember::LgConfetti,
    PresetPatternValueMember::HorzBrick,
    PresetPatternValueMember::DiagBrick,
    PresetPatternValueMember::SolidDmnd,
    PresetPatternValueMember::OpenDmnd,
    PresetPatternValueMember::DotDmnd,
    PresetPatternValueMember::Plaid,
    PresetPatternValueMember::Sphere,
    PresetPatternValueMember::Weave,
    PresetPatternValueMember::Divot,
    PresetPatternValueMember::Shingle,
    PresetPatternValueMember::Wave,
    PresetPatternValueMember::Trellis,
    PresetPatternValueMember::ZigZag,
];

/// `group` gives its solid fill of `accent2`, and the group's fill is that colour of the theme.
fn group_answer<G>(name: &str, group: &G)
where
    G: GroupFormat,
{
    assert_eq!(group.fill(), Some(&accent_solid_fill()), "{name}");
    assert_eq!(
        group_fill(group, formats_of(&theme_colors(), &scheme())),
        Fill::Solid(Some(rgba(0xED, 0x7D, 0x31))),
        "{name}",
    );
}

/// `stating` gives its `a:noFill` and its `a:ln`, and a default node of its type takes the fill
/// of scenario 1.
fn properties_answer<P>(name: &str, stating: &P)
where
    P: ShapeFormat + Default,
{
    assert_eq!(stating.fill(), Some(&no_fill()), "{name}");
    assert_eq!(stating.outline(), Some(&width_outline("25400")), "{name}");
    let style = shape_style(2, 2);
    assert_eq!(
        fill(
            &P::default(),
            Some(&style),
            formats_of(&theme_colors(), &scheme())
        ),
        Fill::Solid(Some(rgba(0x44, 0x72, 0xC4))),
        "{name}",
    );
}

/// `style` gives the references of scenario 1, and a shape under it takes that fill.
fn style_answer<S>(name: &str, style: &S)
where
    S: StyleReferences,
{
    assert_eq!(
        style.fill_reference(),
        Some(&accent_fill_reference(2)),
        "{name}"
    );
    assert_eq!(
        style.line_reference(),
        Some(&accent_line_reference(2)),
        "{name}"
    );
    assert_eq!(
        fill(
            &drawing::ShapeProperties::default(),
            Some(style),
            formats_of(&theme_colors(), &scheme()),
        ),
        Fill::Solid(Some(rgba(0x44, 0x72, 0xC4))),
        "{name}",
    );
}

/// An `a:fillRef` of `idx` holding `accent1`.
fn accent_fill_reference(idx: u32) -> FillReference {
    fill_reference(idx, Some(scheme_color(StSchemeColorValMember::Accent1)))
}

/// An `a:lnRef` of `idx` holding `accent1`.
fn accent_line_reference(idx: u32) -> LineReference {
    line_reference(idx, Some(scheme_color(StSchemeColorValMember::Accent1)))
}

/// The opaque colour of `red`, `green` and `blue`.
const fn rgba(red: u8, green: u8, blue: u8) -> Rgba {
    Rgba::new(red, green, blue, 100_000)
}

/// An `a:srgbClr` of six hexadecimal digits.
fn hex(digits: &str) -> ColorContent {
    let mut color = RGBColorModelHexVariant::default();
    color.val = Some(HexadecimalColorValue::from(digits.to_owned()));
    ColorContent::from(color)
}

/// An `a:schemeClr` of `name`.
fn scheme_color(name: StSchemeColorValMember) -> ColorContent {
    let mut color = SchemeColor::default();
    color.val = Some(StSchemeColorVal::from(name));
    ColorContent::from(color)
}

fn placeholder() -> ColorContent {
    scheme_color(StSchemeColorValMember::PhClr)
}

fn solid(content: ColorContent) -> SolidFill {
    let mut solid = SolidFill::default();
    solid.content = Some(Box::new(content));
    solid
}

fn no_fill() -> FillPropertiesContent {
    FillPropertiesContent::from(NoFill::default())
}

/// An `a:solidFill` of `accent2`.
fn accent_solid_fill() -> FillPropertiesContent {
    FillPropertiesContent::from(solid(scheme_color(StSchemeColorValMember::Accent2)))
}

/// An `a:gs` at `position` of `content`.
fn stop(position: &str, content: ColorContent) -> GradientStops {
    let mut stop = GradientStops::default();
    stop.pos = Some(PositiveFixedPercentage::from(position.to_owned()));
    *stop.content = content;
    stop
}

/// An `a:gradFill` of black at 0 and `phClr` at 100%.
fn gradient() -> GradientFill {
    let mut list = GradientStopList::default();
    list.gradient_stops = vec![stop("0", hex("000000")), stop("100000", placeholder())];
    let mut gradient = GradientFill::default();
    gradient.gradient_stop_list = Some(Box::new(list));
    gradient
}

/// `ang` for `count` degrees.
fn degrees(count: i64) -> String {
    (count * 60_000).to_string()
}

/// An `a:gradFill` whose `a:lin` states `ang` and `scaled` as given.
fn linear(ang: Option<String>, scaled: Option<&str>) -> GradientFill {
    let mut linear = LinearGradientFill::default();
    linear.ang = ang.map(PositiveFixedAngle::from);
    linear.scaled = scaled.map(Box::from);
    let mut gradient = GradientFill::default();
    gradient.content = Some(Box::new(GradientFillContent::from(linear)));
    gradient
}

/// The colours of a theme whose `accent1` is 4472C4 and `accent2` ED7D31.
fn theme_colors() -> ThemeColors {
    let mut colors = ColorScheme::default();
    *colors.accent_1.content = hex("4472C4");
    *colors.accent_2.content = hex("ED7D31");
    ThemeColors::new(Some(&colors), SchemeMap::default())
}

/// An `a:ln` of `width` with a solid fill of `phClr`, a flat cap and a solid dash.
fn style_outline(width: &str) -> Outline {
    let mut outline = width_outline(width);
    outline.line_fill_content = Some(Box::new(LineFillContent::from(solid(placeholder()))));
    outline.cap = Some(EndLineCap::from(EndLineCapMember::Flat));
    outline.line_dash_content = Some(Box::new(solid_dash()));
    outline
}

fn solid_dash() -> LineDashContent {
    let mut dash = PresetDash::default();
    dash.val = Some(PresetLineDashValue::from(PresetLineDashValueMember::Solid));
    LineDashContent::from(dash)
}

/// An `a:ln` stating `w` and nothing more.
fn width_outline(width: &str) -> Outline {
    let mut outline = Outline::default();
    outline.w = Some(LineWidth::from(width.to_owned()));
    outline
}

/// A theme's `a:fmtScheme`: three fill styles, the second a solid `phClr` and the third the
/// gradient; one background fill style of 70AD47; three line styles of 6350, 12700 and 19050.
fn scheme() -> FormatScheme {
    let mut scheme = FormatScheme::default();
    scheme.fill_style_list.content = vec![
        FillPropertiesContent::from(solid(hex("111111"))),
        FillPropertiesContent::from(solid(placeholder())),
        FillPropertiesContent::from(gradient()),
    ];
    scheme.background_fill_style_list.content =
        vec![FillPropertiesContent::from(solid(hex("70AD47")))];
    scheme.line_style_list.outline = vec![
        style_outline("6350"),
        style_outline("12700"),
        style_outline("19050"),
    ];
    scheme
}

const fn formats_of<'theme>(
    colors: &'theme ThemeColors,
    scheme: &'theme FormatScheme,
) -> Formats<'theme> {
    Formats::new(colors, Some(scheme))
}

fn fill_reference(idx: u32, content: Option<ColorContent>) -> FillReference {
    let mut reference = FillReference::default();
    reference.idx = Some(StyleMatrixColumnIndex::from(idx.to_string()));
    reference.content = content.map(Box::new);
    reference
}

fn line_reference(idx: u32, content: Option<ColorContent>) -> LineReference {
    let mut reference = LineReference::default();
    reference.idx = Some(StyleMatrixColumnIndex::from(idx.to_string()));
    reference.content = content.map(Box::new);
    reference
}

/// An `a:style` whose `a:fillRef` and `a:lnRef` name `fill_idx` and `line_idx`, each holding
/// `accent1`.
fn shape_style(fill_idx: u32, line_idx: u32) -> drawing::ShapeStyle {
    let mut style = drawing::ShapeStyle::default();
    *style.fill_reference = accent_fill_reference(fill_idx);
    *style.line_reference = accent_line_reference(line_idx);
    style
}

fn properties_with_fill(content: FillPropertiesContent) -> drawing::ShapeProperties {
    let mut properties = drawing::ShapeProperties::default();
    properties.fill_properties_content = Some(Box::new(content));
    properties
}

/// The fill of a `p:grpSpPr` stating `content`, in the theme of [`scheme`].
fn group_fill_of(content: Option<FillPropertiesContent>) -> Fill {
    let mut group = presentation::GroupShapeProperties::default();
    group.fill_properties_content = content.map(Box::new);
    group_fill(&group, formats_of(&theme_colors(), &scheme()))
}

fn properties_with_line(outline: Outline) -> drawing::ShapeProperties {
    let mut properties = drawing::ShapeProperties::default();
    properties.outline = Some(Box::new(outline));
    properties
}

/// The fill of `properties` under `style` in the theme of [`scheme`].
fn themed_fill(properties: &drawing::ShapeProperties, style: Option<&drawing::ShapeStyle>) -> Fill {
    fill(properties, style, formats_of(&theme_colors(), &scheme()))
}

/// The line of `properties` under `style` in the theme of [`scheme`].
fn themed_line(
    properties: &drawing::ShapeProperties,
    style: Option<&drawing::ShapeStyle>,
) -> Option<Line> {
    line(properties, style, formats_of(&theme_colors(), &scheme()))
}

/// The line `properties` states for `edge`, in the colours of [`theme_colors`].
fn edge_line(properties: &TableCellProperties, edge: CellEdge) -> Option<Line> {
    cell_line(properties, edge, Formats::new(&theme_colors(), None))
}

/// The fill of a cell's `a:lnB` whose fill is `content`.
fn bottom_fill(content: LineFillContent) -> Fill {
    let mut bottom = BottomBorderLineProperties::default();
    bottom.line_fill_content = Some(Box::new(content));
    let mut cell = TableCellProperties::default();
    cell.bottom_border_line_properties = Some(Box::new(bottom));
    edge_line(&cell, CellEdge::Bottom).unwrap().fill
}

/// The stops of an `a:prstDash` whose `val` is `val`.
fn preset_stops_of(val: Option<PresetLineDashValue>) -> Vec<DashStop> {
    let mut preset = PresetDash::default();
    preset.val = val;
    dash_stops(&LineDashContent::from(preset))
}

/// The stops of an `a:prstDash` of `member`.
fn preset(member: PresetLineDashValueMember) -> Vec<DashStop> {
    preset_stops_of(Some(PresetLineDashValue::from(member)))
}

/// An `a:ds` of `d` and `sp`, each absent when `None`.
fn custom_stop(d: Option<&str>, sp: Option<&str>) -> drawing::DashStop {
    let length = |text: &str| PositivePercentageValueWithSign::from(text.to_owned());
    let mut stop = drawing::DashStop::default();
    stop.d = d.map(length);
    stop.sp = sp.map(length);
    stop
}

/// The stops of an `a:custDash` of `stops`.
fn custom(stops: Vec<drawing::DashStop>) -> Vec<DashStop> {
    let mut dash = CustomDash::default();
    dash.stop = stops;
    dash_stops(&LineDashContent::from(dash))
}

#[test]
fn a_fill_reference_takes_the_themes_fill_style_in_the_references_colour() {
    let style = shape_style(2, 2);
    assert_eq!(
        themed_fill(&drawing::ShapeProperties::default(), Some(&style)),
        Fill::Solid(Some(rgba(0x44, 0x72, 0xC4))),
    );
}

#[test]
fn no_fill_on_the_shape_wins_over_the_style() {
    let style = shape_style(2, 2);
    assert_eq!(
        themed_fill(&properties_with_fill(no_fill()), Some(&style)),
        Fill::None
    );
}

#[test]
fn the_shapes_own_colour_wins_over_the_style() {
    let style = shape_style(2, 2);
    let properties = properties_with_fill(FillPropertiesContent::from(solid(hex("FF0000"))));
    assert_eq!(
        themed_fill(&properties, Some(&style)),
        Fill::Solid(Some(rgba(0xFF, 0, 0))),
    );
}

#[test]
fn the_shapes_own_placeholder_has_no_colour() {
    let style = shape_style(2, 2);
    let properties = properties_with_fill(FillPropertiesContent::from(solid(placeholder())));
    assert_eq!(themed_fill(&properties, Some(&style)), Fill::Solid(None));
    let empty = properties_with_fill(FillPropertiesContent::from(SolidFill::default()));
    assert_eq!(themed_fill(&empty, Some(&style)), Fill::Solid(None));
}

#[test]
fn the_references_0_1000_and_1001() {
    let properties = drawing::ShapeProperties::default();
    assert_eq!(
        themed_fill(&properties, Some(&shape_style(0, 0))),
        Fill::None
    );
    assert_eq!(
        themed_fill(&properties, Some(&shape_style(1000, 0))),
        Fill::None
    );
    assert_eq!(
        themed_fill(&properties, Some(&shape_style(1001, 0))),
        Fill::Solid(Some(rgba(0x70, 0xAD, 0x47))),
    );
    assert_eq!(
        themed_fill(&properties, Some(&shape_style(1002, 0))),
        Fill::None
    );
}

#[test]
fn the_first_background_fill_style_takes_the_references_colour() {
    let mut scheme = scheme();
    scheme.background_fill_style_list.content =
        vec![FillPropertiesContent::from(solid(placeholder()))];
    let style = shape_style(1001, 0);
    assert_eq!(
        fill(
            &drawing::ShapeProperties::default(),
            Some(&style),
            formats_of(&theme_colors(), &scheme),
        ),
        Fill::Solid(Some(rgba(0x44, 0x72, 0xC4))),
    );
}

#[test]
fn an_index_past_the_list_no_theme_and_no_style_are_no_fill() {
    let properties = drawing::ShapeProperties::default();
    assert_eq!(
        themed_fill(&properties, Some(&shape_style(9, 0))),
        Fill::None
    );
    let colors = theme_colors();
    assert_eq!(
        fill(
            &properties,
            Some(&shape_style(2, 0)),
            Formats::new(&colors, None)
        ),
        Fill::None,
    );
    assert_eq!(themed_fill(&properties, None), Fill::None);
}

#[test]
fn a_reference_with_no_index_is_no_fill() {
    let mut style = shape_style(2, 2);
    style.fill_reference.idx = None;
    assert_eq!(
        themed_fill(&drawing::ShapeProperties::default(), Some(&style)),
        Fill::None
    );
}

#[test]
fn a_gradient_gives_its_stops_in_the_references_colour() {
    let style = shape_style(3, 0);
    assert_eq!(
        themed_fill(&drawing::ShapeProperties::default(), Some(&style)),
        Fill::Gradient {
            fill: gradient(),
            stops: vec![
                GradientStop::new(Some(rgba(0, 0, 0)), Some(0)),
                GradientStop::new(Some(rgba(0x44, 0x72, 0xC4)), Some(100_000)),
            ],
        },
    );
}

#[test]
fn a_stops_position_in_either_class() {
    let mut list = GradientStopList::default();
    list.gradient_stops = vec![
        stop("50%", hex("000000")),
        stop("12.5%", hex("000000")),
        stop("fifty", hex("000000")),
    ];
    let mut gradient = GradientFill::default();
    gradient.gradient_stop_list = Some(Box::new(list));
    let properties = properties_with_fill(FillPropertiesContent::from(gradient.clone()));
    let black = Some(rgba(0, 0, 0));
    assert_eq!(
        themed_fill(&properties, None),
        Fill::Gradient {
            fill: gradient,
            stops: vec![
                GradientStop::new(black, Some(50_000)),
                GradientStop::new(black, Some(12_500)),
                GradientStop::new(black, None),
            ],
        },
    );
}

#[test]
fn a_pattern_a_picture_and_a_group_fill() {
    let mut foreground = ForegroundColor::default();
    *foreground.content = hex("FF0000");
    let mut background = BackgroundColor::default();
    *background.content = scheme_color(StSchemeColorValMember::Accent2);
    let mut pattern = PatternFill::default();
    pattern.foreground_color = Some(Box::new(foreground));
    pattern.background_color = Some(Box::new(background));
    assert_eq!(
        themed_fill(
            &properties_with_fill(FillPropertiesContent::from(pattern.clone())),
            None,
        ),
        Fill::Pattern {
            background: Some(rgba(0xED, 0x7D, 0x31)),
            fill: pattern,
            foreground: Some(rgba(0xFF, 0, 0)),
        },
    );
    assert_eq!(
        themed_fill(
            &properties_with_fill(FillPropertiesContent::from(PictureFill::default())),
            None,
        ),
        Fill::Picture(PictureFill::default()),
    );
    assert_eq!(
        themed_fill(
            &properties_with_fill(FillPropertiesContent::from(GroupFill::default())),
            None,
        ),
        Fill::Group,
    );
}

#[test]
fn a_line_from_the_style() {
    let style = shape_style(0, 2);
    let line = themed_line(&drawing::ShapeProperties::default(), Some(&style)).unwrap();
    assert_eq!(line.width, 12_700);
    assert_eq!(line.fill, Fill::Solid(Some(rgba(0x44, 0x72, 0xC4))));
    assert_eq!(line.cap, EndLineCap::from(EndLineCapMember::Flat));
    assert_eq!(line.dash, Some(solid_dash()));
}

#[test]
fn the_shapes_line_over_the_styles_one_thing_at_a_time() {
    let style = shape_style(0, 2);
    let properties = properties_with_line(width_outline("25400"));
    let line = themed_line(&properties, Some(&style)).unwrap();
    assert_eq!(line.width, 25_400);
    assert_eq!(line.fill, Fill::Solid(Some(rgba(0x44, 0x72, 0xC4))));
    assert_eq!(line.cap, EndLineCap::from(EndLineCapMember::Flat));
    assert_eq!(line.dash, Some(solid_dash()));
}

#[test]
fn the_shapes_own_line_colour_has_no_placeholder() {
    let style = shape_style(0, 2);
    let mut outline = Outline::default();
    outline.line_fill_content = Some(Box::new(LineFillContent::from(solid(placeholder()))));
    let line = themed_line(&properties_with_line(outline), Some(&style)).unwrap();
    assert_eq!(line.fill, Fill::Solid(None));
}

#[test]
fn nothing_stated_is_the_standards_defaults() {
    let properties = properties_with_line(Outline::default());
    assert_eq!(
        themed_line(&properties, None),
        Some(Line {
            alignment: None,
            cap: EndLineCap::from(EndLineCapMember::Sq),
            compound: CompoundLineType::from(CompoundLineTypeMember::Sng),
            dash: None,
            fill: Fill::None,
            head_end: None,
            join: None,
            tail_end: None,
            width: 0,
        }),
    );
}

#[test]
fn a_width_that_is_no_value_falls_to_the_style() {
    let style = shape_style(0, 2);
    let properties = properties_with_line(width_outline("wide"));
    assert_eq!(
        themed_line(&properties, Some(&style)).unwrap().width,
        12_700
    );
    assert_eq!(themed_line(&properties, None).unwrap().width, 0);
}

#[test]
fn the_alignment_and_the_compound_as_stated() {
    let mut outline = Outline::default();
    outline.algn = Some(AlignmentType::from(AlignmentTypeMember::In));
    outline.cmpd = Some(CompoundLineType::from(CompoundLineTypeMember::Dbl));
    let line = themed_line(&properties_with_line(outline), None).unwrap();
    assert_eq!(
        line.alignment,
        Some(AlignmentType::from(AlignmentTypeMember::In))
    );
    assert_eq!(
        line.compound,
        CompoundLineType::from(CompoundLineTypeMember::Dbl)
    );
}

#[test]
fn a_join_as_stated() {
    let mut limited = MiterLineJoin::default();
    limited.lim = Some(PositivePercentageValueWithSign::from("800000".to_owned()));
    let joins = [
        LineJoinContent::from(limited),
        LineJoinContent::from(MiterLineJoin::default()),
        LineJoinContent::from(LineJoinBevel::default()),
    ];
    for join in joins {
        let mut outline = Outline::default();
        outline.line_join_content = Some(Box::new(join.clone()));
        let line = themed_line(&properties_with_line(outline), None).unwrap();
        assert_eq!(line.join, Some(join));
    }
}

#[test]
fn no_line_at_all() {
    let properties = drawing::ShapeProperties::default();
    assert_eq!(themed_line(&properties, Some(&shape_style(2, 0))), None);
    assert_eq!(themed_line(&properties, Some(&shape_style(2, 9))), None);
    assert_eq!(themed_line(&properties, None), None);
}

#[test]
fn a_lines_no_fill_wins_over_the_styles_fill() {
    let style = shape_style(0, 2);
    let mut outline = Outline::default();
    outline.line_fill_content = Some(Box::new(LineFillContent::from(NoFill::default())));
    let line = themed_line(&properties_with_line(outline), Some(&style)).unwrap();
    assert_eq!(line.fill, Fill::None);
}

#[test]
fn every_shape_properties_type_gives_the_same_answer() {
    check_properties!(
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
}

#[test]
fn every_style_type_gives_the_same_answer() {
    check_styles!(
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
}

#[test]
fn a_groups_solid_fill_in_its_own_colour_or_the_themes() {
    let red = FillPropertiesContent::from(solid(hex("FF0000")));
    assert_eq!(
        group_fill_of(Some(red)),
        Fill::Solid(Some(rgba(0xFF, 0, 0)))
    );
    assert_eq!(
        group_fill_of(Some(accent_solid_fill())),
        Fill::Solid(Some(rgba(0xED, 0x7D, 0x31))),
    );
}

#[test]
fn a_groups_placeholder_has_no_colour() {
    let placeholder_fill = FillPropertiesContent::from(solid(placeholder()));
    assert_eq!(group_fill_of(Some(placeholder_fill)), Fill::Solid(None));
}

#[test]
fn a_groups_gradient_gives_its_two_stops_and_their_colours() {
    let mut list = GradientStopList::default();
    list.gradient_stops = vec![
        stop("0", hex("FF0000")),
        stop("100000", scheme_color(StSchemeColorValMember::Accent2)),
    ];
    let mut gradient = GradientFill::default();
    gradient.gradient_stop_list = Some(Box::new(list));
    assert_eq!(
        group_fill_of(Some(FillPropertiesContent::from(gradient.clone()))),
        Fill::Gradient {
            fill: gradient,
            stops: vec![
                GradientStop::new(Some(rgba(0xFF, 0, 0)), Some(0)),
                GradientStop::new(Some(rgba(0xED, 0x7D, 0x31)), Some(100_000)),
            ],
        },
    );
}

#[test]
fn a_groups_pattern_and_picture() {
    let mut foreground = ForegroundColor::default();
    *foreground.content = hex("FF0000");
    let mut background = BackgroundColor::default();
    *background.content = scheme_color(StSchemeColorValMember::Accent2);
    let mut pattern = PatternFill::default();
    pattern.foreground_color = Some(Box::new(foreground));
    pattern.background_color = Some(Box::new(background));
    assert_eq!(
        group_fill_of(Some(FillPropertiesContent::from(pattern.clone()))),
        Fill::Pattern {
            background: Some(rgba(0xED, 0x7D, 0x31)),
            fill: pattern,
            foreground: Some(rgba(0xFF, 0, 0)),
        },
    );
    let picture = FillPropertiesContent::from(PictureFill::default());
    assert_eq!(
        group_fill_of(Some(picture)),
        Fill::Picture(PictureFill::default())
    );
}

#[test]
fn a_group_with_no_fill_or_none_stated_is_no_fill() {
    assert_eq!(group_fill_of(Some(no_fill())), Fill::None);
    assert_eq!(group_fill_of(None), Fill::None);
}

#[test]
fn a_group_that_takes_its_own_groups_fill() {
    let group = FillPropertiesContent::from(GroupFill::default());
    assert_eq!(group_fill_of(Some(group)), Fill::Group);
}

#[test]
fn every_group_properties_type_gives_the_same_answer() {
    check_groups!(
        chart_drawing::GroupShapeProperties,
        drawing::VisualGroupShapeProperties,
        office_drawing_2008_diagram::GrpSpPr,
        office_drawing_2013_main_command::GrpSpPrGroupShapeProperties,
        office_word_2010_wordprocessing_group::GrpSpPr,
        presentation::GroupShapeProperties,
        spreadsheet_drawing::GroupShapeProperties,
        wordprocessing_drawing::GroupShapeProperties,
    );
}

#[test]
fn each_cell_edge_reads_its_own_line() {
    let mut cell = TableCellProperties::default();
    cell.bottom_border_line_properties = width_line!(BottomBorderLineProperties, "12700");
    cell.bottom_left_to_top_right_border_line_properties =
        width_line!(BottomLeftToTopRightBorderLineProperties, "25400");
    cell.left_border_line_properties = width_line!(LeftBorderLineProperties, "38100");
    cell.right_border_line_properties = width_line!(RightBorderLineProperties, "50800");
    cell.top_border_line_properties = width_line!(TopBorderLineProperties, "63500");
    cell.top_left_to_bottom_right_border_line_properties =
        width_line!(TopLeftToBottomRightBorderLineProperties, "76200");
    let widths = EDGES.map(|edge| edge_line(&cell, edge).unwrap().width);
    assert_eq!(widths, [12_700, 25_400, 38_100, 50_800, 63_500, 76_200]);
}

#[test]
fn an_edge_the_cell_does_not_state_has_no_line() {
    let empty = TableCellProperties::default();
    for edge in EDGES {
        assert_eq!(edge_line(&empty, edge), None, "{edge:?}");
    }
    let mut left_only = TableCellProperties::default();
    left_only.left_border_line_properties = width_line!(LeftBorderLineProperties, "12700");
    assert_eq!(edge_line(&left_only, CellEdge::Right), None);
}

#[test]
fn a_cell_line_that_states_nothing_is_the_standards_defaults() {
    let mut cell = TableCellProperties::default();
    cell.top_border_line_properties = Some(Box::new(TopBorderLineProperties::default()));
    assert_eq!(
        edge_line(&cell, CellEdge::Top),
        Some(Line {
            alignment: None,
            cap: EndLineCap::from(EndLineCapMember::Sq),
            compound: CompoundLineType::from(CompoundLineTypeMember::Sng),
            dash: None,
            fill: Fill::None,
            head_end: None,
            join: None,
            tail_end: None,
            width: 0,
        }),
    );
}

#[test]
fn a_cell_lines_fill_has_no_placeholder() {
    let accent = scheme_color(StSchemeColorValMember::Accent1);
    assert_eq!(
        bottom_fill(LineFillContent::from(solid(accent))),
        Fill::Solid(Some(rgba(0x44, 0x72, 0xC4))),
    );
    assert_eq!(
        bottom_fill(LineFillContent::from(solid(placeholder()))),
        Fill::Solid(None),
    );
    assert_eq!(
        bottom_fill(LineFillContent::from(NoFill::default())),
        Fill::None
    );
}

#[test]
fn a_cell_line_as_stated() {
    let mut head_end = LineHeadEndStyle::default();
    head_end.r#type = Some(LineEndType::from(LineEndTypeMember::Triangle));
    let mut tail_end = TailLineEndStyle::default();
    tail_end.r#type = Some(LineEndType::from(LineEndTypeMember::Arrow));
    let bevel = LineJoinContent::from(LineJoinBevel::default());
    let mut diagonal = TopLeftToBottomRightBorderLineProperties::default();
    diagonal.algn = Some(AlignmentType::from(AlignmentTypeMember::In));
    diagonal.cap = Some(EndLineCap::from(EndLineCapMember::Flat));
    diagonal.cmpd = Some(CompoundLineType::from(CompoundLineTypeMember::Dbl));
    diagonal.line_dash_content = Some(Box::new(solid_dash()));
    diagonal.line_head_end_style = Some(Box::new(head_end.clone()));
    diagonal.line_join_content = Some(Box::new(bevel.clone()));
    diagonal.tail_line_end_style = Some(Box::new(tail_end.clone()));
    let mut cell = TableCellProperties::default();
    cell.top_left_to_bottom_right_border_line_properties = Some(Box::new(diagonal));
    let line = edge_line(&cell, CellEdge::TopLeftToBottomRight).unwrap();
    assert_eq!(
        line.alignment,
        Some(AlignmentType::from(AlignmentTypeMember::In))
    );
    assert_eq!(line.cap, EndLineCap::from(EndLineCapMember::Flat));
    assert_eq!(
        line.compound,
        CompoundLineType::from(CompoundLineTypeMember::Dbl)
    );
    assert_eq!(line.dash, Some(solid_dash()));
    assert_eq!(line.head_end, Some(head_end));
    assert_eq!(line.join, Some(bevel));
    assert_eq!(line.tail_end, Some(tail_end));
}

#[test]
fn a_cell_lines_width_that_is_no_value_is_0() {
    let mut cell = TableCellProperties::default();
    cell.right_border_line_properties = width_line!(RightBorderLineProperties, "wide");
    assert_eq!(edge_line(&cell, CellEdge::Right).unwrap().width, 0);
}

#[test]
fn a_dash_is_four_widths_and_a_gap_of_three() {
    // 1111000
    assert_eq!(
        preset(PresetLineDashValueMember::Dash),
        [DashStop::new(400_000, 300_000)]
    );
}

#[test]
fn a_dash_dot_is_a_dash_then_a_dot() {
    // 11110001000
    assert_eq!(
        preset(PresetLineDashValueMember::DashDot),
        [
            DashStop::new(400_000, 300_000),
            DashStop::new(100_000, 300_000)
        ]
    );
}

#[test]
fn a_dot_is_one_width_and_a_gap_of_three() {
    // 1000
    assert_eq!(
        preset(PresetLineDashValueMember::Dot),
        [DashStop::new(100_000, 300_000)]
    );
}

#[test]
fn a_large_dash_is_eight_widths_and_a_gap_of_three() {
    // 11111111000
    assert_eq!(
        preset(PresetLineDashValueMember::LgDash),
        [DashStop::new(800_000, 300_000)]
    );
}

#[test]
fn a_large_dash_dot_is_a_large_dash_then_a_dot() {
    // 111111110001000
    assert_eq!(
        preset(PresetLineDashValueMember::LgDashDot),
        [
            DashStop::new(800_000, 300_000),
            DashStop::new(100_000, 300_000)
        ]
    );
}

#[test]
fn a_large_dash_dot_dot_is_a_large_dash_then_two_dots() {
    // 1111111100010001000
    assert_eq!(
        preset(PresetLineDashValueMember::LgDashDotDot),
        [
            DashStop::new(800_000, 300_000),
            DashStop::new(100_000, 300_000),
            DashStop::new(100_000, 300_000)
        ]
    );
}

#[test]
fn a_solid_line_has_no_stop() {
    // 1
    assert_eq!(preset(PresetLineDashValueMember::Solid), []);
}

#[test]
fn a_system_dash_is_three_widths_and_a_gap_of_one() {
    // 1110
    assert_eq!(
        preset(PresetLineDashValueMember::SysDash),
        [DashStop::new(300_000, 100_000)]
    );
}

#[test]
fn a_system_dash_dot_is_a_system_dash_then_a_dot() {
    // 111010
    assert_eq!(
        preset(PresetLineDashValueMember::SysDashDot),
        [
            DashStop::new(300_000, 100_000),
            DashStop::new(100_000, 100_000)
        ]
    );
}

#[test]
fn a_system_dash_dot_dot_is_a_system_dash_then_two_dots() {
    // 11101010
    assert_eq!(
        preset(PresetLineDashValueMember::SysDashDotDot),
        [
            DashStop::new(300_000, 100_000),
            DashStop::new(100_000, 100_000),
            DashStop::new(100_000, 100_000)
        ]
    );
}

#[test]
fn a_system_dot_is_one_width_and_a_gap_of_one() {
    // 10
    assert_eq!(
        preset(PresetLineDashValueMember::SysDot),
        [DashStop::new(100_000, 100_000)]
    );
}

#[test]
fn a_preset_dash_with_no_value_or_no_member_has_no_stop() {
    assert_eq!(preset_stops_of(None), []);
    assert_eq!(
        preset_stops_of(Some(PresetLineDashValue::from("dotted".to_owned()))),
        []
    );
}

#[test]
fn a_custom_dash_gives_its_stops_in_order() {
    assert_eq!(
        custom(vec![
            custom_stop(Some("300000"), Some("100000")),
            custom_stop(Some("100000"), Some("100000")),
        ]),
        [
            DashStop::new(300_000, 100_000),
            DashStop::new(100_000, 100_000)
        ]
    );
}

#[test]
fn a_custom_stop_with_no_gap_or_a_length_that_is_no_value_is_left_out() {
    assert_eq!(
        custom(vec![
            custom_stop(Some("300000"), None),
            custom_stop(None, Some("100000")),
            custom_stop(Some("long"), Some("100000")),
            custom_stop(Some("200000"), Some("100000")),
        ]),
        [DashStop::new(200_000, 100_000)]
    );
}

#[test]
fn a_custom_dash_in_the_strict_class_and_past_the_largest_length() {
    assert_eq!(
        custom(vec![
            custom_stop(Some("300%"), Some("12.5%")),
            custom_stop(Some("5000000%"), Some("0")),
        ]),
        [DashStop::new(300_000, 12_500), DashStop::new(u32::MAX, 0)]
    );
}

#[test]
fn a_dash_node_the_schemas_do_not_declare_has_no_stop() {
    let other = LineDashContent::Other(Box::new(Node::Comment("a dash".to_owned())));
    assert_eq!(dash_stops(&other), []);
}

#[test]
fn a_linear_gradient_with_no_angle_changes_to_the_right() {
    for ang in [None, Some("ninety".to_owned())] {
        let gradient = linear(ang, None);
        assert_eq!(linear_direction(&gradient, 200, 100), Some((ONE, 0)));
        assert_eq!(linear_direction(&gradient, 0, 0), Some((ONE, 0)));
    }
}

#[test]
fn ninety_degrees_changes_downward() {
    let gradient = linear(Some(degrees(90)), None);
    assert_eq!(linear_direction(&gradient, 200, 100), Some((0, ONE)));
}

#[test]
fn forty_five_degrees_not_scaled_is_the_same_both_ways() {
    let gradient = linear(Some(degrees(45)), None);
    let (across, down) = linear_direction(&gradient, 200, 100).unwrap();
    assert!((across - down).abs() <= 1 << 6_u32, "{across} {down}");
    assert!(across > 0 && down > 0);
}

#[test]
fn forty_five_degrees_scaled_follows_the_region() {
    let (cosine, sine) = linear_direction(&linear(Some(degrees(45)), None), 200, 100).unwrap();
    let gradient = linear(Some(degrees(45)), Some("1"));
    let (across, down) = linear_direction(&gradient, 200, 100).unwrap();
    assert_eq!((across, down), (200 * cosine, 100 * sine));
    assert!(
        (across - 2 * down).abs() <= 400 * (1 << 6_u32),
        "{across} {down}"
    );
    assert!(across > 0 && down > 0);
}

#[test]
fn scaled_is_the_standards_boolean() {
    let region = |scaled| linear_direction(&linear(Some(degrees(30)), scaled), 200, 100);
    let (cosine, sine) = region(None).unwrap();
    for spelling in ["1", "true"] {
        assert_eq!(
            region(Some(spelling)),
            Some((200 * cosine, 100 * sine)),
            "{spelling}"
        );
    }
    for spelling in ["0", "false", "on", "yes", "True", " 1", ""] {
        assert_eq!(region(Some(spelling)), Some((cosine, sine)), "{spelling}");
    }
}

#[test]
fn a_gradient_with_no_lin_has_no_direction() {
    let mut path = GradientFill::default();
    path.content = Some(Box::new(GradientFillContent::from(PathGradient::default())));
    assert_eq!(linear_direction(&path, 200, 100), None);
    assert_eq!(linear_direction(&GradientFill::default(), 200, 100), None);
}

#[test]
fn a_scaled_direction_of_no_length_is_none() {
    let gradient = linear(Some(degrees(45)), Some("1"));
    assert_eq!(linear_direction(&gradient, 0, 0), None);
    let level = linear(None, Some("1"));
    assert_eq!(linear_direction(&level, 0, 100), None);
}

#[test]
fn the_stops_in_the_order_of_their_places() {
    let red = Some(rgba(0xFF, 0, 0));
    let green = Some(rgba(0, 0xFF, 0));
    let blue = Some(rgba(0, 0, 0xFF));
    let black = Some(rgba(0, 0, 0));
    let white = Some(rgba(0xFF, 0xFF, 0xFF));
    let stops = [
        GradientStop::new(red, Some(100_000)),
        GradientStop::new(green, Some(0)),
        GradientStop::new(blue, Some(50_000)),
        GradientStop::new(white, None),
        GradientStop::new(None, Some(25_000)),
        GradientStop::new(black, Some(50_000)),
    ];
    assert_eq!(
        ordered_stops(&stops),
        vec![
            GradientStop::new(green, Some(0)),
            GradientStop::new(blue, Some(50_000)),
            GradientStop::new(black, Some(50_000)),
            GradientStop::new(red, Some(100_000)),
        ],
    );
}

/// The cells of the preset pattern `member`.
fn cells_of(member: PresetPatternValueMember) -> [u8; 8] {
    pattern_cells(&PresetPatternValue::from(member)).unwrap()
}

/// `cells` with its rows and its columns swapped.
fn swapped(cells: [u8; 8]) -> [u8; 8] {
    let mut out = [0_u8; 8];
    for (column, swapped_row) in out.iter_mut().enumerate() {
        for (row, byte) in cells.iter().enumerate() {
            if byte & (0x80 >> column) != 0 {
                *swapped_row |= 0x80 >> row;
            }
        }
    }
    out
}

#[test]
fn every_preset_pattern_has_its_cells() {
    for member in EVERY_PATTERN {
        assert!(
            pattern_cells(&PresetPatternValue::from(member)).is_some(),
            "{member}"
        );
    }
}

#[test]
fn a_value_that_is_no_preset_pattern_has_no_cells() {
    assert_eq!(
        pattern_cells(&PresetPatternValue::from("hatched".to_owned())),
        None
    );
    assert_eq!(pattern_cells(&PresetPatternValue::default()), None);
}

#[test]
fn the_horizontal_pattern_is_its_top_row() {
    assert_eq!(
        pattern_cells(&PresetPatternValue::from(PresetPatternValueMember::Horz)),
        Some([0xFF, 0, 0, 0, 0, 0, 0, 0])
    );
}

#[test]
fn each_vertical_pattern_is_its_horizontal_one_with_rows_and_columns_swapped() {
    // narVert is left out: its illustration draws its lines one column right of narHorz's swapped.
    for (vertical, horizontal) in [
        (
            PresetPatternValueMember::Vert,
            PresetPatternValueMember::Horz,
        ),
        (
            PresetPatternValueMember::LtVert,
            PresetPatternValueMember::LtHorz,
        ),
        (
            PresetPatternValueMember::DkVert,
            PresetPatternValueMember::DkHorz,
        ),
    ] {
        assert_eq!(
            cells_of(vertical),
            swapped(cells_of(horizontal)),
            "{vertical}"
        );
    }
}

#[test]
fn each_upward_diagonal_is_its_downward_one_mirrored_left_to_right() {
    for (up, down) in [
        (
            PresetPatternValueMember::UpDiag,
            PresetPatternValueMember::DnDiag,
        ),
        (
            PresetPatternValueMember::LtUpDiag,
            PresetPatternValueMember::LtDnDiag,
        ),
        (
            PresetPatternValueMember::DkUpDiag,
            PresetPatternValueMember::DkDnDiag,
        ),
        (
            PresetPatternValueMember::WdUpDiag,
            PresetPatternValueMember::WdDnDiag,
        ),
    ] {
        assert_eq!(cells_of(up), cells_of(down).map(u8::reverse_bits), "{up}");
    }
}

#[test]
fn the_share_of_a_percent_pattern_never_falls_as_its_number_rises() {
    // The standard draws pct70 and pct75 alike, so a share does not always rise.
    let counts: Vec<u32> = EVERY_PATTERN[..12]
        .iter()
        .map(|&member| cells_of(member).iter().map(|row| row.count_ones()).sum())
        .collect();
    assert!(counts.is_sorted(), "{counts:?}");
    assert!(counts.first() < counts.last(), "{counts:?}");
}

#[test]
fn every_preset_pattern_has_a_foreground_cell_and_a_background_cell() {
    for member in EVERY_PATTERN {
        let cells = cells_of(member);
        assert_ne!(cells, [0; 8], "{member}");
        assert_ne!(cells, [0xFF; 8], "{member}");
    }
}
