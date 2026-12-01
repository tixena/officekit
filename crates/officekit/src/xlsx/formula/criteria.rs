//! What the functions that match values share (ECMA-376 Part 1, sections 18.17.7.55 and
//! 18.17.7.204): a text's wildcards, and a criterion that a value holds or not.
//!
//! ```
//! use officekit::xlsx::formula::Value;
//! use officekit::xlsx::formula::criteria::{Criterion, wildcard};
//!
//! assert!(wildcard("gr?pe*", "Grapes"));
//! assert!(Criterion::of(&Value::Text(">=10".to_owned())).holds(&Value::Number(12.0)));
//! ```

#[cfg(test)]
mod tests;

use super::value::{ErrorValue, Reading, Value, compare, fold, number_with};

/// The comparison a criterion makes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Comparison {
    Equal,
    Greater,
    GreaterOrEqual,
    Less,
    LessOrEqual,
    NotEqual,
}

/// A criterion as the sections of `COUNTIF` (18.17.7.55) and `MATCH` (18.17.7.204) define it,
/// which `SUMIF`, `SUMIFS`, `COUNTIFS` and `DAVERAGE` take too.
///
/// Section 18.17.7.55: "In the case of text, selection-criteria can consist of any comparison
/// operator followed by the operand against which each cell's value is to be compared.
/// selection-criteria can include one or more wildcard characters". A criterion is a comparison
/// operator (`=`, `<>`, `<`, `<=`, `>`, `>=`) and its operand, or a value alone, which is matched
/// by equality.
///
/// The sections leave the rest open, and these are officekit's own choices. The operand after an
/// operator is a number when it reads as one by [`number`](super::value::number), and in a
/// calculation by the caller's [`Locale`](super::Locale) too when it gives one; a logical value
/// for `TRUE` or `FALSE` in any case, an error value for an error's text, and text otherwise. A
/// value of a kind other than the operand's never equals it and is never in order with it; `<>`
/// holds whenever `=` does not. Text equals by [`wildcard`]; text is put in order by [`compare`],
/// without regard to case and without wildcards. A blank equals only a text operand of no
/// characters, and a blank criterion is that operand.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Criterion {
    operand: Value,
    operator: Comparison,
}

/// A part of a pattern of [`wildcard`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Piece {
    /// `*`: any run of characters, none too.
    Any,
    /// A character, in its lower case.
    Character(char),
    /// `?`: one character.
    One,
}

impl Criterion {
    /// Whether `value` equals the operand.
    fn equals(&self, value: &Value) -> bool {
        match (&self.operand, value) {
            (Value::Text(pattern), Value::Text(text)) => wildcard(pattern, text),
            (Value::Text(pattern), Value::Blank) => pattern.is_empty(),
            (Value::Number(_), Value::Number(_)) => compare(value, &self.operand).is_eq(),
            (Value::Boolean(wanted), Value::Boolean(found)) => wanted == found,
            (Value::Error(wanted), Value::Error(found)) => wanted == found,
            _ => false,
        }
    }

    /// Whether `value` holds the operand by the operator.
    #[must_use = "this only returns the value"]
    pub fn holds(&self, value: &Value) -> bool {
        match self.operator {
            Comparison::Equal => self.equals(value),
            Comparison::NotEqual => !self.equals(value),
            Comparison::Greater
            | Comparison::GreaterOrEqual
            | Comparison::Less
            | Comparison::LessOrEqual => self.orders(value),
        }
    }

    /// The criterion an empty cell given as the criterion states: no value meets it.
    #[must_use = "this only builds the value"]
    pub const fn nothing() -> Self {
        Self {
            operand: Value::Blank,
            operator: Comparison::Equal,
        }
    }

    /// The criterion `value` states: an operator before its operand when it is text that starts
    /// with one, else equality with the value.
    #[must_use = "this only builds the value"]
    pub fn of(value: &Value) -> Self {
        Self::of_with(value, None)
    }

    /// [`Criterion::of`], the operand's text read as a number by `reading` too when one is given.
    pub(super) fn of_with(value: &Value, reading: Option<&Reading<'_>>) -> Self {
        match value {
            Value::Text(text) => {
                let (operator, rest) = operator_of(text);
                Self {
                    operand: operand_of(rest, reading),
                    operator,
                }
            }
            Value::Blank => Self {
                operand: Value::Text(String::new()),
                operator: Comparison::Equal,
            },
            Value::Boolean(_) | Value::Error(_) | Value::Number(_) => Self {
                operand: value.clone(),
                operator: Comparison::Equal,
            },
        }
    }

    /// Whether `value`, of the operand's kind, is in the operator's order with it.
    fn orders(&self, value: &Value) -> bool {
        let alike = matches!(
            (&self.operand, value),
            (Value::Number(_), Value::Number(_))
                | (Value::Text(_), Value::Text(_))
                | (Value::Boolean(_), Value::Boolean(_))
        );
        if !alike {
            return false;
        }
        let order = compare(value, &self.operand);
        match self.operator {
            Comparison::Greater => order.is_gt(),
            Comparison::GreaterOrEqual => order.is_ge(),
            Comparison::Less => order.is_lt(),
            Comparison::LessOrEqual => order.is_le(),
            Comparison::Equal | Comparison::NotEqual => false,
        }
    }
}

/// Whether `text` matches `pattern`, without regard to case.
///
/// Section 18.17.7.55: "A question mark matches any single character; an asterisk matches any
/// sequence of characters. To search for a question mark, asterisk, or tilde character, prefix
/// that character with a tilde (~)." Section 18.17.7.204 says the same of `?` and `*`. A tilde
/// before any other character, or at the end, is a tilde: neither section gives it a meaning,
/// and that is officekit's own choice. Each character is compared after the simple case fold
/// that [`compare`] uses.
#[must_use = "this only returns the value"]
pub fn wildcard(pattern: &str, text: &str) -> bool {
    let wanted = pieces(pattern);
    let found: Vec<char> = text.chars().map(fold).collect();
    let mut piece = 0;
    let mut place = 0;
    let mut star: Option<(usize, usize)> = None;
    while place < found.len() {
        let matched = match wanted.get(piece) {
            Some(Piece::Any) => {
                star = Some((piece, place));
                piece += 1;
                continue;
            }
            Some(Piece::One) => true,
            Some(Piece::Character(character)) => *character == found[place],
            None => false,
        };
        if matched {
            piece += 1;
            place += 1;
        } else if let Some((star_piece, star_place)) = star {
            piece = star_piece + 1;
            place = star_place + 1;
            star = Some((star_piece, star_place + 1));
        } else {
            return false;
        }
    }
    wanted[piece..].iter().all(|left| *left == Piece::Any)
}

/// The operand `text` states after a criterion's operator, read as a number by `reading` too when
/// one is given.
fn operand_of(text: &str, reading: Option<&Reading<'_>>) -> Value {
    number_with(&Value::Text(text.to_owned()), reading)
        .ok()
        .map(Value::Number)
        .or_else(|| {
            text.eq_ignore_ascii_case("TRUE")
                .then_some(Value::Boolean(true))
        })
        .or_else(|| {
            text.eq_ignore_ascii_case("FALSE")
                .then_some(Value::Boolean(false))
        })
        .or_else(|| ErrorValue::parse(text).map(Value::Error))
        .unwrap_or_else(|| Value::Text(text.to_owned()))
}

/// The comparison operator `text` starts with, `=` for none, and the text after it.
fn operator_of(text: &str) -> (Comparison, &str) {
    [
        ("<>", Comparison::NotEqual),
        ("<=", Comparison::LessOrEqual),
        (">=", Comparison::GreaterOrEqual),
        ("<", Comparison::Less),
        (">", Comparison::Greater),
        ("=", Comparison::Equal),
    ]
    .into_iter()
    .find_map(|(written, operator)| text.strip_prefix(written).map(|rest| (operator, rest)))
    .unwrap_or((Comparison::Equal, text))
}

/// The pieces of `pattern`: a tilde before `?`, `*` or `~` makes it a character.
fn pieces(pattern: &str) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut characters = pattern.chars().peekable();
    while let Some(character) = characters.next() {
        let piece = match character {
            '~' => Piece::Character(
                characters
                    .next_if(|next| matches!(next, '?' | '*' | '~'))
                    .unwrap_or('~'),
            ),
            '?' => Piece::One,
            '*' => Piece::Any,
            _ => Piece::Character(fold(character)),
        };
        pieces.push(piece);
    }
    pieces
}
