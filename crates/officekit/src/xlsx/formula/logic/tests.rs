use crate::xlsx::formula::fixture::{
    array, at, blank, boolean, error, formula, number, one_sheet, text, value_of, why_not,
};
use crate::xlsx::formula::{Book, Calculation, ErrorValue, FUNCTIONS, Given, Value, Why, function};
use officekit_markup::spreadsheet::Cell;

fn n(value: f64) -> Value {
    Value::Number(value)
}

fn t(value: &str) -> Value {
    Value::Text(value.to_owned())
}

fn b(value: bool) -> Value {
    Value::Boolean(value)
}

fn e(value: ErrorValue) -> Value {
    Value::Error(value)
}

/// `formula_text` worked out in a cell far from the data of a one-sheet workbook of `cells`.
fn worked(cells: Vec<Cell>, formula_text: &str) -> Value {
    let xlsx = one_sheet(cells);
    let book = Book::of(&xlsx).unwrap();
    value_of(formula_text, "Z99", &book)
}

/// Why `formula_text` is left in a one-sheet workbook of `cells`.
fn left(cells: Vec<Cell>, formula_text: &str) -> Why {
    let xlsx = one_sheet(cells);
    let book = Book::of(&xlsx).unwrap();
    why_not(formula_text, "Z99", &book)
}

/// The values of the cells `places` of the first sheet, each worked out by a calculation.
fn cells_of(cells: Vec<Cell>, places: &[&str]) -> Vec<Value> {
    let xlsx = one_sheet(cells);
    let book = Book::of(&xlsx).unwrap();
    let mut work = Calculation::new(&book, &Given::new());
    places
        .iter()
        .map(|place| work.value(0, at(place)).unwrap())
        .collect()
}

#[test]
fn a_choice_gives_the_branch_the_test_takes() {
    assert_eq!(worked(Vec::new(), "IF(TRUE,1,2)"), n(1.0));
    assert_eq!(worked(Vec::new(), "IF(FALSE,1,2)"), n(2.0));
}

#[test]
fn the_examples_of_the_if_section_give_their_results() {
    assert_eq!(worked(Vec::new(), "IF(10>5,\"Yes\",\"No\")"), t("Yes"));
    assert_eq!(worked(Vec::new(), "IF(10>5,\"Yes\")"), t("Yes"));
    assert_eq!(worked(Vec::new(), "IF(10>5,\"Yes\",)"), t("Yes"));
    assert_eq!(worked(Vec::new(), "IF(10<5,\"Yes\")"), b(false));
    assert_eq!(worked(Vec::new(), "IF(10<5,\"Yes\",)"), n(0.0));
    assert_eq!(worked(Vec::new(), "IF(10>5,,\"No\")"), n(0.0));
    assert_eq!(worked(Vec::new(), "IF(10>5,,)"), n(0.0));
    assert_eq!(worked(Vec::new(), "IF(10>5,\"Yes\",20)"), t("Yes"));
    assert_eq!(worked(Vec::new(), "IF(10<5,\"Yes\",20)"), n(20.0));
}

#[test]
fn a_branch_that_is_not_taken_is_not_worked_out() {
    let cells = vec![number("A1", "0"), number("B1", "10")];
    assert_eq!(worked(cells, "IF(A1=0,0,B1/A1)"), n(0.0));
    // The branch not taken reads the formula's own cell, a cycle if it were worked out.
    let xlsx = one_sheet(vec![number("B1", "5")]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(value_of("IF(TRUE,1,A1)", "A1", &book), n(1.0));
    assert_eq!(value_of("IF(FALSE,A1,2)", "A1", &book), n(2.0));
    assert_eq!(value_of("IF(TRUE,1,NOW())", "A1", &book), n(1.0));
    assert_eq!(value_of("IF(FALSE,NOW(),2)", "A1", &book), n(2.0));
    assert_eq!(why_not("IF(TRUE,NOW(),2)", "A1", &book), Why::NoMoment);
}

#[test]
fn a_branch_that_would_divide_by_zero_is_no_error_when_it_is_not_taken() {
    let xlsx = one_sheet(vec![number("A1", "0"), number("B1", "10")]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(value_of("IF(A1=0,0,B1/A1)", "C1", &book), n(0.0));
    assert_eq!(
        value_of("IF(A1=1,0,B1/A1)", "C1", &book),
        e(ErrorValue::DivideByZero)
    );
}

#[test]
fn a_test_is_converted_to_a_logical_value() {
    assert_eq!(worked(Vec::new(), "IF(1,\"a\",\"b\")"), t("a"));
    assert_eq!(worked(Vec::new(), "IF(0,\"a\",\"b\")"), t("b"));
    assert_eq!(worked(Vec::new(), "IF(-3,\"a\",\"b\")"), t("a"));
    assert_eq!(worked(Vec::new(), "IF(\"TRUE\",\"a\",\"b\")"), t("a"));
    assert_eq!(
        worked(Vec::new(), "IF(\"x\",\"a\",\"b\")"),
        e(ErrorValue::Value)
    );
    assert_eq!(
        worked(Vec::new(), "IF(1/0,\"a\",\"b\")"),
        e(ErrorValue::DivideByZero)
    );
    assert_eq!(worked(Vec::new(), "IF(A1,\"a\",\"b\")"), t("b"));
}

#[test]
fn a_branch_that_is_a_reference_gives_the_reference() {
    let cells = vec![
        number("A1", "1"),
        number("B1", "1"),
        number("B2", "2"),
        number("B3", "3"),
        number("C1", "10"),
        number("C2", "20"),
        number("C3", "30"),
    ];
    assert_eq!(worked(cells.clone(), "SUM(IF(A1,B1:B3,C1:C3))"), n(6.0));
    assert_eq!(worked(cells, "SUM(IF(A1=0,B1:B3,C1:C3))"), n(60.0));
}

#[test]
fn a_deep_nest_of_choices_is_worked_out() {
    let mut text = String::from("0");
    for level in 0_u32..20 {
        text = format!("IF({level}=19,{level},{text})");
    }
    assert_eq!(worked(Vec::new(), &text), n(19.0));
}

#[test]
fn an_error_is_trapped_by_the_function_that_takes_errors() {
    assert_eq!(worked(Vec::new(), "IFERROR(1/0,5)"), n(5.0));
    assert_eq!(worked(Vec::new(), "IFERROR(1,5)"), n(1.0));
    assert_eq!(worked(Vec::new(), "IFERROR(\"a\",5)"), t("a"));
    let cells = vec![number("A3", "55"), number("B3", "0")];
    assert_eq!(
        worked(cells, "IFERROR(A3/B3,\"Error in calculation\")"),
        t("Error in calculation")
    );
    assert_eq!(
        worked(vec![error("A1", "#N/A")], "IFERROR(A1,\"none\")"),
        t("none")
    );
    assert_eq!(
        worked(Vec::new(), "IFERROR(1/0,1/0)"),
        e(ErrorValue::DivideByZero)
    );
}

#[test]
fn the_second_argument_of_a_trap_is_worked_out_only_when_it_is_taken() {
    assert_eq!(worked(Vec::new(), "IFERROR(1,NOW())"), n(1.0));
    assert_eq!(left(Vec::new(), "IFERROR(1/0,NOW())"), Why::NoMoment);
}

#[test]
fn an_empty_cell_is_an_empty_string_to_a_trap() {
    assert_eq!(worked(Vec::new(), "IFERROR(A5,\"x\")"), t(""));
    assert_eq!(worked(vec![blank("A5")], "IFERROR(A5,\"x\")"), t(""));
    assert_eq!(worked(Vec::new(), "IFERROR(1/0,A5)"), t(""));
}

#[test]
fn a_trap_over_an_empty_cell_gives_the_empty_text_where_excel_stores_zero() {
    assert_eq!(worked(vec![blank("A1")], "IFERROR(A1,1)"), t(""));
    assert_eq!(
        worked(
            vec![text("B1", "x"), blank("C1")],
            "IFERROR(VLOOKUP(\"x\",B1:C2,2,FALSE),0)*5"
        ),
        e(ErrorValue::Value)
    );
    assert_eq!(worked(vec![blank("A1")], "IFERROR(1/0,A1)"), t(""));
}

#[test]
fn an_unknown_function_inside_a_trap_leaves_the_whole_formula() {
    assert_eq!(
        left(Vec::new(), "IFERROR(XIRR(A1),0)"),
        Why::UnknownFunction("XIRR".to_owned())
    );
    assert_eq!(
        left(Vec::new(), "IFERROR(1,XIRR(A1))"),
        Why::UnknownFunction("XIRR".to_owned())
    );
}

#[test]
fn the_examples_of_the_and_section_give_their_results() {
    assert_eq!(worked(Vec::new(), "AND(TRUE)"), b(true));
    assert_eq!(worked(Vec::new(), "AND(TRUE,FALSE)"), b(false));
    assert_eq!(worked(Vec::new(), "AND(10>5,3=1+2,5)"), b(true));
    let cells = vec![boolean("E6", true), number("F6", "10")];
    assert_eq!(worked(cells, "AND({10,5,6,7},TRUE,E6:F6)"), b(true));
}

#[test]
fn the_examples_of_the_or_section_give_their_results() {
    assert_eq!(worked(Vec::new(), "OR(TRUE)"), b(true));
    assert_eq!(worked(Vec::new(), "OR(FALSE,FALSE)"), b(false));
    assert_eq!(worked(Vec::new(), "OR(10=5,3=1+2,0)"), b(true));
    let cells = vec![boolean("E6", false), number("F6", "0")];
    assert_eq!(worked(cells, "OR({10,5,6,7},TRUE,E6:F6)"), b(true));
}

#[test]
fn text_and_empty_cells_of_a_range_are_ignored_by_and_and_or() {
    let cells = vec![
        text("A1", "x"),
        blank("A2"),
        boolean("A3", true),
        number("A4", "0"),
    ];
    assert_eq!(worked(cells.clone(), "AND(A1:A3)"), b(true));
    assert_eq!(worked(cells.clone(), "AND(A1:A4)"), b(false));
    assert_eq!(worked(cells.clone(), "OR(A1:A2,A4)"), b(false));
    assert_eq!(worked(cells, "OR(A1:A3)"), b(true));
}

#[test]
fn and_and_or_with_no_logical_value_found_are_an_error() {
    let cells = vec![text("A1", "x"), blank("A2")];
    assert_eq!(worked(cells.clone(), "AND(A1:A3)"), e(ErrorValue::Value));
    assert_eq!(worked(cells, "OR(A1:A3)"), e(ErrorValue::Value));
    assert_eq!(
        worked(Vec::new(), "AND({\"a\",\"b\"})"),
        e(ErrorValue::Value)
    );
}

#[test]
fn a_value_written_in_and_or_or_is_converted_and_a_text_that_is_no_logical_value_is_an_error() {
    assert_eq!(worked(Vec::new(), "AND(\"true\")"), b(true));
    assert_eq!(worked(Vec::new(), "OR(\"FALSE\")"), b(false));
    assert_eq!(worked(Vec::new(), "AND(\"x\")"), e(ErrorValue::Value));
    assert_eq!(worked(Vec::new(), "OR(\"x\",TRUE)"), b(true));
}

#[test]
fn a_text_written_in_and_or_or_that_is_no_logical_value_is_left_out() {
    assert_eq!(worked(Vec::new(), "AND(TRUE,\"0\")"), b(true));
    assert_eq!(
        worked(Vec::new(), "AND(TRUE,\"0\",#REF!)"),
        e(ErrorValue::Reference)
    );
    assert_eq!(
        worked(Vec::new(), "OR(TRUE,\"0\",#REF!)"),
        e(ErrorValue::Reference)
    );
    assert_eq!(worked(Vec::new(), "AND(\"0\")"), e(ErrorValue::Value));
    assert_eq!(worked(Vec::new(), "OR(\"x\")"), e(ErrorValue::Value));
    assert_eq!(worked(Vec::new(), "AND(\"TRUE\",1)"), b(true));
}

#[test]
fn every_argument_of_and_and_or_is_worked_out_and_an_error_is_the_result() {
    assert_eq!(
        worked(Vec::new(), "AND(FALSE,1/0)"),
        e(ErrorValue::DivideByZero)
    );
    assert_eq!(
        worked(Vec::new(), "OR(TRUE,1/0)"),
        e(ErrorValue::DivideByZero)
    );
    assert_eq!(left(Vec::new(), "AND(FALSE,NOW())"), Why::NoMoment);
    assert_eq!(left(Vec::new(), "OR(TRUE,NOW())"), Why::NoMoment);
    assert_eq!(
        worked(vec![error("A1", "#N/A")], "OR(TRUE,A1:A2)"),
        e(ErrorValue::NotAvailable)
    );
}

#[test]
fn the_examples_of_the_not_section_give_their_results() {
    assert_eq!(worked(Vec::new(), "NOT(TRUE)"), b(false));
    assert_eq!(worked(Vec::new(), "NOT(FALSE)"), b(true));
    assert_eq!(worked(Vec::new(), "NOT(10>5)"), b(false));
    assert_eq!(worked(Vec::new(), "NOT(16.567)"), b(false));
}

#[test]
fn a_negation_is_converted_and_an_error_is_the_error() {
    assert_eq!(worked(Vec::new(), "NOT(0)"), b(true));
    assert_eq!(worked(Vec::new(), "NOT(\"x\")"), e(ErrorValue::Value));
    assert_eq!(worked(Vec::new(), "NOT(1/0)"), e(ErrorValue::DivideByZero));
    assert_eq!(worked(Vec::new(), "NOT(\"false\")"), b(true));
}

#[test]
fn the_examples_of_the_isnumber_section_give_their_results() {
    assert_eq!(worked(Vec::new(), "ISNUMBER(10.56)"), b(true));
    assert_eq!(worked(vec![text("A10", "ABC")], "ISNUMBER(A10)"), b(false));
    assert_eq!(worked(Vec::new(), "ISNUMBER({1,\"ABC\"})"), b(true));
    assert_eq!(worked(Vec::new(), "ISNUMBER({\"ABC\",1})"), b(false));
}

#[test]
fn a_number_is_the_only_kind_that_is_a_number() {
    assert_eq!(worked(Vec::new(), "ISNUMBER(\"5\")"), b(false));
    assert_eq!(worked(vec![text("A1", "5")], "ISNUMBER(A1)"), b(false));
    assert_eq!(worked(Vec::new(), "ISNUMBER(TRUE)"), b(false));
    assert_eq!(worked(Vec::new(), "ISNUMBER(1/0)"), b(false));
    assert_eq!(worked(vec![error("A1", "#N/A")], "ISNUMBER(A1)"), b(false));
    assert_eq!(worked(vec![number("A1", "5")], "ISNUMBER(A1)"), b(true));
    assert_eq!(worked(Vec::new(), "ISNUMBER(A1)"), b(false));
}

#[test]
fn the_examples_of_the_isblank_section_give_their_results() {
    assert_eq!(worked(Vec::new(), "ISBLANK(A10)"), b(true));
    assert_eq!(worked(vec![number("A10", "123")], "ISBLANK(A10)"), b(false));
}

#[test]
fn only_a_reference_to_a_cell_that_holds_nothing_is_blank() {
    assert_eq!(worked(vec![blank("A1")], "ISBLANK(A1)"), b(true));
    assert_eq!(worked(vec![text("A1", "")], "ISBLANK(A1)"), b(false));
    assert_eq!(
        worked(vec![formula("A1", "\"\"", None)], "ISBLANK(A1)"),
        b(false)
    );
    assert_eq!(worked(vec![error("A1", "#N/A")], "ISBLANK(A1)"), b(false));
    assert_eq!(worked(Vec::new(), "ISBLANK(\"\")"), b(false));
    assert_eq!(worked(Vec::new(), "ISBLANK(5)"), b(false));
    assert_eq!(worked(Vec::new(), "ISBLANK(1/0)"), b(false));
    assert_eq!(worked(Vec::new(), "ISBLANK(A1:A2)"), b(false));
}

#[test]
fn a_formula_that_reads_a_blank_and_one_that_reads_an_empty_text_differ() {
    let cells = vec![formula("A1", "\"\"", None), formula("A2", "B9", None)];
    let found = cells_of(cells, &["A1", "A2"]);
    assert_eq!(found, [t(""), n(0.0)]);
}

#[test]
fn a_sample_of_the_functions_together_gives_the_values_the_formulas_say() {
    let cells = vec![number("A1", "0"), number("B1", "10")];
    assert_eq!(worked(cells.clone(), "IF(A1=0,0,B1/A1)"), n(0.0));
    assert_eq!(worked(cells.clone(), "IFERROR(B1/A1,\"none\")"), t("none"));
    assert_eq!(worked(cells, "AND(B1>5,NOT(ISBLANK(A1)))"), b(true));
}

#[test]
fn an_array_formula_gives_an_array_for_a_function_of_one_value() {
    let cells = vec![
        array("A1", "A1:B1", "NOT({TRUE,0})"),
        array("A2", "A2:B2", "ISNUMBER({1,\"a\"})"),
        array("A3", "A3:B3", "IF({TRUE,FALSE},\"yes\",\"no\")"),
        array("A4", "A4:B4", "IFERROR({1,#DIV/0!},\"bad\")"),
        number("D1", "7"),
        text("E1", "x"),
        array("A5", "A5:B5", "ISBLANK(D1:E2)"),
        array("A6", "A6:B6", "ISNUMBER(D1:E1)"),
        array("A7", "A7:B7", "NOT(D1:E1)"),
        blank("B1"),
        blank("B2"),
        blank("B3"),
        blank("B4"),
        blank("B5"),
        blank("B6"),
        blank("B7"),
    ];
    let found = cells_of(
        cells,
        &[
            "A1", "B1", "A2", "B2", "A3", "B3", "A4", "B4", "A5", "B5", "A6", "B6", "A7", "B7",
        ],
    );
    assert_eq!(
        found,
        [
            b(false),
            b(true),
            b(true),
            b(false),
            t("yes"),
            t("no"),
            n(1.0),
            t("bad"),
            b(false),
            b(false),
            b(true),
            b(false),
            b(false),
            e(ErrorValue::Value),
        ]
    );
}

#[test]
fn an_if_with_an_array_test_evaluates_both_branches_and_picks_by_element() {
    let cells = vec![
        array("A1", "A1:C1", "IF({1,0,1},{10,20,30},{-1,-2,-3})"),
        array("A2", "A2:B2", "IF({TRUE,FALSE},\"x\")"),
        array("A3", "A3:B3", "IF({TRUE,FALSE},,\"y\")"),
        blank("B1"),
        blank("C1"),
        blank("B2"),
        blank("B3"),
    ];
    let found = cells_of(cells, &["A1", "B1", "C1", "A2", "B2", "A3", "B3"]);
    assert_eq!(
        found,
        [n(10.0), n(-2.0), n(30.0), t("x"), b(false), n(0.0), t("y")]
    );
}

#[test]
fn an_error_of_an_element_of_the_test_array_is_the_element() {
    let cells = vec![array("A1", "A1:B1", "IF({TRUE,#N/A},1,2)"), blank("B1")];
    let found = cells_of(cells, &["A1", "B1"]);
    assert_eq!(found, [n(1.0), e(ErrorValue::NotAvailable)]);
}

#[test]
fn the_table_holds_the_functions_of_logic_and_tests_with_the_arguments_their_sections_give() {
    let lines = [
        ("AND", 1, 255),
        ("IF", 2, 3),
        ("IFERROR", 2, 2),
        ("ISBLANK", 1, 1),
        ("ISNUMBER", 1, 1),
        ("NOT", 1, 1),
        ("OR", 1, 255),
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
fn a_function_of_one_value_reads_a_whole_column_as_the_rows_of_its_array_formula() {
    let mut cells = vec![array("B1", "B1:B10", "LEN(A:A)")];
    for row in 1..=10_u32 {
        cells.push(text(
            &format!("A{row}"),
            &"x".repeat(usize::try_from(row).unwrap()),
        ));
        if row > 1 {
            cells.push(blank(&format!("B{row}")));
        }
    }
    let names: Vec<String> = (1..=10_u32).map(|row| format!("B{row}")).collect();
    let places: Vec<&str> = names.iter().map(String::as_str).collect();
    let expected: Vec<Value> = (1..=10_u32).map(|row| n(f64::from(row))).collect();
    assert_eq!(cells_of(cells, &places), expected);
}

#[test]
fn a_function_of_one_value_reads_columns_as_an_array_of_the_formula_s_shape() {
    let mut cells = vec![array("E1", "E1:G10", "LEN(A:C)")];
    let mut names = Vec::new();
    for row in 1..=10_u32 {
        cells.push(text(&format!("A{row}"), "ab"));
        for column in ["E", "F", "G"] {
            names.push(format!("{column}{row}"));
            if (column, row) != ("E", 1) {
                cells.push(blank(&format!("{column}{row}")));
            }
        }
    }
    cells.push(text("C10", "abc"));
    let places: Vec<&str> = names.iter().map(String::as_str).collect();
    let expected: Vec<Value> = (1..=10_u32)
        .flat_map(|row| {
            let third = if row == 10 { 3.0_f64 } else { 0.0_f64 };
            [n(2.0), n(0.0), n(third)]
        })
        .collect();
    assert_eq!(cells_of(cells, &places), expected);
}

#[test]
fn a_negation_reads_the_cells_of_a_reference_as_an_array() {
    let cells = vec![
        array("B1", "B1:B3", "NOT(A1:A3)"),
        boolean("A1", true),
        boolean("A2", false),
        number("A3", "0"),
        blank("B2"),
        blank("B3"),
    ];
    let found = cells_of(cells, &["B1", "B2", "B3"]);
    assert_eq!(found, [b(false), b(true), b(true)]);
}

#[test]
fn a_formula_whose_result_is_an_empty_cell_is_zero_to_the_formulas_that_read_it() {
    let cells = |formula_text: &str| {
        cells_of(
            vec![
                formula("B1", "A1", None),
                number("C1", "2"),
                formula("D1", formula_text, None),
            ],
            &["D1"],
        )
    };
    assert_eq!(cells("AVERAGE(B1,C1)"), [n(1.0)]);
    assert_eq!(cells("LEN(B1)"), [n(1.0)]);
    assert_eq!(cells("AVERAGE(B1)"), [n(0.0)]);
}

#[test]
fn an_if_and_an_index_that_reach_an_empty_cell_give_zero() {
    let found = cells_of(
        vec![
            formula("B1", "IF(TRUE,A1)", None),
            formula("C1", "INDEX(A1:A2,1)", None),
            number("D1", "4"),
            formula("E1", "AVERAGE(B1,C1,D1)", None),
        ],
        &["E1"],
    );
    assert_eq!(found, [n(4.0 / 3.0)]);
}
