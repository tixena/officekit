use super::{
    Chart, Kind, Label, Labels, Number, POINT_LIMIT, Series, SeriesNode, Source, Text, date_system,
    groups, parts, reference, sheet_chart,
};
use crate::parts::drawings;
use crate::parts::kinds::SpreadsheetKind;
use crate::xlsx::Xlsx;
use crate::xlsx::number_format::{DateSystem, NumberFormat};
use crate::xlsx::sheets::{SheetEntry, SheetKind};
use officekit_markup::chart::{
    Area3DChart, AreaChartSeries, AreaCharts, AxisDataSourceContent, AxisID, Bar3DChart,
    BarChartSeries, BarCharts, BubbleChartSeries, BubbleCharts, BubbleSize, CategoryAxisDataCat,
    ChartSpace, Date1904, DoughnutCharts, FormatCode, Index, Level, Line3DChart, LineChartSeries,
    LineCharts, MultiLevelStringCache, MultiLevelStringReference, NumberCache,
    NumberDataSourceContent, NumberLiteral, NumberReference, NumericPoint, NumericValue, Order,
    Pie3DChart, PieChartSeries, PieCharts, PieOfPieCharts, PlotAreaChartContent, PointCount,
    RadarChartSeries, RadarCharts, ScatterChartSeries, ScatterCharts, SeriesText,
    SeriesTextContent, StockCharts, StringCache, StringLiteral, StringPoint, StringReference,
    Surface3DChart, SurfaceChartSeries, SurfaceCharts, Values, XValues, YValues,
};
use officekit_markup::drawing::{Coordinate, PositiveCoordinate};
use officekit_markup::spreadsheet::SheetVisibilityTypesMember;
use officekit_markup::spreadsheet_drawing::{ObjectContent, WorksheetDrawingContent};
use officekit_xml::element::Node;
use officekit_xml::packaging::package::{OpenOptions, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelationshipType, Target};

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
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const S: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const XDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const SALES: &str = "Sheet1!$B$2:$B$4";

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

fn drawing_with_frame(data: &str) -> String {
    format!(
        "<xdr:wsDr xmlns:xdr=\"{XDR}\" xmlns:a=\"{A}\" xmlns:r=\"{R}\"><xdr:absoluteAnchor><xdr:pos x=\"0\" y=\"0\"/><xdr:ext cx=\"7772400\" cy=\"5029200\"/><xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr><xdr:cNvPr id=\"2\" name=\"Chart 1\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm><a:graphic>{data}</a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:absoluteAnchor></xdr:wsDr>"
    )
}

fn first_frame_reference(package: &Package, drawing: &PartName) -> Option<String> {
    let root = drawings::load(package, drawing, OpenOptions::default()).unwrap();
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
    let id = first_frame_reference(&package, &drawing).unwrap();
    assert_eq!(id, "rId9");
    let loaded = found(&package, &drawing, &id);
    assert!(matches!(loaded.space, Chart::Extended(_)));
    assert!(loaded.drawing.is_none());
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
        first_frame_reference(&package, &drawing).as_deref(),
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
