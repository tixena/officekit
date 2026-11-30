use alloc::collections::BTreeMap;

use super::{Formulas, Held, Reason, moved, wrapped};
use crate::parts::kinds::SpreadsheetKind;
use crate::parts::part_root::store;
use crate::parts::worksheet;
use crate::xlsx::Xlsx;
use crate::xlsx::formula::book::Rows;
use crate::xlsx::formula::{
    Book, ErrorValue, Expression, ParseError, ParseErrorReason, parse, written,
};
use crate::xlsx::reference::{Area, CellReference, cell};
use officekit_markup::spreadsheet::{
    Cell, FormulaF, FormulaType, FormulaTypeMember, Row, SheetInformation, Worksheet,
};
use officekit_xml::conformance::ConformanceClass;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::write::WriteOptions;

/// A cell at `at` holding the formula `f`.
fn with(at: &str, f: FormulaF) -> Cell {
    let mut held = Cell::default();
    held.r = Some(at.into());
    held.formula_f = Some(Box::new(f));
    held
}

/// A formula of type `kind`, group `si`, range `range` and text `text`.
fn formula(
    kind: Option<FormulaTypeMember>,
    si: Option<&str>,
    range: Option<&str>,
    text: &str,
) -> FormulaF {
    let mut f = FormulaF::default();
    f.t = kind.map(FormulaType::Member);
    f.si = si.map(Box::from);
    f.r#ref = range.map(Box::from);
    f.value = text.into();
    f
}

/// A cell with no formula.
fn plain(at: &str) -> Cell {
    let mut held = Cell::default();
    held.r = Some(at.into());
    held
}

/// A workbook of one sheet holding `cells`, each in a row of its own.
fn book_of(cells: Vec<Cell>) -> Xlsx {
    let mut xlsx = Xlsx::new(SpreadsheetKind::Workbook).unwrap();
    let main = xlsx.workbook_part().clone();
    let sheet = PartName::new("/xl/worksheets/book1.xml").unwrap();
    let mut root = Worksheet::default();
    root.sheet_data.row = cells
        .into_iter()
        .map(|held| {
            let mut built = Row::default();
            built.cell = vec![held];
            built
        })
        .collect();
    store(
        xlsx.package_mut(),
        &sheet,
        worksheet::CONTENT_TYPE,
        &root,
        ConformanceClass::Transitional,
        WriteOptions::default(),
    )
    .unwrap();
    let id = xlsx
        .package_mut()
        .relate(
            Some(&main),
            &sheet,
            worksheet::RELATIONSHIP_TYPE.transitional,
        )
        .unwrap();
    let mut information = SheetInformation::default();
    information.id = Some(id.into());
    information.name = Some("Sheet1".into());
    information.sheet_id = Some("1".into());
    let mut workbook = xlsx.workbook().unwrap();
    workbook.sheets.sheet_information = vec![information];
    xlsx.set_workbook(&workbook).unwrap();
    xlsx
}

fn at(text: &str) -> CellReference {
    cell(text).unwrap()
}

fn shared_text(held: Option<&Held>) -> Option<String> {
    if let Held::Shared(tree) | Held::Own(tree) = held? {
        Some(written(tree))
    } else {
        None
    }
}

fn moved_text(text: &str, columns: i64, rows: i64) -> String {
    written(&moved(&parse(text).unwrap(), columns, rows))
}

#[test]
fn a_relative_part_moves_and_an_absolute_part_stays() {
    assert_eq!(moved_text("B2*$C$1", 0, 1), "B3*$C$1");
    assert_eq!(moved_text("B2*$C$1", 2, 0), "D2*$C$1");
}

#[test]
fn each_mark_of_a_reference_decides_its_own_part() {
    assert_eq!(moved_text("$B2+B$2", 1, 1), "$B3+C$2");
    assert_eq!(moved_text("$B$2:C3", 1, 1), "$B$2:D4");
    assert_eq!(moved_text("Sheet2!B2", 1, 1), "Sheet2!C3");
    assert_eq!(moved_text("'a!b'!B2", 1, 1), "'a!b'!C3");
}

#[test]
fn a_whole_column_moves_by_columns_and_a_whole_row_by_rows() {
    assert_eq!(moved_text("SUM(B:B)", 1, 1), "SUM(C:C)");
    assert_eq!(moved_text("SUM(3:3)", 1, 1), "SUM(4:4)");
    assert_eq!(moved_text("SUM($B:C)", 1, 5), "SUM($B:D)");
    assert_eq!(moved_text("SUM(3:$5)", 4, 1), "SUM(4:$5)");
}

#[test]
fn names_constants_and_function_names_are_untouched() {
    assert_eq!(
        moved_text("IF(Total>1,\"A1\",{1,2})", 3, 3),
        "IF(Total>1,\"A1\",{1,2})"
    );
}

#[test]
fn a_part_that_leaves_the_sheet_makes_the_reference_an_error() {
    let tree = moved(&parse("A1").unwrap(), -1, 0);
    assert_eq!(tree, Expression::Error(ErrorValue::Reference));
    assert_eq!(moved_text("B1+A5", 0, -1), "#REF!+A4");
    assert_eq!(moved_text("XFD1", 1, 0), "#REF!");
    assert_eq!(moved_text("A1048576", 0, 1), "#REF!");
    assert_eq!(moved_text("Sheet2!A1", -1, 0), "Sheet2!#REF!");
    assert_eq!(moved_text("$A$1", -5, -5), "$A$1");
}

fn wrapped_text(text: &str, columns: i64, rows: i64) -> String {
    written(&wrapped(&parse(text).unwrap(), columns, rows))
}

#[test]
fn a_wrapped_reference_goes_round_past_the_last_column_and_row() {
    assert_eq!(wrapped_text("B1", 16_383, 0), "A1");
    assert_eq!(wrapped_text("A1", 16_383, 0x000F_FFFF), "XFD1048576");
    assert_eq!(wrapped_text("XFD1048576", 1, 1), "A1");
    assert_eq!(wrapped_text("A1:B2", 4, 4), "E5:F6");
    assert_eq!(wrapped_text("$A$1+A$1+$A1", 2, 2), "$A$1+C$1+$A3");
    assert_eq!(wrapped_text("Sheet2!B1", 16_383, 0), "Sheet2!A1");
}

#[test]
fn a_wrapped_tree_changes_only_its_references() {
    assert_eq!(
        wrapped_text("IF(Total>1,\"A1\",{1,2})", 3, 3),
        "IF(Total>1,\"A1\",{1,2})"
    );
    assert_eq!(wrapped_text("Rate*A1+SUM(B:C)", 1, 1), "Rate*B2+SUM(C:D)");
}

#[test]
fn a_shared_group_gives_each_cell_the_master_moved() {
    let shared = Some(FormulaTypeMember::Shared);
    let xlsx = book_of(vec![
        with("D2", formula(shared, Some("0"), Some("D2:D4"), "B2*$C$1")),
        with("D3", formula(shared, Some("0"), None, "")),
        with("E4", formula(shared, Some("0"), None, "")),
    ]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(
        shared_text(book.formula(0, at("D2"))),
        Some("B2*$C$1".to_owned())
    );
    assert_eq!(
        shared_text(book.formula(0, at("D3"))),
        Some("B3*$C$1".to_owned())
    );
    assert_eq!(
        shared_text(book.formula(0, at("E4"))),
        Some("C4*$C$1".to_owned())
    );
    assert_eq!(book.formula(0, at("D9")), None);
}

#[test]
fn two_groups_of_one_sheet_keep_their_own_formulas() {
    let shared = Some(FormulaTypeMember::Shared);
    let xlsx = book_of(vec![
        with("B1", formula(shared, Some("0"), Some("B1:B2"), "A1+1")),
        with("C1", formula(shared, Some("1"), Some("C1:C2"), "A1*2")),
        with("B2", formula(shared, Some("0"), None, "")),
        with("C2", formula(shared, Some("1"), None, "")),
    ]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(
        shared_text(book.formula(0, at("B2"))),
        Some("A2+1".to_owned())
    );
    assert_eq!(
        shared_text(book.formula(0, at("C2"))),
        Some("A2*2".to_owned())
    );
}

#[test]
fn a_shared_cell_with_no_master_is_unread() {
    let shared = Some(FormulaTypeMember::Shared);
    let xlsx = book_of(vec![
        with("B2", formula(shared, Some("3"), None, "")),
        with("B3", formula(shared, None, None, "")),
    ]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(
        book.formula(0, at("B2")),
        Some(&Held::Unread(Reason::NoMaster))
    );
    assert_eq!(
        book.formula(0, at("B3")),
        Some(&Held::Unread(Reason::NoMaster))
    );
}

#[test]
fn a_master_after_its_cells_still_gives_them_its_formula() {
    let shared = Some(FormulaTypeMember::Shared);
    let xlsx = book_of(vec![
        with("A1", formula(shared, Some("0"), None, "")),
        with("A3", formula(shared, Some("0"), Some("A1:A3"), "B3")),
    ]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(
        shared_text(book.formula(0, at("A1"))),
        Some("B1".to_owned())
    );
}

#[test]
fn an_array_formula_holds_every_cell_of_its_range_at_its_offset() {
    let array = Some(FormulaTypeMember::Array);
    let mut master = formula(array, None, Some("B11:B12"), "ROW(A1:A2)");
    master.aca = Some("true".into());
    master.ca = Some("1".into());
    let xlsx = book_of(vec![
        with("B11", master),
        plain("B12"),
        with("B13", formula(None, None, None, "1+1")),
    ]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(
        book.formula(0, at("B11")),
        Some(&Held::Array {
            column: 0,
            formula: 0,
            row: 0
        })
    );
    assert_eq!(
        book.formula(0, at("B12")),
        Some(&Held::Array {
            column: 0,
            formula: 0,
            row: 1
        })
    );
    let arrays = book.arrays(0);
    assert_eq!(arrays.len(), 1);
    assert_eq!(arrays[0].area, Area::new(2, 11, 2, 12));
    assert!(arrays[0].always_calculate);
    assert!(arrays[0].calculate);
    assert_eq!(
        book.record(0, at("B11")).map(|found| found.calculate),
        Some(true)
    );
    assert_eq!(
        shared_text(book.formula(0, at("B13"))),
        Some("1+1".to_owned())
    );
}

#[test]
fn a_cell_of_an_array_range_with_a_formula_of_its_own_belongs_to_the_array() {
    let array = Some(FormulaTypeMember::Array);
    let xlsx = book_of(vec![
        with("B11", formula(array, None, Some("B11:B12"), "ROW(A1:A2)")),
        with("B12", formula(None, None, None, "5")),
    ]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(
        book.formula(0, at("B12")),
        Some(&Held::Array {
            column: 0,
            formula: 0,
            row: 1
        })
    );
}

#[test]
fn a_data_table_marks_every_cell_of_its_range() {
    let table = Some(FormulaTypeMember::DataTable);
    let mut master = formula(table, None, Some("B2:C3"), "");
    master.r1 = Some("A1".into());
    master.dt2_d = Some("1".into());
    let xlsx = book_of(vec![with("B2", master), plain("C3"), plain("D4")]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(book.formula(0, at("B2")), Some(&Held::DataTable));
    assert_eq!(book.formula(0, at("C3")), Some(&Held::DataTable));
    assert_eq!(book.formula(0, at("D4")), None);
}

#[test]
fn an_unreadable_text_and_a_formula_that_assigns_a_name_are_unread() {
    let mut assigns = formula(None, None, None, "A1");
    assigns.bx = Some("true".into());
    let xlsx = book_of(vec![
        with("A1", formula(None, None, None, "SUM(")),
        with("A2", assigns),
    ]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(
        book.formula(0, at("A1")),
        Some(&Held::Unread(Reason::Unreadable(ParseError::new(
            4,
            ParseErrorReason::UnclosedParenthesis
        ))))
    );
    assert_eq!(
        book.formula(0, at("A2")),
        Some(&Held::Unread(Reason::Assigns))
    );
}

#[test]
fn a_group_of_many_cells_reads_the_text_once() {
    let shared = Some(FormulaTypeMember::Shared);
    let mut rows = Rows::new();
    for row in 1_u32..=10_000 {
        let text = if row == 1 { "B1*2" } else { "" };
        let mut found = BTreeMap::new();
        found.insert(1_u32, with("A1", formula(shared, Some("0"), None, text)));
        rows.insert(row, found);
    }
    let mut reads = 0_u32;
    let table = Formulas::of(&rows, &mut |text| {
        reads = reads.saturating_add(1);
        parse(text)
    });
    assert_eq!(reads, 1);
    assert_eq!(table.records.len(), 10_000);
}
