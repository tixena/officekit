#![cfg(feature = "transitional")]

use officekit_xml::name::OfficeVersion;
#[cfg(feature = "strict")]
use officekit_xml::packaging::package::OpenOptions;
use serde_json::{Value, json};

use crate::edit::text::child_text;
use crate::edit::tree::locations;
use crate::edit::workbook::WorkbookEditor;
use crate::edit::workbook::lines::tests::{
    changed, data_of, refused, refused_as_it_is, values, with_part,
};
use crate::edit::workbook::tests::{DATA, OTHER, root, run, workbook, workbook_of, xml};
use crate::parts::kinds::SpreadsheetKind;
use crate::parts::{chart, chart_drawing, control_properties, drawings, vml_drawing};
use crate::validation::validator::Validator;
use crate::xlsx::Xlsx;

const CHART: &str = "/xl/charts/chart1.xml";
const CONTROL: &str = "/xl/ctrlProps/ctrlProp1.xml";
const DRAWING: &str = "/xl/drawings/drawing1.xml";
const USER_SHAPES: &str = "/xl/drawings/drawing2.xml";
const VML: &str = "/xl/drawings/vmlDrawing1.vml";

/// The declarations of a sheet's controls.
const CONTROL_NAMESPACES: &str = r#"xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing""#;

/// The ends of an anchor from row 7 to row 12 and column 1 to column 4, zero-based.
const ENDS: &str = "<xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>7</xdr:row><xdr:rowOff>95250</xdr:rowOff></xdr:from><xdr:to><xdr:col>4</xdr:col><xdr:colOff>9</xdr:colOff><xdr:row>12</xdr:row><xdr:rowOff>7</xdr:rowOff></xdr:to>";

/// A shape whose attributes are `attributes`.
fn shape(attributes: &str) -> String {
    format!(
        r#"<xdr:sp macro=""{attributes}><xdr:nvSpPr><xdr:cNvPr id="2" name="Box"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></xdr:spPr></xdr:sp><xdr:clientData/>"#
    )
}

/// `xlsx`, whose sheet `sheet` names the drawing `anchors`.
fn with_drawing(xlsx: Xlsx, sheet: &str, anchors: &str) -> Xlsx {
    with_part(
        xlsx,
        (sheet, DRAWING),
        (drawings::CONTENT_TYPE, &drawings::RELATIONSHIP_TYPE),
        &format!(
            r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">{anchors}</xdr:wsDr>"#
        ),
    )
}

/// A workbook whose sheet `Data` has a shape from row 7 to row 12, its anchor with `attributes`.
fn drawn(attributes: &str) -> Xlsx {
    let anchor = format!(
        "<xdr:twoCellAnchor{attributes}>{ENDS}{}</xdr:twoCellAnchor>",
        shape("")
    );
    let data = data_of(r#"<sheetData/><drawing r:id="rId1"/>"#);
    with_drawing(data, DATA, &anchor)
}

/// The texts of the elements `local` of the part `of`.
fn texts(editor: &WorkbookEditor, of: &str, local: &str) -> Vec<String> {
    locations(&root(editor, of))
        .into_iter()
        .filter(|(_, element)| &*element.name.local == local)
        .map(|(_, element)| child_text(element))
        .collect()
}

/// `xlsx` after one row is inserted before row 3 of `Data`, whatever the validator says of it.
fn inserted_as_it_is(xlsx: Xlsx) -> WorkbookEditor {
    let mut opened = WorkbookEditor::open(xlsx, Validator::new(OfficeVersion::Microsoft365), false);
    let batch = json!([{"op": "insert_rows", "sheet": "Data", "before": 3_i32, "count": 1_i32}]);
    run(&mut opened, &batch, false).unwrap();
    opened
}

/// The control properties `content`, related from the sheet `sheet`.
fn with_control(xlsx: Xlsx, sheet: &str, content: &str) -> Xlsx {
    with_part(
        xlsx,
        (sheet, CONTROL),
        (
            control_properties::CONTENT_TYPE,
            &control_properties::RELATIONSHIP_TYPE,
        ),
        &format!(
            r#"<formControlPr xmlns="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" objectType="Drop" {content}/>"#
        ),
    )
}

#[test]
fn an_anchor_moves_as_it_says() {
    let insert = |attributes: &str, line: i32| {
        let editor = changed(drawn(attributes), "insert_rows", &json!(line), 1);
        assert_eq!(texts(&editor, DRAWING, "rowOff"), ["95250", "7"]);
        assert_eq!(texts(&editor, DRAWING, "col"), ["1", "4"]);
        texts(&editor, DRAWING, "row")
    };
    let one_cell = r#" editAs="oneCell""#;
    assert_eq!(insert("", 3_i32), ["8", "13"]);
    assert_eq!(insert(one_cell, 3_i32), ["8", "13"]);
    assert_eq!(insert(r#" editAs="absolute""#, 3_i32), ["7", "12"]);
    assert_eq!(insert("", 10_i32), ["7", "13"]);
    assert_eq!(insert(r#" editAs="twoCell""#, 10_i32), ["7", "13"]);
    assert_eq!(insert(one_cell, 10_i32), ["7", "12"]);
}

#[test]
fn an_end_whose_line_is_deleted_goes_to_the_next_one() {
    let delete = |attributes: &str, op: &str, line: &Value, count: u32| {
        let editor = changed(drawn(attributes), op, line, count);
        ["row", "rowOff", "col", "colOff"].map(|local| texts(&editor, DRAWING, local).join(" "))
    };
    assert_eq!(
        delete("", "delete_rows", &json!(6_i32), 4),
        ["5 8", "0 7", "1 4", "0 9"]
    );
    assert_eq!(
        delete(r#" editAs="oneCell""#, "delete_rows", &json!(6_i32), 4),
        ["5 10", "0 7", "1 4", "0 9"]
    );
    assert_eq!(
        delete("", "delete_columns", &json!("D"), 2),
        ["7 12", "95250 7", "1 3", "0 0"]
    );
}

#[test]
fn an_end_pushed_off_the_sheet_stops_at_its_last_line() {
    let near = |text: &str| {
        text.replace("<xdr:row>7<", "<xdr:row>1048570<")
            .replace("<xdr:row>12<", "<xdr:row>1048573<")
    };
    let insert = |attributes: &str, count: u32| {
        let anchor = format!(
            "<xdr:twoCellAnchor{attributes}>{}{}</xdr:twoCellAnchor>",
            near(ENDS),
            shape("")
        );
        let control = format!(
            r#"<sheetData/><drawing r:id="rId1"/><oleObjects {CONTROL_NAMESPACES}><oleObject progId="Package" shapeId="1026" r:id="rId9"><objectPr><anchor>{0}</anchor></objectPr></oleObject></oleObjects><controls {CONTROL_NAMESPACES}><control shapeId="1025" r:id="rId9"><controlPr><anchor>{0}</anchor></controlPr></control></controls>"#,
            near(ENDS)
        );
        let xlsx = with_drawing(data_of(&control), DATA, &anchor);
        let mut opened =
            WorkbookEditor::open(xlsx, Validator::new(OfficeVersion::Microsoft365), false);
        let batch =
            json!([{"op": "insert_rows", "sheet": "Data", "before": 3_i32, "count": count}]);
        run(&mut opened, &batch, false).unwrap();
        let held = texts(&opened, DATA, "row");
        assert_eq!(held[..2], held[2..]);
        assert_eq!(texts(&opened, DRAWING, "rowOff"), ["95250", "7"]);
        assert_eq!(texts(&opened, DATA, "rowOff"), ["95250", "7", "95250", "7"]);
        (texts(&opened, DRAWING, "row"), held[..2].to_vec())
    };
    let rows = |from: &str, to: &str| vec![from.to_owned(), to.to_owned()];
    let cut = rows("1048573", "1048575");
    let last = rows("1048575", "1048575");
    for attributes in ["", r#" editAs="oneCell""#] {
        assert_eq!(insert(attributes, 3), (cut.clone(), cut.clone()));
        assert_eq!(insert(attributes, 9), (last.clone(), last.clone()));
    }
}

#[test]
fn an_anchor_of_one_cell_or_none_is_read_in_every_branch() {
    let one = format!(
        r#"<xdr:oneCellAnchor><xdr:from><xdr:col>1</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>4</xdr:row><xdr:rowOff>5</xdr:rowOff></xdr:from><xdr:ext cx="9" cy="9"/>{}</xdr:oneCellAnchor>"#,
        shape("")
    );
    let two = format!("<xdr:twoCellAnchor>{ENDS}{}</xdr:twoCellAnchor>", shape(""));
    let anchors = format!(
        r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><mc:Choice Requires="a14">{two}</mc:Choice><mc:Fallback>{one}</mc:Fallback></mc:AlternateContent><xdr:absoluteAnchor><xdr:pos x="1" y="2"/><xdr:ext cx="9" cy="9"/>{}</xdr:absoluteAnchor>"#,
        shape("")
    );
    let data = data_of(r#"<sheetData/><drawing r:id="rId1"/>"#);
    let editor = inserted_as_it_is(with_drawing(data, DATA, &anchors));
    assert_eq!(texts(&editor, DRAWING, "row"), ["8", "13", "5"]);
    assert_eq!(values(&editor, DRAWING, "pos", "y"), ["2"]);
}

#[test]
fn a_control_and_an_object_move_in_every_branch() {
    // The ends are read in the namespace of drawings and in that of the sheet.
    let ends = ENDS.replace("xdr:from", "from").replace("xdr:to", "to");
    for written in [ENDS, &ends] {
        let anchor = format!(r#"<anchor moveWithCells="1">{written}</anchor>"#);
        let control = format!(
            r#"<control shapeId="1025" r:id="rId1" name="Drop"><controlPr defaultSize="0" macro="" linkedCell="$B$5" listFillRange="Other!$B$5">{anchor}</controlPr></control>"#
        );
        let data = format!(
            r#"<sheetData/><oleObjects {CONTROL_NAMESPACES}><oleObject progId="Package" shapeId="1026" r:id="rId9"><objectPr defaultSize="0" macro="Data!$B$5">{anchor}</objectPr></oleObject></oleObjects><mc:AlternateContent {CONTROL_NAMESPACES}><mc:Choice Requires="x14"><controls>{control}</controls></mc:Choice><mc:Fallback><controls>{control}</controls></mc:Fallback></mc:AlternateContent>"#
        );
        let fields =
            r#"fmlaLink="$B$5" fmlaRange="Data!$B$2:$B$9" fmlaGroup="" fmlaTxbx="Other!$B$5""#;
        let editor = inserted_as_it_is(with_control(data_of(&data), DATA, fields));
        let of = |local: &str, name: &str| values(&editor, DATA, local, name);
        assert_eq!(of("controlPr", "linkedCell"), ["$B$6", "$B$6"]);
        assert_eq!(of("controlPr", "listFillRange"), ["Other!$B$5"; 2]);
        assert_eq!(of("controlPr", "macro"), ["", ""]);
        assert_eq!(of("objectPr", "macro"), ["Data!$B$6"]);
        assert_eq!(
            texts(&editor, DATA, "row"),
            ["8", "13", "8", "13", "8", "13"]
        );
        let held = |name: &str| values(&editor, CONTROL, "formControlPr", name).concat();
        assert_eq!(held("fmlaLink"), "$B$6");
        assert_eq!(held("fmlaRange"), "Data!$B$2:$B$10");
        assert_eq!(held("fmlaGroup"), "");
        assert_eq!(held("fmlaTxbx"), "Other!$B$5");
    }
}

#[test]
fn a_shape_of_another_sheet_keeps_its_anchor() {
    let anchor = format!(
        "<xdr:twoCellAnchor>{ENDS}{}</xdr:twoCellAnchor>",
        shape(r#" textlink="Data!$C$3""#)
    );
    let xlsx = workbook_of(
        SpreadsheetKind::Workbook,
        "<sheetData/>",
        r#"<sheetData/><drawing r:id="rId1"/>"#,
        "",
    );
    let editor = changed(
        with_drawing(xlsx, OTHER, &anchor),
        "insert_rows",
        &json!(3_i32),
        1,
    );
    assert_eq!(values(&editor, DRAWING, "sp", "textlink"), ["Data!$C$4"]);
    assert_eq!(texts(&editor, DRAWING, "row"), ["7", "12"]);
}

#[test]
fn a_camera_picture_reads_the_moved_cells() {
    let camera = r#"<xdr:absoluteAnchor xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"><xdr:pic><a14:cameraTool cellRange="$C$3:$D$9"/></xdr:pic></xdr:absoluteAnchor>"#;
    let own = inserted_as_it_is(with_drawing(workbook(""), DATA, camera));
    assert_eq!(
        values(&own, DRAWING, "cameraTool", "cellRange"),
        ["$C$4:$D$10"]
    );
    let other = inserted_as_it_is(with_drawing(workbook(""), OTHER, camera));
    assert_eq!(
        values(&other, DRAWING, "cameraTool", "cellRange"),
        ["$C$3:$D$9"]
    );
}

#[test]
fn a_vml_shape_that_is_no_note_moves_with_both_its_ends() {
    let content = r#"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:x="urn:schemas-microsoft-com:office:excel"><v:shape id="a"><x:ClientData ObjectType="Drop"><x:Anchor>
    1, 5, 1, 6, 3, 7, 9, 8</x:Anchor><x:FmlaRange>$B$2:$B$9</x:FmlaRange><x:FmlaLink>Other!$B$9</x:FmlaLink><x:FmlaMacro></x:FmlaMacro><x:FmlaPict>=Data!$B$3</x:FmlaPict></x:ClientData></v:shape></xml>"#;
    let kind = (vml_drawing::CONTENT_TYPE, &vml_drawing::RELATIONSHIP_TYPE);
    let data = || data_of(r#"<sheetData/><legacyDrawing r:id="rId1"/>"#);
    let editor = inserted_as_it_is(with_part(data(), (DATA, VML), kind, content));
    assert_eq!(
        texts(&editor, VML, "Anchor"),
        ["\n    1, 5, 1, 6, 3, 7, 10, 8"]
    );
    assert_eq!(texts(&editor, VML, "FmlaRange"), ["$B$2:$B$10"]);
    assert_eq!(texts(&editor, VML, "FmlaLink"), ["Other!$B$9"]);
    assert_eq!(texts(&editor, VML, "FmlaMacro"), [""]);
    assert_eq!(texts(&editor, VML, "FmlaPict"), ["=Data!$B$4"]);

    let deleted = changed(
        with_part(data(), (DATA, VML), kind, content),
        "delete_rows",
        &json!(9_i32),
        2,
    );
    assert_eq!(
        texts(&deleted, VML, "Anchor"),
        ["\n    1, 5, 1, 6, 3, 7, 8, 0"]
    );
}

#[test]
fn the_shapes_of_a_header_stand_on_no_cell() {
    let content = r#"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:x="urn:schemas-microsoft-com:office:excel"><v:shape id="CH"><x:ClientData ObjectType="Pict"><x:Anchor>1, 5, 8, 6, 3, 7, 9, 8</x:Anchor></x:ClientData></v:shape></xml>"#;
    let xlsx = with_part(
        data_of(r#"<sheetData/><legacyDrawingHF r:id="rId1"/>"#),
        (DATA, VML),
        (vml_drawing::CONTENT_TYPE, &vml_drawing::RELATIONSHIP_TYPE),
        content,
    );
    let editor = changed(xlsx, "insert_rows", &json!(1_i32), 1);
    assert_eq!(xml(&editor, VML), content);
}

#[test]
fn a_chart_that_reads_another_sheet_moves_its_frame() {
    let frame = format!(
        r#"<xdr:twoCellAnchor>{ENDS}<xdr:graphicFrame macro=""><xdr:nvGraphicFramePr><xdr:cNvPr id="2" name="Chart"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId1"/></a:graphicData></a:graphic></xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor>"#
    );
    let data = data_of(r#"<sheetData/><drawing r:id="rId1"/>"#);
    let mut xlsx = with_part(
        with_drawing(data, DATA, &frame),
        (DRAWING, CHART),
        (chart::CONTENT_TYPE, &chart::RELATIONSHIP_TYPE),
        r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:f>Other!$B$2:$B$9</c:f></c:numRef></c:val></c:ser><c:axId val="1"/><c:axId val="2"/></c:barChart></c:plotArea></c:chart><c:userShapes r:id="rId1"/></c:chartSpace>"#,
    );
    xlsx = with_part(
        xlsx,
        (CHART, USER_SHAPES),
        (
            chart_drawing::CONTENT_TYPE,
            &chart_drawing::RELATIONSHIP_TYPE,
        ),
        r#"<c:userShapes xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:cdr="http://schemas.openxmlformats.org/drawingml/2006/chartDrawing"><cdr:relSizeAnchor><cdr:sp macro="" textlink="Data!$C$3"/></cdr:relSizeAnchor></c:userShapes>"#,
    );
    let editor = inserted_as_it_is(xlsx);
    assert_eq!(texts(&editor, DRAWING, "row"), ["8", "13"]);
    assert_eq!(texts(&editor, CHART, "f"), ["Other!$B$2:$B$9"]);
    assert_eq!(
        values(&editor, USER_SHAPES, "sp", "textlink"),
        ["Data!$C$4"]
    );
}

#[test]
fn a_formula_of_a_control_that_cannot_be_read_is_refused() {
    let xlsx = with_control(workbook(""), OTHER, r#"fmlaRange="SUM(A2""#);
    let text = refused(xlsx, "insert_rows", &json!(3_i32), 1);
    assert!(
        text.starts_with(&format!(
            "{CONTROL}, in `SUM(A2`, holds a formula that cannot be read"
        )),
        "{text}"
    );
    let shape = r#"<xdr:absoluteAnchor><xdr:sp macro="" textlink="1+"/></xdr:absoluteAnchor>"#;
    let drawing = refused_as_it_is(with_drawing(workbook(""), OTHER, shape));
    assert!(drawing.starts_with(DRAWING), "{drawing}");
}

#[cfg(feature = "strict")]
#[test]
fn an_anchor_of_a_strict_workbook_moves() {
    let bytes = drawn("").to_bytes_strict().unwrap();
    let strict = Xlsx::from_bytes(bytes, OpenOptions::default()).unwrap();
    let editor = changed(strict, "insert_rows", &json!(3_i32), 1);
    assert_eq!(texts(&editor, DRAWING, "row"), ["8", "13"]);
}
