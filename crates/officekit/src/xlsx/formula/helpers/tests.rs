use super::{count, whole, zip};
use crate::xlsx::formula::value::Array;
use crate::xlsx::formula::{ErrorValue, Operand, Value};

fn number(value: f64) -> Value {
    Value::Number(value)
}

fn array(columns: usize, values: Vec<Value>) -> Operand {
    Operand::Array(Array::new(columns, values).unwrap())
}

#[test]
fn a_double_is_cut_to_its_whole_part() {
    assert_eq!(whole(2.9), Some(2));
    assert_eq!(whole(-2.9), Some(-2));
    assert_eq!(whole(-0.5), Some(0));
    assert_eq!(whole(0.0), Some(0));
    assert_eq!(whole(9_007_199_254_740_991.0), Some(0x001F_FFFF_FFFF_FFFF));
}

#[test]
fn a_double_that_holds_no_whole_number_of_its_own_is_none() {
    assert_eq!(whole(f64::NAN), None);
    assert_eq!(whole(f64::INFINITY), None);
    assert_eq!(whole(9_007_199_254_740_992.0), None);
    assert_eq!(whole(-1e300), None);
}

#[test]
fn a_count_is_a_double() {
    assert_eq!(number(count(0)), number(0.0));
    assert_eq!(number(count(7)), number(7.0));
    assert_eq!(number(count(usize::MAX)), number(f64::from(u32::MAX)));
}

#[test]
fn values_without_an_array_give_one_value() {
    let operands = [Operand::Value(number(2.0)), Operand::Value(number(3.0))];
    let sum = zip(&operands, |values| match values {
        [Value::Number(first), Value::Number(second)] => number(first + second),
        _ => Value::Blank,
    });
    assert_eq!(sum, Operand::Value(number(5.0)));
}

#[test]
fn a_value_is_paired_with_every_element_of_an_array() {
    let operands = [
        array(2, vec![number(1.0), number(2.0)]),
        Operand::Value(number(10.0)),
    ];
    let sum = zip(&operands, |values| match values {
        [Value::Number(first), Value::Number(second)] => number(first + second),
        _ => Value::Blank,
    });
    assert_eq!(sum, array(2, vec![number(11.0), number(12.0)]));
}

#[test]
fn arrays_of_two_shapes_repeat_a_row_and_a_column_and_leave_the_rest_not_available() {
    let operands = [
        array(2, vec![number(1.0), number(2.0)]),
        array(1, vec![number(10.0), number(20.0)]),
    ];
    let sum = |pair: &[Operand]| {
        zip(pair, |values| match values {
            [Value::Number(first), Value::Number(second)] => number(first + second),
            _ => Value::Blank,
        })
    };
    assert_eq!(
        sum(&operands),
        array(
            2,
            vec![number(11.0), number(12.0), number(21.0), number(22.0)]
        )
    );
    let missing = Value::Error(ErrorValue::NotAvailable);
    let two_by_two = array(2, vec![number(1.0), number(2.0), number(3.0), number(4.0)]);
    let three_by_three = array(3, vec![number(1.0); 9]);
    assert_eq!(
        sum(&[two_by_two, three_by_three]),
        array(
            3,
            vec![
                number(2.0),
                number(3.0),
                missing.clone(),
                number(4.0),
                number(5.0),
                missing.clone(),
                missing.clone(),
                missing.clone(),
                missing,
            ]
        )
    );
}
