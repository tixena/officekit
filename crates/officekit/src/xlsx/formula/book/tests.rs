use core::ptr;

use super::{
    Book, Code, Definition, Reference, References, Sheets, intersection, range, references,
    references_at, resolve, structured, table_data, union,
};
use crate::parts::kinds::SpreadsheetKind;
use crate::parts::part_root::store;
use crate::parts::{chartsheet, table_definition, worksheet};
use crate::xlsx::Xlsx;
use crate::xlsx::formula::{
    ErrorValue, Expression, StructuredItem, fixture, parse, parse_defined_name,
};
use crate::xlsx::number_format::DateSystem;
use crate::xlsx::reference::{Absolute, Area, CellReference, LAST_COLUMN, LAST_ROW, Marks};
use officekit_markup::spreadsheet::{
    Cell, CellValue, ChartSheet, DefinedName, DefinedNames, FormulaF, Row, SheetInformation, Table,
    TableColumn, Worksheet,
};
use officekit_xml::conformance::ConformanceClass;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::write::WriteOptions;

/// The sheets of the workbook most tests resolve references in, in order.
const SHEETS: [&str; 8] = [
    "Sheet1",
    "Sheet2",
    "It's",
    "Jan",
    "Feb",
    "Mar",
    "My Sheet",
    "\u{c4}rger",
];

/// What a sheet of a workbook built for a test holds.
enum Holds {
    /// A chart sheet.
    Chart,
    /// A worksheet of these rows.
    Rows(Vec<Row>),
}

/// The marks `first` of the first column and row and `last` of the last ones.
const fn absolute(first: [bool; 2], last: [bool; 2]) -> Absolute {
    Absolute::new(Marks::new(first[0], first[1]), Marks::new(last[0], last[1]))
}

/// A worksheet of one cell at each place `cells` names, each cell holding its place's text.
fn cells_at(cells: &[&str]) -> Holds {
    Holds::Rows(
        cells
            .iter()
            .map(|at| row(None, vec![number(Some(at), at)]))
            .collect(),
    )
}

/// The defined name `defined_name` of `formula`, local to the sheet at `local` of the sheet list
/// when given.
fn defined(defined_name: &str, local: Option<&str>, formula: &str) -> DefinedName {
    let mut element = DefinedName::default();
    element.name = Some(defined_name.into());
    element.local_sheet_id = local.map(Box::from);
    element.value = formula.into();
    element
}

/// A workbook of empty worksheets named `names`, in order.
fn empty_sheets(names: &[&str]) -> Xlsx {
    workbook(
        names
            .iter()
            .map(|sheet_name| (*sheet_name, Holds::Rows(Vec::new())))
            .collect(),
        Vec::new(),
    )
}

fn name(text: &str) -> PartName {
    PartName::new(text).unwrap()
}

/// The cell at `reference`, when it states one, holding `value`.
fn number(reference: Option<&str>, value: &str) -> Cell {
    let mut stored = CellValue::default();
    stored.value = value.into();
    let mut held = Cell::default();
    held.r = reference.map(Box::from);
    held.value = Some(Box::new(stored));
    held
}

/// The row numbered `row_number`, when it states one, holding `cells`.
fn row(row_number: Option<&str>, cells: Vec<Cell>) -> Row {
    let mut built = Row::default();
    built.r = row_number.map(Box::from);
    built.cell = cells;
    built
}

/// The text of the value `held` holds.
fn value(held: Option<&Cell>) -> Option<&str> {
    held?.value.as_deref().map(|stored| &*stored.value)
}

/// A workbook whose sheet list is `sheets`, each a name and what it holds, in order, and whose
/// defined names are `names`.
fn workbook(sheets: Vec<(&str, Holds)>, names: Vec<DefinedName>) -> Xlsx {
    let mut xlsx = Xlsx::new(SpreadsheetKind::Workbook).unwrap();
    let main = xlsx.workbook_part().clone();
    let mut list = Vec::new();
    for (index, (sheet_name, holds)) in (1_u32..).zip(sheets) {
        let (part, relationship_type) = match holds {
            Holds::Chart => {
                let chart = name(&format!("/xl/chartsheets/sheet{index}.xml"));
                store(
                    xlsx.package_mut(),
                    &chart,
                    chartsheet::CONTENT_TYPE,
                    &ChartSheet::default(),
                    ConformanceClass::Transitional,
                    WriteOptions::default(),
                )
                .unwrap();
                (chart, chartsheet::RELATIONSHIP_TYPE)
            }
            Holds::Rows(rows) => {
                let sheet = name(&format!("/xl/worksheets/book{index}.xml"));
                let mut root = Worksheet::default();
                root.sheet_data.row = rows;
                store(
                    xlsx.package_mut(),
                    &sheet,
                    worksheet::CONTENT_TYPE,
                    &root,
                    ConformanceClass::Transitional,
                    WriteOptions::default(),
                )
                .unwrap();
                (sheet, worksheet::RELATIONSHIP_TYPE)
            }
        };
        let id = xlsx
            .package_mut()
            .relate(Some(&main), &part, relationship_type.transitional)
            .unwrap();
        let mut information = SheetInformation::default();
        information.id = Some(id.into());
        information.name = Some(sheet_name.into());
        information.sheet_id = Some(index.to_string().into());
        list.push(information);
    }
    let mut root = xlsx.workbook().unwrap();
    root.sheets.sheet_information = list;
    if !names.is_empty() {
        let mut list_of_names = DefinedNames::default();
        list_of_names.defined_name = names;
        root.defined_names = Some(Box::new(list_of_names));
    }
    xlsx.set_workbook(&root).unwrap();
    xlsx
}

#[test]
fn a_cell_and_a_rectangle_give_their_area_with_its_edges_in_order() {
    let xlsx = empty_sheets(&SHEETS);
    let book = Book::of(&xlsx).unwrap();
    let found =
        |text: &str| resolve(text, &book).map(|reference| (reference.area, reference.sheets));
    assert_eq!(found("C3"), Ok((Area::new(3, 3, 3, 3), Sheets::Own)));
    assert_eq!(found("C3:D9"), Ok((Area::new(3, 3, 4, 9), Sheets::Own)));
    assert_eq!(found("D9:C3"), found("C3:D9"));
    assert_eq!(found("d3:C9"), found("C3:D9"));
}

#[test]
fn each_dollar_mark_is_kept_with_its_edge() {
    let xlsx = empty_sheets(&SHEETS);
    let book = Book::of(&xlsx).unwrap();
    let marks = |text: &str| resolve(text, &book).map(|reference| reference.absolute);
    assert_eq!(marks("C3"), Ok(Absolute::default()));
    assert_eq!(marks("$C3"), Ok(absolute([true, false], [true, false])));
    assert_eq!(marks("C$3"), Ok(absolute([false, true], [false, true])));
    assert_eq!(marks("$C$3:D9"), Ok(absolute([true, true], [false, false])));
    // $D9:C$3 is C3:D9 whose last column and first row were written with $.
    assert_eq!(
        resolve("$D9:C$3", &book).map(|reference| (reference.area, reference.absolute)),
        Ok((
            Area::new(3, 3, 4, 9),
            absolute([false, true], [true, false])
        ))
    );
}

#[test]
fn a_whole_column_and_a_whole_row_reach_the_sheet_s_limits() {
    let xlsx = empty_sheets(&SHEETS);
    let book = Book::of(&xlsx).unwrap();
    let found =
        |text: &str| resolve(text, &book).map(|reference| (reference.area, reference.absolute));
    assert_eq!(
        found("C:C"),
        Ok((Area::new(3, 1, 3, LAST_ROW), Absolute::default()))
    );
    assert_eq!(
        found("3:3"),
        Ok((Area::new(1, 3, LAST_COLUMN, 3), Absolute::default()))
    );
    assert_eq!(
        found("$D:C"),
        Ok((
            Area::new(3, 1, 4, LAST_ROW),
            absolute([false, false], [true, false])
        ))
    );
    assert_eq!(
        resolve("Sheet2!$5:3", &book),
        Ok(Reference::new(
            Area::new(1, 3, LAST_COLUMN, 5),
            absolute([false, false], [false, true]),
            Sheets::One(1)
        ))
    );
}

#[test]
fn another_sheet_s_name_gives_its_index_without_regard_to_case() {
    let xlsx = empty_sheets(&SHEETS);
    let book = Book::of(&xlsx).unwrap();
    let sheets = |text: &str| resolve(text, &book).map(|reference| reference.sheets);
    assert_eq!(sheets("Sheet2!A1"), Ok(Sheets::One(1)));
    assert_eq!(sheets("SHEET2!A1"), Ok(Sheets::One(1)));
    assert_eq!(sheets("Sheet1!A1"), Ok(Sheets::One(0)));
    assert_eq!(book.sheet("my sheet"), Some(6));
    assert_eq!(book.sheet("\u{e4}rger"), Some(7));
    assert_eq!(book.sheet("Sheet3"), None);
    assert_eq!(book.sheet_name(1), Some("Sheet2"));
    assert_eq!(book.sheet_name(8), None);
    assert_eq!(book.sheet_count(), 8);
}

#[test]
fn a_quoted_name_reads_two_apostrophes_as_one() {
    let xlsx = empty_sheets(&SHEETS);
    let book = Book::of(&xlsx).unwrap();
    let sheets = |text: &str| resolve(text, &book).map(|reference| reference.sheets);
    assert_eq!(sheets("'It''s'!A1"), Ok(Sheets::One(2)));
    assert_eq!(sheets("'My Sheet'!$A$1:B2"), Ok(Sheets::One(6)));
    assert_eq!(sheets("'Sheet2'!A1"), Ok(Sheets::One(1)));
    // The reader gives the reference as written, apostrophes and all.
    let tree = parse("'It''s'!A1").unwrap();
    assert_eq!(tree, Expression::Reference("'It''s'!A1".to_owned()));
    assert_eq!(
        references(&tree, &book).map(|found| found.map(|areas| areas.areas)),
        Some(Ok(vec![Reference::new(
            Area::new(1, 1, 1, 1),
            Absolute::default(),
            Sheets::One(2)
        )]))
    );
}

#[test]
fn a_span_runs_from_the_first_sheet_to_the_last_in_the_workbook_s_order() {
    let xlsx = empty_sheets(&SHEETS);
    let book = Book::of(&xlsx).unwrap();
    let sheets = |text: &str| resolve(text, &book).map(|reference| reference.sheets);
    assert_eq!(sheets("Jan:Mar!C3"), Ok(Sheets::Span(3, 5)));
    assert_eq!(sheets("Mar:Jan!C3"), Ok(Sheets::Span(3, 5)));
    assert_eq!(sheets("'Jan:Feb'!C3"), Ok(Sheets::Span(3, 4)));
    assert_eq!(sheets("Feb:feb!C3"), Ok(Sheets::One(4)));
}

#[test]
fn a_sheet_the_workbook_lacks_and_a_ref_give_ref() {
    let xlsx = empty_sheets(&SHEETS);
    let book = Book::of(&xlsx).unwrap();
    for text in [
        "Nope!A1",
        "'Nope'!A1",
        "Jan:Nope!A1",
        "Sheet1!#REF!",
        "#REF!",
        "#REF!A1",
        "'Sheet1!A1",
        "'Sheet1'A1",
        "Sheet1!",
        "Sheet1!A0",
        "Rate",
    ] {
        assert_eq!(resolve(text, &book), Err(ErrorValue::Reference), "{text}");
    }
}

#[test]
fn a_workbook_in_brackets_is_another_workbook() {
    let xlsx = empty_sheets(&SHEETS);
    let book = Book::of(&xlsx).unwrap();
    for text in [
        "[Book2.xlsx]Sheet1!A1",
        "[1]Sheet1!$A$1",
        "'[Book 2.xlsx]My Sheet'!A1",
        "[1]Jan:Mar!A1",
        "'C:\\Data\\[Source.xlsx]Sheet1'!A1",
    ] {
        assert_eq!(
            resolve(text, &book).map(|reference| (reference.area, reference.sheets)),
            Ok((Area::new(1, 1, 1, 1), Sheets::External)),
            "{text}"
        );
    }
    assert_eq!(
        resolve("[1]Sheet1!#REF!", &book),
        Err(ErrorValue::Reference)
    );
}

#[test]
fn the_range_holds_both_the_union_has_both_and_the_intersection_what_is_common() {
    let xlsx = empty_sheets(&SHEETS);
    let book = Book::of(&xlsx).unwrap();
    let rectangle = resolve("A1:B2", &book).unwrap();
    let corner = resolve("C3", &book).unwrap();
    assert_eq!(
        range(&rectangle, &corner, None).map(|reference| reference.area),
        Ok(Area::new(1, 1, 3, 3))
    );
    assert_eq!(
        union(&References::from(rectangle), &References::from(corner)).areas,
        [rectangle, corner]
    );
    assert_eq!(
        intersection(&References::from(rectangle), &References::from(corner)),
        Err(ErrorValue::Null)
    );
    let areas = |text: &str| {
        references(&parse(text).unwrap(), &book).map(|found| {
            found.map(|list| {
                list.areas
                    .iter()
                    .map(|reference| reference.area)
                    .collect::<Vec<Area>>()
            })
        })
    };
    // Section 18.17.2.2's two examples of the intersection.
    assert_eq!(
        areas("(B1:C1) (C1:D1)"),
        Some(Ok(vec![Area::new(3, 1, 3, 1)]))
    );
    assert_eq!(
        areas("(B1:D1) (B1,D1)"),
        Some(Ok(vec![Area::new(2, 1, 2, 1), Area::new(4, 1, 4, 1)]))
    );
    assert_eq!(areas("A1:B2 C3"), Some(Err(ErrorValue::Null)));
    assert_eq!(
        areas("(A1:B2,C3)"),
        Some(Ok(vec![Area::new(1, 1, 2, 2), Area::new(3, 3, 3, 3)]))
    );
    assert_eq!(areas("A1:B2:C3"), Some(Ok(vec![Area::new(1, 1, 3, 3)])));
}

#[test]
fn a_range_stays_on_one_sheet() {
    let xlsx = empty_sheets(&SHEETS);
    let book = Book::of(&xlsx).unwrap();
    let found = |text: &str| {
        references(&parse(text).unwrap(), &book).map(|areas| areas.map(|list| list.areas))
    };
    // The reader parts Sheet2!A1:B2 into Sheet2!A1, the range operator and B2.
    assert_eq!(
        found("Sheet2!$A1:B2"),
        Some(Ok(vec![Reference::new(
            Area::new(1, 1, 2, 2),
            absolute([true, false], [false, false]),
            Sheets::One(1)
        )]))
    );
    assert_eq!(found("Sheet1!A1:Sheet2!B2"), Some(Err(ErrorValue::Value)));
    assert_eq!(found("Sheet1!A1 Sheet2!A1"), Some(Err(ErrorValue::Null)));
    assert_eq!(found("Nope!A1:B2"), Some(Err(ErrorValue::Reference)));
    let own = resolve("A1", &book).unwrap();
    let other = resolve("Sheet2!B2", &book).unwrap();
    assert_eq!(range(&own, &other, None), Err(ErrorValue::Value));
    // Each edge keeps the mark of the operand it comes from.
    let left = resolve("$A1", &book).unwrap();
    let right = resolve("B$2", &book).unwrap();
    assert_eq!(
        range(&left, &right, None).map(|reference| reference.absolute),
        Ok(absolute([true, false], [false, true]))
    );
}

#[test]
fn the_range_over_a_union_spans_every_area_of_both_operands() {
    let xlsx = empty_sheets(&SHEETS);
    let book = Book::of(&xlsx).unwrap();
    let areas = |text: &str| {
        references(&parse(text).unwrap(), &book).map(|found| {
            found.map(|list| list.areas.iter().map(|one| one.area).collect::<Vec<_>>())
        })
    };
    assert_eq!(areas("(A1,A2):A3"), Some(Ok(vec![Area::new(1, 1, 1, 3)])));
    assert_eq!(areas("A1:(A2,A3)"), Some(Ok(vec![Area::new(1, 1, 1, 3)])));
    assert_eq!(areas("(A1,C5):B2"), Some(Ok(vec![Area::new(1, 1, 3, 5)])));
    assert_eq!(areas("(A1,Sheet2!A2):A3"), Some(Err(ErrorValue::Value)));
}

#[test]
fn a_range_between_the_formula_s_own_sheet_and_a_reference_naming_it_is_on_that_sheet() {
    let xlsx = empty_sheets(&SHEETS);
    let book = Book::of(&xlsx).unwrap();
    let found = |text: &str, sheet: usize| {
        references_at(
            &parse(text).unwrap(),
            &book,
            Some((sheet, CellReference::new(9, 9))),
        )
        .map(|areas| areas.map(|list| list.areas))
    };
    let on = |sheets| {
        Reference::new(
            Area::new(1, 1, 2, 2),
            absolute([false, false], [false, false]),
            sheets,
        )
    };
    assert_eq!(found("(A1):Jan!B2", 3), Some(Ok(vec![on(Sheets::One(3))])));
    assert_eq!(found("Jan!A1:B2", 3), Some(Ok(vec![on(Sheets::One(3))])));
    assert_eq!(found("A1:B2", 3), Some(Ok(vec![on(Sheets::Own)])));
    assert_eq!(found("(A1):Feb!B2", 3), Some(Err(ErrorValue::Value)));
}

#[test]
fn a_range_from_a_reference_to_one_naming_a_sheet_is_the_range_operator() {
    let xlsx = empty_sheets(&SHEETS);
    let book = Book::of(&xlsx).unwrap();
    let found = |text: &str, sheet: usize| {
        references_at(
            &parse(text).unwrap(),
            &book,
            Some((sheet, CellReference::new(9, 9))),
        )
        .map(|areas| areas.map(|list| list.areas))
    };
    let on = |sheets| {
        Reference::new(
            Area::new(1, 1, 2, 2),
            absolute([false, false], [false, false]),
            sheets,
        )
    };
    assert_eq!(found("A1:Sheet1!B2", 0), Some(Ok(vec![on(Sheets::One(0))])));
    assert_eq!(found("A1:Jan!B2", 0), Some(Err(ErrorValue::Value)));
    assert_eq!(found("A1:Jan!B2", 3), Some(Ok(vec![on(Sheets::One(3))])));
    assert_eq!(found("'A1:Sheet1'!B2", 0), Some(Err(ErrorValue::Reference)));
}

#[test]
fn a_sheet_named_like_a_column_and_a_row_reads_as_a_sheet() {
    let xlsx = empty_sheets(&SHEETS);
    let book = Book::of(&xlsx).unwrap();
    let found = |text: &str| {
        references_at(&parse(text).unwrap(), &book, None).map(|areas| areas.map(|list| list.areas))
    };
    let cell_on = |sheets| {
        Reference::new(
            Area::new(1, 1, 1, 1),
            absolute([false, false], [false, false]),
            sheets,
        )
    };
    assert_eq!(found("Sheet2!A1"), Some(Ok(vec![cell_on(Sheets::One(1))])));
    assert_eq!(
        found("Sheet1:Sheet2!A1"),
        Some(Ok(vec![cell_on(Sheets::Span(0, 1))]))
    );
}

#[test]
fn what_is_no_reference_expression_gives_none() {
    let xlsx = empty_sheets(&SHEETS);
    let book = Book::of(&xlsx).unwrap();
    for text in [
        "A1+B1",
        "Rate",
        "SUM(A1:B2)",
        "1",
        "-A1",
        "A1%",
        "{1,2}",
        "\"A1\"",
    ] {
        assert_eq!(references(&parse(text).unwrap(), &book), None, "{text}");
    }
}

#[test]
fn a_structured_reference_is_the_area_of_its_table() {
    let xlsx = empty_sheets(&SHEETS);
    let book = Book::of(&xlsx).unwrap();
    let tree = parse("Table1[Amount]").unwrap();
    assert_eq!(
        tree,
        Expression::StructuredReference {
            items: vec![StructuredItem::Column("Amount".to_owned())],
            table: Some("Table1".to_owned()),
        }
    );
    assert_eq!(references(&tree, &book), None);
    assert_eq!(
        references(&parse("Table1[Amount] A1").unwrap(), &book),
        None
    );
    assert_eq!(book.name("Table1[Amount]", 0), None);

    let with_table = tabled(vec![(
        1,
        table("Table1", "B2:E6", None, None, &["A", "B", "C", "Amount"]),
    )]);
    let tabled_book = Book::of(&with_table).unwrap();
    let found = references(&tree, &tabled_book).unwrap().unwrap();
    assert_eq!(
        found.areas,
        [Reference::new(
            Area::new(5, 3, 5, 6),
            Absolute::default(),
            Sheets::One(0)
        )]
    );
    assert_eq!(tabled_book.name("Table1[Amount]", 0), None);
}

/// A table `display_name` over `range` with the columns `columns`; `header` and `totals` are its
/// `headerRowCount` and `totalsRowCount` when stated.
fn table(
    display_name: &str,
    range: &str,
    header: Option<&str>,
    totals: Option<&str>,
    columns: &[&str],
) -> Table {
    let mut built = Table::default();
    built.display_name = Some(display_name.into());
    built.name = Some(display_name.into());
    built.r#ref = Some(range.into());
    built.header_row_count = header.map(Box::from);
    built.totals_row_count = totals.map(Box::from);
    built.columns.table_column = columns
        .iter()
        .map(|column_name| {
            let mut column = TableColumn::default();
            column.name = Some((*column_name).into());
            column
        })
        .collect();
    built
}

/// The workbook of `empty_sheets(["Sheet1", "Sheet2"])` with each table of `tables` related from
/// the worksheet at its number, counted from 1.
fn tabled(tables: Vec<(u32, Table)>) -> Xlsx {
    let mut xlsx = empty_sheets(&["Sheet1", "Sheet2"]);
    for (index, (sheet, held)) in (1_u32..).zip(tables) {
        let part = name(&format!("/xl/tables/table{index}.xml"));
        store(
            xlsx.package_mut(),
            &part,
            table_definition::CONTENT_TYPE,
            &held,
            ConformanceClass::Transitional,
            WriteOptions::default(),
        )
        .unwrap();
        xlsx.package_mut()
            .relate(
                Some(&name(&format!("/xl/worksheets/book{sheet}.xml"))),
                &part,
                table_definition::RELATIONSHIP_TYPE.transitional,
            )
            .unwrap();
    }
    xlsx
}

/// The one area `formula` stands for in `book`, written in the cell `at`, when it stands for one.
fn structured_area(
    book: &Book<'_>,
    formula: &str,
    at: Option<(usize, CellReference)>,
) -> Option<Area> {
    let found = references_at(&parse(formula).unwrap(), book, at)?.unwrap();
    assert_eq!(found.areas.len(), 1, "{formula}");
    found.areas.first().map(|one| one.area)
}

/// The workbook most structured references are resolved in: `Table1` on Sheet1 over `B2:E6`, a
/// header row, three data rows and a totals row, columns A, B, C and Sales; `Table2` on Sheet2
/// over `A1:B4` with Retail and Wholesale; `Table3` on Sheet2 over `D1:E3` with no header row.
fn tables() -> Xlsx {
    tabled(vec![
        (
            1,
            table(
                "Table1",
                "B2:E6",
                None,
                Some("1"),
                &["A", "B", "C", "Sales"],
            ),
        ),
        (
            2,
            table("Table2", "A1:B4", Some("1"), None, &["Retail", "Wholesale"]),
        ),
        (2, table("Table3", "D1:E3", Some("0"), None, &["X", "Y"])),
    ])
}

#[test]
fn a_table_s_name_alone_gives_what_a_structured_reference_with_no_items_gives() {
    let xlsx = tables();
    let book = Book::of(&xlsx).unwrap();
    let alone = table_data("table1", &book).unwrap();
    assert_eq!(alone.areas.len(), 1);
    assert_eq!(
        alone.areas.first().map(|one| one.area),
        structured_area(&book, "Table1[]", None)
    );
    assert_eq!(
        alone.areas.first().map(|one| one.area),
        Some(Area::new(2, 3, 5, 5))
    );
    assert_eq!(table_data("Table9", &book), None);
    assert_eq!(table_data("Sheet1!Table1", &book), None);
}

#[test]
fn each_keyword_and_each_pair_names_its_rows() {
    let xlsx = tables();
    let book = Book::of(&xlsx).unwrap();
    for (formula, area) in [
        ("Table1[#All]", Some(Area::new(2, 2, 5, 6))),
        ("Table1[#Data]", Some(Area::new(2, 3, 5, 5))),
        ("Table1[#Headers]", Some(Area::new(2, 2, 5, 2))),
        ("Table1[#Totals]", Some(Area::new(2, 6, 5, 6))),
        ("Table1[[#Headers],[#Data]]", Some(Area::new(2, 2, 5, 5))),
        ("Table1[[#Data],[#Totals]]", Some(Area::new(2, 3, 5, 6))),
        ("Table2[#Totals]", None),
        ("Table2[[#Data],[#Totals]]", None),
    ] {
        assert_eq!(structured_area(&book, formula, None), area, "{formula}");
    }
}

#[test]
fn a_column_is_found_by_its_name_and_its_place() {
    let xlsx = tables();
    let book = Book::of(&xlsx).unwrap();
    for (formula, area) in [
        ("Table1[Sales]", Some(Area::new(5, 3, 5, 5))),
        ("Table1[[#All],[A]:[C]]", Some(Area::new(2, 2, 4, 6))),
        ("Table1[[#All],[C]:[A]]", Some(Area::new(2, 2, 4, 6))),
        ("Table1[[#Totals],[Sales]]", Some(Area::new(5, 6, 5, 6))),
        (
            "Table1[[#Headers],[B]:[Sales]]",
            Some(Area::new(3, 2, 5, 2)),
        ),
        ("Table1[Nope]", None),
        ("Table1[[A]:[Nope]]", None),
    ] {
        assert_eq!(structured_area(&book, formula, None), area, "{formula}");
    }
    let found = references(&parse("Table2[Retail]").unwrap(), &book);
    assert_eq!(
        found.unwrap().unwrap().areas.first().map(|one| one.sheets),
        Some(Sheets::One(1))
    );
}

#[test]
fn a_table_and_a_column_are_matched_without_regard_to_case() {
    let xlsx = tables();
    let book = Book::of(&xlsx).unwrap();
    for formula in ["table1[SALES]", "TABLE1[sales]", "Table1[Sales]"] {
        assert_eq!(
            structured_area(&book, formula, None),
            Some(Area::new(5, 3, 5, 5)),
            "{formula}"
        );
    }
}

#[test]
fn this_row_is_the_row_of_the_formula_when_it_is_a_data_row() {
    let xlsx = tables();
    let book = Book::of(&xlsx).unwrap();
    let at = |sheet: usize, column: u32, row: u32| Some((sheet, CellReference::new(column, row)));
    for (formula, cell, area) in [
        ("[@Sales]", at(0, 3, 4), Some(Area::new(5, 4, 5, 4))),
        ("Table1[@Sales]", at(0, 3, 5), Some(Area::new(5, 5, 5, 5))),
        ("[@Sales]", at(0, 3, 2), None),
        ("[@Sales]", at(0, 3, 6), None),
        ("[@Sales]", None, None),
        ("Table1[@Sales]", None, None),
        ("Table1[@Sales]", at(1, 3, 4), None),
        ("Table1[@[A]:[B]]", at(0, 9, 4), Some(Area::new(2, 4, 3, 4))),
    ] {
        assert_eq!(structured_area(&book, formula, cell), area, "{formula}");
    }
}

#[test]
fn a_table_with_no_header_row_starts_its_data_at_its_first_row() {
    let xlsx = tables();
    let book = Book::of(&xlsx).unwrap();
    for (formula, area) in [
        ("Table3[#Headers]", None),
        ("Table3[#Data]", Some(Area::new(4, 1, 5, 3))),
        ("Table3[#All]", Some(Area::new(4, 1, 5, 3))),
        ("Table3[Y]", Some(Area::new(5, 1, 5, 3))),
        ("Table3[[#Headers],[#Data]]", None),
    ] {
        assert_eq!(structured_area(&book, formula, None), area, "{formula}");
    }
}

#[test]
fn an_unnamed_table_is_the_one_that_holds_the_formula() {
    let xlsx = tables();
    let book = Book::of(&xlsx).unwrap();
    let at = |sheet: usize, column: u32, row: u32| Some((sheet, CellReference::new(column, row)));
    for (formula, cell, area) in [
        ("[Sales]", at(0, 3, 4), Some(Area::new(5, 3, 5, 5))),
        ("[Sales]", at(0, 2, 2), Some(Area::new(5, 3, 5, 5))),
        ("[Sales]", at(0, 6, 4), None),
        ("[Sales]", at(0, 1, 4), None),
        ("[Sales]", at(1, 3, 4), None),
        ("[Sales]", None, None),
        ("[Wholesale]", at(1, 1, 3), Some(Area::new(2, 2, 2, 4))),
        ("[Y]", at(1, 4, 1), Some(Area::new(5, 1, 5, 3))),
    ] {
        assert_eq!(structured_area(&book, formula, cell), area, "{formula}");
    }
}

#[test]
fn an_unknown_table_or_another_workbook_s_table_gives_none() {
    let xlsx = tables();
    let book = Book::of(&xlsx).unwrap();
    for formula in ["Nope[Sales]", "[1]!Table1[Sales]", "Table10[Sales]"] {
        assert_eq!(structured_area(&book, formula, None), None, "{formula}");
    }
}

#[test]
fn a_calculated_column_subtracts_the_data_rows_of_two_columns() {
    let xlsx = tables();
    let book = Book::of(&xlsx).unwrap();
    let tree = parse("[Retail]-[Wholesale]").unwrap();
    let at = Some((1, CellReference::new(2, 3)));
    let side = |text: &str| {
        let found = references_at(&parse(text).unwrap(), &book, at)
            .unwrap()
            .unwrap();
        found.areas.first().map(|one| (one.area, one.sheets))
    };
    assert_eq!(
        side("[Retail]"),
        Some((Area::new(1, 2, 1, 4), Sheets::One(1)))
    );
    assert_eq!(
        side("[Wholesale]"),
        Some((Area::new(2, 2, 2, 4), Sheets::One(1)))
    );
    assert_eq!(references_at(&tree, &book, at), None);
}

#[test]
fn structured_references_join_by_the_range_operator() {
    let xlsx = tables();
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(
        structured_area(&book, "Table1[A]:Table1[Sales]", None),
        Some(Area::new(2, 3, 5, 5))
    );
}

#[test]
fn a_sheet_s_own_name_comes_before_the_workbook_s() {
    let xlsx = workbook(
        vec![
            ("Sheet1", Holds::Rows(Vec::new())),
            ("Sheet2", Holds::Rows(Vec::new())),
        ],
        vec![
            defined("Rate", None, "0.1"),
            defined("rate", Some("1"), "0.2"),
            defined("Only", Some("1"), "Sheet2!$A$1"),
        ],
    );
    let book = Book::of(&xlsx).unwrap();
    let found = |defined_name: &str, sheet: usize| {
        book.name(defined_name, sheet)
            .map(|defined| (defined.sheet, defined.definition.clone()))
    };
    assert_eq!(
        found("RATE", 1),
        Some((Some(1), Definition::Formula(Expression::Number(0.2))))
    );
    assert_eq!(
        found("Rate", 0),
        Some((None, Definition::Formula(Expression::Number(0.1))))
    );
    assert_eq!(book.name("Only", 0), None);
    assert_eq!(
        book.name("only", 1).map(|defined| defined.name.as_str()),
        Some("Only")
    );
    assert_eq!(book.name("Missing", 0), None);
}

#[test]
fn a_name_marked_as_code_or_unreadable_is_given_as_such() {
    let mut function = defined("Fn", None, "");
    function.function = Some("1".into());
    let mut macro_name = defined("Mac", None, "");
    macro_name.xlm = Some("true".into());
    let mut procedure = defined("Proc", None, "");
    procedure.vb_procedure = Some("1".into());
    let mut unmarked = defined("Off", None, "1");
    unmarked.function = Some("0".into());
    let xlsx = workbook(
        vec![("Sheet1", Holds::Rows(Vec::new()))],
        vec![
            function,
            macro_name,
            procedure,
            unmarked,
            defined("Broken", None, "SUM("),
            defined("Titles", Some("0"), "Sheet1!$A:$A,Sheet1!$1:$1"),
            defined("Lost", Some("5"), "1"),
        ],
    );
    let book = Book::of(&xlsx).unwrap();
    let definition = |defined_name: &str| {
        book.name(defined_name, 0)
            .map(|found| found.definition.clone())
    };
    assert_eq!(definition("fn"), Some(Definition::Code(Code::Function)));
    assert_eq!(definition("mac"), Some(Definition::Code(Code::Macro)));
    assert_eq!(definition("proc"), Some(Definition::Code(Code::Procedure)));
    assert_eq!(
        definition("Off"),
        Some(Definition::Formula(Expression::Number(1.0)))
    );
    assert_eq!(
        definition("Broken"),
        Some(Definition::Unreadable(
            parse_defined_name("SUM(").unwrap_err()
        ))
    );
    assert_eq!(
        definition("Titles"),
        Some(Definition::Formula(
            parse_defined_name("Sheet1!$A:$A,Sheet1!$1:$1").unwrap()
        ))
    );
    assert_eq!(definition("Lost"), None);
}

#[test]
fn a_reference_in_a_name_s_formula_with_no_sheet_is_on_the_using_cell_s_sheet() {
    let xlsx = workbook(
        vec![
            ("Sheet1", Holds::Rows(Vec::new())),
            ("Sheet2", Holds::Rows(Vec::new())),
        ],
        vec![
            defined("Here", None, "$B$2"),
            defined("There", None, "Sheet2!$B$2"),
        ],
    );
    let book = Book::of(&xlsx).unwrap();
    let sheets = |defined_name: &str| {
        let formula = match book.name(defined_name, 0).map(|found| &found.definition) {
            Some(Definition::Formula(tree)) => Some(tree),
            Some(Definition::Code(_) | Definition::Unreadable(_)) | None => None,
        }?;
        references(formula, &book)?
            .ok()
            .map(|list| list.areas.iter().map(|one| one.sheets).collect::<Vec<_>>())
    };
    assert_eq!(sheets("Here"), Some(vec![Sheets::Own]));
    assert_eq!(sheets("There"), Some(vec![Sheets::One(1)]));
}

#[test]
fn the_used_area_is_the_smallest_that_holds_every_cell() {
    let xlsx = workbook(
        vec![
            ("Data", cells_at(&["C10", "B4", "D2", "C5"])),
            ("Empty", Holds::Rows(Vec::new())),
            ("Chart", Holds::Chart),
        ],
        Vec::new(),
    );
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(book.used(0), Area::new(2, 2, 4, 10));
    assert_eq!(book.used(1), Area::new(1, 1, 1, 1));
    assert_eq!(book.used(2), Area::new(1, 1, 1, 1));
    assert_eq!(book.used(3), Area::new(1, 1, 1, 1));
}

#[test]
fn a_chart_sheet_is_a_sheet_with_no_cells() {
    let xlsx = workbook(
        vec![("Data", cells_at(&["A1"])), ("Chart", Holds::Chart)],
        Vec::new(),
    );
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(book.sheet("chart"), Some(1));
    assert_eq!(
        resolve("Chart!A1", &book).map(|reference| reference.sheets),
        Ok(Sheets::One(1))
    );
    assert_eq!(book.cell(1, CellReference::new(1, 1)), None);
    let everything = Area::new(1, 1, LAST_COLUMN, LAST_ROW);
    assert_eq!(book.cells(1, everything).count(), 0);
    assert_eq!(book.cells(0, everything).count(), 1);
    assert_eq!(book.cells(2, everything).count(), 0);
}

#[test]
fn a_cell_is_found_among_ten_thousand_by_its_row_and_column() {
    let rows: Vec<Row> = (1_u32..=100)
        .map(|row_number| {
            let cells = (1_u32..=100)
                .map(|column| number(None, &format!("{row_number}.{column}")))
                .collect();
            row(Some(&row_number.to_string()), cells)
        })
        .collect();
    let xlsx = workbook(vec![("Grid", Holds::Rows(rows))], Vec::new());
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(
        value(book.cell(0, CellReference::new(57, 83))),
        Some("83.57")
    );
    assert_eq!(
        value(book.cell(0, CellReference::new(100, 100))),
        Some("100.100")
    );
    assert_eq!(book.cell(0, CellReference::new(101, 1)), None);
    assert_eq!(book.used(0), Area::new(1, 1, 100, 100));
    let column: Vec<(CellReference, Option<&str>)> = book
        .cells(0, resolve("C:C", &book).unwrap().area)
        .map(|(at, held)| (at, value(Some(held))))
        .collect();
    assert_eq!(column.len(), 100);
    assert_eq!(
        column.first(),
        Some(&(CellReference::new(3, 1), Some("1.3")))
    );
    assert_eq!(
        column.last(),
        Some(&(CellReference::new(3, 100), Some("100.3")))
    );
    let block: Vec<CellReference> = book
        .cells(0, Area::new(3, 3, 2, 2))
        .map(|(at, _held)| at)
        .collect();
    assert_eq!(
        block,
        [
            CellReference::new(2, 2),
            CellReference::new(3, 2),
            CellReference::new(2, 3),
            CellReference::new(3, 3),
        ]
    );
}

#[test]
fn a_cell_or_a_row_with_no_r_follows_the_one_before_it() {
    let rows = vec![
        row(
            Some("2"),
            vec![
                number(None, "a"),
                number(Some("D2"), "b"),
                number(None, "c"),
            ],
        ),
        row(None, vec![number(None, "d")]),
        row(
            Some("7"),
            vec![
                number(Some("B7"), "e"),
                number(Some("B7"), "f"),
                number(Some("nonsense"), "g"),
                number(None, "h"),
            ],
        ),
    ];
    let xlsx = workbook(vec![("Sheet1", Holds::Rows(rows))], Vec::new());
    let book = Book::of(&xlsx).unwrap();
    let placed: Vec<(CellReference, Option<&str>)> = book
        .cells(0, Area::new(1, 1, LAST_COLUMN, LAST_ROW))
        .map(|(at, held)| (at, value(Some(held))))
        .collect();
    assert_eq!(
        placed,
        [
            (CellReference::new(1, 2), Some("a")),
            (CellReference::new(4, 2), Some("b")),
            (CellReference::new(5, 2), Some("c")),
            (CellReference::new(1, 3), Some("d")),
            (CellReference::new(2, 7), Some("e")),
            (CellReference::new(3, 7), Some("h")),
        ]
    );
}

#[test]
fn a_cell_is_given_as_the_typed_tree_holds_it() {
    let mut held = number(Some("A1"), "7");
    let mut formula = FormulaF::default();
    formula.value = "1+1".into();
    held.formula_f = Some(Box::new(formula));
    let xlsx = workbook(
        vec![(
            "Sheet1",
            Holds::Rows(vec![row(Some("1"), vec![held.clone()])]),
        )],
        Vec::new(),
    );
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(book.cell(0, CellReference::new(1, 1)), Some(&held));
}

#[test]
fn the_book_keeps_the_date_system_the_shared_strings_and_the_workbook() {
    let xlsx = empty_sheets(&["Sheet1"]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(book.date_system(), DateSystem::V1900Transitional);
    assert!(book.strings().is_empty());
    assert!(ptr::eq(book.xlsx(), &raw const xlsx));
}

/// Sheet1 and Sheet2, a `Rate` of the workbook and a `Rate` local to Sheet2.
fn rates() -> Xlsx {
    workbook(
        vec![
            ("Sheet1", Holds::Rows(Vec::new())),
            ("Sheet2", Holds::Rows(Vec::new())),
        ],
        vec![
            defined("Rate", None, "0.1"),
            defined("Rate", Some("1"), "0.2"),
        ],
    )
}

#[test]
fn a_name_with_a_sheet_s_prefix_is_looked_up_from_that_sheet() {
    let xlsx = rates();
    let book = Book::of(&xlsx).unwrap();
    let found = |text: &str, sheet: usize| book.name(text, sheet).map(|defined| defined.sheet);
    assert_eq!(found("Sheet2!Rate", 0), Some(Some(1)));
    assert_eq!(found("Sheet1!Rate", 1), Some(None));
    assert_eq!(found("'Sheet2'!rate", 0), Some(Some(1)));
    assert_eq!(found("sheet2!RATE", 0), Some(Some(1)));
    assert_eq!(found("Rate", 1), Some(Some(1)));
    assert_eq!(found("Rate", 0), Some(None));
    for text in [
        "[1]!Rate",
        "Nope!Rate",
        "Sheet1:Sheet2!Rate",
        "'[1]Sheet1'!Rate",
    ] {
        assert_eq!(found(text, 0), None, "{text}");
    }
}

#[test]
fn a_bare_exclamation_mark_before_a_name_is_looked_up_from_the_using_sheet() {
    let xlsx = rates();
    let book = Book::of(&xlsx).unwrap();
    for sheet in [0, 1] {
        assert_eq!(book.name("!Rate", sheet), book.name("Rate", sheet));
        assert!(book.name("!Rate", sheet).is_some());
    }
}

#[test]
fn a_bare_exclamation_mark_before_a_reference_is_on_the_using_sheet() {
    let xlsx = empty_sheets(&SHEETS);
    let book = Book::of(&xlsx).unwrap();
    let relative = resolve("!A1", &book).unwrap();
    assert_eq!(
        (relative.area, relative.sheets),
        (Area::new(1, 1, 1, 1), Sheets::Own)
    );
    let marked = resolve("!$A$1", &book).unwrap();
    assert_eq!(marked.sheets, Sheets::Own);
    assert_eq!(marked.absolute, absolute([true, true], [true, true]));
    assert_eq!(resolve("!#REF!", &book), Err(ErrorValue::Reference));
    assert_eq!(resolve("!Rate", &book), Err(ErrorValue::Reference));
}

#[test]
fn a_defined_name_of_a_bare_exclamation_mark_reference_is_a_formula() {
    let xlsx = workbook(
        vec![("Sheet1", Holds::Rows(Vec::new()))],
        vec![defined("Here", None, "!A1")],
    );
    let book = Book::of(&xlsx).unwrap();
    let tree = Expression::Reference("!A1".to_owned());
    assert_eq!(
        book.name("Here", 0).map(|held| held.definition.clone()),
        Some(Definition::Formula(tree.clone()))
    );
    let found = references(&tree, &book).unwrap().unwrap();
    assert_eq!(
        found.areas,
        [Reference::new(
            Area::new(1, 1, 1, 1),
            Absolute::default(),
            Sheets::Own
        )]
    );
}

#[test]
fn a_sheet_knows_the_rows_it_marks_hidden_and_the_ones_a_filter_hides() {
    let xlsx = fixture::Built::default()
        .sheet(
            "Sheet1",
            vec![fixture::number("A1", "1"), fixture::number("A5", "5")],
        )
        .sheet("Sheet2", vec![fixture::number("A1", "1")])
        .hide(0, 1)
        .hide(0, 3)
        .hide(0, 5)
        .hide(0, 9)
        .hide(1, 3)
        .filter(0, "A1:A6")
        .xlsx();
    let book = Book::of(&xlsx).unwrap();
    for row in [1_u32, 3, 5, 9] {
        assert!(book.hidden(0, row), "{row}");
    }
    assert!(!book.hidden(0, 2));
    assert!(book.hidden(1, 3));
    assert!(!book.hidden(7, 3));
    // The label row of a filter and a row outside its area are hidden, and no filter's result.
    assert!(book.filtered(0, 3));
    assert!(book.filtered(0, 5));
    assert!(!book.filtered(0, 1));
    assert!(!book.filtered(0, 9));
    assert!(!book.filtered(0, 2));
    assert!(!book.filtered(1, 3));
}

#[test]
fn a_cell_whose_formula_contains_a_call_of_subtotal_is_told_from_one_that_does_not() {
    let xlsx = fixture::one_sheet(vec![
        fixture::formula("A1", "SUBTOTAL(9,B1:B3)", None),
        fixture::formula("A2", "1+SUBTOTAL(9,B1:B3)", None),
        fixture::formula("A3", "SUM(B1:B3)", None),
        fixture::formula("A4", "SUM(1,ecma.subtotal(9,B1))", None),
        fixture::number("A5", "1"),
        fixture::array("A6", "A6:A6", "-SUBTOTAL(9,B1:B3)"),
        fixture::array("A7", "A7:A7", "SUM(B1:B3)"),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let told: Vec<bool> = (1_u32..=8)
        .map(|row| book.subtotal(0, CellReference::new(1, row)))
        .collect();
    assert_eq!(told, [true, true, false, true, false, true, false, false]);
}

/// `Table1` on Sheet1 over `A1:E3` whose columns are written with escapes and spaces at their ends.
fn written_columns() -> Xlsx {
    tabled(vec![(
        1,
        table(
            "Table_x0031_",
            "A1:E3",
            None,
            None,
            &["Unit_x000a_ cost", "A_x0009_B", "Amount ", " Lead", "Plain"],
        ),
    )])
}

#[test]
fn a_column_is_found_by_its_name_with_its_escapes_undone() {
    let xlsx = written_columns();
    let book = Book::of(&xlsx).unwrap();
    for (column, area) in [
        ("Unit\n cost", Some(Area::new(1, 2, 1, 3))),
        ("A\tB", Some(Area::new(2, 2, 2, 3))),
        ("Plain", Some(Area::new(5, 2, 5, 3))),
        ("Unit_x000a_ cost", None),
    ] {
        let items = [StructuredItem::Column(column.to_owned())];
        let found = structured(&items, Some("Table1"), &book, None);
        assert_eq!(found.map(|one| one.area), area, "{column:?}");
    }
}

#[test]
fn a_column_with_spaces_at_its_ends_is_found_by_every_form() {
    let xlsx = written_columns();
    let book = Book::of(&xlsx).unwrap();
    let row = Some((0, CellReference::new(3, 2)));
    for (formula, at, area) in [
        ("Table1[[Amount ]]", None, Some(Area::new(3, 2, 3, 3))),
        ("Table1[Amount]", None, Some(Area::new(3, 2, 3, 3))),
        ("Table1[Lead]", None, Some(Area::new(4, 2, 4, 3))),
        ("Table1[[ Lead]]", None, Some(Area::new(4, 2, 4, 3))),
        ("Table1[@Amount]", row, Some(Area::new(3, 2, 3, 2))),
        ("Table1[Plain]", None, Some(Area::new(5, 2, 5, 3))),
    ] {
        assert_eq!(structured_area(&book, formula, at), area, "{formula}");
    }
}

#[test]
fn only_a_column_is_matched_without_the_spaces_at_its_ends() {
    let xlsx = written_columns();
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(table_data("Table1 ", &book), None);
    assert_eq!(
        table_data("Table1", &book).map(|found| found.areas.len()),
        Some(1)
    );
    let other = tables();
    let named = Book::of(&other).unwrap();
    assert_eq!(named.sheet("Sheet1 "), None);
    assert_eq!(named.sheet("Sheet1"), Some(0));
}
