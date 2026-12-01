//! The value of a formula (ECMA-376 Part 1, section 18.17.2.6), how one kind of value becomes
//! another where an operator needs it, what each operator does, and the error values.
//!
//! Every function is pure: none reads a workbook or a cell. The conversions are officekit's own:
//! the standard leaves them to the implementation ("An implementation is permitted to provide an
//! implicit conversion from string-constant to number. However, the rules by which such
//! conversions take place are implementation-defined."), and officekit's are the ones that give
//! the values Excel stores.
//!
//! ```
//! use officekit::xlsx::formula::{Infix, Value};
//! use officekit::xlsx::formula::value::infix;
//!
//! assert_eq!(
//!     infix(Infix::Add, &Value::Text("12".to_owned()), &Value::Boolean(true)),
//!     Value::Number(13.0)
//! );
//! ```

#[cfg(test)]
mod tests;

use core::cmp::Ordering;
use core::fmt;

use super::book::References;
use super::parse::{Infix, Postfix, Prefix};
use super::sums::rounded;
use super::write::written;
use crate::xlsx::reference::{Area, CellReference};

/// What an unread reference stands for where a value is needed.
static UNREAD: Value = Value::Error(ErrorValue::Value);

/// A rectangle of values in row order.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Array {
    columns: usize,
    values: Vec<Value>,
}

impl Array {
    /// The number of values in a row.
    #[must_use = "this only returns the value"]
    pub const fn columns(&self) -> usize {
        self.columns
    }

    /// The value at `row` and `column`, each counted from 0, or `None` outside the rectangle.
    #[must_use = "this only returns the value"]
    pub fn get(&self, row: usize, column: usize) -> Option<&Value> {
        if column >= self.columns {
            return None;
        }
        self.values.get(row * self.columns + column)
    }

    /// An array of the size of `self` whose values are `map` of each of its values.
    pub(super) fn mapped(&self, map: impl Fn(&Value) -> Value) -> Self {
        Self {
            columns: self.columns,
            values: self.values.iter().map(map).collect(),
        }
    }

    /// The rectangle of `values`, in row order, `columns` to a row; `None` when `columns` is 0,
    /// when there is no value, or when the last row is not whole.
    #[must_use = "this only builds the value"]
    pub fn new(columns: usize, values: Vec<Value>) -> Option<Self> {
        if columns == 0 || values.is_empty() || !values.len().is_multiple_of(columns) {
            return None;
        }
        Some(Self { columns, values })
    }

    /// The number of rows.
    #[must_use = "this only returns the value"]
    pub const fn rows(&self) -> usize {
        self.values.len() / self.columns
    }

    /// The values in row order.
    #[must_use = "this only returns the value"]
    pub fn values(&self) -> &[Value] {
        &self.values
    }
}

/// An error value (section 18.17.3), each of the production's `error-constant`s of section
/// 18.17.2.1, with the section's reason quoted in its doc.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum ErrorValue {
    /// `#DIV/0!`: "Intended to indicate when any number (including zero) or any error code is
    /// divided by zero."
    DivideByZero,
    /// `#GETTING_DATA`: "Intended to indicate when a cell reference cannot be evaluated because
    /// the value for the cell has not been retrieved or calculated."
    GettingData,
    /// `#NAME?`: "Intended to indicate when what looks like a name is used, but no such name has
    /// been defined."
    Name,
    /// `#N/A`: "Intended to indicate when a designated value is not available."
    NotAvailable,
    /// `#NULL!`: "Intended to indicate when two areas are required to intersect, but do not."
    Null,
    /// `#NUM!`: "Intended to indicate when an argument to a function has a compatible type, but
    /// has a value that is outside the domain over which that function is defined", and "that the
    /// result of a function cannot be represented in a value of the specified type, typically
    /// due to extreme magnitude."
    Number,
    /// `#REF!`: "Intended to indicate when a cell reference cannot be evaluated."
    Reference,
    /// `#VALUE!`: "Intended to indicate when an incompatible type argument is passed to a
    /// function, or an incompatible type operand is used with an operator."
    Value,
}

impl ErrorValue {
    /// Every error value, in the production's order.
    pub const ALL: [Self; 8] = [
        Self::DivideByZero,
        Self::NotAvailable,
        Self::Name,
        Self::Null,
        Self::Number,
        Self::Reference,
        Self::Value,
        Self::GettingData,
    ];

    /// The error value `text` is, such as `#N/A` (the text is read as written, in capitals), or
    /// `None` when it is none of them.
    #[must_use = "this only returns the value"]
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|value| value.text() == text)
    }

    /// The constant as a formula writes it, such as `#N/A`.
    #[must_use = "this only returns the value"]
    pub const fn text(self) -> &'static str {
        match self {
            Self::DivideByZero => "#DIV/0!",
            Self::GettingData => "#GETTING_DATA",
            Self::Name => "#NAME?",
            Self::NotAvailable => "#N/A",
            Self::Null => "#NULL!",
            Self::Number => "#NUM!",
            Self::Reference => "#REF!",
            Self::Value => "#VALUE!",
        }
    }
}

impl fmt::Display for ErrorValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.text())
    }
}

/// What an expression gives: a value, an array of values, or references, which stay references
/// until a function or an operator reads them.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Operand {
    /// A rectangle of values.
    Array(Array),
    /// Cells of a sheet.
    References(References),
    /// One value.
    Value(Value),
}

/// How an operand gives its values: an array, or one value.
enum Shape<'operand> {
    Array(&'operand Array),
    Value(&'operand Value),
}

/// The value of a formula (ECMA-376 Part 1, section 18.17.2.6: "`SpreadsheetML` formulas support
/// the following types: array, error, logical, number, and text."), with officekit's own
/// `Blank`.
///
/// An array is an [`Array`] and is no `Value`; an [`Operand`] holds either.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Value {
    /// The value of a cell that holds nothing. The standard's types have no blank: this one is
    /// officekit's own, for the functions that tell a blank from an empty text.
    Blank,
    /// A logical value.
    Boolean(bool),
    /// An error value.
    Error(ErrorValue),
    /// A number: an IEEE double. A date is a number too, the serial number of a day in the
    /// workbook's date system (section 18.17.4); nothing here makes a date.
    Number(f64),
    /// Text.
    Text(String),
}

/// `value` as text, where a text is needed: `&` joins what this gives.
///
/// The standard leaves the conversion open; officekit's is the one that gives the values Excel
/// stores. Text is itself; a number is the shortest text that reads back as the same double, in
/// the general form with no exponent unless the number is 1E21 or more, or under 1E-6 (and
/// then, as Excel writes it, `1.5E+21` and `1E-07`), and its zero, negative zero too, is `0`; a
/// logical value is `TRUE` or `FALSE`; a blank is the empty text.
///
/// # Errors
///
/// The error, when `value` is an error.
pub fn text(value: &Value) -> Result<String, ErrorValue> {
    match value {
        Value::Blank => Ok(String::new()),
        Value::Boolean(true) => Ok("TRUE".to_owned()),
        Value::Boolean(false) => Ok("FALSE".to_owned()),
        Value::Error(error) => Err(*error),
        Value::Number(number) => Ok(number_text(*number)),
        Value::Text(text) => Ok(text.clone()),
    }
}

/// `value` as a number, where a number is needed (section 18.17.2.6 leaves the conversions to
/// the implementation, as the module's doc says).
///
/// A number is itself; a logical value is 1 or 0; a blank is 0; text is the number it reads as by
/// the standard's lexical form of a number (section 18.17.5.3: "a base 10 mantissa followed,
/// optionally, by the character "E" or "e", followed by a base 10 exponent"), with a sign and
/// with white space around it, and an error is that error. Any other text, the empty text too,
/// and a number beyond the largest double, is `#VALUE!`. Text in a form that depends on a place
/// (a date, a currency sign, a comma as the decimal mark, a percent sign) is not read as a
/// number: officekit has no locale.
///
/// # Errors
///
/// The error, when `value` is an error, and `#VALUE!` for text that is no number.
pub fn number(value: &Value) -> Result<f64, ErrorValue> {
    match value {
        Value::Blank => Ok(0.0),
        Value::Boolean(logical) => Ok(f64::from(u8::from(*logical))),
        Value::Error(error) => Err(*error),
        Value::Number(number) => Ok(*number),
        Value::Text(text) => read_number(text).ok_or(ErrorValue::Value),
    }
}

/// `value` as a logical value, where one is needed (section 18.17.2.6 leaves the conversions to
/// the implementation, as the module's doc says).
///
/// A logical value is itself; a number is true when it is not zero; a blank is false; text is
/// true for `TRUE` and false for `FALSE`, in any case, and an error is that error. Any other
/// text is `#VALUE!`.
///
/// # Errors
///
/// The error, when `value` is an error, and `#VALUE!` for text that is neither `TRUE` nor
/// `FALSE`.
pub fn logical(value: &Value) -> Result<bool, ErrorValue> {
    match value {
        Value::Blank => Ok(false),
        Value::Boolean(logical) => Ok(*logical),
        Value::Error(error) => Err(*error),
        Value::Number(number) => Ok(*number != 0.0),
        Value::Text(text) if text.eq_ignore_ascii_case("TRUE") => Ok(true),
        Value::Text(text) if text.eq_ignore_ascii_case("FALSE") => Ok(false),
        Value::Text(_) => Err(ErrorValue::Value),
    }
}

/// The first value of `operand`, the one a single-cell formula takes.
///
/// Section 18.17.2.7: "When a single-cell formula results in multiple values, the designated
/// cell takes on the first of those values", as `SIN({0.3,0.4,0.5})` stores `SIN(0.3)`.
///
/// A value is itself. References hold no value here: they give `#VALUE!`, and [`single`] is what
/// picks a cell of them.
#[must_use = "this only returns the value"]
pub fn first(operand: &Operand) -> Value {
    match operand {
        Operand::Array(array) => array.get(0, 0).cloned().unwrap_or(Value::Blank),
        Operand::References(_) => UNREAD.clone(),
        Operand::Value(value) => value.clone(),
    }
}

/// `left` and `right` under the infix operator `operator`, neither a reference.
///
/// An error in an operand is the result, the left one's before the right one's (section
/// 18.17.2.2 leaves the choice between two different errors unspecified). Then the arithmetic
/// operators and `&` convert their operands with [`number`] and [`text`]; the comparisons
/// compare as [`compare`] says. The reference operators have no meaning on values, and "If the
/// semantics of an operator having a given operand are not specified by ECMA-376, the result is
/// #VALUE!": they give `#VALUE!`.
#[must_use = "this only returns the value"]
pub fn infix(operator: Infix, left: &Value, right: &Value) -> Value {
    if let Some(error) = first_error(left, right) {
        return Value::Error(error);
    }
    match operator {
        Infix::Add | Infix::Divide | Infix::Multiply | Infix::Power | Infix::Subtract => {
            arithmetic(operator, left, right)
        }
        Infix::Concatenate => match (text(left), text(right)) {
            (Ok(mut joined), Ok(second_text)) => {
                joined.push_str(&second_text);
                Value::Text(joined)
            }
            (Err(error), _) | (_, Err(error)) => Value::Error(error),
        },
        Infix::Equal => Value::Boolean(compare(left, right).is_eq()),
        Infix::Greater => Value::Boolean(compare(left, right).is_gt()),
        Infix::GreaterOrEqual => Value::Boolean(compare(left, right).is_ge()),
        Infix::Less => Value::Boolean(compare(left, right).is_lt()),
        Infix::LessOrEqual => Value::Boolean(compare(left, right).is_le()),
        Infix::NotEqual => Value::Boolean(compare(left, right).is_ne()),
        Infix::Intersection | Infix::Range | Infix::Union => Value::Error(ErrorValue::Value),
    }
}

/// `left` and `right` under `operator`, element by element where one is an array.
///
/// An array and an array give an array of the larger number of rows and of columns. An array of
/// one row is repeated along every row of the result and one of one column along every column,
/// so a 1 by 1 array is repeated both ways; a place beyond the repeated extents of either is
/// `#N/A`. Section 18.17.2.2 states no rule for arrays of different sizes: this is officekit's
/// own, the value Excel stores. A value pairs with every element of an array. Two values are
/// [`infix`]. A reference is not read here, for reading needs the workbook: the caller turns it
/// into a value or an array first, and one left in gives `#VALUE!`.
#[must_use = "this only returns the value"]
pub fn infix_operands(operator: Infix, left: &Operand, right: &Operand) -> Operand {
    match (shape(left), shape(right)) {
        (Shape::Value(first_value), Shape::Value(second_value)) => {
            Operand::Value(infix(operator, first_value, second_value))
        }
        (Shape::Array(array), Shape::Value(value)) => {
            Operand::Array(array.mapped(|element| infix(operator, element, value)))
        }
        (Shape::Value(value), Shape::Array(array)) => {
            Operand::Array(array.mapped(|element| infix(operator, value, element)))
        }
        (Shape::Array(first_array), Shape::Array(second_array)) => {
            let columns = first_array.columns.max(second_array.columns);
            let rows = first_array.rows().max(second_array.rows());
            let mut values = Vec::with_capacity(columns * rows);
            for row in 0..rows {
                for column in 0..columns {
                    values.push(
                        match (
                            repeated(first_array, row, column),
                            repeated(second_array, row, column),
                        ) {
                            (Some(first_value), Some(second_value)) => {
                                infix(operator, first_value, second_value)
                            }
                            _ => Value::Error(ErrorValue::NotAvailable),
                        },
                    );
                }
            }
            Operand::Array(Array { columns, values })
        }
    }
}

/// The value of `array` at `row` and `column` of a larger result, a one-row array read at its
/// only row and a one-column array at its only column; `None` beyond what that gives.
pub(super) fn repeated(array: &Array, row: usize, column: usize) -> Option<&Value> {
    array.get(
        if array.rows() == 1 { 0 } else { row },
        if array.columns == 1 { 0 } else { column },
    )
}

/// `value` under the postfix operator `operator`: `%` divides by 100, after [`number`].
#[must_use = "this only returns the value"]
pub fn postfix(operator: Postfix, value: &Value) -> Value {
    if let Value::Error(error) = value {
        return Value::Error(*error);
    }
    match operator {
        Postfix::Percent => match number(value) {
            Ok(number) => finite(number / 100.0),
            Err(error) => Value::Error(error),
        },
    }
}

/// `operand` under `operator`, element by element where it is an array. A reference gives
/// `#VALUE!`, as [`infix_operands`] says.
#[must_use = "this only returns the value"]
pub fn postfix_operand(operator: Postfix, operand: &Operand) -> Operand {
    match shape(operand) {
        Shape::Array(array) => Operand::Array(array.mapped(|element| postfix(operator, element))),
        Shape::Value(value) => Operand::Value(postfix(operator, value)),
    }
}

/// `value` under the prefix operator `operator`: `-` negates after [`number`], and `+` gives
/// its operand unchanged, text too.
#[must_use = "this only returns the value"]
pub fn prefix(operator: Prefix, value: &Value) -> Value {
    if let Value::Error(error) = value {
        return Value::Error(*error);
    }
    match operator {
        Prefix::Minus => match number(value) {
            Ok(number) => finite(-number),
            Err(error) => Value::Error(error),
        },
        Prefix::Plus => value.clone(),
    }
}

/// `operand` under `operator`, element by element where it is an array. A reference gives
/// `#VALUE!`, as [`infix_operands`] says.
#[must_use = "this only returns the value"]
pub fn prefix_operand(operator: Prefix, operand: &Operand) -> Operand {
    match shape(operand) {
        Shape::Array(array) => Operand::Array(array.mapped(|element| prefix(operator, element))),
        Shape::Value(value) => Operand::Value(prefix(operator, value)),
    }
}

/// The one cell of `references` a formula in the cell `at` reads where it needs one value.
///
/// References of one cell are that cell; one area is its cell in the row or the column of `at`:
/// an area of one column gives its cell in the row of `at`, an area of one row its cell in the
/// column of `at`, and a larger area `at` itself, when `at` is inside it. Section 18.17.2.2
/// states: "When a range is passed to a function which expects only a single cell, a test is
/// made to discover whether the calling cell intersects that range at any point horizontally or
/// vertically." It says nothing of a union, and it states: "It the semantics of an operator
/// having a given operand are not specified by ECMA-376, the result is #VALUE!".
///
/// # Errors
///
/// `#VALUE!` for references of more than one area, and for one area of more than one cell that
/// does not cross the row or the column of `at`.
pub fn single(references: &References, at: CellReference) -> Result<CellReference, ErrorValue> {
    let cells: u64 = references
        .areas
        .iter()
        .map(|reference| {
            let area = reference.area;
            u64::from(area.last_column - area.first_column + 1)
                * u64::from(area.last_row - area.first_row + 1)
        })
        .sum();
    if cells == 1 {
        return references
            .areas
            .first()
            .map(|reference| {
                CellReference::new(reference.area.first_column, reference.area.first_row)
            })
            .ok_or(ErrorValue::Value);
    }
    match references.areas.as_slice() {
        [reference] => cross(&reference.area, at).ok_or(ErrorValue::Value),
        _ => Err(ErrorValue::Value),
    }
}

/// How `+`, `-`, `*`, `/` and `^` combine `left` and `right`, neither an error.
///
/// Section 18.17.5.2 gives the number its value space, "the values (-1)^s × m × 2^n, where s is 0
/// or 1, m is an integer greater than or equal to 0 and less than 2^53, and n is an integer
/// between -1074 and 971, inclusive", and a sum or a difference is the exact result in that
/// space, where Excel shows 0 for the residue of a formula's last operation.
fn arithmetic(operator: Infix, left: &Value, right: &Value) -> Value {
    let (first_number, second_number) = match (number(left), number(right)) {
        (Ok(first_number), Ok(second_number)) => (first_number, second_number),
        (Err(error), _) | (_, Err(error)) => return Value::Error(error),
    };
    match operator {
        Infix::Add => finite(first_number + second_number),
        Infix::Divide => {
            if second_number == 0.0 {
                Value::Error(ErrorValue::DivideByZero)
            } else {
                finite(first_number / second_number)
            }
        }
        Infix::Multiply => finite(first_number * second_number),
        Infix::Power => power(first_number, second_number),
        Infix::Subtract => finite(first_number - second_number),
        Infix::Concatenate
        | Infix::Equal
        | Infix::Greater
        | Infix::GreaterOrEqual
        | Infix::Intersection
        | Infix::Less
        | Infix::LessOrEqual
        | Infix::NotEqual
        | Infix::Range
        | Infix::Union => Value::Error(ErrorValue::Value),
    }
}

/// The order of two values that are no error: the comparison operators' order, which is
/// officekit's own where the standard is silent, and the one Excel gives.
///
/// Two numbers compare as numbers, two texts without regard to case (section 18.17.2.2's rule
/// that "Text is compared without regard to case", by their characters' order after a simple
/// case fold: a character becomes its lower case when that is one character), and two logical
/// values with false before true. Values of different kinds are not converted: every number is
/// before every text, and every text before every logical value. A blank compares as 0 with a
/// number, as the empty text with a text, and as false with a logical value.
#[must_use = "this only returns the value"]
pub fn compare(left: &Value, right: &Value) -> Ordering {
    match (left, right) {
        (Value::Number(first_number), Value::Number(second_number)) => {
            compare_numbers(*first_number, *second_number)
        }
        (Value::Text(first_text), Value::Text(second_text)) => {
            compare_texts(first_text, second_text)
        }
        (Value::Boolean(first_logical), Value::Boolean(second_logical)) => {
            first_logical.cmp(second_logical)
        }
        (Value::Blank, Value::Blank) => Ordering::Equal,
        (Value::Blank, Value::Number(number)) => compare_numbers(0.0, *number),
        (Value::Number(number), Value::Blank) => compare_numbers(*number, 0.0),
        (Value::Blank, Value::Text(text)) => compare_texts("", text),
        (Value::Text(text), Value::Blank) => compare_texts(text, ""),
        (Value::Blank, Value::Boolean(logical)) => false.cmp(logical),
        (Value::Boolean(logical), Value::Blank) => logical.cmp(&false),
        _ => rank(left).cmp(&rank(right)),
    }
}

/// Two numbers in order, zero and negative zero the same.
///
/// Section 18.17.5.2 gives the number its value space, "the values (-1)^s × m × 2^n, where s is 0
/// or 1, m is an integer greater than or equal to 0 and less than 2^53, and n is an integer
/// between -1074 and 971, inclusive", and two numbers compare as values of it, where Excel
/// treats two numbers that agree to 15 significant digits as equal.
fn compare_numbers(left: f64, right: f64) -> Ordering {
    (left + 0.0).total_cmp(&(right + 0.0))
}

/// Two texts in the order of their characters after a simple case fold.
fn compare_texts(left: &str, right: &str) -> Ordering {
    left.chars().map(fold).cmp(right.chars().map(fold))
}

/// The cell of `area` that is in the row or the column of `at`, when there is one.
fn cross(area: &Area, at: CellReference) -> Option<CellReference> {
    let in_column = (area.first_column..=area.last_column).contains(&at.column);
    let in_row = (area.first_row..=area.last_row).contains(&at.row);
    if in_column && in_row {
        Some(at)
    } else if in_row && area.first_column == area.last_column {
        Some(CellReference::new(area.first_column, at.row))
    } else if in_column && area.first_row == area.last_row {
        Some(CellReference::new(at.column, area.first_row))
    } else {
        None
    }
}

/// The error of `left` if it is one, else the error of `right` if it is one.
const fn first_error(left: &Value, right: &Value) -> Option<ErrorValue> {
    match (left, right) {
        (Value::Error(error), _) | (_, Value::Error(error)) => Some(*error),
        _ => None,
    }
}

/// `number` as a value, or `#NUM!` when it is no finite number.
const fn finite(number: f64) -> Value {
    if number.is_finite() {
        Value::Number(number)
    } else {
        Value::Error(ErrorValue::Number)
    }
}

/// A character as its lower case when that is one character.
pub(super) fn fold(character: char) -> char {
    let mut lower = character.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(single), None) => single,
        _ => character,
    }
}

/// `base` to the power `exponent`.
///
/// Section 18.17.7.255, for `POWER`: "x is zero and y is less than or equal to zero, #DIV/0! is
/// returned." A negative base with an exponent that is no whole number is `#NUM!`, and so is a
/// result that is no finite number.
fn power(base: f64, exponent: f64) -> Value {
    if base == 0.0 && exponent <= 0.0 {
        Value::Error(ErrorValue::DivideByZero)
    } else if base < 0.0 && exponent.fract() != 0.0 {
        Value::Error(ErrorValue::Number)
    } else {
        finite(base.powf(exponent))
    }
}

/// `number` as text: see [`text`].
///
/// The number is taken to 15 significant digits, half away from zero, and written in `written`'s
/// general form with the zeros of the fraction dropped. The standard states no text form of a
/// number inside a formula, and 15 digits is the value Excel stores, where `written`, the form of
/// a cell's `v` (section 18.17.6.6), keeps as many as read back as the same double.
fn number_text(number: f64) -> String {
    if number == 0.0_f64 {
        return "0".to_owned();
    }
    let exponent = format!("{number:e}")
        .split_once('e')
        .and_then(|(_mantissa, power)| power.parse::<i64>().ok());
    let Some(places) = exponent.map(|power| 14 - power) else {
        return written(number);
    };
    let taken = rounded(number, places);
    written(if taken.is_finite() { taken } else { number })
}

/// The order of the kinds of value: numbers, then texts, then logical values.
const fn rank(value: &Value) -> u8 {
    match value {
        Value::Blank | Value::Number(_) => 0,
        Value::Text(_) => 1,
        Value::Boolean(_) => 2,
        Value::Error(_) => 3,
    }
}

/// The number `text` reads as by section 18.17.5.3's lexical form, around which white space may
/// stand: an optional sign, a mantissa of digits with an optional full stop, and an optional `E`
/// or `e` with an optional sign and digits. `None` for other text and for a number beyond the
/// largest double.
fn read_number(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    let body = trimmed.strip_prefix(['+', '-']).unwrap_or(trimmed);
    let (mantissa, exponent) = match body.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, Some(exponent)),
        None => (body, None),
    };
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let digits = |run: &str| run.bytes().all(|byte| byte.is_ascii_digit());
    let exponent_ok = exponent.is_none_or(|run| {
        let unsigned = run.strip_prefix(['+', '-']).unwrap_or(run);
        !unsigned.is_empty() && digits(unsigned)
    });
    if whole.is_empty() && fraction.is_empty()
        || !digits(whole)
        || !digits(fraction)
        || !exponent_ok
    {
        return None;
    }
    trimmed
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())
}

/// The shape of `operand`; a reference is an unread value, `#VALUE!`.
const fn shape(operand: &Operand) -> Shape<'_> {
    match operand {
        Operand::Array(array) => Shape::Array(array),
        Operand::References(_) => Shape::Value(&UNREAD),
        Operand::Value(value) => Shape::Value(value),
    }
}
