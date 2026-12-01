use crate::xlsx::formula::fixture::{
    Built, array, at, blank, boolean, error, formula, number, one_sheet, text, value_of, why_not,
};
use crate::xlsx::formula::{Book, Calculation, ErrorValue, FUNCTIONS, Given, Value, Why, function};
use officekit_markup::spreadsheet::Cell;

fn n(value: f64) -> Value {
    Value::Number(value)
}

fn e(value: ErrorValue) -> Value {
    Value::Error(value)
}

/// `formula_text` worked out in a cell far from the data of the first sheet.
fn at_far(formula_text: &str, book: &Book<'_>) -> Value {
    value_of(formula_text, "Z99", book)
}

/// Why `formula_text` is left in a cell far from the data of the first sheet.
fn left_far(formula_text: &str, book: &Book<'_>) -> Why {
    why_not(formula_text, "Z99", book)
}

/// A one-sheet workbook whose cells `cells` hold the data and `formula_text` worked out in it.
fn worked(cells: Vec<Cell>, formula_text: &str) -> Value {
    let xlsx = one_sheet(cells);
    let book = Book::of(&xlsx).unwrap();
    at_far(formula_text, &book)
}

/// Why `formula_text` is left in a one-sheet workbook of `cells`.
fn left(cells: Vec<Cell>, formula_text: &str) -> Why {
    let xlsx = one_sheet(cells);
    let book = Book::of(&xlsx).unwrap();
    left_far(formula_text, &book)
}

/// The cells A1 to D1 holding 3, 10, 7 and 10, and A2 to D2 holding apples, oranges, grapes and
/// melons (the data of the sections of the functions with criteria).
fn fruit() -> Vec<Cell> {
    vec![
        number("A1", "3"),
        number("B1", "10"),
        number("C1", "7"),
        number("D1", "10"),
        text("A2", "apples"),
        text("B2", "oranges"),
        text("C2", "grapes"),
        text("D2", "melons"),
    ]
}

/// The data of the section of `SUMIFS`: a sales person's tables, chairs and desks, in A1 to D5.
fn sales() -> Vec<Cell> {
    let mut cells = vec![
        text("A1", "Sales Person"),
        text("B1", "Tables"),
        text("C1", "Chairs"),
        text("D1", "Desks"),
    ];
    let sold_by: [(u32, &str, [&str; 3]); 4] = [
        (2, "Emilio", ["34", "85", "97"]),
        (3, "Julie", ["353", "23", "18"]),
        (4, "Hans", ["13", "67", "14"]),
        (5, "Frederique", ["0", "98", "0"]),
    ];
    for (row, name, sold) in sold_by {
        cells.push(text(&format!("A{row}"), name));
        for (column, amount) in ["B", "C", "D"].into_iter().zip(sold) {
            cells.push(number(&format!("{column}{row}"), amount));
        }
    }
    cells
}

/// The data of the section of `COUNTIFS`: who exceeded a quota, in A1 to D5.
fn quotas() -> Vec<Cell> {
    let mut cells = vec![text("A1", "Sales Person")];
    let answered: [(u32, &str, [&str; 3]); 4] = [
        (2, "Davolio", ["Yes", "No", "No"]),
        (3, "Buchanan", ["Yes", "Yes", "No"]),
        (4, "Suyama", ["Yes", "Yes", "Yes"]),
        (5, "Leverling", ["No", "Yes", "Yes"]),
    ];
    for (row, name, passed) in answered {
        cells.push(text(&format!("A{row}"), name));
        for (column, answer) in ["B", "C", "D"].into_iter().zip(passed) {
            cells.push(text(&format!("{column}{row}"), answer));
        }
    }
    cells
}

/// The trees of the section of `DAVERAGE`: the criteria in A1 to F3 and the database in A4 to E10.
fn trees() -> Vec<Cell> {
    let mut cells = Vec::new();
    for (column, label) in ["A", "B", "C", "D", "E", "F"]
        .into_iter()
        .zip(["Tree", "Height", "Age", "Yield", "Profit", "Height"])
    {
        cells.push(text(&format!("{column}1"), label));
    }
    cells.extend([
        text("A2", "=Apple"),
        text("B2", ">10"),
        text("F2", "<16"),
        text("A3", "=Pear"),
    ]);
    for (column, label) in ["A", "B", "C", "D", "E"]
        .into_iter()
        .zip(["Tree", "Height", "Age", "Yield", "Profit"])
    {
        cells.push(text(&format!("{column}4"), label));
    }
    let planted: [(u32, &str, [&str; 4]); 6] = [
        (5, "Apple", ["18", "20", "14", "105"]),
        (6, "Pear", ["12", "12", "10", "96"]),
        (7, "Cherry", ["13", "14", "9", "105"]),
        (8, "Apple", ["14", "15", "10", "75"]),
        (9, "Pear", ["9", "8", "8", "76.8"]),
        (10, "Apple", ["8", "9", "6", "45"]),
    ];
    for (row, tree, figures) in planted {
        cells.push(text(&format!("A{row}"), tree));
        for (column, figure) in ["B", "C", "D", "E"].into_iter().zip(figures) {
            cells.push(number(&format!("{column}{row}"), figure));
        }
    }
    cells
}

#[test]
fn a_sum_of_a_range_counts_its_numbers_and_ignores_its_text() {
    let cells = vec![number("C3", "400"), number("C4", "600"), text("C5", "n/a")];
    assert_eq!(worked(cells, "SUM(C3:C5)"), n(1000.0));
}

#[test]
fn values_written_in_the_formula_are_converted() {
    let cells = vec![number("C3", "400")];
    assert_eq!(worked(cells, "SUM(C3,\"5\",TRUE)"), n(406.0));
    assert_eq!(worked(Vec::new(), "SUM(1,\"5\",TRUE)"), n(7.0));
    assert_eq!(worked(Vec::new(), "SUM(1,,2)"), n(3.0));
    assert_eq!(worked(Vec::new(), "SUM(\"x\")"), e(ErrorValue::Value));
}

#[test]
fn an_error_among_what_is_added_is_the_result() {
    let cells = vec![
        number("A1", "1"),
        error("A2", "#N/A"),
        error("A3", "#DIV/0!"),
    ];
    assert_eq!(worked(cells, "SUM(A1:A3)"), e(ErrorValue::NotAvailable));
    assert_eq!(
        worked(Vec::new(), "SUM(1,1/0)"),
        e(ErrorValue::DivideByZero)
    );
    assert_eq!(
        worked(Vec::new(), "SUM({1,#N/A})"),
        e(ErrorValue::NotAvailable)
    );
}

#[test]
fn the_examples_of_the_sum_section_give_their_results() {
    assert_eq!(worked(Vec::new(), "SUM(1,2,3,4,5)"), n(15.0));
    assert_eq!(worked(Vec::new(), "SUM({1,2;3,4})"), n(10.0));
    assert_eq!(worked(Vec::new(), "SUM({1,2,3,4,5},6,\"7\")"), n(28.0));
    assert_eq!(worked(Vec::new(), "SUM({1,\"2\",TRUE,4})"), n(5.0));
}

#[test]
fn a_cell_that_holds_a_logical_value_or_numeric_text_is_not_added() {
    let cells = vec![number("A1", "1"), boolean("A2", true), text("A3", "5")];
    assert_eq!(worked(cells, "SUM(A1:A3)"), n(1.0));
}

#[test]
fn a_whole_column_reads_the_used_cells_only() {
    let cells = vec![number("C1", "1"), number("C7", "2"), number("D7", "100")];
    assert_eq!(worked(cells.clone(), "SUM(C:C)"), n(3.0));
    assert_eq!(worked(cells, "SUM(7:7)"), n(102.0));
}

#[test]
fn a_span_of_sheets_reads_every_sheet_of_the_span() {
    let xlsx = Built::default()
        .sheet("Jan", vec![number("C3", "1")])
        .sheet("Feb", vec![number("C3", "10")])
        .sheet("Mar", vec![number("C3", "100")])
        .sheet("Apr", vec![number("C3", "1000")])
        .xlsx();
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(at_far("SUM(Jan:Mar!C3)", &book), n(111.0));
    assert_eq!(at_far("COUNT(Jan:Mar!C3)", &book), n(3.0));
    assert_eq!(at_far("MAX(Feb:Apr!C3)", &book), n(1000.0));
}

#[test]
fn an_average_counts_the_numbers_only_as_its_section_states() {
    assert_eq!(worked(Vec::new(), "AVERAGE(1,2,3,4,5)"), n(3.0));
    assert_eq!(worked(Vec::new(), "AVERAGE({1,2;3,4})"), n(2.5));
    assert_eq!(worked(Vec::new(), "AVERAGE({1,2,3,4,5},6,\"7\")"), n(4.0));
    assert_eq!(worked(Vec::new(), "AVERAGE({1,\"2\",TRUE,4})"), n(2.5));
    assert_eq!(worked(Vec::new(), "AVERAGE(TRUE,\"3\")"), n(2.0));
}

#[test]
fn a_cell_that_holds_zero_is_averaged_and_one_that_holds_text_is_not() {
    let cells = vec![
        number("A1", "0"),
        number("A2", "6"),
        text("A3", "x"),
        blank("A4"),
    ];
    assert_eq!(worked(cells, "AVERAGE(A1:A4)"), n(3.0));
}

#[test]
fn an_average_of_no_number_is_a_division_by_zero() {
    let cells = vec![text("A1", "x"), boolean("A2", true)];
    assert_eq!(worked(cells, "AVERAGE(A1:A3)"), e(ErrorValue::DivideByZero));
    assert_eq!(
        worked(Vec::new(), "AVERAGE(A1:A3)"),
        e(ErrorValue::DivideByZero)
    );
}

#[test]
fn an_error_among_what_is_averaged_is_the_result() {
    let cells = vec![number("A1", "1"), error("A2", "#REF!")];
    assert_eq!(worked(cells, "AVERAGE(A1:A2)"), e(ErrorValue::Reference));
}

#[test]
fn the_examples_of_the_count_section_give_their_results() {
    assert_eq!(worked(Vec::new(), "COUNT(1,2,3,4,5)"), n(5.0));
    assert_eq!(worked(Vec::new(), "COUNT({1,2,3,4,5})"), n(5.0));
    assert_eq!(worked(Vec::new(), "COUNT({1,2,3,4,5},6,\"7\")"), n(7.0));
    assert_eq!(worked(vec![blank("E1")], "COUNT(10,E1)"), n(1.0));
    assert_eq!(worked(Vec::new(), "COUNT(10,E1)"), n(1.0));
    assert_eq!(worked(vec![boolean("E2", true)], "COUNT(10,E2)"), n(1.0));
}

#[test]
fn a_count_takes_what_is_written_and_what_is_held_by_the_kind() {
    assert_eq!(worked(Vec::new(), "COUNT(TRUE,\"x\",\"4\",1/0)"), n(2.0));
    let cells = vec![
        number("A1", "1"),
        text("A2", "x"),
        error("A3", "#N/A"),
        boolean("A4", true),
        blank("A5"),
        text("A6", "5"),
    ];
    assert_eq!(worked(cells, "COUNT(A1:A6)"), n(1.0));
}

#[test]
fn the_examples_of_the_counta_section_give_their_results() {
    assert_eq!(worked(Vec::new(), "COUNTA(1,2,3,4,5)"), n(5.0));
    // The section prints 15, and its own sentence and note count an array's five values.
    assert_eq!(worked(Vec::new(), "COUNTA({1,2,3,4,5})"), n(5.0));
    assert_eq!(worked(Vec::new(), "COUNTA({1,2,3,4,5},6,\"7\")"), n(7.0));
    assert_eq!(worked(vec![blank("E1")], "COUNTA(10,E1)"), n(1.0));
    assert_eq!(worked(vec![boolean("E2", true)], "COUNTA(10,E2)"), n(2.0));
}

#[test]
fn a_counta_counts_each_cell_that_is_not_empty() {
    let cells = vec![
        number("A1", "1"),
        text("A2", "x"),
        error("A3", "#N/A"),
        text("A4", ""),
        blank("A5"),
        formula("A6", "\"\"", None),
    ];
    assert_eq!(worked(cells, "COUNTA(A1:A7)"), n(5.0));
    assert_eq!(worked(Vec::new(), "COUNTA(\"x\",1/0)"), n(2.0));
}

#[test]
fn a_maximum_and_a_minimum_take_what_is_written_and_what_is_held_by_their_sections() {
    assert_eq!(worked(Vec::new(), "MAX(10.4,-3.5,12.6)"), n(12.6));
    assert_eq!(worked(Vec::new(), "MAX(10.4,{-3.5,12.6})"), n(12.6));
    assert_eq!(worked(Vec::new(), "MAX({\"ABC\",TRUE})"), n(0.0));
    assert_eq!(worked(Vec::new(), "MIN(10.4,-3.5,12.6)"), n(-3.5));
    assert_eq!(worked(Vec::new(), "MIN(10.4,{-3.5,12.6})"), n(-3.5));
    assert_eq!(worked(Vec::new(), "MIN({\"ABC\",TRUE})"), n(0.0));
    assert_eq!(worked(Vec::new(), "MAX(TRUE,\"3\",-5)"), n(3.0));
    assert_eq!(worked(Vec::new(), "MIN(TRUE,\"3\",5)"), n(1.0));
}

#[test]
fn a_logical_value_of_a_cell_is_ignored_by_a_maximum_and_a_zero_is_included() {
    assert_eq!(
        worked(vec![boolean("B3", false)], "MAX(-10,-12,-15,B3)"),
        n(-10.0)
    );
    assert_eq!(
        worked(vec![number("B3", "0")], "MAX(-10,-12,-15,B3)"),
        n(0.0)
    );
    assert_eq!(worked(vec![number("B3", "0")], "MIN(10,B3)"), n(0.0));
}

#[test]
fn a_maximum_and_a_minimum_of_no_number_are_zero() {
    let cells = vec![text("A1", "x"), blank("A2")];
    assert_eq!(worked(cells.clone(), "MAX(A1:A3)"), n(0.0));
    assert_eq!(worked(cells, "MIN(A1:A3)"), n(0.0));
}

#[test]
fn a_maximum_of_an_error_is_the_error() {
    assert_eq!(
        worked(vec![error("A1", "#NUM!")], "MAX(1,A1)"),
        e(ErrorValue::Number)
    );
    assert_eq!(worked(Vec::new(), "MIN(\"x\",1)"), e(ErrorValue::Value));
}

#[test]
fn the_examples_of_the_round_section_give_their_results() {
    assert_eq!(worked(Vec::new(), "ROUND(2.15,1)"), n(2.2));
    assert_eq!(worked(Vec::new(), "ROUND(2.149,1)"), n(2.1));
    assert_eq!(worked(Vec::new(), "ROUND(-1.475,2)"), n(-1.48));
    assert_eq!(worked(Vec::new(), "ROUND(21.5,-1)"), n(20.0));
}

#[test]
fn a_halfway_value_rounds_away_from_zero_for_each_sign_of_the_digits() {
    assert_eq!(worked(Vec::new(), "ROUND(2.5,0)"), n(3.0));
    assert_eq!(worked(Vec::new(), "ROUND(-2.5,0)"), n(-3.0));
    assert_eq!(worked(Vec::new(), "ROUND(1234.567,2)"), n(1234.57));
    assert_eq!(worked(Vec::new(), "ROUND(1234.567,0)"), n(1235.0));
    assert_eq!(worked(Vec::new(), "ROUND(1234.567,-2)"), n(1200.0));
    assert_eq!(worked(Vec::new(), "ROUND(1250,-2)"), n(1300.0));
    assert_eq!(worked(Vec::new(), "ROUND(-1250,-2)"), n(-1300.0));
    assert_eq!(worked(Vec::new(), "ROUND(5,-1)"), n(10.0));
    assert_eq!(worked(Vec::new(), "ROUND(4,-1)"), n(0.0));
    assert_eq!(worked(Vec::new(), "ROUND(0.05,1)"), n(0.1));
    assert_eq!(worked(Vec::new(), "ROUND(0.004,1)"), n(0.0));
    assert_eq!(worked(Vec::new(), "ROUND(999.999,2)"), n(1000.0));
    assert_eq!(worked(Vec::new(), "ROUND(2.567,1.9)"), n(2.6));
}

#[test]
fn a_number_is_rounded_by_its_decimal_digits_and_not_by_the_binary_double() {
    // 2.675 is the double 2.67499999999999982236431605997495353221893310546875 and 1.005 is
    // 1.00499999999999989341858963598497211933135986328125: a multiplication by 100, a rounding
    // and a division would give 2.67 and 1.
    assert_eq!(worked(Vec::new(), "ROUND(2.675,2)"), n(2.68));
    assert_eq!(worked(Vec::new(), "ROUND(1.005,2)"), n(1.01));
    assert_eq!(worked(Vec::new(), "ROUND(0.285,2)"), n(0.29));
    assert_eq!(worked(Vec::new(), "ROUND(-2.675,2)"), n(-2.68));
}

#[test]
fn a_rounding_to_zero_is_no_negative_zero() {
    let zero = worked(Vec::new(), "ROUND(-0.4,0)");
    assert_eq!(zero, n(0.0));
    assert!(matches!(zero, Value::Number(found) if found.is_sign_positive()));
    assert_eq!(worked(Vec::new(), "ROUND(0,3)"), n(0.0));
}

#[test]
fn a_rounding_of_a_text_that_is_no_number_is_an_error() {
    assert_eq!(worked(Vec::new(), "ROUND(\"x\",1)"), e(ErrorValue::Value));
    assert_eq!(worked(Vec::new(), "ROUND(1,\"x\")"), e(ErrorValue::Value));
    assert_eq!(worked(Vec::new(), "ROUND(\"2.5\",0)"), n(3.0));
    assert_eq!(
        worked(Vec::new(), "ROUND(1/0,0)"),
        e(ErrorValue::DivideByZero)
    );
}

#[test]
fn the_examples_of_the_mod_section_give_their_results() {
    assert_eq!(worked(Vec::new(), "MOD(3,2)"), n(1.0));
    assert_eq!(worked(Vec::new(), "MOD(-3,2)"), n(1.0));
    assert_eq!(worked(Vec::new(), "MOD(3,-2)"), n(-1.0));
    assert_eq!(worked(Vec::new(), "MOD(-3,-2)"), n(-1.0));
}

#[test]
fn a_remainder_has_the_sign_of_the_divisor() {
    assert_eq!(worked(Vec::new(), "MOD(-7,3)"), n(2.0));
    assert_eq!(worked(Vec::new(), "MOD(7,-3)"), n(-2.0));
    assert_eq!(worked(Vec::new(), "MOD(6,3)"), n(0.0));
    assert_eq!(worked(Vec::new(), "MOD(-6,3)"), n(0.0));
    assert_eq!(worked(Vec::new(), "MOD(6,-3)"), n(0.0));
    assert_eq!(worked(Vec::new(), "MOD(5.5,2)"), n(1.5));
}

#[test]
fn a_remainder_by_zero_is_a_division_by_zero() {
    assert_eq!(worked(Vec::new(), "MOD(5,0)"), e(ErrorValue::DivideByZero));
    assert_eq!(worked(Vec::new(), "MOD(5,\"x\")"), e(ErrorValue::Value));
}

#[test]
fn the_examples_of_the_sumif_section_give_their_results() {
    assert_eq!(worked(fruit(), "SUMIF(A1:D1,\"=10\")"), n(20.0));
    assert_eq!(worked(fruit(), "SUMIF(A1:D1,\">5\")"), n(27.0));
    assert_eq!(worked(fruit(), "SUMIF(A1:D1,\"<>10\")"), n(10.0));
    let cells = vec![
        text("A2", "apples"),
        text("B2", "melons"),
        number("C2", "10"),
        number("D2", "15"),
    ];
    assert_eq!(worked(cells, "SUMIF(A2:B2,\"*es\",C2:D2)"), n(10.0));
}

#[test]
fn a_sum_range_is_taken_from_its_first_cell_by_the_size_of_the_range() {
    let cells = vec![
        text("A1", "x"),
        text("A2", "y"),
        text("A3", "x"),
        number("B1", "1"),
        number("B2", "2"),
        number("B3", "4"),
        number("B4", "8"),
        number("C2", "16"),
    ];
    assert_eq!(worked(cells.clone(), "SUMIF(A1:A3,\"x\",B1:B1)"), n(5.0));
    assert_eq!(worked(cells.clone(), "SUMIF(A1:A3,\"x\",B1)"), n(5.0));
    assert_eq!(worked(cells.clone(), "SUMIF(A1:A3,\"y\",B2:C2)"), n(4.0));
    assert_eq!(worked(cells.clone(), "SUMIF(A2:A3,\"x\",B1:B4)"), n(2.0));
    assert_eq!(worked(cells, "SUMIF(A1:A3,\"x\")"), n(0.0));
}

#[test]
fn a_criterion_is_a_comparison_a_value_or_a_pattern() {
    let cells = vec![
        number("A1", "1"),
        number("A2", "5"),
        number("A3", "9"),
        text("A4", "apple"),
        text("A5", "Apricot"),
        number("B1", "5"),
    ];
    assert_eq!(worked(cells.clone(), "SUMIF(A1:A3,\">=5\")"), n(14.0));
    assert_eq!(worked(cells.clone(), "SUMIF(A1:A3,5)"), n(5.0));
    assert_eq!(worked(cells.clone(), "SUMIF(A1:A3,B1)"), n(5.0));
    assert_eq!(worked(cells.clone(), "COUNTIF(A1:A5,\"ap*\")"), n(2.0));
    assert_eq!(worked(cells.clone(), "COUNTIF(A1:A5,\"APPLE\")"), n(1.0));
    assert_eq!(worked(cells.clone(), "COUNTIF(A1:A5,\"<>apple\")"), n(4.0));
    assert_eq!(worked(cells, "COUNTIF(A1:A5,\"<5\")"), n(1.0));
}

#[test]
fn a_sum_with_criteria_adds_the_cells_a_blank_range_cell_meets() {
    let cells = vec![number("B1", "1"), number("B2", "2"), number("B3", "4")];
    assert_eq!(worked(cells.clone(), "SUMIF(A1:A3,\"\",B1:B3)"), n(7.0));
    assert_eq!(worked(cells, "SUMIF(A1:A3,\"<>x\",B1:B3)"), n(7.0));
}

#[test]
fn an_error_in_a_summed_cell_is_the_result_of_a_sum_with_criteria() {
    let cells = vec![text("A1", "x"), error("B1", "#N/A")];
    assert_eq!(
        worked(cells, "SUMIF(A1:A1,\"x\",B1:B1)"),
        e(ErrorValue::NotAvailable)
    );
}

#[test]
fn the_examples_of_the_countif_section_give_their_results() {
    assert_eq!(worked(fruit(), "COUNTIF(A1:D1,\"=10\")"), n(2.0));
    // The section prints 30; the cells 10, 7 and 10 are the three above 5.
    assert_eq!(worked(fruit(), "COUNTIF(A1:D1,\">5\")"), n(3.0));
    assert_eq!(worked(fruit(), "COUNTIF(A1:D1,\"<>10\")"), n(2.0));
    let words = vec![
        text("A2", "apples"),
        text("B2", "oranges"),
        text("C2", "grapes"),
        text("D2", "melons"),
    ];
    assert_eq!(worked(words.clone(), "COUNTIF(A2:D2,\"*es\")"), n(3.0));
    assert_eq!(worked(words.clone(), "COUNTIF(A2:D2,\"??a*\")"), n(2.0));
    assert_eq!(worked(words, "COUNTIF(A2:D2,\"*l*\")"), n(2.0));
}

#[test]
fn a_count_with_a_criterion_counts_the_blank_cells_the_sheet_does_not_hold() {
    let cells = vec![number("A1", "1"), blank("A2"), text("A3", "x")];
    assert_eq!(worked(cells.clone(), "COUNTIF(A1:A10,\"\")"), n(8.0));
    assert_eq!(worked(cells.clone(), "COUNTIF(A1:A10,\"<>x\")"), n(9.0));
    assert_eq!(worked(cells, "COUNTIF(A:A,\"<>x\")"), n(1_048_575.0));
}

#[test]
fn a_range_of_a_function_with_criteria_is_one_area_of_one_sheet() {
    assert_eq!(worked(Vec::new(), "COUNTIF(5,\"x\")"), e(ErrorValue::Value));
    assert_eq!(worked(Vec::new(), "COUNTIF({1,2},1)"), e(ErrorValue::Value));
    assert_eq!(
        worked(Vec::new(), "COUNTIF((A1:A2,B1:B2),1)"),
        e(ErrorValue::Value)
    );
    assert_eq!(worked(Vec::new(), "SUMIF(A1:A2,1,5)"), e(ErrorValue::Value));
}

#[test]
fn the_examples_of_the_sumifs_section_give_the_sum_over_the_size_of_the_criteria_ranges() {
    assert_eq!(worked(sales(), "SUMIFS(B2:C5,A2:A5,\"=Julie\")"), n(353.0));
    assert_eq!(
        worked(sales(), "SUMIFS(B2:B5,A2:A5,\"=Julie\",A2:A5,\"=Hans\")"),
        n(0.0)
    );
    assert_eq!(
        worked(sales(), "SUMIFS(B2:B5,A3,\"=Julie\",A4,\"=Hans\")"),
        n(34.0)
    );
    // The section prints 768, which no sum of its cells gives; by its rule that the cells added
    // correspond in size and shape to the criteria range, A2:A5, they are the tables of the
    // three: 353, 13 and 0.
    assert_eq!(
        worked(sales(), "SUMIFS(B2:D5,A2:A5,\"<>Emilio\")"),
        n(366.0)
    );
}

#[test]
fn criteria_ranges_of_two_sizes_are_an_error() {
    assert_eq!(
        worked(sales(), "SUMIFS(B2:B5,A2:A5,\"x\",C2:C3,\"y\")"),
        e(ErrorValue::Value)
    );
    assert_eq!(
        worked(sales(), "COUNTIFS(A2:A5,\"x\",C2:C3,\"y\")"),
        e(ErrorValue::Value)
    );
}

#[test]
fn a_call_with_a_range_and_no_criterion_is_not_worked_out() {
    assert_eq!(
        left(sales(), "SUMIFS(B2:B5,A2:A5,\"x\",A2:A5)"),
        Why::UnreadFormula
    );
    assert_eq!(
        left(sales(), "COUNTIFS(A2:A5,\"x\",A2:A5)"),
        Why::UnreadFormula
    );
    assert_eq!(left(sales(), "SUMIFS(B2:B5,A2:A5)"), Why::UnreadFormula);
}

#[test]
fn the_examples_of_the_countifs_section_give_their_results() {
    assert_eq!(worked(quotas(), "COUNTIFS(B2:D2,\"=Yes\")"), n(1.0));
    assert_eq!(
        worked(quotas(), "COUNTIFS(B2:B5,\"=Yes\",C2:C5,\"=Yes\")"),
        n(2.0)
    );
    assert_eq!(
        worked(quotas(), "COUNTIFS(B5:D5,\"=Yes\",B3:D3,\"=Yes\")"),
        n(1.0)
    );
}

#[test]
fn an_empty_cell_of_a_count_with_criteria_is_the_number_zero() {
    let cells = vec![number("A1", "0"), number("A3", "5"), blank("A4")];
    assert_eq!(worked(cells.clone(), "COUNTIFS(A1:A4,\"=0\")"), n(3.0));
    assert_eq!(worked(cells.clone(), "COUNTIFS(A1:A4,\"<1\")"), n(3.0));
    assert_eq!(worked(cells.clone(), "COUNTIFS(A1:A4,\"\")"), n(0.0));
    assert_eq!(worked(cells.clone(), "COUNTIF(A1:A4,\"\")"), n(2.0));
    assert_eq!(worked(cells, "COUNTIFS(A1:A4,\"=0\",A1:A4,\"<1\")"), n(3.0));
}

#[test]
fn a_blank_criterion_is_the_number_zero_in_a_count_with_criteria() {
    let cells = vec![number("A1", "0"), number("A2", "5"), blank("B1")];
    assert_eq!(worked(cells, "COUNTIFS(A1:A2,B1)"), n(1.0));
}

fn subtotal_data() -> Vec<Cell> {
    vec![
        number("A1", "1"),
        number("A2", "2"),
        number("A3", "3"),
        number("A4", "4"),
        number("A5", "5"),
        formula("A6", "SUBTOTAL(9,A1:A5)", Some("15")),
        formula("A7", "SUBTOTAL(9,A1:A5)*2", Some("30")),
    ]
}

#[test]
fn a_subtotal_includes_hidden_rows_by_the_numbers_below_a_hundred() {
    let xlsx = Built::default()
        .sheet("Sheet1", subtotal_data())
        .hide(0, 2)
        .xlsx();
    let book = Book::of(&xlsx).unwrap();
    let expected: [(u32, f64); 6] = [(1, 3.0), (2, 5.0), (3, 5.0), (4, 5.0), (5, 1.0), (9, 15.0)];
    for (function_number, result) in expected {
        assert_eq!(
            at_far(&format!("SUBTOTAL({function_number},A1:A7)"), &book),
            n(result),
            "{function_number}"
        );
    }
}

#[test]
fn a_subtotal_excludes_hidden_rows_by_the_numbers_above_a_hundred() {
    let xlsx = Built::default()
        .sheet("Sheet1", subtotal_data())
        .hide(0, 2)
        .xlsx();
    let book = Book::of(&xlsx).unwrap();
    let expected: [(u32, f64); 6] = [
        (101, 3.25),
        (102, 4.0),
        (103, 4.0),
        (104, 5.0),
        (105, 1.0),
        (109, 13.0),
    ];
    for (function_number, result) in expected {
        assert_eq!(
            at_far(&format!("SUBTOTAL({function_number},A1:A7)"), &book),
            n(result),
            "{function_number}"
        );
    }
}

#[test]
fn a_subtotal_does_not_count_a_subtotal_again() {
    let xlsx = one_sheet(subtotal_data());
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(at_far("SUBTOTAL(9,A1:A7)", &book), n(15.0));
    assert_eq!(at_far("SUBTOTAL(2,A1:A7)", &book), n(5.0));
    assert_eq!(at_far("SUBTOTAL(3,A1:A7)", &book), n(5.0));
    assert_eq!(at_far("SUM(A1:A7)", &book), n(60.0));
}

#[test]
fn a_subtotal_leaves_out_the_rows_a_filter_hides_by_every_number() {
    let mut cells = subtotal_data();
    cells.push(number("A9", "100"));
    let xlsx = Built::default()
        .sheet("Sheet1", cells)
        .filter(0, "A1:A5")
        .hide(0, 3)
        .hide(0, 9)
        .xlsx();
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(at_far("SUBTOTAL(9,A1:A5)", &book), n(12.0));
    assert_eq!(at_far("SUBTOTAL(109,A1:A5)", &book), n(12.0));
    assert_eq!(at_far("SUBTOTAL(2,A1:A5)", &book), n(4.0));
    // Row 9 is hidden outside the filter's area: only the hundreds leave it out.
    assert_eq!(at_far("SUBTOTAL(9,A1:A5,A9)", &book), n(112.0));
    assert_eq!(at_far("SUBTOTAL(109,A1:A5,A9)", &book), n(12.0));
}

#[test]
fn a_subtotal_of_written_values_and_arrays_leaves_nothing_out() {
    let xlsx = Built::default()
        .sheet("Sheet1", subtotal_data())
        .hide(0, 2)
        .xlsx();
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(at_far("SUBTOTAL(109,{1,2},3)", &book), n(6.0));
    assert_eq!(at_far("SUBTOTAL(9,2,\"3\",TRUE)", &book), n(6.0));
}

#[test]
fn a_subtotal_by_a_number_it_does_not_work_out_leaves_the_formula_naming_the_function() {
    let xlsx = one_sheet(subtotal_data());
    let book = Book::of(&xlsx).unwrap();
    let unnamed: [(u32, &str); 10] = [
        (6, "PRODUCT"),
        (106, "PRODUCT"),
        (7, "STDEV"),
        (107, "STDEV"),
        (8, "STDEVP"),
        (108, "STDEVP"),
        (10, "VAR"),
        (110, "VAR"),
        (11, "VARP"),
        (111, "VARP"),
    ];
    for (function_number, name) in unnamed {
        assert_eq!(
            left_far(&format!("SUBTOTAL({function_number},A1:A5)"), &book),
            Why::UnknownFunction(name.to_owned())
        );
    }
}

#[test]
fn a_subtotal_by_a_number_the_section_does_not_list_is_an_error() {
    let xlsx = one_sheet(subtotal_data());
    let book = Book::of(&xlsx).unwrap();
    for function_number in ["0", "12", "45", "100", "112", "-1"] {
        assert_eq!(
            at_far(&format!("SUBTOTAL({function_number},A1:A5)"), &book),
            e(ErrorValue::Number),
            "{function_number}"
        );
    }
    assert_eq!(at_far("SUBTOTAL(\"x\",A1:A5)", &book), e(ErrorValue::Value));
}

#[test]
fn a_subtotal_gives_an_error_argument_as_its_result() {
    let xlsx = one_sheet(subtotal_data());
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(at_far("SUBTOTAL(2,#REF!)", &book), e(ErrorValue::Reference));
    assert_eq!(at_far("SUBTOTAL(3,#REF!)", &book), e(ErrorValue::Reference));
    assert_eq!(
        at_far("SUBTOTAL(9,A1:A3,#DIV/0!)", &book),
        e(ErrorValue::DivideByZero)
    );
    assert_eq!(
        at_far("SUBTOTAL(9,#N/A,#DIV/0!)", &book),
        e(ErrorValue::NotAvailable)
    );
}

#[test]
fn a_hidden_row_outside_every_filter_keeps_the_section_s_reading() {
    let xlsx = Built::default()
        .sheet(
            "Sheet1",
            vec![
                number("A1", "1"),
                number("A2", "2"),
                number("A3", "3"),
                number("A5", "1"),
                number("A6", "2"),
                number("A7", "3"),
            ],
        )
        .filter(0, "A1:C3")
        .hide(0, 7)
        .xlsx();
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(at_far("SUBTOTAL(9,A5:A7)", &book), n(6.0));
    assert_eq!(at_far("SUBTOTAL(109,A5:A7)", &book), n(3.0));
}

#[test]
fn a_subtotal_reads_the_formulas_of_the_cells_it_adds() {
    let cells = vec![
        number("A1", "1"),
        formula("A2", "A1+1", None),
        formula("A3", "A2+1", None),
    ];
    assert_eq!(worked(cells, "SUBTOTAL(9,A1:A3)"), n(6.0));
}

#[test]
fn the_example_of_the_daverage_section_selects_the_apple_trees_over_ten_feet() {
    assert_eq!(worked(trees(), "DAVERAGE(A4:E10,\"Yield\",A1:B2)"), n(12.0));
    assert_eq!(worked(trees(), "DAVERAGE(A4:E10,3,A4:E10)"), n(13.0));
}

#[test]
fn a_database_average_reads_a_field_by_its_label_without_regard_to_case_or_by_its_position() {
    assert_eq!(worked(trees(), "DAVERAGE(A4:E10,\"yield\",A1:B2)"), n(12.0));
    assert_eq!(worked(trees(), "DAVERAGE(A4:E10,4,A1:B2)"), n(12.0));
    assert_eq!(worked(trees(), "DAVERAGE(A4:E10,4.9,A1:B2)"), n(12.0));
    for field in ["\"Nope\"", "0", "6", "-1", "TRUE"] {
        assert_eq!(
            worked(trees(), &format!("DAVERAGE(A4:E10,{field},A1:B2)")),
            e(ErrorValue::Value),
            "{field}"
        );
    }
}

#[test]
fn criteria_of_two_rows_are_alternatives_and_of_two_columns_are_conditions_together() {
    // Apple over ten feet, or any pear: yields 14, 10, 10 and 8.
    assert_eq!(worked(trees(), "DAVERAGE(A4:E10,\"Yield\",A1:B3)"), n(10.5));
    // Apple, taller than ten and shorter than sixteen: the 14-foot tree, of yield 10.
    assert_eq!(worked(trees(), "DAVERAGE(A4:E10,\"Yield\",A1:F2)"), n(10.0));
}

#[test]
fn a_text_that_starts_with_no_operator_is_a_prefix_and_an_equals_sign_is_the_whole_text() {
    let mut cells = trees();
    cells.extend([
        text("H1", "Tree"),
        text("H2", "Pea"),
        text("I1", "Tree"),
        text("I2", "=Pea"),
        text("J1", "Tree"),
        text("K1", "Tree"),
        text("K2", "pe*"),
    ]);
    assert_eq!(
        worked(cells.clone(), "DAVERAGE(A4:E10,\"Yield\",H1:H2)"),
        n(9.0)
    );
    assert_eq!(
        worked(cells.clone(), "DAVERAGE(A4:E10,\"Yield\",I1:I2)"),
        e(ErrorValue::DivideByZero)
    );
    assert_eq!(worked(cells, "DAVERAGE(A4:E10,\"Yield\",K1:K2)"), n(9.0));
}

#[test]
fn a_blank_criteria_row_takes_every_record_and_a_label_that_names_no_column_takes_none() {
    let mut cells = trees();
    cells.extend([
        text("J1", "Tree"),
        text("L1", "Nope"),
        text("L2", "x"),
        text("M1", "Tree"),
        text("M2", "Apple"),
    ]);
    // J2 holds nothing: the blank line takes the six records, of yields 14, 10, 9, 10, 8 and 6.
    assert_eq!(
        worked(cells.clone(), "DAVERAGE(A4:E10,\"Yield\",J1:J2)"),
        n(9.5)
    );
    assert_eq!(
        worked(cells.clone(), "DAVERAGE(A4:E10,\"Yield\",L1:L2)"),
        e(ErrorValue::DivideByZero)
    );
    assert_eq!(
        worked(cells.clone(), "DAVERAGE(A4:E10,\"Yield\",M1:M2)"),
        n(10.0)
    );
    // A criteria range of its label row alone is no criteria.
    assert_eq!(
        worked(cells, "DAVERAGE(A4:E10,\"Yield\",J1:J1)"),
        e(ErrorValue::Value)
    );
}

#[test]
fn a_database_average_of_no_record_or_no_number_is_a_division_by_zero() {
    let mut cells = trees();
    cells.extend([text("H1", "Tree"), text("H2", "Oak")]);
    assert_eq!(
        worked(cells, "DAVERAGE(A4:E10,\"Yield\",H1:H2)"),
        e(ErrorValue::DivideByZero)
    );
    assert_eq!(
        worked(trees(), "DAVERAGE(A4:E10,\"Tree\",A1:B2)"),
        e(ErrorValue::DivideByZero)
    );
}

#[test]
fn a_database_that_is_no_reference_is_an_error() {
    assert_eq!(
        worked(trees(), "DAVERAGE(5,\"Yield\",A1:B2)"),
        e(ErrorValue::Value)
    );
    assert_eq!(
        worked(trees(), "DAVERAGE(A4:E10,\"Yield\",5)"),
        e(ErrorValue::Value)
    );
}

#[test]
fn a_function_over_an_array_formula_gives_an_array_for_the_functions_of_one_value() {
    let cells = vec![
        array("A1", "A1:B1", "ROUND({1.25,2.5},1)"),
        array("A2", "A2:B2", "MOD({7,-7},3)"),
        array("A3", "A3:B3", "MOD(-7,{3,-3})"),
        blank("B1"),
        blank("B2"),
        blank("B3"),
    ];
    let xlsx = one_sheet(cells);
    let book = Book::of(&xlsx).unwrap();
    let mut calculation = Calculation::new(&book, &Given::new());
    let read = |place: &str, work: &mut Calculation<'_>| work.value(0, at(place)).unwrap();
    assert_eq!(read("A1", &mut calculation), n(1.3));
    assert_eq!(read("B1", &mut calculation), n(2.5));
    assert_eq!(read("A2", &mut calculation), n(1.0));
    assert_eq!(read("B2", &mut calculation), n(2.0));
    assert_eq!(read("A3", &mut calculation), n(2.0));
    assert_eq!(read("B3", &mut calculation), n(-1.0));
}

#[test]
fn a_formula_of_a_cell_is_worked_out_before_a_function_with_criteria_reads_it() {
    let cells = vec![
        number("A1", "1"),
        number("A2", "2"),
        formula("A3", "A1+A2", None),
        number("B1", "10"),
        number("B2", "20"),
        number("B3", "30"),
    ];
    assert_eq!(worked(cells.clone(), "SUMIF(A1:A3,\">=3\",B1:B3)"), n(30.0));
    assert_eq!(
        worked(cells.clone(), "COUNTIFS(A1:A3,\">=2\",B1:B3,\">=20\")"),
        n(2.0)
    );
    assert_eq!(worked(cells, "SUM(A1:A3)"), n(6.0));
}

#[test]
fn the_table_holds_the_functions_of_sums_and_counts_with_the_arguments_their_sections_give() {
    let lines = [
        ("AVERAGE", 1, 255),
        ("COUNT", 1, 255),
        ("COUNTA", 1, 255),
        ("COUNTIF", 2, 2),
        ("COUNTIFS", 2, 254),
        ("DAVERAGE", 3, 3),
        ("MAX", 1, 255),
        ("MIN", 1, 255),
        ("MOD", 2, 2),
        ("ROUND", 2, 2),
        ("SUBTOTAL", 2, 255),
        ("SUM", 1, 255),
        ("SUMIF", 2, 3),
        ("SUMIFS", 3, 255),
    ];
    for (name, least, most) in lines {
        let found = function(name).unwrap();
        assert_eq!(*found.arguments.start(), least, "{name}");
        assert_eq!(*found.arguments.end(), most, "{name}");
        assert!(!found.volatile, "{name}");
        assert!(FUNCTIONS.iter().any(|line| line.name == name));
    }
}

#[test]
fn an_empty_cell_given_as_the_criterion_of_countif_sumif_and_sumifs_meets_no_cell() {
    let cells = vec![number("A1", "5"), blank("B1")];
    assert_eq!(worked(cells.clone(), "COUNTIF(A1:B1,B1)"), n(0.0));
    assert_eq!(worked(cells.clone(), "SUMIF(A1:B1,B1)"), n(0.0));
    assert_eq!(worked(cells.clone(), "SUMIFS(A1:B1,A1:B1,B1)"), n(0.0));
    assert_eq!(worked(cells, "COUNTIF(A1:B1,\"\")"), n(1.0));
}

#[test]
fn an_empty_cell_given_as_a_criterion_of_countifs_is_zero_as_the_section_states() {
    let pair = vec![number("A1", "5"), blank("B1")];
    assert_eq!(worked(pair, "COUNTIFS(A1:B1,B1)"), n(1.0));
    let columns = vec![
        text("C1", "x"),
        text("C2", "x"),
        blank("D1"),
        number("D2", "5"),
    ];
    assert_eq!(
        worked(columns.clone(), "COUNTIFS(C1:C2,\"x\",D1:D2,\"<1\")"),
        n(1.0)
    );
    assert_eq!(worked(columns, "COUNTIFS(C1:C2,\"x\",D1:D2,D1)"), n(1.0));
}

/// The doubles of the standard's value space, read from what the formulas write: A1 holds
/// 0.1 + 0.2 and B1 holds 0.3.
fn the_two_that_differ_in_the_last_digit() -> Vec<Cell> {
    vec![formula("A1", "0.1+0.2", None), number("B1", "0.3")]
}

#[test]
fn two_numbers_compare_as_doubles_and_not_as_15_digits() {
    let sum = 0.1_f64 + 0.2_f64;
    assert!(sum > 0.3_f64);
    let cells = the_two_that_differ_in_the_last_digit;
    assert_eq!(worked(cells(), "A1=B1"), Value::Boolean(false));
    assert_eq!(
        worked(cells(), "IF(A1=B1,\"OK\",\"Error\")"),
        Value::Text("Error".to_owned())
    );
    assert_eq!(worked(cells(), "A1>B1"), Value::Boolean(sum > 0.3_f64));
    assert_eq!(worked(Vec::new(), "0.3=0.3"), Value::Boolean(true));
}

#[test]
fn a_sum_and_a_difference_keep_the_exact_double_result() {
    let first = "0.35849056603773582".parse::<f64>().unwrap();
    let second = "0.64150943396226412".parse::<f64>().unwrap();
    let cells = || {
        vec![
            number("A1", "0.35849056603773582"),
            number("B1", "0.64150943396226412"),
        ]
    };
    let residue = 1.0_f64 - first - second;
    assert_eq!(worked(cells(), "100%-A1-B1"), n(residue));
    assert_ne!(residue, 0.0_f64);
    assert_eq!(worked(cells(), "MAX(1-A1-B1)"), n(residue));
    let excess = first + second - 1.0_f64;
    assert_eq!(worked(cells(), "MAX(A1+B1-1)"), n(excess));
}

#[test]
fn a_round_takes_the_double_given_and_not_its_15_digits() {
    assert_eq!(
        worked(Vec::new(), "ROUND(1*(1E-3+0.5-0.4-0.05-1E-3),1)"),
        n(0.0)
    );
    let first = 0.123_456_789_012_345_f64;
    let second = f64::from_bits(first.to_bits() + 1);
    assert_ne!(first, second);
    let cells = || {
        vec![
            number("A1", "0.123456789012345"),
            number("B1", "0.12345678901234501"),
        ]
    };
    let rounded_first = worked(cells(), "ROUND(A1,12)");
    let rounded_second = worked(cells(), "ROUND(B1,12)");
    assert_eq!(rounded_first, n(0.123_456_789_012_f64));
    assert_eq!(rounded_second, n(0.123_456_789_012_f64));
    assert_eq!(
        worked(cells(), "ROUND(A1,12)=ROUND(B1,12)"),
        Value::Boolean(true)
    );
}
