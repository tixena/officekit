//! The functions of lookups and references (ECMA-376 Part 1, section 18.17.7): a value looked for
//! in a row or a column (`VLOOKUP`, `HLOOKUP`, `LOOKUP`, `MATCH`), a value or a reference picked by
//! its place (`INDEX`), a reference built while the formula is worked out (`OFFSET`, `INDIRECT`),
//! the number of a row (`ROW`), and what a link shows (`HYPERLINK`).
//!
//! officekit's choices where the sections are silent, shared by every function here:
//!
//! - A reference a function gives stays a reference, its cells read only when its value is used.
//! - A number read as a place, a size or a choice is truncated toward zero, as [`whole`] does.
//! - A table is an array; one value, as an array of one ("When a function expects a multi-valued
//!   argument but a single-valued expression is passed, that single-valued argument is treated
//!   as a 1x1 array", section 18.17.2.4); or references of one area. An error value given as a
//!   table, a reference or a looked-up value is the result.
//! - An argument omitted, with no comma, takes its section's default. The sections' syntax shows
//!   an argument may be omitted and says nothing of one written empty after its comma, as the last
//!   of `VLOOKUP(1,A1:B9,2,)`: officekit reads it as Excel does, as the empty value of its type.
//!   The context gives it as a blank, which is FALSE where a logical value is needed, 0 where a
//!   number is and the empty text where text is, so that this `VLOOKUP` is an exact match.
//!   `OFFSET`'s `height` and `width` are the exception: written empty, each is the reference's
//!   own, the default of one omitted, which is the value Excel stores.

#[cfg(test)]
mod tests;

use core::cmp::Ordering;
use core::ops::Range;

use super::book::{
    Definition, Reference, References, Sheets, prefixed, references_at, resolve, resolve_r1c1,
    structured,
};
use super::criteria::wildcard;
use super::evaluate::Why;
use super::functions::{Argument, Context};
use super::parse::{Expression, parse};
use super::value::{Array, ErrorValue, Operand, Value, compare};
use crate::xlsx::reference::{Absolute, Area, LAST_COLUMN, LAST_ROW};

/// What a function reads a table from: values, or one area of cells.
#[derive(Debug)]
enum Grid {
    /// Values the formula wrote or worked out.
    Array(Array),
    /// The cells of one area, on the sheets the reference names.
    Cells(Reference),
}

/// A row or a column of a [`Grid`], counted from 0.
#[derive(Clone, Copy, Debug)]
enum Line {
    Column(usize),
    Row(usize),
}

/// How [`find`] finds a value.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Mode {
    /// In descending order, the smallest value at least the one looked for.
    AtLeast,
    /// In ascending order, the largest value at most the one looked for.
    AtMost,
    /// The first value equal to the one looked for.
    Exact,
}

/// Why a function stops before its last step: an error value that is its result, or a [`Why`]
/// to pass on.
#[derive(Debug)]
enum Stop {
    Error(ErrorValue),
    Why(Why),
}

impl Grid {
    /// The number of columns.
    fn columns(&self) -> usize {
        match self {
            Self::Array(array) => array.columns(),
            Self::Cells(reference) => size(reference.area.first_column, reference.area.last_column),
        }
    }

    /// The number of rows.
    fn rows(&self) -> usize {
        match self {
            Self::Array(array) => array.rows(),
            Self::Cells(reference) => size(reference.area.first_row, reference.area.last_row),
        }
    }
}

impl From<ErrorValue> for Stop {
    fn from(error: ErrorValue) -> Self {
        Self::Error(error)
    }
}

impl From<Why> for Stop {
    fn from(why: Why) -> Self {
        Self::Why(why)
    }
}

/// `HLOOKUP` (section 18.17.7.143): "Performs a horizontal search for a value in the top row of a
/// table or an array, noting the column in which the matching value is found. From that column,
/// the value from a given row is returned."
///
/// - `lookup-value`: "The value to be located in the first row of the table. If range-lookup is
///   FALSE and lookup-value is a string, the wildcard characters, question mark (?) and asterisk
///   (*), can be included in lookup-value. A question mark matches any single character; an
///   asterisk matches any sequence of characters. To find a question mark or asterisk, use a
///   tilde (~) before the character."
/// - `table-array`: "Designates the table of information to be searched. The values in the first
///   row of table-array can be text, numbers, or logical values. If range-lookup-flag is TRUE, the
///   values in the first row of table-array shall be placed in "ascending order", as follows: …,
///   -2, -1, 0, 1, 2, …, A–Z, FALSE, TRUE. If range-lookup-flag is FALSE, table-array's values
///   need not be sorted. Uppercase and lowercase text is treated as equivalent."
/// - `row-index-num`: "The row number in table-array from which the matching value is to be
///   returned."
/// - `range-lookup-flag`: "Specifies whether HLOOKUP is to find an exact or approximate match. If
///   TRUE or omitted, an approximate match is returned. That is, if an exact match is not found,
///   the next largest value that is less than lookup-value is returned. If FALSE, an exact match
///   is performed."
///
/// "Return Type and Value: any – The value from a given row number, where the column is
/// determined by a search of the top row looking for a match with a given value. However, if An
/// exact match is performed, but no match is found, #N/A is returned. row-index-num is less than
/// 1, #VALUE! is returned. row-index-num is greater than the number of rows in table-array, #REF!
/// is returned. lookup-value is smaller than the smallest value in the first row of table-array,
/// #N/A is returned."
///
/// The search is [`find`]'s, exact or at most the value: of the table only the top row and the
/// cell found are read. A `range-lookup-flag` written empty is FALSE, an exact match, as Excel
/// reads it.
pub(super) fn hlookup(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    settled(searched_table(arguments, context, true))
}

/// `HYPERLINK` (section 18.17.7.145): "Creates a shortcut that opens a document stored on a
/// network server, an intranet, or the Internet. When the cell that contains the HYPERLINK
/// function call is clicked, the file stored at link-location is opened."
///
/// - `link-location`: "The location to be opened as text."
/// - `friendly-name`: "The value that is displayed in the cell. If omitted, the cell displays
///   link-location. ... If the evaluation of friendly-name results in an error value, the cell
///   displays that error value rather than the jump text."
///
/// "Return Type and Value: text – The value of friendly-name, if it is specified; otherwise, the
/// value of link-location."
///
/// The value is what the cell shows; nothing is opened, and no link is added to the sheet's own
/// hyperlinks. The section gives `friendly-name` the types "text, number, name" and shows a
/// number with it, which "text" contradicts: officekit gives the friendly name's value as it is
/// worked out, the value Excel stores. A `friendly-name` written empty is the blank the context
/// gives it. An error value as `link-location` is the result.
pub(super) fn hyperlink(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    settled(shown(arguments, context))
}

/// `INDEX` (section 18.17.7.166): "Locates a value or the reference to a value from within a
/// table or range. There are two forms of the INDEX function: the array form and the reference
/// form."
///
/// - `array`: "Table or range to be searched. If array contains only one row, the corresponding
///   row-number argument is optional. If array contains only one column, the corresponding
///   column-number argument is optional."
/// - `reference`: "A reference to one or more cell ranges. If each area (§18.17.2.3) in reference
///   contains only one row, row-number is optional. If each area contains only one column,
///   column-number is optional."
/// - `row-number` and `column-number`: "If both the row-number and column-number arguments are
///   used, INDEX returns the value (or reference) in the cell at the intersection of row-number
///   and column-number. If array has more than one row and more than one column, and only
///   row-number or column-number is used, INDEX returns an array of the entire row or column in
///   array. If row-number or column-number, but not both, is 0, INDEX returns the array of values
///   for the entire column or row, respectively. In the reference form, if row-number and
///   column-number are both omitted, INDEX returns the area in reference specified by
///   area-number."
/// - `area-number`: "Indicates a range in reference from which to return the intersection of
///   row-number and column-number. The first area selected or entered is numbered 1, the second 2,
///   and so on. If area-number is omitted, 1 is assumed."
///
/// "Return Type and Value: various – For the array form, returns a single value, a whole row, or a
/// whole column from a table or an array, depending on the presence and values of the row and
/// column number indexes. For the reference form, returns a single reference, a whole row, or a
/// whole column from a reference, depending on the presence and values of the row and column
/// number indexes, and the area number. However, for the array form row-number is outside the
/// bounds of array, #REF! is returned. column-number is outside the bounds of array, #REF! is
/// returned. For the reference form row-number is outside the bounds of reference, #REF! is
/// returned. column-number is outside the bounds of reference, #REF! is returned. area-number is
/// outside the bounds of reference, #REF! is returned."
///
/// The form is the first argument's: references give the reference form, whose result is a
/// reference, so that `SUM(A1:INDEX(A:A,5))` reads a range; anything else the array form, whose
/// result is one value or an array. A row-number or column-number omitted, written empty or 0
/// takes every row or column, which is the one row or column there is when there is one; an
/// area-number written empty is 0, outside the bounds. officekit's choices: both 0 gives the whole
/// array or area; an array is one area, its number 1. A negative row-number or column-number is
/// outside the bounds and gives `#REF!`, and one index into an array or a reference of more than
/// one row and more than one column gives the whole row or column, which a plain formula reads by
/// implicit intersection (section 18.17.2.2): both are the section's, where Excel stores `#VALUE!`
/// and `#REF!` respectively.
///
/// The section says "If array contains only one row, the corresponding row-number argument is
/// optional", and the same of each area of a reference, but not how a lone number is read there.
/// officekit reads it as Excel does, the value Excel stores: when the array, or each area of the
/// reference, has one row and only row-number is written, that number is the column, so that
/// `INDEX({"a","b"},2)` is "b" and `INDEX(A1:C1,2)` is B1. An array of one column reads it as the
/// row.
pub(super) fn index(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    settled(picked(arguments, context))
}

/// `INDIRECT` (section 18.17.7.167): "Locates the reference specified by ref-text and evaluates
/// that reference to get to its underlying value."
///
/// - `ref-text`: "If ref-text refers to another workbook (i.e., it's an external reference), that
///   other workbook shall be open."
/// - `A1-ref-style-flag`: "Specifies the kind of reference that is contained in the cell ref-text.
///   If TRUE or omitted, ref-text is interpreted as an A1-style reference (§18.17.2.3.1);
///   otherwise, ref-text is interpreted as an R1C1-style reference (§18.17.2.3.2)."
///
/// "Return Type and Value: any – The underlying value of the location referred to by ref-text.
/// However, if ref-text is not a cell reference, #REF! is returned. ref-text refers to another
/// workbook yet that other workbook is not currently open, the return value is unspecified.
/// ref-text is a name, then the content of the named expression can have implementation-defined
/// constraints."
///
/// The text is read by [`resolve`], or by [`resolve_r1c1`] relative to the formula's own cell,
/// and failing that as a defined name. The result is the reference, read when its value is used.
/// officekit's constraint on a name: its formula is a reference expression, as [`references_at`]
/// reads one; any other is `#REF!`. An A1-style text that is a structured reference, such as
/// `Table1[Amount]`, is read by [`structured`] before a name is looked up, "Locates the reference
/// specified by ref-text": `[#This Row]` and `@` take the formula's own row, and a table that is
/// not found, or a reference [`structured`] cannot resolve, is `#REF!`. The R1C1 style reads no
/// structured reference. officekit opens no other workbook: a text that names one
/// leaves the formula as [`Why::ExternalWorkbook`]. An `A1-ref-style-flag` written empty is FALSE,
/// the R1C1 style, as Excel reads it.
pub(super) fn indirect(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    settled(named_reference(arguments, context))
}

/// `LOOKUP` (section 18.17.7.202): "The vector form looks in a vector for a value, and returns a
/// value from the same position in a second vector. The array form looks in the first row or
/// column of an array for the specified value and returns a value from the same position in the
/// last row or column of that array."
///
/// - `lookup-value`: "The value to search for in lookup-vector (or array)."
/// - `lookup-vector`: "A range that contains only one row or one column. ... These values shall be
///   placed in "ascending" order, as follows: …, -2, -1, 0, 1, 2, …, A–Z, FALSE, TRUE. Upper- and
///   lowercase strings are equivalent. If LOOKUP can't find the lookup-value, it matches the
///   largest value in lookup-vector (or array) that is less than or equal to lookup-value."
/// - `result-vector`: "A range that contains only one row or column. It shall be the same size as
///   lookup-vector."
/// - `array`: "A range of cells whose values are to be compared with lookup-value. ... If array
///   covers an area that has more columns than rows, lookup-value is searched for in the first
///   row. If array is square or has more rows than columns, lookup-value is searched for in the
///   first column."
///
/// "Return Type and Value: any – The vector form looks in a vector for a value, and returns a
/// value from the same position in a second vector. The array form looks in the first row or
/// column of an array for the specified value and returns a value from the same position in the
/// last row or column of that array. However, if lookup-value is smaller than the smallest value
/// in lookup-vector (or the first row or column of array), the return value is unspecified. The
/// size of the range specified by result-vector is not the same as that specified by
/// lookup-vector, the return value is unspecified. The values in lookup-vector (or array) are not
/// in "ascending" order, the return value is unspecified."
///
/// Two arguments are the array form, three the vector form; the search is [`find`]'s, at most the
/// value. officekit's choices, those of Excel: a value smaller than every value is `#N/A`; a
/// vector is searched along its first row or column as the array form chooses; the result vector
/// is read along its first row when it has more columns than rows, down its first column when it
/// has more rows, and as the lookup vector for one cell, at the place found counted from its first
/// cell, past its last cell too while on the sheet, and `#N/A` past the end of an array.
///
/// A result vector of more than one row and more than one column is `#N/A`: the section requires
/// "A range that contains only one row or column", and `#N/A` is the value Excel stores. A lookup
/// vector of several rows and several columns with a result vector of one row or one column keeps
/// the reading above, for no evidence shows the value Excel stores for it.
pub(super) fn lookup(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    settled(looked_up(arguments, context))
}

/// `MATCH` (section 18.17.7.204): "Locates the relative position of an array item that matches a
/// specified value in a specified order. MATCH shall not distinguish between uppercase and
/// lowercase letters when matching strings."
///
/// - `lookup-value`: "The value to search for in lookup-array. If match-type is 0 and lookup-value
///   is a string, the wildcard characters, question mark (?) and asterisk (*), can be used in
///   lookup-value. A question mark matches any single character; an asterisk matches any sequence
///   of characters. To locate a question mark or asterisk, precede that character with a tilde
///   (~)."
/// - `lookup-array`: "A contiguous range of cells containing possible lookup values."
/// - `match-type`: "Specifies how lookup-value is matched with values in lookup-array": -1 "Finds
///   the smallest value that is greater than or equal to lookup-value. The values in lookup-array
///   shall be placed in "descending" order: TRUE, FALSE, Z–A, …, 2, 1, 0, -1, -2, …"; 0 "Finds
///   the first value that is exactly equal to lookup-value. The values in lookup-array can be in
///   any order."; 1 or omitted "Finds the largest value that is less than or equal to
///   lookup-value. The values in lookup-array shall be placed in "ascending" order: …, -2, -1, 0,
///   1, 2, …, A–Z, FALSE, TRUE."
///
/// "Return Type and Value: number – The relative position of an array item that matches a
/// specified value in a specified order. However, if No match is found, #N/A is returned.
/// match-type's value is out-of-bounds, #NUM! is returned."
///
/// The search is [`find`]'s, the position counted from 1. A `match-type` below -1 or above 1 is
/// out of bounds; one between is truncated toward zero. A `match-type` written empty is 0, as
/// Excel reads it. officekit's choice, Excel's: an array of more than one row and more than one
/// column holds no match, `#N/A`.
pub(super) fn r#match(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    settled(placed(arguments, context))
}

/// `OFFSET` (section 18.17.7.245): "Gets a reference to a range that is a specified number of
/// rows and columns from a cell or range of cells. The reference that is returned can be a single
/// cell or a range of cells. You can specify the number of rows and the number of columns to be
/// returned."
///
/// - `reference`: "Designates the base. reference shall refer to a cell or range of adjacent
///   cells."
/// - `rows`: "The number of rows, up or down, that indicates the upper-left cell of the result to
///   refer to. A positive value means below the starting reference; a negative value means above
///   the starting reference."
/// - `cols`: "The number of columns, to the left or right, that the upper-left cell of the result
///   to refer to. A positive value means to the right of the starting reference; a negative value
///   means to the left of the starting reference."
/// - `height`: "The height, in rows, of the set of cells referred to by the resulting reference.
///   This height shall be positive. If omitted, it is the same as the height of reference."
/// - `width`: "The width, in columns, of the set of cells referred to by the resulting reference.
///   The width shall be positive. If omitted, it is the same as the width of reference."
///
/// "Return Type and Value: reference – A reference to a range that is a specified size and number
/// of rows and columns from a cell or range of cells. However, if reference does not refer to a
/// cell or range of adjacent cells, #VALUE! is returned. The combination of rows and cols results
/// outside the worksheet, #REF! is returned."
///
/// The result is a reference on the base's sheets, read when its value is used. The section does
/// not say what a height or a width that is not positive gives; officekit's choice, Excel's: 0 is
/// `#REF!`, and a negative one counts up or left from the moved first cell. A result that reaches
/// past the sheet is `#REF!` too. `rows` and `cols` written empty are 0 and move nothing. The
/// section says nothing of a `height` or a `width` written empty: it is the reference's own, as
/// for one omitted, the value Excel stores.
pub(super) fn offset(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    settled(moved(arguments, context))
}

/// `ROW` (section 18.17.7.281): "Finds the number of the row(s) corresponding to reference."
///
/// - `reference`: "If omitted, the behavior is as if reference referred to the cell containing the
///   formula."
///
/// "Return Type and Value: number – If reference refers to a single cell or to a single row of
/// cells, the corresponding row is returned. If reference refers to a range of cells involving
/// multiple rows, a vertical array of the corresponding rows as numbers is returned. However, if
/// the range of cells referred to by reference is not contiguous, #REF! is returned."
///
/// The vertical array is given in an array formula; in any other formula the first row is,
/// the first of the array's values that a cell takes (section 18.17.2.7). A value that is no
/// reference is `#VALUE!`.
pub(super) fn row(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    settled(row_number(arguments, context))
}

/// `VLOOKUP` (section 18.17.7.343): "Performs a vertical search for a value in the left-most
/// column of a table or an array, noting the row in which the matching value is found. From that
/// row, the value from a given column is returned."
///
/// - `lookup-value`: "The value to be located in the left-most column of the table. If
///   range-lookup is FALSE and lookup-value is a string, the wildcard characters, question mark
///   (?) and asterisk (*), can be included in lookup-value. A question mark matches any single
///   character; an asterisk matches any sequence of characters. To find a question mark or
///   asterisk, use a tilde (~) before the character."
/// - `table-array`: "Designates the table of information to be searched. The values in the
///   left-most column of table-array can be text, numbers, or logical values. The values in the
///   left-most column of table-array shall be placed in "ascending order", as follows: …, -2, -1,
///   0, 1, 2, …, A–Z, FALSE, TRUE. Uppercase and lowercase text is treated as equivalent."
/// - `col-index-num`: "The column number in table-array from which the matching value is to be
///   returned."
/// - `range-lookup-flag`: "If TRUE or omitted, an approximate match is returned. That is, if an
///   exact match is not found, the next largest value that is less than lookup-value is returned.
///   If FALSE, an exact match is performed, in which case, the values in the left-most column of
///   table-array need not be sorted. If there are two or more values in the left-most column of
///   table-array that match lookup-value, the top-most value found is used."
///
/// "Return Type and Value: any – The value from a given row number, where the column is
/// determined by a search of the top row looking for a match with a given value. However, if An
/// exact match is performed, but no match is found, #N/A is returned. col-index-num is less than
/// 1, #VALUE! is returned. col-index-num is greater than the number of columns in table-array,
/// #REF! is returned. lookup-value is smaller than the smallest value in the left-most column of
/// table-array, #N/A is returned."
///
/// The search is [`find`]'s, exact or at most the value: of the table only the left-most column
/// and the cell found are read. The sentence on two values that match stands in the exact match's
/// part of the section, and the exact match follows it; the approximate match finds the last of
/// equal values, as Excel does. A `range-lookup-flag` written empty is FALSE, an exact match, as
/// Excel reads it.
pub(super) fn vlookup(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    settled(searched_table(arguments, context, false))
}

/// The value of `grid` at `row` and `column`, each from 0, or a whole row or column, or the whole
/// grid, where `None` takes every row or every column: a reference for cells, on their sheets,
/// and an array or one value for an array. `None` for a place outside the grid.
fn at(grid: &Grid, row: Option<usize>, column: Option<usize>) -> Option<Operand> {
    match grid {
        Grid::Array(array) => {
            let rows = taken(row, array.rows())?;
            let columns = taken(column, array.columns())?;
            let width = columns.len();
            let values: Vec<Value> = rows
                .flat_map(|each_row| {
                    columns
                        .clone()
                        .filter_map(move |each_column| array.get(each_row, each_column).cloned())
                })
                .collect();
            match values.as_slice() {
                [one] => Some(Operand::Value(one.clone())),
                _ => Array::new(width, values).map(Operand::Array),
            }
        }
        Grid::Cells(reference) => {
            let area = reference.area;
            let (first_row, last_row) = edges(row, area.first_row, area.last_row)?;
            let (first_column, last_column) = edges(column, area.first_column, area.last_column)?;
            Some(cells(
                Area::new(first_column, first_row, last_column, last_row),
                reference.sheets,
            ))
        }
    }
}

/// The references to `area` on `sheets`, unmarked.
fn cells(area: Area, sheets: Sheets) -> Operand {
    Operand::References(References::from(Reference::new(
        area,
        Absolute::default(),
        sheets,
    )))
}

/// The edges from `first` to `last`, or the one `place` steps from `first` when it is given and
/// not past `last`.
fn edges(place: Option<usize>, first: u32, last: u32) -> Option<(u32, u32)> {
    place.map_or(Some((first, last)), |steps| {
        step(first, steps, last).map(|edge| (edge, edge))
    })
}

/// Whether `found` equals `wanted` in an exact search: two numbers or two logical values by
/// [`compare`], and two texts by [`wildcard`], `wanted` the pattern.
fn equals(wanted: &Value, found: &Value) -> bool {
    match (wanted, found) {
        (Value::Text(pattern), Value::Text(text)) => wildcard(pattern, text),
        (Value::Number(_), Value::Number(_)) | (Value::Boolean(_), Value::Boolean(_)) => {
            compare(found, wanted).is_eq()
        }
        _ => false,
    }
}

/// The place, along its row or column, of the value of `values` that `wanted` finds by `mode`,
/// each value given with its place; `None` when none is found.
///
/// The sections' "ascending order", "…, -2, -1, 0, 1, 2, …, A–Z, FALSE, TRUE", is the order of
/// [`compare`]: numbers, then text without regard to case, then logical values. A value is only
/// ever compared with one of its own kind, so that one of another kind never equals it, and a
/// blank or an error value is never found.
///
/// [`Mode::Exact`] finds the first value equal to `wanted`, by [`equals`]. [`Mode::AtMost`] and
/// [`Mode::AtLeast`] are [`searched`]'s binary search for the last value at most `wanted`, or at
/// least `wanted` in a descending order.
///
/// The standard's types have no blank. A blank looked for is the number 0 in every mode, the
/// reading of Excel's stored values: in published workbooks Excel recalculated, an exact search
/// of an empty cell finds a 0 of the column, and over a column that holds empty cells and no 0 it
/// gives `#N/A`, so the blank does not equal an empty cell.
fn find(values: &[(usize, Value)], wanted: &Value, mode: Mode) -> Option<usize> {
    let zero = Value::Number(0.0);
    let looked_for = if matches!(wanted, Value::Blank) {
        &zero
    } else {
        wanted
    };
    let found = match mode {
        Mode::AtLeast => searched(values, looked_for, true)?,
        Mode::AtMost => searched(values, looked_for, false)?,
        Mode::Exact => values
            .iter()
            .position(|(_place, value)| equals(looked_for, value))?,
    };
    values.get(found).map(|(place, _value)| *place)
}

/// The first value `operand` gives: one value, an array's first, or the first cell's, a blank for
/// a cell the sheet does not hold.
fn first_value(context: &mut Context<'_>, operand: &Operand) -> Result<Value, Why> {
    let mut found = None;
    context.each(operand, |value, _source| {
        found.get_or_insert_with(|| value.clone());
    })?;
    Ok(found.unwrap_or(Value::Blank))
}

/// `argument` worked out to a logical value; `absent` for an argument omitted.
fn flag(
    context: &mut Context<'_>,
    argument: Option<&Argument<'_>>,
    absent: bool,
) -> Result<bool, Stop> {
    match argument {
        Some(given) => Ok(context.logical(given)??),
        None => Ok(absent),
    }
}

/// The grid `operand` is: an array; one value, as an array of one; or references of one area.
///
/// # Errors
///
/// The error value `operand` is, and `#VALUE!` for references of more than one area.
fn grid(operand: Operand) -> Result<Grid, ErrorValue> {
    match operand {
        Operand::Array(array) => Ok(Grid::Array(array)),
        Operand::References(references) => match references.areas.as_slice() {
            [one] => Ok(Grid::Cells(*one)),
            _ => Err(ErrorValue::Value),
        },
        Operand::Value(Value::Error(error)) => Err(error),
        Operand::Value(value) => Array::new(1, vec![value])
            .map(Grid::Array)
            .ok_or(ErrorValue::Value),
    }
}

/// The index of the last value of the run of values of `values` equal to `wanted` that starts at
/// `first`.
fn last_equal(values: &[(usize, Value)], first: usize, wanted: &Value) -> usize {
    first
        + values.get(first + 1..).map_or(0, |rest| {
            rest.iter()
                .take_while(|(_place, value)| ordered(value, wanted).is_some_and(Ordering::is_eq))
                .count()
        })
}

/// Every value of the line `which` of `grid` with its place along the line, from 0: each of an
/// array; for cells, each cell the sheet holds, so that a whole column costs the cells there are.
///
/// # Errors
///
/// `#VALUE!` for cells on a span of sheets, and a [`Why`] to pass on.
fn line(context: &mut Context<'_>, grid: &Grid, which: Line) -> Result<Vec<(usize, Value)>, Stop> {
    let reference = match grid {
        Grid::Array(array) => {
            return Ok(match which {
                Line::Column(column) => (0..array.rows())
                    .filter_map(|each| Some((each, array.get(each, column)?.clone())))
                    .collect(),
                Line::Row(row) => (0..array.columns())
                    .filter_map(|each| Some((each, array.get(row, each)?.clone())))
                    .collect(),
            });
        }
        Grid::Cells(reference) => reference,
    };
    let sheet = sheet_of(context, reference.sheets)?;
    let area = reference.area;
    let (part, along_rows) = match which {
        Line::Column(column) => {
            let Some(edge) = step(area.first_column, column, area.last_column) else {
                return Ok(Vec::new());
            };
            (Area::new(edge, area.first_row, edge, area.last_row), true)
        }
        Line::Row(row) => {
            let Some(edge) = step(area.first_row, row, area.last_row) else {
                return Ok(Vec::new());
            };
            (
                Area::new(area.first_column, edge, area.last_column, edge),
                false,
            )
        }
    };
    let places: Vec<usize> = context
        .book()
        .cells(sheet, part)
        .map(|(cell, _held)| {
            if along_rows {
                size(part.first_row, cell.row) - 1
            } else {
                size(part.first_column, cell.column) - 1
            }
        })
        .collect();
    let mut values = Vec::with_capacity(places.len());
    context.each(&cells(part, Sheets::One(sheet)), |value, _source| {
        values.push(value.clone());
    })?;
    Ok(places.into_iter().zip(values).collect())
}

/// `LOOKUP` worked out.
fn looked_up(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Stop> {
    let (wanted_argument, searched_argument, result_argument) = match arguments {
        [wanted, searched] => (wanted, searched, None),
        [wanted, searched, result] => (wanted, searched, Some(result)),
        _ => return Err(ErrorValue::Value.into()),
    };
    let wanted = sought(context, *wanted_argument)?;
    let searched = grid(context.operand(searched_argument)?)?;
    let across = searched.columns() > searched.rows();
    let values = line(
        context,
        &searched,
        if across {
            Line::Row(0)
        } else {
            Line::Column(0)
        },
    )?;
    let place = find(&values, &wanted, Mode::AtMost).ok_or(ErrorValue::NotAvailable)?;
    let found = match result_argument {
        None if across => at(&searched, Some(searched.rows() - 1), Some(place)),
        None => at(&searched, Some(place), Some(searched.columns() - 1)),
        Some(result) => {
            let vector = grid(context.operand(result)?)?;
            if vector.rows() > 1 && vector.columns() > 1 {
                return Err(ErrorValue::NotAvailable.into());
            }
            let along = if vector.rows() == 1 && vector.columns() == 1 {
                across
            } else {
                vector.columns() > vector.rows()
            };
            onward(&vector, place, along)
        }
    }
    .ok_or(ErrorValue::NotAvailable)?;
    Ok(Operand::Value(first_value(context, &found)?))
}

/// `OFFSET` worked out.
fn moved(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Stop> {
    let [base, down, right, rest @ ..] = arguments else {
        return Err(ErrorValue::Value.into());
    };
    let reference = match context.operand(base)? {
        Operand::References(references) => match references.areas.as_slice() {
            [one] => *one,
            _ => return Err(ErrorValue::Value.into()),
        },
        Operand::Value(Value::Error(error)) => return Err(error.into()),
        Operand::Array(_) | Operand::Value(_) => return Err(ErrorValue::Value.into()),
    };
    let area = reference.area;
    let rows_moved = number(context, Some(down))?.unwrap_or(0);
    let columns_moved = number(context, Some(right))?.unwrap_or(0);
    let height = number(context, rest.first().filter(|given| !given.is_empty()))?
        .unwrap_or_else(|| i64::from(area.last_row) - i64::from(area.first_row) + 1);
    let width = number(context, rest.get(1).filter(|given| !given.is_empty()))?
        .unwrap_or_else(|| i64::from(area.last_column) - i64::from(area.first_column) + 1);
    let (first_row, last_row) =
        stretch(area.first_row, rows_moved, height, LAST_ROW).ok_or(ErrorValue::Reference)?;
    let (first_column, last_column) = stretch(area.first_column, columns_moved, width, LAST_COLUMN)
        .ok_or(ErrorValue::Reference)?;
    Ok(cells(
        Area::new(first_column, first_row, last_column, last_row),
        reference.sheets,
    ))
}

/// `INDIRECT` worked out.
fn named_reference(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Stop> {
    let [text_argument, rest @ ..] = arguments else {
        return Err(ErrorValue::Value.into());
    };
    let text = context.text(text_argument)??;
    let a1 = flag(context, rest.first(), true)?;
    let book = context.book();
    if matches!(prefixed(&text, book), Ok((Sheets::External, _))) {
        return Err(Why::ExternalWorkbook.into());
    }
    let (sheet, here) = context.here();
    let read = if a1 {
        resolve(&text, book)
    } else {
        resolve_r1c1(&text, here, book)
    };
    if let Ok(reference) = read {
        return Ok(Operand::References(References::from(reference)));
    }
    if a1 && let Ok(Expression::StructuredReference { items, table }) = parse(&text) {
        let found = structured(&items, table.as_deref(), book, Some((sheet, here)))
            .ok_or(ErrorValue::Reference)?;
        return Ok(Operand::References(References::from(found)));
    }
    let defined = book.name(&text, sheet).ok_or(ErrorValue::Reference)?;
    let Definition::Formula(tree) = &defined.definition else {
        return Err(ErrorValue::Reference.into());
    };
    let found = references_at(tree, book, Some((sheet, here))).ok_or(ErrorValue::Reference)??;
    if found
        .areas
        .iter()
        .any(|reference| reference.sheets == Sheets::External)
    {
        return Err(Why::ExternalWorkbook.into());
    }
    Ok(Operand::References(found))
}

/// `argument` worked out to a number truncated by [`whole`]; `None` for an argument omitted.
fn number(context: &mut Context<'_>, argument: Option<&Argument<'_>>) -> Result<Option<i64>, Stop> {
    match argument {
        Some(given) => Ok(Some(whole(context.number(given)??))),
        None => Ok(None),
    }
}

/// The element of `grid` `place` steps from its first, along its first row when `across`, else
/// down its first column: for cells, past its last cell too while on the sheet.
fn onward(grid: &Grid, place: usize, across: bool) -> Option<Operand> {
    let (row, column) = if across { (0, place) } else { (place, 0) };
    match grid {
        Grid::Array(_) => at(grid, Some(row), Some(column)),
        Grid::Cells(reference) => {
            let found_row = step(reference.area.first_row, row, LAST_ROW)?;
            let found_column = step(reference.area.first_column, column, LAST_COLUMN)?;
            Some(cells(
                Area::new(found_column, found_row, found_column, found_row),
                reference.sheets,
            ))
        }
    }
}

/// `found` against `wanted` by [`compare`] when both are numbers, both texts or both logical
/// values; `None` for two kinds, a blank or an error value.
fn ordered(found: &Value, wanted: &Value) -> Option<Ordering> {
    matches!(
        (wanted, found),
        (Value::Number(_), Value::Number(_))
            | (Value::Text(_), Value::Text(_))
            | (Value::Boolean(_), Value::Boolean(_))
    )
    .then(|| compare(found, wanted))
}

/// `INDEX` worked out.
fn picked(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Stop> {
    let [source, rest @ ..] = arguments else {
        return Err(ErrorValue::Value.into());
    };
    let operand = context.operand(source)?;
    let row = number(context, rest.first())?;
    let column = number(context, rest.get(1))?;
    let area_number = number(context, rest.get(2))?.unwrap_or(1);
    let areas: Vec<Grid> = if let Operand::References(references) = operand {
        references.areas.into_iter().map(Grid::Cells).collect()
    } else {
        vec![grid(operand)?]
    };
    let table = usize::try_from(area_number - 1)
        .ok()
        .and_then(|chosen| areas.get(chosen))
        .ok_or(ErrorValue::Reference)?;
    let lone = rest.get(1).is_none() && areas.iter().all(|area| area.rows() == 1);
    let (row_place, column_place) = if lone {
        (None, within(row)?)
    } else {
        (within(row)?, within(column)?)
    };
    Ok(at(table, row_place, column_place).ok_or(ErrorValue::Reference)?)
}

/// `MATCH` worked out.
fn placed(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Stop> {
    let [wanted_argument, array_argument, rest @ ..] = arguments else {
        return Err(ErrorValue::Value.into());
    };
    let wanted = sought(context, *wanted_argument)?;
    let array = grid(context.operand(array_argument)?)?;
    let mode = match rest.first() {
        None => Mode::AtMost,
        Some(given) => {
            let kind = context.number(given)??;
            if kind.abs() > 1.0_f64 {
                return Err(ErrorValue::Number.into());
            }
            match whole(kind) {
                -1 => Mode::AtLeast,
                0 => Mode::Exact,
                _ => Mode::AtMost,
            }
        }
    };
    let searched = if array.rows() == 1 {
        Line::Row(0)
    } else if array.columns() == 1 {
        Line::Column(0)
    } else {
        return Err(ErrorValue::NotAvailable.into());
    };
    let values = line(context, &array, searched)?;
    let place = find(&values, &wanted, mode).ok_or(ErrorValue::NotAvailable)?;
    let position = u32::try_from(place + 1).map_or_else(|_overflow| f64::from(u32::MAX), f64::from);
    Ok(Operand::Value(Value::Number(position)))
}

/// `ROW` worked out.
fn row_number(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Stop> {
    let Some(argument) = arguments.first() else {
        let (_sheet, here) = context.here();
        return Ok(Operand::Value(Value::Number(f64::from(here.row))));
    };
    let references = match context.operand(argument)? {
        Operand::References(references) => references,
        Operand::Value(Value::Error(error)) => return Err(error.into()),
        Operand::Array(_) | Operand::Value(_) => return Err(ErrorValue::Value.into()),
    };
    let [reference] = references.areas.as_slice() else {
        return Err(ErrorValue::Reference.into());
    };
    let area = reference.area;
    if area.first_row == area.last_row || !context.array_formula() {
        return Ok(Operand::Value(Value::Number(f64::from(area.first_row))));
    }
    let rows = (area.first_row..=area.last_row)
        .map(|each| Value::Number(f64::from(each)))
        .collect();
    Ok(Operand::Array(
        Array::new(1, rows).ok_or(ErrorValue::Value)?,
    ))
}

/// The index of the value of `values` that an approximate search for `wanted` finds: for values
/// in order, the last value at most `wanted`, or at least `wanted` when `descending`; `None` when
/// none is found.
///
/// The sections require the order and leave a search over values out of order open ("The values
/// in lookup-vector (or array) are not in "ascending" order, the return value is unspecified",
/// section 18.17.7.202). officekit gives the values Excel stores, which this binary search over
/// every value in its place gives:
///
/// - It halves the values from `low` to `high`, at first all of them, at their lower middle.
/// - A value there of another kind than `wanted`, a blank or an error value, gives way to the
///   first value of `wanted`'s kind after it and before `high`; with none, the search goes below.
/// - A value equal to `wanted` ends the search, at the last of the equal values from it on.
/// - In a descending order, the first value of `wanted`'s kind is compared before the search:
///   with none, or one smaller than `wanted`, nothing is found, and one equal is found.
fn searched(values: &[(usize, Value)], wanted: &Value, descending: bool) -> Option<usize> {
    let next = |from: usize, to: usize| {
        (from..to).find_map(|index| {
            let (_place, value) = values.get(index)?;
            ordered(value, wanted).map(|order| (index, order))
        })
    };
    if descending {
        match next(0, values.len())? {
            (_first, Ordering::Less) => return None,
            (first, Ordering::Equal) => return Some(last_equal(values, first, wanted)),
            (_first, Ordering::Greater) => {}
        }
    }
    let mut low = 0;
    let mut high = values.len();
    while low < high {
        let middle = low + (high - low - 1) / 2;
        match next(middle, high) {
            None => high = middle,
            Some((probe, Ordering::Equal)) => return Some(last_equal(values, probe, wanted)),
            Some((probe, order)) if order.is_lt() != descending => low = probe + 1,
            Some(_beyond) => high = middle,
        }
    }
    low.checked_sub(1)
}

/// `VLOOKUP` worked out, or `HLOOKUP` when `across`.
fn searched_table(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
    across: bool,
) -> Result<Operand, Stop> {
    let [wanted_argument, table_argument, index_argument, rest @ ..] = arguments else {
        return Err(ErrorValue::Value.into());
    };
    let wanted = sought(context, *wanted_argument)?;
    let table = grid(context.operand(table_argument)?)?;
    let index = whole(context.number(index_argument)??);
    let approximate = flag(context, rest.first(), true)?;
    let (count, searched) = if across {
        (table.rows(), Line::Row(0))
    } else {
        (table.columns(), Line::Column(0))
    };
    let chosen = usize::try_from(index - 1).map_err(|_error| ErrorValue::Value)?;
    if chosen >= count {
        return Err(ErrorValue::Reference.into());
    }
    let values = line(context, &table, searched)?;
    let mode = if approximate {
        Mode::AtMost
    } else {
        Mode::Exact
    };
    let place = find(&values, &wanted, mode).ok_or(ErrorValue::NotAvailable)?;
    let (row, column) = if across {
        (chosen, place)
    } else {
        (place, chosen)
    };
    let found = at(&table, Some(row), Some(column)).ok_or(ErrorValue::Reference)?;
    Ok(Operand::Value(first_value(context, &found)?))
}

/// What a function's work gave, an error value it stopped at as its result.
fn settled(worked: Result<Operand, Stop>) -> Result<Operand, Why> {
    match worked {
        Ok(operand) => Ok(operand),
        Err(Stop::Error(error)) => Ok(Operand::Value(Value::Error(error))),
        Err(Stop::Why(why)) => Err(why),
    }
}

/// The sheet `sheets` names for the formula.
///
/// # Errors
///
/// `#VALUE!` for a span of sheets, where one sheet is needed, and [`Why::ExternalWorkbook`] for
/// another workbook's.
fn sheet_of(context: &Context<'_>, sheets: Sheets) -> Result<usize, Stop> {
    match sheets {
        Sheets::External => Err(Why::ExternalWorkbook.into()),
        Sheets::One(sheet) => Ok(sheet),
        Sheets::Own => Ok(context.here().0),
        Sheets::Span(..) => Err(ErrorValue::Value.into()),
    }
}

/// The text `HYPERLINK` shows, worked out.
fn shown(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Stop> {
    let [location, rest @ ..] = arguments else {
        return Err(ErrorValue::Value.into());
    };
    let link = context.text(location)??;
    match rest.first() {
        Some(friendly) => Ok(Operand::Value(context.value(friendly)?)),
        None => Ok(Operand::Value(Value::Text(link))),
    }
}

/// The number of rows or columns from `first` to `last`.
fn size(first: u32, last: u32) -> usize {
    usize::try_from(last.saturating_sub(first)).map_or(usize::MAX, |steps| steps + 1)
}

/// The value looked for, `argument` worked out to one value.
///
/// # Errors
///
/// The error value it is.
fn sought(context: &mut Context<'_>, argument: Argument<'_>) -> Result<Value, Stop> {
    match context.value(&argument)? {
        Value::Error(error) => Err(error.into()),
        value @ (Value::Blank | Value::Boolean(_) | Value::Number(_) | Value::Text(_)) => Ok(value),
    }
}

/// The row or column `steps` after `first`, when it is not past `last`.
fn step(first: u32, steps: usize, last: u32) -> Option<u32> {
    u32::try_from(steps)
        .ok()
        .and_then(|added| first.checked_add(added))
        .filter(|edge| *edge <= last)
}

/// The first and the last of `size` rows or columns from `first` moved by `by`, a negative size
/// counted back from the moved edge; `None` for a size of 0 and for an edge outside 1 to `last`.
fn stretch(first: u32, by: i64, size: i64, last: u32) -> Option<(u32, u32)> {
    let start = i64::from(first).checked_add(by)?;
    let other = match size.cmp(&0) {
        Ordering::Equal => return None,
        Ordering::Greater => start.checked_add(size - 1)?,
        Ordering::Less => start.checked_add(size + 1)?,
    };
    let edge = |place: i64| {
        u32::try_from(place)
            .ok()
            .filter(|found| (1..=last).contains(found))
    };
    Some((edge(start.min(other))?, edge(start.max(other))?))
}

/// The places `place` takes of `count`: the one, from 0, or every one for `None`; `None` for a
/// place past the last.
fn taken(place: Option<usize>, count: usize) -> Option<Range<usize>> {
    place.map_or(Some(0..count), |one| (one < count).then(|| one..one + 1))
}

/// `number` truncated toward zero, as a function reads a place, a size or a choice; held at
/// ±9E18, far past any sheet's or array's size.
fn whole(number: f64) -> i64 {
    let bounded = number.trunc().clamp(-9.0e18, 9.0e18);
    format!("{bounded}").parse().unwrap_or(0)
}

/// A row or column number of `INDEX` as a place from 0; `None`, every row or column, for 0 and
/// for a number omitted.
///
/// # Errors
///
/// `#REF!` for a negative number.
fn within(number: Option<i64>) -> Result<Option<usize>, ErrorValue> {
    match number {
        None | Some(0) => Ok(None),
        Some(given) => usize::try_from(given - 1)
            .map(Some)
            .map_err(|_error| ErrorValue::Reference),
    }
}
