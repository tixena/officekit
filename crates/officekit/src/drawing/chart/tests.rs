use super::{
    Chart, ExtendedSeries, Kind, Label, LabelKind, Labels, Layout, Number, NumberKind, Numbers,
    POINT_LIMIT, Series, SeriesNode, Source, Text, date_system, display_divisor, extended, groups,
    inverted_fill, parts, reference, regions, sheet_chart,
};
use crate::parts::drawings;
use crate::parts::kinds::SpreadsheetKind;
use crate::xlsx::Xlsx;
use crate::xlsx::number_format::{DateSystem, NumberFormat};
use crate::xlsx::sheets::{SheetEntry, SheetKind};
use officekit_markup::chart::{
    Area3DChart, AreaChartSeries, AreaCharts, AxisDataSourceContent, AxisID, Bar3DChart,
    BarChartSeries, BarCharts, BubbleChartSeries, BubbleCharts, BubbleSize,
    BuiltInDisplayUnitValue, BuiltInUnitMember, CategoryAxisDataCat, ChartExtensibility,
    ChartSpace, CustomDisplayUnit, Date1904, DisplayUnits, DisplayUnitsContent, DoughnutCharts,
    Extension, FormatCode, Index, Level, Line3DChart, LineChartSeries, LineCharts,
    MultiLevelStringCache, MultiLevelStringReference, NumberCache, NumberDataSourceContent,
    NumberLiteral, NumberReference, NumericPoint, NumericValue, Order, Pie3DChart, PieChartSeries,
    PieCharts, PieOfPieCharts, PlotAreaChartContent, PointCount, RadarChartSeries, RadarCharts,
    ScatterChartSeries, ScatterCharts, SeriesText, SeriesTextContent, StockCharts, StringCache,
    StringLiteral, StringPoint, StringReference, Surface3DChart, SurfaceChartSeries, SurfaceCharts,
    Values, XValues, YValues,
};
use officekit_markup::common_simple_types::HexadecimalColorValue;
use officekit_markup::drawing::{
    AnyElementContent, ColorContent, Coordinate, FillPropertiesContent, PositiveCoordinate,
    RGBColorModelHexVariant, SolidFill,
};
use officekit_markup::office_drawing_2007_8_2_chart::{InvertSolidFillFmt, SpPr};
use officekit_markup::office_drawing_2014_chartex::{
    self as chartex, DataContent, GeographyCacheContent, NumericDimensionContent,
    NumericDimensionType, NumericDimensionTypeMember, SeriesLayout, SeriesLayoutMember,
    StringDimensionContent, StringDimensionType, StringDimensionTypeMember, TextContent,
    TextDataContent,
};
use officekit_markup::spreadsheet::SheetVisibilityTypesMember;
use officekit_markup::spreadsheet_drawing::{ObjectContent, WorksheetDrawingContent};
use officekit_markup::{Read as _, Write, generic};
use officekit_xml::element::Node;
use officekit_xml::mc::MarkupCompatibility;
use officekit_xml::name::OfficeVersion;
use officekit_xml::packaging::package::{OpenOptions, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelationshipType, Target};
use officekit_xml::parse::parse;

/// A node of type `$node`, a `CT_UnsignedInt` or a `CT_Boolean`, whose `val` is `$val`.
macro_rules! with_val {
    ($node:ty, $val:expr) => {{
        let mut node = <$node>::default();
        node.val = Some($val.into());
        node
    }};
}

/// A series of type `$series` with `c:idx` and `c:order` 0.
macro_rules! first_series {
    ($series:ty) => {{
        let mut series = <$series>::default();
        *series.index = with_val!(Index, "0");
        *series.order = with_val!(Order, "0");
        series
    }};
}

/// The chart element `$variant`, a `$chart` whose list `$field` holds one `$series`.
macro_rules! element {
    ($variant:ident, $chart:ty, $field:ident, $series:ty) => {{
        let mut chart = <$chart>::default();
        chart.$field.push(first_series!($series));
        PlotAreaChartContent::$variant(Box::new(chart))
    }};
}

const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const C: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const CS: &str = "http://schemas.microsoft.com/office/drawing/2012/chartStyle";
const CX: &str = "http://schemas.microsoft.com/office/drawing/2014/chartex";
const CX1: &str = "http://schemas.microsoft.com/office/drawing/2015/9/8/chartex";
const CX3: &str = "http://schemas.microsoft.com/office/drawing/2016/5/9/chartex";
const CX4: &str = "http://schemas.microsoft.com/office/drawing/2016/5/10/chartex";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const S: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const XDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const SALES: &str = "Sheet1!$B$2:$B$4";
const CATEGORIES: &str = "Sheet1!$A$2:$A$4";
const AMOUNTS: &str = "Sheet1!$B$2:$B$4";
/// The worked example of the point compression algorithm, four points near the Grand Canyon.
const CANYON: &str = "vx1vilihnM6hR7mEl2Q";
/// (40°, 0°), (40°, 10°), (50°, 10°) and (40°, 0°), as the algorithm writes them.
const SQUARE: &str = "g4my1qqjdgy4y10m6Bg25v30m6Bg492uy6oH";

fn name(text: &str) -> PartName {
    PartName::new(text).unwrap()
}

fn set(package: &mut Package, text: &str, xml: &str) -> PartName {
    let part = name(text);
    package
        .set_part_bytes(&part, "application/xml", xml.as_bytes())
        .unwrap();
    part
}

fn relate(package: &mut Package, source: &PartName, id: &str, target: &PartName, kind: &str) {
    package
        .add_relationship(Some(source), id, &Target::Part(target.clone()), kind)
        .unwrap();
}

fn standard(user_shapes: bool) -> String {
    let shapes = if user_shapes {
        "<c:userShapes r:id=\"rId1\"/>"
    } else {
        ""
    };
    format!(
        "<c:chartSpace xmlns:c=\"{C}\" xmlns:r=\"{R}\"><c:chart><c:plotArea><c:layout/></c:plotArea></c:chart>{shapes}</c:chartSpace>"
    )
}

/// A package whose `holder` part relates `rId2` to `/charts/chart1.xml`, a standard chart that
/// names `/charts/drawing1.xml` as its user shapes through `rId1`.
fn with_chart(holder_name: &str) -> (Package, PartName, PartName) {
    let mut package = Package::new();
    let holder = set(&mut package, holder_name, "<root/>");
    let chart = set(&mut package, "/charts/chart1.xml", &standard(true));
    relate(
        &mut package,
        &holder,
        "rId2",
        &chart,
        RelationshipType::CHART.transitional,
    );
    let shapes = set(
        &mut package,
        "/charts/drawing1.xml",
        &format!("<c:userShapes xmlns:c=\"{C}\"/>"),
    );
    relate(
        &mut package,
        &chart,
        "rId1",
        &shapes,
        RelationshipType::CHART_USER_SHAPES.transitional,
    );
    (package, holder, chart)
}

fn found(package: &Package, holder: &PartName, id: &str) -> super::ChartParts {
    parts(package, holder, id, OpenOptions::default())
        .unwrap()
        .unwrap()
}

#[test]
fn a_slide_names_its_chart_and_its_user_shapes() {
    let (package, slide, _) = with_chart("/ppt/slides/slide1.xml");
    let chart = found(&package, &slide, "rId2");
    assert_eq!(chart.name.to_string(), "/charts/chart1.xml");
    assert!(matches!(chart.space, Chart::Standard(_)));
    let (shapes_name, _) = chart.drawing.unwrap();
    assert_eq!(shapes_name.to_string(), "/charts/drawing1.xml");
    assert!(chart.theme.is_none() && chart.style.is_none() && chart.colours.is_none());
}

#[test]
fn a_document_part_names_its_chart() {
    let (package, document, _) = with_chart("/word/document.xml");
    let chart = found(&package, &document, "rId2");
    assert_eq!(chart.name.to_string(), "/charts/chart1.xml");
}

#[test]
fn a_sheets_drawing_part_names_its_chart() {
    let (package, drawing, _) = with_chart("/xl/drawings/drawing1.xml");
    let chart = found(&package, &drawing, "rId2");
    assert_eq!(chart.name.to_string(), "/charts/chart1.xml");
}

#[test]
fn a_theme_override_the_chart_part_relates_is_held() {
    let (mut package, holder, chart) = with_chart("/ppt/slides/slide1.xml");
    let theme = set(
        &mut package,
        "/charts/themeOverride1.xml",
        &format!("<a:themeOverride xmlns:a=\"{A}\"><a:themeElements/></a:themeOverride>"),
    );
    relate(
        &mut package,
        &chart,
        "rId5",
        &theme,
        RelationshipType::THEME_OVERRIDE.transitional,
    );
    let loaded = found(&package, &holder, "rId2");
    assert!(loaded.theme.is_some());
}

#[test]
fn the_style_and_the_colour_style_parts_are_held() {
    let (mut package, holder, chart) = with_chart("/ppt/slides/slide1.xml");
    let style = set(
        &mut package,
        "/charts/style1.xml",
        &format!("<cs:chartStyle xmlns:cs=\"{CS}\" id=\"201\"/>"),
    );
    relate(
        &mut package,
        &chart,
        "rId3",
        &style,
        RelationshipType::CHART_STYLE.transitional,
    );
    let colours = set(
        &mut package,
        "/charts/colors1.xml",
        &format!("<cs:colorStyle xmlns:cs=\"{CS}\" meth=\"cycle\" id=\"10\"/>"),
    );
    relate(
        &mut package,
        &chart,
        "rId4",
        &colours,
        RelationshipType::CHART_COLOR_STYLE.transitional,
    );
    let loaded = found(&package, &holder, "rId2");
    assert!(loaded.style.is_some() && loaded.colours.is_some());
}

/// A sheet's drawing whose one anchor holds `object`.
fn drawing_with(object: &str) -> String {
    format!(
        "<xdr:wsDr xmlns:xdr=\"{XDR}\" xmlns:a=\"{A}\" xmlns:r=\"{R}\"><xdr:absoluteAnchor><xdr:pos x=\"0\" y=\"0\"/><xdr:ext cx=\"7772400\" cy=\"5029200\"/>{object}<xdr:clientData/></xdr:absoluteAnchor></xdr:wsDr>"
    )
}

/// A graphic frame whose graphic holds `data`.
fn frame(data: &str) -> String {
    format!(
        "<xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"2\" name=\"Chart 1\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm><a:graphic>{data}</a:graphic></xdr:graphicFrame>"
    )
}

fn drawing_with_frame(data: &str) -> String {
    drawing_with(&frame(data))
}

fn first_frame_reference(
    package: &Package,
    drawing: &PartName,
    options: OpenOptions,
) -> Option<String> {
    let root = drawings::load(package, drawing, options).unwrap();
    root.content.iter().find_map(|item| {
        let WorksheetDrawingContent::AbsoluteAnchorShapeSize(anchor) = item else {
            return None;
        };
        let ObjectContent::GraphicFrame(frame) = &*anchor.content else {
            return None;
        };
        reference(&frame.graphic_object.data).map(str::to_owned)
    })
}

#[test]
fn a_frame_that_names_a_newer_chart_gives_the_extended_root() {
    let mut package = Package::new();
    let drawing = set(
        &mut package,
        "/xl/drawings/drawing1.xml",
        &drawing_with_frame(&format!(
            "<a:graphicData uri=\"{CX}\"><cx:chart xmlns:cx=\"{CX}\" r:id=\"rId9\"/></a:graphicData>"
        )),
    );
    let chart = set(
        &mut package,
        "/charts/chartEx1.xml",
        &format!("<cx:chartSpace xmlns:cx=\"{CX}\"><cx:chartData/><cx:chart/></cx:chartSpace>"),
    );
    relate(
        &mut package,
        &drawing,
        "rId9",
        &chart,
        RelationshipType::CHART_EX.transitional,
    );
    let id = first_frame_reference(&package, &drawing, OpenOptions::default()).unwrap();
    assert_eq!(id, "rId9");
    let loaded = found(&package, &drawing, &id);
    assert!(matches!(loaded.space, Chart::Extended(_)));
    assert!(loaded.drawing.is_none());
}

#[test]
fn a_newer_charts_frame_in_a_choice_that_requires_cx1_is_read_from_office_2016_on() {
    let frame = frame(&format!(
        "<a:graphicData uri=\"{CX}\"><cx:chart xmlns:cx=\"{CX}\" r:id=\"rId9\"/></a:graphicData>"
    ));
    let shape = "<xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"0\" name=\"\"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr/></xdr:sp>";
    let mut package = Package::new();
    let drawing = set(
        &mut package,
        "/xl/drawings/drawing1.xml",
        &drawing_with(&format!(
            "<mc:AlternateContent xmlns:mc=\"{MC}\"><mc:Choice xmlns:cx1=\"{CX1}\" Requires=\"cx1\">{frame}</mc:Choice><mc:Fallback>{shape}</mc:Fallback></mc:AlternateContent>"
        )),
    );
    for (target, expected) in [
        (OfficeVersion::Office2010, None),
        (OfficeVersion::Office2013, None),
        (OfficeVersion::Office2016, Some("rId9")),
        (OfficeVersion::Office2019, Some("rId9")),
        (OfficeVersion::Office2021, Some("rId9")),
        (OfficeVersion::Microsoft365, Some("rId9")),
    ] {
        let mut options = OpenOptions::default();
        options.markup_compatibility = MarkupCompatibility::Process { target };
        assert_eq!(
            first_frame_reference(&package, &drawing, options).as_deref(),
            expected,
            "{target:?}"
        );
    }
}

/// The frame's reference read at `target` from a drawing whose choice requires `namespace` and
/// whose fallback is a shape.
fn reference_in_a_choice(namespace: &str, target: OfficeVersion) -> Option<String> {
    let frame = frame(&format!(
        "<a:graphicData uri=\"{CX}\"><cx:chart xmlns:cx=\"{CX}\" r:id=\"rId9\"/></a:graphicData>"
    ));
    let shape = "<xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr><xdr:cNvPr id=\"0\" name=\"\"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr/></xdr:sp>";
    let mut package = Package::new();
    let drawing = set(
        &mut package,
        "/xl/drawings/drawing1.xml",
        &drawing_with(&format!(
            "<mc:AlternateContent xmlns:mc=\"{MC}\"><mc:Choice xmlns:n=\"{namespace}\" Requires=\"n\">{frame}</mc:Choice><mc:Fallback>{shape}</mc:Fallback></mc:AlternateContent>"
        )),
    );
    let mut options = OpenOptions::default();
    options.markup_compatibility = MarkupCompatibility::Process { target };
    first_frame_reference(&package, &drawing, options)
}

#[test]
fn a_map_charts_frame_in_a_choice_that_requires_cx4_is_read_from_office_2016_on() {
    for (target, expected) in [
        (OfficeVersion::Office2010, None),
        (OfficeVersion::Office2013, None),
        (OfficeVersion::Office2016, Some("rId9")),
        (OfficeVersion::Office2019, Some("rId9")),
        (OfficeVersion::Office2021, Some("rId9")),
        (OfficeVersion::Microsoft365, Some("rId9")),
    ] {
        assert_eq!(
            reference_in_a_choice(CX4, target).as_deref(),
            expected,
            "{target:?}"
        );
    }
}

#[test]
fn a_choice_that_requires_a_chartex_namespace_without_a_row_gives_its_fallback() {
    assert_eq!(
        reference_in_a_choice(CX3, OfficeVersion::Microsoft365),
        None
    );
}

#[test]
fn a_standard_frames_reference_is_read() {
    let mut package = Package::new();
    let drawing = set(
        &mut package,
        "/xl/drawings/drawing1.xml",
        &drawing_with_frame(&format!(
            "<a:graphicData uri=\"{C}\"><c:chart xmlns:c=\"{C}\" r:id=\"rId4\"/></a:graphicData>"
        )),
    );
    assert_eq!(
        first_frame_reference(&package, &drawing, OpenOptions::default()).as_deref(),
        Some("rId4")
    );
}

fn chart_sheet_workbook(frame_id: &str) -> (Xlsx, SheetEntry) {
    let mut xlsx = Xlsx::new(SpreadsheetKind::Workbook).unwrap();
    let package = xlsx.package_mut();
    let sheet = set(
        package,
        "/xl/chartsheets/sheet1.xml",
        &format!(
            "<chartsheet xmlns=\"{S}\" xmlns:r=\"{R}\"><sheetViews><sheetView workbookViewId=\"0\"/></sheetViews><pageMargins left=\"0.75\" right=\"0.75\" top=\"1\" bottom=\"1\" header=\"0.5\" footer=\"0.5\"/><pageSetup orientation=\"landscape\"/><drawing r:id=\"rId1\"/></chartsheet>"
        ),
    );
    let drawing = set(
        package,
        "/xl/drawings/drawing1.xml",
        &drawing_with_frame(&format!(
            "<a:graphicData uri=\"{C}\"><c:chart xmlns:c=\"{C}\" r:id=\"{frame_id}\"/></a:graphicData>"
        )),
    );
    relate(
        package,
        &sheet,
        "rId1",
        &drawing,
        RelationshipType::DRAWING.transitional,
    );
    let chart = set(package, "/xl/charts/chart1.xml", &standard(false));
    relate(
        package,
        &drawing,
        "rId1",
        &chart,
        RelationshipType::CHART.transitional,
    );
    let entry = sheet_entry(sheet);
    (xlsx, entry)
}

fn sheet_entry(part: PartName) -> SheetEntry {
    SheetEntry {
        kind: SheetKind::Chartsheet,
        name: "Chart1".to_owned(),
        part,
        position: 1,
        state: SheetVisibilityTypesMember::Visible,
    }
}

#[test]
fn a_chart_sheet_gives_its_chart_and_its_anchor() {
    let (xlsx, entry) = chart_sheet_workbook("rId1");
    let (chart, anchored) = sheet_chart(&xlsx, &entry, OpenOptions::default())
        .unwrap()
        .unwrap();
    assert_eq!(chart.name.to_string(), "/xl/charts/chart1.xml");
    assert_eq!(
        anchored.extent.cx,
        Some(PositiveCoordinate::from("7772400".to_owned()))
    );
    assert_eq!(
        anchored.extent.cy,
        Some(PositiveCoordinate::from("5029200".to_owned()))
    );
    assert_eq!(anchored.position.x, Some(Coordinate::from("0".to_owned())));
    assert_eq!(anchored.margins.unwrap().top.as_deref(), Some("1"));
    assert!(anchored.page_setup.unwrap().orientation.is_some());
}

#[test]
fn a_chart_sheet_whose_drawing_names_no_chart_gives_none() {
    let (xlsx, entry) = chart_sheet_workbook("rId8");
    assert!(
        sheet_chart(&xlsx, &entry, OpenOptions::default())
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_dangling_id_gives_none() {
    let (package, holder, chart) = with_chart("/ppt/slides/slide1.xml");
    assert!(
        parts(&package, &holder, "rId99", OpenOptions::default())
            .unwrap()
            .is_none()
    );
    let mut missing = package;
    missing.remove_part(&chart).unwrap();
    assert!(
        parts(&missing, &holder, "rId2", OpenOptions::default())
            .unwrap()
            .is_none()
    );
}

fn axis_ids(values: &[&str]) -> Vec<AxisID> {
    values
        .iter()
        .map(|value| with_val!(AxisID, *value))
        .collect()
}

/// A plot area holding one bar chart, of one series.
fn bar_chart(series: BarChartSeries) -> ChartSpace {
    let mut bar = BarCharts::default();
    bar.bar_chart_series.push(series);
    chart_space(vec![PlotAreaChartContent::BarCharts(Box::new(bar))])
}

fn categories(content: AxisDataSourceContent) -> CategoryAxisDataCat {
    let mut categories = CategoryAxisDataCat::default();
    *categories.content = content;
    categories
}

fn chart_space(content: Vec<PlotAreaChartContent>) -> ChartSpace {
    let mut space = ChartSpace::default();
    space.chart.plot_area.chart_content = content;
    space
}

fn format_code(code: &str) -> FormatCode {
    let mut format = FormatCode::default();
    format.value = code.into();
    format
}

fn number_cache(
    format: Option<&str>,
    count: Option<&str>,
    points: Vec<NumericPoint>,
) -> NumberCache {
    let mut cache = NumberCache::default();
    cache.format_code = format.map(format_code).map(Box::new);
    cache.point_count = count.map(point_count).map(Box::new);
    cache.numeric_point = points;
    cache
}

fn number_point(idx: &str, value: &str) -> NumericPoint {
    let mut point = NumericPoint::default();
    point.idx = Some(idx.into());
    point.numeric_value.value = value.into();
    point
}

fn number_reference(formula: &str, cache: Option<NumberCache>) -> NumberReference {
    let mut reference = NumberReference::default();
    reference.formula.value = formula.into();
    reference.number_cache = cache.map(Box::new);
    reference
}

/// A `c:numRef` as the content of `c:val`, `c:yVal` or `c:bubbleSize`.
fn number_source(formula: &str, cache: Option<NumberCache>) -> NumberDataSourceContent {
    NumberDataSourceContent::NumberReference(Box::new(number_reference(formula, cache)))
}

/// The one series of the one chart element of `space`.
fn only_series(space: &ChartSpace) -> Series<'_> {
    let found = groups(space);
    assert_eq!(found.len(), 1);
    let group = found.into_iter().next().unwrap();
    assert_eq!(group.series.len(), 1);
    group.series.into_iter().next().unwrap()
}

fn point_count(val: &str) -> PointCount {
    with_val!(PointCount, val)
}

/// The values of the sample: `c:ptCount` 3, 10 at index 0 and 30 at index 2, format `0.0`.
fn sales() -> NumberDataSourceContent {
    let cache = number_cache(
        Some("0.0"),
        Some("3"),
        vec![number_point("0", "10"), number_point("2", "30")],
    );
    number_source(SALES, Some(cache))
}

/// The bar chart of the sample: one series named `Sales` with the values of [`sales`].
fn sales_chart() -> ChartSpace {
    let mut series = first_series!(BarChartSeries);
    series.text = Some(Box::new(series_name(string_reference(
        "Sheet1!$B$1",
        Some(string_cache(Some("1"), vec![string_point("0", "Sales")])),
    ))));
    series.values = Some(Box::new(values(sales())));
    bar_chart(series)
}

fn series_name(reference: StringReference) -> SeriesText {
    let mut text = SeriesText::default();
    *text.content = SeriesTextContent::StringReference(Box::new(reference));
    text
}

/// One of each of the sixteen chart elements, with a node the schemas do not declare among them.
fn sixteen_elements() -> Vec<PlotAreaChartContent> {
    vec![
        element!(AreaCharts, AreaCharts, area_chart_series, AreaChartSeries),
        element!(Area3DChart, Area3DChart, area_chart_series, AreaChartSeries),
        element!(BarCharts, BarCharts, bar_chart_series, BarChartSeries),
        element!(Bar3DChart, Bar3DChart, bar_chart_series, BarChartSeries),
        element!(
            BubbleCharts,
            BubbleCharts,
            bubble_chart_series,
            BubbleChartSeries
        ),
        PlotAreaChartContent::Other(Box::new(Node::Comment("no chart".to_owned()))),
        element!(
            DoughnutCharts,
            DoughnutCharts,
            pie_chart_series,
            PieChartSeries
        ),
        element!(LineCharts, LineCharts, line_chart_series, LineChartSeries),
        element!(Line3DChart, Line3DChart, line_chart_series, LineChartSeries),
        element!(
            PieOfPieCharts,
            PieOfPieCharts,
            pie_chart_series,
            PieChartSeries
        ),
        element!(PieCharts, PieCharts, pie_chart_series, PieChartSeries),
        element!(Pie3DChart, Pie3DChart, pie_chart_series, PieChartSeries),
        element!(
            RadarCharts,
            RadarCharts,
            radar_chart_series,
            RadarChartSeries
        ),
        element!(
            ScatterCharts,
            ScatterCharts,
            scatter_chart_series,
            ScatterChartSeries
        ),
        element!(StockCharts, StockCharts, line_chart_series, LineChartSeries),
        element!(
            SurfaceCharts,
            SurfaceCharts,
            surface_chart_series,
            SurfaceChartSeries
        ),
        element!(
            Surface3DChart,
            Surface3DChart,
            surface_chart_series,
            SurfaceChartSeries
        ),
    ]
}

fn string_cache(count: Option<&str>, points: Vec<StringPoint>) -> StringCache {
    let mut cache = StringCache::default();
    cache.point_count = count.map(point_count).map(Box::new);
    cache.string_point = points;
    cache
}

fn string_point(idx: &str, value: &str) -> StringPoint {
    let mut point = StringPoint::default();
    point.idx = Some(idx.into());
    point.numeric_value.value = value.into();
    point
}

fn string_reference(formula: &str, cache: Option<StringCache>) -> StringReference {
    let mut reference = StringReference::default();
    reference.formula.value = formula.into();
    reference.string_cache = cache.map(Box::new);
    reference
}

fn texts<'chart>(labels: &Labels<'chart>) -> Vec<Option<&'chart str>> {
    labels
        .points
        .iter()
        .map(|point| point.map(|label| label.text))
        .collect()
}

fn values(content: NumberDataSourceContent) -> Values {
    let mut values = Values::default();
    *values.content = content;
    values
}

/// A bar chart of one series whose `c:val` is `content`.
fn values_chart(content: NumberDataSourceContent) -> ChartSpace {
    let mut series = first_series!(BarChartSeries);
    series.values = Some(Box::new(values(content)));
    bar_chart(series)
}

#[test]
fn a_bar_series_gives_its_name_its_three_points_the_blank_and_the_format() {
    let space = sales_chart();
    let found = groups(&space);
    assert_eq!(found.len(), 1);
    let group = &found[0];
    assert_eq!(group.kind, Kind::Bar);
    let series = &group.series[0];
    assert_eq!((series.index, series.order), (0, 0));
    assert_eq!(series.name.as_ref().map(|name| name.text), Some("Sales"));
    assert_eq!(
        series.name.map(|name| name.source),
        Some(Source::Stored("Sheet1!$B$1"))
    );
    let values = series.values.as_ref().unwrap();
    assert_eq!(values.count, 3);
    assert_eq!(
        values.points,
        [
            Some(Number {
                format: None,
                text: "10"
            }),
            None,
            Some(Number {
                format: None,
                text: "30"
            }),
        ]
    );
    assert_eq!(values.points[1], None);
    assert_eq!(values.points[2].map(|point| point.text), Some("30"));
    assert_eq!(values.format, Some("0.0"));
    assert_eq!(values.source.formula(), Some(SALES));
    assert!(!values.cut());
    assert!(!series.unfilled());
    assert_eq!(
        (
            series.categories.is_none(),
            series.x.is_none(),
            series.y.is_none()
        ),
        (true, true, true)
    );
    assert!(matches!(series.node, SeriesNode::Bar(_)));
}

#[test]
fn literals_give_the_same_lists_as_stored_values() {
    let mut numbers = NumberLiteral::default();
    numbers.format_code = Some(Box::new(format_code("0.0")));
    numbers.point_count = Some(Box::new(point_count("3")));
    numbers.numeric_point = vec![number_point("0", "10"), number_point("2", "30")];
    let mut labels = StringLiteral::default();
    labels.point_count = Some(Box::new(point_count("3")));
    labels.string_point = vec![string_point("0", "North"), string_point("1", "South")];
    let mut literal_name = NumericValue::default();
    literal_name.value = "Sales".into();
    let mut name = SeriesText::default();
    *name.content = SeriesTextContent::NumericValue(Box::new(literal_name));
    let mut element = first_series!(LineChartSeries);
    element.text = Some(Box::new(name));
    element.category_axis_data_cat = Some(Box::new(categories(
        AxisDataSourceContent::StringLiteral(Box::new(labels)),
    )));
    element.values = Some(Box::new(values(NumberDataSourceContent::NumberLiteral(
        Box::new(numbers),
    ))));
    let mut line = LineCharts::default();
    line.line_chart_series.push(element);
    let space = chart_space(vec![PlotAreaChartContent::LineCharts(Box::new(line))]);

    let literal = only_series(&space);
    let sample = sales_chart();
    let stored = only_series(&sample);
    let literal_values = literal.values.as_ref().unwrap();
    let stored_values = stored.values.as_ref().unwrap();
    assert_eq!(
        (
            literal_values.count,
            &literal_values.points,
            literal_values.format
        ),
        (
            stored_values.count,
            &stored_values.points,
            stored_values.format
        )
    );
    assert_eq!(literal_values.source, Source::Literal);
    assert_eq!(literal_values.source.formula(), None);
    assert_eq!(
        literal.name,
        Some(Text {
            source: Source::Literal,
            text: "Sales"
        })
    );
    let found_labels = literal.categories.as_ref().unwrap();
    assert_eq!(texts(found_labels), [Some("North"), Some("South"), None]);
    assert_eq!((found_labels.numbers, found_labels.format), (false, None));
    assert_eq!(found_labels.levels, Vec::<Vec<Option<&str>>>::new());
    assert!(!literal.unfilled());
}

#[test]
fn a_points_own_format_is_on_the_point_and_the_caches_on_the_list() {
    let mut percent = number_point("1", "0.25");
    percent.format_code = Some("0%".into());
    let cache = number_cache(
        Some("General"),
        Some("2"),
        vec![number_point("0", "12"), percent],
    );
    let space = values_chart(number_source(SALES, Some(cache)));
    let values = only_series(&space).values.unwrap();
    assert_eq!(values.format, Some("General"));
    assert_eq!(
        values.points,
        [
            Some(Number {
                format: None,
                text: "12"
            }),
            Some(Number {
                format: Some("0%"),
                text: "0.25"
            }),
        ]
    );
}

#[test]
fn numeric_categories_are_labels_flagged_as_numbers_with_their_format() {
    let cache = number_cache(
        Some("m/d/yyyy"),
        Some("2"),
        vec![number_point("0", "45658"), number_point("1", "45659")],
    );
    let mut element = first_series!(AreaChartSeries);
    element.category_axis_data_cat = Some(Box::new(categories(
        AxisDataSourceContent::NumberReference(Box::new(number_reference(
            "Sheet1!$A$2:$A$3",
            Some(cache),
        ))),
    )));
    element.values = Some(Box::new(values(sales())));
    let mut area = AreaCharts::default();
    area.area_chart_series.push(element);
    let space = chart_space(vec![PlotAreaChartContent::AreaCharts(Box::new(area))]);

    let series = only_series(&space);
    let labels = series.categories.as_ref().unwrap();
    assert!(labels.numbers);
    assert_eq!(labels.format, Some("m/d/yyyy"));
    assert_eq!(
        labels.points,
        [
            Some(Label {
                format: None,
                text: "45658"
            }),
            Some(Label {
                format: None,
                text: "45659"
            }),
        ]
    );
    assert_eq!(labels.source.formula(), Some("Sheet1!$A$2:$A$3"));
}

#[test]
fn two_levels_of_four_give_two_lists_of_four_the_innermost_first() {
    let mut quarters = Level::default();
    quarters.string_point = vec![
        string_point("0", "Q1"),
        string_point("1", "Q2"),
        string_point("2", "Q3"),
        string_point("3", "Q4"),
    ];
    let mut years = Level::default();
    years.string_point = vec![string_point("0", "2024"), string_point("2", "2025")];
    let mut cache = MultiLevelStringCache::default();
    cache.point_count = Some(Box::new(point_count("4")));
    cache.level = vec![quarters, years];
    let mut reference = MultiLevelStringReference::default();
    reference.formula.value = "Sheet1!$A$2:$B$5".into();
    reference.multi_level_string_cache = Some(Box::new(cache));
    let mut element = first_series!(BarChartSeries);
    element.category_axis_data_cat = Some(Box::new(categories(
        AxisDataSourceContent::MultiLevelStringReference(Box::new(reference)),
    )));
    let space = bar_chart(element);

    let series = only_series(&space);
    let labels = series.categories.as_ref().unwrap();
    assert_eq!(labels.count, 4);
    assert_eq!(
        labels.levels,
        [
            vec![Some("Q1"), Some("Q2"), Some("Q3"), Some("Q4")],
            vec![Some("2024"), None, Some("2025"), None],
        ]
    );
    assert_eq!(
        texts(labels),
        [Some("Q1"), Some("Q2"), Some("Q3"), Some("Q4")]
    );
    assert!(!labels.numbers);
    assert_eq!(labels.source, Source::Stored("Sheet1!$A$2:$B$5"));
}

#[test]
fn a_scatter_series_gives_x_and_y_and_no_categories() {
    let mut x = XValues::default();
    *x.content = AxisDataSourceContent::NumberReference(Box::new(number_reference(
        "Sheet1!$A$2:$A$3",
        Some(number_cache(
            None,
            Some("2"),
            vec![number_point("0", "1.5"), number_point("1", "2.5")],
        )),
    )));
    let mut y = YValues::default();
    *y.content = sales();
    let mut element = first_series!(ScatterChartSeries);
    element.x_values = Some(Box::new(x));
    element.y_values = Some(Box::new(y));
    let mut scatter = ScatterCharts::default();
    scatter.scatter_chart_series.push(element);
    let space = chart_space(vec![PlotAreaChartContent::ScatterCharts(Box::new(scatter))]);
    let sample = sales_chart();

    assert_eq!(groups(&space)[0].kind, Kind::Scatter);
    let series = only_series(&space);
    let x_labels = series.x.as_ref().unwrap();
    assert!(x_labels.numbers);
    assert_eq!(texts(x_labels), [Some("1.5"), Some("2.5")]);
    assert_eq!(series.y, only_series(&sample).values);
    assert_eq!(
        (
            series.categories.is_none(),
            series.values.is_none(),
            series.sizes.is_none()
        ),
        (true, true, true)
    );
}

#[test]
fn a_bubble_series_gives_x_y_and_sizes() {
    let mut x = XValues::default();
    *x.content = AxisDataSourceContent::StringReference(Box::new(string_reference(
        "Sheet1!$A$2:$A$4",
        Some(string_cache(
            Some("3"),
            vec![
                string_point("0", "a"),
                string_point("1", "b"),
                string_point("2", "c"),
            ],
        )),
    )));
    let mut y = YValues::default();
    *y.content = sales();
    let mut bubble_size = BubbleSize::default();
    *bubble_size.content = number_source(
        "Sheet1!$C$2:$C$4",
        Some(number_cache(
            None,
            Some("3"),
            vec![
                number_point("0", "4"),
                number_point("1", "5"),
                number_point("2", "6"),
            ],
        )),
    );
    let mut element = first_series!(BubbleChartSeries);
    element.x_values = Some(Box::new(x));
    element.y_values = Some(Box::new(y));
    element.bubble_size = Some(Box::new(bubble_size));
    let mut bubble = BubbleCharts::default();
    bubble.bubble_chart_series.push(element);
    let space = chart_space(vec![PlotAreaChartContent::BubbleCharts(Box::new(bubble))]);
    let sample = sales_chart();

    let series = only_series(&space);
    assert_eq!(
        texts(series.x.as_ref().unwrap()),
        [Some("a"), Some("b"), Some("c")]
    );
    assert_eq!(series.y, only_series(&sample).values);
    let sizes = series.sizes.as_ref().unwrap();
    let size_texts: Vec<_> = sizes
        .points
        .iter()
        .map(|point| point.map(|number| number.text))
        .collect();
    assert_eq!(size_texts, [Some("4"), Some("5"), Some("6")]);
    assert_eq!(sizes.source.formula(), Some("Sheet1!$C$2:$C$4"));
    assert!(matches!(series.node, SeriesNode::Bubble(_)));
}

#[test]
fn a_bar_chart_and_a_line_chart_are_two_groups_in_order_with_their_axes() {
    let mut bar = BarCharts::default();
    bar.axis_id = axis_ids(&["10", "20"]);
    bar.bar_chart_series.push(first_series!(BarChartSeries));
    let mut line = LineCharts::default();
    line.axis_id = axis_ids(&["30", "40"]);
    line.line_chart_series.push(first_series!(LineChartSeries));
    line.line_chart_series.push(first_series!(LineChartSeries));
    let space = chart_space(vec![
        PlotAreaChartContent::BarCharts(Box::new(bar)),
        PlotAreaChartContent::LineCharts(Box::new(line)),
    ]);

    let shape: Vec<_> = groups(&space)
        .iter()
        .map(|group| (group.kind, group.axes.clone(), group.series.len()))
        .collect();
    assert_eq!(
        shape,
        [(Kind::Bar, vec![10, 20], 1), (Kind::Line, vec![30, 40], 2)]
    );
}

#[test]
fn every_one_of_the_sixteen_chart_elements_is_a_group_of_its_kind() {
    let space = chart_space(sixteen_elements());

    let found = groups(&space);
    let kinds: Vec<Kind> = found.iter().map(|group| group.kind).collect();
    assert_eq!(
        kinds,
        [
            Kind::Area,
            Kind::Area3D,
            Kind::Bar,
            Kind::Bar3D,
            Kind::Bubble,
            Kind::Doughnut,
            Kind::Line,
            Kind::Line3D,
            Kind::OfPie,
            Kind::Pie,
            Kind::Pie3D,
            Kind::Radar,
            Kind::Scatter,
            Kind::Stock,
            Kind::Surface,
            Kind::Surface3D,
        ]
    );
    assert!(found.iter().all(|group| group.series.len() == 1));
    let series_nodes: Vec<&str> = found
        .iter()
        .map(|group| match group.series[0].node {
            SeriesNode::Area(_) => "area",
            SeriesNode::Bar(_) => "bar",
            SeriesNode::Bubble(_) => "bubble",
            SeriesNode::Line(_) => "line",
            SeriesNode::Pie(_) => "pie",
            SeriesNode::Radar(_) => "radar",
            SeriesNode::Scatter(_) => "scatter",
            SeriesNode::Surface(_) => "surface",
        })
        .collect();
    assert_eq!(
        series_nodes,
        [
            "area", "area", "bar", "bar", "bubble", "pie", "line", "line", "pie", "pie", "pie",
            "radar", "scatter", "line", "surface", "surface",
        ]
    );
}

#[test]
fn a_reference_with_only_a_formula_gives_a_count_of_0_and_the_series_is_unfilled() {
    let space = values_chart(number_source(SALES, None));
    let series = only_series(&space);
    let values = series.values.as_ref().unwrap();
    assert_eq!((values.count, values.points.len()), (0, 0));
    assert_eq!(values.source, Source::Unfilled(SALES));
    assert_eq!(values.source.formula(), Some(SALES));
    assert!(series.unfilled());

    let mut element = first_series!(PieChartSeries);
    element.text = Some(Box::new(series_name(string_reference("Sheet1!$B$1", None))));
    let mut pie = PieCharts::default();
    pie.pie_chart_series.push(element);
    let unnamed_chart = chart_space(vec![PlotAreaChartContent::PieCharts(Box::new(pie))]);
    assert_eq!(groups(&unnamed_chart)[0].axes, Vec::<u32>::new());
    let unnamed = only_series(&unnamed_chart);
    assert_eq!(
        unnamed.name,
        Some(Text {
            source: Source::Unfilled("Sheet1!$B$1"),
            text: ""
        })
    );
    assert!(unnamed.unfilled());
}

#[test]
fn a_doubled_index_keeps_the_first_and_an_index_past_the_count_is_dropped() {
    let cache = number_cache(
        None,
        Some("2"),
        vec![
            number_point("1", "5"),
            number_point("1", "6"),
            number_point("2", "7"),
            number_point("one", "8"),
        ],
    );
    let space = values_chart(number_source(SALES, Some(cache)));
    let values = only_series(&space).values.unwrap();
    assert_eq!(values.count, 2);
    assert_eq!(
        values.points,
        [
            None,
            Some(Number {
                format: None,
                text: "5"
            })
        ]
    );
}

#[test]
fn a_count_that_is_no_number_or_absent_is_the_largest_index_plus_one() {
    for count in [Some("many"), None] {
        let cache = number_cache(
            None,
            count,
            vec![number_point("0", "1"), number_point("3", "4")],
        );
        let space = values_chart(number_source(SALES, Some(cache)));
        let values = only_series(&space).values.unwrap();
        assert_eq!(values.count, 4, "{count:?}");
        assert_eq!(values.points[1..3], [None, None], "{count:?}");
        assert!(!values.cut(), "{count:?}");
    }
}

#[test]
fn a_count_past_the_limit_is_cut_to_it() {
    let cache = number_cache(
        None,
        Some("4294967295"),
        vec![number_point("0", "1"), number_point("4294967294", "2")],
    );
    let space = values_chart(number_source(SALES, Some(cache)));
    let values = only_series(&space).values.unwrap();
    assert_eq!(
        (values.count, values.points.len()),
        (POINT_LIMIT, POINT_LIMIT)
    );
    assert!(values.cut());
    assert_eq!(values.uncut, Some(u64::from(u32::MAX)));
    assert_eq!(values.points.iter().flatten().count(), 1);

    let mut literal = StringLiteral::default();
    literal.string_point = vec![string_point("1000000", "past")];
    let mut element = first_series!(BarChartSeries);
    element.category_axis_data_cat = Some(Box::new(categories(
        AxisDataSourceContent::StringLiteral(Box::new(literal)),
    )));
    let uncounted = bar_chart(element);
    let labels = only_series(&uncounted).categories.unwrap();
    assert_eq!((labels.count, labels.uncut), (POINT_LIMIT, Some(1_000_001)));
    assert!(labels.cut());
    assert!(labels.points.iter().all(Option::is_none));
}

#[test]
fn date1904_on_gives_the_1904_system() {
    let mut space = ChartSpace::default();
    assert_eq!(date_system(&space), DateSystem::V1900Transitional);
    space.date1904 = Some(Box::new(with_val!(Date1904, "1")));
    assert_eq!(date_system(&space), DateSystem::V1904);
    let shown = NumberFormat::parse("yyyy-mm-dd")
        .unwrap()
        .number("0", date_system(&space))
        .map(|text| text.plain());
    assert_eq!(shown.as_deref(), Some("1904-01-01"));
    space.date1904 = Some(Box::new(Date1904::default()));
    assert_eq!(date_system(&space), DateSystem::V1904);
    space.date1904 = Some(Box::new(with_val!(Date1904, "false")));
    assert_eq!(date_system(&space), DateSystem::V1900Transitional);
}

fn built_in_units(member: BuiltInUnitMember) -> DisplayUnits {
    let mut unit = BuiltInDisplayUnitValue::default();
    unit.val = Some(member.into());
    let mut units = DisplayUnits::default();
    *units.content = DisplayUnitsContent::BuiltInDisplayUnitValue(Box::new(unit));
    units
}

fn custom_units(val: Option<&str>) -> DisplayUnits {
    let mut unit = CustomDisplayUnit::default();
    unit.val = val.map(Into::into);
    let mut units = DisplayUnits::default();
    *units.content = DisplayUnitsContent::CustomDisplayUnit(Box::new(unit));
    units
}

#[test]
fn display_divisor_of_each_built_in_member() {
    let expected = [
        (BuiltInUnitMember::Hundreds, 100.0_f64),
        (BuiltInUnitMember::Thousands, 1_000.0_f64),
        (BuiltInUnitMember::TenThousands, 10_000.0_f64),
        (BuiltInUnitMember::HundredThousands, 100_000.0_f64),
        (BuiltInUnitMember::Millions, 1_000_000.0_f64),
        (BuiltInUnitMember::TenMillions, 10_000_000.0_f64),
        (BuiltInUnitMember::HundredMillions, 100_000_000.0_f64),
        (BuiltInUnitMember::Billions, 1_000_000_000.0_f64),
        (BuiltInUnitMember::Trillions, 1_000_000_000_000.0_f64),
    ];
    for (member, divisor) in expected {
        assert_eq!(display_divisor(&built_in_units(member)), Some(divisor));
    }
}

#[test]
fn display_divisor_of_a_custom_unit() {
    assert_eq!(display_divisor(&custom_units(Some("250"))), Some(250.0_f64));
    assert_eq!(display_divisor(&custom_units(Some("0"))), None);
    assert_eq!(display_divisor(&custom_units(Some("-5"))), None);
    assert_eq!(display_divisor(&custom_units(Some("INF"))), None);
    assert_eq!(display_divisor(&custom_units(Some("NaN"))), None);
    assert_eq!(display_divisor(&custom_units(Some("many"))), None);
    assert_eq!(display_divisor(&custom_units(None)), None);
}

#[test]
fn display_divisor_of_a_unit_that_is_no_value() {
    let mut unit = BuiltInDisplayUnitValue::default();
    assert_eq!(display_divisor(&DisplayUnits::default()), None);
    unit.val = Some("googols".to_owned().into());
    let mut units = DisplayUnits::default();
    *units.content = DisplayUnitsContent::BuiltInDisplayUnitValue(Box::new(unit));
    assert_eq!(display_divisor(&units), None);
    *units.content = DisplayUnitsContent::Other(Box::new(Node::Text("x".to_owned())));
    assert_eq!(display_divisor(&units), None);
}

fn chartex_formula(text: &str) -> chartex::F {
    let mut formula = chartex::F::default();
    formula.value = text.into();
    formula
}

/// A `cx:lvl` of strings whose `ptCount` is `count`, each point an `idx` and a text.
fn string_level(count: &str, points: &[(&str, &str)]) -> chartex::LvlStringLevel {
    let mut level = chartex::LvlStringLevel::default();
    level.pt_count = Some(count.into());
    level.pt_string_value = points
        .iter()
        .map(|(idx, text)| {
            let mut point = chartex::PtStringValue::default();
            point.idx = Some((*idx).into());
            point.value = (*text).into();
            point
        })
        .collect();
    level
}

/// A `cx:lvl` of numbers whose `ptCount` is `count`, each point an `idx` and a number.
fn numeric_level(count: &str, points: &[(&str, &str)]) -> chartex::LvlNumericLevel {
    let mut level = chartex::LvlNumericLevel::default();
    level.pt_count = Some(count.into());
    level.pt_numeric_value = points
        .iter()
        .map(|(idx, text)| {
            let mut point = chartex::PtNumericValue::default();
            point.idx = Some((*idx).into());
            point.value = (*text).into();
            point
        })
        .collect();
    level
}

/// A `cx:strDim` of type `kind` whose `cx:f` is [`CATEGORIES`], holding `levels`.
fn string_dimension(
    kind: StringDimensionTypeMember,
    levels: Vec<chartex::LvlStringLevel>,
) -> DataContent {
    let mut dimension = chartex::StrDim::default();
    dimension.r#type = Some(StringDimensionType::Member(kind));
    dimension
        .content
        .push(StringDimensionContent::F(Box::new(chartex_formula(
            CATEGORIES,
        ))));
    dimension.content.extend(
        levels
            .into_iter()
            .map(|level| StringDimensionContent::LvlStringLevel(Box::new(level))),
    );
    DataContent::StrDim(Box::new(dimension))
}

/// A `cx:numDim` of type `kind` whose `cx:f` is [`AMOUNTS`], holding `levels`.
fn numeric_dimension(
    kind: NumericDimensionTypeMember,
    levels: Vec<chartex::LvlNumericLevel>,
) -> DataContent {
    let mut dimension = chartex::NumDim::default();
    dimension.r#type = Some(NumericDimensionType::Member(kind));
    dimension
        .content
        .push(NumericDimensionContent::F(Box::new(chartex_formula(
            AMOUNTS,
        ))));
    dimension.content.extend(
        levels
            .into_iter()
            .map(|level| NumericDimensionContent::LvlNumericLevel(Box::new(level))),
    );
    DataContent::NumDim(Box::new(dimension))
}

fn chartex_data(id: &str, content: Vec<DataContent>) -> chartex::Data {
    let mut data = chartex::Data::default();
    data.id = Some(id.into());
    data.content = content;
    data
}

/// A `cx:series` of `layout` whose `cx:dataId` is `data`.
fn chartex_series(layout: SeriesLayoutMember, data: Option<&str>) -> chartex::Series {
    let mut series = chartex::Series::default();
    series.layout_id = Some(SeriesLayout::Member(layout));
    series.data_id = data.map(|id| {
        let mut data_id = chartex::DataId::default();
        data_id.val = Some(id.into());
        Box::new(data_id)
    });
    series
}

fn chartex_space(data: Vec<chartex::Data>, series: Vec<chartex::Series>) -> chartex::ChartSpace {
    let mut space = chartex::ChartSpace::default();
    space.chart_data.data = data;
    space.chart_chart.plot_area.region.series = series;
    space
}

fn tx(content: Vec<TextDataContent>) -> chartex::Tx {
    let mut data = chartex::TxData::default();
    data.content = content;
    let mut text = chartex::Tx::default();
    *text.content = TextContent::from(data);
    text
}

/// A `cx:tx` whose `cx:txData` holds the `cx:f` `formula` and, after it, the `cx:v` `stored`.
fn formula_name(formula: &str, stored: Option<&str>) -> chartex::Tx {
    let mut content = vec![TextDataContent::from(chartex_formula(formula))];
    if let Some(text) = stored {
        let mut value = chartex::V::default();
        value.value = text.into();
        content.push(TextDataContent::from(value));
    }
    tx(content)
}

fn number_texts<'chart>(numbers: &Numbers<'chart>) -> Vec<Option<&'chart str>> {
    numbers
        .points
        .iter()
        .map(|point| point.map(|number| number.text))
        .collect()
}

/// The newer chart of the sample: a waterfall series named `Cash`, of three categories and values.
fn cash_flow() -> chartex::ChartSpace {
    let mut series = chartex_series(SeriesLayoutMember::Waterfall, Some("0"));
    series.tx = Some(Box::new(formula_name("Sheet1!$B$1", Some("Cash"))));
    chartex_space(
        vec![chartex_data(
            "0",
            vec![
                string_dimension(
                    StringDimensionTypeMember::Cat,
                    vec![string_level(
                        "3",
                        &[("0", "Start"), ("1", "In"), ("2", "Out")],
                    )],
                ),
                numeric_dimension(
                    NumericDimensionTypeMember::Val,
                    vec![numeric_level(
                        "3",
                        &[("0", "100"), ("1", "40"), ("2", "-30")],
                    )],
                ),
            ],
        )],
        vec![series],
    )
}

fn only_extended(space: &chartex::ChartSpace) -> ExtendedSeries<'_> {
    let found = extended(space);
    assert_eq!(found.len(), 1);
    found.into_iter().next().unwrap()
}

#[test]
fn a_waterfall_series_gives_its_layout_its_name_its_categories_and_its_values() {
    let space = cash_flow();
    let series = only_extended(&space);
    assert_eq!(series.layout, Layout::Waterfall);
    assert_eq!(
        series.name,
        Some(Text {
            source: Source::Stored("Sheet1!$B$1"),
            text: "Cash"
        })
    );
    assert_eq!(series.labels.len(), 1);
    assert_eq!(series.labels[0].0, LabelKind::Category);
    assert_eq!(
        texts(&series.labels[0].1),
        [Some("Start"), Some("In"), Some("Out")]
    );
    assert_eq!(series.labels[0].1.source, Source::Stored(CATEGORIES));
    assert_eq!(series.labels[0].1.levels, Vec::<Vec<Option<&str>>>::new());
    assert_eq!(series.numbers.len(), 1);
    assert_eq!(series.numbers[0].0, NumberKind::Value);
    assert_eq!(
        number_texts(&series.numbers[0].1),
        [Some("100"), Some("40"), Some("-30")]
    );
    assert_eq!(series.numbers[0].1.source.formula(), Some(AMOUNTS));
    assert_eq!(series.data.and_then(|data| data.id.as_deref()), Some("0"));
    assert!(!series.hidden && !series.unfilled());
}

#[test]
fn a_formula_name_read_from_its_xml_gives_the_cached_text_after_it() {
    let xml = format!(
        "<cx:tx xmlns:cx=\"{CX}\"><cx:txData><cx:f>Sheet1!$B$1</cx:f><cx:v>Sales</cx:v>\
         </cx:txData></cx:tx>"
    );
    let mut series = chartex_series(SeriesLayoutMember::Waterfall, None);
    series.tx = Some(Box::new(chartex::Tx::read(
        &parse(xml.as_bytes()).unwrap().root,
    )));
    let space = chartex_space(Vec::new(), vec![series]);
    assert_eq!(
        only_extended(&space).name,
        Some(Text {
            source: Source::Stored("Sheet1!$B$1"),
            text: "Sales"
        })
    );
}

#[test]
fn a_literal_name_a_formula_without_its_value_and_rich_text() {
    let mut literal = chartex::V::default();
    literal.value = "Cash".into();
    let mut named = chartex_series(SeriesLayoutMember::Funnel, None);
    named.tx = Some(Box::new(tx(vec![TextDataContent::from(literal)])));
    let mut unstored = chartex_series(SeriesLayoutMember::Funnel, None);
    unstored.tx = Some(Box::new(formula_name("Sheet1!$C$1", None)));
    let mut rich = chartex_series(SeriesLayoutMember::Funnel, None);
    let mut text = chartex::Tx::default();
    *text.content = TextContent::Rich(Box::default());
    rich.tx = Some(Box::new(text));
    let space = chartex_space(Vec::new(), vec![named, unstored, rich]);

    let found = extended(&space);
    assert_eq!(
        found.iter().map(|series| series.name).collect::<Vec<_>>(),
        [
            Some(Text {
                source: Source::Literal,
                text: "Cash"
            }),
            Some(Text {
                source: Source::Unfilled("Sheet1!$C$1"),
                text: ""
            }),
            None,
        ]
    );
    assert_eq!(
        found
            .iter()
            .map(ExtendedSeries::unfilled)
            .collect::<Vec<_>>(),
        [false, true, false]
    );
}

#[test]
fn every_one_of_the_eight_layouts_and_one_no_member() {
    let members = [
        SeriesLayoutMember::BoxWhisker,
        SeriesLayoutMember::ClusteredColumn,
        SeriesLayoutMember::Funnel,
        SeriesLayoutMember::ParetoLine,
        SeriesLayoutMember::RegionMap,
        SeriesLayoutMember::Sunburst,
        SeriesLayoutMember::Treemap,
        SeriesLayoutMember::Waterfall,
    ];
    let mut nodes: Vec<chartex::Series> = members
        .into_iter()
        .map(|member| chartex_series(member, None))
        .collect();
    let mut spelled = chartex::Series::default();
    spelled.layout_id = Some(SeriesLayout::Spelled("spiral".into()));
    nodes.push(spelled);
    nodes.push(chartex::Series::default());
    let space = chartex_space(Vec::new(), nodes);

    let layouts: Vec<Layout> = extended(&space)
        .iter()
        .map(|series| series.layout)
        .collect();
    assert_eq!(
        layouts,
        [
            Layout::BoxWhisker,
            Layout::ClusteredColumn,
            Layout::Funnel,
            Layout::ParetoLine,
            Layout::RegionMap,
            Layout::Sunburst,
            Layout::Treemap,
            Layout::Waterfall,
            Layout::Unknown,
            Layout::Unknown,
        ]
    );
}

#[test]
fn a_string_dimension_of_three_levels_gives_three_lists_in_the_files_order() {
    let leaves = string_level("3", &[("0", "Apples"), ("1", "Pears"), ("2", "Kale")]);
    let stems = string_level("3", &[("0", "Fruit"), ("2", "Leaves")]);
    let roots = string_level("3", &[("0", "Food")]);
    let sizes = numeric_level("3", &[("0", "4"), ("1", "5"), ("2", "6")]);
    let totals = numeric_level("1", &[("0", "15")]);
    let space = chartex_space(
        vec![chartex_data(
            "0",
            vec![
                string_dimension(StringDimensionTypeMember::Cat, vec![leaves, stems, roots]),
                numeric_dimension(NumericDimensionTypeMember::Size, vec![sizes, totals]),
            ],
        )],
        vec![chartex_series(SeriesLayoutMember::Treemap, Some("0"))],
    );

    let series = only_extended(&space);
    let (kind, labels) = &series.labels[0];
    assert_eq!(*kind, LabelKind::Category);
    assert_eq!(labels.count, 3);
    assert_eq!(
        labels.levels,
        [
            vec![Some("Apples"), Some("Pears"), Some("Kale")],
            vec![Some("Fruit"), None, Some("Leaves")],
            vec![Some("Food"), None, None],
        ]
    );
    assert_eq!(texts(labels), [Some("Apples"), Some("Pears"), Some("Kale")]);
    let (number_kind, numbers) = &series.numbers[0];
    assert_eq!(*number_kind, NumberKind::Size);
    assert_eq!(number_texts(numbers), [Some("4"), Some("5"), Some("6")]);
}

#[test]
fn a_pareto_line_belongs_to_the_columns_its_owner_index_names() {
    let mut columns = chartex_series(SeriesLayoutMember::ClusteredColumn, Some("0"));
    columns.format_idx = Some("0".into());
    columns.axis_id = ["0", "1"]
        .into_iter()
        .map(|id| {
            let mut axis = chartex::AxisId::default();
            axis.val = Some(id.into());
            axis
        })
        .collect();
    let mut line = chartex_series(SeriesLayoutMember::ParetoLine, None);
    line.owner_idx = Some("0".into());
    line.format_idx = Some("1".into());
    line.hidden = Some("1".into());
    let mut axis = chartex::AxisId::default();
    axis.val = Some("2".into());
    line.axis_id = vec![axis];
    let space = chartex_space(
        vec![chartex_data(
            "0",
            vec![numeric_dimension(
                NumericDimensionTypeMember::Val,
                vec![numeric_level("2", &[("0", "7"), ("1", "3")])],
            )],
        )],
        vec![columns, line],
    );

    let found = extended(&space);
    let (bars, pareto) = (&found[0], &found[1]);
    assert_eq!(
        (bars.layout, bars.owner, bars.format_index),
        (Layout::ClusteredColumn, None, Some(0))
    );
    assert_eq!(bars.axes, [0, 1]);
    assert_eq!(
        (pareto.layout, pareto.owner, pareto.format_index),
        (Layout::ParetoLine, Some(0), Some(1))
    );
    assert_eq!(pareto.axes, [2]);
    assert!(pareto.hidden && !bars.hidden);
    assert!(pareto.numbers.is_empty() && pareto.labels.is_empty() && pareto.data.is_none());
    assert!(!pareto.unfilled());
}

#[test]
fn a_value_index_left_out_is_a_blank() {
    let space = chartex_space(
        vec![chartex_data(
            "3",
            vec![numeric_dimension(
                NumericDimensionTypeMember::Val,
                vec![numeric_level("3", &[("0", "10"), ("2", "30")])],
            )],
        )],
        vec![chartex_series(SeriesLayoutMember::Funnel, Some("3"))],
    );
    let series = only_extended(&space);
    let values = &series.numbers[0].1;
    assert_eq!(values.count, 3);
    assert_eq!(values.points[1], None);
    assert_eq!(number_texts(values), [Some("10"), None, Some("30")]);
}

#[test]
fn a_data_id_that_names_no_data_gives_empty_lists_and_is_unfilled() {
    let mut space = cash_flow();
    space.chart_chart.plot_area.region.series[0].data_id =
        chartex_series(SeriesLayoutMember::Waterfall, Some("7")).data_id;
    let series = only_extended(&space);
    assert!(series.data.is_none() && series.numbers.is_empty() && series.labels.is_empty());
    assert!(series.unfilled());

    let mut formula_only = chartex::NumDim::default();
    formula_only.r#type = Some(NumericDimensionType::Member(
        NumericDimensionTypeMember::Val,
    ));
    formula_only
        .content
        .push(NumericDimensionContent::F(Box::new(chartex_formula(
            AMOUNTS,
        ))));
    let unstored = chartex_space(
        vec![chartex_data(
            "0",
            vec![DataContent::NumDim(Box::new(formula_only))],
        )],
        vec![chartex_series(SeriesLayoutMember::Funnel, Some("0"))],
    );
    let formula_series = only_extended(&unstored);
    let values = &formula_series.numbers[0].1;
    assert_eq!(
        (values.count, values.source),
        (0, Source::Unfilled(AMOUNTS))
    );
    assert!(formula_series.unfilled());
}

#[test]
fn a_dimensions_faults_are_the_standard_lists_faults() {
    let doubled = numeric_level("2", &[("1", "5"), ("1", "6"), ("2", "7"), ("one", "8")]);
    let huge = numeric_level("4294967295", &[("0", "1"), ("4294967294", "2")]);
    let mut uncounted = string_level("", &[("1000000", "past")]);
    uncounted.pt_count = None;
    let space = chartex_space(
        vec![chartex_data(
            "0",
            vec![
                numeric_dimension(NumericDimensionTypeMember::Val, vec![doubled]),
                numeric_dimension(NumericDimensionTypeMember::Y, vec![huge]),
                string_dimension(StringDimensionTypeMember::Cat, vec![uncounted]),
            ],
        )],
        vec![chartex_series(SeriesLayoutMember::Funnel, Some("0"))],
    );

    let series = only_extended(&space);
    let kept = &series.numbers[0].1;
    assert_eq!(kept.count, 2);
    assert_eq!(
        kept.points,
        [
            None,
            Some(Number {
                format: None,
                text: "5"
            })
        ]
    );
    let (kind, cut) = &series.numbers[1];
    assert_eq!(*kind, NumberKind::Y);
    assert_eq!((cut.count, cut.points.len()), (POINT_LIMIT, POINT_LIMIT));
    assert_eq!(cut.uncut, Some(u64::from(u32::MAX)));
    assert!(cut.cut());
    assert_eq!(cut.points.iter().flatten().count(), 1);
    let labels = &series.labels[0].1;
    assert_eq!((labels.count, labels.uncut), (POINT_LIMIT, Some(1_000_001)));
    assert!(labels.points.iter().all(Option::is_none));
}

fn polygon(points: &str, rings: &str) -> chartex::GeoPolygon {
    let mut polygon = chartex::GeoPolygon::default();
    polygon.polygon_id = Some("1".into());
    polygon.num_points = Some(points.into());
    polygon.pca_rings = Some(rings.into());
    polygon
}

/// A `cx:geoDataEntityQueryResult` whose `cx:geoData` is the entity `id` with `polygons`.
fn entity(id: &str, polygons: Vec<chartex::GeoPolygon>) -> chartex::GeoDataEntityQueryResult {
    let mut outlines = chartex::GeoPolygons::default();
    outlines.geo_polygon = polygons;
    let mut data = chartex::GeoData::default();
    data.entity_id = Some(id.into());
    data.entity_name = Some(id.into());
    data.geo_polygons = Some(Box::new(outlines));
    let mut result = chartex::GeoDataEntityQueryResult::default();
    result.geo_data = Some(Box::new(data));
    result
}

/// A geocoding of the country `name` to the place at `latitude` and `longitude`.
fn located(name: &str, latitude: &str, longitude: &str) -> chartex::GeoLocationQueryResult {
    let mut query = chartex::GeoLocationQuery::default();
    query.country_region = Some(name.into());
    let mut location = chartex::GeoLocation::default();
    location.entity_name = Some(name.into());
    location.latitude = Some(latitude.into());
    location.longitude = Some(longitude.into());
    let mut locations = chartex::GeoLocations::default();
    locations.geo_location = Some(Box::new(location));
    let mut result = chartex::GeoLocationQueryResult::default();
    result.geo_location_query = Some(Box::new(query));
    result.geo_locations = Some(Box::new(locations));
    result
}

/// The entity `id` of the data point at `latitude` and `longitude`.
fn placed_at(
    latitude: &str,
    longitude: &str,
    id: &str,
) -> chartex::GeoDataPointToEntityQueryResult {
    let mut query = chartex::GeoDataPointQuery::default();
    query.latitude = Some(latitude.into());
    query.longitude = Some(longitude.into());
    let mut mapped = chartex::GeoDataPointToEntityQuery::default();
    mapped.entity_id = Some(id.into());
    let mut result = chartex::GeoDataPointToEntityQueryResult::default();
    result.geo_data_point_query = Some(Box::new(query));
    result.geo_data_point_to_entity_query = Some(Box::new(mapped));
    result
}

fn clear_cache(
    locations: Vec<chartex::GeoLocationQueryResult>,
    places: Vec<chartex::GeoDataPointToEntityQueryResult>,
    entities: Vec<chartex::GeoDataEntityQueryResult>,
) -> GeographyCacheContent {
    let mut location_results = chartex::GeoLocationQueryResults::default();
    location_results.geo_location_query_result = locations;
    let mut place_results = chartex::GeoDataPointToEntityQueryResults::default();
    place_results.geo_data_point_to_entity_query_result = places;
    let mut entity_results = chartex::GeoDataEntityQueryResults::default();
    entity_results.geo_data_entity_query_result = entities;
    let mut clear = chartex::Clear::default();
    clear.geo_location_query_results = Some(Box::new(location_results));
    clear.geo_data_point_to_entity_query_results = Some(Box::new(place_results));
    clear.geo_data_entity_query_results = Some(Box::new(entity_results));
    GeographyCacheContent::Clear(Box::new(clear))
}

/// A map series of the data `0` whose geography holds a cache of `content`, or no cache.
fn map_series(content: Option<Vec<GeographyCacheContent>>) -> chartex::Series {
    let mut geography = chartex::Geography::default();
    geography.geo_cache = content.map(|items| {
        let mut cache = chartex::GeoCache::default();
        cache.provider = Some("{00000000-0000-0000-0000-000000000000}".into());
        cache.content = items;
        Box::new(cache)
    });
    let mut properties = chartex::LayoutPr::default();
    properties.geography = Some(Box::new(geography));
    let mut series = chartex_series(SeriesLayoutMember::RegionMap, Some("0"));
    series.layout_pr = Some(Box::new(properties));
    series
}

/// The data of a map of France and Spain, coloured by 10 and 20.
fn countries(extra: Vec<DataContent>) -> chartex::Data {
    let mut content = vec![
        string_dimension(
            StringDimensionTypeMember::Cat,
            vec![string_level("2", &[("0", "France"), ("1", "Spain")])],
        ),
        numeric_dimension(
            NumericDimensionTypeMember::ColorVal,
            vec![numeric_level("2", &[("0", "10"), ("1", "20")])],
        ),
    ];
    content.extend(extra);
    chartex_data("0", content)
}

/// The points of [`CANYON`], each a longitude and a latitude.
fn canyon() -> Vec<(f64, f64)> {
    vec![
        (-110.725_22, 35.894_31),
        (-110.725_78, 35.893_93),
        (-110.726_06, 35.893_74),
        (-110.726_62, 35.893_37),
    ]
}

/// The points of [`SQUARE`], each a longitude and a latitude.
fn square() -> Vec<(f64, f64)> {
    vec![(0.0, 40.0), (10.0, 40.0), (10.0, 50.0), (0.0, 40.0)]
}

#[test]
fn a_map_with_a_cache_gives_each_region_its_ring_and_the_point_it_belongs_to() {
    let cache = clear_cache(
        vec![
            located("France", "46.6", "2.4"),
            located("Spain", "40.2", "-3.6"),
        ],
        vec![
            placed_at("40.2", "-3.6", "ES"),
            placed_at("46.60", "2.40", "FR"),
        ],
        vec![
            entity("ES", vec![polygon("4", SQUARE)]),
            entity("FR", vec![polygon("4", CANYON)]),
        ],
    );
    let space = chartex_space(
        vec![countries(Vec::new())],
        vec![map_series(Some(vec![cache]))],
    );

    let found = regions(&space);
    assert_eq!((found.left_out, found.binary), (0, 0));
    let shape: Vec<_> = found
        .list
        .iter()
        .map(|region| (region.entity, region.point, region.label, region.series))
        .collect();
    assert_eq!(
        shape,
        [
            (Some("ES"), Some(1), Some("Spain"), 0),
            (Some("FR"), Some(0), Some("France"), 0),
        ]
    );
    assert_eq!(found.list[0].rings, [square()]);
    assert_eq!(found.list[1].rings, [canyon()]);
    assert_eq!(found.list[1].node.entity_name.as_deref(), Some("FR"));
}

#[test]
fn an_entity_id_dimension_ties_each_point_to_its_region() {
    let entities = string_dimension(
        StringDimensionTypeMember::EntityId,
        vec![string_level("2", &[("0", "FR"), ("1", "ES")])],
    );
    let cache = clear_cache(
        Vec::new(),
        Vec::new(),
        vec![
            entity("ES", vec![polygon("4", SQUARE)]),
            entity("FR", vec![polygon("4", CANYON)]),
            entity("PT", Vec::new()),
        ],
    );
    let space = chartex_space(
        vec![countries(vec![entities])],
        vec![map_series(Some(vec![cache]))],
    );

    let found = regions(&space);
    let shape: Vec<_> = found
        .list
        .iter()
        .map(|region| {
            (
                region.entity,
                region.point,
                region.label,
                region.rings.len(),
            )
        })
        .collect();
    assert_eq!(
        shape,
        [
            (Some("ES"), Some(1), Some("Spain"), 1),
            (Some("FR"), Some(0), Some("France"), 1),
            (Some("PT"), None, None, 0),
        ]
    );
    let series = only_extended(&space);
    assert_eq!(
        series
            .labels
            .iter()
            .map(|(kind, _)| *kind)
            .collect::<Vec<_>>(),
        [LabelKind::Category, LabelKind::EntityId]
    );
    assert_eq!(series.numbers[0].0, NumberKind::ColorValue);
}

#[test]
fn a_map_with_no_cache_or_a_binary_cache_gives_no_region() {
    let uncached = chartex_space(vec![countries(Vec::new())], vec![map_series(None)]);
    let none = regions(&uncached);
    assert_eq!((none.list.len(), none.left_out, none.binary), (0, 0, 0));

    let mut binary = chartex::Binary::default();
    binary.value = "AAAA".into();
    let stored = chartex_space(
        vec![countries(Vec::new())],
        vec![map_series(Some(vec![GeographyCacheContent::Binary(
            Box::new(binary),
        )]))],
    );
    let opaque = regions(&stored);
    assert_eq!(
        (opaque.list.len(), opaque.left_out, opaque.binary),
        (0, 0, 1)
    );

    let mut not_a_map = map_series(Some(vec![clear_cache(
        Vec::new(),
        Vec::new(),
        vec![entity("FR", vec![polygon("4", CANYON)])],
    )]));
    not_a_map.layout_id = Some(SeriesLayout::Member(SeriesLayoutMember::Treemap));
    let treemap = chartex_space(Vec::new(), vec![not_a_map]);
    assert_eq!(regions(&treemap).list.len(), 0);
}

#[test]
fn a_ring_that_does_not_decode_is_left_out_and_counted() {
    let cache = clear_cache(
        Vec::new(),
        Vec::new(),
        vec![entity(
            "FR",
            vec![
                polygon("4", "vx1vilihnM6hR7mEl2"),
                polygon("4", CANYON),
                polygon("5000", CANYON),
                polygon("3", CANYON),
                polygon("4", "vx1vilihnM,6hR7mEl2Q"),
                polygon("1", "ggggggggggggA"),
                polygon("1", "glmqu1l02E"),
                polygon("four", CANYON),
                polygon("1", ""),
            ],
        )],
    );
    let space = chartex_space(Vec::new(), vec![map_series(Some(vec![cache]))]);

    let found = regions(&space);
    assert_eq!(found.list.len(), 1);
    assert_eq!(found.list[0].rings, [canyon()]);
    assert_eq!(found.left_out, 8);
}

#[test]
fn a_ring_across_the_date_line_and_a_repeated_point_decode() {
    let cache = clear_cache(
        Vec::new(),
        Vec::new(),
        vec![entity(
            "PACIFIC",
            vec![
                polygon("3", "gvqw4kq6mSgqrkmwqCgrgpt0nF"),
                polygon("2", "gpq7t0nFA"),
                polygon("0", ""),
            ],
        )],
    );
    let space = chartex_space(Vec::new(), vec![map_series(Some(vec![cache]))]);

    let found = regions(&space);
    assert_eq!(found.left_out, 0);
    let across: Vec<(f64, f64)> = vec![(179.0, 0.0), (-179.0, 0.0), (179.0, 1.0)];
    let repeated: Vec<(f64, f64)> = vec![(2.0, 1.0), (2.0, 1.0)];
    assert_eq!(found.list[0].rings, [across, repeated, Vec::new()]);
}

/// A bar series whose `c:extLst` holds `ext` and nothing else.
fn bar_with_extension(extension: Extension) -> BarChartSeries {
    let mut list = ChartExtensibility::default();
    list.extension = vec![extension];
    let mut series = BarChartSeries::default();
    series.chart_extensibility = Some(Box::new(list));
    series
}

/// An `ext` holding the node `item` writes as, which the typed tree keeps as a node it does not
/// declare.
fn extension_of<T>(item: &T) -> Extension
where
    T: Write,
{
    let mut extension = Extension::default();
    extension.uri = Some(Box::from("{6F2A1B3C-4D5E-4F60-8A71-82B3C4D5E6F7}"));
    *extension.content = AnyElementContent::Other(Box::new(generic(item)));
    extension
}

/// A `c14:spPr` that fills with the colour of six hexadecimal digits.
fn solid_sp_pr(digits: &str) -> SpPr {
    let mut color = RGBColorModelHexVariant::default();
    color.val = Some(digits.to_owned().into());
    let mut solid = SolidFill::default();
    solid.content = Some(Box::new(ColorContent::from(color)));
    let mut sp_pr = SpPr::default();
    sp_pr.fill_properties_content = Some(Box::new(FillPropertiesContent::SolidFill(solid)));
    sp_pr
}

#[test]
fn a_bar_series_extension_holding_an_inverted_fill_gives_it() {
    let mut format = InvertSolidFillFmt::default();
    *format.sp_pr = solid_sp_pr("FF0000");
    let series = bar_with_extension(extension_of(&format));

    let found = inverted_fill(SeriesNode::Bar(&series)).unwrap();
    let red = HexadecimalColorValue::from("FF0000".to_owned());
    let solid = found.fill_properties_content.as_deref();
    let Some(FillPropertiesContent::SolidFill(fill)) = solid else {
        return assert!(solid.is_some(), "the inverted fill states no solid fill");
    };
    let color = fill.content.as_deref();
    assert!(matches!(
        color,
        Some(ColorContent::RGBColorModelHexVariant(hex)) if hex.val.as_ref() == Some(&red)
    ));
}

#[test]
fn a_series_without_an_inverted_fill_gives_none() {
    let series = BarChartSeries::default();
    assert_eq!(inverted_fill(SeriesNode::Bar(&series)), None);

    let empty = bar_with_extension(Extension::default());
    assert_eq!(inverted_fill(SeriesNode::Bar(&empty)), None);
}

#[test]
fn an_extension_of_another_kind_gives_none() {
    let other = extension_of(&solid_sp_pr("FF0000"));
    let series = bar_with_extension(other);
    assert_eq!(inverted_fill(SeriesNode::Bar(&series)), None);
}

#[test]
fn a_kind_of_series_that_is_no_bar_or_bubble_series_gives_none() {
    let mut format = InvertSolidFillFmt::default();
    *format.sp_pr = solid_sp_pr("FF0000");
    let mut list = ChartExtensibility::default();
    list.extension = vec![extension_of(&format)];
    let mut series = LineChartSeries::default();
    series.chart_extensibility = Some(Box::new(list));

    assert_eq!(inverted_fill(SeriesNode::Line(&series)), None);
}
