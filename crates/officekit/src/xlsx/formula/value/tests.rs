use core::cmp::Ordering;

use super::{
    Array, ErrorValue, Operand, Value, compare, first, infix, infix_operands, logical, number,
    postfix, postfix_operand, prefix, prefix_operand, single, text,
};
use crate::xlsx::formula::{Infix, Postfix, Prefix, Reference, References, Sheets};
use crate::xlsx::reference::{Absolute, Area, CellReference};

fn refs(areas: Vec<Area>) -> References {
    References::new(
        areas
            .into_iter()
            .map(|area| Reference::new(area, Absolute::default(), Sheets::Own))
            .collect(),
    )
}

fn array(columns: usize, values: Vec<Value>) -> Array {
    Array::new(columns, values).unwrap()
}

fn error(value: ErrorValue) -> Value {
    Value::Error(value)
}

fn logic(value: bool) -> Value {
    Value::Boolean(value)
}

fn num(value: f64) -> Value {
    Value::Number(value)
}

fn words(value: &str) -> Value {
    Value::Text(value.to_owned())
}

#[test]
fn arithmetic_converts_and_computes() {
    let cases = [
        (Infix::Add, 400.0_f64, 600.0_f64, 1000.0_f64),
        (Infix::Subtract, 400.0_f64, 600.0_f64, -200.0_f64),
        (Infix::Multiply, 1.5_f64, 4.0_f64, 6.0_f64),
        (Infix::Divide, 7.0_f64, 2.0_f64, 3.5_f64),
        (Infix::Power, 2.0_f64, 10.0_f64, 1024.0_f64),
        (Infix::Power, 4.0_f64, 0.5_f64, 2.0_f64),
        (Infix::Power, -2.0_f64, 3.0_f64, -8.0_f64),
        (Infix::Power, 2.0_f64, -1.0_f64, 0.5_f64),
        (Infix::Power, 0.0_f64, 3.0_f64, 0.0_f64),
    ];
    for (operator, left, right, expected) in cases {
        assert_eq!(
            infix(operator, &num(left), &num(right)),
            num(expected),
            "{left} {} {right}",
            operator.text()
        );
    }
    assert_eq!(prefix(Prefix::Minus, &num(2.0_f64)), num(-2.0_f64));
    assert_eq!(prefix(Prefix::Minus, &words("3")), num(-3.0_f64));
    assert_eq!(prefix(Prefix::Plus, &words("abc")), words("abc"));
    assert_eq!(prefix(Prefix::Plus, &Value::Blank), Value::Blank);
    assert_eq!(
        prefix(Prefix::Minus, &words("abc")),
        error(ErrorValue::Value)
    );
}

#[test]
fn a_percent_divides_by_one_hundred() {
    assert_eq!(postfix(Postfix::Percent, &num(50.0_f64)), num(0.5_f64));
    assert_eq!(postfix(Postfix::Percent, &words("200")), num(2.0_f64));
    assert_eq!(postfix(Postfix::Percent, &logic(true)), num(0.01_f64));
    assert_eq!(
        postfix(Postfix::Percent, &words("x")),
        error(ErrorValue::Value)
    );
    assert_eq!(
        postfix(Postfix::Percent, &error(ErrorValue::Null)),
        error(ErrorValue::Null)
    );
}

#[test]
fn text_is_read_as_a_number_by_the_lexical_form() {
    assert_eq!(
        infix(Infix::Add, &words("12"), &num(1.0_f64)),
        num(13.0_f64)
    );
    assert_eq!(
        infix(Infix::Add, &words(" 1e2 "), &num(0.0_f64)),
        num(100.0_f64)
    );
    assert_eq!(
        infix(Infix::Add, &words("abc"), &num(1.0_f64)),
        error(ErrorValue::Value)
    );
    let cases = [
        ("12", Some(12.0_f64)),
        ("+12", Some(12.0_f64)),
        ("-12", Some(-12.0_f64)),
        ("1.5", Some(1.5_f64)),
        (".5", Some(0.5_f64)),
        ("5.", Some(5.0_f64)),
        ("1E4", Some(10000.0_f64)),
        ("12.78e-2", Some(0.1278_f64)),
        ("1267.43233E+2", Some(126_743.233_f64)),
        ("\t 7 \n", Some(7.0_f64)),
        ("-0", Some(-0.0_f64)),
        ("", None),
        (" ", None),
        (".", None),
        ("+", None),
        ("e5", None),
        ("1e", None),
        ("1e+", None),
        ("1e5.5", None),
        ("1.2.3", None),
        ("1 2", None),
        ("--1", None),
        ("0x10", None),
        ("inf", None),
        ("NaN", None),
        ("1,5", None),
        ("1,000", None),
        ("$5", None),
        ("50%", None),
        ("2024-01-31", None),
        ("1e999", None),
    ];
    for (input, expected) in cases {
        assert_eq!(number(&words(input)).ok(), expected, "{input:?}");
    }
    assert_eq!(number(&words("zero")), Err(ErrorValue::Value));
}

#[test]
fn a_logical_value_and_a_blank_are_numbers() {
    assert_eq!(infix(Infix::Add, &logic(true), &num(1.0_f64)), num(2.0_f64));
    assert_eq!(
        infix(Infix::Add, &logic(false), &num(1.0_f64)),
        num(1.0_f64)
    );
    assert_eq!(
        infix(Infix::Add, &Value::Blank, &num(1.0_f64)),
        num(1.0_f64)
    );
    assert_eq!(number(&Value::Blank), Ok(0.0_f64));
    assert_eq!(number(&logic(true)), Ok(1.0_f64));
    assert_eq!(number(&logic(false)), Ok(0.0_f64));
    assert_eq!(number(&error(ErrorValue::Name)), Err(ErrorValue::Name));
    assert_eq!(logical(&num(2.0_f64)), Ok(true));
    assert_eq!(logical(&num(-0.5_f64)), Ok(true));
    assert_eq!(logical(&num(0.0_f64)), Ok(false));
    assert_eq!(logical(&Value::Blank), Ok(false));
    assert_eq!(logical(&logic(true)), Ok(true));
    assert_eq!(logical(&words("true")), Ok(true));
    assert_eq!(logical(&words("False")), Ok(false));
    assert_eq!(logical(&words("TRUE ")), Err(ErrorValue::Value));
    assert_eq!(logical(&words("1")), Err(ErrorValue::Value));
    assert_eq!(logical(&error(ErrorValue::Null)), Err(ErrorValue::Null));
}

#[test]
fn a_division_by_zero_is_an_error() {
    assert_eq!(
        infix(Infix::Divide, &num(1.0_f64), &num(0.0_f64)),
        error(ErrorValue::DivideByZero)
    );
    assert_eq!(
        infix(Infix::Divide, &num(0.0_f64), &num(0.0_f64)),
        error(ErrorValue::DivideByZero)
    );
    assert_eq!(
        infix(Infix::Divide, &num(1.0_f64), &Value::Blank),
        error(ErrorValue::DivideByZero)
    );
    assert_eq!(
        infix(Infix::Divide, &num(1.0_f64), &words("0")),
        error(ErrorValue::DivideByZero)
    );
    assert_eq!(
        infix(Infix::Divide, &num(1.0_f64), &num(-0.0_f64)),
        error(ErrorValue::DivideByZero)
    );
    assert_eq!(
        infix(Infix::Divide, &words("abc"), &num(0.0_f64)),
        error(ErrorValue::Value)
    );
    assert_eq!(
        infix(Infix::Power, &num(0.0_f64), &num(-1.0_f64)),
        error(ErrorValue::DivideByZero)
    );
    assert_eq!(
        infix(Infix::Power, &num(0.0_f64), &num(0.0_f64)),
        error(ErrorValue::DivideByZero)
    );
}

#[test]
fn a_result_that_is_no_number_is_num() {
    assert_eq!(
        infix(Infix::Multiply, &num(1e308_f64), &num(10.0_f64)),
        error(ErrorValue::Number)
    );
    assert_eq!(
        infix(Infix::Add, &num(f64::MAX), &num(f64::MAX)),
        error(ErrorValue::Number)
    );
    assert_eq!(
        infix(Infix::Subtract, &num(-f64::MAX), &num(f64::MAX)),
        error(ErrorValue::Number)
    );
    assert_eq!(
        infix(Infix::Power, &num(10.0_f64), &num(309.0_f64)),
        error(ErrorValue::Number)
    );
    assert_eq!(
        infix(Infix::Power, &num(-8.0_f64), &num(0.5_f64)),
        error(ErrorValue::Number)
    );
    assert_eq!(
        infix(Infix::Power, &num(-1.0_f64), &num(1.0_f64 / 3.0_f64)),
        error(ErrorValue::Number)
    );
    assert_eq!(
        postfix(Postfix::Percent, &num(f64::NAN)),
        error(ErrorValue::Number)
    );
    assert_eq!(
        prefix(Prefix::Minus, &num(f64::INFINITY)),
        error(ErrorValue::Number)
    );
}

#[test]
fn joining_converts_both_operands_to_text() {
    let join = |left: Value, right: Value| infix(Infix::Concatenate, &left, &right);
    assert_eq!(join(words("a"), words("b")), words("ab"));
    assert_eq!(join(num(12.5_f64), words("x")), words("12.5x"));
    assert_eq!(join(words("x"), logic(true)), words("xTRUE"));
    assert_eq!(join(logic(false), num(1.0_f64)), words("FALSE1"));
    assert_eq!(join(Value::Blank, words("y")), words("y"));
    assert_eq!(join(Value::Blank, Value::Blank), words(""));
    assert_eq!(
        join(error(ErrorValue::Name), words("x")),
        error(ErrorValue::Name)
    );
}

#[test]
fn a_number_is_its_text_of_at_most_15_digits() {
    let cases = [
        (0.1_f64, "0.1"),
        (1e21_f64, "1E+21"),
        (1.5e21_f64, "1.5E+21"),
        (-1e21_f64, "-1E+21"),
        (1e20_f64, "100000000000000000000"),
        (-0.0_f64, "0"),
        (0.0_f64, "0"),
        (-2.5_f64, "-2.5"),
        (1000.0_f64, "1000"),
        (0.000_001_f64, "0.000001"),
        (1e-7_f64, "1E-07"),
        (1.5e-10_f64, "1.5E-10"),
        (1e-300_f64, "1E-300"),
    ];
    for (input, expected) in cases {
        assert_eq!(text(&num(input)), Ok(expected.to_owned()), "{input:e}");
        assert_eq!(number(&words(expected)), Ok(input), "{expected}");
    }
    let taken = [
        (1.0_f64 / 3.0_f64, "0.333333333333333"),
        (0.1_f64 + 0.2_f64, "0.3"),
        (0.2_f64 - 0.000_000_000_000_000_04_f64, "0.2"),
        (2.0_f64 / 3.0_f64, "0.666666666666667"),
        (-2.0_f64 / 3.0_f64, "-0.666666666666667"),
        (100_000_000_000_000.5_f64, "100000000000001"),
        (-100_000_000_000_000.5_f64, "-100000000000001"),
        (1.5e300_f64, "1.5E+300"),
        (f64::MAX, "1.7976931348623157E+308"),
    ];
    for (input, expected) in taken {
        assert_eq!(text(&num(input)), Ok(expected.to_owned()), "{input:e}");
    }
    assert_eq!(text(&logic(true)), Ok("TRUE".to_owned()));
    assert_eq!(text(&logic(false)), Ok("FALSE".to_owned()));
    assert_eq!(text(&Value::Blank), Ok(String::new()));
    assert_eq!(text(&words("a")), Ok("a".to_owned()));
    assert_eq!(
        text(&error(ErrorValue::Reference)),
        Err(ErrorValue::Reference)
    );
}

#[test]
fn comparisons_order_by_kind_and_value() {
    let holds = |operator: Infix, left: Value, right: Value| infix(operator, &left, &right);
    assert_eq!(holds(Infix::Less, num(1.0_f64), num(2.0_f64)), logic(true));
    assert_eq!(
        holds(Infix::Greater, num(1.0_f64), num(2.0_f64)),
        logic(false)
    );
    assert_eq!(
        holds(Infix::LessOrEqual, num(2.0_f64), num(2.0_f64)),
        logic(true)
    );
    assert_eq!(
        holds(Infix::GreaterOrEqual, num(1.0_f64), num(2.0_f64)),
        logic(false)
    );
    assert_eq!(
        holds(Infix::Equal, num(0.0_f64), num(-0.0_f64)),
        logic(true)
    );
    assert_eq!(
        holds(Infix::NotEqual, num(0.0_f64), num(-0.0_f64)),
        logic(false)
    );
    assert_eq!(holds(Infix::Equal, words("abc"), words("ABC")), logic(true));
    assert_eq!(holds(Infix::Less, words("a"), words("B")), logic(true));
    assert_eq!(holds(Infix::Less, words("Z"), words("a")), logic(false));
    assert_eq!(holds(Infix::Greater, words("ab"), words("a")), logic(true));
    assert_eq!(
        holds(Infix::Equal, words("\u{c9}"), words("\u{e9}")),
        logic(true)
    );
    assert_eq!(holds(Infix::Equal, words("a*"), words("abc")), logic(false));
    assert_eq!(holds(Infix::Less, logic(false), logic(true)), logic(true));
    assert_eq!(holds(Infix::Equal, logic(true), logic(true)), logic(true));
}

#[test]
fn values_of_different_kinds_are_ordered_by_kind() {
    let holds = |operator: Infix, left: Value, right: Value| infix(operator, &left, &right);
    assert_eq!(holds(Infix::Less, num(1e300_f64), words("")), logic(true));
    assert_eq!(holds(Infix::Less, words("zzz"), logic(false)), logic(true));
    assert_eq!(holds(Infix::Less, num(1.0_f64), logic(false)), logic(true));
    assert_eq!(holds(Infix::Equal, num(1.0_f64), words("1")), logic(false));
    assert_eq!(holds(Infix::Greater, words("1"), num(5.0_f64)), logic(true));
}

#[test]
fn a_blank_compares_as_the_kind_it_is_compared_with() {
    let holds = |operator: Infix, left: Value, right: Value| infix(operator, &left, &right);
    assert_eq!(holds(Infix::Equal, Value::Blank, num(0.0_f64)), logic(true));
    assert_eq!(holds(Infix::Less, Value::Blank, num(1.0_f64)), logic(true));
    assert_eq!(holds(Infix::Less, num(-1.0_f64), Value::Blank), logic(true));
    assert_eq!(holds(Infix::Equal, Value::Blank, words("")), logic(true));
    assert_eq!(holds(Infix::Less, Value::Blank, words("a")), logic(true));
    assert_eq!(holds(Infix::Equal, Value::Blank, logic(false)), logic(true));
    assert_eq!(holds(Infix::Less, logic(false), Value::Blank), logic(false));
    assert_eq!(holds(Infix::Equal, Value::Blank, Value::Blank), logic(true));
    assert_eq!(holds(Infix::Equal, words("*"), words("*")), logic(true));
    assert_eq!(compare(&words("a"), &words("A")), Ordering::Equal);
    assert_eq!(compare(&num(1.0_f64), &num(2.0_f64)), Ordering::Less);
}

#[test]
fn the_first_error_from_the_left_is_the_result() {
    let cases = [
        (error(ErrorValue::Name), num(1.0_f64), ErrorValue::Name),
        (num(1.0_f64), error(ErrorValue::Null), ErrorValue::Null),
        (
            error(ErrorValue::Name),
            error(ErrorValue::Null),
            ErrorValue::Name,
        ),
        (
            error(ErrorValue::Null),
            error(ErrorValue::Name),
            ErrorValue::Null,
        ),
        (
            words("abc"),
            error(ErrorValue::NotAvailable),
            ErrorValue::NotAvailable,
        ),
        (
            error(ErrorValue::Reference),
            words("abc"),
            ErrorValue::Reference,
        ),
    ];
    for operator in [
        Infix::Add,
        Infix::Concatenate,
        Infix::Divide,
        Infix::Equal,
        Infix::Less,
        Infix::Power,
        Infix::Union,
    ] {
        for (left, right, expected) in &cases {
            assert_eq!(
                infix(operator, left, right),
                error(*expected),
                "{operator:?}"
            );
        }
    }
    assert_eq!(
        infix(Infix::Divide, &error(ErrorValue::Name), &num(0.0_f64)),
        error(ErrorValue::Name)
    );
}

#[test]
fn the_reference_operators_mean_nothing_on_values() {
    for operator in [Infix::Intersection, Infix::Range, Infix::Union] {
        assert_eq!(
            infix(operator, &num(1.0_f64), &num(2.0_f64)),
            error(ErrorValue::Value)
        );
    }
}

#[test]
fn a_one_row_and_a_one_column_array_are_repeated_over_the_other() {
    let row = Operand::Array(array(3, vec![num(1.0_f64), num(2.0_f64), num(3.0_f64)]));
    let column = Operand::Array(array(1, vec![num(10.0_f64), num(20.0_f64), num(30.0_f64)]));
    assert_eq!(
        infix_operands(Infix::Add, &row, &column),
        Operand::Array(array(
            3,
            vec![
                num(11.0_f64),
                num(12.0_f64),
                num(13.0_f64),
                num(21.0_f64),
                num(22.0_f64),
                num(23.0_f64),
                num(31.0_f64),
                num(32.0_f64),
                num(33.0_f64),
            ]
        ))
    );
    let one = Operand::Array(array(1, vec![num(5.0_f64)]));
    let four = Operand::Array(array(1, vec![num(1.0_f64), num(2.0_f64), num(3.0_f64)]));
    assert_eq!(
        infix_operands(Infix::Add, &one, &four),
        Operand::Array(array(1, vec![num(6.0_f64), num(7.0_f64), num(8.0_f64)]))
    );
}

#[test]
fn a_place_beyond_both_arrays_is_not_available() {
    let two = Operand::Array(array(
        2,
        vec![num(1.0_f64), num(2.0_f64), num(3.0_f64), num(4.0_f64)],
    ));
    let three = Operand::Array(array(3, vec![num(1.0_f64); 9]));
    let missing = error(ErrorValue::NotAvailable);
    assert_eq!(
        infix_operands(Infix::Add, &two, &three),
        Operand::Array(array(
            3,
            vec![
                num(2.0_f64),
                num(3.0_f64),
                missing.clone(),
                num(4.0_f64),
                num(5.0_f64),
                missing.clone(),
                missing.clone(),
                missing.clone(),
                missing,
            ]
        ))
    );
}

#[test]
fn an_operator_works_over_an_array_element_by_element() {
    let two_by_two = Operand::Array(array(
        2,
        vec![num(1.0_f64), num(2.0_f64), num(3.0_f64), num(4.0_f64)],
    ));
    assert_eq!(
        infix_operands(Infix::Add, &two_by_two, &Operand::Value(num(1.0_f64))),
        Operand::Array(array(
            2,
            vec![num(2.0_f64), num(3.0_f64), num(4.0_f64), num(5.0_f64)]
        ))
    );
    assert_eq!(
        infix_operands(Infix::Subtract, &Operand::Value(num(10.0_f64)), &two_by_two),
        Operand::Array(array(
            2,
            vec![num(9.0_f64), num(8.0_f64), num(7.0_f64), num(6.0_f64)]
        ))
    );
    let other = Operand::Array(array(
        2,
        vec![num(10.0_f64), num(20.0_f64), num(30.0_f64), num(40.0_f64)],
    ));
    assert_eq!(
        infix_operands(Infix::Multiply, &two_by_two, &other),
        Operand::Array(array(
            2,
            vec![num(10.0_f64), num(40.0_f64), num(90.0_f64), num(160.0_f64)]
        ))
    );
    let row = Operand::Array(array(3, vec![num(1.0_f64), num(2.0_f64), num(3.0_f64)]));
    let column = Operand::Array(array(1, vec![num(10.0_f64), num(20.0_f64)]));
    assert_eq!(
        infix_operands(Infix::Add, &row, &column),
        Operand::Array(array(
            3,
            vec![
                num(11.0_f64),
                num(12.0_f64),
                num(13.0_f64),
                num(21.0_f64),
                num(22.0_f64),
                num(23.0_f64),
            ]
        ))
    );
    assert_eq!(
        infix_operands(
            Infix::Add,
            &Operand::Value(num(1.0_f64)),
            &Operand::Value(num(2.0_f64))
        ),
        Operand::Value(num(3.0_f64))
    );
    assert_eq!(
        infix_operands(
            Infix::Add,
            &Operand::Array(array(2, vec![num(1.0_f64), error(ErrorValue::Name)])),
            &Operand::Value(error(ErrorValue::Null)),
        ),
        Operand::Array(array(
            2,
            vec![error(ErrorValue::Null), error(ErrorValue::Name)]
        ))
    );
    assert_eq!(
        prefix_operand(Prefix::Minus, &two_by_two),
        Operand::Array(array(
            2,
            vec![num(-1.0_f64), num(-2.0_f64), num(-3.0_f64), num(-4.0_f64)]
        ))
    );
    assert_eq!(
        postfix_operand(
            Postfix::Percent,
            &Operand::Array(array(2, vec![num(50.0_f64), num(5.0_f64)]))
        ),
        Operand::Array(array(2, vec![num(0.5_f64), num(0.05_f64)]))
    );
    assert_eq!(
        prefix_operand(Prefix::Plus, &Operand::Value(words("a"))),
        Operand::Value(words("a"))
    );
    let unread = Operand::References(refs(vec![Area::new(1, 1, 1, 2)]));
    assert_eq!(
        infix_operands(Infix::Add, &unread, &Operand::Value(num(1.0_f64))),
        Operand::Value(error(ErrorValue::Value))
    );
}

#[test]
fn an_array_has_whole_rows() {
    assert_eq!(Array::new(0, vec![num(1.0_f64)]), None);
    assert_eq!(Array::new(2, Vec::new()), None);
    assert_eq!(
        Array::new(2, vec![num(1.0_f64), num(2.0_f64), num(3.0_f64)]),
        None
    );
    let built = array(
        2,
        vec![num(1.0_f64), num(2.0_f64), num(3.0_f64), num(4.0_f64)],
    );
    assert_eq!((built.rows(), built.columns()), (2, 2));
    assert_eq!(built.get(1, 0), Some(&num(3.0_f64)));
    assert_eq!(built.get(0, 2), None);
    assert_eq!(built.get(2, 0), None);
    assert_eq!(built.values().len(), 4);
}

#[test]
fn a_single_cell_formula_takes_the_first_value() {
    let sines = Operand::Array(array(3, vec![num(0.3_f64), num(0.4_f64), num(0.5_f64)]));
    assert_eq!(first(&sines), num(0.3_f64));
    assert_eq!(first(&Operand::Value(words("x"))), words("x"));
    assert_eq!(
        first(&Operand::References(refs(vec![Area::new(1, 1, 1, 1)]))),
        error(ErrorValue::Value)
    );
}

#[test]
fn one_cell_of_a_reference_is_the_one_in_the_formulas_row_or_column() {
    let column = refs(vec![Area::new(1, 1, 1, 10)]);
    assert_eq!(
        single(&column, CellReference::new(3, 3)),
        Ok(CellReference::new(1, 3))
    );
    assert_eq!(
        single(&column, CellReference::new(1, 10)),
        Ok(CellReference::new(1, 10))
    );
    assert_eq!(
        single(&column, CellReference::new(3, 11)),
        Err(ErrorValue::Value)
    );
    let row = refs(vec![Area::new(2, 5, 6, 5)]);
    assert_eq!(
        single(&row, CellReference::new(4, 9)),
        Ok(CellReference::new(4, 5))
    );
    assert_eq!(
        single(&row, CellReference::new(7, 5)),
        Err(ErrorValue::Value)
    );
    let block = refs(vec![Area::new(2, 2, 4, 4)]);
    assert_eq!(
        single(&block, CellReference::new(3, 3)),
        Ok(CellReference::new(3, 3))
    );
    assert_eq!(
        single(&block, CellReference::new(3, 9)),
        Err(ErrorValue::Value)
    );
    assert_eq!(
        single(&block, CellReference::new(9, 3)),
        Err(ErrorValue::Value)
    );
    let one = refs(vec![Area::new(5, 7, 5, 7)]);
    assert_eq!(
        single(&one, CellReference::new(1, 1)),
        Ok(CellReference::new(5, 7))
    );
    let two = refs(vec![Area::new(1, 1, 1, 10), Area::new(3, 1, 3, 10)]);
    assert_eq!(
        single(&two, CellReference::new(2, 4)),
        Err(ErrorValue::Value)
    );
    let apart = refs(vec![Area::new(1, 1, 1, 10), Area::new(3, 1, 3, 2)]);
    assert_eq!(
        single(&apart, CellReference::new(2, 4)),
        Err(ErrorValue::Value)
    );
    assert_eq!(
        single(&refs(Vec::new()), CellReference::new(1, 1)),
        Err(ErrorValue::Value)
    );
}

#[test]
fn an_error_value_is_its_text() {
    let texts = [
        "#DIV/0!",
        "#N/A",
        "#NAME?",
        "#NULL!",
        "#NUM!",
        "#REF!",
        "#VALUE!",
        "#GETTING_DATA",
    ];
    assert_eq!(ErrorValue::ALL.map(ErrorValue::text), texts);
    for (value, expected) in ErrorValue::ALL.into_iter().zip(texts) {
        assert_eq!(value.to_string(), expected);
        assert_eq!(ErrorValue::parse(expected), Some(value));
        assert_eq!(ErrorValue::parse(&value.to_string()), Some(value));
    }
    assert_eq!(ErrorValue::parse("#N/A "), None);
    assert_eq!(ErrorValue::parse("#n/a"), None);
    assert_eq!(ErrorValue::parse(""), None);
    assert_eq!(text(&error(ErrorValue::Null)), Err(ErrorValue::Null));
}
