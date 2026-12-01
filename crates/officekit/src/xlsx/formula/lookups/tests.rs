use alloc::collections::BTreeMap;

use super::{Mode, find, whole};
use crate::parts::kinds::SpreadsheetKind;
use crate::parts::part_root::store;
use crate::parts::{table_definition, worksheet};
use crate::xlsx::Xlsx;
use crate::xlsx::formula::{
    Book, Calculation, ErrorValue, Given, Reference, Sheets, Value, Why, evaluate, function,
    resolve_r1c1,
};
use crate::xlsx::reference::{Absolute, Area, CellReference, LAST_COLUMN, LAST_ROW, Marks, cell};
use officekit_markup::spreadsheet::{
    Cell, CellType, CellTypeMember, CellValue, DefinedName, DefinedNames, FormulaF, FormulaType,
    FormulaTypeMember, Row, SheetInformation, Table, TableColumn, Worksheet,
};
use officekit_xml::conformance::ConformanceClass;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::write::WriteOptions;

/// The approximate searches of two test sheets that Excel recalculated, one over arrays and one
/// over the tables in B5:E9 and B11:F14: a formula with `{}` for the value looked for, the
/// values looked for and the values Excel stored, as formulas, Z1 an empty cell.
const PROBES: [(&str, &str, &str); 62] = [
    (
        "HLOOKUP({},{-1.1,2.1,3.1,4.1;5,6,7,8},2,-2)",
        "-1.1 2.1 3 4 4.1 Z1 \"b\" TRUE",
        "5 6 6 7 8 5 #N/A #N/A",
    ),
    (
        "LOOKUP({},{-1.1,2.1,3.1,4.1})",
        "-2 2 3 4 4.1 20 \"b\" TRUE",
        "#N/A -1.1 2.1 3.1 4.1 4.1 #N/A #N/A",
    ),
    (
        "LOOKUP({},{-1.1,2.1,3.1,4.1},{\"L\",\"ML\",\"MR\",\"R\"})",
        "20",
        "\"R\"",
    ),
    (
        "LOOKUP({},{\"a\",2.1,\"b\",4.1})",
        "-2 2 3 4 4.1 Z1 \"b\" TRUE",
        "#N/A #N/A 2.1 2.1 4.1 #N/A \"b\" #N/A",
    ),
    (
        "LOOKUP({},{\"a\",2.1,\"b\",4.1},{\"L\",\"ML\",\"MR\",\"R\"})",
        "20",
        "\"R\"",
    ),
    (
        "LOOKUP({},{FALSE,2.1,TRUE,4.1})",
        "-2 2 3 4 4.1 Z1 \"b\" TRUE",
        "#N/A #N/A 2.1 2.1 4.1 #N/A #N/A TRUE",
    ),
    (
        "LOOKUP({},{FALSE,2.1,TRUE,4.1},{\"L\",\"ML\",\"MR\",\"R\"})",
        "20",
        "\"R\"",
    ),
    (
        "LOOKUP({},{4.1,2.1,3.1,1.1})",
        "-2 2 3 4 4.1 Z1 \"b\" TRUE",
        "#N/A #N/A 2.1 1.1 1.1 #N/A #N/A #N/A",
    ),
    (
        "LOOKUP({},{4.1,2.1,3.1,1.1},{\"L\",\"ML\",\"MR\",\"R\"})",
        "20",
        "\"R\"",
    ),
    (
        "LOOKUP({},{\"b\",4.1,\"a\",1.1})",
        "-2 2 3 4 4.1 Z1 \"b\" TRUE",
        "#N/A #N/A #N/A #N/A 4.1 #N/A \"a\" #N/A",
    ),
    (
        "LOOKUP({},{\"b\",4.1,\"a\",1.1},{\"L\",\"ML\",\"MR\",\"R\"})",
        "20",
        "\"R\"",
    ),
    (
        "LOOKUP({},{\"\",4.1,\"a\",1.1})",
        "-2 2 3 4 4.1 Z1 \"b\" TRUE",
        "#N/A #N/A #N/A #N/A 4.1 #N/A \"a\" #N/A",
    ),
    (
        "LOOKUP({},{\"\",4.1,\"a\",1.1},{\"L\",\"ML\",\"MR\",\"R\"})",
        "20",
        "\"R\"",
    ),
    (
        "LOOKUP({},{TRUE,4.1,FALSE,1.1})",
        "-2 2 3 4 4.1 Z1 \"b\" TRUE",
        "#N/A #N/A #N/A #N/A 4.1 #N/A #N/A FALSE",
    ),
    (
        "LOOKUP({},{TRUE,4.1,FALSE,1.1},{\"L\",\"ML\",\"MR\",\"R\"})",
        "20",
        "\"R\"",
    ),
    (
        "LOOKUP({},{TRUE,4.1,FALSE,\"b\"})",
        "-2 2 3 4 4.1 Z1 \"b\" TRUE",
        "#N/A #N/A #N/A #N/A 4.1 #N/A \"b\" FALSE",
    ),
    (
        "LOOKUP({},{TRUE,4.1,FALSE,\"b\"},{\"L\",\"ML\",\"MR\",\"R\"})",
        "20",
        "\"ML\"",
    ),
    (
        "LOOKUP({},{TRUE,FALSE,\"a\",\"b\"})",
        "-2 2 3 4 4.1 Z1 \"b\" TRUE",
        "#N/A #N/A #N/A #N/A #N/A #N/A \"b\" FALSE",
    ),
    (
        "LOOKUP({},{TRUE,FALSE,\"a\",\"b\"},{\"L\",\"ML\",\"MR\",\"R\"})",
        "20",
        "#N/A",
    ),
    (
        "MATCH({},{-1.1,2.1,3.1,4.1})",
        "-2 1.1 3 4 4.1 Z1 \"*b?u*\" TRUE",
        "#N/A 1 2 3 4 1 #N/A #N/A",
    ),
    (
        "MATCH({},{\"a\",2.1,\"c bau c\",4.1})",
        "-2 1.1 3 4 4.1 Z1 \"*b?u*\" TRUE",
        "#N/A #N/A 2 2 4 #N/A #N/A #N/A",
    ),
    (
        "MATCH({},{FALSE,2.1,TRUE,4.1})",
        "-2 1.1 3 4 4.1 Z1 \"*b?u*\" TRUE",
        "#N/A #N/A 2 2 4 #N/A #N/A 3",
    ),
    (
        "MATCH({},{4.1,3.1,2.1,1.1})",
        "-2 1.1 3 4 4.1 Z1 \"*b?u*\" TRUE",
        "#N/A #N/A #N/A 4 4 #N/A #N/A #N/A",
    ),
    (
        "MATCH({},{\"c bau c\",4.1,\"a\",1.1})",
        "-2 1.1 3 4 4.1 Z1 \"*b?u*\" TRUE",
        "#N/A #N/A #N/A #N/A 2 #N/A #N/A #N/A",
    ),
    (
        "MATCH({},{\"\",4.1,\"a\",1.1})",
        "-2 1.1 3 4 4.1 Z1 \"*b?u*\" TRUE",
        "#N/A #N/A #N/A #N/A 2 #N/A 1 #N/A",
    ),
    (
        "MATCH({},{TRUE,4.1,FALSE,1.1})",
        "-2 1.1 3 4 4.1 Z1 \"*b?u*\" TRUE",
        "#N/A #N/A #N/A #N/A 2 #N/A #N/A 3",
    ),
    (
        "MATCH({},{TRUE,4.1,FALSE,\"c bau c\"})",
        "-2 1.1 3 4 4.1 Z1 \"*b?u*\" TRUE",
        "#N/A #N/A #N/A #N/A 2 #N/A #N/A 3",
    ),
    (
        "MATCH({},{TRUE,FALSE,\"a\",\"c bau c\"})",
        "-2 1.1 3 4 4.1 Z1 \"*b?u*\" TRUE",
        "#N/A #N/A #N/A #N/A #N/A #N/A #N/A 2",
    ),
    (
        "MATCH({},{-1.1,2.1,3.1,4.1},-1)",
        "-2 1.1 3 4 4.1 Z1 \"*b?u*\" TRUE",
        "4 #N/A #N/A #N/A #N/A #N/A #N/A #N/A",
    ),
    (
        "MATCH({},{\"a\",2.1,\"c bau c\",4.1},-1)",
        "-2 1.1 3 4 4.1 Z1 \"*b?u*\" TRUE",
        "4 4 #N/A #N/A #N/A 4 3 #N/A",
    ),
    (
        "MATCH({},{FALSE,2.1,TRUE,4.1},-1)",
        "-2 1.1 3 4 4.1 Z1 \"*b?u*\" TRUE",
        "4 4 #N/A #N/A #N/A 4 #N/A #N/A",
    ),
    (
        "MATCH({},{4.1,3.1,2.1,1.1},-1)",
        "-2 1.1 3 4 4.1 Z1 \"*b?u*\" TRUE",
        "4 4 2 1 1 4 #N/A #N/A",
    ),
    (
        "MATCH({},{\"c bau c\",4.1,\"a\",1.1},-1)",
        "-2 1.1 3 4 4.1 Z1 \"*b?u*\" TRUE",
        "4 4 2 2 2 4 3 #N/A",
    ),
    (
        "MATCH({},{\"\",4.1,\"a\",1.1},-1)",
        "-2 1.1 3 4 4.1 Z1 \"*b?u*\" TRUE",
        "4 4 2 2 2 4 #N/A #N/A",
    ),
    (
        "MATCH({},{TRUE,4.1,FALSE,1.1},-1)",
        "-2 1.1 3 4 4.1 Z1 \"*b?u*\" TRUE",
        "4 4 2 2 2 4 #N/A 1",
    ),
    (
        "MATCH({},{TRUE,4.1,FALSE,\"c bau c\"},-1)",
        "-2 1.1 3 4 4.1 Z1 \"*b?u*\" TRUE",
        "2 2 2 2 2 2 4 1",
    ),
    (
        "MATCH({},{TRUE,FALSE,\"a\",\"c bau c\"},-1)",
        "-2 1.1 3 4 4.1 Z1 \"*b?u*\" TRUE",
        "#N/A #N/A #N/A #N/A #N/A #N/A 4 1",
    ),
    (
        "VLOOKUP({},{-1.1,5;2.1,6;3.1,7;4.1,8},2,-2)",
        "-1.1 2.1 3 4 4.1 Z1 \"b\" TRUE",
        "5 6 6 7 8 5 #N/A #N/A",
    ),
    (
        "HLOOKUP({},$B$11:$F$14,2)",
        "-1 0.5 2 3 4.5 Z1",
        "#N/A \"a\" \"i\" \"o\" \"u\" \"a\"",
    ),
    ("HLOOKUP({},$B$12:$F$14,1)", "\"plugh\" TRUE", "\"o\" #N/A"),
    (
        "HLOOKUP({},$B$11:$F$14,3)",
        "-1 0.5 2 3 4.5 Z1",
        "#N/A Z1 TRUE #VALUE! #N/A Z1",
    ),
    (
        "HLOOKUP({},$B$12:$F$14,2)",
        "\"plugh\" TRUE",
        "#VALUE! #N/A",
    ),
    (
        "HLOOKUP({},$B$11:$F$14,4)",
        "-1 0.5 2 3 4.5 Z1",
        "#N/A #DIV/0! #NULL! #NUM! #REF! #DIV/0!",
    ),
    ("HLOOKUP({},$B$12:$F$14,3)", "\"plugh\" TRUE", "#NUM! #N/A"),
    (
        "LOOKUP({},$B$11:$F$12)",
        "-1 0.5 2 3 4.5 Z1 \"plugh\" TRUE",
        "#N/A \"a\" \"i\" \"o\" \"u\" \"a\" #N/A #N/A",
    ),
    (
        "LOOKUP({},$B$11:$F$13)",
        "-1 0.5 2 3 4.5 Z1 \"plugh\" TRUE",
        "#N/A Z1 TRUE #VALUE! #N/A Z1 #N/A #N/A",
    ),
    (
        "LOOKUP({},$B$11:$F$14)",
        "-1 0.5 2 3 4.5 Z1 \"plugh\" TRUE",
        "#N/A #DIV/0! #NULL! #NUM! #REF! #DIV/0! #N/A #N/A",
    ),
    (
        "LOOKUP({},$B$5:$C$9)",
        "-1 0.5 2 3 4.5 Z1 \"plugh\" TRUE",
        "#N/A \"a\" \"i\" \"o\" \"u\" \"a\" #N/A #N/A",
    ),
    (
        "LOOKUP({},$B$5:$D$9)",
        "-1 0.5 2 3 4.5 Z1 \"plugh\" TRUE",
        "#N/A Z1 TRUE #VALUE! #N/A Z1 #N/A #N/A",
    ),
    (
        "LOOKUP({},$B$5:$E$9)",
        "-1 0.5 2 3 4.5 Z1 \"plugh\" TRUE",
        "#N/A #DIV/0! #NULL! #NUM! #REF! #DIV/0! #N/A #N/A",
    ),
    (
        "LOOKUP({},$B$5:$C$9,$C$5:$C$9)",
        "-1 0.5 2 3 4.5 Z1 \"plugh\" TRUE",
        "#N/A \"a\" \"i\" \"o\" \"u\" \"a\" #N/A #N/A",
    ),
    (
        "LOOKUP({},$B$5:$C$9,$D$5:$D$9)",
        "-1 0.5 2 3 4.5 Z1 \"plugh\" TRUE",
        "#N/A Z1 TRUE #VALUE! #N/A Z1 #N/A #N/A",
    ),
    (
        "LOOKUP({},$B$5:$C$9,$E$5:$E$9)",
        "-1 0.5 2 3 4.5 Z1 \"plugh\"",
        "#N/A #DIV/0! #NULL! #NUM! #REF! #DIV/0! #N/A",
    ),
    (
        "MATCH({},$B$5:$B$9,-1)",
        "-1 0.5 2 3 4.5 Z1 \"plugh\" TRUE",
        "5 #N/A #N/A #N/A #N/A 1 #N/A #N/A",
    ),
    (
        "MATCH({},$C$5:$C$9,-1)",
        "-1 0.5 2 3 4.5 Z1 \"plugh\" TRUE",
        "#N/A #N/A #N/A #N/A #N/A #N/A #N/A #N/A",
    ),
    (
        "MATCH({},$E$5:$E$9,-1)",
        "-1 0.5 2 3 4.5 Z1 \"plugh\" TRUE",
        "#N/A #N/A #N/A #N/A #N/A #N/A #N/A #N/A",
    ),
    (
        "VLOOKUP({},$B$5:$E$9,2)",
        "-1 0.5 2 3 4.5 Z1",
        "#N/A \"a\" \"i\" \"o\" \"u\" \"a\"",
    ),
    ("VLOOKUP({},$C$5:$E$9,1)", "\"plugh\" TRUE", "\"o\" #N/A"),
    (
        "VLOOKUP({},$B$5:$E$9,3)",
        "-1 0.5 2 3 4.5 Z1",
        "#N/A Z1 TRUE #VALUE! #N/A Z1",
    ),
    ("VLOOKUP({},$C$5:$E$9,2)", "\"plugh\" TRUE", "#VALUE! #N/A"),
    (
        "VLOOKUP({},$B$5:$E$9,4)",
        "-1 0.5 2 3 4.5 Z1",
        "#N/A #DIV/0! #NULL! #NUM! #REF! #DIV/0!",
    ),
    ("VLOOKUP({},$C$5:$E$9,3)", "\"plugh\" TRUE", "#NUM! #N/A"),
];

/// A workbook of the worksheets `sheets`, each a name and its cells, and the defined names
/// `names` of the whole workbook, each a name and its formula.
fn workbook(sheets: Vec<(&str, Vec<Cell>)>, names: &[(&str, &str)]) -> Xlsx {
    let mut xlsx = Xlsx::new(SpreadsheetKind::Workbook).unwrap();
    let main = xlsx.workbook_part().clone();
    let mut list = Vec::new();
    for (index, (sheet_name, cells)) in (1_u32..).zip(sheets) {
        let part = PartName::new(&format!("/xl/worksheets/sheet{index}.xml")).unwrap();
        let mut rows: BTreeMap<u32, Vec<Cell>> = BTreeMap::new();
        for held in cells {
            let number = held
                .r
                .as_deref()
                .and_then(cell)
                .map_or(1, |place| place.row);
            rows.entry(number).or_default().push(held);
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
    let mut root = xlsx.workbook().unwrap();
    root.sheets.sheet_information = list;
    if !names.is_empty() {
        let mut defined = DefinedNames::default();
        defined.defined_name = names
            .iter()
            .map(|(name, formula)| {
                let mut element = DefinedName::default();
                element.name = Some((*name).into());
                element.value = (*formula).into();
                element
            })
            .collect();
        root.defined_names = Some(Box::new(defined));
    }
    xlsx.set_workbook(&root).unwrap();
    xlsx
}

/// A workbook of one worksheet, `Sheet1`, holding `cells`.
fn one_sheet(cells: Vec<Cell>) -> Xlsx {
    workbook(vec![("Sheet1", cells)], &[])
}

/// The cell at `place` storing `value`, of type `kind` when given.
fn stored(place: &str, kind: Option<CellTypeMember>, value: &str) -> Cell {
    let mut held = Cell::default();
    held.r = Some(place.into());
    held.t = kind.map(CellType::Member);
    let mut written = CellValue::default();
    written.value = value.into();
    held.value = Some(Box::new(written));
    held
}

/// The number cell at `place` storing `value`.
fn number(place: &str, value: &str) -> Cell {
    stored(place, None, value)
}

/// The text cell at `place` storing `value`.
fn text(place: &str, value: &str) -> Cell {
    stored(place, Some(CellTypeMember::Str), value)
}

/// The logical cell at `place` storing `value`.
fn logical(place: &str, value: bool) -> Cell {
    stored(
        place,
        Some(CellTypeMember::B),
        if value { "1" } else { "0" },
    )
}

/// The error cell at `place` storing `value`.
fn error(place: &str, value: &str) -> Cell {
    stored(place, Some(CellTypeMember::E), value)
}

/// The cell at `place` holding the formula `formula_text`, of type `kind` over `range` when given.
fn formula(
    place: &str,
    formula_text: &str,
    kind: Option<FormulaTypeMember>,
    range: Option<&str>,
) -> Cell {
    let mut held = stored(place, None, "0");
    let mut written = FormulaF::default();
    written.t = kind.map(FormulaType::Member);
    written.r#ref = range.map(Box::from);
    written.value = formula_text.into();
    held.formula_f = Some(Box::new(written));
    held
}

/// The cell at `place` holding its own formula `formula_text`.
fn own(place: &str, formula_text: &str) -> Cell {
    formula(place, formula_text, None, None)
}

fn at(place: &str) -> CellReference {
    cell(place).unwrap()
}

/// `formula_text` worked out at `place` of the first sheet of `book`.
fn worked(formula_text: &str, place: &str, book: &Book<'_>) -> Result<Value, Why> {
    evaluate(formula_text, 0, at(place), book, &Given::new())
}

fn numeric(value: f64) -> Value {
    Value::Number(value)
}

fn written(value: &str) -> Value {
    Value::Text(value.to_owned())
}

fn failed(error: ErrorValue) -> Value {
    Value::Error(error)
}

/// A1:B3 holding ("apple", 3), ("pear", 5), ("plum", 7).
fn fruit() -> Vec<Cell> {
    vec![
        text("A1", "apple"),
        number("B1", "3"),
        text("A2", "pear"),
        number("B2", "5"),
        text("A3", "plum"),
        number("B3", "7"),
    ]
}

/// The data of section 18.17.7.343's example, in A1:C10.
fn densities() -> Vec<Cell> {
    let rows = [
        ["0.457", "3.55", "500"],
        ["0.525", "3.25", "400"],
        ["0.616", "2.93", "300"],
        ["0.675", "2.75", "250"],
        ["0.746", "2.57", "200"],
        ["0.835", "2.38", "150"],
        ["0.946", "2.17", "100"],
        ["1.09", "1.95", "50"],
        ["1.29", "1.71", "0"],
    ];
    let mut cells = vec![
        text("A1", "Density"),
        text("B1", "Bearings"),
        text("C1", "Bolts"),
    ];
    for (row, values) in (2_u32..).zip(rows) {
        for (column, value) in ["A", "B", "C"].into_iter().zip(values) {
            cells.push(number(&format!("{column}{row}"), value));
        }
    }
    cells
}

/// The data of section 18.17.7.166's example, in A1:C7.
fn fruit_prices() -> Vec<Cell> {
    let rows = [
        ("Apples", "0.69", "40"),
        ("Bananas", "0.34", "38"),
        ("Lemons", "0.55", "15"),
        ("Oranges", "0.25", "25"),
        ("Pears", "0.59", "40"),
        ("Almonds", "2.8", "10"),
    ];
    let mut cells = vec![
        text("A1", "Fruit"),
        text("B1", "Price"),
        text("C1", "Count"),
    ];
    for (row, (name, price, count)) in (2_u32..).zip(rows) {
        cells.push(text(&format!("A{row}"), name));
        cells.push(number(&format!("B{row}"), price));
        cells.push(number(&format!("C{row}"), count));
    }
    cells
}

#[test]
fn a_price_is_found_by_its_name_in_another_case_and_by_a_pattern() {
    let xlsx = one_sheet(fruit());
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(
        worked("VLOOKUP(\"PEAR\",A1:B3,2,FALSE)", "D1", &book),
        Ok(numeric(5.0))
    );
    assert_eq!(
        worked("INDEX(B1:B3,MATCH(\"pl*\",A1:A3,0))", "D1", &book),
        Ok(numeric(7.0))
    );
}

#[test]
fn an_exact_lookup_finds_text_in_any_case_and_a_number_and_gives_n_a_for_none() {
    let mut cells = fruit();
    cells.push(number("A4", "12"));
    cells.push(text("B4", "twelve"));
    let xlsx = one_sheet(cells);
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "D1", &book);
    assert_eq!(found("VLOOKUP(\"Apple\",A1:B4,2,FALSE)"), Ok(numeric(3.0)));
    assert_eq!(found("VLOOKUP(12,A1:B4,2,FALSE)"), Ok(written("twelve")));
    assert_eq!(
        found("VLOOKUP(\"plum\",A1:B4,1,FALSE)"),
        Ok(written("plum"))
    );
    assert_eq!(
        found("VLOOKUP(\"fig\",A1:B4,2,FALSE)"),
        Ok(failed(ErrorValue::NotAvailable))
    );
    assert_eq!(
        found("VLOOKUP(\"12\",A1:B4,2,FALSE)"),
        Ok(failed(ErrorValue::NotAvailable))
    );
}

#[test]
fn wildcards_find_the_first_row_that_matches_and_a_tilde_finds_the_character() {
    let mut cells = fruit();
    cells.push(text("A4", "*"));
    cells.push(number("B4", "9"));
    cells.push(text("A5", "pl?"));
    cells.push(number("B5", "11"));
    let xlsx = one_sheet(cells);
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "D1", &book);
    assert_eq!(found("VLOOKUP(\"pl*\",A1:B5,2,FALSE)"), Ok(numeric(7.0)));
    assert_eq!(found("VLOOKUP(\"p?ar\",A1:B5,2,FALSE)"), Ok(numeric(5.0)));
    assert_eq!(found("VLOOKUP(\"*\",A1:B5,2,FALSE)"), Ok(numeric(3.0)));
    assert_eq!(found("VLOOKUP(\"~*\",A1:B5,2,FALSE)"), Ok(numeric(9.0)));
    assert_eq!(found("VLOOKUP(\"pl~?\",A1:B5,2,FALSE)"), Ok(numeric(11.0)));
    assert_eq!(found("MATCH(\"?e*\",A1:A5,0)"), Ok(numeric(2.0)));
    // An approximate match takes no wildcards: "p*" is a text between "apple" and "pear".
    assert_eq!(found("VLOOKUP(\"p*\",A1:B3,2)"), Ok(numeric(3.0)));
}

#[test]
fn an_approximate_lookup_gives_the_section_s_examples_and_n_a_below_the_first_value() {
    let xlsx = one_sheet(densities());
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "E1", &book);
    assert_eq!(found("VLOOKUP(1,A2:C10,2)"), Ok(numeric(2.17)));
    assert_eq!(found("VLOOKUP(1,A2:C10,3,TRUE)"), Ok(numeric(100.0)));
    assert_eq!(found("VLOOKUP(2,A2:C10,2,TRUE)"), Ok(numeric(1.71)));
    assert_eq!(found("VLOOKUP(0.525,A2:C10,3)"), Ok(numeric(400.0)));
    assert_eq!(
        found("VLOOKUP(0.1,A2:C10,2)"),
        Ok(failed(ErrorValue::NotAvailable))
    );
    // A flag written empty is FALSE, an exact match; one omitted is TRUE.
    assert_eq!(
        found("VLOOKUP(1,A2:C10,2,)"),
        Ok(failed(ErrorValue::NotAvailable))
    );
    assert_eq!(found("VLOOKUP(0.616,A2:C10,3,)"), Ok(numeric(300.0)));
}

#[test]
fn a_column_index_below_one_is_value_and_past_the_table_is_ref() {
    let xlsx = one_sheet(densities());
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "E1", &book);
    assert_eq!(found("VLOOKUP(1,A2:C10,0)"), Ok(failed(ErrorValue::Value)));
    assert_eq!(
        found("VLOOKUP(1,A2:C10,0.9)"),
        Ok(failed(ErrorValue::Value))
    );
    assert_eq!(found("VLOOKUP(1,A2:C10,-1)"), Ok(failed(ErrorValue::Value)));
    assert_eq!(
        found("VLOOKUP(1,A2:C10,4)"),
        Ok(failed(ErrorValue::Reference))
    );
    assert_eq!(found("VLOOKUP(1,A2:C10,3.9)"), Ok(numeric(100.0)));
    assert_eq!(found("HLOOKUP(1,A2:C10,0)"), Ok(failed(ErrorValue::Value)));
    assert_eq!(
        found("HLOOKUP(1,A2:C10,10)"),
        Ok(failed(ErrorValue::Reference))
    );
}

#[test]
fn hlookup_searches_the_top_row_as_the_section_s_examples_show() {
    let xlsx = one_sheet(vec![
        text("A1", "Axles"),
        text("B1", "Bearings"),
        text("C1", "Bolts"),
        number("A2", "4"),
        number("B2", "6"),
        number("C2", "9"),
        number("A3", "5"),
        number("B3", "7"),
        number("C3", "10"),
        number("A4", "6"),
        number("B4", "8"),
        number("C4", "11"),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "E1", &book);
    assert_eq!(found("HLOOKUP(\"Axles\",A1:C4,2,TRUE)"), Ok(numeric(4.0)));
    assert_eq!(
        found("HLOOKUP(\"Bearings\",A1:C4,3,FALSE)"),
        Ok(numeric(7.0))
    );
    assert_eq!(found("HLOOKUP(\"B\",A1:C4,3,TRUE)"), Ok(numeric(5.0)));
    assert_eq!(found("HLOOKUP(\"Bolts\",A1:C4,4)"), Ok(numeric(11.0)));
    // A flag written empty is FALSE, an exact match.
    assert_eq!(found("HLOOKUP(\"Bolts\",A1:C4,4,)"), Ok(numeric(11.0)));
    assert_eq!(
        found("HLOOKUP(\"B\",A1:C4,3,)"),
        Ok(failed(ErrorValue::NotAvailable))
    );
    assert_eq!(
        found("HLOOKUP(3,{1,2,3;\"a\",\"b\",\"c\";\"d\",\"e\",\"f\"},2,TRUE)"),
        Ok(written("c"))
    );
    assert_eq!(
        found("HLOOKUP(\"Nuts\",A1:C4,2,FALSE)"),
        Ok(failed(ErrorValue::NotAvailable))
    );
    assert_eq!(
        found("HLOOKUP(\"A\",A1:C4,2)"),
        Ok(failed(ErrorValue::NotAvailable))
    );
}

#[test]
fn match_finds_a_place_by_each_match_type_of_the_section_s_table() {
    let xlsx = one_sheet(Vec::new());
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "A1", &book);
    assert_eq!(found("MATCH(39,{25,38,40,41},1)"), Ok(numeric(2.0)));
    assert_eq!(found("MATCH(41,{25,38,40,41},0)"), Ok(numeric(4.0)));
    assert_eq!(found("MATCH(39,{25,38,40,41})"), Ok(numeric(2.0)));
    // A match type written empty is 0.
    assert_eq!(
        found("MATCH(39,{25,38,40,41},)"),
        Ok(failed(ErrorValue::NotAvailable))
    );
    assert_eq!(found("MATCH(40,{25,38,40,41},)"), Ok(numeric(3.0)));
    assert_eq!(found("MATCH(39,{41;40;38;25},-1)"), Ok(numeric(2.0)));
    assert_eq!(found("MATCH(40,{41;40;38;25},-1)"), Ok(numeric(2.0)));
    assert_eq!(
        found("MATCH(\"B\",{\"a\",\"b\",\"c\"},0)"),
        Ok(numeric(2.0))
    );
    assert_eq!(
        found("MATCH(39,{25,38,40,41},0.5)"),
        Ok(failed(ErrorValue::NotAvailable))
    );
    assert_eq!(
        found("MATCH(24,{25,38,40,41},1)"),
        Ok(failed(ErrorValue::NotAvailable))
    );
    assert_eq!(
        found("MATCH(42,{41;40;38;25},-1)"),
        Ok(failed(ErrorValue::NotAvailable))
    );
    assert_eq!(
        found("MATCH(39,{25,38,40,41},2)"),
        Ok(failed(ErrorValue::Number))
    );
    assert_eq!(
        found("MATCH(39,{25,38,40,41},-1.5)"),
        Ok(failed(ErrorValue::Number))
    );
    assert_eq!(
        found("MATCH(1,{1,2;3,4},0)"),
        Ok(failed(ErrorValue::NotAvailable))
    );
}

#[test]
fn index_gives_the_section_s_examples_in_both_forms() {
    let xlsx = one_sheet(fruit_prices());
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "E1", &book);
    let fruits = "{\"Apples\",\"Lemons\";\"Bananas\",\"Pears\"}";
    assert_eq!(found(&format!("INDEX({fruits},2,2)")), Ok(written("Pears")));
    assert_eq!(
        found(&format!("INDEX({fruits},2,1)")),
        Ok(written("Bananas"))
    );
    assert_eq!(
        found("INDEX({\"Apples\",\"Lemons\"},,2)"),
        Ok(written("Lemons"))
    );
    assert_eq!(
        found("INDEX({\"Apples\";\"Bananas\"},1)"),
        Ok(written("Apples"))
    );
    assert_eq!(found("INDEX(A2:C7,2,3)"), Ok(numeric(38.0)));
    assert_eq!(found("INDEX((A2:C4,A6:C7),2,2,2)"), Ok(numeric(2.8)));
    assert_eq!(found("INDEX((A2:C4,A6:C7),2,2,1)"), Ok(numeric(0.34)));
}

#[test]
fn index_with_a_zero_or_an_omitted_number_takes_a_whole_row_or_column() {
    let xlsx = one_sheet(fruit_prices());
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "E1", &book);
    // Row 0: the whole second column, B2:B7, a reference.
    assert_eq!(found("INDEX(INDEX(A2:C7,0,2),3)"), Ok(numeric(0.55)));
    assert_eq!(found("ROW(INDEX(A2:C7,0,2))"), Ok(numeric(2.0)));
    assert_eq!(
        found("INDEX(INDEX(A2:C7,0,2),7)"),
        Ok(failed(ErrorValue::Reference))
    );
    // Column 0, or omitted: the whole third row, A4:C4.
    assert_eq!(found("INDEX(INDEX(A2:C7,3,0),1,3)"), Ok(numeric(15.0)));
    assert_eq!(found("INDEX(INDEX(A2:C7,3),1,3)"), Ok(numeric(15.0)));
    assert_eq!(
        found("INDEX(INDEX(A2:C7,3),1,4)"),
        Ok(failed(ErrorValue::Reference))
    );
    assert_eq!(found("ROW(INDEX((A2:C4,A6:C7),,,2))"), Ok(numeric(6.0)));
    assert_eq!(found("INDEX(INDEX({1,2;3,4},2),1,2)"), Ok(numeric(4.0)));
    assert_eq!(found("INDEX(INDEX({1,2;3,4},0,2),2)"), Ok(numeric(4.0)));
    assert_eq!(found("INDEX(INDEX({1,2;3,4},0,0),2,1)"), Ok(numeric(3.0)));
}

#[test]
fn a_lone_number_on_one_row_is_the_column_and_on_one_column_the_row() {
    let xlsx = one_sheet(fruit_prices());
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "E1", &book);
    assert_eq!(found("INDEX({\"a\",\"b\"},2)"), Ok(written("b")));
    assert_eq!(found("INDEX({\"a\",\"b\"},0)"), Ok(written("a")));
    assert_eq!(found("INDEX({\"a\";\"b\"},2)"), Ok(written("b")));
    assert_eq!(found("INDEX({5},1)"), Ok(numeric(5.0)));
    assert_eq!(found("INDEX(A2:C2,2)"), Ok(numeric(0.69)));
    assert_eq!(found("INDEX(A2:C2,3)"), Ok(numeric(40.0)));
    assert_eq!(found("INDEX(B2:B7,2)"), Ok(numeric(0.34)));
    assert_eq!(found("INDEX((A3:C3,A5:C5),2)"), Ok(numeric(0.34)));
    assert_eq!(found("INDEX(A2:C2,4)"), Ok(failed(ErrorValue::Reference)));
    // Row 1 of a one-row array is still a row when the column is written.
    assert_eq!(found("INDEX(A2:C2,1,3)"), Ok(numeric(40.0)));
    // A table of more than one row reads the lone number as the row.
    assert_eq!(
        found("INDEX((A2:C2,A4:C5),2)"),
        Ok(failed(ErrorValue::Reference))
    );
}

#[test]
fn index_outside_the_bounds_is_ref() {
    let xlsx = one_sheet(fruit_prices());
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "E1", &book);
    for outside in [
        "INDEX(A2:C7,7,1)",
        "INDEX(A2:C7,1,4)",
        "INDEX(A2:C7,-1,1)",
        "INDEX((A2:C4,A6:C7),1,1,3)",
        "INDEX((A2:C4,A6:C7),1,1,0)",
        "INDEX({1,2},1,3)",
        "INDEX({1,2},1,1,2)",
        "INDEX((A2:C4,A6:C7),1,1,)",
        "INDEX({\"a\";\"b\"},1,2)",
        "INDEX({\"a\",\"b\"},2,)",
    ] {
        assert_eq!(
            found(outside),
            Ok(failed(ErrorValue::Reference)),
            "{outside}"
        );
    }
    assert_eq!(found("INDEX(#N/A,1)"), Ok(failed(ErrorValue::NotAvailable)));
    assert_eq!(
        found("INDEX(A2:C7,1/0)"),
        Ok(failed(ErrorValue::DivideByZero))
    );
}

#[test]
fn index_keeps_the_section_s_ref_for_a_negative_index_and_row_for_one_index_into_a_table() {
    // A1:E5 hold ten times the row plus the column: A1 is 11, C2 is 23.
    let mut cells = Vec::new();
    for row in 1_u32..=5 {
        for (column, letter) in (1_u32..).zip(["A", "B", "C", "D", "E"]) {
            cells.push(number(
                &format!("{letter}{row}"),
                &(row * 10 + column).to_string(),
            ));
        }
    }
    let xlsx = one_sheet(cells);
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str, place: &str| worked(formula_text, place, &book);
    for negative in [
        "INDEX(A1:E5,-1,-1)",
        "INDEX(A1:E5,-1,1)",
        "INDEX(A1:E5,1,-1)",
    ] {
        assert_eq!(
            found(negative, "G1"),
            Ok(failed(ErrorValue::Reference)),
            "{negative}"
        );
    }
    // One index into A1:C2 is its row 2 whole, A2:C2, read by implicit intersection.
    assert_eq!(found("INDEX(A1:C2,2)", "E7"), Ok(failed(ErrorValue::Value)));
    assert_eq!(found("INDEX(A1:C2,2)", "B7"), Ok(numeric(22.0)));
    assert_eq!(
        found("SUM(INDEX(A1:C2,2))", "E7"),
        Ok(numeric(21.0 + 22.0 + 23.0))
    );
}

#[test]
fn a_range_ending_in_index_is_a_reference_of_three_rows() {
    let xlsx = one_sheet(vec![
        number("A1", "10"),
        number("A2", "20"),
        number("A3", "30"),
        number("A4", "40"),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "C1", &book);
    assert_eq!(found("INDEX(A1:INDEX(A:A,3),3)"), Ok(numeric(30.0)));
    assert_eq!(found("ROW(INDEX(A1:INDEX(A:A,3),3,1))"), Ok(numeric(3.0)));
    assert_eq!(
        found("INDEX(A1:INDEX(A:A,3),4)"),
        Ok(failed(ErrorValue::Reference))
    );
}

#[test]
fn offset_moves_and_sizes_a_reference_as_the_section_s_examples_show() {
    let xlsx = one_sheet(vec![
        number("B1", "1"),
        number("B2", "2"),
        number("B3", "3"),
        number("F5", "55"),
        number("E4", "44"),
        number("C2", "32"),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "H1", &book);
    assert_eq!(found("OFFSET(C3,2,3,1,1)"), Ok(numeric(55.0)));
    // OFFSET(C3:E5,-1,0,3,3) is C2:E4.
    assert_eq!(found("ROW(OFFSET(C3:E5,-1,0,3,3))"), Ok(numeric(2.0)));
    assert_eq!(
        found("INDEX(OFFSET(C3:E5,-1,0,3,3),1,1)"),
        Ok(numeric(32.0))
    );
    assert_eq!(
        found("INDEX(OFFSET(C3:E5,-1,0,3,3),3,3)"),
        Ok(numeric(44.0))
    );
    assert_eq!(
        found("INDEX(OFFSET(C3:E5,-1,0,3,3),4,1)"),
        Ok(failed(ErrorValue::Reference))
    );
    assert_eq!(found("OFFSET(B1,1,0)"), Ok(numeric(2.0)));
    assert_eq!(found("INDEX(OFFSET(B1,1,0,2),2)"), Ok(numeric(3.0)));
    // Rows written empty are 0, no move; a width written empty is the reference's own: B2:B3.
    assert_eq!(found("ROW(OFFSET(B3,,1))"), Ok(numeric(3.0)));
    assert_eq!(found("INDEX(OFFSET(B1,1,0,2,),2)"), Ok(numeric(3.0)));
    assert_eq!(found("OFFSET(B1,1.9,0.5)"), Ok(numeric(2.0)));
    // A negative height counts up from the moved cell: B1:B3.
    assert_eq!(found("ROW(OFFSET(B3,0,0,-3))"), Ok(numeric(1.0)));
    assert_eq!(found("INDEX(OFFSET(B3,0,0,-3),2)"), Ok(numeric(2.0)));
}

#[test]
fn offset_reads_a_height_or_a_width_written_empty_as_the_reference_s_own() {
    let xlsx = one_sheet(vec![
        number("A1", "1"),
        number("B1", "2"),
        number("A2", "3"),
        number("B2", "4"),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "D1", &book);
    // A height of 1 and the width of A1:B2: A1:B1.
    assert_eq!(found("SUM(OFFSET(A1:B2,0,0,1,))"), Ok(numeric(1.0 + 2.0)));
    assert_eq!(
        found("SUM(OFFSET(A1:B2,0,0,,))"),
        Ok(numeric(1.0 + 2.0 + 3.0 + 4.0))
    );
}

#[test]
fn offset_off_the_sheet_is_ref_and_of_no_single_area_is_value() {
    let xlsx = one_sheet(vec![number("B1", "1")]);
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "H1", &book);
    assert_eq!(found("OFFSET(B1,-1,0)"), Ok(failed(ErrorValue::Reference)));
    assert_eq!(found("OFFSET(B1,0,-2)"), Ok(failed(ErrorValue::Reference)));
    assert_eq!(
        found("OFFSET(B1,1048576,0)"),
        Ok(failed(ErrorValue::Reference))
    );
    assert_eq!(
        found("OFFSET(XFD1,0,0,1,2)"),
        Ok(failed(ErrorValue::Reference))
    );
    assert_eq!(found("OFFSET(B1,0,0,0)"), Ok(failed(ErrorValue::Reference)));
    assert_eq!(
        found("OFFSET(B1,0,0,1,0)"),
        Ok(failed(ErrorValue::Reference))
    );
    assert_eq!(
        found("OFFSET(B1,0,0,-2)"),
        Ok(failed(ErrorValue::Reference))
    );
    assert_eq!(found("OFFSET((A1,B1),1,1)"), Ok(failed(ErrorValue::Value)));
    assert_eq!(found("OFFSET({1,2},1,1)"), Ok(failed(ErrorValue::Value)));
    assert_eq!(found("OFFSET(5,1,1)"), Ok(failed(ErrorValue::Value)));
    assert_eq!(
        found("OFFSET(#N/A,1,1)"),
        Ok(failed(ErrorValue::NotAvailable))
    );
    assert_eq!(found("OFFSET(B1,\"x\",1)"), Ok(failed(ErrorValue::Value)));
}

#[test]
fn indirect_reads_the_section_s_example() {
    let xlsx = workbook(
        vec![(
            "Sheet1",
            vec![
                text("A1", "Data"),
                text("B1", "Data"),
                text("A2", "B2"),
                number("B2", "1.333"),
                text("A3", "B3"),
                number("B3", "45"),
                text("A4", "George"),
                number("B4", "10"),
                number("A5", "5"),
                number("B5", "62"),
            ],
        )],
        &[("George", "Sheet1!$B$4")],
    );
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str, place: &str| worked(formula_text, place, &book);
    assert_eq!(found("INDIRECT($A$2)", "D1"), Ok(numeric(1.333)));
    assert_eq!(found("INDIRECT($A$3)", "D1"), Ok(numeric(45.0)));
    assert_eq!(found("INDIRECT($A$4)", "D1"), Ok(numeric(10.0)));
    assert_eq!(found("INDIRECT(\"B\"&$A$5)", "D1"), Ok(numeric(62.0)));
    // "uses the cell in the previous row and current column": from B4, B3.
    assert_eq!(found("INDIRECT(\"R[-1]C\",FALSE)", "B4"), Ok(numeric(45.0)));
}

#[test]
fn indirect_reads_either_style_a_name_and_gives_ref_for_no_reference() {
    let xlsx = workbook(
        vec![
            ("Sheet1", vec![number("B2", "22"), number("C3", "33")]),
            ("Sheet2", vec![number("A1", "7")]),
        ],
        &[
            ("Rate", "Sheet1!$C$3"),
            ("Five", "5"),
            ("Moved", "OFFSET(A1,1,1)"),
        ],
    );
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "E5", &book);
    assert_eq!(found("INDIRECT(\"B2\")"), Ok(numeric(22.0)));
    assert_eq!(found("INDIRECT(\"$B$2\",TRUE)"), Ok(numeric(22.0)));
    // A flag written empty is FALSE, the R1C1 style.
    assert_eq!(found("INDIRECT(\"R2C2\",)"), Ok(numeric(22.0)));
    assert_eq!(
        found("INDIRECT(\"B2\",)"),
        Ok(failed(ErrorValue::Reference))
    );
    assert_eq!(found("INDIRECT(\"Sheet2!A1\")"), Ok(numeric(7.0)));
    assert_eq!(found("INDIRECT(\"R2C2\",FALSE)"), Ok(numeric(22.0)));
    assert_eq!(found("INDIRECT(\"R[-2]C[-2]\",FALSE)"), Ok(numeric(33.0)));
    assert_eq!(found("INDIRECT(\"Sheet2!R1C1\",FALSE)"), Ok(numeric(7.0)));
    assert_eq!(found("INDIRECT(\"rate\")"), Ok(numeric(33.0)));
    assert_eq!(found("INDIRECT(\"Rate\",FALSE)"), Ok(numeric(33.0)));
    assert_eq!(found("ROW(INDIRECT(\"B2:B9\"))"), Ok(numeric(2.0)));
    for no_reference in [
        "INDIRECT(\"R2C2\")",
        "INDIRECT(\"B2\",FALSE)",
        "INDIRECT(\"1+2\")",
        "INDIRECT(\"Nope!A1\")",
        "INDIRECT(\"\")",
        "INDIRECT(\"Five\")",
        "INDIRECT(\"Moved\")",
        "INDIRECT(\"Unknown\")",
        "INDIRECT(\"R[-9]C\",FALSE)",
    ] {
        assert_eq!(
            found(no_reference),
            Ok(failed(ErrorValue::Reference)),
            "{no_reference}"
        );
    }
    assert_eq!(found("INDIRECT(1/0)"), Ok(failed(ErrorValue::DivideByZero)));
}

/// `xlsx` with the table `Table1` over `range` on its first sheet, its columns named `columns` as
/// the table part writes them.
fn with_table(mut xlsx: Xlsx, range: &str, columns: &[&str]) -> Xlsx {
    let mut held = Table::default();
    held.display_name = Some("Table1".into());
    held.name = Some("Table1".into());
    held.r#ref = Some(range.into());
    held.columns.table_column = columns
        .iter()
        .map(|column_name| {
            let mut column = TableColumn::default();
            column.name = Some((*column_name).into());
            column
        })
        .collect();
    let part = PartName::new("/xl/tables/table1.xml").unwrap();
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
            Some(&PartName::new("/xl/worksheets/sheet1.xml").unwrap()),
            &part,
            table_definition::RELATIONSHIP_TYPE.transitional,
        )
        .unwrap();
    xlsx
}

#[test]
fn indirect_reads_a_structured_reference_to_a_table() {
    let xlsx = with_table(
        workbook(
            vec![(
                "Sheet1",
                vec![
                    text("A1", "Name"),
                    text("B1", "Amount"),
                    text("A2", "pear"),
                    number("B2", "5"),
                    text("A3", "plum"),
                    number("B3", "7"),
                    text("A4", "pear"),
                    number("B4", "11"),
                    text("D1", "Amount"),
                ],
            )],
            &[],
        ),
        "A1:B4",
        &["Name", "Amount"],
    );
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str, place: &str| worked(formula_text, place, &book);
    assert_eq!(
        found("SUM(INDIRECT(\"Table1[Amount]\"))", "F1"),
        Ok(numeric(23.0))
    );
    assert_eq!(
        found("SUM(INDIRECT(\"Table1[\"&D1&\"]\"))", "F1"),
        Ok(numeric(23.0))
    );
    assert_eq!(
        found("INDIRECT(\"Table1[[#Headers],[Amount]]\")", "F1"),
        Ok(written("Amount"))
    );
    assert_eq!(
        found("INDIRECT(\"Table1[@Amount]\")", "F3"),
        Ok(numeric(7.0))
    );
    assert_eq!(
        found(
            "SUMIFS(INDIRECT(\"Table1[\"&D1&\"]\"),INDIRECT(\"Table1[Name]\"),\"pear\")",
            "F1"
        ),
        Ok(numeric(16.0))
    );
    for no_reference in [
        "INDIRECT(\"Nope[Amount]\")",
        "INDIRECT(\"Table1[Nope]\")",
        "INDIRECT(\"Table1[Amount]\",FALSE)",
    ] {
        assert_eq!(
            found(no_reference, "F1"),
            Ok(failed(ErrorValue::Reference)),
            "{no_reference}"
        );
    }
    assert_eq!(
        found("IFERROR(SUM(INDIRECT(\"Table1[Amount]\")),0)", "F1"),
        Ok(numeric(23.0))
    );
}

#[test]
fn a_column_written_with_an_escape_is_found_by_the_character_in_a_formula() {
    let xlsx = with_table(
        workbook(
            vec![(
                "Sheet1",
                vec![
                    text("A1", "Unit\n cost"),
                    text("B1", "A\tB"),
                    number("A2", "2"),
                    number("B2", "10"),
                    number("A3", "3"),
                    number("B3", "20"),
                ],
            )],
            &[],
        ),
        "A1:B3",
        &["Unit_x000a_ cost", "A_x0009_B"],
    );
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(
        worked("SUBTOTAL(109,Table1[Unit\n cost])", "D1", &book),
        Ok(numeric(5.0))
    );
    assert_eq!(worked("SUM(Table1[A\tB])", "D1", &book), Ok(numeric(30.0)));
    assert_eq!(
        worked("SUM(Table1[Unit_x000a_ cost])", "D1", &book),
        Ok(failed(ErrorValue::Reference))
    );
}

#[test]
fn indirect_of_another_workbook_leaves_the_formula() {
    let xlsx = workbook(
        vec![("Sheet1", vec![number("A1", "1")])],
        &[("Linked", "[1]Sheet1!$A$1")],
    );
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "C1", &book);
    assert_eq!(
        found("INDIRECT(\"[1]Sheet1!A1\")"),
        Err(Why::ExternalWorkbook)
    );
    assert_eq!(
        found("INDIRECT(\"'C:\\[Source.xlsx]Sheet1'!A1\")"),
        Err(Why::ExternalWorkbook)
    );
    assert_eq!(
        found("INDIRECT(\"[1]Sheet1!R1C1\",FALSE)"),
        Err(Why::ExternalWorkbook)
    );
    assert_eq!(found("INDIRECT(\"Linked\")"), Err(Why::ExternalWorkbook));
}

#[test]
fn row_gives_the_formula_s_row_a_cell_s_and_the_first_of_several_outside_an_array_formula() {
    let xlsx = one_sheet(Vec::new());
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str, place: &str| worked(formula_text, place, &book);
    assert_eq!(found("ROW()", "C16"), Ok(numeric(16.0)));
    assert_eq!(found("ROW(C5)", "A1"), Ok(numeric(5.0)));
    assert_eq!(found("ROW(E17:G17)", "A1"), Ok(numeric(17.0)));
    assert_eq!(found("ROW(C5:C7)", "A1"), Ok(numeric(5.0)));
    assert_eq!(found("ROW(A:A)", "B9"), Ok(numeric(1.0)));
    assert_eq!(
        found("ROW((A1,B2))", "C1"),
        Ok(failed(ErrorValue::Reference))
    );
    assert_eq!(found("ROW({1,2})", "C1"), Ok(failed(ErrorValue::Value)));
    assert_eq!(found("ROW(#NULL!)", "C1"), Ok(failed(ErrorValue::Null)));
}

#[test]
fn row_of_several_rows_in_an_array_formula_is_a_vertical_array_of_the_rows() {
    let xlsx = one_sheet(vec![
        formula(
            "E5",
            "ROW(C5:C7)",
            Some(FormulaTypeMember::Array),
            Some("E5:E7"),
        ),
        number("E6", "0"),
        number("E7", "0"),
        formula(
            "F16",
            "ROW(E16:G17)",
            Some(FormulaTypeMember::Array),
            Some("F16:F17"),
        ),
        number("F17", "0"),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let mut work = Calculation::new(&book, &Given::new());
    assert_eq!(work.value(0, at("E5")), Ok(numeric(5.0)));
    assert_eq!(work.value(0, at("E6")), Ok(numeric(6.0)));
    assert_eq!(work.value(0, at("E7")), Ok(numeric(7.0)));
    assert_eq!(work.value(0, at("F16")), Ok(numeric(16.0)));
    assert_eq!(work.value(0, at("F17")), Ok(numeric(17.0)));
    assert_eq!(work.left(), []);
}

#[test]
fn hyperlink_shows_the_friendly_name_or_else_the_location() {
    let xlsx = one_sheet(vec![number("H10", "42")]);
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "A1", &book);
    assert_eq!(
        found(
            "HYPERLINK(\"http://example.openxmlformats.org/report/budget report.xls\",\"Click for report\")"
        ),
        Ok(written("Click for report"))
    );
    assert_eq!(
        found("HYPERLINK(\"D:\\FINANCE\\1stqtr.xls\",H10)"),
        Ok(numeric(42.0))
    );
    assert_eq!(
        found("HYPERLINK(\"http://example.org\")"),
        Ok(written("http://example.org"))
    );
    assert_eq!(
        found("HYPERLINK(\"http://example.org\",)"),
        Ok(numeric(0.0))
    );
    assert_eq!(
        found("HYPERLINK(\"http://example.org\",1/0)"),
        Ok(failed(ErrorValue::DivideByZero))
    );
    assert_eq!(
        found("HYPERLINK(#N/A,\"name\")"),
        Ok(failed(ErrorValue::NotAvailable))
    );
}

#[test]
fn lookup_gives_the_section_s_examples_in_its_vector_and_array_forms() {
    let xlsx = one_sheet(vec![
        text("A1", "Frequency"),
        text("B1", "Color"),
        number("A2", "4.14"),
        text("B2", "red"),
        number("A3", "4.19"),
        text("B3", "orange"),
        number("A4", "5.17"),
        text("B4", "yellow"),
        number("A5", "5.77"),
        text("B5", "green"),
        number("A6", "6.39"),
        text("B6", "blue"),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "D1", &book);
    assert_eq!(found("LOOKUP(4.19,A2:A6,B2:B6)"), Ok(written("orange")));
    assert_eq!(found("LOOKUP(5,A2:A6,B2:B6)"), Ok(written("orange")));
    assert_eq!(found("LOOKUP(7.66,A2:A6,B2:B6)"), Ok(written("blue")));
    assert_eq!(
        found("LOOKUP(\"C\",{\"a\",\"b\",\"c\",\"d\";1,2,3,4})"),
        Ok(numeric(3.0))
    );
    assert_eq!(
        found("LOOKUP(\"bump\",{\"a\",1;\"b\",2;\"c\",3})"),
        Ok(numeric(2.0))
    );
    assert_eq!(
        found("LOOKUP(1,A2:A6,B2:B6)"),
        Ok(failed(ErrorValue::NotAvailable))
    );
    // The array form over cells returns from the last column.
    assert_eq!(found("LOOKUP(5.5,A2:B6)"), Ok(written("yellow")));
    // A result vector is read from its first cell, past its last too for cells.
    assert_eq!(found("LOOKUP(6.39,A2:A6,B2)"), Ok(written("blue")));
    assert_eq!(found("LOOKUP(6.39,A2:A6,B2:B3)"), Ok(written("blue")));
    assert_eq!(
        found("LOOKUP(6.39,A2:A6,{1;2})"),
        Ok(failed(ErrorValue::NotAvailable))
    );
    assert_eq!(
        found("LOOKUP(2,{1,2,3},{\"x\";\"y\";\"z\"})"),
        Ok(written("y"))
    );
}

#[test]
fn a_search_reads_the_line_it_searches_and_of_the_result_only_the_cell_found() {
    // B1 reads C1, the formula's own cell: reading B1 is a cycle.
    let xlsx = one_sheet(vec![
        text("A1", "apple"),
        own("B1", "C1+1"),
        text("A2", "pear"),
        number("B2", "5"),
        text("A3", "plum"),
        number("B3", "7"),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "C1", &book);
    assert_eq!(found("VLOOKUP(\"pear\",A1:B3,2,FALSE)"), Ok(numeric(5.0)));
    assert_eq!(found("VLOOKUP(\"plum\",A1:B3,2)"), Ok(numeric(7.0)));
    assert_eq!(found("MATCH(\"plum\",A1:A3,0)"), Ok(numeric(3.0)));
    assert_eq!(found("LOOKUP(\"pear\",A1:A3,B1:B3)"), Ok(numeric(5.0)));
    assert_eq!(
        found("HLOOKUP(\"apple\",A1:A3,3,FALSE)"),
        Ok(written("plum"))
    );
    assert_eq!(found("VLOOKUP(\"apple\",A1:B3,2,FALSE)"), Err(Why::Cycle));
}

#[test]
fn the_references_index_offset_and_indirect_give_are_read_only_when_used() {
    let xlsx = one_sheet(vec![own("B1", "C1+1"), number("B2", "2")]);
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "C1", &book);
    assert_eq!(found("ROW(INDEX(B1:B2,1))"), Ok(numeric(1.0)));
    assert_eq!(found("ROW(OFFSET(A1,0,1))"), Ok(numeric(1.0)));
    assert_eq!(found("ROW(INDIRECT(\"B1\"))"), Ok(numeric(1.0)));
    assert_eq!(found("INDEX(B1:B2,2)"), Ok(numeric(2.0)));
    assert_eq!(found("INDEX(B1:B2,1)"), Err(Why::Cycle));
    assert_eq!(found("OFFSET(A1,0,1)"), Err(Why::Cycle));
    assert_eq!(found("INDIRECT(\"B1\")"), Err(Why::Cycle));
}

#[test]
fn a_search_compares_a_value_with_those_of_its_kind_in_the_section_s_ascending_order() {
    // The section's ascending order: numbers, text, FALSE, TRUE.
    let xlsx = one_sheet(vec![
        number("A1", "-2"),
        number("A2", "0"),
        number("A3", "2"),
        text("A4", "a"),
        text("A5", "c"),
        logical("A6", false),
        logical("A7", true),
        number("B1", "1"),
        number("B2", "2"),
        number("B3", "3"),
        number("B4", "4"),
        number("B5", "5"),
        number("B6", "6"),
        number("B7", "7"),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "D1", &book);
    assert_eq!(found("VLOOKUP(1,A1:B7,2)"), Ok(numeric(2.0)));
    assert_eq!(found("VLOOKUP(5,A1:B7,2)"), Ok(numeric(3.0)));
    assert_eq!(found("VLOOKUP(\"b\",A1:B7,2)"), Ok(numeric(4.0)));
    assert_eq!(found("VLOOKUP(\"Z\",A1:B7,2)"), Ok(numeric(5.0)));
    assert_eq!(found("VLOOKUP(FALSE,A1:B7,2)"), Ok(numeric(6.0)));
    assert_eq!(found("VLOOKUP(TRUE,A1:B7,2)"), Ok(numeric(7.0)));
    assert_eq!(found("MATCH(TRUE,A1:A7,0)"), Ok(numeric(7.0)));
    assert_eq!(found("VLOOKUP(2,A1:B7,2,FALSE)"), Ok(numeric(3.0)));
    // A text is compared with text alone: "0" is below "a", and no number is in its place.
    assert_eq!(
        found("VLOOKUP(\"0\",A1:B7,2)"),
        Ok(failed(ErrorValue::NotAvailable))
    );
    assert_eq!(
        found("VLOOKUP(\"2\",A1:B7,2,FALSE)"),
        Ok(failed(ErrorValue::NotAvailable))
    );
    assert_eq!(
        found("VLOOKUP(-3,A1:B7,2)"),
        Ok(failed(ErrorValue::NotAvailable))
    );
    // E1 is empty, the number 0, which A2 holds.
    assert_eq!(found("VLOOKUP(E1,A1:B7,2,FALSE)"), Ok(numeric(2.0)));
}

#[test]
fn a_column_out_of_order_gives_what_the_binary_search_gives() {
    let xlsx = one_sheet(Vec::new());
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "A1", &book);
    // The search halves 2, 9, 1 and stops before 2: 1 is not found unless the match is exact.
    let table = "{2,\"a\";9,\"b\";1,\"c\"}";
    assert_eq!(
        found(&format!("VLOOKUP(1,{table},2)")),
        Ok(failed(ErrorValue::NotAvailable))
    );
    assert_eq!(
        found(&format!("VLOOKUP(1,{table},2,FALSE)")),
        Ok(written("c"))
    );
    assert_eq!(found(&format!("VLOOKUP(5,{table},2)")), Ok(written("a")));
}

#[test]
fn an_approximate_search_over_mixed_kinds_and_an_empty_value_looked_for_give_excel_s_values() {
    let xlsx = one_sheet(Vec::new());
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "A1", &book);
    assert_eq!(
        found("LOOKUP(2,{\"b\",4.1,\"a\",1.1})"),
        Ok(failed(ErrorValue::NotAvailable))
    );
    assert_eq!(
        found("MATCH(3,{\"c bau c\",4.1,\"a\",1.1})"),
        Ok(failed(ErrorValue::NotAvailable))
    );
    // C1 is empty, the number 0.
    assert_eq!(found("MATCH(C1,{-1.1,2.1,3.1,4.1})"), Ok(numeric(1.0)));
    assert_eq!(
        found("HLOOKUP(C1,{-1.1,2.1,3.1,4.1;5,6,7,8},2,-2)"),
        Ok(numeric(5.0))
    );
}

#[test]
fn an_exact_search_reads_an_empty_value_looked_for_as_0_and_not_as_an_empty_cell() {
    // Q:R as a rate table whose last key is 0, its rate empty; T:U with empty cells and no 0.
    let xlsx = one_sheet(vec![
        number("Q1", "17"),
        text("Q2", "Unique Rates Code"),
        text("Q3", "URC001"),
        text("R3", "first rate"),
        text("Q4", "URC002"),
        text("R4", "second rate"),
        number("Q5", "0"),
        text("T1", "Mapping"),
        text("T2", "Account Code"),
        number("T5", "20000"),
        text("U5", "first account"),
    ]);
    let book = Book::of(&xlsx).unwrap();
    // H6 is empty.
    let found = |formula_text: &str| worked(formula_text, "M3", &book);
    // The value of R5, an empty cell, which the formula's cell stores as 0.
    assert_eq!(found("VLOOKUP($H$6,Q:R,2,0)"), Ok(numeric(0.0)));
    assert_eq!(found("MATCH($H$6,Q:Q,0)"), Ok(numeric(5.0)));
    assert_eq!(
        found("VLOOKUP($H$6,T:U,2,0)"),
        Ok(failed(ErrorValue::NotAvailable))
    );
    assert_eq!(
        found("IFERROR(VLOOKUP($H$6,T:U,2,0),\" \")"),
        Ok(written(" "))
    );
}

#[test]
fn an_approximate_search_gives_the_values_excel_stored_for_two_sheets_of_probes() {
    // The tables of the second sheet, in B5:E9 and B11:F14; Z1 is an empty cell.
    let keys = [("0", "a"), ("1", "e"), ("2", "i"), ("3", "o"), ("4", "u")];
    let mut cells = Vec::new();
    for (row, (key, vowel)) in (5_u32..).zip(keys) {
        cells.push(number(&format!("B{row}"), key));
        cells.push(text(&format!("C{row}"), vowel));
    }
    for (column, (key, vowel)) in ["B", "C", "D", "E", "F"].into_iter().zip(keys) {
        cells.push(number(&format!("{column}11"), key));
        cells.push(text(&format!("{column}12"), vowel));
    }
    cells.extend([
        text("D6", "plugh"),
        logical("D7", true),
        error("D8", "#VALUE!"),
        error("D9", "#N/A"),
        error("E5", "#DIV/0!"),
        error("E6", "#NAME?"),
        error("E7", "#NULL!"),
        error("E8", "#NUM!"),
        error("E9", "#REF!"),
        text("C13", "plugh"),
        logical("D13", true),
        error("E13", "#VALUE!"),
        error("F13", "#N/A"),
        error("B14", "#DIV/0!"),
        error("C14", "#NAME?"),
        error("D14", "#NULL!"),
        error("E14", "#NUM!"),
        error("F14", "#REF!"),
    ]);
    let xlsx = one_sheet(cells);
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "H1", &book);
    // Each line: a formula with {} for the value looked for, the values looked for and the
    // values Excel stored, as formulas.
    for (template, probes, values) in PROBES {
        let looked_for: Vec<&str> = probes.split(' ').collect();
        let stored_values: Vec<&str> = values.split(' ').collect();
        assert_eq!(looked_for.len(), stored_values.len(), "{template}");
        for (probe, value) in looked_for.into_iter().zip(stored_values) {
            let formula_text = template.replace("{}", probe);
            assert_eq!(found(&formula_text), found(value), "{formula_text}");
        }
    }
}

#[test]
fn a_lookup_vector_form_with_a_result_vector_of_several_rows_and_columns_is_n_a() {
    let keys = [("0", "a"), ("1", "e"), ("2", "i"), ("3", "o"), ("4", "u")];
    let mut cells = Vec::new();
    for (row, (key, vowel)) in (5_u32..).zip(keys) {
        cells.push(number(&format!("B{row}"), key));
        cells.push(text(&format!("C{row}"), vowel));
    }
    cells.extend([
        error("E5", "#DIV/0!"),
        error("E6", "#NAME?"),
        error("E7", "#NULL!"),
        error("E8", "#NUM!"),
        error("E9", "#REF!"),
    ]);
    let xlsx = one_sheet(cells);
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "H1", &book);
    let unavailable = Ok(failed(ErrorValue::NotAvailable));
    assert_eq!(found("LOOKUP(2,$B$5:$C$9,$E$5:$F$9)"), unavailable);
    assert_eq!(found("LOOKUP(2,$B$5:$B$9,$E$5:$F$9)"), unavailable);
    assert_eq!(found("LOOKUP(2,$B$5:$B$9,$C$5:$C$9)"), Ok(written("i")));
    assert_eq!(found("LOOKUP(2,$B$5:$C$9,$C$5:$C$9)"), Ok(written("i")));
    assert_eq!(found("LOOKUP(2,$B$5:$C$9)"), Ok(written("i")));
}

#[test]
fn a_lookup_over_whole_columns_reads_the_cells_the_sheet_holds() {
    let xlsx = one_sheet(vec![
        text("A1", "apple"),
        number("B1", "3"),
        text("A2", "pear"),
        number("B2", "5"),
        text("A5000", "plum"),
        number("B5000", "7"),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "D1", &book);
    assert_eq!(found("VLOOKUP(\"plum\",A:B,2,FALSE)"), Ok(numeric(7.0)));
    assert_eq!(found("VLOOKUP(\"zzz\",A:B,2)"), Ok(numeric(7.0)));
    assert_eq!(found("MATCH(\"plum\",A:A,0)"), Ok(numeric(5000.0)));
    assert_eq!(found("LOOKUP(\"peas\",A:A,B:B)"), Ok(numeric(5.0)));
    assert_eq!(found("HLOOKUP(\"apple\",1:2,2,FALSE)"), Ok(written("pear")));
}

#[test]
fn an_error_looked_for_or_given_as_the_table_is_the_result() {
    let xlsx = workbook(
        vec![
            ("Sheet1", vec![text("A1", "x"), number("B1", "1")]),
            ("Sheet2", vec![text("A1", "x"), number("B1", "2")]),
        ],
        &[],
    );
    let book = Book::of(&xlsx).unwrap();
    let found = |formula_text: &str| worked(formula_text, "D1", &book);
    assert_eq!(
        found("VLOOKUP(1/0,A1:B1,2)"),
        Ok(failed(ErrorValue::DivideByZero))
    );
    assert_eq!(
        found("VLOOKUP(1,#REF!,2)"),
        Ok(failed(ErrorValue::Reference))
    );
    assert_eq!(
        found("MATCH(#N/A,{1},0)"),
        Ok(failed(ErrorValue::NotAvailable))
    );
    assert_eq!(found("LOOKUP(#NUM!,{1})"), Ok(failed(ErrorValue::Number)));
    assert_eq!(
        found("VLOOKUP(\"x\",(A1:B1,A2:B2),2)"),
        Ok(failed(ErrorValue::Value))
    );
    assert_eq!(
        found("VLOOKUP(\"x\",Sheet1:Sheet2!A1:B1,2,FALSE)"),
        Ok(failed(ErrorValue::Value))
    );
    assert_eq!(
        found("VLOOKUP(\"x\",A1:B1,2,\"maybe\")"),
        Ok(failed(ErrorValue::Value))
    );
    assert_eq!(
        found("VLOOKUP(\"x\",Sheet2!A1:B1,2,FALSE)"),
        Ok(numeric(2.0))
    );
    // One value is a table of one.
    assert_eq!(found("VLOOKUP(5,5,1)"), Ok(numeric(5.0)));
}

#[test]
fn find_searches_by_each_mode() {
    let place = |values: &[(usize, Value)], wanted: Value, mode: Mode| find(values, &wanted, mode);
    let text_value = |value: &str| Value::Text(value.to_owned());
    let mixed = [
        (0, Value::Number(1.0)),
        (1, Value::Number(3.0)),
        (2, Value::Blank),
        (3, text_value("b")),
        (4, Value::Error(ErrorValue::NotAvailable)),
        (5, Value::Boolean(true)),
    ];
    assert_eq!(place(&mixed, Value::Number(3.0), Mode::Exact), Some(1));
    assert_eq!(place(&mixed, text_value("B"), Mode::Exact), Some(3));
    assert_eq!(place(&mixed, text_value("?"), Mode::Exact), Some(3));
    assert_eq!(place(&mixed, Value::Boolean(true), Mode::Exact), Some(5));
    assert_eq!(place(&mixed, Value::Number(0.0), Mode::Exact), None);
    assert_eq!(place(&mixed, Value::Blank, Mode::Exact), None);
    assert_eq!(place(&mixed, Value::Number(2.0), Mode::AtMost), Some(0));
    assert_eq!(place(&mixed, Value::Number(9.0), Mode::AtMost), Some(1));
    assert_eq!(place(&mixed, Value::Number(0.0), Mode::AtMost), None);
    assert_eq!(place(&mixed, text_value("z"), Mode::AtMost), Some(3));
    assert_eq!(place(&mixed, text_value("a"), Mode::AtMost), None);
    assert_eq!(place(&mixed, Value::Boolean(false), Mode::AtMost), None);
    assert_eq!(place(&mixed, Value::Blank, Mode::AtMost), None);
    // Of equal values, the ordered search finds the last.
    let repeated = [
        (0, Value::Number(1.0)),
        (1, Value::Number(2.0)),
        (2, Value::Number(2.0)),
        (3, Value::Number(3.0)),
    ];
    assert_eq!(place(&repeated, Value::Number(2.0), Mode::AtMost), Some(2));
    assert_eq!(place(&repeated, Value::Number(2.0), Mode::Exact), Some(1));
    let descending = [
        (0, Value::Number(5.0)),
        (1, Value::Number(3.0)),
        (2, Value::Number(1.0)),
    ];
    assert_eq!(
        place(&descending, Value::Number(2.0), Mode::AtLeast),
        Some(1)
    );
    assert_eq!(
        place(&descending, Value::Number(1.0), Mode::AtLeast),
        Some(2)
    );
    assert_eq!(place(&descending, Value::Number(6.0), Mode::AtLeast), None);
    assert_eq!(place(&[], Value::Number(1.0), Mode::AtMost), None);
}

#[test]
fn whole_truncates_toward_zero_and_holds_at_its_bound() {
    assert_eq!(whole(2.9), 2);
    assert_eq!(whole(-2.9), -2);
    assert_eq!(whole(-0.0), 0);
    assert_eq!(whole(1.0e300), 9_000_000_000_000_000_000);
    assert_eq!(whole(-1.0e300), -9_000_000_000_000_000_000);
}

#[test]
fn the_r1c1_reader_reads_absolute_and_relative_cells_rows_and_columns() {
    let xlsx = workbook(vec![("Sheet1", Vec::new()), ("Sheet2", Vec::new())], &[]);
    let book = Book::of(&xlsx).unwrap();
    let here = at("B5");
    let read = |written_text: &str| resolve_r1c1(written_text, here, &book);
    let area = |written_text: &str| read(written_text).map(|found| found.area);
    let absolute = |first: [bool; 2], last: [bool; 2]| {
        Absolute::new(Marks::new(first[0], first[1]), Marks::new(last[0], last[1]))
    };
    assert_eq!(
        read("R2C3"),
        Ok(Reference::new(
            Area::new(3, 2, 3, 2),
            absolute([true, true], [true, true]),
            Sheets::Own
        ))
    );
    assert_eq!(
        read("R[-1]C"),
        Ok(Reference::new(
            Area::new(2, 4, 2, 4),
            Absolute::default(),
            Sheets::Own
        ))
    );
    assert_eq!(area("RC[2]"), Ok(Area::new(4, 5, 4, 5)));
    assert_eq!(area("R[0]C[0]"), Ok(Area::new(2, 5, 2, 5)));
    assert_eq!(area("r2c3"), Ok(Area::new(3, 2, 3, 2)));
    assert_eq!(area("R"), Ok(Area::new(1, 5, LAST_COLUMN, 5)));
    assert_eq!(area("C"), Ok(Area::new(2, 1, 2, LAST_ROW)));
    assert_eq!(area("R1:R3"), Ok(Area::new(1, 1, LAST_COLUMN, 3)));
    assert_eq!(area("C[-1]:C"), Ok(Area::new(1, 1, 2, LAST_ROW)));
    assert_eq!(
        read("R3C3:R1C1"),
        Ok(Reference::new(
            Area::new(1, 1, 3, 3),
            absolute([true, true], [true, true]),
            Sheets::Own
        ))
    );
    assert_eq!(
        read("Sheet2!R1C1").map(|found| found.sheets),
        Ok(Sheets::One(1))
    );
    for no_reference in [
        "R[-5]C",
        "R0C1",
        "R1C0",
        "R1048577C1",
        "R1C16385",
        "R1C1:C2",
        "R[+1]C",
        "R[1C",
        "R[]C",
        "A1",
        "Rate",
        "",
        ":",
        "R1C1:R2C2:R3C3",
        "Nope!R1C1",
    ] {
        assert_eq!(
            read(no_reference),
            Err(ErrorValue::Reference),
            "{no_reference}"
        );
    }
}

#[test]
fn the_nine_functions_are_lines_of_the_table_with_their_sections_argument_counts() {
    for (name, least, most) in [
        ("HLOOKUP", 3, 4),
        ("HYPERLINK", 1, 2),
        ("INDEX", 1, 4),
        ("INDIRECT", 1, 2),
        ("LOOKUP", 2, 3),
        ("MATCH", 2, 3),
        ("OFFSET", 3, 5),
        ("ROW", 0, 1),
        ("VLOOKUP", 3, 4),
    ] {
        let line = function(name).unwrap();
        assert_eq!(
            (
                *line.arguments.start(),
                *line.arguments.end(),
                line.volatile
            ),
            (least, most, false),
            "{name}"
        );
    }
}
