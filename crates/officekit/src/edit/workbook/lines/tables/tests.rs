#![cfg(feature = "transitional")]

use serde_json::{Value, json};

use crate::edit::workbook::WorkbookEditor;
use crate::edit::workbook::lines::tests::{
    assert_formulas, change, changed, refused, refused_as_it_is, values, with_part,
};
use crate::edit::workbook::tests::{
    DATA, MAIN, NAMESPACES, OTHER, held, part, run, sales, value, with_strings, workbook_of, xml,
};
use crate::parts::kinds::SpreadsheetKind;
use crate::parts::{connections, query_table, slicer_cache, table_definition, worksheet};
use crate::xlsx::Xlsx;
use crate::xlsx::reference::LAST_ROW;

const TABLE: &str = "/xl/tables/table1.xml";

/// The columns `Item`, `Total` and `Rate`.
const COLUMNS: &str = r#"<tableColumn id="1" name="Item"/><tableColumn id="2" name="Total"/><tableColumn id="3" name="Rate"/>"#;

/// The columns of the table of [`excel`], two of them with what a totals row shows.
const EXCEL_COLUMNS: &str = r#"<tableColumns count="4"><tableColumn id="1" name="Item" totalsRowLabel="Sum"/><tableColumn id="2" name="Qty"/><tableColumn id="3" name="Rate"/><tableColumn id="4" name="Total" totalsRowFunction="sum"/></tableColumns>"#;

/// The part of the second table of a sheet.
const SECOND: &str = "/xl/tables/table2.xml";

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

/// The sheet the deletes were made on in Excel 365: the table `Sales` over `A1:D4`, or over
/// `A1:D5` with a totals row, three formulas beside it and a merged range below it.
fn excel(has_totals: bool) -> Xlsx {
    excel_with(has_totals, "<sheetData/>", "")
}

/// [`excel`], with `other` on the sheet `Other` and `names` after the workbook's sheets.
fn excel_with(has_totals: bool, other: &str, names: &str) -> Xlsx {
    let text =
        |at: &str, held: &str| format!(r#"<c r="{at}" t="inlineStr"><is><t>{held}</t></is></c>"#);
    let headers: String = [
        ("A1", "Item"),
        ("B1", "Qty"),
        ("C1", "Rate"),
        ("D1", "Total"),
    ]
    .map(|(at, held)| text(at, held))
    .concat();
    let sums = ["SUM(Sales[Rate])", "SUM(Sales[Total])", "SUM(B2:C3:D4)"];
    let rows: Vec<String> = (2..=4)
        .map(|row| {
            let sum = sums
                .get(row - 1)
                .map_or_else(String::new, |sum| format!(r#"<c r="G{row}"><f>{sum}</f></c>"#));
            format!(
                r#"<row r="{row}">{}<c r="B{row}"><v>2</v></c><c r="C{row}"><v>5</v></c><c r="D{row}"><v>10</v></c>{sum}</row>"#,
                text(&format!("A{row}"), "Pen")
            )
        })
        .collect();
    let (totals, below, attributes) = if has_totals {
        (
            format!(
                r#"<row r="5">{}<c r="D5"><f>SUBTOTAL(109,Sales[Total])</f></c></row>"#,
                text("A5", "Sum")
            ),
            7_i32,
            r#"ref="A1:D5" totalsRowCount="1""#,
        )
    } else {
        (String::new(), 6_i32, r#"ref="A1:D4""#)
    };
    let data = format!(
        r#"<sheetData><row r="1">{headers}<c r="G1"><f>{}</f></c></row>{}{totals}<row r="{below}">{}</row></sheetData><mergeCells count="1"><mergeCell ref="C{below}:D{below}"/></mergeCells><tableParts count="1"><tablePart r:id="rId1"/></tableParts>"#,
        sums[0],
        rows.concat(),
        text(&format!("C{below}"), "Below"),
    );
    with_part(
        workbook_of(SpreadsheetKind::Workbook, &data, other, names),
        (DATA, TABLE),
        (
            table_definition::CONTENT_TYPE,
            &table_definition::RELATIONSHIP_TYPE,
        ),
        &format!(
            r#"<table {NAMESPACES} id="1" name="Sales" displayName="Sales" {attributes}><autoFilter ref="A1:D4"/>{EXCEL_COLUMNS}</table>"#
        ),
    )
}

/// The table part is that of [`excel`] with `attributes` and the filter's range `filter`.
fn assert_excel_table(editor: &WorkbookEditor, attributes: &str, filter: &str) {
    let expected = format!(
        r#"displayName="Sales" {attributes}><autoFilter ref="{filter}"/>{EXCEL_COLUMNS}</table>"#
    );
    let table = xml(editor, TABLE);
    assert!(table.ends_with(&expected), "{table}");
}

/// The cells of `Data` that the sheet holds.
fn places(editor: &WorkbookEditor) -> String {
    values(editor, DATA, "c", "r").join(" ")
}

/// A row inserted above the table moves it to `range`.
fn assert_edited_again(mut editor: WorkbookEditor, range: &str) {
    change(&mut editor, "insert_rows", &json!(1_i32), 1);
    assert_eq!(state(&editor).0, range);
}

#[test]
fn a_deleted_totals_row_leaves_what_excel_leaves() {
    let editor = changed(excel(true), "delete_rows", &json!(5_i32), 1);
    assert_excel_table(&editor, r#"ref="A1:D4" totalsRowShown="0""#, "A1:D4");
    assert_eq!(values(&editor, DATA, "row", "r"), ["1", "2", "3", "4", "6"]);
    assert_eq!(values(&editor, DATA, "mergeCell", "ref"), ["C6:D6"]);
    assert_edited_again(editor, "A2:D5");
}

#[test]
fn deleted_data_rows_leave_the_first_one_empty_as_excel_does() {
    let editor = changed(excel(false), "delete_rows", &json!(2_i32), 3);
    assert_excel_table(&editor, r#"ref="A1:D2" insertRow="1""#, "A1:D2");
    assert_eq!(places(&editor), "A1 B1 C1 D1 G1 G2 C4");
    assert_formulas(
        &editor,
        DATA,
        &[("G1", "SUM(Sales[Rate])"), ("G2", "SUM(Sales[Total])")],
    );
    assert_eq!(value(&editor, "G2").as_deref(), Some("0"));
    assert_eq!(values(&editor, DATA, "mergeCell", "ref"), ["C4:D4"]);
    assert_edited_again(editor, "A2:D3");
}

#[test]
fn deleted_data_rows_take_the_rows_below_with_them() {
    let editor = changed(excel(false), "delete_rows", &json!(2_i32), 5);
    assert_excel_table(&editor, r#"ref="A1:D2" insertRow="1""#, "A1:D2");
    assert_eq!(places(&editor), "A1 B1 C1 D1 G1 G2");
    assert!(!xml(&editor, DATA).contains("mergeCell"));
    assert_edited_again(editor, "A2:D3");
}

#[test]
fn deleted_data_rows_leave_or_take_the_totals_row() {
    let kept = changed(excel(true), "delete_rows", &json!(2_i32), 3);
    assert_excel_table(
        &kept,
        r#"ref="A1:D3" totalsRowCount="1" insertRow="1""#,
        "A1:D2",
    );
    assert_eq!(places(&kept), "A1 B1 C1 D1 G1 G2 A3 D3 C5");
    let taken = changed(excel(true), "delete_rows", &json!(2_i32), 4);
    assert_excel_table(
        &taken,
        r#"ref="A1:D2" insertRow="1" totalsRowShown="0""#,
        "A1:D2",
    );
    assert_eq!(places(&taken), "A1 B1 C1 D1 G1 G2 C4");
    assert_edited_again(taken, "A2:D3");
}

#[test]
fn an_empty_data_row_is_kept_when_it_is_deleted_again() {
    let mut editor = changed(excel(false), "delete_rows", &json!(2_i32), 3);
    change(&mut editor, "delete_rows", &json!(2_i32), 1);
    assert_excel_table(&editor, r#"ref="A1:D2" insertRow="1""#, "A1:D2");
    assert_eq!(places(&editor), "A1 B1 C1 D1 G1 G2 C4");
}

/// `xlsx` with the table `Costs` over the range `range`, with `attributes` and the one column
/// `column`, on the sheet `sheet`.
fn with_costs(xlsx: Xlsx, sheet: &str, range: &str, attributes: &str, column: &str) -> Xlsx {
    with_part(
        xlsx,
        (sheet, SECOND),
        (
            table_definition::CONTENT_TYPE,
            &table_definition::RELATIONSHIP_TYPE,
        ),
        &format!(
            r#"<table {NAMESPACES} id="2" name="Costs" displayName="Costs" ref="{range}"{attributes}><tableColumns count="1">{column}</tableColumns></table>"#
        ),
    )
}

/// A sheet with two tables: `Sales` over `A1:C4`, and `Costs`, which has no header row, over
/// `range`.
fn two_tables(range: &str) -> Xlsx {
    let mut xlsx = plain("<sheetData/>");
    let sheet = part(DATA);
    let bytes = xlsx.package().part_bytes(&sheet).unwrap();
    let content = String::from_utf8(bytes).unwrap().replace(
        r#"<tableParts count="1"><tablePart r:id="rId1"/>"#,
        r#"<tableParts count="2"><tablePart r:id="rId1"/><tablePart r:id="rId2"/>"#,
    );
    xlsx.package_mut()
        .set_part_bytes(&sheet, worksheet::CONTENT_TYPE, content.as_bytes())
        .unwrap();
    let column = r#"<tableColumn id="1" name="Cost"/>"#;
    with_costs(xlsx, DATA, range, r#" headerRowCount="0""#, column)
}

#[test]
fn each_table_with_no_data_row_left_keeps_its_first() {
    let editor = changed(two_tables("E6:E8"), "delete_rows", &json!(2_i32), 7);
    assert_eq!(state(&editor).0, "A1:C2");
    assert_eq!(values(&editor, SECOND, "table", "ref"), ["E3"]);
    for of in [TABLE, SECOND] {
        assert_eq!(values(&editor, of, "table", "insertRow"), ["1"]);
    }
    assert_eq!(places(&editor), "A1 B1 C1");
}

/// The row the second table keeps is an empty data row of the first, which has two then.
#[test]
fn a_row_kept_for_a_table_is_emptied_in_the_one_beside_it() {
    let editor = changed(two_tables("E3:E4"), "delete_rows", &json!(2_i32), 3);
    assert_eq!(state(&editor).0, "A1:C3");
    assert_eq!(values(&editor, TABLE, "table", "insertRow").concat(), "");
    assert_eq!(values(&editor, SECOND, "table", "ref"), ["E3"]);
    assert_eq!(values(&editor, SECOND, "table", "insertRow"), ["1"]);
    assert_eq!(places(&editor), "A1 B1 C1");
}

#[test]
fn every_column_deleted_deletes_the_table_as_excel_does() {
    let editor = changed(excel(false), "delete_columns", &json!("A"), 4);
    let package = editor.xlsx().package();
    assert!(!package.contains(&part(TABLE)));
    assert_eq!(package.content_type(&part(TABLE)), None);
    assert!(!package.contains(&part("/xl/worksheets/_rels/sheet1.xml.rels")));
    let sheet = xml(&editor, DATA);
    assert!(!sheet.contains("tablePart"), "{sheet}");
    assert!(!sheet.contains("mergeCell"), "{sheet}");
    assert_eq!(places(&editor), "C1 C2 C3");
    for (at, text) in [
        ("C1", "SUM(#REF!)"),
        ("C2", "SUM(#REF!)"),
        ("C3", "SUM(#REF!:#REF!)"),
    ] {
        assert_formulas(&editor, DATA, &[(at, text)]);
        assert_eq!(value(&editor, at).as_deref(), Some("#REF!"));
        assert_eq!(held(&editor, DATA, at)[0].as_deref(), Some("e"));
    }
    let mut again = editor;
    change(&mut again, "insert_rows", &json!(1_i32), 1);
    assert_eq!(places(&again), "C2 C3 C4");
}

#[test]
fn a_deleted_table_leaves_ref_errors_wherever_it_is_named() {
    let texts = [
        "ROWS(Sales)",
        "SUM(Sales[Rate])",
        "ROWS(Sales[#All])",
        "Sales[[#Headers],[Rate]]",
        "SUM(Sales[[Item]:[Total]])",
    ];
    let cells: Vec<String> = (1_u32..)
        .zip(texts)
        .map(|(row, text)| format!(r#"<row r="{row}"><c r="C{row}"><f>{text}</f></c></row>"#))
        .collect();
    let other = format!(
        r#"<sheetData>{}</sheetData><conditionalFormatting sqref="C1"><cfRule type="expression" priority="1"><formula>ROWS(Sales)&gt;1</formula></cfRule></conditionalFormatting><tableParts count="1"><tablePart r:id="rId1"/></tableParts>"#,
        cells.concat()
    );
    let names = r#"<definedNames><definedName name="All">Sales</definedName><definedName name="Rates">Sales[Rate]</definedName></definedNames>"#;
    let column = r#"<tableColumn id="1" name="Cost"><calculatedColumnFormula>ROWS(Sales)+SUM(Sales[Rate])</calculatedColumnFormula><totalsRowFormula>SUM(Sales[Total])</totalsRowFormula></tableColumn>"#;
    let xlsx = with_costs(
        excel_with(false, &other, names),
        OTHER,
        "A1:A3",
        r#" headerRowCount="0""#,
        column,
    );
    let editor = changed(xlsx, "delete_columns", &json!("A"), 4);
    assert_formulas(
        &editor,
        OTHER,
        &[
            ("C1", "ROWS(#REF!)"),
            ("C2", "SUM(#REF!)"),
            ("C3", "ROWS(#REF!)"),
            ("C4", "#REF!"),
            ("C5", "SUM(#REF!)"),
        ],
    );
    assert!(xml(&editor, OTHER).contains("<formula>ROWS(#REF!)&gt;1</formula>"));
    let main = xml(&editor, MAIN);
    assert!(main.contains(r#"name="All">#REF!<"#), "{main}");
    assert!(main.contains(r#"name="Rates">#REF!<"#), "{main}");
    let costs = xml(&editor, SECOND);
    assert!(costs.contains(">ROWS(#REF!)+SUM(#REF!)<"), "{costs}");
    assert!(costs.contains("<totalsRowFormula>SUM(#REF!)<"), "{costs}");
}

#[test]
fn a_deleted_table_leaves_the_other_table_of_its_sheet() {
    let editor = changed(two_tables("E3:E4"), "delete_columns", &json!("A"), 3);
    let package = editor.xlsx().package();
    assert!(!package.contains(&part(TABLE)));
    assert_eq!(values(&editor, SECOND, "table", "ref"), ["B3:B4"]);
    let sheet = xml(&editor, DATA);
    let left = r#"<tableParts count="1"><tablePart r:id="rId2"/></tableParts>"#;
    assert!(sheet.contains(left), "{sheet}");
}

#[test]
fn a_value_in_the_empty_row_of_a_table_makes_it_a_data_row() {
    let insert_row = |at: &str, given: Value| {
        let mut editor = changed(excel(false), "delete_rows", &json!(2_i32), 3);
        let batch = json!([{"op": "set_cells", "at": at, "values": [[given]]}]);
        run(&mut editor, &batch, false).unwrap();
        assert_eq!(editor.findings(), []);
        assert_eq!(state(&editor).0, "A1:D2");
        values(&editor, TABLE, "table", "insertRow")
    };
    for at in ["Data!A2", "Data!D2"] {
        assert!(insert_row(at, json!("Pen")).is_empty(), "{at}");
    }
    for at in ["Data!A1", "Data!A3", "Data!E2", "Data!G2", "Other!A2"] {
        assert_eq!(insert_row(at, json!("Pen")), ["1"], "{at}");
    }
    assert_eq!(insert_row("Data!A2", Value::Null), ["1"]);
}

/// Excel 365 greys out Delete for the header row of a table.
#[test]
fn a_header_row_is_not_deleted() {
    for count in [1, 2, 9] {
        assert_eq!(
            refused(excel(false), "delete_rows", &json!(1_i32), count),
            "Data!A1:D1 is the header row of the table `Sales`, which must keep it"
        );
    }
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
        assert_eq!(refused(of(), "delete_columns", &json!("A"), 3), refusal);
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
    for (line, count) in [("C", 1), ("B", 2), ("A", 3)] {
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
