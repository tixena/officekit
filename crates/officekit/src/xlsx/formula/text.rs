//! The functions of text (ECMA-376 Part 1, sections 18.17.7.46, .191, .193 and .275):
//! `CONCATENATE`, `LEFT`, `LEN` and `RIGHT`, each a line of [`FUNCTIONS`](super::FUNCTIONS).
//!
//! A character is a UTF-16 unit, the unit a file saved by Excel counts in: the standard's
//! sentences speak of single-byte and double-byte character sets and say nothing of it, so the
//! unit is officekit's own choice. A character outside the basic plane, an emoji, is two units.
//! In an array formula the evaluator works each function out once for each element of an argument
//! of several values (section 18.17.2.7).

#[cfg(test)]
mod tests;

use super::evaluate::Why;
use super::functions::{Argument, Context};
use super::helpers::{count, operand, whole, zip};
use super::value::{self, ErrorValue, Operand, Value};

/// The arguments' texts, joined.
///
/// Section 18.17.7.46: "Makes a string that is the concatenation of all the strings corresponding
/// to the arguments in argument-list, taken left-to-right." For `argument-list`: "Each argument in
/// argument-list shall designate a string." Return type: "The concatenated string." Each argument
/// is one value, as [`Context::value`] gives it (a reference of several cells is one of them, not
/// every cell joined), read as text by [`value::text`]: a number as its text, a logical value as
/// `TRUE` or `FALSE`, a blank as the empty text. An error is the result.
pub(super) fn concatenate(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    let mut operands = Vec::with_capacity(arguments.len());
    for argument in arguments {
        operands.push(operand(context, *argument)?);
    }
    Ok(zip(&operands, |values| {
        let mut joined = String::new();
        for found in values {
            match value::text(found) {
                Ok(text) => joined.push_str(&text),
                Err(error) => return Value::Error(error),
            }
        }
        Value::Text(joined)
    }))
}

/// The left-most characters of a text.
///
/// Section 18.17.7.191: "Extracts the left-most number-chars characters from string. (LEFT is
/// intended for use with languages that use the single-byte character set (SBCS), whereas LEFTB
/// is intended for use with languages that use the double-byte character set (DBCS).)" For
/// `string`: "Designate the string from which a substring is to be extracted." For `number-chars`:
/// "The number of characters to be extracted. If omitted, a count of 1 shall be assumed.
/// number-chars shall be at least 0. If number-chars exceeds the length of string, the whole of
/// string shall be extracted." Return type: "A string containing the left-most number-chars
/// characters from string. However, if number-chars is negative, #VALUE! is returned." The count
/// is cut to its whole part (the section says nothing of a fraction; officekit's choice).
/// A count written as an empty argument is 0. Characters are counted as [`len`] counts them, and a
/// cut that would part the two units of one character gives the whole character.
pub(super) fn left(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    extracted(arguments, context, true)
}

/// The number of characters of a text.
///
/// Section 18.17.7.193: "Determines the number of characters in string. (LEN is intended for use
/// with languages that use the single-byte character set (SBCS), whereas LENB is intended for use
/// with languages that use the double-byte character set (DBCS).)" For `string`: "Designates the
/// string whose length is to be found." Return type: "The number of characters in string." The
/// unit is the UTF-16 unit, which is what a file saved by Excel stores; the section's sentence
/// says nothing of it. A number is the length of its text.
pub(super) fn len(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    let [argument] = arguments else {
        return Err(Why::UnreadFormula);
    };
    let reached = operand(context, *argument)?;
    Ok(zip(&[reached], |values| match value::text(values[0]) {
        Ok(text) => Value::Number(count(text.encode_utf16().count())),
        Err(error) => Value::Error(error),
    }))
}

/// The right-most characters of a text.
///
/// Section 18.17.7.275: "Extracts the right-most number-chars characters from string. (RIGHT is
/// intended for use with languages that use the single-byte character set (SBCS), whereas RIGHTB
/// is intended for use with languages that use the double-byte character set (DBCS).)" For
/// `string` and `number-chars`, the sentences of [`left`]: "If omitted, a count of 1 shall be
/// assumed. number-chars shall be at least 0. If number-chars exceeds the length of string, the
/// whole of string shall be extracted." Return type: "A string containing the right-most
/// number-chars characters from string. However, if number-chars < 0, #VALUE! is returned." The
/// count and the characters are those of [`left`], taken from the end.
pub(super) fn right(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    extracted(arguments, context, false)
}

/// The first `units` UTF-16 units of `text`, or the last when not `from_start`, whole characters
/// only: a character is taken when the units taken so far are fewer than `units`.
fn cut(text: &str, units: usize, from_start: bool) -> String {
    let mut taken = 0_usize;
    let mut kept = Vec::new();
    let mut chars: Box<dyn Iterator<Item = char>> = if from_start {
        Box::new(text.chars())
    } else {
        Box::new(text.chars().rev())
    };
    while taken < units {
        let Some(character) = chars.next() else {
            break;
        };
        taken += character.len_utf16();
        kept.push(character);
    }
    if !from_start {
        kept.reverse();
    }
    kept.into_iter().collect()
}

/// [`left`] when `from_start`, else [`right`].
fn extracted(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
    from_start: bool,
) -> Result<Operand, Why> {
    let Some((string, rest)) = arguments.split_first() else {
        return Err(Why::UnreadFormula);
    };
    let first = operand(context, *string)?;
    let second = match rest.first() {
        Some(wanted) => operand(context, *wanted)?,
        None => Operand::Value(Value::Number(1.0)),
    };
    let reading = context.reading();
    Ok(zip(&[first, second], |values| {
        let [string_value, count_value] = values else {
            return Value::Error(ErrorValue::Value);
        };
        let text = match value::text(string_value) {
            Ok(found) => found,
            Err(error) => return Value::Error(error),
        };
        match reading.number(count_value) {
            Err(error) => Value::Error(error),
            Ok(wanted) if wanted < 0.0_f64 => Value::Error(ErrorValue::Value),
            Ok(wanted) => {
                let units = whole(wanted).map_or(usize::MAX, |found| {
                    usize::try_from(found).unwrap_or(usize::MAX)
                });
                Value::Text(cut(&text, units, from_start))
            }
        }
    }))
}
