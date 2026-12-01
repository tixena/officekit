use crate::xlsx::formula::fixture::{
    array, at, blank, error, formula, number, one_sheet, text, value_of,
};
use crate::xlsx::formula::{Book, Calculation, ErrorValue, FUNCTIONS, Given, Value, function};
use officekit_markup::spreadsheet::Cell;

fn n(value: f64) -> Value {
    Value::Number(value)
}

fn t(value: &str) -> Value {
    Value::Text(value.to_owned())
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
fn the_examples_of_the_concatenate_section_give_their_results() {
    assert_eq!(worked(Vec::new(), "CONCATENATE(\"text\")"), t("text"));
    assert_eq!(
        worked(
            vec![number("A10", "43")],
            "CONCATENATE(\"The total is \",A10,\" units\")"
        ),
        t("The total is 43 units")
    );
    assert_eq!(
        worked(Vec::new(), "CONCATENATE(3,\" + \",4,\" = \",3+4)"),
        t("3 + 4 = 7")
    );
}

#[test]
fn joined_values_are_read_as_text() {
    assert_eq!(
        worked(Vec::new(), "CONCATENATE(\"Q\",1,\"-\",TRUE)"),
        t("Q1-TRUE")
    );
    assert_eq!(worked(Vec::new(), "CONCATENATE(\"a\",B1,\"b\")"), t("ab"));
    assert_eq!(worked(Vec::new(), "CONCATENATE(1.5,FALSE)"), t("1.5FALSE"));
    assert_eq!(worked(Vec::new(), "CONCATENATE(,\"a\")"), t("a"));
}

#[test]
fn an_error_among_the_joined_values_is_the_result() {
    assert_eq!(
        worked(Vec::new(), "CONCATENATE(\"a\",#N/A,\"b\")"),
        e(ErrorValue::NotAvailable)
    );
    assert_eq!(
        worked(vec![error("A1", "#REF!")], "CONCATENATE(A1,1/0)"),
        e(ErrorValue::Reference)
    );
}

#[test]
fn a_reference_of_several_cells_is_one_value_of_it() {
    let cells = vec![text("A1", "a"), text("A2", "b"), text("A3", "c")];
    let xlsx = one_sheet(cells);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(value_of("CONCATENATE(A1:A3,\"!\")", "C2", &book), t("b!"));
    assert_eq!(value_of("CONCATENATE(A1:A3,\"!\")", "C3", &book), t("c!"));
    assert_eq!(
        value_of("CONCATENATE(A1:A3)", "C9", &book),
        e(ErrorValue::Value)
    );
}

#[test]
fn the_examples_of_the_len_section_give_their_results() {
    assert_eq!(worked(Vec::new(), "LEN(\"abc\")"), n(3.0));
    assert_eq!(worked(vec![text("A10", "abc")], "LEN(A10)"), n(3.0));
}

#[test]
fn a_length_is_the_number_of_utf_16_units_of_the_text() {
    assert_eq!(worked(Vec::new(), "LEN(\"\")"), n(0.0));
    assert_eq!(worked(Vec::new(), "LEN(A1)"), n(0.0));
    assert_eq!(worked(Vec::new(), "LEN(12345)"), n(5.0));
    assert_eq!(worked(Vec::new(), "LEN(1.5)"), n(3.0));
    assert_eq!(worked(Vec::new(), "LEN(TRUE)"), n(4.0));
    assert_eq!(worked(Vec::new(), "LEN(\"\u{1F600}\")"), n(2.0));
    assert_eq!(worked(Vec::new(), "LEN(\"a\u{e9}\u{4e2d}\")"), n(3.0));
    assert_eq!(worked(Vec::new(), "LEN(1/0)"), e(ErrorValue::DivideByZero));
}

#[test]
fn the_examples_of_the_left_section_give_their_results() {
    assert_eq!(worked(Vec::new(), "LEFT(\"abcdef\",2)"), t("ab"));
    assert_eq!(
        worked(vec![text("A10", "xyz123")], "LEFT(A10,4)"),
        t("xyz1")
    );
}

#[test]
fn the_examples_of_the_right_section_give_their_results() {
    assert_eq!(worked(Vec::new(), "RIGHT(\"abcdef\",2)"), t("ef"));
    assert_eq!(
        worked(vec![text("A10", "xyz123")], "RIGHT(A10,4)"),
        t("z123")
    );
}

#[test]
fn the_left_most_characters_follow_the_count() {
    assert_eq!(worked(Vec::new(), "LEFT(\"abc\")"), t("a"));
    assert_eq!(worked(Vec::new(), "LEFT(\"abc\",0)"), t(""));
    assert_eq!(worked(Vec::new(), "LEFT(\"abc\",3)"), t("abc"));
    assert_eq!(worked(Vec::new(), "LEFT(\"abc\",10)"), t("abc"));
    assert_eq!(worked(Vec::new(), "LEFT(\"abc\",2.9)"), t("ab"));
    assert_eq!(worked(Vec::new(), "LEFT(\"abc\",)"), t(""));
    assert_eq!(worked(Vec::new(), "LEFT(\"abc\",1E+300)"), t("abc"));
    assert_eq!(worked(Vec::new(), "LEFT(\"abc\",-1)"), e(ErrorValue::Value));
    assert_eq!(
        worked(Vec::new(), "LEFT(\"abc\",\"x\")"),
        e(ErrorValue::Value)
    );
    assert_eq!(worked(Vec::new(), "LEFT(12345,2)"), t("12"));
    assert_eq!(
        worked(Vec::new(), "LEFT(1/0,2)"),
        e(ErrorValue::DivideByZero)
    );
}

#[test]
fn the_right_most_characters_follow_the_count() {
    assert_eq!(worked(Vec::new(), "RIGHT(\"abc\")"), t("c"));
    assert_eq!(worked(Vec::new(), "RIGHT(\"abc\",0)"), t(""));
    assert_eq!(worked(Vec::new(), "RIGHT(\"abc\",3)"), t("abc"));
    assert_eq!(worked(Vec::new(), "RIGHT(\"abc\",10)"), t("abc"));
    assert_eq!(worked(Vec::new(), "RIGHT(\"abc\",2.9)"), t("bc"));
    assert_eq!(
        worked(Vec::new(), "RIGHT(\"abc\",-1)"),
        e(ErrorValue::Value)
    );
    assert_eq!(worked(Vec::new(), "RIGHT(12345,2)"), t("45"));
}

#[test]
fn a_cut_inside_a_character_of_two_units_gives_the_whole_character() {
    let emoji = "\u{1F600}";
    assert_eq!(
        worked(Vec::new(), &format!("LEFT(\"{emoji}\",1)")),
        t(emoji)
    );
    assert_eq!(
        worked(Vec::new(), &format!("RIGHT(\"{emoji}\",1)")),
        t(emoji)
    );
    assert_eq!(
        worked(Vec::new(), &format!("LEFT(\"a{emoji}b\",2)")),
        t(&format!("a{emoji}"))
    );
    assert_eq!(
        worked(Vec::new(), &format!("RIGHT(\"{emoji}a\",2)")),
        t(&format!("{emoji}a"))
    );
    assert_eq!(worked(Vec::new(), &format!("LEFT(\"a{emoji}\",1)")), t("a"));
}

#[test]
fn the_parts_of_a_text_join_back() {
    assert_eq!(
        worked(Vec::new(), "LEFT(\"invoice\",3)&RIGHT(\"invoice\",2)"),
        t("invce")
    );
}

#[test]
fn each_function_is_worked_out_for_each_element_of_an_array_in_an_array_formula() {
    let cells = vec![
        array("A1", "A1:B1", "LEN({\"a\",\"bc\"})"),
        array("A2", "A2:B2", "LEFT({\"abc\",\"de\"},{1,2})"),
        array("A3", "A3:B3", "RIGHT({\"abc\",\"de\"},1)"),
        array("A4", "A4:B4", "CONCATENATE({\"a\",\"b\"},1)"),
        text("D1", "xy"),
        number("E1", "100"),
        array("A5", "A5:B5", "LEN(D1:E2)"),
        blank("B1"),
        blank("B2"),
        blank("B3"),
        blank("B4"),
        blank("B5"),
    ];
    let found = cells_of(
        cells,
        &["A1", "B1", "A2", "B2", "A3", "B3", "A4", "B4", "A5", "B5"],
    );
    assert_eq!(
        found,
        [
            n(1.0),
            n(2.0),
            t("a"),
            t("de"),
            t("c"),
            t("e"),
            t("a1"),
            t("b1"),
            n(2.0),
            n(3.0),
        ]
    );
}

#[test]
fn an_array_outside_an_array_formula_is_its_first_element() {
    assert_eq!(worked(Vec::new(), "LEN({\"a\",\"bc\"})"), n(1.0));
    assert_eq!(worked(vec![blank("A1")], "LEN(A1)"), n(0.0));
}

#[test]
fn the_table_holds_the_functions_of_text_with_the_arguments_their_sections_give() {
    let lines = [
        ("CONCATENATE", 1, 255),
        ("LEFT", 1, 2),
        ("LEN", 1, 1),
        ("RIGHT", 1, 2),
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
fn a_number_joined_or_measured_is_its_text_of_15_digits() {
    let cells = || vec![formula("A1", "0.2-0.00000000000000004", None)];
    assert_eq!(worked(cells(), "100*A1&\"%\""), t("20%"));
    assert_eq!(worked(Vec::new(), "(0.1+0.2)&\"\""), t("0.3"));
    assert_eq!(worked(Vec::new(), "(1/3)&\"\""), t("0.333333333333333"));
    assert_eq!(worked(Vec::new(), "1E21&\"\""), t("1E+21"));
    assert_eq!(worked(Vec::new(), "1.5E-7&\"\""), t("1.5E-07"));
    assert_eq!(worked(Vec::new(), "LEN(1/3)"), n(17.0));
    assert_eq!(worked(Vec::new(), "LEFT(1/3,4)"), t("0.33"));
}
