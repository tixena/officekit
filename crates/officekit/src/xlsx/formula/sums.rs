//! The functions of sums and counts (ECMA-376 Part 1, sections 18.17.7.18, .52, .53, .55, .56,
//! .77, .205, .212, .218, .278, .305, .306, .307 and .308): `AVERAGE`, `COUNT`, `COUNTA`,
//! `COUNTIF`, `COUNTIFS`, `DAVERAGE`, `MAX`, `MIN`, `MOD`, `ROUND`, `SUBTOTAL`, `SUM`, `SUMIF`
//! and `SUMIFS`, each a line of [`FUNCTIONS`](super::FUNCTIONS).
//!
//! The functions that read a list of arguments tell a value written in the formula from one read
//! out of a cell or an array by [`Context::operand`]: an operand that is one value was written (or
//! worked out) in the formula, and every value of an array or of a reference is a held one.

#[cfg(test)]
mod tests;

use alloc::collections::{BTreeMap, BTreeSet};

use super::book::{Book, Reference, References, Sheets};
use super::criteria::Criterion;
use super::evaluate::Why;
use super::functions::{Argument, Context};
use super::helpers::{count, operand, whole, zip};
use super::value::{self, ErrorValue, Operand, Reading, Value};
use crate::xlsx::reference::{Absolute, Area, CellReference, LAST_COLUMN, LAST_ROW};

/// What a blank cell stands for where a grid has no cell.
static BLANK: Value = Value::Blank;

/// The comparison operators a criterion may start with.
const OPERATORS: [&str; 6] = ["<>", "<=", ">=", "<", ">", "="];

/// A rectangle of cells read from a sheet: the cells the sheet holds, by row and column.
struct Grid {
    area: Area,
    cells: BTreeMap<(u32, u32), Value>,
}

/// What a function of an argument list works out.
#[derive(Clone, Copy)]
enum Kind {
    Average,
    Count,
    CountA,
    Max,
    Min,
    Sum,
}

/// A reference's one area and its sheet.
struct Place {
    reference: Reference,
    sheet: usize,
}

/// A range and the criterion its cells are tested by.
struct Pair {
    criterion: Criterion,
    grid: Grid,
}

/// The pairs of a function with criteria, all of one size.
struct Tests {
    columns: u32,
    pairs: Vec<Pair>,
    rows: u32,
}

/// What a function of an argument list does with a value: one of a cell or an array, and one
/// written in the formula, whose text is read as a number by the calculation's reading.
struct Rule {
    held: fn(&Value) -> Take,
    written: fn(&Value, &Reading<'_>) -> Take,
}

/// The conditions of one row of a criteria range, each a column of the database and its criterion;
/// `None` for a row no record meets.
type Conditions = Option<Vec<(u32, Criterion)>>;

/// A cell a function of an argument list leaves out of a reference: its book, its sheet and its
/// place.
type Skip<'skip> = Option<&'skip dyn Fn(&Book<'_>, usize, CellReference) -> bool>;

/// What one value gives a function of an argument list.
enum Take {
    Error(ErrorValue),
    Number(f64),
    Skip,
}

impl Grid {
    /// The value at `row` and `column`, counted from the grid's first cell; a blank where the
    /// sheet holds no cell.
    fn at(&self, row: u32, column: u32) -> &Value {
        self.cells
            .get(&(self.area.first_row + row, self.area.first_column + column))
            .unwrap_or(&BLANK)
    }

    /// The places, counted from the grid's first cell, that hold a cell.
    fn offsets(&self) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.cells
            .keys()
            .map(|(row, column)| (row - self.area.first_row, column - self.area.first_column))
    }
}

/// The mean of the numeric values of the arguments.
///
/// Section 18.17.7.18: "Computes the arithmetic mean of the numeric values of its arguments." For
/// `argument-list`: "An argument that is a logical value or the text representation of a number
/// shall be counted. If an array or cell reference argument contains logical values, text, or
/// empty cells, those values shall be ignored; however, cells having the value 0 shall be
/// counted." Return type: "The arithmetic mean of the values of its arguments." The section names
/// no error. An error value among the values taken is the result (officekit's choice, the one
/// Excel stores), a written text that is no number is `#VALUE!` by [`value::number`], and no
/// value to average is `#DIV/0!`, the mean of nothing.
pub(super) fn average(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    aggregate(Kind::Average, arguments, context, None)
}

/// The count of the numbers among the arguments.
///
/// Section 18.17.7.52: "Counts the number of arguments in argument-list that contain numbers, and
/// the number of cells referred to by arguments in argument-list, which contain numbers." For
/// `argument-list`: "Arguments that are numbers, logical values, dates, or text representations of
/// numbers shall be counted. If an argument is an array or reference, only numbers in that array
/// or reference shall be counted. Empty cells, logical values, text, or error values in the array
/// or reference shall be ignored." Return type: "The numeric argument and reference to numeric
/// argument count." So a written number, logical value or numeric text counts, and so does an
/// argument left empty (as a zero, officekit's choice); written text that
/// is no number and a written error do not; in a reference or an array only a number counts. The
/// function never gives an error.
pub(super) fn count_numbers(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    aggregate(Kind::Count, arguments, context, None)
}

/// The count of the arguments that are not empty.
///
/// Section 18.17.7.53: "Counts the number of arguments that are not cell references, and the
/// number of cells, referred to by arguments, which are not empty." For `argument-list`:
/// "Arguments with values of any type shall be counted. However, empty cells shall not be
/// counted. If an argument is an array or reference, only values in that array or reference shall
/// be counted. Empty cells and text values in the array or reference shall be ignored." Return
/// type: "The number of arguments that are not cell references, and the number of cells, referred
/// to by arguments, which are not empty." The section contradicts itself on text in a reference:
/// its sentence says text is ignored, while its description, its return type, its note ("To
/// exclude logical values, text, or error values, use the COUNT function") and its example (a
/// cell that holds `TRUE` is counted) all count what a cell holds that is not empty. The function
/// counts text, an empty text too, which a cell holds when a formula gives it. A written value of
/// any kind counts, an error and an argument left empty too. The function never gives an error.
pub(super) fn counta(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    aggregate(Kind::CountA, arguments, context, None)
}

/// The count of the cells of a range that meet a criterion.
///
/// Section 18.17.7.55: "Counts the number of cells in a specified range of cells, whose values
/// meet the specified criteria." For `cell-range`: "Designates the range of cells to be
/// inspected." For `selection-criteria`: "Designates the cells to be counted. In the case of text,
/// selection-criteria can consist of any comparison operator followed by the operand against which
/// each cell's value is to be compared", with the wildcards `?` and `*` and the tilde, which
/// [`Criterion`] reads. Return type: "The number of cells in the range specified that meet the
/// criteria." The range must be one area of one sheet; anything else is `#VALUE!`, which the
/// section leaves open, and Excel stores. A cell the sheet does not hold is a blank, and a
/// blank meets a criterion as [`Criterion::holds`] says. The section states nothing of an empty
/// cell given as `selection-criteria`, so the value Excel stores rules: it meets no cell, where
/// the criterion written as the empty text `""` keeps its meaning, an empty cell and an empty
/// text.
pub(super) fn countif(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    let tests = match tests(context, arguments, false)? {
        Ok(found) => found,
        Err(error) => return Ok(Operand::Value(Value::Error(error))),
    };
    Ok(Operand::Value(Value::Number(counted(&tests, false))))
}

/// The count of the cells that meet every criterion of a list of ranges and criteria.
///
/// Section 18.17.7.56: "Counts the number of cells within a range that meet multiple criteria."
/// Its syntax writes a leading `count-range` before the pairs, and its three examples
/// (`COUNTIFS(B2:D2,"=Yes")`, `COUNTIFS(B2:B5,"=Yes",C2:C5,"=Yes")` and
/// `COUNTIFS(B5:D5,"=Yes",B3:D3,"=Yes")`) write none, as every workbook Excel saves does: the
/// function takes pairs of a range and a criterion, and a call with an odd number of arguments is
/// not worked out. "Each cell in a range is counted only if all of the corresponding criteria
/// specified are true for that cell." The ranges are of one size; the section names no error for a
/// range of another size, and `#VALUE!` is the one Excel stores. "If a cell in any argument is an
/// empty cell, it is treated as if it had the value 0.": a blank cell, and a blank criterion, is
/// the number 0, so that a criterion of `"=0"` meets it and `""` does not. This covers an empty
/// criterion cell and an empty cell of a criteria range, and it is the rule followed where Excel
/// stores other counts. Return type: "The count of the cells corresponding to those selected."
pub(super) fn countifs(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    if !arguments.len().is_multiple_of(2) {
        return Err(Why::UnreadFormula);
    }
    let tests = match tests(context, arguments, true)? {
        Ok(found) => found,
        Err(error) => return Ok(Operand::Value(Value::Error(error))),
    };
    Ok(Operand::Value(Value::Number(counted(&tests, true))))
}

/// The mean of a column of a list that meets the criteria.
///
/// Section 18.17.7.77: "Averages the values in a column of a list or database that match the
/// specified criteria." The `database` is a range "which shall be a list of related data in which
/// rows of related information are records, and columns of data are fields. The first row of the
/// list shall contain labels for each column." The `field` "can either be a string containing the
/// column's label, or the column's position number, where columns are numbered starting at 1"; a
/// label is compared without regard to case, and a field that names no column is `#VALUE!`, which
/// the section leaves open. The `criteria` range holds labels in its first row and conditions
/// under them: "all of the criteria shall be specified in the same row" for several columns, "each
/// of the criteria shall be specified in a different row" for any one of them, and "a blank line
/// shall be entered below the column labels" to take every record. A condition is "a number, an
/// expression, a cell reference, or text", with the wildcards of [`Criterion`], and "If the text
/// does not begin with a comparison operator, the criteria matches any string starting with that
/// text, as though the criteria were suffixed by an asterisk (*)": a criterion of `Pea` meets
/// `Pear`, and `=Pea` only `Pea`. A label that names no column of the database is a condition no
/// record meets. The values averaged are the numbers of the field in the records that meet the
/// criteria; the section names no error, and no number to average is `#DIV/0!`, as for
/// [`average`].
pub(super) fn daverage(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    let [database, field, criteria] = arguments else {
        return Err(Why::UnreadFormula);
    };
    let (database_operand, field_value) = (context.operand(database)?, context.value(field)?);
    let criteria_operand = context.operand(criteria)?;
    let unread = Operand::Value(Value::Error(ErrorValue::Value));
    let (Some(database_place), Some(criteria_place)) = (
        place(context, &database_operand),
        place(context, &criteria_operand),
    ) else {
        return Ok(unread);
    };
    let database_grid = read(context, &database_place, database_place.reference.area)?;
    let criteria_grid = read(context, &criteria_place, criteria_place.reference.area)?;
    Ok(Operand::Value(
        database_average(
            &database_grid,
            &field_value,
            &criteria_grid,
            context.reading(),
        )
        .map_or_else(Value::Error, Value::Number),
    ))
}

/// The largest of the numbers among the arguments.
///
/// Section 18.17.7.205: "Computes the largest of a set of numbers." For `argument-list`: "Logical
/// values and text representations of numbers occurring directly in the list of arguments are
/// included. However, logical values and numbers in strings and are ignored inside references. If
/// an array or reference argument contains text, logical values, or empty cells, those values are
/// ignored; however, cells with the value 0 are included." Return type: "The largest of a set of
/// numbers; however, if the arguments contain no numbers, zero is returned." An error value among
/// the values taken is the result, and a written text that is no number is `#VALUE!` (the section
/// names neither; they are the ones Excel stores). The section's example `MAX(-10,-12,-15,B3)`
/// with the note "cell B3 contains 0" and the result -10 holds only when B3 holds a logical value
/// or text, which a reference ignores.
pub(super) fn max(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    aggregate(Kind::Max, arguments, context, None)
}

/// The smallest of the numbers among the arguments.
///
/// Section 18.17.7.212: "Computes the smallest of a set of numbers." Its `argument-list` and
/// its return type are those of [`max`] for the smallest number: written logical values and
/// numeric text are included, a reference's logical values, text and empty cells are ignored, an
/// array's or reference's zero is included, and "if the arguments contain no numbers, zero is
/// returned".
pub(super) fn min(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    aggregate(Kind::Min, arguments, context, None)
}

/// The remainder of a division, of the sign of the divisor.
///
/// Section 18.17.7.218: "Computes the remainder when x is divided by y. The result has the same
/// sign as y." For `x`: "The number for which the remainder is being sought"; for `y`: "The
/// number by which x is to be divided." Return type: "The remainder when x is divided by y. The
/// result has the same sign as y. If y is 0, the return value is unspecified." A divisor of zero
/// is `#DIV/0!`, the error Excel stores. The remainder of two doubles is exact, so no digit of
/// either is lost.
pub(super) fn modulo(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    let [dividend, divisor] = arguments else {
        return Err(Why::UnreadFormula);
    };
    let operands = [operand(context, *dividend)?, operand(context, *divisor)?];
    let reading = context.reading();
    Ok(zip(&operands, |values| {
        let [first, second] = values else {
            return Value::Error(ErrorValue::Value);
        };
        match (reading.number(first), reading.number(second)) {
            (Ok(_), Ok(0.0_f64)) => Value::Error(ErrorValue::DivideByZero),
            (Ok(numerator), Ok(denominator)) => {
                let remainder = numerator.rem_euclid(denominator.abs());
                Value::Number(if denominator < 0.0_f64 && remainder != 0.0_f64 {
                    remainder + denominator
                } else {
                    remainder
                })
            }
            (Err(error), _) | (_, Err(error)) => Value::Error(error),
        }
    }))
}

/// `x` rounded to a number of digits, halves away from zero.
///
/// Section 18.17.7.278: "Rounds x to the number of digits specified by number-digits." For
/// `number-digits`: "If number-digits is greater than 0, x is rounded to the specified number of
/// decimal places. If number-digits is 0, x is rounded to the nearest integer. If number-digits
/// is less than 0, x is rounded to the left of the decimal point." Return type: "The rounded value
/// of x. When rounding, digits 0-4 round down, while digits 5-9 round up." The digits are those of
/// the number as written: the number is taken as the shortest decimal that reads back as the same
/// double (the digits a formula writes, `2.675`, and not the 2.67499999999999982 the double holds),
/// and the digit after the last one kept decides, so `ROUND(2.675,2)` is 2.68 and `ROUND(1.005,2)`
/// is 1.01, where a multiplication by 100, a rounding and a division would give 2.67 and 1. "Round
/// up" is away from zero, as the example `ROUND(-1.475,2)` results in -1.48 shows. `number-digits`
/// is cut to its whole part.
///
/// Section 18.17.5.2 gives the number its value space, "the values (-1)^s × m × 2^n, where s is 0
/// or 1, m is an integer greater than or equal to 0 and less than 2^53, and n is an integer
/// between -1074 and 971, inclusive", so `ROUND` rounds the double given, where Excel first takes
/// it to 15 significant digits: `ROUND(1*(1E-3+0.5-0.4-0.05-1E-3),1)` is 0 here, the double
/// 0.049999999999999975 being under the half, and 0.1 in Excel.
pub(super) fn round(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    let [number, digits] = arguments else {
        return Err(Why::UnreadFormula);
    };
    let operands = [operand(context, *number)?, operand(context, *digits)?];
    let reading = context.reading();
    Ok(zip(&operands, |values| {
        let [first, second] = values else {
            return Value::Error(ErrorValue::Value);
        };
        match (reading.number(first), reading.number(second)) {
            (Ok(figure), Ok(places)) => whole(places.trunc())
                .map_or(Value::Error(ErrorValue::Number), |kept| {
                    Value::Number(rounded(figure, kept))
                }),
            (Err(error), _) | (_, Err(error)) => Value::Error(error),
        }
    }))
}

/// A value computed over a list, by a function number.
///
/// Section 18.17.7.305: "Computes a value using the function designated by function-number, using
/// the arguments in argument-list." The numbers are 1 `AVERAGE`, 2 `COUNT`, 3 `COUNTA`, 4 `MAX`,
/// 5 `MIN`, 9 `SUM` ("includes hidden values") and the same plus 100 ("excludes hidden values");
/// each is worked out by this file's own function. 6, 7, 8, 10 and 11 (and their hundreds) name
/// `PRODUCT`, `STDEV`, `STDEVP`, `VAR` and `VARP`, which officekit does not work out: the formula
/// is left as [`Why::UnknownFunction`] with that function's name. "If any argument contains a
/// SUBTOTAL function call, that call shall be ignored to avoid double counting": a cell of a
/// reference whose formula contains a call of this function is left out ([`Book::subtotal`]).
/// "For the function-number values 1-11, the values of hidden rows are included. For the
/// function-number values 101-111, the values of hidden rows are excluded.": a cell in a row the
/// sheet marks hidden is left out for the hundreds. "The SUBTOTAL function shall ignore any rows
/// that are not included in the result of a filter, regardless of which function-number value is
/// used.": a cell in a row a filter hides is left out for every number ([`Book::filtered`]). Only
/// cells of references are left out, never a written value or an array's.
///
/// A row that is hidden and outside every filter's area is left out by the hundreds only, as the
/// section reads; Excel leaves it out for the numbers below a hundred too, and the section's
/// reading is the one followed. The section's return type says "However, if function-number does
/// not have one of the values specified above, #NUM! is returned.", and that is the value given
/// for a function number outside 1 to 11 and 101 to 111; Excel stores `#VALUE!` there, and the
/// section's rule is the one followed. The section says nothing of an error value given as an
/// argument: it is the result, the first in order, whatever the function number, as Excel stores
/// it.
pub(super) fn subtotal(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    let Some((number, rest)) = arguments.split_first() else {
        return Err(Why::UnreadFormula);
    };
    let designated = match context.number(number)? {
        Ok(found) => found,
        Err(error) => return Ok(Operand::Value(Value::Error(error))),
    };
    let wrong = Operand::Value(Value::Error(ErrorValue::Number));
    let Some(whole_number) = whole(designated) else {
        return Ok(wrong);
    };
    let (excluded, base) = match whole_number {
        1..=11 => (false, whole_number),
        101..=111 => (true, whole_number - 100),
        _ => return Ok(wrong),
    };
    let kind = match base {
        1 => Kind::Average,
        2 => Kind::Count,
        3 => Kind::CountA,
        4 => Kind::Max,
        5 => Kind::Min,
        9 => Kind::Sum,
        6 => return Err(Why::UnknownFunction("PRODUCT".to_owned())),
        7 => return Err(Why::UnknownFunction("STDEV".to_owned())),
        8 => return Err(Why::UnknownFunction("STDEVP".to_owned())),
        10 => return Err(Why::UnknownFunction("VAR".to_owned())),
        _ => return Err(Why::UnknownFunction("VARP".to_owned())),
    };
    for argument in rest {
        if let Operand::Value(Value::Error(error)) = context.operand(argument)? {
            return Ok(Operand::Value(Value::Error(error)));
        }
    }
    let skip = |book: &Book<'_>, sheet: usize, at: CellReference| {
        book.subtotal(sheet, at)
            || book.filtered(sheet, at.row)
            || (excluded && book.hidden(sheet, at.row))
    };
    aggregate(kind, rest, context, Some(&skip))
}

/// The sum of the numbers among the arguments.
///
/// Section 18.17.7.306: "Adds the numeric values of arguments in argument-list." For
/// `argument-list`: "Arguments that are numbers, logical values, or text representations of
/// numbers shall be counted. If an argument is an array or reference, only numbers in that array
/// or reference shall be counted. Empty cells, logical values, and text in the array or reference
/// shall be ignored." Return type: "The sum of the values of its arguments." A value written in
/// the formula is converted by [`value::number`]; a value of a cell or an array is a number or is
/// ignored. An error value among the values taken is the result, and a written text that is no
/// number is `#VALUE!`; the section names neither, and they are what Excel stores. A whole
/// column or row reads the cells the sheet holds, and a span of sheets reads every sheet of the
/// span.
pub(super) fn sum(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    aggregate(Kind::Sum, arguments, context, None)
}

/// The sum of the cells of a range that meet a criterion.
///
/// Section 18.17.7.307: "Applies selection criteria on the values in one range of cells and sums
/// the values of the cells in a corresponding range." For `selection-criteria`: "Defines which
/// cells are counted", as [`countif`] reads it. For `sum-range`: "If present, sum-range
/// designates the cells whose values are summed. In this case, sum-range does not have to have
/// the same size and shape as cell-range. The actual cells that are added are determined by using
/// the top, left cell in sum-range as the beginning cell, and then including cells that
/// correspond in size and shape to cell-range. If omitted, cell-range also designates the cells
/// whose values are summed." Return type: "The sum of the cells corresponding to those
/// selected." Only a number of a cell that is summed is added, and an error value in one is the
/// result; the section says no more. Its sections state nothing of an empty cell given as the
/// criterion, so the value Excel stores rules, as [`countif`] reads it: it meets no cell.
pub(super) fn sumif(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    let (Some(head), sum_range) = (arguments.get(..2), arguments.get(2)) else {
        return Err(Why::UnreadFormula);
    };
    summed(head, sum_range, context, false)
}

/// The sum of the cells of a range that meet every criterion of a list.
///
/// Section 18.17.7.308: "Adds the cells in a range that meet multiple criteria." For
/// `sum-range`: "sum-range does not have to have the same size and shape as cell-range-1 through
/// cell-range-n. The actual cells that are added are determined by using the top, left cell in
/// sum-range as the beginning cell, and then including cells that correspond in size and shape to
/// cell-range-1 through cell-range-n. Each cell in sum-range is summed only if all of the
/// corresponding criteria specified are true for that cell. Cells in sum-range that contain TRUE
/// evaluate to 1; cells in sum-range that contain FALSE evaluate to 0." Each pair of a range and a
/// criterion is read as [`countif`] reads one. The section's example `SUMIFS(B2:C5,A2:A5,"=Julie")`
/// is the sum over the size of `A2:A5`, which is B3 alone (353): the section's words "the sum of
/// the number of tables and chairs" and its example `SUMIFS(B2:D5,A2:A5,"<>Emilio")` (768) do not
/// follow its own rule, and the rule is the one followed. The ranges of the pairs must be of one
/// size, else `#VALUE!` (the section names no error, and Excel stores that one). Return type:
/// "The sum of the cells corresponding to those selected." The section states nothing of an
/// empty cell given as a criterion, so the value Excel stores rules, as [`countif`] reads it: it
/// meets no cell.
pub(super) fn sumifs(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    let Some((sum_range, pairs)) = arguments.split_first() else {
        return Err(Why::UnreadFormula);
    };
    if !pairs.len().is_multiple_of(2) {
        return Err(Why::UnreadFormula);
    }
    summed(pairs, Some(sum_range), context, true)
}

/// `values` worked out by the rule of `kind`, the cells of a reference `skip` says left out.
fn aggregate(
    kind: Kind,
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
    skip: Skip<'_>,
) -> Result<Operand, Why> {
    let mut total = 0_usize;
    let mut added = 0.0_f64;
    let mut least: Option<f64> = None;
    let mut greatest: Option<f64> = None;
    let error = gather(arguments, context, &rule(kind), skip, |taken| {
        total += 1;
        added += taken;
        least = Some(least.map_or(taken, |lowest| lowest.min(taken)));
        greatest = Some(greatest.map_or(taken, |highest| highest.max(taken)));
    })?;
    let found = match (error, kind) {
        (Some(found), _) => Value::Error(found),
        (None, Kind::Average) if total == 0 => Value::Error(ErrorValue::DivideByZero),
        (None, Kind::Average) => finite(added / count(total)),
        (None, Kind::Count | Kind::CountA) => Value::Number(count(total)),
        (None, Kind::Max) => Value::Number(greatest.unwrap_or(0.0_f64)),
        (None, Kind::Min) => Value::Number(least.unwrap_or(0.0_f64)),
        (None, Kind::Sum) => finite(added),
    };
    Ok(Operand::Value(found))
}

/// The average of the numbers of the field `field` of the records of `database` that meet the
/// criteria of `criteria`, a criterion's text read as a number by `reading`; the error that is the
/// result otherwise.
fn database_average(
    database: &Grid,
    field: &Value,
    criteria: &Grid,
    reading: &Reading<'_>,
) -> Result<f64, ErrorValue> {
    let column = field_column(database, field)?;
    let rows = conditions(database, criteria, reading)?;
    let records: BTreeSet<u32> = database
        .cells
        .keys()
        .map(|(row, _column)| *row)
        .filter(|row| *row > database.area.first_row)
        .collect();
    let mut total = 0_usize;
    let mut added = 0.0_f64;
    for record in records {
        let holds = |(held, criterion): &(u32, Criterion)| {
            criterion.holds(database.cells.get(&(record, *held)).unwrap_or(&BLANK))
        };
        let meets = rows
            .iter()
            .any(|row| row.as_ref().is_some_and(|tests| tests.iter().all(holds)));
        if !meets {
            continue;
        }
        match database.cells.get(&(record, column)) {
            Some(Value::Number(found)) => {
                total += 1;
                added += found;
            }
            Some(Value::Error(error)) => return Err(*error),
            Some(Value::Blank | Value::Boolean(_) | Value::Text(_)) | None => {}
        }
    }
    if total == 0 {
        return Err(ErrorValue::DivideByZero);
    }
    Ok(added / count(total))
}

/// The count of the positions of `tests` where every pair holds, a blank cell as the number 0
/// when `blank_as_zero`.
fn counted(tests: &Tests, blank_as_zero: bool) -> f64 {
    let offsets = offsets(tests, None);
    let mut total = 0_u64;
    for (row, column) in &offsets {
        if holds(tests, *row, *column, blank_as_zero) {
            total += 1;
        }
    }
    let absent = u64::from(tests.rows) * u64::from(tests.columns)
        - u64::try_from(offsets.len()).unwrap_or(u64::MAX);
    if absent > 0 && holds_blank(tests, blank_as_zero) {
        total += absent;
    }
    big(total)
}

/// `total` as a double, for a count that may pass 2^32.
fn big(total: u64) -> f64 {
    let high = u32::try_from(total >> 32_u32).unwrap_or(u32::MAX);
    let low = u32::try_from(total & 0xFFFF_FFFF).unwrap_or(0);
    f64::mul_add(f64::from(high), 4_294_967_296.0_f64, f64::from(low))
}

/// The criterion a cell of a criteria range of `DAVERAGE` states: text that starts with no
/// comparison operator and reads as no number by `reading`, logical value or error is a prefix to
/// match.
fn condition(value: &Value, reading: &Reading<'_>) -> Criterion {
    if let Value::Text(text) = value {
        let plain = OPERATORS.iter().any(|operator| text.starts_with(operator))
            || reading.number(value).is_ok()
            || text.eq_ignore_ascii_case("TRUE")
            || text.eq_ignore_ascii_case("FALSE")
            || ErrorValue::parse(text).is_some();
        if !plain {
            return Criterion::of_with(&Value::Text(format!("{text}*")), Some(reading));
        }
    }
    Criterion::of_with(value, Some(reading))
}

/// The conditions of each row of `criteria` under the labels of its first row: the column of
/// `database` each cell that holds a condition names, and its criterion; `None` for a row with a
/// condition on a label that names no column, which no record meets. A row with no condition
/// holds every record. `#VALUE!` when `criteria` is a label row alone.
fn conditions(
    database: &Grid,
    criteria: &Grid,
    reading: &Reading<'_>,
) -> Result<Vec<Conditions>, ErrorValue> {
    let area = criteria.area;
    if area.last_row <= area.first_row {
        return Err(ErrorValue::Value);
    }
    let mut rows = Vec::new();
    for row in area.first_row + 1..=area.last_row {
        let mut tests = Some(Vec::new());
        for (&(_held_row, column), cell) in criteria.cells.range((row, 0)..=(row, u32::MAX)) {
            if matches!(cell, Value::Blank) {
                continue;
            }
            let label = criteria.cells.get(&(area.first_row, column));
            let named = label.and_then(|found| column_named(database, found));
            tests = match (tests, named) {
                (Some(mut list), Some(held)) => {
                    list.push((held, condition(cell, reading)));
                    Some(list)
                }
                (Some(_) | None, None) | (None, Some(_)) => None,
            };
        }
        rows.push(tests);
    }
    Ok(rows)
}

/// The column of `database` whose label is `label`, compared as text without regard to case.
fn column_named(database: &Grid, label: &Value) -> Option<u32> {
    let wanted = value::text(label).ok()?;
    (database.area.first_column..=database.area.last_column).find(|column| {
        database
            .cells
            .get(&(database.area.first_row, *column))
            .and_then(|found| value::text(found).ok())
            .is_some_and(|held| {
                value::compare(&Value::Text(held), &Value::Text(wanted.clone())).is_eq()
            })
    })
}

/// The column of `database` that `field` names: a label, or a position from 1.
fn field_column(database: &Grid, field: &Value) -> Result<u32, ErrorValue> {
    match field {
        Value::Error(error) => Err(*error),
        Value::Number(position) => {
            let wanted = whole(*position).ok_or(ErrorValue::Value)?;
            let first = i64::from(database.area.first_column);
            let last = i64::from(database.area.last_column);
            let column = first.checked_add(wanted - 1).ok_or(ErrorValue::Value)?;
            if wanted >= 1 && column <= last {
                u32::try_from(column).map_err(|_error| ErrorValue::Value)
            } else {
                Err(ErrorValue::Value)
            }
        }
        Value::Text(_) => column_named(database, field).ok_or(ErrorValue::Value),
        Value::Blank | Value::Boolean(_) => Err(ErrorValue::Value),
    }
}

/// `number` as a value, `#NUM!` when it is no finite number.
const fn finite(number: f64) -> Value {
    if number.is_finite() {
        Value::Number(number)
    } else {
        Value::Error(ErrorValue::Number)
    }
}

/// Every value of the arguments, as `rule` takes them: each number to `take`, and the first error
/// as the result. Every argument is worked out. A cell of a reference that `skip` says is left
/// out is not read.
fn gather(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
    rule: &Rule,
    skip: Skip<'_>,
    mut take: impl FnMut(f64),
) -> Result<Option<ErrorValue>, Why> {
    let mut error = None;
    let mut add = |taken: Take| match taken {
        Take::Error(found) => {
            error.get_or_insert(found);
        }
        Take::Number(number) => take(number),
        Take::Skip => {}
    };
    for argument in arguments {
        match context.operand(argument)? {
            Operand::Value(written) => add((rule.written)(&written, context.reading())),
            Operand::References(references) if skip.is_some() => {
                for found in held_cells(context, &references, skip)? {
                    add((rule.held)(&found));
                }
            }
            reached @ (Operand::Array(_) | Operand::References(_)) => {
                context.each(&reached, |found, _source| add((rule.held)(found)))?;
            }
        }
    }
    Ok(error)
}

/// Whether every pair of `tests` holds at the position `row` and `column` from the first cell.
fn holds(tests: &Tests, row: u32, column: u32, blank_as_zero: bool) -> bool {
    tests.pairs.iter().all(|pair| {
        let found = pair.grid.at(row, column);
        if blank_as_zero && matches!(found, Value::Blank) {
            pair.criterion.holds(&Value::Number(0.0))
        } else {
            pair.criterion.holds(found)
        }
    })
}

/// Whether every pair of `tests` holds for a cell the sheet does not hold.
fn holds_blank(tests: &Tests, blank_as_zero: bool) -> bool {
    tests.pairs.iter().all(|pair| {
        pair.criterion.holds(&if blank_as_zero {
            Value::Number(0.0)
        } else {
            Value::Blank
        })
    })
}

/// The values of the cells of `references` the sheets hold and `skip` does not leave out, in the
/// order [`Context::each`] visits them. Only those cells are read, all at once, so that a cell
/// left out is never worked out.
fn held_cells(
    context: &mut Context<'_>,
    references: &References,
    skip: Skip<'_>,
) -> Result<Vec<Value>, Why> {
    let here = context.here().0;
    let mut wanted = Vec::new();
    for reference in &references.areas {
        let sheets = match reference.sheets {
            Sheets::External => continue,
            Sheets::One(sheet) => sheet..=sheet,
            Sheets::Own => here..=here,
            Sheets::Span(first, last) => first..=last,
        };
        for sheet in sheets {
            let book = context.book();
            for (at, _held) in book.cells(sheet, reference.area) {
                if !skip.is_some_and(|left_out| left_out(book, sheet, at)) {
                    wanted.push(Reference::new(
                        Area::new(at.column, at.row, at.column, at.row),
                        Absolute::default(),
                        Sheets::One(sheet),
                    ));
                }
            }
        }
    }
    let mut values = Vec::with_capacity(wanted.len());
    context.each(
        &Operand::References(References::new(wanted)),
        |found, _source| values.push(found.clone()),
    )?;
    Ok(values)
}

/// The rule of `kind`.
fn rule(kind: Kind) -> Rule {
    match kind {
        Kind::Average | Kind::Max | Kind::Min | Kind::Sum => Rule {
            held: |found| match found {
                Value::Error(error) => Take::Error(*error),
                Value::Number(number) => Take::Number(*number),
                Value::Blank | Value::Boolean(_) | Value::Text(_) => Take::Skip,
            },
            written: |found, reading| match reading.number(found) {
                Ok(number) => Take::Number(number),
                Err(error) => Take::Error(error),
            },
        },
        Kind::Count => Rule {
            held: |found| match found {
                Value::Number(number) => Take::Number(*number),
                Value::Blank | Value::Boolean(_) | Value::Error(_) | Value::Text(_) => Take::Skip,
            },
            written: |found, reading| match reading.number(found) {
                Ok(number) => Take::Number(number),
                Err(_error) => Take::Skip,
            },
        },
        Kind::CountA => Rule {
            held: |found| match found {
                Value::Blank => Take::Skip,
                Value::Boolean(_) | Value::Error(_) | Value::Number(_) | Value::Text(_) => {
                    Take::Number(0.0)
                }
            },
            written: |_found, _reading| Take::Number(0.0),
        },
    }
}

/// `number` rounded to `places` decimal places (to the left of the point when negative), half
/// away from zero, on the decimal digits of the number as written: see [`round`].
pub(super) fn rounded(number: f64, places: i64) -> f64 {
    if number == 0.0_f64 || !number.is_finite() {
        return number;
    }
    let scientific = format!("{:e}", number.abs());
    let Some((mantissa, exponent)) = scientific.split_once('e') else {
        return number;
    };
    let Ok(exponent_value) = exponent.parse::<i64>() else {
        return number;
    };
    let digits: Vec<u8> = mantissa
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|digit| digit - b'0')
        .collect();
    let Ok(kept) = usize::try_from(exponent_value + 1 + places) else {
        return 0.0;
    };
    if kept >= digits.len() {
        return number;
    }
    let mut result: Vec<u8> = digits[..kept].to_vec();
    if digits[kept] >= 5 {
        let mut place = result.len();
        loop {
            if place == 0 {
                result.insert(0, 1);
                break;
            }
            place -= 1;
            if result[place] == 9 {
                result[place] = 0;
            } else {
                result[place] += 1;
                break;
            }
        }
    }
    let integer: String = result
        .iter()
        .map(|digit| char::from(b'0' + digit))
        .collect();
    let text = format!(
        "{}e{}",
        if integer.is_empty() { "0" } else { &integer },
        -places
    );
    let magnitude = text.parse::<f64>().unwrap_or_else(|_error| number.abs());
    if number < 0.0 && magnitude != 0.0 {
        -magnitude
    } else {
        magnitude
    }
}

/// The positions, from the first cell, where `tests`' ranges or `sum`'s cells hold a cell.
fn offsets(tests: &Tests, sum: Option<&Grid>) -> BTreeSet<(u32, u32)> {
    tests
        .pairs
        .iter()
        .map(|pair| &pair.grid)
        .chain(sum)
        .flat_map(Grid::offsets)
        .collect()
}

/// The one area of one sheet `operand` is; `None` for anything else.
fn place(context: &Context<'_>, operand: &Operand) -> Option<Place> {
    let Operand::References(references) = operand else {
        return None;
    };
    let [reference] = references.areas.as_slice() else {
        return None;
    };
    let sheet = match reference.sheets {
        Sheets::One(sheet) => sheet,
        Sheets::Own => context.here().0,
        Sheets::External | Sheets::Span(..) => return None,
    };
    Some(Place {
        reference: *reference,
        sheet,
    })
}

/// The cells of `area` of the place `at`, read once: every cell the sheet holds there.
fn read(context: &mut Context<'_>, at: &Place, area: Area) -> Result<Grid, Why> {
    let wanted = Reference::new(area, at.reference.absolute, at.reference.sheets);
    context.each(
        &Operand::References(References::from(wanted)),
        |_value, _source| {},
    )?;
    let held: Vec<CellReference> = context
        .book()
        .cells(at.sheet, area)
        .map(|(place_of_cell, _held)| place_of_cell)
        .collect();
    let mut cells = BTreeMap::new();
    for cell in held {
        cells.insert((cell.row, cell.column), context.cell(at.sheet, cell)?);
    }
    Ok(Grid { area, cells })
}

/// The sum, over the positions where every pair of `pairs` holds, of the cells of `sum_range`
/// (or of the first range of `pairs` when there is none); `logicals` counts a logical value as 1
/// or 0.
fn summed(
    pairs: &[Argument<'_>],
    sum_range: Option<&Argument<'_>>,
    context: &mut Context<'_>,
    logicals: bool,
) -> Result<Operand, Why> {
    let tests = match tests(context, pairs, false)? {
        Ok(found) => found,
        Err(error) => return Ok(Operand::Value(Value::Error(error))),
    };
    let window;
    let sum_grid = if let Some(argument) = sum_range {
        let reached = context.operand(argument)?;
        let Some(origin) = place(context, &reached) else {
            return Ok(Operand::Value(Value::Error(ErrorValue::Value)));
        };
        let first = origin.reference.area;
        window = read(
            context,
            &origin,
            Area::new(
                first.first_column,
                first.first_row,
                first
                    .first_column
                    .saturating_add(tests.columns - 1)
                    .min(LAST_COLUMN),
                first.first_row.saturating_add(tests.rows - 1).min(LAST_ROW),
            ),
        )?;
        &window
    } else {
        match tests.pairs.first() {
            Some(first) => &first.grid,
            None => return Err(Why::UnreadFormula),
        }
    };
    let mut total = 0.0_f64;
    for (row, column) in offsets(&tests, Some(sum_grid)) {
        if !holds(&tests, row, column, false) {
            continue;
        }
        match sum_grid.at(row, column) {
            Value::Error(error) => return Ok(Operand::Value(Value::Error(*error))),
            Value::Number(number) => total += number,
            Value::Boolean(logical) if logicals => total += f64::from(u8::from(*logical)),
            Value::Blank | Value::Boolean(_) | Value::Text(_) => {}
        }
    }
    Ok(Operand::Value(finite(total)))
}

/// The pairs of a range and a criterion that `arguments` give, in order, each range read once, a
/// blank criterion the number 0 when `blank_as_zero` and else one that no cell meets;
/// `#VALUE!` when a range is not one area of one sheet or the ranges differ in size.
fn tests(
    context: &mut Context<'_>,
    arguments: &[Argument<'_>],
    blank_as_zero: bool,
) -> Result<Result<Tests, ErrorValue>, Why> {
    let mut pairs: Vec<Pair> = Vec::new();
    for [range, criterion_argument] in arguments.as_chunks::<2>().0 {
        let reached = context.operand(range)?;
        let read_criterion = context.value(criterion_argument)?;
        let criterion = match read_criterion {
            Value::Blank if blank_as_zero => Criterion::of(&Value::Number(0.0)),
            Value::Blank => Criterion::nothing(),
            Value::Boolean(_) | Value::Error(_) | Value::Number(_) | Value::Text(_) => {
                Criterion::of_with(&read_criterion, Some(context.reading()))
            }
        };
        let Some(origin) = place(context, &reached) else {
            return Ok(Err(ErrorValue::Value));
        };
        let grid = read(context, &origin, origin.reference.area)?;
        pairs.push(Pair { criterion, grid });
    }
    let Some(first) = pairs.first() else {
        return Err(Why::UnreadFormula);
    };
    let (columns, rows) = (
        first.grid.area.last_column - first.grid.area.first_column + 1,
        first.grid.area.last_row - first.grid.area.first_row + 1,
    );
    let alike = pairs.iter().all(|pair| {
        pair.grid.area.last_column - pair.grid.area.first_column + 1 == columns
            && pair.grid.area.last_row - pair.grid.area.first_row + 1 == rows
    });
    Ok(if alike {
        Ok(Tests {
            columns,
            pairs,
            rows,
        })
    } else {
        Err(ErrorValue::Value)
    })
}
