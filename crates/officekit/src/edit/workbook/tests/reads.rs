//! Tests of the search, the reads and the outline of a workbook.

use serde_json::{Value, json};

use officekit_markup::spreadsheet::SheetVisibilityTypesMember;
use officekit_xml::name::OfficeVersion;

use super::{
    DATA, MAIN, NAMESPACES, OTHER, part, put, relate, sales, with_strings, workbook, workbook_of,
};
use crate::edit::json::{Scope, element_to_json};
use crate::edit::workbook::shown::iso_date;
use crate::edit::{
    Address, CellMatch, CellPage, CellRange, CellRead, DrawnKind, EditError, Form, Page, Query,
    SheetOutline, WorkbookEditor,
};
use crate::parts::kinds::SpreadsheetKind;
use crate::parts::{chart, chartsheet, drawings, extended_chart, pivot_table, styles, worksheet};
use crate::validation::validator::Validator;
use crate::xlsx::Xlsx;
use crate::xlsx::number_format::{DateShown, DateSystem};
use crate::xlsx::sheets::SheetKind;

const ALL: Page = Page::new(0, usize::MAX);
const CHART: &str = "/xl/charts/chart1.xml";
const EXTENDED: &str = "/xl/charts/chartEx1.xml";
const DRAWING: &str = "/xl/drawings/drawing1.xml";
const PIVOT: &str = "/xl/pivotTables/pivotTable1.xml";

/// Cell formats: 0 plain, 1 number format 14, 2 number format 4, 3 number format 22, 4 `h:mm`, 5 a
/// code that cannot be read.
const FORMATS: &str = concat!(
    r#"<numFmts count="1"><numFmt numFmtId="164" formatCode="0&quot;open"/></numFmts>"#,
    r#"<fonts count="1"><font><sz val="11"/></font></fonts>"#,
    r#"<fills count="1"><fill><patternFill patternType="none"/></fill></fills>"#,
    r#"<borders count="1"><border/></borders>"#,
    r#"<cellXfs count="6"><xf numFmtId="0"/><xf numFmtId="14"/><xf numFmtId="4"/>"#,
    r#"<xf numFmtId="22"/><xf numFmtId="20"/><xf numFmtId="164"/></cellXfs>"#,
);

fn open(xlsx: Xlsx) -> WorkbookEditor {
    WorkbookEditor::open(xlsx, Validator::new(OfficeVersion::Microsoft365), false)
}

fn formatted(mut xlsx: Xlsx) -> Xlsx {
    let kind = styles::CONTENT_TYPE;
    put(&mut xlsx, "/xl/styles.xml", kind, "styleSheet", FORMATS);
    relate(
        &mut xlsx,
        MAIN,
        "/xl/styles.xml",
        &styles::RELATIONSHIP_TYPE,
    );
    xlsx
}

/// The editor over a workbook whose sheet `Data` has the rows `rows`, with the cell formats of
/// [`FORMATS`].
fn over(rows: &str) -> WorkbookEditor {
    open(formatted(workbook(rows)))
}

/// A cell holding its own string `text`.
fn text_cell(reference: &str, text: &str) -> String {
    format!(r#"<c r="{reference}" t="inlineStr"><is><t xml:space="preserve">{text}</t></is></c>"#)
}

fn read(editor: &WorkbookEditor, range: &str, form: Form, page: Page) -> CellRead {
    let asked = CellRange::parse(range).unwrap();
    editor.read(&asked, form, page).unwrap()
}

fn rows(editor: &WorkbookEditor, range: &str, page: Page) -> (Vec<Vec<Value>>, usize) {
    let CellRead { page: found, total } = read(editor, range, Form::Json, page);
    (serde_json::from_value(found.to_json()).unwrap(), total)
}

fn table(editor: &WorkbookEditor, range: &str) -> String {
    let read = read(editor, range, Form::Markdown, ALL).page.to_json();
    read.as_str().unwrap().to_owned()
}

/// The `type`, `value` and `shown` of the one cell `reference` of the sheet `Data`.
fn cell(editor: &WorkbookEditor, reference: &str) -> [Value; 3] {
    let (found, _) = rows(editor, &format!("Data!{reference}"), ALL);
    ["type", "value", "shown"].map(|key| found[0][0][key].clone())
}

fn found(editor: &WorkbookEditor, query: &Query) -> Vec<CellMatch> {
    editor.search(query).unwrap()
}

/// The cells whose shown text holds `text`.
fn holders(editor: &WorkbookEditor, text: &str) -> Vec<String> {
    found(editor, &Query::new(text))
        .into_iter()
        .map(|matched| matched.cell)
        .collect()
}

/// A sheet of 120 rows of two cells.
fn long() -> WorkbookEditor {
    let lines: Vec<String> = (1_u32..=120)
        .map(|row| {
            format!(
                r#"<row r="{row}"><c r="A{row}"><v>{row}</v></c><c r="B{row}"><v>0</v></c></row>"#
            )
        })
        .collect();
    over(&lines.concat())
}

#[test]
fn search_reads_the_text_excel_shows() {
    let editor = over(concat!(
        r#"<row r="1"><c r="A1" s="1"><v>46373</v></c><c r="B1" s="2"><v>1234.5</v></c>"#,
        r#"<c r="C1" t="b"><v>1</v></c><c r="D1" t="e"><v>#DIV/0!</v></c>"#,
        r#"<c r="E1" s="5"><v>77</v></c></row>"#,
    ));
    for (text, holder) in [
        ("12-17-26", "Data!A1"),
        ("1,234.50", "Data!B1"),
        ("true", "Data!C1"),
        ("#div", "Data!D1"),
        ("77", "Data!E1"),
    ] {
        assert_eq!(holders(&editor, text), [holder], "{text}");
    }
    assert_eq!(holders(&editor, "46373"), Vec::<String>::new());
}

#[test]
fn formulas_are_searched_only_when_asked() {
    let editor =
        over(r#"<row r="1"><c r="A1"><f>SUM(B1:B3)</f><v>6</v></c><c r="B1"><v>1</v></c></row>"#);
    let query = Query::new("SUM");
    assert_eq!(found(&editor, &query), []);
    let matches = found(&editor, &query.with_formulas(true));
    assert_eq!(matches.len(), 1);
    assert_eq!(
        matches[0].to_json(),
        json!({
            "cell": "Data!A1", "start": 0_u32, "end": 3_u32, "text": "SUM(B1:B3)", "shown": "6",
            "formula": true, "hidden": false,
        })
    );
}

#[test]
fn a_shared_formulas_cell_gives_its_own_formula() {
    let members: Vec<String> = (4_u32..=10)
        .map(|row| {
            format!(r#"<row r="{row}"><c r="C{row}"><f t="shared" si="0"/><v>0</v></c></row>"#)
        })
        .collect();
    let editor = over(&format!(
        r#"<row r="3"><c r="C3"><f t="shared" ref="C3:C10" si="0">B2*2</f><v>0</v></c></row>{}"#,
        members.concat()
    ));
    let matches = found(&editor, &Query::new("B4*2").with_formulas(true));
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].cell, "Data!C5");
    let (cells, _) = rows(&editor, "Data!C3:C4", ALL);
    assert_eq!(cells[0][0]["formula"], "B2*2");
    assert_eq!(cells[1][0]["formula"], "B3*2");
}

#[test]
fn the_runs_of_a_string_are_joined() {
    let xlsx = with_strings(
        workbook(r#"<row r="1"><c r="A1" t="s"><v>0</v></c></row>"#),
        r#"count="1" uniqueCount="1""#,
        r#"<si><r><t xml:space="preserve">Net </t></r><r><rPr><b/></rPr><t>30</t></r></si>"#,
    );
    let editor = open(xlsx);
    let matches = found(&editor, &Query::new("Net 30"));
    assert_eq!(matches.len(), 1);
    assert_eq!((matches[0].start, matches[0].end), (0, 6));
    assert_eq!(found(&editor, &Query::new("net 30").with(true, false)), []);
    assert_eq!(
        found(&editor, &Query::new(r"\d+").with(false, true)).len(),
        1
    );
}

#[test]
fn a_match_in_a_hidden_sheet_row_or_column_is_marked() {
    let data = format!(
        r#"<cols><col min="2" max="3" hidden="1"/></cols><sheetData><row r="1">{}{}</row>
            <row r="2" hidden="1">{}</row></sheetData>"#,
        text_cell("A1", "word"),
        text_cell("C1", "word"),
        text_cell("A2", "word"),
    );
    let other = format!(
        r#"<sheetData><row r="1">{}</row></sheetData>"#,
        text_cell("A1", "word")
    );
    let mut xlsx = workbook_of(SpreadsheetKind::Workbook, &data, &other, "");
    let sheets = r#"<sheets><sheet name="Data" sheetId="1" r:id="rId1"/><sheet name="41MM"
            sheetId="2" state="veryHidden" r:id="rId2"/></sheets>"#;
    let kind = SpreadsheetKind::Workbook.main_content_type();
    put(&mut xlsx, MAIN, kind, "workbook", sheets);
    let marks: Vec<(String, bool)> = found(&open(xlsx), &Query::new("word"))
        .into_iter()
        .map(|matched| (matched.cell, matched.hidden))
        .collect();
    let expected = [
        ("Data!A1", false),
        ("Data!C1", true),
        ("Data!A2", true),
        ("'41MM'!A1", true),
    ];
    assert_eq!(
        marks,
        expected.map(|(name, hidden)| (name.to_owned(), hidden))
    );
}

#[test]
fn a_read_pages_by_rows() {
    let editor = long();
    let (page, total) = rows(&editor, "Data!", Page::new(100, 50));
    assert_eq!((page.len(), total), (20, 120));
    assert_eq!(page[0][0]["ref"], "A101");
    assert_eq!(page[19][1]["ref"], "B120");
    assert_eq!(
        rows(&editor, "Data!", Page::new(500, 50)),
        (Vec::new(), 120)
    );
    let past = read(&editor, "Data!", Form::Markdown, Page::new(500, 50));
    let header = "|   | A | B |\n|---|---|---|\n";
    assert_eq!(past.page, CellPage::Markdown(header.to_owned()));
    assert_eq!(past.to_json(), json!({ "total": 120_u32, "page": header }));
}

#[test]
fn a_cell_reads_as_json() {
    let editor =
        over(r#"<row r="1"><c r="B1"><v>2</v></c><c r="C1" s="2"><f>B1*2</f><v>4</v></c></row>"#);
    let (cells, _) = rows(&editor, "Data!A1:C1", ALL);
    assert_eq!(
        Value::from(cells[0].clone()).to_string(),
        concat!(
            r#"[{"ref":"A1","type":"blank","value":null,"shown":"","style":0},"#,
            r#"{"ref":"B1","type":"number","value":2,"shown":"2","style":0},"#,
            r#"{"ref":"C1","type":"number","value":4,"shown":"4.00","formula":"B1*2","style":2}]"#,
        )
    );
}

#[test]
fn a_page_reads_as_a_markdown_table() {
    let editor = over(&format!(
        r#"<row r="1">{}<c r="B1"><v>2</v></c><c r="C1"><f>B1*2</f><v>4</v></c></row>
            <row r="2">{}</row>"#,
        text_cell("A1", "Hello"),
        text_cell("A2", "World"),
    ));
    let expected = "\
|   | A     | B | C |
|---|-------|---|---|
| 1 | Hello | 2 | 4 |
| 2 | World |   |   |
";
    assert_eq!(table(&editor, "Data!A1:C2"), expected);
    assert_eq!(table(&editor, "Data!"), expected);
}

#[test]
fn text_that_is_markdown_is_escaped_in_the_table() {
    for (text, written) in [
        ("a|b\nc", r"a\|b<br>c"),
        ("a&#13;&#10;b&#13;c", "a<br>b<br>c"),
        ("a*b*c", r"a\*b\*c"),
        ("# 3", r"\# 3"),
        ("a # 3", "a # 3"),
        ("1. Scope", r"1\. Scope"),
        ("12) Scope", r"12\) Scope"),
        (". 1.", ". 1."),
        ("- x - y", r"\- x - y"),
        ("- item", r"\- item"),
        ("+ item", r"\+ item"),
        ("-", r"\-"),
        ("#3", "#3"),
        ("##", r"\##"),
        ("### x", r"\### x"),
        ("## ", r"\## "),
        ("####### x", "####### x"),
        (" - x", r" \- x"),
        (" 1. x", r" 1\. x"),
        ("  # x", r"  \# x"),
        (" -", r" \-"),
        (" -5", " -5"),
        ("---", r"\---"),
        (" -- - ", r" \-- - "),
        ("--", "--"),
        ("--- x", "--- x"),
        ("-5", "-5"),
        ("-item", "-item"),
        ("+1", "+1"),
        ("12) x", r"12\) x"),
        ("3.", r"3\."),
        ("123456789. x", r"123456789\. x"),
        ("1234567890. x", "1234567890. x"),
        ("1234.5", "1234.5"),
        ("1.5", "1.5"),
        ("2026.12", "2026.12"),
        ("=", r"\="),
        ("==", r"\=="),
        ("=x", "=x"),
        ("-a*b", r"-a\*b"),
        (r"\`_[]~", r"\\\`\_\[\]\~"),
        ("&lt;br&gt;&amp;amp;", r"\<br\>\&amp;"),
    ] {
        let editor = over(&format!(r#"<row r="1">{}</row>"#, text_cell("A1", text)));
        let read = table(&editor, "Data!A1");
        let row = read.lines().nth(2).unwrap();
        assert_eq!(row, format!("| 1 | {written} |"), "{text}");
    }
}

#[test]
fn a_sparse_range_reads_its_blank_rows() {
    let editor =
        over(r#"<row r="1"><c r="A1"><v>1</v></c></row><row r="9"><c r="C9"><v>9</v></c></row>"#);
    let (cells, total) = rows(&editor, "Data!A1:C9", ALL);
    assert_eq!((cells.len(), total), (9, 9));
    let blank = |row: &&Vec<Value>| row.iter().all(|held| held["type"] == "blank");
    assert_eq!(cells.iter().filter(blank).count(), 7);
}

#[test]
fn whole_columns_and_rows_are_cut_to_the_stored_cells() {
    let editor = over(concat!(
        r#"<row r="1"><c r="A1"><v>1</v></c></row><row r="5"><c r="G5"><v>5</v></c></row>"#,
        r#"<row r="9" hidden="1"/>"#,
    ));
    for (range, height, width) in [
        ("Data!", 5, 7),
        ("Data!A:C", 5, 3),
        ("Data!4:20", 2, 7),
        ("Data!H:J", 0, 0),
        ("Data!A1:H6", 6, 8),
    ] {
        let (cells, total) = rows(&editor, range, ALL);
        assert_eq!((cells.len(), total), (height, height), "{range}");
        assert_eq!(cells.first().map_or(0, Vec::len), width, "{range}");
    }
    assert_eq!(table(&editor, "Data!H:J"), "");
    assert_eq!(rows(&editor, "Other!", ALL), (Vec::new(), 0));
}

#[test]
fn a_value_has_the_type_it_shows() {
    let editor = over(concat!(
        r#"<row r="1"><c r="A1" t="b"><v>1</v></c><c r="B1" t="e"><v>#DIV/0!</v></c>"#,
        r#"<c r="C1" s="1"><v>-1</v></c><c r="D1" s="1"><v>46373</v></c>"#,
        r#"<c r="E1" s="3"><v>46373.4375</v></c><c r="F1" s="4"><v>0.4375</v></c>"#,
        r#"<c r="G1"><v>46373</v></c><c r="H1" s="1" t="d"><v>2026-12-17</v></c>"#,
        r#"<c r="I1"><v>0.5</v></c><c r="J1" s="1"><v>60</v></c></row>"#,
    ));
    for (reference, expected) in [
        ("A1", json!(["boolean", true, "TRUE"])),
        ("B1", json!(["error", "#DIV/0!", "#DIV/0!"])),
        ("C1", json!(["number", -1_i32, "-1"])),
        ("D1", json!(["date", "2026-12-17", "12-17-26"])),
        (
            "E1",
            json!(["date", "2026-12-17T10:30:00", "12/17/26 10:30"]),
        ),
        ("F1", json!(["number", 0.4375_f64, "10:30"])),
        ("G1", json!(["number", 46373_u32, "46373"])),
        ("H1", json!(["date", "2026-12-17", "12-17-26"])),
        ("I1", json!(["number", 0.5_f64, "0.5"])),
        ("J1", json!(["number", 60_u32, "60"])),
    ] {
        assert_eq!(json!(cell(&editor, reference)), expected, "{reference}");
    }
}

#[test]
fn a_date_counts_in_the_date_system_of_the_workbook() {
    let mut xlsx = formatted(workbook(
        r#"<row r="1"><c r="A1" s="1"><v>44911</v></c></row>"#,
    ));
    let kind = SpreadsheetKind::Workbook.main_content_type();
    let content = r#"<workbookPr date1904="1"/><sheets><sheet name="Data" sheetId="1"
            r:id="rId1"/></sheets>"#;
    put(&mut xlsx, MAIN, kind, "workbook", content);
    let expected = ["date", "2026-12-17", "12-17-26"].map(Value::from);
    assert_eq!(cell(&open(xlsx), "A1"), expected);
}

#[test]
fn a_written_date_reads_back() {
    let mut editor = over("");
    for (reference, date) in [
        ("A1", "2026-12-17"),
        ("A2", "2026-12-17T10:20:30"),
        ("A3", "2026-12-17T23:59:59.999"),
    ] {
        let at = format!("Data!{reference}");
        super::set(&mut editor, &at, &json!([[{ "date": date }]]));
        let [kind, value, _] = cell(&editor, reference);
        assert_eq!((kind, value), (json!("date"), json!(date)));
    }
}

#[test]
fn a_serial_is_taken_to_the_millisecond() {
    let system = DateSystem::V1900Transitional;
    let date = |serial: f64| iso_date(serial, DateShown::DateTime, system);
    assert_eq!(
        date(46_373.999_999_999_9_f64).as_deref(),
        Some("2026-12-18T00:00:00")
    );
    assert_eq!(date(0.5_f64), None);
    assert_eq!(date(f64::NAN), None);
}

#[test]
fn an_unknown_sheet_and_a_broken_expression_are_errors() {
    let editor = long();
    let nowhere = CellRange::parse("Nowhere!A1").unwrap();
    assert!(matches!(
        editor.read(&nowhere, Form::Json, ALL),
        Err(EditError::NoSheet { name, sheets }) if name == "Nowhere" && sheets == ["Data", "Other"]
    ));
    assert!(matches!(
        editor.search(&Query::new("(").with(false, true)),
        Err(EditError::Query(_))
    ));
}

#[test]
fn the_children_of_an_element_read_by_address() {
    let editor = open(Xlsx::new(SpreadsheetKind::Workbook).unwrap());
    let main = Address::parse("/xl/workbook.xml /workbook[1]").unwrap();
    let read = editor.read_element(&main, Page::new(0, 50)).unwrap();
    assert_eq!((read.blocks.len(), read.total), (1, 1));
    let (address, content) = &read.blocks[0];
    assert_eq!(
        address.to_string(),
        "/xl/workbook.xml /workbook[1]/sheets[1]"
    );
    let root = super::root(&editor, MAIN);
    let scope: Scope = root
        .namespace_declarations
        .iter()
        .map(|declared| (declared.prefix.clone(), declared.uri.clone()))
        .collect();
    let sheets = root.child_elements().next().unwrap();
    assert_eq!(*content, element_to_json(sheets, &scope).to_string());
    for absent in [
        "/xl/workbook.xml /workbook[1]/sheets[2]",
        "/xl/nothing.xml /workbook[1]",
    ] {
        let missing = Address::parse(absent).unwrap();
        assert!(matches!(
            editor.read_element(&missing, ALL),
            Err(EditError::NotFound(named)) if named == missing
        ));
    }
}

/// An anchor `local` with the corners `corners`, around a chart related as `id`.
fn anchor(local: &str, corners: &str, id: &str) -> String {
    format!(
        r#"<xdr:{local}>{corners}<xdr:graphicFrame><a:graphic>
            <a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart">
            <c:chart r:id="{id}"/></a:graphicData></a:graphic></xdr:graphicFrame>
            <xdr:clientData/></xdr:{local}>"#
    )
}

fn corner(local: &str, column: u32, row: u32) -> String {
    format!(
        "<xdr:{local}><xdr:col>{column}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{row}
            </xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:{local}>"
    )
}

/// Relate a drawing of `anchors` from the sheet part `sheet`, and the chart from it.
fn draw(xlsx: &mut Xlsx, sheet: &str, drawing: &str, anchors: &str) {
    let xml = format!(
        r#"<xdr:wsDr
            xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing"
            xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
            xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart"
            xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">{anchors}
            </xdr:wsDr>"#
    );
    xlsx.package_mut()
        .set_part_bytes(&part(drawing), drawings::CONTENT_TYPE, xml.as_bytes())
        .unwrap();
    xlsx.package_mut()
        .set_part_bytes(&part(CHART), chart::CONTENT_TYPE, b"<chartSpace/>")
        .unwrap();
    relate(xlsx, sheet, drawing, &drawings::RELATIONSHIP_TYPE);
    relate(xlsx, drawing, CHART, &chart::RELATIONSHIP_TYPE);
}

#[test]
fn the_outline_lists_what_the_workbook_holds() {
    let mut xlsx = sales();
    let data = concat!(
        r#"<dimension ref="A1:G5"/><sheetData/><mergeCells count="1"><mergeCell ref="E1:F1"/>
            </mergeCells>"#,
        r#"<conditionalFormatting sqref="A1"><cfRule type="expression" priority="1">
            <formula>1</formula></cfRule></conditionalFormatting>"#,
        r#"<dataValidations count="2"><dataValidation sqref="A2"/><dataValidation sqref="A3"/>
            </dataValidations>"#,
    );
    put(&mut xlsx, DATA, worksheet::CONTENT_TYPE, "worksheet", data);
    let plot = "/xl/chartsheets/sheet1.xml";
    let kind = chartsheet::CONTENT_TYPE;
    put(&mut xlsx, plot, kind, "chartsheet", "<sheetViews/>");
    relate(&mut xlsx, MAIN, plot, &chartsheet::RELATIONSHIP_TYPE);
    let id = {
        let related = xlsx.package().related(Some(&part(MAIN))).unwrap();
        related.last().unwrap().id.clone()
    };
    let book = format!(
        r#"<sheets><sheet name="Data" sheetId="1" r:id="rId1"/><sheet name="My plot" sheetId="3"
            r:id="{id}"/><sheet name="Other" sheetId="2" state="hidden" r:id="rId2"/></sheets>
            <definedNames><definedName name="Total">Data!$D$5</definedName>
            <definedName name="Own" localSheetId="2">Other!$A$1</definedName></definedNames>"#
    );
    let main_kind = SpreadsheetKind::Workbook.main_content_type();
    put(&mut xlsx, MAIN, main_kind, "workbook", &book);
    let anchors = [
        anchor(
            "twoCellAnchor",
            &format!("{}{}", corner("from", 2, 1), corner("to", 7, 9)),
            "rId1",
        ),
        anchor("oneCellAnchor", &corner("from", 0, 0), "rId2"),
        anchor("absoluteAnchor", r#"<xdr:pos x="0" y="0"/>"#, "rId1"),
    ]
    .concat();
    draw(&mut xlsx, DATA, DRAWING, &anchors);
    let whole = anchor("absoluteAnchor", "", "rId1");
    draw(&mut xlsx, plot, "/xl/drawings/drawing2.xml", &whole);
    let pivot = format!(
        r#"<pivotTableDefinition {NAMESPACES} name="P"><location ref="B2:C6"/>
            </pivotTableDefinition>"#
    );
    xlsx.package_mut()
        .set_part_bytes(&part(PIVOT), pivot_table::CONTENT_TYPE, pivot.as_bytes())
        .unwrap();
    xlsx.package_mut()
        .set_part_bytes(
            &part(EXTENDED),
            extended_chart::CONTENT_TYPE,
            b"<chartSpace/>",
        )
        .unwrap();
    let extended = &extended_chart::RELATIONSHIP_TYPE;
    relate(&mut xlsx, DRAWING, EXTENDED, extended);
    relate(&mut xlsx, OTHER, PIVOT, &pivot_table::RELATIONSHIP_TYPE);

    let outline = open(xlsx).outline().unwrap();
    assert_eq!(outline.sheets[1].kind, SheetKind::Chartsheet);
    assert_eq!(outline.sheets[2].state, SheetVisibilityTypesMember::Hidden);
    assert_eq!(outline.drawn[4].kind, DrawnKind::PivotTable);
    let references: Vec<String> = outline.sheets.iter().map(SheetOutline::reference).collect();
    assert_eq!(references, ["Data!A1:G5", "'My plot'!", "Other!"]);
    let chart = |range: Value| json!({ "kind": "chart", "part": CHART, "range": range });
    assert_eq!(
        outline.to_json(),
        json!({
            "sheets": [
                {"name": "Data", "kind": "worksheet", "state": "visible", "used": "A1:G5",
                 "merged": 1_u32, "validations": 2_u32, "conditional_formats": 1_u32},
                {"name": "My plot", "kind": "chartsheet", "state": "visible", "used": null,
                 "merged": 0_u32, "validations": 0_u32, "conditional_formats": 0_u32},
                {"name": "Other", "kind": "worksheet", "state": "hidden", "used": null,
                 "merged": 0_u32, "validations": 0_u32, "conditional_formats": 0_u32},
            ],
            "tables": [
                {"name": "Sales", "range": "Data!A1:C3", "columns": ["Item", "Total", "Qty"]},
            ],
            "names": [
                {"name": "Total", "sheet": null, "refers_to": "Data!$D$5"},
                {"name": "Own", "sheet": "Other", "refers_to": "Other!$A$1"},
            ],
            "drawn": [
                chart(json!("Data!C2:H10")),
                {"kind": "chart", "part": EXTENDED, "range": "Data!A1"},
                chart(Value::Null),
                chart(Value::Null),
                {"kind": "pivot_table", "part": PIVOT, "range": "Other!B2:C6"},
            ],
        })
    );
}
