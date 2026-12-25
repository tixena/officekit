#![cfg(feature = "transitional")]

use officekit_xml::packaging::relationship::RelationshipType;
use serde_json::json;

use crate::edit::workbook::lines::tests::{changed, data_of, refused_as_it_is, values, with_part};
use crate::edit::workbook::tests::{DATA, NAMESPACES, OTHER, part, root, sales, workbook_of, xml};
use crate::edit::workbook::{WorkbookEditor, child};
use crate::parts::kinds::SpreadsheetKind;
use crate::parts::{named_sheet_views, single_cell_table_definitions};
use crate::xlsx::Xlsx;

const EXTENSION: &str = r#"<extLst><ext uri="{05C60535-1F16-4fd2-B633-F4F36F0B64E0}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main">"#;

/// The part of the named views of `Data`.
const VIEWS: &str = "/xl/namedSheetViews/namedSheetView1.xml";

/// The extension list of a sheet with one sparkline that reads `text`, in `C2`.
fn sparkline(text: &str) -> String {
    format!(
        "{EXTENSION}<x14:sparklineGroups><x14:sparklineGroup><x14:colorSeries rgb=\"FF376092\"/><x14:sparklines><x14:sparkline><xm:f>{text}</xm:f><xm:sqref>C2</xm:sqref></x14:sparkline></x14:sparklines></x14:sparklineGroup></x14:sparklineGroups></ext></extLst>"
    )
}

fn filtered(editor: &WorkbookEditor, name: &str) -> [Vec<String>; 2] {
    [
        values(editor, name, "autoFilter", "ref"),
        values(editor, name, "filterColumn", "colId"),
    ]
}

#[test]
fn a_filter_counts_its_columns_from_its_first() {
    let of = || {
        data_of(
            r#"<sheetData/><autoFilter ref="A1:D9"><filterColumn colId="2"><filters><filter val="1"/></filters></filterColumn></autoFilter>"#,
        )
    };
    let strings =
        |texts: &[&str]| -> Vec<String> { texts.iter().map(|text| (*text).to_owned()).collect() };
    for (op, line, range, ids) in [
        ("insert_columns", "B", "A1:E9", strings(&["3"])),
        ("insert_columns", "A", "B1:E9", strings(&["2"])),
        ("insert_columns", "D", "A1:E9", strings(&["2"])),
        ("delete_columns", "C", "A1:C9", strings(&[])),
        ("delete_columns", "A", "A1:C9", strings(&["1"])),
    ] {
        let editor = changed(of(), op, &json!(line), 1);
        assert_eq!(
            filtered(&editor, DATA),
            [strings(&[range]), ids],
            "{op} {line}"
        );
    }
    let gone = changed(of(), "delete_rows", &json!(1_i32), 9);
    assert!(!xml(&gone, DATA).contains("autoFilter"));
}

#[test]
fn a_sparkline_moves_or_goes_with_its_empty_parents() {
    let of = || data_of(&format!("<sheetData/>{}", sparkline("Data!B2:B10")));
    let inserted = xml(&changed(of(), "insert_rows", &json!(2_i32), 1), DATA);
    assert!(inserted.contains("<xm:f>Data!B3:B11</xm:f><xm:sqref>C3</xm:sqref>"));
    let deleted = xml(&changed(of(), "delete_rows", &json!(2_i32), 1), DATA);
    assert!(!deleted.contains("extLst"), "{deleted}");
}

#[test]
fn a_sparkline_of_another_sheet_reads_the_moved_cells() {
    let of = |text: &str| {
        let other = format!("<sheetData/>{}", sparkline(text));
        workbook_of(SpreadsheetKind::Workbook, "<sheetData/>", &other, "")
    };
    let editor = changed(of("Data!B2:B10"), "insert_rows", &json!(2_i32), 1);
    assert!(xml(&editor, OTHER).contains("<xm:f>Data!B3:B11</xm:f><xm:sqref>C2</xm:sqref>"));
    let unread = refused_as_it_is(of("Data!B2:"));
    assert!(
        unread.starts_with("Other, in `Data!B2:`, holds a formula that cannot be read"),
        "{unread}"
    );
}

#[test]
fn an_extension_with_no_type_moves_too() {
    let of = || {
        data_of(
            r#"<sheetData/><extLst><ext uri="{0}" xmlns:n="urn:new" xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><n:list><n:item><xm:f>B5</xm:f><xm:sqref>A5 C7:C8</xm:sqref></n:item></n:list></ext></extLst>"#,
        )
    };
    let editor = changed(of(), "delete_rows", &json!(5_i32), 1);
    assert!(xml(&editor, DATA).contains("<xm:f>#REF!</xm:f><xm:sqref>C6:C7</xm:sqref>"));
}

#[test]
fn an_element_with_no_cell_left_goes_with_its_empty_parent() {
    let content = concat!(
        r#"<sheetPr syncRef="B6"/><sheetData/>"#,
        r#"<protectedRanges><protectedRange sqref="B6" name="p"/></protectedRanges>"#,
        r#"<scenarios current="1" show="2" sqref="B9"><scenario name="a" count="1"><inputCells r="C6" val="1"/></scenario>"#,
        r#"<scenario name="b" count="2"><inputCells r="B6" val="1"/><inputCells r="B8" val="2"/></scenario>"#,
        r#"<scenario name="c" count="1"><inputCells r="B7" val="1"/></scenario></scenarios>"#,
        r#"<cellWatches><cellWatch r="A6"/><cellWatch r="A7"/></cellWatches>"#,
        r#"<ignoredErrors><ignoredError sqref="A6:B6 D8" numberStoredAsText="1"/></ignoredErrors>"#,
        r#"<webPublishItems count="1"><webPublishItem id="1" divId="d" sourceType="range" sourceRef="A6:C6" destinationFile="f"/></webPublishItems>"#,
    );
    let editor = changed(data_of(content), "delete_rows", &json!(6_i32), 1);
    let sheet = xml(&editor, DATA);
    assert!(!sheet.contains("protectedRange"), "{sheet}");
    assert!(!sheet.contains("webPublish"), "{sheet}");
    assert_eq!(values(&editor, DATA, "sheetPr", "syncRef"), ["B6"]);
    assert_eq!(values(&editor, DATA, "scenarios", "sqref"), ["B8"]);
    assert_eq!(values(&editor, DATA, "scenarios", "current"), ["0"]);
    assert_eq!(values(&editor, DATA, "scenarios", "show"), ["1"]);
    assert_eq!(values(&editor, DATA, "scenario", "name"), ["b", "c"]);
    assert_eq!(values(&editor, DATA, "scenario", "count"), ["1", "1"]);
    assert_eq!(values(&editor, DATA, "inputCells", "r"), ["B7", "B6"]);
    assert_eq!(values(&editor, DATA, "cellWatch", "r"), ["A6"]);
    assert_eq!(values(&editor, DATA, "ignoredError", "sqref"), ["D7"]);
}

#[test]
fn scenarios_whose_result_cells_are_deleted_stay() {
    let content = concat!(
        r#"<sheetData/><scenarios current="1" show="0" sqref="B6 C6:D6"><scenario name="a" count="1"><inputCells r="B2" val="1"/></scenario>"#,
        r#"<scenario name="b" count="1"><inputCells r="B8" val="2"/></scenario></scenarios>"#,
    );
    let editor = changed(data_of(content), "delete_rows", &json!(6_i32), 1);
    assert_eq!(values(&editor, DATA, "scenario", "name"), ["a", "b"]);
    assert_eq!(values(&editor, DATA, "inputCells", "r"), ["B2", "B7"]);
    assert_eq!(values(&editor, DATA, "scenarios", "sqref"), [""; 0]);
    assert_eq!(values(&editor, DATA, "scenarios", "current"), ["1"]);
}

#[test]
fn a_custom_view_moves_as_a_view_does() {
    let content = concat!(
        r#"<sheetData/><customSheetViews><customSheetView guid="{B1C1A1F0-0000-4000-8000-000000000001}" topLeftCell="A4">"#,
        r#"<pane ySplit="1" topLeftCell="A9" activePane="bottomLeft" state="frozen"/><selection pane="bottomLeft" activeCell="B6" sqref="B6"/>"#,
        r#"<rowBreaks count="1" manualBreakCount="1"><brk id="5" max="16383" man="1"/></rowBreaks>"#,
        r#"<autoFilter ref="A3:D9"/></customSheetView></customSheetViews>"#,
    );
    let editor = changed(data_of(content), "insert_rows", &json!(3_i32), 1);
    let read = |local: &str, name: &str| values(&editor, DATA, local, name).concat();
    assert_eq!(read("customSheetView", "topLeftCell"), "A5");
    assert_eq!(read("pane", "topLeftCell"), "A10");
    assert_eq!(read("selection", "activeCell"), "B7");
    assert_eq!(read("selection", "sqref"), "B7");
    assert_eq!(read("brk", "id"), "6");
    assert_eq!(read("autoFilter", "ref"), "A4:D10");
}

#[test]
fn a_consolidation_reads_the_moved_cells() {
    let other = r#"<sheetData/><dataConsolidate><dataRefs count="3"><dataRef ref="A2:B9" sheet="data"/><dataRef ref="A2:B9" sheet="Other"/><dataRef ref="C2:D2" sheet="Data"/></dataRefs></dataConsolidate>"#;
    let of = || workbook_of(SpreadsheetKind::Workbook, "<sheetData/>", other, "");
    let inserted = changed(of(), "insert_rows", &json!(2_i32), 1);
    assert_eq!(
        values(&inserted, OTHER, "dataRef", "ref"),
        ["A3:B10", "A2:B9", "C3:D3"]
    );
    let deleted = changed(of(), "delete_rows", &json!(2_i32), 1);
    assert_eq!(
        values(&deleted, OTHER, "dataRef", "ref"),
        ["A2:B8", "A2:B9"]
    );
    assert_eq!(values(&deleted, OTHER, "dataRefs", "count"), ["2"]);
}

fn with_held(name: &str, content_type: &str, kind: &RelationshipType, content: &str) -> Xlsx {
    with_part(
        data_of("<sheetData/>"),
        (DATA, name),
        (content_type, kind),
        content,
    )
}

#[test]
fn a_single_cell_table_moves_and_its_part_goes_with_the_last() {
    let name = "/xl/tables/tableSingleCells1.xml";
    let of = || {
        with_held(
            name,
            single_cell_table_definitions::CONTENT_TYPE,
            &single_cell_table_definitions::RELATIONSHIP_TYPE,
            &format!(
                r#"<singleXmlCells {NAMESPACES}><singleXmlCell id="1" r="B6" connectionId="0"><xmlCellPr id="1" uniqueName="u"><xmlPr mapId="1" xpath="/a" xmlDataType="string"/></xmlCellPr></singleXmlCell></singleXmlCells>"#
            ),
        )
    };
    let moved = changed(of(), "insert_rows", &json!(2_i32), 1);
    assert_eq!(values(&moved, name, "singleXmlCell", "r"), ["B7"]);
    let gone = changed(of(), "delete_rows", &json!(6_i32), 1);
    assert!(!gone.xlsx().package().contains(&part(name)));
}

#[test]
fn a_named_view_counts_its_columns_as_a_filter_does() {
    let name = "/xl/namedSheetViews/namedSheetView1.xml";
    let columns = |first: u32, second: u32| {
        format!(
            r#"<columnFilter colId="{first}"><filter colId="{first}"><x:filters><x:filter val="1"/></x:filters></filter></columnFilter><columnFilter colId="{second}"><filter colId="{second}"/></columnFilter><sortRules><sortRule colId="{second}"><sortCondition ref="D2:D9"/></sortRule></sortRules>"#
        )
    };
    let of = || {
        with_held(
            name,
            named_sheet_views::CONTENT_TYPE,
            &named_sheet_views::RELATIONSHIP_TYPE,
            &format!(
                r#"<namedSheetViews xmlns="http://schemas.microsoft.com/office/spreadsheetml/2019/namedsheetviews" xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><namedSheetView name="v" id="{{B1C1A1F0-0000-4000-8000-000000000001}}"><nsvFilter filterId="{{B1C1A1F0-0000-4000-8000-000000000002}}" ref="B1:D9">{}</nsvFilter></namedSheetView></namedSheetViews>"#,
                columns(1, 2)
            ),
        )
    };
    let read = |editor: &WorkbookEditor| {
        [
            values(editor, name, "nsvFilter", "ref"),
            values(editor, name, "columnFilter", "colId"),
            values(editor, name, "filter", "colId"),
            values(editor, name, "sortRule", "colId"),
            values(editor, name, "sortCondition", "ref"),
        ]
        .map(|found| found.join(" "))
    };
    let inserted = changed(of(), "insert_columns", &json!("D"), 1);
    assert_eq!(read(&inserted), ["B1:E9", "1 3", "1 3", "3", "E2:E9"]);
    let deleted = changed(of(), "delete_columns", &json!("C"), 1);
    assert_eq!(read(&deleted), ["B1:C9", "1", "1", "1", "C2:C9"]);
    let before = changed(of(), "delete_columns", &json!("A"), 1);
    assert_eq!(read(&before), ["A1:C9", "1 2", "1 2", "2", "C2:C9"]);
}

/// The workbook of [`sales`] with a named view that filters its table.
fn viewed() -> Xlsx {
    with_part(
        sales(),
        (DATA, VIEWS),
        (
            named_sheet_views::CONTENT_TYPE,
            &named_sheet_views::RELATIONSHIP_TYPE,
        ),
        r#"<namedSheetViews xmlns="http://schemas.microsoft.com/office/spreadsheetml/2019/namedsheetviews"><namedSheetView name="v" id="{B1C1A1F0-0000-4000-8000-000000000001}"><nsvFilter filterId="{B1C1A1F0-0000-4000-8000-000000000002}" tableId="1"><columnFilter colId="0"/><columnFilter colId="2"/></nsvFilter></namedSheetView></namedSheetViews>"#,
    )
}

#[test]
fn a_named_view_of_a_table_counts_from_the_table() {
    let editor = changed(viewed(), "insert_columns", &json!("B"), 1);
    assert_eq!(values(&editor, VIEWS, "columnFilter", "colId"), ["0", "3"]);
}

#[test]
fn a_named_view_loses_its_filter_of_a_deleted_table() {
    let editor = changed(viewed(), "delete_columns", &json!("A"), 3);
    assert_eq!(values(&editor, VIEWS, "nsvFilter", "tableId").concat(), "");
    assert_eq!(values(&editor, VIEWS, "namedSheetView", "name"), ["v"]);
}

#[test]
fn what_names_no_moved_cell_stays() {
    let content = r#"<sheetData/><protectedRanges><protectedRange sqref="A1:XFD1048576" name="p"/></protectedRanges><autoFilter ref="A1:B2"/>"#;
    let editor = changed(data_of(content), "insert_rows", &json!(9_i32), 1);
    let sheet = root(&editor, DATA);
    assert!(child(&sheet, "protectedRanges").is_some());
    assert!(xml(&editor, DATA).contains(content.trim_start_matches("<sheetData/>")));
}
