#![cfg(feature = "transitional")]

use officekit_xml::name::OfficeVersion;
#[cfg(feature = "strict")]
use officekit_xml::packaging::package::OpenOptions;
use officekit_xml::packaging::relationship::RelationshipType;
use officekit_xml::ready::ready_now;
use os_shim::mock::MemorySystem;
use serde_json::{Value, json};

use crate::edit::text::child_text;
use crate::edit::tree::{attribute, locations};
use crate::edit::workbook::tests::{
    DATA, MAIN, NAMESPACES, OTHER, STRINGS, editor, formula, has_chain, part, put, refusal, relate,
    root, run, sales, value, with_chain, with_strings, workbook, workbook_of, xml,
};
use crate::edit::workbook::{WorkbookEditor, WorkbookOperation};
use crate::edit::{Applied, EditError};
use crate::parts::kinds::SpreadsheetKind;
use crate::parts::{
    chart, chartsheet, control_properties, drawings, extended_chart, pivot_table,
    pivot_table_cache_definition, spreadsheet_comments, table_definition, vml_drawing, worksheet,
    worksheet_sort_map,
};
use crate::validation::validator::Validator;
use crate::xlsx::Xlsx;
use crate::xlsx::formula::shift::{Axis, Edit};
use crate::xlsx::reference::{LAST_COLUMN, LAST_ROW};

const CACHE: &str = "/xl/pivotCache/pivotCacheDefinition1.xml";
const CHART: &str = "/xl/charts/chart1.xml";
const DRAWING: &str = "/xl/drawings/drawing1.xml";

/// The cell at `column` and `row` of the shared formula `text` over rows 3 to 10.
fn shared_cell(column: &str, row: u32, group: usize, text: &str) -> String {
    let held = if row == 3 {
        format!(r#"<f t="shared" ref="{column}3:{column}10" si="{group}">{text}</f>"#)
    } else {
        format!(r#"<f t="shared" si="{group}"/>"#)
    };
    format!(r#"<c r="{column}{row}">{held}<v>0</v></c>"#)
}

/// Rows 1 to 12 with numbers in B, and shared formulas over rows 3 to 10 of C, D and E.
fn shared_rows() -> String {
    let texts = [("C", "B2*2"), ("D", "SUM(B1:B3)"), ("E", "E2+B3")];
    let rows: Vec<String> = (1..=12)
        .map(|row| {
            let formulas: Vec<String> = texts
                .iter()
                .enumerate()
                .filter(|_| (3..=10).contains(&row))
                .map(|(group, (column, text))| shared_cell(column, row, group, text))
                .collect();
            format!(
                r#"<row r="{row}" spans="2:5"><c r="B{row}"><v>{}</v></c>{}</row>"#,
                row * 10,
                formulas.concat()
            )
        })
        .collect();
    rows.concat()
}

/// A workbook with sums over `Data` in `Data`, in `Other` and in the name `Total`, a merged range
/// and a hyperlink.
fn sums() -> Xlsx {
    let data = concat!(
        r#"<dimension ref="B1:G5"/><sheetData>"#,
        r#"<row r="1"><c r="E1"><f>$B$2</f><v>0</v></c></row>"#,
        r#"<row r="2" ht="30" customHeight="1"><c r="B2"><v>1</v></c><c r="C2"><v>2</v></c><c r="D2"><f>B2*C2</f><v>0</v></c></row>"#,
        r#"<row r="3" ht="40" customHeight="1"><c r="B3"><v>3</v></c><c r="C3"><v>4</v></c><c r="D3"><f>B3*C3</f><v>0</v></c></row>"#,
        r#"<row r="4"><c r="B4"><v>5</v></c><c r="C4"><v>6</v></c><c r="D4"><f>B4*C4</f><v>0</v></c></row>"#,
        r#"<row r="5"><c r="D5"><f>SUM(D2:D4)</f><v>0</v></c></row></sheetData>"#,
        r#"<mergeCells count="1"><mergeCell ref="F1:G2"/></mergeCells>"#,
        r##"<hyperlinks><hyperlink ref="F4" location="Other!A1"/></hyperlinks>"##,
    );
    let other = concat!(
        r#"<sheetData><row r="1"><c r="A1"><f>SUM(Data!D2:D4)</f><v>0</v></c>"#,
        r#"<c r="B1"><f>Data!$C$3</f><v>0</v></c>"#,
        r#"<c r="C1"><f>sum( D2:D4 )&amp;"Data!C3"</f><v>0</v></c></row></sheetData>"#,
        r#"<hyperlinks><hyperlink ref="A1" location="Data!C3"/><hyperlink ref="B1" location="see: here"/></hyperlinks>"#,
    );
    workbook_of(
        SpreadsheetKind::Workbook,
        data,
        other,
        r#"<definedNames><definedName name="Total">Data!$D$5</definedName></definedNames>"#,
    )
}

fn data_of(content: &str) -> Xlsx {
    workbook_of(SpreadsheetKind::Workbook, content, "<sheetData/>", "")
}

/// The operation `op` on `Data`, from `line` on.
fn operation(op: &str, line: &Value, count: u32) -> Value {
    let key = if op.starts_with("insert") {
        "before"
    } else {
        "at"
    };
    json!({"op": op, "sheet": "Data", key: line, "count": count})
}

fn change(editor: &mut WorkbookEditor, op: &str, line: &Value, count: u32) -> Applied {
    let applied = run(editor, &json!([operation(op, line, count)]), false).unwrap();
    assert_eq!(editor.findings(), []);
    applied
}

/// `xlsx` after one operation on `Data`.
fn changed(xlsx: Xlsx, op: &str, line: &Value, count: u32) -> WorkbookEditor {
    let mut opened = editor(xlsx);
    change(&mut opened, op, line, count);
    opened
}

fn refused(xlsx: Xlsx, op: &str, line: &Value, count: u32) -> String {
    refusal(&mut editor(xlsx), &operation(op, line, count))
}

/// The values of the attribute `name` of the elements `local` of the part `of`, in order.
fn values(editor: &WorkbookEditor, of: &str, local: &str, name: &str) -> Vec<String> {
    locations(&root(editor, of))
        .into_iter()
        .filter(|(_, element)| &*element.name.local == local)
        .filter_map(|(_, element)| attribute(element, "", name).map(str::to_owned))
        .collect()
}

fn assert_formulas(editor: &WorkbookEditor, of: &str, expected: &[(&str, &str)]) {
    for (reference, text) in expected {
        assert_eq!(
            formula(editor, of, reference).as_deref(),
            Some(*text),
            "{reference}"
        );
    }
}

fn total(editor: &WorkbookEditor) -> String {
    let main = xml(editor, MAIN);
    let (_, rest) = main.split_once(r#"name="Total">"#).unwrap();
    rest.split_once('<').unwrap().0.to_owned()
}

/// `xlsx` with the part `name`, whose XML is `content`, related from `source`.
fn with_part(
    mut xlsx: Xlsx,
    (source, name): (&str, &str),
    (content_type, kind): (&str, &RelationshipType),
    content: &str,
) -> Xlsx {
    xlsx.package_mut()
        .set_part_bytes(&part(name), content_type, content.as_bytes())
        .unwrap();
    relate(&mut xlsx, source, name, kind);
    xlsx
}

/// A workbook with a chart sheet whose chart reads `text`.
fn with_chart(text: &str) -> Xlsx {
    let sheet = "/xl/chartsheets/sheet1.xml";
    let mut xlsx = workbook(r#"<row r="2"><c r="B2"><v>1</v></c></row>"#);
    xlsx = with_part(
        xlsx,
        (MAIN, sheet),
        (chartsheet::CONTENT_TYPE, &chartsheet::RELATIONSHIP_TYPE),
        &format!(
            r#"<chartsheet {NAMESPACES}><sheetViews><sheetView workbookViewId="0"/></sheetViews><drawing r:id="rId1"/></chartsheet>"#
        ),
    );
    xlsx = with_part(
        xlsx,
        (sheet, DRAWING),
        (drawings::CONTENT_TYPE, &drawings::RELATIONSHIP_TYPE),
        r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"/>"#,
    );
    xlsx = with_part(
        xlsx,
        (DRAWING, CHART),
        (chart::CONTENT_TYPE, &chart::RELATIONSHIP_TYPE),
        &format!(
            r#"<c:chartSpace xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart><c:plotArea><c:barChart><c:barDir val="col"/><c:ser><c:idx val="0"/><c:order val="0"/><c:val><c:numRef><c:f>{text}</c:f></c:numRef></c:val></c:ser><c:axId val="1"/><c:axId val="2"/></c:barChart></c:plotArea></c:chart></c:chartSpace>"#
        ),
    );
    put(
        &mut xlsx,
        MAIN,
        SpreadsheetKind::Workbook.main_content_type(),
        "workbook",
        r#"<sheets><sheet name="Data" sheetId="1" r:id="rId1"/><sheet name="Other" sheetId="2" r:id="rId2"/><sheet name="Chart" sheetId="3" r:id="rId3"/></sheets>"#,
    );
    xlsx
}

/// The refusal of an insert before row 4 of `Data` by `xlsx`, whatever the validator says of it.
fn refused_as_it_is(xlsx: Xlsx) -> String {
    let mut opened = WorkbookEditor::open(xlsx, Validator::new(OfficeVersion::Microsoft365), false);
    refusal(&mut opened, &operation("insert_rows", &json!(4_i32), 1))
}

#[test]
fn a_row_inserted_inside_a_sum_grows_it() {
    let mut editor = editor(Xlsx::new(SpreadsheetKind::Workbook).unwrap());
    let batch = WorkbookOperation::batch_from_json(&json!([
        {"op": "set_cells", "at": "Sheet1!A1", "values": [[1_i32, {"formula": "SUM(A1:A3)"}], [2_i32], [3_i32]]},
        {"op": "insert_rows", "sheet": "Sheet1", "before": 2_i32, "count": 1_i32},
        {"op": "set_cells", "at": "Sheet1!A2", "values": [[10_i32]]},
    ]))
    .unwrap();
    ready_now(editor.apply(&MemorySystem::new(), &batch, false)).unwrap();
    let xlsx = editor.into_xlsx();
    let sheet_part = xlsx.sheets().unwrap()[0].part.clone();
    let sheet = worksheet::load(xlsx.package(), &sheet_part, xlsx.options()).unwrap();
    let rows = &sheet.sheet_data.row;
    let b1 = &rows[0].cell[1];
    assert_eq!(
        b1.formula_f.as_deref().map(|held| &*held.value),
        Some("SUM(A1:A4)")
    );
    assert_eq!(b1.value.as_deref().map(|stored| &*stored.value), Some("16"));
    let numbers: Vec<_> = rows.iter().filter_map(|row| row.r.as_deref()).collect();
    assert_eq!(numbers, ["1", "2", "3", "4"]);
}

#[test]
fn an_inserted_row_moves_every_reference() {
    let mut editor = editor(sums());
    let applied = change(&mut editor, "insert_rows", &json!(3_i32), 1);
    let addresses: Vec<String> = applied.changed.iter().map(ToString::to_string).collect();
    assert_eq!(
        addresses,
        ["/xl/worksheets/sheet1.xml /worksheet[1]/sheetData[1]"]
    );
    assert_formulas(
        &editor,
        DATA,
        &[
            ("E1", "$B$2"),
            ("D2", "B2*C2"),
            ("D4", "B4*C4"),
            ("D6", "SUM(D2:D5)"),
        ],
    );
    assert_formulas(
        &editor,
        OTHER,
        &[("A1", "SUM(Data!D2:D5)"), ("B1", "Data!$C$4")],
    );
    assert_eq!(total(&editor), "Data!$D$6");
    assert_eq!(value(&editor, "D6").as_deref(), Some("44"));
    assert_eq!(values(&editor, DATA, "row", "r"), ["1", "2", "4", "5", "6"]);
    assert_eq!(values(&editor, DATA, "row", "ht"), ["30", "40"]);
    assert_eq!(values(&editor, DATA, "hyperlink", "ref"), ["F5"]);
    assert_eq!(values(&editor, DATA, "mergeCell", "ref"), ["F1:G2"]);
    assert_eq!(values(&editor, DATA, "dimension", "ref"), ["B1:G6"]);
    assert_eq!(
        values(&editor, OTHER, "hyperlink", "location"),
        ["Data!C4", "see: here"]
    );
}

#[test]
fn a_deleted_row_moves_every_reference() {
    let editor = changed(sums(), "delete_rows", &json!(4_i32), 1);
    assert_formulas(&editor, DATA, &[("D4", "SUM(D2:D3)")]);
    assert_formulas(&editor, OTHER, &[("A1", "SUM(Data!D2:D3)")]);
    assert_eq!(total(&editor), "Data!$D$4");
    assert!(!xml(&editor, DATA).contains("hyperlink"));
    assert_eq!(value(&editor, "D4").as_deref(), Some("14"));
}

#[test]
fn an_inserted_column_moves_every_reference() {
    let editor = changed(sums(), "insert_columns", &json!("C"), 1);
    assert_formulas(&editor, DATA, &[("E2", "B2*D2"), ("F1", "$B$2")]);
    assert_formulas(
        &editor,
        OTHER,
        &[("A1", "SUM(Data!E2:E4)"), ("B1", "Data!$D$3")],
    );
    assert_eq!(total(&editor), "Data!$E$5");
    assert_eq!(values(&editor, DATA, "mergeCell", "ref"), ["G1:H2"]);
    assert_eq!(values(&editor, DATA, "hyperlink", "ref"), ["G4"]);
}

#[test]
fn a_deleted_column_leaves_ref_errors() {
    let editor = changed(sums(), "delete_columns", &json!("D"), 1);
    assert_formulas(&editor, OTHER, &[("A1", "SUM(Data!#REF!)")]);
    assert_eq!(total(&editor), "Data!#REF!");
    assert_eq!(values(&editor, DATA, "mergeCell", "ref"), ["E1:F2"]);
    assert_eq!(values(&editor, DATA, "hyperlink", "ref"), ["E4"]);
    assert_eq!(formula(&editor, DATA, "D1").as_deref(), Some("$B$2"));
}

#[test]
fn a_formula_of_another_sheet_alone_keeps_its_text() {
    let editor = changed(sums(), "insert_rows", &json!(1_i32), 2);
    assert!(xml(&editor, OTHER).contains(r#"<f>sum( D2:D4 )&amp;"Data!C3"</f>"#));
}

#[test]
fn a_cut_shared_formula_keeps_its_largest_group() {
    let inserted = changed(workbook(&shared_rows()), "insert_rows", &json!(6_i32), 1);
    assert_eq!(
        values(&inserted, DATA, "f", "ref"),
        ["C3:C11", "D3:D11", "E3:E11"]
    );
    assert_formulas(
        &inserted,
        DATA,
        &[
            ("C3", "B2*2"),
            ("C5", ""),
            ("C7", "B5*2"),
            ("C8", ""),
            ("D3", "SUM(B1:B3)"),
            ("D7", "SUM(B4:B7)"),
            ("D8", "SUM(B5:B8)"),
            ("D9", ""),
            ("E3", "E2+B3"),
            ("E7", "E5+B7"),
        ],
    );
    let ordinary = r#"<c r="C7"><f>B5*2</f><v>100</v></c>"#;
    assert!(xml(&inserted, DATA).contains(ordinary));
    assert_eq!(value(&inserted, "C11").as_deref(), Some("180"));

    let deleted = changed(workbook(&shared_rows()), "delete_rows", &json!(6_i32), 1);
    assert_eq!(
        values(&deleted, DATA, "f", "ref"),
        ["C3:C9", "D3:D9", "E3:E9"]
    );
    assert_formulas(
        &deleted,
        DATA,
        &[
            ("C6", "#REF!*2"),
            ("D6", "SUM(B5:B6)"),
            ("D7", "SUM(B6:B7)"),
            ("E6", "#REF!+B6"),
        ],
    );
}

#[test]
fn a_deleted_definition_passes_to_the_next_cell() {
    let editor = changed(workbook(&shared_rows()), "delete_rows", &json!(3_i32), 1);
    assert_eq!(values(&editor, DATA, "f", "ref")[0], "C4:C9");
    assert_formulas(
        &editor,
        DATA,
        &[("C3", "#REF!*2"), ("C4", "B3*2"), ("C5", "")],
    );
}

#[test]
fn a_shared_formula_left_with_one_cell_is_ordinary() {
    let editor = changed(workbook(&shared_rows()), "delete_rows", &json!(4_i32), 7);
    assert_eq!(values(&editor, DATA, "f", "t"), [""; 0]);
    assert_formulas(&editor, DATA, &[("C3", "B2*2")]);
}

#[test]
fn a_shared_formula_of_another_sheet_reads_the_same_rows() {
    let rows: Vec<String> = (3..=10)
        .map(|row| {
            let held = shared_cell("C", row, 0, "Data!B2*2");
            format!(r#"<row r="{row}">{held}</row>"#)
        })
        .collect();
    let other = format!("<sheetData>{}</sheetData>", rows.concat());
    let data = format!("<sheetData>{}</sheetData>", shared_rows());
    let xlsx = workbook_of(SpreadsheetKind::Workbook, &data, &other, "");
    let editor = changed(xlsx, "insert_rows", &json!(6_i32), 1);
    // C7 to C10 read rows 7 to 10 of Data, C3 to C6 rows 2 to 5: two groups of four.
    assert_eq!(values(&editor, OTHER, "f", "ref"), ["C3:C6"]);
    assert_formulas(
        &editor,
        OTHER,
        &[
            ("C3", "Data!B2*2"),
            ("C6", ""),
            ("C7", "Data!B7*2"),
            ("C10", "Data!B10*2"),
        ],
    );
    let sheet = root(&editor, OTHER);
    let stored: Vec<String> = locations(&sheet)
        .into_iter()
        .filter(|(_, element)| &*element.name.local == "v")
        .map(|(_, element)| child_text(element))
        .collect();
    assert_eq!(
        stored,
        ["40", "60", "80", "100", "120", "140", "160", "180"]
    );
}

#[test]
fn a_reference_at_the_last_row_falls_off_or_stays() {
    let other = r#"<sheetData><row r="1"><c r="A1"><f>Data!B1048576</f><v>0</v></c><c r="B1"><f>SUM(Data!B2:B1048576)</f><v>0</v></c></row></sheetData>"#;
    let of = || workbook_of(SpreadsheetKind::Workbook, "<sheetData/>", other, "");
    let whole = ("B1", "SUM(Data!B2:B1048576)");
    let inserted = changed(of(), "insert_rows", &json!(6_i32), 1);
    assert_formulas(&inserted, OTHER, &[("A1", "Data!#REF!"), whole]);
    let deleted = changed(of(), "delete_rows", &json!(6_i32), 1);
    assert_formulas(&deleted, OTHER, &[("A1", "Data!B1048575"), whole]);
}

#[test]
fn a_merged_range_left_with_one_cell_or_none_goes() {
    let of = || {
        data_of(
            r#"<sheetData/><mergeCells count="3"><mergeCell ref="A1:B1"/><mergeCell ref="A5:B6"/><mergeCell ref="A8:C9"/></mergeCells>"#,
        )
    };
    let columns = changed(of(), "delete_columns", &json!("B"), 1);
    assert_eq!(
        values(&columns, DATA, "mergeCell", "ref"),
        ["A5:A6", "A8:B9"]
    );
    assert_eq!(values(&columns, DATA, "mergeCells", "count"), ["2"]);
    let rows = changed(of(), "delete_rows", &json!(5_i32), 2);
    assert_eq!(values(&rows, DATA, "mergeCell", "ref"), ["A1:B1", "A6:C7"]);
    let one = data_of(r#"<sheetData/><mergeCells count="1"><mergeCell ref="A1:B1"/></mergeCells>"#);
    assert!(!xml(&changed(one, "delete_columns", &json!("B"), 1), DATA).contains("mergeCells"));
}

#[test]
fn column_ranges_shift_and_split() {
    let of = |ranges: &str| {
        data_of(&format!(
            r#"<cols>{ranges}</cols><sheetData><row r="1" spans="1:3"><c r="A1"><v>1</v></c></row></sheetData>"#
        ))
    };
    let lines = |editor: &WorkbookEditor| {
        values(editor, DATA, "col", "min")
            .into_iter()
            .zip(values(editor, DATA, "col", "max"))
            .collect::<Vec<_>>()
    };
    let pair = |min: &str, max: &str| (min.to_owned(), max.to_owned());
    let wide = r#"<col min="2" max="5" width="20" customWidth="1"/>"#;
    let split = changed(of(wide), "insert_columns", &json!("D"), 1);
    assert_eq!(lines(&split), [pair("2", "3"), pair("5", "6")]);
    assert_eq!(values(&split, DATA, "col", "width"), ["20", "20"]);
    assert!(!xml(&split, DATA).contains("spans"));

    let narrow = changed(of(wide), "delete_columns", &json!("D"), 3);
    assert_eq!(lines(&narrow), [pair("2", "3")]);
    let gone = changed(of(wide), "delete_columns", &json!("B"), 4);
    assert!(!xml(&gone, DATA).contains("<cols"));
    let edge = changed(
        of(r#"<col min="1" max="16384" width="9"/>"#),
        "insert_columns",
        &json!("A"),
        2,
    );
    assert_eq!(lines(&edge), [pair("3", "16384")]);
}

#[test]
fn a_view_whose_cells_are_deleted_takes_the_first_cell_left() {
    let of = |views: &str| {
        data_of(&format!(
            r#"<sheetViews><sheetView workbookViewId="0" topLeftCell="A5">{views}</sheetView></sheetViews><sheetData/>"#
        ))
    };
    let one = changed(
        of(
            r#"<pane ySplit="1" topLeftCell="A9" activePane="bottomLeft" state="frozen"/><selection pane="bottomLeft" activeCell="B6" sqref="B6"/>"#,
        ),
        "delete_rows",
        &json!(6_i32),
        1,
    );
    assert_eq!(values(&one, DATA, "selection", "activeCell"), ["B6"]);
    assert_eq!(values(&one, DATA, "selection", "sqref"), ["B6"]);
    assert_eq!(values(&one, DATA, "pane", "topLeftCell"), ["A8"]);
    assert_eq!(values(&one, DATA, "sheetView", "topLeftCell"), ["A5"]);

    let several = changed(
        of(r#"<selection activeCell="D9" activeCellId="2" sqref="A1 B6:C6 D8:D9"/>"#),
        "delete_rows",
        &json!(6_i32),
        1,
    );
    assert_eq!(values(&several, DATA, "selection", "sqref"), ["A1 D7:D8"]);
    assert_eq!(values(&several, DATA, "selection", "activeCell"), ["D8"]);
    assert_eq!(values(&several, DATA, "selection", "activeCellId"), ["1"]);

    let columns = changed(
        of(r#"<selection activeCell="C1" sqref="C1:C1048576"/>"#),
        "insert_columns",
        &json!("B"),
        1,
    );
    assert_eq!(
        values(&columns, DATA, "selection", "sqref"),
        ["D1:D1048576"]
    );
}

#[test]
fn a_dimension_with_no_cell_left_is_the_first_cell() {
    let xlsx = data_of(
        r#"<dimension ref="B2:C3"/><sheetData><row r="2"><c r="B2"><v>1</v></c></row></sheetData>"#,
    );
    let editor = changed(xlsx, "delete_rows", &json!(1_i32), 5);
    assert_eq!(values(&editor, DATA, "dimension", "ref"), ["A1"]);
}

#[test]
fn a_deleted_string_cell_is_counted_out() {
    let xlsx = with_strings(
        workbook(
            r#"<row r="1"><c r="A1" t="s"><v>0</v></c></row><row r="2"><c r="A2" t="s"><v>0</v></c></row>"#,
        ),
        r#"count="2" uniqueCount="1""#,
        "<si><t>x</t></si>",
    );
    let editor = changed(xlsx, "delete_rows", &json!(2_i32), 1);
    assert_eq!(values(&editor, STRINGS, "sst", "count"), ["1"]);
}

#[test]
fn an_array_formula_and_a_data_table_move_whole() {
    let rows = concat!(
        r#"<row r="4"><c r="A4"><f t="array" ref="A4:A6">B4:B6*$B$1</f><v>0</v></c>"#,
        r#"<c r="D4"><f t="dataTable" ref="D4:D6" dt2D="0" dtr="0" r1="B1"/><v>0</v></c></row>"#,
        r#"<row r="5"><c r="A5"><v>0</v></c><c r="D5"><v>0</v></c></row>"#,
    );
    let moved = changed(workbook(rows), "insert_rows", &json!(1_i32), 2);
    assert_eq!(values(&moved, DATA, "f", "ref"), ["A6:A8", "D6:D8"]);
    assert_eq!(values(&moved, DATA, "f", "r1"), ["B3"]);
    assert_formulas(&moved, DATA, &[("A6", "B6:B8*$B$3")]);

    let input = changed(workbook(rows), "delete_rows", &json!(1_i32), 1);
    assert_eq!(values(&input, DATA, "f", "ref"), ["A3:A5", "D3:D5"]);
    assert_eq!(values(&input, DATA, "f", "r1"), [""; 0]);
    assert_eq!(values(&input, DATA, "f", "del1"), ["1"]);

    let gone = changed(workbook(rows), "delete_rows", &json!(4_i32), 3);
    assert!(!xml(&gone, DATA).contains("<f"));

    let array = "Data!A4:A6 is the range of an array formula, which changes only as a whole";
    assert_eq!(
        refused(workbook(rows), "insert_rows", &json!(5_i32), 1),
        array
    );
    assert_eq!(
        refused(workbook(rows), "delete_rows", &json!(6_i32), 1),
        array
    );
    let table = r#"<row r="4"><c r="D4"><f t="dataTable" ref="D4:D6" dt2D="0" dtr="0" r1="B1"/><v>0</v></c></row>"#;
    assert_eq!(
        refused(workbook(table), "delete_rows", &json!(3_i32), 2),
        "Data!D4:D6 is the range of a data table, which changes only as a whole"
    );
}

#[test]
fn a_chart_whose_cells_would_move_is_refused() {
    let text = "Data!$B$2:$B$10";
    changed(with_chart(text), "insert_rows", &json!(20_i32), 1);
    assert_eq!(
        refused(with_chart(text), "insert_rows", &json!(4_i32), 1),
        format!("{text} is read by the chart {CHART}, and would move")
    );
    let unread = refused(with_chart("Data!$B$2:"), "insert_rows", &json!(20_i32), 1);
    assert!(
        unread.contains(CHART) && unread.contains("cannot be read"),
        "{unread}"
    );
}

#[test]
fn an_extended_chart_is_read_too() {
    let content = r#"<cx:chartSpace xmlns:cx="http://schemas.microsoft.com/office/drawing/2014/chartex"><cx:chartData><cx:data id="0"><cx:numDim type="val"><cx:f>Data!$B$2:$B$10</cx:f></cx:numDim></cx:data></cx:chartData></cx:chartSpace>"#;
    let xlsx = with_part(
        workbook(""),
        (OTHER, "/xl/charts/chartEx1.xml"),
        (
            extended_chart::CONTENT_TYPE,
            &extended_chart::RELATIONSHIP_TYPE,
        ),
        content,
    );
    let text = refused_as_it_is(xlsx);
    assert!(
        text.starts_with("Data!$B$2:$B$10 is read by the chart"),
        "{text}"
    );
}

#[test]
fn a_pivot_table_or_source_that_would_move_is_refused() {
    let names =
        r#"<definedNames><definedName name="Total">Data!$A$1:$B$9</definedName></definedNames>"#;
    let cache = |source: &str| {
        with_part(
            workbook_of(
                SpreadsheetKind::Workbook,
                "<sheetData/>",
                "<sheetData/>",
                names,
            ),
            (MAIN, CACHE),
            (
                pivot_table_cache_definition::CONTENT_TYPE,
                &pivot_table_cache_definition::RELATIONSHIP_TYPE,
            ),
            &format!(
                r#"<pivotCacheDefinition {NAMESPACES}><cacheSource type="worksheet"><worksheetSource {source}/></cacheSource><cacheFields count="0"/></pivotCacheDefinition>"#
            ),
        )
    };
    let end = format!("is the source of the pivot cache {CACHE}");
    assert_eq!(
        refused_as_it_is(cache(r#"name="total""#)),
        format!("total {end}, and its range would move")
    );
    assert_eq!(
        refused_as_it_is(cache(r#"ref="A1:B9" sheet="Data""#)),
        format!("A1:B9 {end}, and would move")
    );
    for kept in [
        r#"ref="A1:B9" sheet="Other""#,
        r#"ref="A1:B3" sheet="Data""#,
    ] {
        let mut opened = WorkbookEditor::open(
            cache(kept),
            Validator::new(OfficeVersion::Microsoft365),
            false,
        );
        let batch = json!([operation("insert_rows", &json!(4_i32), 1)]);
        run(&mut opened, &batch, false).unwrap();
    }
    let table = with_part(
        workbook(""),
        (DATA, "/xl/pivotTables/pivotTable1.xml"),
        (pivot_table::CONTENT_TYPE, &pivot_table::RELATIONSHIP_TYPE),
        &format!(
            r#"<pivotTableDefinition {NAMESPACES} name="P" cacheId="1" dataCaption="V"><location ref="A3:B8" firstHeaderRow="1" firstDataRow="1" firstDataCol="1"/></pivotTableDefinition>"#
        ),
    );
    assert_eq!(
        refused_as_it_is(table),
        "A3:B8 is the place of the pivot table /xl/pivotTables/pivotTable1.xml, and would move"
    );
}

#[test]
fn a_formula_that_cannot_be_moved_is_refused() {
    let of = |text: &str| {
        let other = format!(
            r#"<sheetData><row r="1"><c r="A1"><f>{text}</f><v>0</v></c></row></sheetData>"#
        );
        workbook_of(SpreadsheetKind::Workbook, "<sheetData/>", &other, "")
    };
    let unread = refused(of("SUM(A2"), "insert_rows", &json!(1_i32), 1);
    assert!(
        unread.starts_with("Other!A1 holds a formula that cannot be read"),
        "{unread}"
    );
    let name = r#"<definedNames><definedName name="Bad">1+</definedName></definedNames>"#;
    let named = workbook_of(
        SpreadsheetKind::Workbook,
        "<sheetData/>",
        "<sheetData/>",
        name,
    );
    assert!(refused_as_it_is(named).starts_with("Bad holds a formula that cannot be read"));

    let third = "/xl/worksheets/sheet3.xml";
    let mut several = of("SUM(Other:Last!B9)");
    put(
        &mut several,
        third,
        worksheet::CONTENT_TYPE,
        "worksheet",
        "<sheetData/>",
    );
    relate(&mut several, MAIN, third, &worksheet::RELATIONSHIP_TYPE);
    put(
        &mut several,
        MAIN,
        SpreadsheetKind::Workbook.main_content_type(),
        "workbook",
        r#"<sheets><sheet name="Other" sheetId="2" r:id="rId2"/><sheet name="Data" sheetId="1" r:id="rId1"/><sheet name="Last" sheetId="3" r:id="rId3"/></sheets>"#,
    );
    assert_eq!(
        refused(several, "insert_rows", &json!(1_i32), 1),
        "Other!A1 holds `Other:Last!B9`, which spans the changed sheet and others"
    );
}

#[test]
fn a_cell_pushed_off_the_sheet_is_refused() {
    let last = r#"<row r="1048576"><c r="XFD1048576"><v>1</v></c></row>"#;
    let end = "would be pushed past the sheet's last row or column";
    for (op, line) in [
        ("insert_rows", json!(9_i32)),
        ("insert_columns", json!("XFD")),
    ] {
        assert_eq!(
            refused(workbook(last), op, &line, 1),
            format!("Data!XFD1048576 {end}")
        );
    }
}

#[test]
fn a_change_of_no_line_of_a_sheet_is_refused() {
    let row = json!(3_i32);
    assert_eq!(
        refused(workbook(""), "insert_rows", &row, 0),
        "Data cannot change by a `count` of 0 rows"
    );
    for line in [0, LAST_ROW + 1] {
        assert_eq!(
            refused(workbook(""), "delete_rows", &json!(line), 1),
            format!("Data has no row {line}")
        );
    }
    let absent = json!({"op": "insert_rows", "sheet": "Nope", "before": 1_i32, "count": 1_i32});
    assert_eq!(
        refusal(&mut editor(workbook("")), &absent),
        "no worksheet is called `Nope`; the workbook has Data, Other"
    );
}

#[test]
fn a_sheet_with_a_sort_map_is_refused() {
    let map = "/xl/worksheetSortMap1.xml";
    let xlsx = with_part(
        workbook(""),
        (DATA, map),
        (
            worksheet_sort_map::CONTENT_TYPE,
            &worksheet_sort_map::RELATIONSHIP_TYPE,
        ),
        r#"<xne:worksheetSortMap xmlns:xne="http://schemas.microsoft.com/office/excel/2006/main"/>"#,
    );
    assert_eq!(
        refused_as_it_is(xlsx),
        format!("{map} is the sort map of `Data`, which officekit does not move")
    );
}

#[test]
fn what_the_changed_sheet_holds_and_is_not_moved_is_refused() {
    let x14 = r#"<extLst><ext uri="{78C0D931-6437-407d-A8EE-F0AAD7539E65}" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main">"#;
    for (content, named) in [
        (
            r#"<sheetData/><conditionalFormatting sqref="A1"><cfRule type="expression" priority="1"><formula>A1</formula></cfRule></conditionalFormatting>"#.to_owned(),
            "conditionalFormatting",
        ),
        (r#"<sheetData/><autoFilter ref="A1:B2"/>"#.to_owned(), "autoFilter"),
        (
            r#"<sheetPr syncRef="A1"/><sheetData/>"#.to_owned(),
            "syncRef",
        ),
        (
            format!("<sheetData/>{x14}<x14:sparklineGroups><x14:sparklineGroup><x14:sparklines><x14:sparkline><xm:f>Other!A1</xm:f></x14:sparkline></x14:sparklines></x14:sparklineGroup></x14:sparklineGroups></ext></extLst>"),
            "f",
        ),
        (
            r#"<sheetData/><mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Fallback><controls/></mc:Fallback></mc:AlternateContent>"#.to_owned(),
            "controls",
        ),
        (r#"<sheetData/><drawing r:id="rId9"/>"#.to_owned(), "drawing"),
    ] {
        assert_eq!(
            refused_as_it_is(data_of(&content)),
            format!("Data holds `{named}`, which officekit does not move yet")
        );
    }
    assert_eq!(
        refused(sales(), "insert_rows", &json!(9_i32), 1),
        "Data holds the part /xl/tables/table1.xml, which officekit does not move yet"
    );
    let comments = with_part(
        workbook(""),
        (DATA, "/xl/comments1.xml"),
        (
            spreadsheet_comments::CONTENT_TYPE,
            &spreadsheet_comments::RELATIONSHIP_TYPE,
        ),
        &format!("<comments {NAMESPACES}><authors/><commentList/></comments>"),
    );
    assert!(refused_as_it_is(comments).contains("the part /xl/comments1.xml"));
}

#[test]
fn a_formula_elsewhere_that_is_not_moved_is_refused() {
    let end = "which officekit does not move yet";
    let rule = |text: &str| {
        let other = format!(
            r#"<sheetData/><conditionalFormatting sqref="A1"><cfRule type="expression" priority="1"><formula>{text}</formula></cfRule></conditionalFormatting>"#
        );
        workbook_of(SpreadsheetKind::Workbook, "<sheetData/>", &other, "")
    };
    assert_eq!(
        refused_as_it_is(rule("Data!B9=1")),
        format!("Other holds the formula `Data!B9=1`, {end}")
    );
    changed(rule("Data!B2=B9"), "insert_rows", &json!(4_i32), 1);
    assert!(refused_as_it_is(rule("B9=")).contains("cannot be read"));

    let table = "/xl/tables/table1.xml";
    let content = format!(
        r#"<table {NAMESPACES} id="1" name="T" displayName="T" ref="A1:A3"><tableColumns count="1"><tableColumn id="1" name="Item"><calculatedColumnFormula>Data!$C$9</calculatedColumnFormula></tableColumn></tableColumns></table>"#
    );
    let kind = (
        table_definition::CONTENT_TYPE,
        &table_definition::RELATIONSHIP_TYPE,
    );
    assert_eq!(
        refused_as_it_is(with_part(workbook(""), (OTHER, table), kind, &content)),
        format!("{table} holds the formula `Data!$C$9`, {end}")
    );

    let drawing = r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"><xdr:absoluteAnchor><xdr:sp macro="" textlink="Data!$C$9"/></xdr:absoluteAnchor></xdr:wsDr>"#;
    let control = r#"<formControlPr xmlns="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" objectType="Drop" fmlaLink="$C$9" fmlaRange="Data!$C$9"/>"#;
    let shape = r#"<xml xmlns:x="urn:schemas-microsoft-com:office:excel"><x:ClientData ObjectType="Drop"><x:FmlaRange>Data!$C$9</x:FmlaRange></x:ClientData></xml>"#;
    for (name, content_type, relationship, held) in [
        (
            DRAWING,
            drawings::CONTENT_TYPE,
            &drawings::RELATIONSHIP_TYPE,
            drawing,
        ),
        (
            "/xl/ctrlProps/ctrlProp1.xml",
            control_properties::CONTENT_TYPE,
            &control_properties::RELATIONSHIP_TYPE,
            control,
        ),
        (
            "/xl/drawings/vmlDrawing1.vml",
            vml_drawing::CONTENT_TYPE,
            &vml_drawing::RELATIONSHIP_TYPE,
            shape,
        ),
    ] {
        let xlsx = with_part(
            workbook(""),
            (OTHER, name),
            (content_type, relationship),
            held,
        );
        assert_eq!(
            refused_as_it_is(xlsx),
            format!("{name} holds the formula `Data!$C$9`, {end}")
        );
    }

    let consolidated = workbook_of(
        SpreadsheetKind::Workbook,
        "<sheetData/>",
        r#"<sheetData/><dataConsolidate><dataRefs count="1"><dataRef ref="A1:B9" sheet="Data"/></dataRefs></dataConsolidate>"#,
        "",
    );
    assert_eq!(
        refused_as_it_is(consolidated),
        format!("Other holds a `dataRef` to `Data`, A1:B9, {end}")
    );
}

#[test]
fn the_calculation_chain_goes_whatever_the_change_touches() {
    let of = || {
        with_chain(
            workbook(r#"<row r="1"><c r="A1"><f>1+1</f><v>2</v></c></row>"#),
            "A1",
        )
    };
    assert!(has_chain(&editor(of())));
    let after = changed(of(), "insert_rows", &json!(9_i32), 1);
    assert!(!has_chain(&after));
}

#[test]
fn rows_and_cells_with_no_reference_are_moved_by_their_place() {
    let editor = changed(
        workbook("<row><c><v>1</v></c></row><row><c><v>2</v></c><c><v>3</v></c></row>"),
        "insert_rows",
        &json!(2_i32),
        3,
    );
    assert_eq!(values(&editor, DATA, "row", "r"), ["1", "5"]);
    assert_eq!(values(&editor, DATA, "c", "r"), ["A1", "A5", "B5"]);
}

#[test]
fn the_four_operations_are_read() {
    for (op, line, axis, edit) in [
        (
            "insert_rows",
            json!(6_i32),
            Axis::Rows,
            Edit::Insert { at: 6, count: 2 },
        ),
        (
            "delete_rows",
            json!(6_i32),
            Axis::Rows,
            Edit::Delete { at: 6, count: 2 },
        ),
        (
            "insert_columns",
            json!("C"),
            Axis::Columns,
            Edit::Insert { at: 3, count: 2 },
        ),
        (
            "delete_columns",
            json!("XFD"),
            Axis::Columns,
            Edit::Delete {
                at: LAST_COLUMN,
                count: 2,
            },
        ),
    ] {
        assert_eq!(
            WorkbookOperation::from_json(&operation(op, &line, 2)).unwrap(),
            WorkbookOperation::ChangeLines {
                axis,
                edit,
                sheet: "Data".to_owned(),
            }
        );
    }
    for wrong in [
        operation("insert_columns", &json!("XFE"), 1),
        operation("insert_columns", &json!(3_i32), 1),
        operation("insert_rows", &json!("C"), 1),
        json!({"op": "delete_rows", "sheet": "Data", "at": 1_i32}),
        json!({"op": "delete_rows", "sheet": "Data", "at": 1_i32, "count": -1_i32}),
        json!({"op": "delete_rows", "at": 1_i32, "count": 1_i32}),
    ] {
        assert!(
            matches!(
                WorkbookOperation::from_json(&wrong),
                Err(EditError::Batch(_))
            ),
            "{wrong}"
        );
    }
}

#[test]
fn a_control_elsewhere_that_names_no_moved_cell_stays() {
    let other = r#"<sheetData/><controls><control shapeId="1" r:id="rId1"><controlPr macro="[0]!Button1_Click" linkedCell="$B$9" listFillRange=""/></control></controls>"#;
    let xlsx = workbook_of(SpreadsheetKind::Workbook, "<sheetData/>", other, "");
    let mut opened = WorkbookEditor::open(xlsx, Validator::new(OfficeVersion::Microsoft365), false);
    let batch = json!([operation("insert_rows", &json!(4_i32), 1)]);
    run(&mut opened, &batch, false).unwrap();
    assert_eq!(values(&opened, OTHER, "controlPr", "linkedCell"), ["$B$9"]);
}

#[cfg(feature = "strict")]
#[test]
fn a_strict_workbook_is_changed_in_its_class() {
    let bytes = sums().to_bytes_strict().unwrap();
    let strict = Xlsx::from_bytes(bytes, OpenOptions::default()).unwrap();
    let editor = changed(strict, "insert_rows", &json!(3_i32), 1);
    assert_formulas(&editor, OTHER, &[("A1", "SUM(Data!D2:D5)")]);
    assert_eq!(values(&editor, DATA, "hyperlink", "ref"), ["F5"]);
}
