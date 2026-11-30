use super::{Criterion, wildcard};
use crate::xlsx::formula::{ErrorValue, Value};

fn text(written: &str) -> Value {
    Value::Text(written.to_owned())
}

/// How many of `values` hold the criterion `written`.
fn counted(written: &str, values: &[Value]) -> usize {
    let criterion = Criterion::of(&text(written));
    values.iter().filter(|value| criterion.holds(value)).count()
}

#[test]
fn an_asterisk_matches_any_run_of_characters() {
    assert!(wildcard("a*", "a"));
    assert!(wildcard("a*", "apples"));
    assert!(!wildcard("a*", "banana"));
    assert!(wildcard("*l*", "melons"));
    assert!(wildcard("*", ""));
    assert!(wildcard("a*b*c", "aXbYbZc"));
    assert!(!wildcard("a*b*c", "aXbYbZ"));
}

#[test]
fn a_question_mark_matches_one_character() {
    assert!(wildcard("a?c", "abc"));
    assert!(wildcard("a?c", "a?c"));
    assert!(!wildcard("a?c", "ac"));
    assert!(!wildcard("a?c", "abbc"));
}

#[test]
fn a_tilde_makes_a_wildcard_or_a_tilde_the_character_itself() {
    assert!(wildcard("~*", "*"));
    assert!(!wildcard("~*", "x"));
    assert!(wildcard("fy06~?", "fy06?"));
    assert!(!wildcard("fy06~?", "fy061"));
    assert!(wildcard("a~~b", "a~b"));
    // A tilde before any other character, and at the end, is a tilde.
    assert!(wildcard("a~b", "a~b"));
    assert!(wildcard("a~", "a~"));
    assert!(!wildcard("a~b", "ab"));
}

#[test]
fn a_pattern_matches_without_regard_to_case() {
    assert!(wildcard("APPLE*", "apples"));
    assert!(wildcard("x", "X"));
    assert!(wildcard("\u{c4}*", "\u{e4}rger"));
}

#[test]
fn the_examples_of_countif_count_as_the_section_says() {
    // Section 18.17.7.55: "Given that A2, B2, C2, and D2, respectively, contain the values apples,
    // oranges, grapes, and melons".
    let fruit = [
        text("apples"),
        text("oranges"),
        text("grapes"),
        text("melons"),
    ];
    assert_eq!(counted("*es", &fruit), 3);
    assert_eq!(counted("??a*", &fruit), 2);
    assert_eq!(counted("*l*", &fruit), 2);
    // "Given that A1, B1, C1, and D1, respectively, contain the values 3, 10, 7, and 10". The
    // section gives 30 for ">5", which three of the four values are.
    let numbers = [
        Value::Number(3.0),
        Value::Number(10.0),
        Value::Number(7.0),
        Value::Number(10.0),
    ];
    assert_eq!(counted("=10", &numbers), 2);
    assert_eq!(counted(">5", &numbers), 3);
    assert_eq!(counted("<>10", &numbers), 2);
}

#[test]
fn an_operator_before_a_number_compares_numbers() {
    let criterion = Criterion::of(&text(">=10"));
    assert!(criterion.holds(&Value::Number(10.0)));
    assert!(criterion.holds(&Value::Number(10.5)));
    assert!(!criterion.holds(&Value::Number(9.0)));
    assert!(!criterion.holds(&text("12")));
    assert!(!criterion.holds(&Value::Blank));
    assert!(Criterion::of(&text("< 2.5e1")).holds(&Value::Number(24.0)));
    assert!(Criterion::of(&text("<=-1")).holds(&Value::Number(-1.0)));
}

#[test]
fn not_equal_holds_for_every_value_equal_does_not() {
    let criterion = Criterion::of(&text("<>x"));
    assert!(!criterion.holds(&text("x")));
    assert!(!criterion.holds(&text("X")));
    assert!(criterion.holds(&text("y")));
    assert!(criterion.holds(&Value::Number(1.0)));
    assert!(criterion.holds(&Value::Blank));
}

#[test]
fn a_value_alone_is_matched_by_equality() {
    let criterion = Criterion::of(&text("x"));
    assert!(criterion.holds(&text("X")));
    assert!(!criterion.holds(&text("xx")));
    assert!(!criterion.holds(&Value::Blank));
    let number = Criterion::of(&Value::Number(10.0));
    assert!(number.holds(&Value::Number(10.0)));
    assert!(!number.holds(&text("10")));
    assert!(Criterion::of(&text("10")).holds(&Value::Number(10.0)));
    assert!(Criterion::of(&Value::Boolean(true)).holds(&Value::Boolean(true)));
    assert!(Criterion::of(&text("true")).holds(&Value::Boolean(true)));
    assert!(!Criterion::of(&Value::Boolean(true)).holds(&Value::Number(1.0)));
    assert!(Criterion::of(&text("#N/A")).holds(&Value::Error(ErrorValue::NotAvailable)));
}

#[test]
fn text_is_put_in_order_without_wildcards_and_without_regard_to_case() {
    let criterion = Criterion::of(&text(">b"));
    assert!(criterion.holds(&text("C")));
    assert!(!criterion.holds(&text("a")));
    assert!(!criterion.holds(&Value::Number(5.0)));
    assert!(!Criterion::of(&text("<a*")).holds(&text("a*")));
}

#[test]
fn an_empty_criterion_matches_a_blank_and_an_empty_text() {
    for written in ["", "="] {
        let criterion = Criterion::of(&text(written));
        assert!(criterion.holds(&Value::Blank));
        assert!(criterion.holds(&text("")));
        assert!(!criterion.holds(&text("a")));
        assert!(!criterion.holds(&Value::Number(0.0)));
    }
    assert!(Criterion::of(&Value::Blank).holds(&Value::Blank));
    let filled = Criterion::of(&text("<>"));
    assert!(!filled.holds(&Value::Blank));
    assert!(filled.holds(&Value::Number(0.0)));
}
