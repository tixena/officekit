#![cfg(feature = "transitional")]

use officekit_xml::name::OfficeVersion;
use officekit_xml::packaging::relationship::RelationshipType;
use serde_json::{Value, json};

use crate::edit::workbook::WorkbookEditor;
use crate::edit::workbook::lines::tests::{change, changed, data_of, refused, values, with_part};
use crate::edit::workbook::tests::{DATA, MAIN, NAMESPACES, editor, part, run, workbook, xml};
use crate::parts::{chart_drawing, connections, drawings, volatile_dependencies};
use crate::validation::validator::Validator;
use crate::xlsx::Xlsx;

const CONNECTIONS: &str = "/xl/connections.xml";
const DRAWING: &str = "/xl/drawings/drawing1.xml";
const EXTERNAL: &str = r#" TargetMode="External""#;
const RELATIONSHIPS: &str = "/xl/drawings/_rels/drawing1.xml.rels";
const VOLATILE: &str = "/xl/volatileDependencies.xml";

/// A workbook whose query `Sales` takes a parameter from `cell`.
fn asking(cell: &str) -> Xlsx {
    with_part(
        workbook(""),
        (MAIN, CONNECTIONS),
        (connections::CONTENT_TYPE, &connections::RELATIONSHIP_TYPE),
        &format!(
            r#"<connections {NAMESPACES}><connection id="1" name="Sales" type="1" refreshedVersion="6"><dbPr connection="DSN=Sales" command="SELECT 1"/><parameters count="1"><parameter name="Region" parameterType="cell" cell="{cell}"/></parameters></connection></connections>"#
        ),
    )
}

/// A workbook whose volatile dependencies part lists the cell `cell` of the sheet of the id `id`.
fn listing(cell: &str, id: u32) -> Xlsx {
    with_part(
        workbook(""),
        (MAIN, VOLATILE),
        (
            volatile_dependencies::CONTENT_TYPE,
            &volatile_dependencies::RELATIONSHIP_TYPE,
        ),
        &format!(
            r#"<volTypes {NAMESPACES}><volType type="realTimeData"><main first="feed"><tp><v>0</v><stp/><stp>price</stp><tr r="{cell}" s="{id}"/></tp></main></volType></volTypes>"#
        ),
    )
}

/// `xlsx`, whose part `source` relates `target` as a hyperlink with the attributes `mode`.
fn with_link(mut xlsx: Xlsx, source: &str, target: &str, mode: &str) -> Xlsx {
    let kind = RelationshipType::HYPERLINK.transitional;
    let content = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="{kind}" Target="{target}"{mode}/></Relationships>"#
    );
    xlsx.package_mut()
        .set_part_bytes(
            &part(&part(source).relationships_part()),
            "application/vnd.openxmlformats-package.relationships+xml",
            content.as_bytes(),
        )
        .unwrap();
    xlsx
}

/// A workbook with a shape on `Data` that links to `target`, its relationship with the attributes
/// `mode`.
fn linked_as(target: &str, mode: &str) -> Xlsx {
    let xlsx = with_part(
        data_of(r#"<sheetData/><drawing r:id="rId1"/>"#),
        (DATA, DRAWING),
        (drawings::CONTENT_TYPE, &drawings::RELATIONSHIP_TYPE),
        r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><xdr:absoluteAnchor><xdr:pos x="0" y="0"/><xdr:ext cx="9" cy="9"/><xdr:sp macro=""><xdr:nvSpPr><xdr:cNvPr id="2" name="Box"><a:hlinkClick r:id="rId1"/></xdr:cNvPr><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:sp><xdr:clientData/></xdr:absoluteAnchor></xdr:wsDr>"#,
    );
    with_link(xlsx, DRAWING, target, mode)
}

fn linked(target: &str) -> Xlsx {
    linked_as(target, EXTERNAL)
}

fn parameter(editor: &WorkbookEditor) -> String {
    values(editor, CONNECTIONS, "parameter", "cell").concat()
}

fn link(editor: &WorkbookEditor) -> String {
    values(editor, RELATIONSHIPS, "Relationship", "Target").concat()
}

/// `xlsx` after one row is inserted before row 1 of `Data`, whatever the validator says of it.
fn inserted_as_it_is(xlsx: Xlsx) -> WorkbookEditor {
    let mut opened = WorkbookEditor::open(xlsx, Validator::new(OfficeVersion::Microsoft365), false);
    let batch = json!([{"op": "insert_rows", "sheet": "Data", "before": 1_i32, "count": 1_i32}]);
    run(&mut opened, &batch, false).unwrap();
    opened
}

/// The line of the row `number`.
fn row(number: u32) -> Value {
    json!(number)
}

#[test]
fn the_cell_of_a_query_parameter_moves() {
    let inserted =
        |cell: &str, before: u32| parameter(&changed(asking(cell), "insert_rows", &row(before), 1));
    assert_eq!(inserted("Data!$A$1", 1), "Data!$A$2");
    assert_eq!(inserted("Data!$A$1", 2), "Data!$A$1");
    assert_eq!(inserted("Other!$A$1", 1), "Other!$A$1");
    let deleted = changed(asking("Data!$A$1"), "delete_rows", &row(1), 1);
    assert_eq!(parameter(&deleted), "Data!#REF!");
}

#[test]
fn the_link_of_a_shape_to_a_place_moves() {
    let inserted = |target: &str| link(&changed(linked(target), "insert_rows", &row(1), 1));
    assert_eq!(inserted("#Data!A1"), "#Data!A2");
    assert_eq!(inserted("#Other!A1"), "#Other!A1");
    assert_eq!(
        inserted("https://example.com/#A1"),
        "https://example.com/#A1"
    );

    let mut twice = editor(linked("#Data!A1"));
    change(&mut twice, "insert_rows", &row(1), 1);
    change(&mut twice, "insert_columns", &json!("A"), 2);
    assert_eq!(link(&twice), "#Data!C2");
}

#[test]
fn a_link_with_no_target_mode_moves() {
    let editor = inserted_as_it_is(linked_as("#Data!A1", ""));
    assert_eq!(link(&editor), "#Data!A2");
    assert!(!xml(&editor, RELATIONSHIPS).contains("TargetMode"));
}

#[test]
fn the_link_of_a_shape_in_a_chart_moves() {
    let shapes = "/xl/drawings/drawing2.xml";
    for (target, moved) in [
        ("#Data!A1", "#Data!A2"),
        ("https://example.com/#A1", "https://example.com/#A1"),
    ] {
        let xlsx = with_part(
            workbook(""),
            (DATA, shapes),
            (
                chart_drawing::CONTENT_TYPE,
                &chart_drawing::RELATIONSHIP_TYPE,
            ),
            r#"<c:userShapes xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"/>"#,
        );
        let editor = inserted_as_it_is(with_link(xlsx, shapes, target, EXTERNAL));
        let relationships = part(shapes).relationships_part();
        assert_eq!(
            values(&editor, &relationships, "Relationship", "Target"),
            [moved]
        );
    }
}

#[test]
fn a_text_that_is_no_reference_stays() {
    let asked = changed(asking("not a reference!"), "insert_rows", &row(1), 1);
    assert_eq!(parameter(&asked), "not a reference!");
    let shape = changed(linked("#not a reference!"), "insert_rows", &row(1), 1);
    assert_eq!(link(&shape), "#not a reference!");
}

#[test]
fn a_reference_over_several_sheets_is_refused() {
    let end = "holds `Data:Other!B9`, which spans the changed sheet and others";
    assert_eq!(
        refused(asking("Data:Other!B9"), "insert_rows", &row(1), 1),
        format!("Sales {end}")
    );
    assert_eq!(
        refused(linked("#Data:Other!B9"), "insert_rows", &row(1), 1),
        format!("the link rId1 of {DRAWING} {end}")
    );
}

#[test]
fn a_volatile_dependency_that_would_move_is_refused() {
    let refusal =
        "Data!B7 is listed in the volatile dependencies part, which officekit does not move yet";
    for op in ["insert_rows", "delete_rows"] {
        assert_eq!(refused(listing("B7", 1), op, &row(7), 1), refusal);
    }
    assert_eq!(
        refused(listing("B7", 1), "insert_columns", &json!("A"), 1),
        refusal
    );
    for (cell, id) in [("B2", 1), ("B7", 2)] {
        let kept = changed(listing(cell, id), "insert_rows", &row(3), 1);
        assert_eq!(values(&kept, VOLATILE, "tr", "r"), [cell]);
    }
}
