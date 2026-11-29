use super::{Chart, parts, reference, sheet_chart};
use crate::parts::drawings;
use crate::parts::kinds::SpreadsheetKind;
use crate::xlsx::Xlsx;
use crate::xlsx::sheets::{SheetEntry, SheetKind};
use officekit_markup::drawing::{Coordinate, PositiveCoordinate};
use officekit_markup::spreadsheet::SheetVisibilityTypesMember;
use officekit_markup::spreadsheet_drawing::{ObjectContent, WorksheetDrawingContent};
use officekit_xml::packaging::package::{OpenOptions, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelationshipType, Target};

const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const C: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const CS: &str = "http://schemas.microsoft.com/office/drawing/2012/chartStyle";
const CX: &str = "http://schemas.microsoft.com/office/drawing/2014/chartex";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const S: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const XDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";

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
