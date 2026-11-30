//! The functions of logic and tests (ECMA-376 Part 1, sections 18.17.7.9, .147, .148, .174, .181,
//! .233 and .246): `AND`, `IF`, `IFERROR`, `ISBLANK`, `ISNUMBER`, `NOT` and `OR`, each a line of
//! [`FUNCTIONS`](super::FUNCTIONS).
//!
//! `IF` and `IFERROR` work out only the argument they take, through [`Context::operand`]. Each
//! function of one value is worked out for each element of an array in an array formula (section
//! 18.17.2.7), by [`zip`](super::helpers::zip).

#[cfg(test)]
mod tests;

use super::evaluate::Why;
use super::functions::{Argument, Context};
use super::helpers::{cells, operand, zip};
use super::value::{self, ErrorValue, Operand, Value};

/// Whether every logical value of the arguments is true.
///
/// Section 18.17.7.9: "Tests if all arguments in argument-list are TRUE. The function evaluates
/// all arguments prior to returning a value." For `argument-list`: "The arguments in argument-list
/// designate the values to be tested. For an array or cell reference, a cell that contains text
/// or is empty shall be ignored." Return type: "TRUE if all arguments in argument-list are TRUE;
/// otherwise, FALSE. However, if no logical values are found, #VALUE! is returned." Every argument
/// is worked out, and an error in any of them is the result, the first in order. A value written
/// in the formula is converted by [`value::logical`] (a number is true when it is not zero), a
/// text that is no logical value is `#VALUE!`; a number of an array or a cell is converted the
/// same way, and its text and empty cells are ignored.
pub(super) fn and(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    tested(arguments, context, true)
}

/// The value of one of two arguments, by a test.
///
/// Section 18.17.7.147: "Tests logical-value, and if it is TRUE, value-if-true is evaluated and
/// returned; otherwise, value-if-false is evaluated and returned." For `logical-value`: "The
/// value to be tested." For `value-if-true`: "The value returned if logical-value is TRUE. If
/// logical-value is TRUE and value-if-true is omitted, this argument evaluates to 0.
/// value-if-true can contain up to seven levels of nested IF function calls." For
/// `value-if-false`: "The value returned if logical-value is FALSE. If logical-value is FALSE and
/// value-if-false and its preceding comma is omitted, this argument evaluates to FALSE. If
/// logical-value is FALSE and value-if-false is omitted, but its preceding comma is present, this
/// argument evaluates to 0." "If any argument is an array, every element of that array shall be
/// evaluated when that argument is evaluated." Return type: "value-if-true, if logical-value is
/// TRUE; otherwise, value-if-false."
///
/// Only the branch taken is worked out, so that an error, a cycle or a missing moment in the other
/// does not touch the result; and the result keeps its kind, a reference a reference. The test is
/// converted by [`value::logical`], and a text that is no logical value is `#VALUE!`. The limit of
/// seven levels of nested calls is the limit of the program that writes formulas, not of the
/// standard's language: any depth the reader allows is worked out. With a test that is an array in
/// an array formula, every branch is worked out and each element takes the branch its test
/// element chooses.
pub(super) fn conditional(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    let (Some(test), Some(when_true), when_false) =
        (arguments.first(), arguments.get(1), arguments.get(2))
    else {
        return Err(Why::UnreadFormula);
    };
    let choice = operand(context, *test)?;
    let Operand::Value(single) = &choice else {
        let (yes, no) = (
            branch(context, Some(when_true), false)?,
            branch(context, when_false, true)?,
        );
        return Ok(zip(&[choice, yes, no], |values| {
            let [test_value, yes_value, no_value] = values else {
                return Value::Error(ErrorValue::Value);
            };
            match value::logical(test_value) {
                Ok(true) => (*yes_value).clone(),
                Ok(false) => (*no_value).clone(),
                Err(error) => Value::Error(error),
            }
        }));
    };
    match value::logical(single) {
        Ok(true) => branch_kept(context, Some(when_true), false),
        Ok(false) => branch_kept(context, when_false, true),
        Err(error) => Ok(Operand::Value(Value::Error(error))),
    }
}

/// `value` unless it is an error value, and then `value-if-error`.
///
/// Section 18.17.7.148: "Provides a simpler and more efficient way of trapping and handling
/// errors. It allows the generation of user-defined error text for a function call that can
/// result in an error." For `value`: "The value that is checked for an error (i.e., any of the
/// following: #N/A, #VALUE!, #REF!, #DIV/0!, #NUM!, #NAME?, or #NULL!). If value is an empty cell,
/// it is treated as an empty string." For `value-if-error`: "The value to return if value
/// evaluates to an error. If value-if-error is an empty cell, it is treated as an empty string."
/// Return type: "value, if value is not an error; otherwise, value-if-error. If value is an array
/// formula, an array of results for each cell in the range specified in value, is returned." The
/// second argument is worked out only when the first is an error (an element of it, for an array).
/// A formula that is not worked out at all, as one with an unknown function in `value`, is no
/// error value: the evaluator leaves the whole formula.
pub(super) fn iferror(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    let [checked, fallback] = arguments else {
        return Err(Why::UnreadFormula);
    };
    let first = operand(context, *checked)?;
    let trapped = match &first {
        Operand::Array(array) => array
            .values()
            .iter()
            .any(|found| matches!(found, Value::Error(_))),
        Operand::Value(found) => matches!(found, Value::Error(_)),
        Operand::References(_) => false,
    };
    if !trapped {
        return Ok(zip(&[first], |values| emptied(values[0])));
    }
    let second = operand(context, *fallback)?;
    Ok(zip(&[first, second], |values| {
        let [checked_value, fallback_value] = values else {
            return Value::Error(ErrorValue::Value);
        };
        emptied(if matches!(checked_value, Value::Error(_)) {
            fallback_value
        } else {
            checked_value
        })
    }))
}

/// Whether the argument refers to an empty cell.
///
/// Section 18.17.7.174: "Determines if value refers to an empty cell." For `value`: "The value to
/// be tested. No conversion shall take place on an argument passed to this function." Return type:
/// "TRUE if value refers to an empty cell; otherwise, FALSE." The argument is taken as it is
/// worked out, so that a reference is seen as the cell it names: true for a cell that holds
/// nothing, false for a cell that holds an empty text, even one a formula gives, for a value
/// written in the formula and for an error.
pub(super) fn is_blank(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    let [argument] = arguments else {
        return Err(Why::UnreadFormula);
    };
    let reached = context.operand(argument)?;
    let blank = |values: &[&Value]| Value::Boolean(matches!(values[0], Value::Blank));
    let never = |_values: &[&Value]| Value::Boolean(false);
    match reached {
        Operand::References(references) if context.array_formula() => {
            let held = cells(context, &references)?;
            Ok(zip(&[held], blank))
        }
        Operand::References(_) => Ok(Operand::Value(Value::Boolean(matches!(
            context.value(argument)?,
            Value::Blank
        )))),
        other if context.array_formula() => Ok(zip(&[other], never)),
        Operand::Array(_) | Operand::Value(_) => Ok(Operand::Value(Value::Boolean(false))),
    }
}

/// Whether the argument is a number.
///
/// Section 18.17.7.181: "Determines if value contains a number or refers to a cell that contains
/// a number." For `value`: "The value to be tested. No conversion shall take place on an argument
/// passed to this function." Return type: "TRUE if value contains a number or refers to a cell
/// that contains a number; otherwise, FALSE." A number is true; every other kind is false, an
/// error and a text that reads as a number too. No error passes through. For an array outside an
/// array formula the first element is the value (`ISNUMBER({1,"ABC"})` is true).
pub(super) fn is_number(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    let [argument] = arguments else {
        return Err(Why::UnreadFormula);
    };
    let reached = operand(context, *argument)?;
    Ok(zip(&[reached], |values| {
        Value::Boolean(matches!(values[0], Value::Number(_)))
    }))
}

/// The logical opposite of the argument.
///
/// Section 18.17.7.233: "Computes the logical negation of logical-value." For `logical-value`:
/// "The value to be negated." Return type: "The logical negation of logical-value; that is, it
/// returns TRUE if logical-value is FALSE, and FALSE if logical-value is TRUE." The argument is
/// converted by [`value::logical`], so `NOT(16.567)` is false and a text that is no logical value
/// is `#VALUE!`; an error is the result.
pub(super) fn not(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    let [argument] = arguments else {
        return Err(Why::UnreadFormula);
    };
    let reached = operand(context, *argument)?;
    Ok(zip(&[reached], |values| match value::logical(values[0]) {
        Ok(found) => Value::Boolean(!found),
        Err(error) => Value::Error(error),
    }))
}

/// Whether any logical value of the arguments is true.
///
/// Section 18.17.7.246: "Tests if any one or more arguments in argument-list are TRUE. The
/// function evaluates all arguments prior to returning a value." For `argument-list`: "The
/// arguments in argument-list designate the values to be tested. For an array or cell reference,
/// a cell that contains text or is empty shall be ignored." Return type: "TRUE if any one or more
/// arguments in argument-list are TRUE; otherwise, FALSE. However, if no logical values are found,
/// the return value is unspecified." Every argument is worked out and read as [`and`] reads them.
/// With no logical value found the result is `#VALUE!`, which the section leaves open and
/// Excel stores.
pub(super) fn or(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    tested(arguments, context, false)
}

/// The value of the branch `argument`, worked out through [`operand`] (an array, element by
/// element); an argument left empty is 0, and one not written is false when `last`.
fn branch(
    context: &mut Context<'_>,
    argument: Option<&Argument<'_>>,
    last: bool,
) -> Result<Operand, Why> {
    match argument {
        None if last => Ok(Operand::Value(Value::Boolean(false))),
        Some(written) if !written.is_empty() => operand(context, *written),
        Some(_) | None => Ok(Operand::Value(Value::Number(0.0))),
    }
}

/// The branch `argument` as [`branch`] gives it, a reference kept as one.
fn branch_kept(
    context: &mut Context<'_>,
    argument: Option<&Argument<'_>>,
    last: bool,
) -> Result<Operand, Why> {
    match argument {
        Some(written) if !written.is_empty() => context.operand(written),
        other => branch(context, other, last),
    }
}

/// `value`, the empty text for a blank: a cell that holds nothing is an empty string where
/// `IFERROR` gives it.
fn emptied(value: &Value) -> Value {
    match value {
        Value::Blank => Value::Text(String::new()),
        Value::Boolean(_) | Value::Error(_) | Value::Number(_) | Value::Text(_) => value.clone(),
    }
}

/// The result of [`and`] when `every`, else of [`or`]: the logical values of every argument, a
/// written one converted, one of a cell or an array a boolean or a number, text and blanks
/// ignored.
fn tested(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
    every: bool,
) -> Result<Operand, Why> {
    let mut error: Option<ErrorValue> = None;
    let mut found = Vec::new();
    for argument in arguments {
        match context.operand(argument)? {
            Operand::Value(written) => match value::logical(&written) {
                Ok(logical) => found.push(logical),
                Err(wrong) => {
                    error.get_or_insert(wrong);
                }
            },
            reached @ (Operand::Array(_) | Operand::References(_)) => {
                context.each(&reached, |held, _source| match held {
                    Value::Boolean(logical) => found.push(*logical),
                    Value::Number(number) => found.push(*number != 0.0_f64),
                    Value::Error(wrong) => {
                        error.get_or_insert(*wrong);
                    }
                    Value::Blank | Value::Text(_) => {}
                })?;
            }
        }
    }
    Ok(Operand::Value(match error {
        Some(wrong) => Value::Error(wrong),
        None if found.is_empty() => Value::Error(ErrorValue::Value),
        None if every => Value::Boolean(found.iter().all(|logical| *logical)),
        None => Value::Boolean(found.iter().any(|logical| *logical)),
    }))
}
