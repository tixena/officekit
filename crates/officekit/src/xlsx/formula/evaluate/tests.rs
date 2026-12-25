use alloc::collections::BTreeMap;
use core::fmt::Write as _;
use core::sync::atomic::{AtomicUsize, Ordering};

use super::{Calculation, Given, Left, Why, evaluate, evaluate_with, holds};
use crate::parts::kinds::SpreadsheetKind;
use crate::parts::part_root::store;
use crate::parts::{shared_string_table, table_definition, worksheet};
use crate::xlsx::Xlsx;
use crate::xlsx::formula::fixture::text;
use crate::xlsx::formula::{
    Argument, Book, Context, DateOrder, ErrorValue, FUNCTIONS, Function, Locale, Operand, Ranges,
    Source, Value,
};
use crate::xlsx::reference::{CellReference, cell, column_name};
use officekit_markup::spreadsheet::{
    CalculationProperties, Cell, CellType, CellTypeMember, CellValue, DefinedName, DefinedNames,
    FormulaF, FormulaType, FormulaTypeMember, RichTextInline, Row, SharedStringTable,
    SheetInformation, StringItem, Table, TableColumn, Text, Worksheet,
};
use officekit_xml::conformance::ConformanceClass;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::write::WriteOptions;

/// How many times `COUNTED` ran.
static COUNTED_RUNS: AtomicUsize = AtomicUsize::new(0);

/// How many times `TALLIED` ran.
static TALLIED_RUNS: AtomicUsize = AtomicUsize::new(0);

/// The forty function names of the formulas' first groups.
const FORTY: [&str; 40] = [
    "AND",
    "AVERAGE",
    "CONCATENATE",
    "COUNT",
    "COUNTA",
    "COUNTIF",
    "COUNTIFS",
    "DATE",
    "DAVERAGE",
    "DAY",
    "HLOOKUP",
    "HYPERLINK",
    "IF",
    "IFERROR",
    "INDEX",
    "INDIRECT",
    "ISBLANK",
    "ISNUMBER",
    "LEFT",
    "LEN",
    "LOOKUP",
    "MATCH",
    "MAX",
    "MIN",
    "MOD",
    "MONTH",
    "NOT",
    "NOW",
    "OFFSET",
    "OR",
    "RIGHT",
    "ROUND",
    "ROW",
    "SUBTOTAL",
    "SUM",
    "SUMIF",
    "SUMIFS",
    "TODAY",
    "VLOOKUP",
    "YEAR",
];

/// The functions the tests work formulas out with, sorted by name.
static TABLE: &[Function] = &[
    Function {
        arguments: 1..=1,
        name: "COUNTED",
        passed: &[],
        ranges: Ranges::None,
        run: counted,
        volatile: false,
    },
    Function {
        arguments: 0..=0,
        name: "MOMENT",
        passed: &[],
        ranges: Ranges::None,
        run: moment,
        volatile: true,
    },
    Function {
        arguments: 3..=3,
        name: "PICK",
        passed: &[],
        ranges: Ranges::None,
        run: pick,
        volatile: false,
    },
    Function {
        arguments: 1..=1,
        name: "PLACE",
        passed: &[],
        ranges: Ranges::None,
        run: place,
        volatile: false,
    },
    Function {
        arguments: 1..=1,
        name: "SPAN",
        passed: &[],
        ranges: Ranges::None,
        run: span,
        volatile: false,
    },
    Function {
        arguments: 1..=1,
        name: "TALLIED",
        passed: &[],
        ranges: Ranges::None,
        run: tallied,
        volatile: false,
    },
    Function {
        arguments: 0..=255,
        name: "TOTAL",
        passed: &[],
        ranges: Ranges::None,
        run: total,
        volatile: false,
    },
    Function {
        arguments: 1..=1,
        name: "WHERE",
        passed: &[],
        ranges: Ranges::None,
        run: source,
        volatile: false,
    },
];

/// A workbook being built for a test.
#[derive(Default)]
struct Built {
    calculation: Option<CalculationProperties>,
    names: Vec<DefinedName>,
    sheets: Vec<(String, Vec<Cell>)>,
    strings: Vec<String>,
    tables: Vec<(u32, Table)>,
}

impl Built {
    /// The workbook with `calcPr` holding `fullPrecision` and `iterate` as given.
    fn calculating(mut self, full_precision: Option<&str>, iterate: Option<&str>) -> Self {
        let mut properties = CalculationProperties::default();
        properties.full_precision = full_precision.map(Box::from);
        properties.iterate = iterate.map(Box::from);
        self.calculation = Some(properties);
        self
    }

    /// The workbook with the defined name `name` of `formula`, local to the sheet at `local` of
    /// the list when given, and marked as a function when `function`.
    fn name(mut self, name: &str, local: Option<&str>, formula: &str, function: bool) -> Self {
        let mut element = DefinedName::default();
        element.name = Some(name.into());
        element.local_sheet_id = local.map(Box::from);
        element.value = formula.into();
        element.function = function.then(|| Box::from("1"));
        self.names.push(element);
        self
    }

    /// The workbook with a worksheet named `name` holding `cells`.
    fn sheet(mut self, name: &str, cells: Vec<Cell>) -> Self {
        self.sheets.push((name.to_owned(), cells));
        self
    }

    /// The workbook with a shared string table of `strings`.
    fn strings(mut self, strings: &[&str]) -> Self {
        self.strings = strings.iter().map(|each| (*each).to_owned()).collect();
        self
    }

    /// The workbook with the table `name` over `range` on the worksheet at `sheet`, counted from
    /// 1, whose columns are named `columns`.
    fn table(mut self, sheet: u32, name: &str, range: &str, columns: &[&str]) -> Self {
        let mut built = Table::default();
        built.display_name = Some(name.into());
        built.name = Some(name.into());
        built.r#ref = Some(range.into());
        built.columns.table_column = columns
            .iter()
            .map(|column_name| {
                let mut column = TableColumn::default();
                column.name = Some((*column_name).into());
                column
            })
            .collect();
        self.tables.push((sheet, built));
        self
    }

    /// The file.
    fn xlsx(self) -> Xlsx {
        let mut xlsx = Xlsx::new(SpreadsheetKind::Workbook).unwrap();
        let main = xlsx.workbook_part().clone();
        let mut list = Vec::new();
        for (index, (sheet_name, cells)) in (1_u32..).zip(self.sheets) {
            let part = PartName::new(&format!("/xl/worksheets/book{index}.xml")).unwrap();
            let mut rows: BTreeMap<u32, Vec<Cell>> = BTreeMap::new();
            for held in cells {
                let row = held.r.as_deref().and_then(cell).map_or(1, |at| at.row);
                rows.entry(row).or_default().push(held);
            }
            let mut root = Worksheet::default();
            root.sheet_data.row = rows
                .into_iter()
                .map(|(number, held)| {
                    let mut built = Row::default();
                    built.r = Some(number.to_string().into());
                    built.cell = held;
                    built
                })
                .collect();
            store(
                xlsx.package_mut(),
                &part,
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
                    &part,
                    worksheet::RELATIONSHIP_TYPE.transitional,
                )
                .unwrap();
            let mut information = SheetInformation::default();
            information.id = Some(id.into());
            information.name = Some(sheet_name.into());
            information.sheet_id = Some(index.to_string().into());
            list.push(information);
        }
        if !self.strings.is_empty() {
            let part = PartName::new("/xl/sharedStrings.xml").unwrap();
            let mut table = SharedStringTable::default();
            table.string_item = self
                .strings
                .iter()
                .map(|written| {
                    let mut text = Text::default();
                    text.value = written.as_str().into();
                    let mut item = StringItem::default();
                    item.text = Some(Box::new(text));
                    item
                })
                .collect();
            store(
                xlsx.package_mut(),
                &part,
                shared_string_table::CONTENT_TYPE,
                &table,
                ConformanceClass::Transitional,
                WriteOptions::default(),
            )
            .unwrap();
            xlsx.package_mut()
                .relate(
                    Some(&main),
                    &part,
                    shared_string_table::RELATIONSHIP_TYPE.transitional,
                )
                .unwrap();
        }
        store_tables(&mut xlsx, self.tables);
        let mut root = xlsx.workbook().unwrap();
        root.sheets.sheet_information = list;
        if !self.names.is_empty() {
            let mut names = DefinedNames::default();
            names.defined_name = self.names;
            root.defined_names = Some(Box::new(names));
        }
        root.calculation_properties = self.calculation.map(Box::new);
        xlsx.set_workbook(&root).unwrap();
        xlsx
    }
}

/// The tables `tables` stored in `xlsx`, each related from the worksheet at its number, counted
/// from 1.
fn store_tables(xlsx: &mut Xlsx, tables: Vec<(u32, Table)>) {
    for (index, (sheet, held)) in (1_u32..).zip(tables) {
        let part = PartName::new(&format!("/xl/tables/table{index}.xml")).unwrap();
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
                Some(&PartName::new(&format!("/xl/worksheets/book{sheet}.xml")).unwrap()),
                &part,
                table_definition::RELATIONSHIP_TYPE.transitional,
            )
            .unwrap();
    }
}

/// Its argument, counting its runs in [`COUNTED_RUNS`].
fn counted(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    COUNTED_RUNS.fetch_add(1, Ordering::SeqCst);
    let [argument] = arguments else {
        return Ok(Operand::Value(Value::Error(ErrorValue::Value)));
    };
    context.operand(argument)
}

/// The caller's moment.
fn moment(_arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    Ok(Operand::Value(Value::Number(context.moment()?)))
}

/// The second argument when the first is true, else the third: only the one taken is worked out.
fn pick(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    let [condition, chosen, other] = arguments else {
        return Ok(Operand::Value(Value::Error(ErrorValue::Value)));
    };
    match context.logical(condition)? {
        Ok(true) => context.operand(chosen),
        Ok(false) => context.operand(other),
        Err(error) => Ok(Operand::Value(Value::Error(error))),
    }
}

/// The row of the formula's cell plus the argument.
fn place(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    let (_sheet, at) = context.here();
    let [argument] = arguments else {
        return Ok(Operand::Value(Value::Error(ErrorValue::Value)));
    };
    Ok(Operand::Value(match context.number(argument)? {
        Ok(added) => Value::Number(f64::from(at.row) + added),
        Err(error) => Value::Error(error),
    }))
}

/// The argument as it is worked out, a reference kept.
fn span(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    context.operand(&arguments[0])
}

/// Its argument, counting its runs in [`TALLIED_RUNS`].
fn tallied(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    TALLIED_RUNS.fetch_add(1, Ordering::SeqCst);
    let [argument] = arguments else {
        return Ok(Operand::Value(Value::Error(ErrorValue::Value)));
    };
    context.operand(argument)
}

/// The sum of every number of every argument; the first error is the result.
fn total(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    let mut sum = 0.0_f64;
    let mut error = None;
    for argument in arguments {
        let operand = context.operand(argument)?;
        context.each(&operand, |found, _source| match found {
            Value::Number(number) => sum += number,
            Value::Error(found_error) => {
                error.get_or_insert(*found_error);
            }
            Value::Blank | Value::Boolean(_) | Value::Text(_) => {}
        })?;
    }
    Ok(Operand::Value(
        error.map_or(Value::Number(sum), Value::Error),
    ))
}

/// Where the first value of the argument comes from: `cell` or `formula`.
fn source(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    let operand = context.operand(&arguments[0])?;
    let mut first = None;
    context.each(&operand, |_found, from| {
        first.get_or_insert(from);
    })?;
    Ok(Operand::Value(Value::Text(
        match first {
            Some(Source::Cell) => "cell",
            Some(Source::Formula) => "formula",
            None => "none",
        }
        .to_owned(),
    )))
}

fn at(text: &str) -> CellReference {
    cell(text).unwrap()
}

/// A workbook of one sheet, `Sheet1`, holding `cells`.
fn one_sheet(cells: Vec<Cell>) -> Xlsx {
    Built::default().sheet("Sheet1", cells).xlsx()
}

/// The cell at `place` storing `value`, of type `kind` when given.
fn stored(place: &str, kind: Option<CellTypeMember>, value: Option<&str>) -> Cell {
    let mut held = Cell::default();
    held.r = Some(place.into());
    held.t = kind.map(CellType::Member);
    held.value = value.map(|text| {
        let mut stored_value = CellValue::default();
        stored_value.value = text.into();
        Box::new(stored_value)
    });
    held
}

/// The number cell at `place` storing `value`.
fn number(place: &str, value: &str) -> Cell {
    stored(place, None, Some(value))
}

/// The cell at `place` holding the formula `f` and storing `value`, a number, when given.
fn with(place: &str, f: FormulaF, value: Option<&str>) -> Cell {
    let mut held = stored(place, None, value);
    held.formula_f = Some(Box::new(f));
    held
}

/// A formula of type `kind`, range `range`, group `si` and text `text`.
fn formula(
    kind: Option<FormulaTypeMember>,
    range: Option<&str>,
    si: Option<&str>,
    text: &str,
) -> FormulaF {
    let mut f = FormulaF::default();
    f.t = kind.map(FormulaType::Member);
    f.r#ref = range.map(Box::from);
    f.si = si.map(Box::from);
    f.value = text.into();
    f
}

/// The cell at `place` holding its own formula `text`, storing `value` when given.
fn own(place: &str, text: &str, value: Option<&str>) -> Cell {
    with(place, formula(None, None, None, text), value)
}

/// The cell at `place` holding the dynamic array formula `text` over `range`: one with `cm`.
fn dynamic_array(place: &str, range: &str, text: &str) -> Cell {
    let mut held = array(place, range, text);
    held.cm = Some("1".into());
    held
}

/// The cell at `place` holding the array formula `text` over `range`.
fn array(place: &str, range: &str, text: &str) -> Cell {
    with(
        place,
        formula(Some(FormulaTypeMember::Array), Some(range), None, text),
        Some("0"),
    )
}

/// `formula` worked out at `place` of the first sheet with the tests' table.
fn worked(formula: &str, place: &str, book: &Book<'_>) -> Result<Value, Why> {
    evaluate_with(TABLE, formula, 0, at(place), book, &Given::new())
}

/// A calculation over `book` with the tests' table and nothing given.
fn calculation<'book>(book: &'book Book<'_>) -> Calculation<'book> {
    Calculation::with_table(book, &Given::new(), TABLE)
}

/// The cells `left` holds, on the first sheet, in order, with their reasons.
fn left_cells(left: &[Left]) -> Vec<(String, Why)> {
    left.iter()
        .map(|each| {
            let name = column_name(each.cell.column).unwrap();
            (format!("{name}{}", each.cell.row), each.why.clone())
        })
        .collect()
}

#[test]
fn a_sum_over_cells_works_out_the_formula_of_a_cell_it_reads() {
    let xlsx = one_sheet(vec![number("C3", "400"), own("C4", "C3+200", None)]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(
        evaluate("C3+C4", 0, at("C5"), &book, &Given::new()),
        Ok(Value::Number(1000.0))
    );
    let mut work = calculation(&book);
    assert_eq!(work.value(0, at("C4")), Ok(Value::Number(600.0)));
    assert_eq!(work.value(0, at("C3")), Ok(Value::Number(400.0)));
    assert_eq!(work.left(), []);
}

#[test]
fn a_function_the_table_does_not_hold_is_reported_with_its_name() {
    let xlsx = one_sheet(Vec::new());
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(
        evaluate("XIRR(A1:A3,B1:B3)", 0, at("C5"), &book, &Given::new()),
        Err(Why::UnknownFunction("XIRR".to_owned()))
    );
}

#[test]
fn a_cell_read_by_two_formulas_is_worked_out_once() {
    let xlsx = one_sheet(vec![
        own("A1", "COUNTED(1)", None),
        own("B1", "A1+1", None),
        own("C1", "A1+2", None),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let mut work = calculation(&book);
    let before = COUNTED_RUNS.load(Ordering::SeqCst);
    assert_eq!(work.value(0, at("B1")), Ok(Value::Number(2.0)));
    assert_eq!(work.value(0, at("C1")), Ok(Value::Number(3.0)));
    assert_eq!(work.value(0, at("A1")), Ok(Value::Number(1.0)));
    assert_eq!(COUNTED_RUNS.load(Ordering::SeqCst) - before, 1);
}

#[test]
fn a_column_as_long_as_a_sheet_is_worked_out_from_its_last_cell() {
    const LAST: u32 = 200_000;
    let mut cells = vec![number("A1", "1")];
    cells.push(with(
        "A2",
        formula(
            Some(FormulaTypeMember::Shared),
            Some(&format!("A2:A{LAST}")),
            Some("0"),
            "A1+1",
        ),
        None,
    ));
    for row in 3..=LAST {
        cells.push(with(
            &format!("A{row}"),
            formula(Some(FormulaTypeMember::Shared), None, Some("0"), ""),
            None,
        ));
    }
    let xlsx = one_sheet(cells);
    let book = Book::of(&xlsx).unwrap();
    let mut work = calculation(&book);
    assert_eq!(
        work.value(0, CellReference::new(1, LAST)),
        Ok(Value::Number(f64::from(LAST)))
    );
    assert_eq!(work.value(0, at("A100000")), Ok(Value::Number(100_000.0)));
    assert_eq!(work.left(), []);
}

#[test]
fn two_cells_that_read_each_other_keep_their_stored_values_as_a_cycle() {
    let xlsx = one_sheet(vec![
        own("A1", "B1", Some("5")),
        own("B1", "A1", Some("7")),
        own("C1", "A1+B1", None),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let mut work = calculation(&book);
    assert_eq!(work.value(0, at("A1")), Err(Why::Cycle));
    assert_eq!(work.value(0, at("B1")), Err(Why::Cycle));
    // C1 reads A1 and B1, cells of the cycle, and is left with it.
    assert_eq!(work.value(0, at("C1")), Err(Why::Cycle));
    let mut found = left_cells(work.left());
    found.sort_by(|one, other| one.0.cmp(&other.0));
    assert_eq!(
        found,
        [
            ("A1".to_owned(), Why::Cycle),
            ("B1".to_owned(), Why::Cycle),
            ("C1".to_owned(), Why::Cycle)
        ]
    );
}

#[test]
fn a_cell_that_reads_a_cycle_asked_first_is_left_with_it() {
    let xlsx = one_sheet(vec![
        own("A1", "B1", Some("5")),
        own("B1", "A1", Some("7")),
        own("C1", "A1*10", None),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let mut work = calculation(&book);
    assert_eq!(work.value(0, at("C1")), Err(Why::Cycle));
    assert_eq!(work.left().len(), 3);
    assert_eq!(work.value(0, at("A1")), Err(Why::Cycle));
}

#[test]
fn a_formula_that_reads_a_cell_of_a_cycle_is_left_with_it_and_one_that_does_not_is_worked_out() {
    let xlsx = one_sheet(vec![
        own("A1", "A1", Some("0")),
        own("B1", "A1+1", Some("0")),
        own("C1", "B1*2", Some("0")),
        own("D1", "5+1", None),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let mut work = calculation(&book);
    assert_eq!(work.value(0, at("B1")), Err(Why::Cycle));
    assert_eq!(work.value(0, at("C1")), Err(Why::Cycle));
    assert_eq!(work.value(0, at("D1")), Ok(Value::Number(6.0)));
    let mut found = left_cells(work.left());
    found.sort_by(|one, other| one.0.cmp(&other.0));
    assert_eq!(
        found,
        [
            ("A1".to_owned(), Why::Cycle),
            ("B1".to_owned(), Why::Cycle),
            ("C1".to_owned(), Why::Cycle)
        ]
    );
}

#[test]
fn a_formula_that_reads_a_cycle_of_a_workbook_that_iterates_reads_its_stored_value() {
    let xlsx = Built::default()
        .sheet(
            "Sheet1",
            vec![own("A1", "A1", Some("5")), own("B1", "A1+1", None)],
        )
        .calculating(None, Some("1"))
        .xlsx();
    let book = Book::of(&xlsx).unwrap();
    let mut work = calculation(&book);
    assert_eq!(work.value(0, at("B1")), Ok(Value::Number(6.0)));
}

#[test]
fn a_cell_that_reads_itself_is_a_cycle() {
    let xlsx = one_sheet(vec![own("A1", "A1+1", Some("3")), own("B1", "A1", None)]);
    let book = Book::of(&xlsx).unwrap();
    let mut work = calculation(&book);
    assert_eq!(work.value(0, at("B1")), Err(Why::Cycle));
    assert_eq!(work.value(0, at("A1")), Err(Why::Cycle));
    assert_eq!(
        evaluate("C1+1", 0, at("C1"), &book, &Given::new()),
        Err(Why::Cycle)
    );
}

#[test]
fn every_cell_that_reaches_itself_is_in_the_cycle() {
    // A1 reads B1, B1 reads A1 and C1, and C1 reads B1: the three reach each other.
    let xlsx = one_sheet(vec![
        own("A1", "B1", Some("1")),
        own("B1", "A1+C1", Some("2")),
        own("C1", "B1", Some("3")),
        own("D1", "C1", None),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let mut work = calculation(&book);
    assert_eq!(work.value(0, at("A1")), Err(Why::Cycle));
    assert_eq!(work.value(0, at("C1")), Err(Why::Cycle));
    assert_eq!(work.value(0, at("B1")), Err(Why::Cycle));
    assert_eq!(work.value(0, at("D1")), Err(Why::Cycle));
}

#[test]
fn a_cycle_through_a_branch_taken_once_a_cell_is_known_is_found() {
    // A1 reads D1 only when C1 is true; D1 reads A1.
    let xlsx = one_sheet(vec![
        own("A1", "B1+PICK(C1,D1,0)", Some("1")),
        own("B1", "A1", Some("2")),
        own("C1", "1=1", Some("0")),
        own("D1", "A1", Some("4")),
        own("E1", "D1", None),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let mut work = calculation(&book);
    assert_eq!(work.value(0, at("A1")), Err(Why::Cycle));
    assert_eq!(work.value(0, at("D1")), Err(Why::Cycle));
    assert_eq!(work.value(0, at("B1")), Err(Why::Cycle));
    assert_eq!(work.value(0, at("C1")), Ok(Value::Boolean(true)));
    assert_eq!(work.value(0, at("E1")), Err(Why::Cycle));
}

#[test]
fn the_workbook_s_iterate_setting_is_read_and_a_cycle_is_still_reported() {
    let xlsx = Built::default()
        .sheet(
            "Sheet1",
            vec![own("A1", "B1+1", Some("5")), own("B1", "A1", Some("7"))],
        )
        .calculating(None, Some("1"))
        .xlsx();
    let book = Book::of(&xlsx).unwrap();
    assert!(book.iterate());
    let mut work = calculation(&book);
    assert_eq!(work.value(0, at("A1")), Err(Why::Cycle));
}

#[test]
fn an_unknown_function_anywhere_in_the_tree_leaves_the_whole_formula() {
    let xlsx = one_sheet(vec![
        own("A1", "PICK(TRUE,1,nope(2))", Some("4")),
        own("B1", "A1+1", None),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let mut work = calculation(&book);
    assert_eq!(
        work.value(0, at("A1")),
        Err(Why::UnknownFunction("nope".to_owned()))
    );
    assert_eq!(work.value(0, at("B1")), Ok(Value::Number(5.0)));
    assert_eq!(
        left_cells(work.left()),
        [("A1".to_owned(), Why::UnknownFunction("nope".to_owned()))]
    );
}

#[test]
fn a_function_is_found_without_regard_to_case_and_past_its_prefix() {
    let xlsx = one_sheet(Vec::new());
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(worked("total(1,2)", "A1", &book), Ok(Value::Number(3.0)));
    assert_eq!(
        worked("ECMA.TOTAL(1,2)", "A1", &book),
        Ok(Value::Number(3.0))
    );
    assert_eq!(worked("iso.Total(4)", "A1", &book), Ok(Value::Number(4.0)));
}

#[test]
fn a_call_with_too_few_or_too_many_arguments_is_not_worked_out() {
    let xlsx = one_sheet(Vec::new());
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(worked("PICK(TRUE,1)", "A1", &book), Err(Why::UnreadFormula));
    assert_eq!(worked("1+PLACE()", "A1", &book), Err(Why::UnreadFormula));
    assert_eq!(worked("PICK(TRUE,1,)", "A1", &book), Ok(Value::Number(1.0)));
}

#[test]
fn a_reference_into_another_workbook_is_reported() {
    let xlsx = one_sheet(vec![number("A1", "1")]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(
        worked("[Other.xlsx]S!A1", "B1", &book),
        Err(Why::ExternalWorkbook)
    );
    assert_eq!(
        worked("PICK(TRUE,A1,[1]Sheet1!A1)", "B1", &book),
        Err(Why::ExternalWorkbook)
    );
    assert_eq!(
        worked("[1]!Rate*2", "B1", &book),
        Err(Why::ExternalWorkbook)
    );
    assert_eq!(
        worked("TOTAL([1]!Table1[Amount])", "B1", &book),
        Err(Why::ExternalWorkbook)
    );
}

#[test]
fn a_data_table_s_cell_and_an_unread_formula_keep_their_stored_values() {
    let mut data_table = formula(Some(FormulaTypeMember::DataTable), Some("A1:A2"), None, "");
    data_table.r1 = Some("B1".into());
    let mut assigns = formula(None, None, None, "C1+1");
    assigns.bx = Some("1".into());
    let xlsx = one_sheet(vec![
        with("A1", data_table, Some("11")),
        number("A2", "12"),
        own("C1", "1+", Some("13")),
        with("C2", assigns, Some("14")),
        with(
            "C3",
            formula(Some(FormulaTypeMember::Shared), None, Some("9"), ""),
            Some("15"),
        ),
        own("D1", "A1+A2+C1+C2+C3", None),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let mut work = calculation(&book);
    assert_eq!(work.value(0, at("A1")), Err(Why::DataTable));
    assert_eq!(work.value(0, at("A2")), Err(Why::DataTable));
    assert_eq!(work.value(0, at("C1")), Err(Why::UnreadFormula));
    assert_eq!(work.value(0, at("C2")), Err(Why::UnreadFormula));
    assert_eq!(work.value(0, at("C3")), Err(Why::UnreadFormula));
    assert_eq!(work.value(0, at("D1")), Ok(Value::Number(65.0)));
    assert_eq!(work.left().len(), 5);
    assert_eq!(worked("1+", "E1", &book), Err(Why::UnreadFormula));
}

#[test]
fn a_formula_with_a_line_break_between_tokens_is_worked_out() {
    let xlsx = one_sheet(vec![own("C1", "(\n1\r\n+2\n)*2", Some("13"))]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(
        calculation(&book).value(0, at("C1")),
        Ok(Value::Number(6.0))
    );
    assert_eq!(
        worked("(\n1\r\n+2\n)*2", "C1", &book),
        Ok(Value::Number(6.0))
    );
}

#[test]
fn a_formula_that_reads_a_left_cell_reads_its_stored_value() {
    let xlsx = one_sheet(vec![
        own("A1", "nope()", Some("3")),
        own("B1", "MOMENT()", Some("4")),
        own("C1", "A1*B1", None),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let mut work = calculation(&book);
    assert_eq!(work.value(0, at("C1")), Ok(Value::Number(12.0)));
    assert_eq!(
        left_cells(work.left()),
        [
            ("A1".to_owned(), Why::UnknownFunction("nope".to_owned())),
            ("B1".to_owned(), Why::NoMoment)
        ]
    );
}

#[test]
fn the_moment_is_the_one_the_caller_gives() {
    let xlsx = one_sheet(vec![own("A1", "MOMENT()+1", Some("4"))]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(
        Calculation::with_table(&book, &Given::new(), TABLE).value(0, at("A1")),
        Err(Why::NoMoment)
    );
    assert_eq!(
        Calculation::with_table(&book, &Given::new().with_now(45_000.5), TABLE).value(0, at("A1")),
        Ok(Value::Number(45_001.5))
    );
    // A branch not taken does not reach the moment.
    assert_eq!(
        worked("PICK(FALSE,MOMENT(),2)", "B1", &book),
        Ok(Value::Number(2.0))
    );
}

#[test]
fn a_defined_name_is_worked_out_where_it_is_used() {
    let xlsx = Built::default()
        .sheet(
            "Sheet1",
            vec![
                number("A1", "2"),
                number("A2", "3"),
                own("B1", "Rate*10", None),
                own("B2", "Nope+1", None),
                own("B3", "Loop", Some("6")),
                own("B4", "Back", Some("7")),
                own("B5", "Here", None),
                own("B6", "TOTAL(Values)", None),
                own("B7", "Coded+1", Some("8")),
            ],
        )
        .sheet("Sheet2", vec![number("A1", "20"), number("A2", "30")])
        .name("Rate", None, "0.5", false)
        .name("Loop", None, "Loop+1", false)
        .name("Back", None, "Sheet1!$B$4+1", false)
        .name("Here", None, "PLACE(0)", false)
        .name("Values", None, "$A$1:$A$2", false)
        .name("Coded", None, "1", true)
        .xlsx();
    let book = Book::of(&xlsx).unwrap();
    let mut work = calculation(&book);
    assert_eq!(work.value(0, at("B1")), Ok(Value::Number(5.0)));
    assert_eq!(work.value(0, at("B2")), Ok(Value::Error(ErrorValue::Name)));
    assert_eq!(work.value(0, at("B3")), Err(Why::Cycle));
    assert_eq!(work.value(0, at("B4")), Err(Why::Cycle));
    assert_eq!(work.value(0, at("B5")), Ok(Value::Number(5.0)));
    assert_eq!(work.value(0, at("B6")), Ok(Value::Number(5.0)));
    assert_eq!(work.value(0, at("B7")), Err(Why::UnreadFormula));
    // The name's cells with no sheet are those of the sheet that uses it.
    assert_eq!(
        evaluate_with(TABLE, "TOTAL(Values)", 1, at("C1"), &book, &Given::new()),
        Ok(Value::Number(50.0))
    );
}

#[test]
fn a_sheet_s_own_name_comes_before_the_workbook_s() {
    let xlsx = Built::default()
        .sheet("Sheet1", Vec::new())
        .sheet("Sheet2", Vec::new())
        .name("Rate", None, "1", false)
        .name("Rate", Some("1"), "2", false)
        .xlsx();
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(
        evaluate_with(TABLE, "Rate", 0, at("A1"), &book, &Given::new()),
        Ok(Value::Number(1.0))
    );
    assert_eq!(
        evaluate_with(TABLE, "Rate", 1, at("A1"), &book, &Given::new()),
        Ok(Value::Number(2.0))
    );
}

#[test]
fn names_that_use_each_other_twice_are_worked_out_once_each() {
    let mut built = Built::default().sheet("Sheet1", Vec::new());
    for level in 1_u32..30 {
        built = built.name(
            &format!("Level_{level}"),
            None,
            &format!("Level_{next}+Level_{next}", next = level + 1),
            false,
        );
    }
    let xlsx = built.name("Level_30", None, "1", false).xlsx();
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(
        worked("Level_1", "A1", &book),
        Ok(Value::Number(536_870_912.0))
    );
}

#[test]
fn names_nested_deeper_than_the_reader_s_bound_are_not_worked_out() {
    let chain = |length: usize| {
        let mut built = Built::default().sheet("Sheet1", Vec::new());
        for level in 1..length {
            built = built.name(
                &format!("Level_{level}"),
                None,
                &format!("Level_{}", level + 1),
                false,
            );
        }
        built
            .name(&format!("Level_{length}"), None, "1", false)
            .xlsx()
    };
    let short = chain(100);
    let short_book = Book::of(&short).unwrap();
    assert_eq!(worked("Level_1", "A1", &short_book), Ok(Value::Number(1.0)));
    let long = chain(300);
    let long_book = Book::of(&long).unwrap();
    assert_eq!(worked("Level_1", "A1", &long_book), Err(Why::UnreadFormula));
}

#[test]
fn a_formula_as_deep_as_the_reader_allows_is_worked_out() {
    let xlsx = one_sheet(Vec::new());
    let book = Book::of(&xlsx).unwrap();
    let formula = format!("{}1", "-".repeat(255));
    assert_eq!(worked(&formula, "A1", &book), Ok(Value::Number(-1.0)));
}

#[test]
fn another_sheet_s_cell_and_a_span_of_sheets_are_read() {
    let xlsx = Built::default()
        .sheet("Sheet1", vec![number("A1", "1")])
        .sheet("Sheet2", vec![number("A1", "2")])
        .sheet("My Sheet", vec![number("A1", "4"), own("B1", "A1*2", None)])
        .xlsx();
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(worked("Sheet2!A1", "C1", &book), Ok(Value::Number(2.0)));
    assert_eq!(worked("'My Sheet'!B1", "C1", &book), Ok(Value::Number(8.0)));
    assert_eq!(
        worked("TOTAL('Sheet1:My Sheet'!A1)", "C1", &book),
        Ok(Value::Number(7.0))
    );
    assert_eq!(
        worked("Sheet1:Sheet2!A1+1", "C1", &book),
        Ok(Value::Error(ErrorValue::Value))
    );
    assert_eq!(
        worked("Nope!A1", "C1", &book),
        Ok(Value::Error(ErrorValue::Reference))
    );
}

#[test]
fn a_dynamic_array_formula_larger_than_its_range_is_value_and_one_that_fits_fills_it() {
    let sheet_with = |formula_cell: Cell| {
        let mut cells = vec![
            number("A1", "10"),
            number("A2", "20"),
            number("A3", "30"),
            number("A4", "40"),
            number("A5", "50"),
            number("B2", "7"),
            number("B3", "0"),
            number("B4", "0"),
            number("B5", "0"),
        ];
        cells.push(formula_cell);
        one_sheet(cells)
    };
    let value_at = |xlsx: &Xlsx, row: u32| {
        let book = Book::of(xlsx).unwrap();
        calculation(&book).value(0, CellReference::new(2, row))
    };
    let too_big = sheet_with(dynamic_array("B1", "B1", "A1:A5"));
    assert_eq!(value_at(&too_big, 1), Ok(Value::Error(ErrorValue::Value)));
    let fits = sheet_with(dynamic_array("B1", "B1:B5", "A1:A5"));
    for (row, expected) in [
        (1, 10.0_f64),
        (2, 20.0_f64),
        (3, 30.0_f64),
        (4, 40.0_f64),
        (5, 50.0_f64),
    ] {
        assert_eq!(value_at(&fits, row), Ok(Value::Number(expected)), "{row}");
    }
    let ordinary = sheet_with(array("B1", "B1", "A1:A5"));
    assert_eq!(value_at(&ordinary, 1), Ok(Value::Number(10.0)));
}

#[test]
fn an_array_formula_gives_each_cell_of_its_range_its_element() {
    let xlsx = one_sheet(vec![
        number("A1", "1"),
        number("A2", "2"),
        array("C1", "C1:C2", "A1:A2*10"),
        number("C2", "0"),
        array("E1", "E1:E2", "5"),
        number("E2", "0"),
        array("G1", "G1:I1", "{1,2}"),
        number("H1", "0"),
        number("I1", "0"),
        array("K1", "K1:L2", "{1,2}"),
        number("L1", "0"),
        number("K2", "0"),
        number("L2", "0"),
        array("M1", "M1:M3", "{1;2}"),
        number("M2", "0"),
        number("M3", "0"),
        own("N1", "C2+1", None),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let mut work = calculation(&book);
    let value = |calculating: &mut Calculation<'_>, place: &str| calculating.value(0, at(place));
    // Two cells, two values: each its element.
    assert_eq!(value(&mut work, "C1"), Ok(Value::Number(10.0)));
    assert_eq!(value(&mut work, "C2"), Ok(Value::Number(20.0)));
    // Two cells, one value: both take it.
    assert_eq!(value(&mut work, "E1"), Ok(Value::Number(5.0)));
    assert_eq!(value(&mut work, "E2"), Ok(Value::Number(5.0)));
    // Three cells, two values in a row: the third is past the values.
    assert_eq!(value(&mut work, "G1"), Ok(Value::Number(1.0)));
    assert_eq!(value(&mut work, "H1"), Ok(Value::Number(2.0)));
    assert_eq!(
        value(&mut work, "I1"),
        Ok(Value::Error(ErrorValue::NotAvailable))
    );
    // One row of values over two rows: the second row is a copy of the first.
    assert_eq!(value(&mut work, "K2"), Ok(Value::Number(1.0)));
    assert_eq!(value(&mut work, "L2"), Ok(Value::Number(2.0)));
    // Two rows of one column over three rows: the third row is past them.
    assert_eq!(value(&mut work, "M2"), Ok(Value::Number(2.0)));
    assert_eq!(
        value(&mut work, "M3"),
        Ok(Value::Error(ErrorValue::NotAvailable))
    );
    assert_eq!(value(&mut work, "N1"), Ok(Value::Number(21.0)));
    assert_eq!(work.left(), []);
}

#[test]
fn an_array_formula_reads_blank_cells_up_to_its_range_past_the_sheet_s_cells() {
    // The sheet holds no cell in column Z, nor below row 3 of column A.
    let xlsx = one_sheet(vec![
        number("X1", "1"),
        number("Y1", "2"),
        array("A1", "A1:C1", "X1:Z1*2"),
        number("B1", "0"),
        number("C1", "0"),
        number("D1", "5"),
        array("E1", "E1:E3", "D:D+1"),
        number("E2", "0"),
        number("E3", "0"),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let mut work = calculation(&book);
    assert_eq!(work.value(0, at("B1")), Ok(Value::Number(4.0)));
    assert_eq!(work.value(0, at("C1")), Ok(Value::Number(0.0)));
    assert_eq!(work.value(0, at("E1")), Ok(Value::Number(6.0)));
    assert_eq!(work.value(0, at("E3")), Ok(Value::Number(1.0)));
}

#[test]
fn a_formula_that_is_no_array_formula_takes_one_value() {
    let xlsx = one_sheet(vec![
        number("A1", "1"),
        number("A2", "2"),
        number("A3", "3"),
        own("B2", "A1:A3", None),
        own("B3", "A1:A3*2", None),
        own("B4", "{1,2,3}*2", None),
        own("B5", "SPAN(A1:A3)", None),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let mut work = calculation(&book);
    assert_eq!(work.value(0, at("B2")), Ok(Value::Number(2.0)));
    assert_eq!(work.value(0, at("B3")), Ok(Value::Number(6.0)));
    assert_eq!(work.value(0, at("B4")), Ok(Value::Number(2.0)));
    assert_eq!(work.value(0, at("B5")), Ok(Value::Error(ErrorValue::Value)));
    assert_eq!(worked("{1,2,3}", "C1", &book), Ok(Value::Number(1.0)));
    assert_eq!(worked("A1:A3", "C3", &book), Ok(Value::Number(3.0)));
}

/// `formula` worked out at `place` of the first sheet with the table of officekit.
fn by_officekit(formula: &str, place: &str, book: &Book<'_>) -> Result<Value, Why> {
    evaluate(formula, 0, at(place), book, &Given::new())
}

/// The text cell at `place` storing `value`.
fn text_cell(place: &str, value: &str) -> Cell {
    stored(place, Some(CellTypeMember::Str), Some(value))
}

/// A workbook of one sheet whose A1:A9 hold 1 to 9.
fn one_to_nine() -> Xlsx {
    one_sheet(
        (1_u32..=9)
            .map(|row| number(&format!("A{row}"), &row.to_string()))
            .collect(),
    )
}

#[test]
fn lookup_reads_its_vectors_whole_in_a_formula_that_is_no_array_formula() {
    let mut cells = Vec::new();
    for (row, letter) in (1_u32..).zip(["a", "x", "b", "x", "c"]) {
        cells.push(text_cell(&format!("A{row}"), letter));
        cells.push(number(&format!("B{row}"), &row.to_string()));
    }
    let xlsx = one_sheet(cells);
    let book = Book::of(&xlsx).unwrap();
    // 1/(A1:A5="x") is 1 in rows 2 and 4 and #DIV/0! elsewhere: the last 1 is row 4's. Read in
    // row 2 by implicit intersection, the vector would be A2's alone and find B1.
    assert_eq!(
        by_officekit("LOOKUP(2,1/(A1:A5=\"x\"),B1:B5)", "C2", &book),
        Ok(Value::Number(4.0))
    );
}

#[test]
fn match_reads_its_lookup_array_whole_in_a_formula_that_is_no_array_formula() {
    let xlsx = one_to_nine();
    let book = Book::of(&xlsx).unwrap();
    // A1:A9>5 is false for 1 to 5 and true from 6.
    assert_eq!(
        by_officekit("MATCH(TRUE,A1:A9>5,0)", "C1", &book),
        Ok(Value::Number(6.0))
    );
}

#[test]
fn index_reads_its_array_whole_in_a_formula_that_is_no_array_formula() {
    let xlsx = one_to_nine();
    let book = Book::of(&xlsx).unwrap();
    // The third of 1*2 to 9*2.
    assert_eq!(
        by_officekit("INDEX(A1:A9*2,3)", "C1", &book),
        Ok(Value::Number(3.0 * 2.0))
    );
}

#[test]
fn an_argument_that_allows_no_range_keeps_implicit_intersection() {
    let xlsx = one_sheet(vec![
        text_cell("B1", "a"),
        text_cell("B2", "bb"),
        text_cell("B3", "ccc"),
    ]);
    let book = Book::of(&xlsx).unwrap();
    // The section's example of ABS(B1:B3) in A2, with LEN: A2 meets B1:B3 in B2.
    assert_eq!(
        by_officekit("LEN(B1:B3)", "A2", &book),
        Ok(Value::Number(2.0))
    );
    // Inside an argument that allows a range too.
    assert_eq!(
        by_officekit("SUM(LEN(B1:B3))", "A2", &book),
        Ok(Value::Number(2.0))
    );
}

#[test]
fn an_argument_read_whole_leaves_what_is_outside_it_as_it_was() {
    let xlsx = Built::default()
        .sheet(
            "Sheet1",
            vec![
                number("A1", "1"),
                number("A2", "2"),
                number("A3", "3"),
                text_cell("B2", "bb"),
            ],
        )
        .name("Double", None, "Sheet1!$A$1:$A$3*2", false)
        .xlsx();
    let book = Book::of(&xlsx).unwrap();
    // After the call inside it, SUM's argument still reads A1:A3 whole.
    assert_eq!(
        by_officekit("SUM(A1:A3*LEN(B2))", "D9", &book),
        Ok(Value::Number((1.0 + 2.0 + 3.0) * 2.0))
    );
    // The name inside SUM's argument is 1*2 to 3*2, 2+4+6, and outside it A2*2, 4.
    assert_eq!(
        by_officekit("SUM(Double)+Double", "C2", &book),
        Ok(Value::Number(2.0 + 4.0 + 6.0 + 4.0))
    );
    assert_eq!(
        by_officekit("A1:A3*2", "C2", &book),
        Ok(Value::Number(2.0 * 2.0))
    );
}

#[test]
fn a_function_is_told_a_cell_s_value_from_one_the_formula_wrote() {
    let xlsx = one_sheet(vec![number("A1", "1")]);
    let book = Book::of(&xlsx).unwrap();
    let text = |written: &str| Ok(Value::Text(written.to_owned()));
    assert_eq!(worked("WHERE(A1)", "B1", &book), text("cell"));
    assert_eq!(worked("WHERE(1)", "B1", &book), text("formula"));
    assert_eq!(worked("WHERE({1,2})", "B1", &book), text("formula"));
    assert_eq!(worked("WHERE(C1:C9)", "B1", &book), text("none"));
}

#[test]
fn a_whole_column_reads_the_cells_the_sheet_holds() {
    let xlsx = one_sheet(vec![
        number("B1", "1"),
        number("B5", "2"),
        own("B9", "B5*2", None),
    ]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(worked("TOTAL(B:B)", "C1", &book), Ok(Value::Number(7.0)));
}

#[test]
fn each_stored_value_is_read_by_its_type() {
    let mut inline = Cell::default();
    inline.r = Some("A6".into());
    inline.t = Some(CellType::Member(CellTypeMember::InlineStr));
    let mut written = Text::default();
    written.value = "inline".into();
    let mut rich = RichTextInline::default();
    rich.text = Some(Box::new(written));
    inline.rich_text_inline = Some(Box::new(rich));
    let xlsx = Built::default()
        .sheet(
            "Sheet1",
            vec![
                number("A1", " 1.5 "),
                stored("A2", Some(CellTypeMember::S), Some("1")),
                stored("A3", Some(CellTypeMember::Str), Some("own")),
                stored("A4", Some(CellTypeMember::B), Some("1")),
                stored("A5", Some(CellTypeMember::E), Some("#DIV/0!")),
                inline,
                stored("A7", None, None),
                number("A8", "abc"),
            ],
        )
        .strings(&["first", "second"])
        .xlsx();
    let book = Book::of(&xlsx).unwrap();
    let read = |place: &str| worked(place, "C1", &book);
    assert_eq!(read("A1"), Ok(Value::Number(1.5)));
    assert_eq!(read("A2"), Ok(Value::Text("second".to_owned())));
    assert_eq!(read("A3"), Ok(Value::Text("own".to_owned())));
    assert_eq!(read("A4"), Ok(Value::Boolean(true)));
    assert_eq!(read("A5"), Ok(Value::Error(ErrorValue::DivideByZero)));
    assert_eq!(read("A6"), Ok(Value::Text("inline".to_owned())));
    assert_eq!(read("A7"), Ok(Value::Number(0.0)));
    assert_eq!(read("A8"), Ok(Value::Number(0.0)));
    assert_eq!(read("A9"), Ok(Value::Number(0.0)));
}

#[test]
fn a_date_cell_is_its_serial_date_time() {
    // A Transitional write refuses `t="d"`, so the sheet's part is written as text.
    let mut xlsx = one_sheet(Vec::new());
    let mut cells = String::new();
    for (row, text) in (1_u32..).zip(["2024-01-01T12:00:00", "1900-01-01", "18:00", "no date"]) {
        write!(
            cells,
            "<row r=\"{row}\"><c r=\"A{row}\" t=\"d\"><v>{text}</v></c></row>"
        )
        .unwrap();
    }
    let part = format!(
        "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
         <sheetData>{cells}</sheetData></worksheet>"
    );
    xlsx.package_mut()
        .set_part_bytes(
            &PartName::new("/xl/worksheets/book1.xml").unwrap(),
            worksheet::CONTENT_TYPE,
            part.as_bytes(),
        )
        .unwrap();
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(worked("A1", "B1", &book), Ok(Value::Number(45_292.5)));
    assert_eq!(worked("A2", "B1", &book), Ok(Value::Number(1.0)));
    // A time of day alone is on 1899-12-30, below the range of Part 4, 15.3.4.
    assert_eq!(
        worked("A3", "B1", &book),
        Ok(Value::Error(ErrorValue::Number))
    );
    assert_eq!(worked("A4", "B1", &book), Ok(Value::Number(0.0)));
    assert_eq!(worked("A1+1", "B1", &book), Ok(Value::Number(45_293.5)));
}

/// A Transitional workbook of one sheet whose cell A1 is the date cell `text`.
fn dated(text: &str) -> Xlsx {
    let mut xlsx = one_sheet(Vec::new());
    let part = format!(
        "<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">\
         <sheetData><row r=\"1\"><c r=\"A1\" t=\"d\"><v>{text}</v></c></row></sheetData></worksheet>"
    );
    xlsx.package_mut()
        .set_part_bytes(
            &PartName::new("/xl/worksheets/book1.xml").unwrap(),
            worksheet::CONTENT_TYPE,
            part.as_bytes(),
        )
        .unwrap();
    xlsx
}

#[test]
fn a_date_before_1900_is_out_of_a_transitional_workbook_s_range() {
    let before = dated("1899-12-25");
    assert_eq!(
        worked_in(&before, "A1", "B1"),
        Ok(Value::Error(ErrorValue::Number))
    );
    for text in ["1899-12-30", "1899-12-31", "1899-12-31T12:00", "18:00"] {
        let held = dated(text);
        assert_eq!(
            worked_in(&held, "A1", "B1"),
            Ok(Value::Error(ErrorValue::Number)),
            "{text}"
        );
    }
    let first = dated("1900-01-01");
    assert_eq!(worked_in(&first, "A1", "B1"), Ok(Value::Number(1.0)));
}

#[cfg(feature = "strict")]
#[test]
fn a_date_before_1900_keeps_part_1_s_serial_in_a_strict_workbook() {
    use officekit_xml::packaging::package::OpenOptions;
    let transitional = dated("1899-12-25");
    let xlsx = Xlsx::from_bytes(
        transitional.to_bytes_strict().unwrap(),
        OpenOptions::default(),
    )
    .unwrap();
    assert_eq!(worked_in(&xlsx, "A1", "B1"), Ok(Value::Number(-5.0)));
}

#[test]
fn a_workbook_that_calculates_with_the_values_shown_leaves_every_formula() {
    let xlsx = Built::default()
        .sheet(
            "Sheet1",
            vec![
                number("A1", "10.005"),
                own("B1", "A1*2", Some("20.02")),
                own("C1", "B1+1", Some("21.02")),
            ],
        )
        .calculating(Some("0"), None)
        .xlsx();
    let book = Book::of(&xlsx).unwrap();
    assert!(!book.full_precision());
    let mut work = calculation(&book);
    assert_eq!(work.value(0, at("C1")), Err(Why::PrecisionAsShown));
    assert_eq!(work.value(0, at("B1")), Err(Why::PrecisionAsShown));
    assert_eq!(work.value(0, at("A1")), Ok(Value::Number(10.005)));
    assert_eq!(worked("1+1", "D1", &book), Err(Why::PrecisionAsShown));
    let full = Built::default()
        .sheet("Sheet1", Vec::new())
        .calculating(Some("1"), None)
        .xlsx();
    assert!(Book::of(&full).unwrap().full_precision());
    let absent = one_sheet(Vec::new());
    let absent_book = Book::of(&absent).unwrap();
    assert!(absent_book.full_precision());
    assert!(!absent_book.iterate());
}

#[test]
fn a_formula_the_reader_refuses_is_reported() {
    let xlsx = one_sheet(Vec::new());
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(worked("(1", "A1", &book), Err(Why::UnreadFormula));
    assert_eq!(
        evaluate("SUM(", 0, at("A1"), &book, &Given::new()),
        Err(Why::UnreadFormula)
    );
}

/// The contents of the string literals of the Rust source `source`, its comments and character
/// literals passed over.
fn string_literals(source: &str) -> Vec<String> {
    let characters: Vec<char> = source.chars().collect();
    let mut found = Vec::new();
    let mut index = 0;
    let after = |from: usize, wanted: char| {
        characters[from..]
            .iter()
            .position(|character| *character == wanted)
            .map_or(characters.len(), |offset| from + offset)
    };
    while index < characters.len() {
        match &characters[index..] {
            ['/', '/', ..] => index = after(index, '\n'),
            ['\'', '\\', ..] => index = after(index + 3, '\'') + 1,
            ['\'', _, '\'', ..] => index += 3,
            ['r', '#' | '"', ..] if index == 0 || !characters[index - 1].is_alphanumeric() => {
                let hashes = characters[index + 1..]
                    .iter()
                    .take_while(|character| **character == '#')
                    .count();
                let open = index + 1 + hashes;
                if characters.get(open) != Some(&'"') {
                    index += 1;
                    continue;
                }
                let mut end = open + 1;
                while end < characters.len()
                    && !(characters[end] == '"'
                        && characters[end + 1..]
                            .iter()
                            .take(hashes)
                            .filter(|character| **character == '#')
                            .count()
                            == hashes)
                {
                    end += 1;
                }
                found.push(characters[open + 1..end].iter().collect());
                index = end + 1 + hashes;
            }
            ['"', ..] => {
                let mut text = String::new();
                index += 1;
                while let Some(character) = characters.get(index) {
                    match character {
                        '\\' => {
                            if let Some(escaped) = characters.get(index + 1) {
                                text.push(*escaped);
                            }
                            index += 2;
                        }
                        '"' => break,
                        _ => {
                            text.push(*character);
                            index += 1;
                        }
                    }
                }
                found.push(text);
                index += 1;
            }
            _ => index += 1,
        }
    }
    found
}

/// Whether `text` names the function `name`: a word of it is the name in capitals, or the name in
/// any case is right before a `(`.
fn names_function(text: &str, name: &str) -> bool {
    let word = |character: char| character.is_alphanumeric() || matches!(character, '_' | '.');
    let upper = text.to_ascii_uppercase();
    text.split(|character: char| !word(character))
        .any(|each| each == name)
        || upper.match_indices(name).any(|(start, _found)| {
            let before = upper[..start].chars().next_back();
            let after = upper[start + name.len()..].chars().next();
            before.is_none_or(|character| !word(character)) && after == Some('(')
        })
}

#[test]
fn the_evaluator_and_the_reader_name_no_function_in_a_string() {
    for (file, source) in [
        ("evaluate.rs", include_str!("../evaluate.rs")),
        ("parse.rs", include_str!("../parse.rs")),
    ] {
        for literal in string_literals(source) {
            for name in FORTY {
                assert!(
                    !names_function(&literal, name),
                    "{file} names {name} in the string {literal}"
                );
            }
        }
    }
}

#[test]
fn the_search_for_a_function_s_name_finds_one_in_a_string() {
    let source = "let a = \"SUM(A1)\"; // \"IF\"\nlet b = '\"'; let c = r#\"x \"if(1)\" y\"#;";
    let found = string_literals(source);
    assert_eq!(found, ["SUM(A1)", "x \"if(1)\" y"]);
    assert!(names_function(&found[0], "SUM"));
    assert!(names_function(&found[1], "IF"));
    assert!(!names_function("the value if any", "IF"));
    assert!(!names_function("ISO.SUM", "SUM"));
}

#[test]
fn no_code_of_the_formula_module_reads_a_clock() {
    for (file, source) in [
        ("formula.rs", include_str!("../../formula.rs")),
        ("book.rs", include_str!("../book.rs")),
        ("criteria.rs", include_str!("../criteria.rs")),
        ("evaluate.rs", include_str!("../evaluate.rs")),
        ("functions.rs", include_str!("../functions.rs")),
        ("parse.rs", include_str!("../parse.rs")),
        ("shared.rs", include_str!("../shared.rs")),
        ("value.rs", include_str!("../value.rs")),
    ] {
        for clock in ["std::time", "SystemTime", "Instant"] {
            assert!(!source.contains(clock), "{file} names {clock}");
        }
    }
}

#[test]
fn the_public_calculation_uses_the_table_of_officekit() {
    let xlsx = one_sheet(vec![
        own("A1", "TOTAL(1)", Some("9")),
        own("A2", "A1+1", None),
    ]);
    let book = Book::of(&xlsx).unwrap();
    assert!(FUNCTIONS.iter().all(|line| line.name != "TOTAL"));
    let mut work = Calculation::new(&book, &Given::new());
    assert_eq!(
        work.value(0, at("A1")),
        Err(Why::UnknownFunction("TOTAL".to_owned()))
    );
    assert_eq!(work.value(0, at("A2")), Ok(Value::Number(10.0)));
}

/// The result of `formula` worked out at `place` of the first sheet of `xlsx`.
fn worked_in(xlsx: &Xlsx, formula: &str, place: &str) -> Result<Value, Why> {
    let book = Book::of(xlsx).map_err(|_error| Why::UnreadFormula)?;
    worked(formula, place, &book)
}

#[test]
fn a_name_s_relative_references_move_from_a1_to_the_cell_that_uses_it() {
    let xlsx = Built::default()
        .sheet(
            "Sheet1",
            vec![
                number("A1", "1"),
                number("C1", "3"),
                number("C3", "33"),
                number("D3", "44"),
                number("E5", "5"),
                number("F5", "6"),
                number("E6", "7"),
                number("F6", "8"),
                number("A5", "10"),
                number("B5", "20"),
                number("A6", "30"),
                number("B6", "40"),
            ],
        )
        .sheet("Sheet2", Vec::new())
        .name("Relative", None, "Sheet1!A1", false)
        .name("Absolute", None, "Sheet1!$A$1", false)
        .name("Row", None, "Sheet1!A$1", false)
        .name("Right", None, "Sheet1!B1", false)
        .name("Block", None, "Sheet1!A1:B2", false)
        .name("Alias", None, "Relative", false)
        .xlsx();
    assert_eq!(
        on_sheet_two(&xlsx, "TOTAL(Relative)", "C3"),
        Ok(Value::Number(33.0))
    );
    assert_eq!(
        on_sheet_two(&xlsx, "TOTAL(Absolute)", "C3"),
        Ok(Value::Number(1.0))
    );
    assert_eq!(
        on_sheet_two(&xlsx, "TOTAL(Row)", "C3"),
        Ok(Value::Number(3.0))
    );
    assert_eq!(
        on_sheet_two(&xlsx, "TOTAL(Right)", "C3"),
        Ok(Value::Number(44.0))
    );
    assert_eq!(
        on_sheet_two(&xlsx, "TOTAL(Block)", "E5"),
        Ok(Value::Number(26.0))
    );
    assert_eq!(
        on_sheet_two(&xlsx, "TOTAL(Alias)", "C3"),
        Ok(Value::Number(33.0))
    );
}

#[test]
fn a_name_s_relative_range_is_an_array_moved_whole() {
    let xlsx = Built::default()
        .sheet(
            "Sheet1",
            vec![
                number("H5", "1"),
                number("I5", "2"),
                number("H6", "3"),
                number("I6", "4"),
                array("H1", "H1:I2", "Block*10"),
                number("I1", "0"),
                number("H2", "0"),
                number("I2", "0"),
            ],
        )
        .name("Block", None, "Sheet1!A5:B6", false)
        .xlsx();
    let book = Book::of(&xlsx).unwrap();
    let mut work = calculation(&book);
    for (place, expected) in [
        ("H1", 10.0_f64),
        ("I1", 20.0_f64),
        ("H2", 30.0_f64),
        ("I2", 40.0_f64),
    ] {
        assert_eq!(
            work.value(0, at(place)),
            Ok(Value::Number(expected)),
            "{place}"
        );
    }
}

#[test]
fn a_name_s_relative_reference_goes_round_past_the_last_column() {
    let xlsx = Built::default()
        .sheet("Sheet1", vec![number("A1", "7"), number("B1", "8")])
        .name("Right", None, "Sheet1!B1", false)
        .xlsx();
    assert_eq!(
        worked_in(&xlsx, "TOTAL(Right)", "XFD1"),
        Ok(Value::Number(7.0))
    );
}

#[test]
fn a_table_s_name_alone_is_its_data_rows() {
    let xlsx = Built::default()
        .sheet(
            "Sheet1",
            vec![
                number("A1", "100"),
                number("B1", "200"),
                number("A2", "1"),
                number("B2", "2"),
                number("A3", "3"),
                number("B3", "4"),
                number("A4", "5"),
                number("B4", "6"),
            ],
        )
        .table(1, "Table1", "A1:B4", &["X", "Y"])
        .xlsx();
    assert_eq!(
        worked_in(&xlsx, "TOTAL(Table1)", "D1"),
        Ok(Value::Number(21.0))
    );
    assert_eq!(
        worked_in(&xlsx, "TOTAL(table1)", "D1"),
        Ok(Value::Number(21.0))
    );
    assert_eq!(
        worked_in(&xlsx, "TOTAL(Table1[])", "D1"),
        Ok(Value::Number(21.0))
    );
    assert_eq!(
        worked_in(&xlsx, "TOTAL(NoSuchName)", "D1"),
        Ok(Value::Error(ErrorValue::Name))
    );
}

#[test]
fn a_defined_name_comes_before_a_table_of_the_same_name() {
    let xlsx = Built::default()
        .sheet("Sheet1", vec![number("A1", "100"), number("A2", "1")])
        .table(1, "Table1", "A1:A2", &["X"])
        .name("Table1", None, "5", false)
        .xlsx();
    assert_eq!(
        worked_in(&xlsx, "TOTAL(Table1)", "D1"),
        Ok(Value::Number(5.0))
    );
}

#[test]
fn an_array_formula_over_a_sparse_whole_sheet_reference_is_left_as_too_large() {
    let xlsx = one_sheet(vec![
        number("A1", "1"),
        number("XFD1048576", "2"),
        array("C1", "C1:C2", "A:XFD+1"),
        number("C2", "0"),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let mut work = calculation(&book);
    assert_eq!(work.value(0, at("C1")), Err(Why::TooLarge));
    assert_eq!(work.value(0, at("C2")), Err(Why::TooLarge));
}

#[test]
fn an_array_formula_over_a_three_by_three_reference_is_unchanged() {
    let mut cells = Vec::new();
    for (index, place) in ["A1", "B1", "C1", "A2", "B2", "C2", "A3", "B3", "C3"]
        .iter()
        .enumerate()
    {
        cells.push(number(place, &index.to_string()));
    }
    cells.push(array("E1", "E1:G3", "A1:C3+1"));
    for place in ["F1", "G1", "E2", "F2", "G2", "E3", "F3", "G3"] {
        cells.push(number(place, "0"));
    }
    let xlsx = one_sheet(cells);
    let book = Book::of(&xlsx).unwrap();
    let mut work = calculation(&book);
    assert_eq!(work.value(0, at("E1")), Ok(Value::Number(1.0)));
    assert_eq!(work.value(0, at("G2")), Ok(Value::Number(6.0)));
    assert_eq!(work.value(0, at("G3")), Ok(Value::Number(9.0)));
}

/// The result of `formula` worked out at `place` of the second sheet of `xlsx`.
fn on_sheet_two(xlsx: &Xlsx, formula: &str, place: &str) -> Result<Value, Why> {
    let book = Book::of(xlsx).map_err(|_error| Why::UnreadFormula)?;
    evaluate_with(TABLE, formula, 1, at(place), &book, &Given::new())
}

/// Whether the rule formula `text`, written for A1, holds for `place`, over `book`.
fn holds_at(text: &str, place: &str, book: &Book<'_>) -> Option<bool> {
    holds(text, 0, at("A1"), at(place), book, &Given::new())
}

#[test]
fn a_rule_that_shades_every_second_row_holds_for_the_rows_that_divide_by_two() {
    let xlsx = one_sheet(Vec::new());
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(holds_at("MOD(ROW(),2)=0", "C4", &book), Some(true));
    assert_eq!(holds_at("MOD(ROW(),2)=0", "C5", &book), Some(false));
    assert_eq!(holds_at("MOD(ROW(),2)=0", "A1", &book), Some(false));
    assert_eq!(holds_at("MOD(ROW(),2)=0", "D10", &book), Some(true));
}

#[test]
fn a_rule_that_reads_one_column_with_an_absolute_column_holds_across_the_row() {
    let xlsx = one_sheet(vec![
        text("D1", "Late"),
        text("D2", "On time"),
        text("D3", "late"),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let rule = "$D1=\"Late\"";
    for place in ["A1", "B1", "C1", "D1"] {
        assert_eq!(holds_at(rule, place, &book), Some(true), "{place}");
    }
    for place in ["A2", "D2"] {
        assert_eq!(holds_at(rule, place, &book), Some(false), "{place}");
    }
    assert_eq!(holds_at(rule, "C3", &book), Some(true));
}

#[test]
fn a_relative_reference_is_moved_by_the_distance_from_the_first_cell() {
    let xlsx = one_sheet(vec![
        number("A1", "5"),
        number("B1", "3"),
        number("A2", "1"),
        number("B2", "3"),
        number("A3", "4"),
        number("B3", "4"),
    ]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(holds_at("A1>B1", "A1", &book), Some(true));
    assert_eq!(holds_at("A1>B1", "A2", &book), Some(false));
    assert_eq!(holds_at("A1>B1", "A3", &book), Some(false));
    assert_eq!(holds_at("A1>=B1", "A3", &book), Some(true));
}

#[test]
fn a_formula_that_reads_the_cell_it_is_asked_for_reads_the_cell_s_value() {
    let xlsx = one_sheet(vec![number("A1", "7"), own("A2", "A1*2", Some("14"))]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(holds_at("A1>5", "A1", &book), Some(true));
    assert_eq!(holds_at("A1>10", "A2", &book), Some(true));
    assert_eq!(holds_at("A1>20", "A2", &book), Some(false));
}

#[test]
fn a_rule_holds_for_true_and_for_a_number_other_than_zero_and_for_nothing_else() {
    let xlsx = one_sheet(vec![
        text("B1", "yes"),
        stored("B2", Some(CellTypeMember::E), Some("#N/A")),
    ]);
    let book = Book::of(&xlsx).unwrap();
    for (rule, held) in [
        ("TRUE", true),
        ("5", true),
        ("-0.5", true),
        ("FALSE", false),
        ("0", false),
        ("Z9", false),
        ("B1", false),
        ("\"text\"", false),
        ("B2", false),
        ("1/0", false),
    ] {
        assert_eq!(holds_at(rule, "A1", &book), Some(held), "{rule}");
    }
}

#[test]
fn a_formula_that_is_not_worked_out_gives_no_answer_and_the_reason() {
    let xlsx = one_sheet(vec![number("A1", "1")]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(holds_at("XIRR(A1:A3,B1:B3)=0", "A1", &book), None);
    assert_eq!(holds_at("1+", "A1", &book), None);
    let mut work = Calculation::new(&book, &Given::new());
    assert_eq!(
        work.holds("XIRR(A1:A3,B1:B3)=0", 0, at("A1"), at("B2")),
        Err(Why::UnknownFunction("XIRR".to_owned()))
    );
    assert_eq!(
        work.holds("1+", 0, at("A1"), at("A1")),
        Err(Why::UnreadFormula)
    );
    assert_eq!(
        work.holds("NOW()>0", 0, at("A1"), at("A1")),
        Err(Why::NoMoment)
    );
    assert_eq!(work.left(), []);
}

#[test]
fn a_rule_that_reads_the_moment_uses_the_one_given() {
    let xlsx = one_sheet(Vec::new());
    let book = Book::of(&xlsx).unwrap();
    let given = Given {
        now: Some(45_000.5_f64),
        ..Given::new()
    };
    assert_eq!(
        holds("TODAY()=45000", 0, at("A1"), at("A1"), &book, &given),
        Some(true)
    );
}

#[test]
fn a_cell_a_rule_reads_over_many_cells_is_worked_out_once() {
    let xlsx = one_sheet(vec![own("Z1", "TALLIED(1)", None)]);
    let book = Book::of(&xlsx).unwrap();
    let work = calculation(&book);
    let before = TALLIED_RUNS.load(Ordering::SeqCst);
    for row in 1..=10_000_u32 {
        assert_eq!(
            work.holds("$Z$1>0", 0, at("A1"), CellReference::new(1, row)),
            Ok(true)
        );
    }
    assert_eq!(TALLIED_RUNS.load(Ordering::SeqCst) - before, 1);
}

#[test]
fn a_rule_formula_that_reads_a_cell_in_a_cycle_gives_the_cycle() {
    let xlsx = one_sheet(vec![own("B1", "B2", None), own("B2", "B1", None)]);
    let book = Book::of(&xlsx).unwrap();
    let mut work = calculation(&book);
    assert_eq!(work.holds("B1>0", 0, at("A1"), at("A1")), Err(Why::Cycle));
    assert_eq!(left_cells(work.left()).len(), 2);
}

#[test]
fn a_rule_is_worked_out_with_the_cell_as_its_place_in_a_table_of_functions() {
    let xlsx = one_sheet(Vec::new());
    let book = Book::of(&xlsx).unwrap();
    let work = calculation(&book);
    assert_eq!(work.holds("PLACE(0)=7", 0, at("A1"), at("C7")), Ok(true));
    assert_eq!(work.holds("PLACE(0)=7", 0, at("A1"), at("C8")), Ok(false));
}

/// The values of `places` on the first sheet of `xlsx`, worked out with the table of officekit.
fn values_of(xlsx: &Xlsx, places: &[&str]) -> Vec<Result<Value, Why>> {
    let book = Book::of(xlsx).unwrap();
    let mut work = Calculation::new(&book, &Given::new());
    places
        .iter()
        .map(|place| work.value(0, at(place)))
        .collect()
}

/// `numbers` as the results of formulas.
fn numbers(numbers: &[f64]) -> Vec<Result<Value, Why>> {
    numbers
        .iter()
        .map(|number| Ok(Value::Number(*number)))
        .collect()
}

#[test]
fn a_function_of_one_value_over_a_row_of_cells_is_worked_out_for_each_cell() {
    let xlsx = one_sheet(vec![
        number("A1", "1"),
        number("B1", "400"),
        number("C1", "800"),
        array("A2", "A2:C2", "YEAR(A1:C1)"),
        number("B2", "0"),
        number("C2", "0"),
        array("A3", "A3:A3", "YEAR(A1:C1)"),
    ]);
    // Serial 1 is 1900-01-01, 400 is 1901-02-03 and 800 is 1902-03-10. A single cell takes the
    // first, as section 18.17.2.4's SQRT(A1:A4) returns 1 in an array formula of one cell.
    assert_eq!(
        values_of(&xlsx, &["A2", "B2", "C2", "A3"]),
        numbers(&[1900.0_f64, 1901.0_f64, 1902.0_f64, 1900.0_f64])
    );
}

#[test]
fn a_formula_whose_result_is_an_empty_cell_is_zero_when_joined() {
    let xlsx = one_sheet(vec![
        own("B1", "A1", None),
        own("C1", r#"B1&" to "&B1"#, None),
    ]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(
        calculation(&book).value(0, at("C1")),
        Ok(Value::Text("0 to 0".to_owned()))
    );
}

#[test]
fn a_defined_name_over_a_row_of_texts_is_read_text_by_text_through_nested_calls() {
    let xlsx = Built::default()
        .sheet(
            "Sheet1",
            vec![
                text_cell("A1", "2019x"),
                text_cell("B1", "2020x"),
                text_cell("C1", "2021x"),
                array("A2", "A2:C2", "YEAR(DATE(LEFT(N,4),1,1))"),
                number("B2", "0"),
                number("C2", "0"),
            ],
        )
        .name("N", None, "Sheet1!$A$1:$C$1", false)
        .xlsx();
    assert_eq!(
        values_of(&xlsx, &["A2", "B2", "C2"]),
        numbers(&[2019.0_f64, 2020.0_f64, 2021.0_f64])
    );
}

#[test]
fn index_with_an_array_of_row_numbers_gives_each_row_s_first_value() {
    // INDEX({2,3;4,5},1) is the first row {2,3} and INDEX({2,3;4,5},2) the second, {4,5}: each
    // cell takes the first value of its row.
    let xlsx = one_sheet(vec![
        array("A1", "A1:B1", "INDEX({2,3;4,5},{1,2})"),
        number("B1", "0"),
    ]);
    assert_eq!(
        values_of(&xlsx, &["A1", "B1"]),
        numbers(&[2.0_f64, 4.0_f64])
    );
}

/// A1:D2 holding 1 to 8 by row, with the defined name `N` over `Data!$C$1:$D$2` and the
/// formula `text` in F1.
fn grid_with_name(text: &str) -> Xlsx {
    let mut cells: Vec<Cell> = ["A1", "B1", "C1", "D1", "A2", "B2", "C2", "D2"]
        .iter()
        .zip(1_u32..)
        .map(|(place, held)| number(place, &held.to_string()))
        .collect();
    cells.push(own("F1", text, None));
    Built::default()
        .sheet("Data", cells)
        .sheet("Other", Vec::new())
        .name("N", None, "Data!$C$1:$D$2", false)
        .xlsx()
}

#[test]
fn a_range_between_a_reference_without_a_sheet_and_one_naming_it_is_one_range() {
    // A1:D2 sums to 1 + 2 + ... + 8 and A1:B2 to 1 + 2 + 5 + 6.
    for (text, sum) in [
        ("SUM(A1:B2:N)", 36.0_f64),
        ("SUM(N:A1)", 36.0_f64),
        ("SUM((A1):Data!B2)", 14.0_f64),
    ] {
        assert_eq!(
            values_of(&grid_with_name(text), &["F1"]),
            numbers(&[sum]),
            "{text}"
        );
    }
    assert_eq!(
        values_of(&grid_with_name("SUM((A1):Other!B2)"), &["F1"]),
        vec![Ok(Value::Error(ErrorValue::Value))]
    );
}

/// Sheet1 holding 1 to 4 in A1:B2 and `text` in F1, and the sheets Jan and Feb each holding 5
/// and 6 in A1.
fn named_sheets(text: &str) -> Xlsx {
    let mut cells: Vec<Cell> = ["A1", "B1", "A2", "B2"]
        .iter()
        .zip(1_u32..)
        .map(|(place, held)| number(place, &held.to_string()))
        .collect();
    cells.push(own("F1", text, None));
    Built::default()
        .sheet("Sheet1", cells)
        .sheet("Jan", vec![number("A1", "5")])
        .sheet("Feb", vec![number("A1", "6")])
        .sheet("Sheet2", vec![number("A1", "7")])
        .xlsx()
}

#[test]
fn a_range_from_a_reference_to_one_naming_a_sheet_is_worked_out_as_the_range_operator() {
    for (text, expected) in [
        ("SUM(A1:Sheet1!B2)", Ok(Value::Number(10.0))),
        ("SUM(A1:Jan!B2)", Ok(Value::Error(ErrorValue::Value))),
        ("SUM(Jan:Feb!A1)", Ok(Value::Number(11.0))),
        (
            "SUM('A1:Sheet1'!B2)",
            Ok(Value::Error(ErrorValue::Reference)),
        ),
        ("Sheet2!A1", Ok(Value::Number(7.0))),
        ("SUM(Sheet1:Sheet2!A1)", Ok(Value::Number(19.0))),
    ] {
        assert_eq!(
            values_of(&named_sheets(text), &["F1"]),
            vec![expected],
            "{text}"
        );
    }
}

#[test]
fn the_range_over_a_union_is_one_rectangle_of_every_area() {
    let sum = |text: &str| values_of(&grid_with_name(text), &["F1"]);
    assert_eq!(sum("SUM((A1,A2):B2)"), numbers(&[14.0_f64]));
    assert_eq!(sum("SUM(A1:(B1,A2))"), numbers(&[14.0_f64]));
    assert_eq!(
        sum("SUM((A1,Other!A2):A3)"),
        vec![Ok(Value::Error(ErrorValue::Value))]
    );
}

#[test]
fn a_union_where_one_value_is_needed_is_not_a_value_outside_an_array_formula() {
    let xlsx = one_sheet(vec![
        number("A1", "100"),
        number("A2", "5"),
        own("C1", "(A1,A2)%", None),
        own("D1", "LEN((A1,A2))", None),
        own("C2", "A1:A3*2", None),
        own("D2", "(A1)%", None),
    ]);
    let missing = Ok(Value::Error(ErrorValue::Value));
    assert_eq!(
        values_of(&xlsx, &["C1", "D1", "C2", "D2"]),
        vec![
            missing.clone(),
            missing,
            Ok(Value::Number(10.0_f64)),
            Ok(Value::Number(1.0_f64)),
        ]
    );
}

#[test]
fn an_array_formula_repeats_a_one_cell_array_over_a_column_of_cells() {
    let xlsx = one_sheet(vec![
        number("A1", "1"),
        number("A2", "2"),
        number("A3", "3"),
        number("A4", "4"),
        number("B1", "5"),
        array("D1", "D1:D1", "SUM(B1+A1:A4)"),
    ]);
    assert_eq!(values_of(&xlsx, &["D1"]), numbers(&[30.0_f64]));
}

#[test]
fn iferror_pairs_a_row_of_values_with_a_one_cell_replacement_in_an_array_formula() {
    let xlsx = one_sheet(vec![
        number("A1", "1"),
        own("B1", "1/0", None),
        number("C1", "3"),
        own("D1", "1/0", None),
        number("E1", "9"),
        array("A2", "A2:D2", "IFERROR(A1:D1,E1)"),
        number("B2", "0"),
        number("C2", "0"),
        number("D2", "0"),
    ]);
    assert_eq!(
        values_of(&xlsx, &["A2", "B2", "C2", "D2"]),
        numbers(&[1.0_f64, 9.0_f64, 3.0_f64, 9.0_f64])
    );
}

#[test]
fn countif_with_an_array_of_criteria_counts_for_each_criterion() {
    let xlsx = one_sheet(vec![
        number("A1", "1"),
        number("A2", "2"),
        number("A3", "1"),
        number("A4", "3"),
        number("A5", "1"),
        array("C1", "C1:D1", "COUNTIF(A1:A5,{1,2})"),
        number("D1", "0"),
    ]);
    // Three cells hold 1 and one holds 2.
    assert_eq!(
        values_of(&xlsx, &["C1", "D1"]),
        numbers(&[3.0_f64, 1.0_f64])
    );
}

#[test]
fn a_function_of_one_value_over_a_column_shorter_than_its_range_ends_in_not_available() {
    let xlsx = one_sheet(vec![
        number("A1", "1"),
        number("A2", "4"),
        number("A3", "9"),
        number("A4", "16"),
        array("A5", "A5:A9", "LEN(A1:A4)"),
        number("A6", "0"),
        number("A7", "0"),
        number("A8", "0"),
        number("A9", "0"),
    ]);
    let mut expected = numbers(&[1.0_f64, 1.0_f64, 1.0_f64, 2.0_f64]);
    expected.push(Ok(Value::Error(ErrorValue::NotAvailable)));
    assert_eq!(values_of(&xlsx, &["A5", "A6", "A7", "A8", "A9"]), expected);
}

#[test]
fn a_function_of_one_value_over_a_row_of_cells_outside_an_array_formula_intersects() {
    let xlsx = one_sheet(vec![
        number("A1", "1"),
        number("B1", "400"),
        number("C1", "800"),
        own("B5", "YEAR(A1:C1)", None),
        own("D5", "YEAR(A1:C1)", None),
    ]);
    // B5 reads B1, serial 400 in 1901; column D meets no cell of A1:C1.
    assert_eq!(
        values_of(&xlsx, &["B5", "D5"]),
        [
            Ok(Value::Number(1901.0)),
            Ok(Value::Error(ErrorValue::Value))
        ]
    );
}

#[test]
fn arguments_of_one_column_and_one_row_are_repeated_to_their_broadcast_shape() {
    let xlsx = one_sheet(vec![
        array("A1", "A1:B2", "MOD({7;8},{3,5})"),
        number("B1", "0"),
        number("A2", "0"),
        number("B2", "0"),
    ]);
    // 7 mod 3 and 7 mod 5, then 8 mod 3 and 8 mod 5.
    assert_eq!(
        values_of(&xlsx, &["A1", "B1", "A2", "B2"]),
        numbers(&[1.0_f64, 2.0_f64, 2.0_f64, 3.0_f64])
    );
}

#[test]
fn a_place_one_argument_lacks_is_not_available() {
    let xlsx = one_sheet(vec![
        array("A1", "A1:C1", "MOD({7,8,9},{4,5})"),
        number("B1", "0"),
        number("C1", "0"),
    ]);
    // 7 mod 4 and 8 mod 5; the divisors have no third column.
    let mut expected = numbers(&[3.0_f64, 3.0_f64]);
    expected.push(Ok(Value::Error(ErrorValue::NotAvailable)));
    assert_eq!(values_of(&xlsx, &["A1", "B1", "C1"]), expected);
}

#[test]
fn a_branch_if_does_not_take_is_not_worked_out_in_an_array_formula() {
    // NOW() would leave the formula, for no moment is given.
    let xlsx = one_sheet(vec![
        array("A1", "A1:B1", "IF(TRUE,1,NOW())"),
        number("B1", "0"),
    ]);
    assert_eq!(
        values_of(&xlsx, &["A1", "B1"]),
        numbers(&[1.0_f64, 1.0_f64])
    );
}

#[test]
fn a_call_worked_out_for_more_elements_than_the_bound_is_left_as_too_large() {
    // A column of 10,000 cells against a row of 16,383: 163,830,000 runs.
    let xlsx = one_sheet(vec![
        number("A10000", "1"),
        number("XFD1", "1"),
        array("B2", "B2:B2", "MOD(A1:A10000,B1:XFD1)"),
    ]);
    assert_eq!(values_of(&xlsx, &["B2"]), [Err(Why::TooLarge)]);
}

#[test]
fn if_passes_a_reference_of_several_cells_through_whole_in_an_array_formula() {
    let xlsx = one_sheet(vec![
        number("A1", "2"),
        number("A2", "4"),
        number("A3", "6"),
        number("B1", "5"),
        array("C1", "C1:C3", "ROW(IF(TRUE,A1:A3))"),
        number("C2", "0"),
        number("C3", "0"),
        array("D1", "D1:D1", "SUM(IF(TRUE,(A1,B1)))"),
    ]);
    // ROW reads the rows of A1:A3; SUM reads both areas, 2 + 5.
    assert_eq!(
        values_of(&xlsx, &["C1", "C2", "C3", "D1"]),
        numbers(&[1.0_f64, 2.0_f64, 3.0_f64, 7.0_f64])
    );
}

#[test]
fn a_branch_of_several_cells_is_read_element_by_element_with_a_test_of_several_values() {
    let xlsx = one_sheet(vec![
        number("A1", "3"),
        number("B1", "8"),
        array("C1", "C1:D1", "IF({TRUE,FALSE},A1:B1,10)"),
        number("D1", "0"),
    ]);
    // The first element takes A1, the second the value-if-false.
    assert_eq!(
        values_of(&xlsx, &["C1", "D1"]),
        numbers(&[3.0_f64, 10.0_f64])
    );
}

#[test]
fn a_reference_to_an_empty_cell_stays_a_blank_inside_a_formula() {
    let xlsx = one_sheet(vec![own("B1", r#"A1&"x""#, None), own("C1", "A1+1", None)]);
    let book = Book::of(&xlsx).unwrap();
    let mut work = calculation(&book);
    assert_eq!(work.value(0, at("B1")), Ok(Value::Text("x".to_owned())));
    assert_eq!(work.value(0, at("C1")), Ok(Value::Number(1.0)));
}

#[test]
fn the_value_of_a_formula_cell_that_gives_an_empty_cell_is_the_number_zero() {
    let xlsx = one_sheet(vec![own("B1", "A1", None)]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(
        calculation(&book).value(0, at("B1")),
        Ok(Value::Number(0.0))
    );
}

/// A locale of a day before its month, `.` before a fraction, `,` between groups of digits, and
/// the pound.
fn pounds() -> Locale {
    Locale::new(DateOrder::DayMonthYear, '.', ',', vec!["\u{a3}".to_owned()])
}

/// The values of `formulas`, each worked out in C1 of a sheet whose A1 and B1 hold 5 and 59,
/// `given` given.
fn under(formulas: &[&str], given: &Given) -> Vec<Result<Value, Why>> {
    let xlsx = one_sheet(vec![number("A1", "5"), number("B1", "59")]);
    let book = Book::of(&xlsx).unwrap();
    formulas
        .iter()
        .map(|formula| evaluate(formula, 0, at("C1"), &book, given))
        .collect()
}

#[test]
fn a_date_in_the_locale_s_form_is_its_serial_in_the_workbook_s_date_system() {
    let given = Given::new().with_locale(pounds());
    // In a Transitional workbook's 1900 system Office counts a February 29th, 1900 at 60, so
    // 1900-03-01 is 61.
    assert_eq!(
        under(&["MAX(A1:B1,\"01/03/1900\")"], &given),
        [Ok(Value::Number(61.0_f64))]
    );
}

#[test]
fn count_counts_a_day_and_a_month_alone_in_the_year_of_the_moment() {
    // The moment is 2025-01-01, serial 45658, and 26/08 is 2025-08-26, 237 days later. COUNT
    // counts A1, B1, the written TRUE and the written date.
    let given = Given::new().with_locale(pounds()).with_now(45_658.5_f64);
    assert_eq!(
        under(&["COUNT(A1:B1,TRUE,\"26/08\")", "\"26/08\"+0"], &given),
        [Ok(Value::Number(4.0_f64)), Ok(Value::Number(45_895.0_f64))]
    );
}

#[test]
fn a_currency_amount_is_its_number() {
    let given = Given::new().with_locale(pounds());
    assert_eq!(
        under(
            &[
                "A1+\"\u{a3}0\"",
                "\"\u{a3}1,234.50\"+0",
                "\"(\u{a3}5)\"+0",
                "-\"\u{a3}5\"",
                "\"\u{a3}50\"%",
            ],
            &given
        ),
        [
            Ok(Value::Number(5.0_f64)),
            Ok(Value::Number(1_234.5_f64)),
            Ok(Value::Number(-5.0_f64)),
            Ok(Value::Number(-5.0_f64)),
            Ok(Value::Number(0.5_f64)),
        ]
    );
}

#[test]
fn with_no_locale_a_date_or_a_currency_amount_is_no_number() {
    let given = Given::new().with_now(45_658.5_f64);
    assert_eq!(
        under(
            &[
                "MAX(A1:B1,\"01/03/1900\")",
                "COUNT(A1:B1,TRUE,\"26/08\")",
                "A1+\"\u{a3}0\"",
            ],
            &given
        ),
        [
            Ok(Value::Error(ErrorValue::Value)),
            Ok(Value::Number(3.0_f64)),
            Ok(Value::Error(ErrorValue::Value)),
        ]
    );
}

#[test]
fn a_locale_of_the_month_first_reads_the_month_before_the_day() {
    let given = Given::new().with_locale(Locale::new(
        DateOrder::MonthDayYear,
        '.',
        ',',
        vec!["$".to_owned()],
    ));
    // 2024-08-26 is serial 45530: 2024-01-01 is 45292, and 238 days come before it.
    assert_eq!(
        under(&["\"08/26/2024\"+0"], &given),
        [Ok(Value::Number(45_530.0_f64))]
    );
}

#[test]
fn a_day_and_a_month_alone_with_no_moment_leave_the_formula() {
    let given = Given::new().with_locale(pounds());
    assert_eq!(
        under(
            &[
                "\"26/08\"+0",
                "COUNT(A1:B1,TRUE,\"26/08\")",
                "IFERROR(MOD(\"26/08\",7),0)",
            ],
            &given
        ),
        [Err(Why::NoMoment), Err(Why::NoMoment), Err(Why::NoMoment)]
    );
}

#[test]
fn every_reading_of_a_text_as_a_number_takes_the_locale() {
    let given = Given::new().with_locale(pounds());
    // COUNTIF: A1 and B1, 5 and 59, are both under 01/03/1900, serial 61.
    assert_eq!(
        under(
            &[
                "ROUND(\"\u{a3}2.675\",2)",
                "MOD(\"\u{a3}7\",4)",
                "LEFT(\"abc\",\"\u{a3}2\")",
                "DATE(\"\u{a3}2024\",8,26)",
                "YEAR(\"26/08/2024\")",
                "COUNTIF(A1:B1,\"<01/03/1900\")",
                "SUMIF(A1:B1,\">\u{a3}10\")",
            ],
            &given
        ),
        [
            Ok(Value::Number(2.68_f64)),
            Ok(Value::Number(3.0_f64)),
            Ok(Value::Text("ab".to_owned())),
            Ok(Value::Number(45_530.0_f64)),
            Ok(Value::Number(2_024.0_f64)),
            Ok(Value::Number(2.0_f64)),
            Ok(Value::Number(59.0_f64)),
        ]
    );
}
