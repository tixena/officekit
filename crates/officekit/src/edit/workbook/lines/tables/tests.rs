#![cfg(feature = "transitional")]

use serde_json::{Value, json};

use crate::edit::workbook::WorkbookEditor;
use crate::edit::workbook::lines::tests::{
    assert_formulas, changed, refused, refused_as_it_is, values, with_part,
};
use crate::edit::workbook::tests::{
    DATA, MAIN, NAMESPACES, OTHER, held, sales, value, with_strings, workbook_of, xml,
};
use crate::parts::kinds::SpreadsheetKind;
use crate::parts::{connections, query_table, slicer_cache, table_definition};
use crate::xlsx::Xlsx;
use crate::xlsx::reference::LAST_ROW;

const TABLE: &str = "/xl/tables/table1.xml";

/// The columns `Item`, `Total` and `Rate`.
const COLUMNS: &str = r#"<tableColumn id="1" name="Item"/><tableColumn id="2" name="Total"/><tableColumn id="3" name="Rate"/>"#;

/// A workbook whose sheet `Data` holds the table `Sales` over `A1:C4`, with `attributes`, the
/// filter `filter` and the columns `columns`; `Other` holds `other`, and the name `Rates` the
/// column `Rate`.
fn table_of(attributes: &str, filter: &str, columns: &str, other: &str) -> Xlsx {
    let data = concat!(
        r#"<sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c><c r="C1" t="s"><v>2</v></c></row>"#,
        r#"<row r="2"><c r="B2"><v>4</v></c><c r="C2"><v>1</v></c></row>"#,
        r#"<row r="3"><c r="B3"><v>5</v></c><c r="C3"><v>2</v></c></row>"#,
        r#"<row r="4"><c r="B4"><v>6</v></c><c r="C4"><v>3</v></c></row></sheetData>"#,
        r#"<tableParts count="1"><tablePart r:id="rId1"/></tableParts>"#,
    );
    let xlsx = with_strings(
        workbook_of(
            SpreadsheetKind::Workbook,
            data,
            other,
            r#"<definedNames><definedName name="Rates">Sales[Rate]</definedName></definedNames>"#,
        ),
        r#"count="3" uniqueCount="3""#,
        "<si><t>Item</t></si><si><t>Total</t></si><si><t>Rate</t></si>",
    );
    with_part(
        xlsx,
        (DATA, TABLE),
        (
            table_definition::CONTENT_TYPE,
            &table_definition::RELATIONSHIP_TYPE,
        ),
        &format!(
            r#"<table {NAMESPACES} id="1" name="Sales" displayName="Sales" ref="A1:C4"{attributes}>{filter}<tableColumns count="3">{columns}</tableColumns></table>"#
        ),
    )
}

fn plain(other: &str) -> Xlsx {
    table_of("", r#"<autoFilter ref="A1:C4"/>"#, COLUMNS, other)
}

/// The table's range, its filter's, and the names of its columns.
fn state(editor: &WorkbookEditor) -> (String, String, String) {
    (
        values(editor, TABLE, "table", "ref").concat(),
        values(editor, TABLE, "autoFilter", "ref").concat(),
        values(editor, TABLE, "tableColumn", "name").join(" "),
    )
}

fn assert_state(op: &str, line: &Value, expected: (&str, &str)) {
    let editor = changed(plain("<sheetData/>"), op, line, 1);
    let (range, names) = expected;
    assert_eq!(
        state(&editor),
        (range.to_owned(), range.to_owned(), names.to_owned())
    );
}

/// The text of the shared string the cell `reference` of `Data` names.
fn header(editor: &WorkbookEditor, reference: &str) -> String {
    let [kind, ..] = held(editor, DATA, reference);
    assert_eq!(kind.as_deref(), Some("s"));
    let index: usize = value(editor, reference).unwrap().parse().unwrap();
    let strings = xml(editor, "/xl/sharedStrings.xml");
    let item = strings.split("<t>").nth(index + 1).unwrap();
    item.split_once('<').unwrap().0.to_owned()
}

#[test]
fn a_table_moves_with_its_rows() {
    assert_state("insert_rows", &json!(3_i32), ("A1:C5", "Item Total Rate"));
    assert_state("delete_rows", &json!(4_i32), ("A1:C3", "Item Total Rate"));
    assert_state("insert_rows", &json!(1_i32), ("A2:C5", "Item Total Rate"));
    assert_state("insert_rows", &json!(5_i32), ("A1:C4", "Item Total Rate"));
    assert_state("insert_columns", &json!("A"), ("B1:D4", "Item Total Rate"));
    assert_state("insert_columns", &json!("D"), ("A1:C4", "Item Total Rate"));
}

#[test]
fn a_column_inserted_in_a_table_is_what_excel_writes() {
    let editor = changed(plain("<sheetData/>"), "insert_columns", &json!("C"), 1);
    let columns = concat!(
        r#"ref="A1:D4"><autoFilter ref="A1:D4"/><tableColumns count="4">"#,
        r#"<tableColumn id="1" name="Item"/><tableColumn id="2" name="Total"/>"#,
        r#"<tableColumn id="4" name="Column1"/><tableColumn id="3" name="Rate"/></tableColumns></table>"#,
    );
    let table = xml(&editor, TABLE);
    assert!(table.ends_with(columns), "{table}");
    assert_eq!(header(&editor, "C1"), "Column1");
    assert_eq!(header(&editor, "D1"), "Rate");
}

#[test]
fn a_column_name_taken_in_any_case_is_passed_over() {
    let columns = r#"<tableColumn id="1" name="Item"/><tableColumn id="7" name="column1"/><tableColumn id="3" name="Rate"/>"#;
    let xlsx = table_of("", "", columns, "<sheetData/>");
    let editor = changed(xlsx, "insert_columns", &json!("B"), 2);
    assert_eq!(state(&editor).2, "Item Column2 Column3 column1 Rate");
    assert_eq!(
        values(&editor, TABLE, "tableColumn", "id"),
        ["1", "8", "9", "7", "3"]
    );
    assert_eq!(header(&editor, "B1"), "Column2");
    assert_eq!(header(&editor, "C1"), "Column3");
}

#[test]
fn a_table_with_no_header_row_gets_no_header_cell() {
    let xlsx = table_of(r#" headerRowCount="0""#, "", COLUMNS, "<sheetData/>");
    let editor = changed(xlsx, "insert_columns", &json!("B"), 1);
    assert_eq!(state(&editor).2, "Item Column1 Total Rate");
    assert!(!xml(&editor, DATA).contains(r#"r="B1""#));
}

#[test]
fn a_deleted_column_leaves_ref_errors_in_every_formula() {
    let other = concat!(
        r#"<sheetData><row r="1"><c r="A1"><f>SUM(Sales[Rate])</f><v>6</v></c>"#,
        r#"<c r="B1"><f>SUM(Sales[Total])</f><v>15</v></c></row></sheetData>"#,
        r#"<conditionalFormatting sqref="A1"><cfRule type="expression" priority="1"><formula>SUM(Sales[Rate])&gt;1</formula></cfRule></conditionalFormatting>"#,
    );
    let columns = r#"<tableColumn id="1" name="Item"/><tableColumn id="2" name="Total"><calculatedColumnFormula>Sales[[#This Row],[Rate]]*2</calculatedColumnFormula></tableColumn><tableColumn id="3" name="Rate"/>"#;
    let filter = r#"<autoFilter ref="A1:C4"/>"#;
    let editor = changed(
        table_of("", filter, columns, other),
        "delete_columns",
        &json!("C"),
        1,
    );
    assert_eq!(
        state(&editor),
        (
            "A1:B4".to_owned(),
            "A1:B4".to_owned(),
            "Item Total".to_owned()
        )
    );
    assert_eq!(values(&editor, TABLE, "tableColumns", "count"), ["2"]);
    assert_formulas(
        &editor,
        OTHER,
        &[("A1", "SUM(#REF!)"), ("B1", "SUM(Sales[Total])")],
    );
    assert!(xml(&editor, OTHER).contains("<formula>SUM(#REF!)&gt;1</formula>"));
    assert!(xml(&editor, TABLE).contains("<calculatedColumnFormula>#REF!*2<"));
    assert!(xml(&editor, MAIN).contains(r#"name="Rates">#REF!<"#));
}

#[test]
fn the_formulas_of_a_table_of_another_sheet_move() {
    let content = format!(
        r#"<table {NAMESPACES} id="1" name="T" displayName="T" ref="A1:A3" totalsRowShown="0"><tableColumns count="1"><tableColumn id="1" name="Item"><calculatedColumnFormula>Data!$C$3+C3</calculatedColumnFormula><totalsRowFormula>SUM(Data!C2:C4)</totalsRowFormula></tableColumn></tableColumns></table>"#
    );
    let of = |text: &str| {
        let data = r#"<sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Item</t></is></c></row></sheetData><tableParts count="1"><tablePart r:id="rId1"/></tableParts>"#;
        with_part(
            workbook_of(SpreadsheetKind::Workbook, "<sheetData/>", data, ""),
            (OTHER, TABLE),
            (
                table_definition::CONTENT_TYPE,
                &table_definition::RELATIONSHIP_TYPE,
            ),
            text,
        )
    };
    let editor = changed(of(&content), "insert_rows", &json!(3_i32), 1);
    let table = xml(&editor, TABLE);
    assert!(table.contains(">Data!$C$4+C3<"), "{table}");
    assert!(table.contains(">SUM(Data!C2:C5)<"), "{table}");
    assert_eq!(state(&editor).0, "A1:A3");
    let unread = refused_as_it_is(of(&content.replace("+C3", "+")));
    assert!(
        unread.starts_with(&format!("{TABLE} holds a formula that cannot be read")),
        "{unread}"
    );
}

#[test]
fn a_filter_of_a_table_counts_its_columns_anew() {
    let filter = r#"<autoFilter ref="A1:C4"><filterColumn colId="1"><filters><filter val="4"/></filters></filterColumn><filterColumn colId="2"><filters><filter val="1"/></filters></filterColumn></autoFilter><sortState ref="A2:C4"><sortCondition ref="B2:B4"/><sortCondition ref="C2:C4"/></sortState>"#;
    let of = || table_of("", filter, COLUMNS, "<sheetData/>");
    let inserted = changed(of(), "insert_columns", &json!("C"), 1);
    assert_eq!(
        values(&inserted, TABLE, "filterColumn", "colId"),
        ["1", "3"]
    );
    let deleted = changed(of(), "delete_columns", &json!("B"), 1);
    assert_eq!(values(&deleted, TABLE, "filterColumn", "colId"), ["1"]);
    assert_eq!(values(&deleted, TABLE, "sortState", "ref"), ["A2:B4"]);
    assert_eq!(values(&deleted, TABLE, "sortCondition", "ref"), ["B2:B4"]);
}

#[test]
fn what_a_table_must_keep_is_not_deleted() {
    let end = "of the table `Sales`, which must keep";
    let of = || plain("<sheetData/>");
    let cases = [
        (
            "delete_rows",
            json!(1_i32),
            1,
            format!("Data!A1:C1 is the header row {end} it"),
        ),
        (
            "delete_rows",
            json!(2_i32),
            3,
            format!("Data!A2:C4 holds every data row {end} one"),
        ),
        (
            "delete_columns",
            json!("A"),
            3,
            format!("Data!A1:C4 holds every column {end} one"),
        ),
    ];
    for (op, line, count, expected) in cases {
        assert_eq!(refused(of(), op, &line, count), expected);
    }
    let totals = table_of(r#" totalsRowCount="1""#, "", COLUMNS, "<sheetData/>");
    assert_eq!(
        refused(totals, "delete_rows", &json!(4_i32), 1),
        format!("Data!A4:C4 is the totals row {end} it")
    );
}

#[test]
fn a_table_pushed_off_the_sheet_is_refused() {
    let content = format!(
        r#"<table {NAMESPACES} id="1" name="T" displayName="T" ref="A1:A4" headerRowCount="0"><tableColumns count="1"><tableColumn id="1" name="Item"/></tableColumns></table>"#
    );
    let data = r#"<sheetData/><tableParts count="1"><tablePart r:id="rId1"/></tableParts>"#;
    let xlsx = with_part(
        workbook_of(SpreadsheetKind::Workbook, data, "<sheetData/>", ""),
        (DATA, TABLE),
        (
            table_definition::CONTENT_TYPE,
            &table_definition::RELATIONSHIP_TYPE,
        ),
        &content,
    );
    assert_eq!(
        refused(xlsx, "insert_rows", &json!(4_i32), LAST_ROW - 3),
        "Data!A1:A4 is the table `T`, which would be pushed past the sheet's last row or column"
    );
}

#[test]
fn a_calculated_cell_of_the_table_keeps_its_column() {
    let editor = changed(sales(), "insert_columns", &json!("C"), 1);
    assert_formulas(&editor, DATA, &[("D2", "Sales[[#This Row],[Total]]*2")]);
    assert_eq!(state(&editor).2, "Item Total Column1 Qty");
}

/// The table `Sales` with `attributes`, its part relating a query table when `is_related`.
fn queried(attributes: &str, is_related: bool) -> Xlsx {
    let xlsx = table_of(attributes, "", COLUMNS, "<sheetData/>");
    if !is_related {
        return xlsx;
    }
    let connected = with_part(
        xlsx,
        (MAIN, "/xl/connections.xml"),
        (connections::CONTENT_TYPE, &connections::RELATIONSHIP_TYPE),
        &format!(
            r#"<connections {NAMESPACES}><connection id="1" name="Sales" type="1" refreshedVersion="6"><dbPr connection="DSN=Sales" command="SELECT 1"/></connection></connections>"#
        ),
    );
    with_part(
        connected,
        (TABLE, "/xl/queryTables/queryTable1.xml"),
        (query_table::CONTENT_TYPE, &query_table::RELATIONSHIP_TYPE),
        &format!(
            r#"<queryTable {NAMESPACES} name="Sales" connectionId="1"><queryTableRefresh nextId="4"><queryTableFields count="3"><queryTableField id="1" name="Item" tableColumnId="1"/><queryTableField id="2" name="Total" tableColumnId="2"/><queryTableField id="3" name="Rate" tableColumnId="3"/></queryTableFields></queryTableRefresh></queryTable>"#
        ),
    )
}

/// The table `Sales` with a slicer over the column of the id `column`.
fn sliced(column: u32) -> Xlsx {
    with_part(
        plain("<sheetData/>"),
        (MAIN, "/xl/slicerCaches/slicerCache1.xml"),
        (slicer_cache::CONTENT_TYPE, &slicer_cache::RELATIONSHIP_TYPE),
        &format!(
            r#"<slicerCacheDefinition xmlns="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" name="Slicer_1" sourceName="Rate"><extLst><x:ext xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main" uri="{{2F2917AC-EB37-4324-AD4E-5DD8C200BD13}}" xmlns:x15="http://schemas.microsoft.com/office/spreadsheetml/2010/11/main"><x15:tableSlicerCache tableId="1" column="{column}"/></x:ext></extLst></slicerCacheDefinition>"#
        ),
    )
}

#[test]
fn a_table_a_query_fills_keeps_its_columns() {
    let refusal = "Data!A1:C4 is the table `Sales`, which a query fills; officekit does not \
                   change its columns yet";
    let query = r#" tableType="queryTable""#;
    for (attributes, is_related) in [(query, false), ("", true), (query, true)] {
        let of = || queried(attributes, is_related);
        for (op, line) in [
            ("delete_columns", "A"),
            ("delete_columns", "C"),
            ("insert_columns", "B"),
        ] {
            assert_eq!(refused(of(), op, &json!(line), 1), refusal);
        }
        for (op, line, range) in [
            ("insert_rows", json!(3_i32), "A1:C5"),
            ("delete_rows", json!(3_i32), "A1:C3"),
            ("insert_columns", json!("A"), "B1:D4"),
            ("insert_columns", json!("D"), "A1:C4"),
            ("delete_columns", json!("D"), "A1:C4"),
        ] {
            assert_eq!(state(&changed(of(), op, &line, 1)).0, range);
        }
    }
}

#[test]
fn a_column_a_slicer_names_is_not_deleted() {
    let end = "of the table `Sales`, which a slicer filters";
    for (line, count) in [("C", 1), ("B", 2)] {
        assert_eq!(
            refused(sliced(3), "delete_columns", &json!(line), count),
            format!("Data!C1:C4 is the column `Rate` {end}")
        );
    }
    assert_eq!(
        refused(sliced(2), "delete_columns", &json!("B"), 1),
        format!("Data!B1:B4 is the column `Total` {end}")
    );
    for (op, line, names) in [
        ("delete_columns", json!("B"), "Item Rate"),
        ("delete_columns", json!("F"), "Item Total Rate"),
        ("insert_columns", json!("C"), "Item Total Column1 Rate"),
        ("insert_rows", json!(3_i32), "Item Total Rate"),
        ("delete_rows", json!(3_i32), "Item Total Rate"),
    ] {
        assert_eq!(state(&changed(sliced(3), op, &line, 1)).2, names);
    }
}
