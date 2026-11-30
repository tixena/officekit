//! What the groups of functions share: an argument of one value read as the standard reads it
//! (ECMA-376 Part 1, sections 18.17.2.4 and 18.17.2.7), a function of values worked out element by
//! element over arrays, and the whole numbers and counts a formula's doubles stand for.

#[cfg(test)]
mod tests;

use super::book::{References, Sheets};
use super::evaluate::Why;
use super::functions::{Argument, Context};
use super::value::{Array, ErrorValue, Operand, Value};
use crate::xlsx::reference::CellReference;

/// The most values an array made of a reference's cells holds; a larger reference gives `#VALUE!`.
const MOST_VALUES: usize = 1 << 21;

/// What stands for an element a shorter array lacks.
static MISSING: Value = Value::Error(ErrorValue::NotAvailable);

/// What stands for a reference where a value is needed and none can be given.
static UNREAD: Value = Value::Error(ErrorValue::Value);

/// The cells of the one area `references` holds as an array, a cell the sheet does not hold a
/// blank; `#VALUE!` for references of more than one area, of a span of sheets, or of more than
/// [`MOST_VALUES`] cells.
///
/// # Errors
///
/// A [`Why`] to pass on.
pub(super) fn cells(context: &mut Context<'_>, references: &References) -> Result<Operand, Why> {
    let unread = Operand::Value(UNREAD.clone());
    let [reference] = references.areas.as_slice() else {
        return Ok(unread);
    };
    let sheet = match reference.sheets {
        Sheets::One(sheet) => sheet,
        Sheets::Own => context.here().0,
        Sheets::External | Sheets::Span(..) => return Ok(unread),
    };
    let area = reference.area;
    let (Ok(columns), Ok(rows)) = (
        usize::try_from(area.last_column.saturating_sub(area.first_column) + 1),
        usize::try_from(area.last_row.saturating_sub(area.first_row) + 1),
    ) else {
        return Ok(unread);
    };
    if columns.saturating_mul(rows) > MOST_VALUES {
        return Ok(unread);
    }
    context.each(
        &Operand::References(references.clone()),
        |_value, _source| {},
    )?;
    let held: Vec<CellReference> = context
        .book()
        .cells(sheet, area)
        .map(|(at, _held)| at)
        .collect();
    let mut values = vec![Value::Blank; columns * rows];
    for at in held {
        let value = context.cell(sheet, at)?;
        let row = usize::try_from(at.row - area.first_row).unwrap_or(0);
        let column = usize::try_from(at.column - area.first_column).unwrap_or(0);
        if let Some(slot) = values.get_mut(row * columns + column) {
            *slot = value;
        }
    }
    Ok(Array::new(columns, values).map_or(unread, Operand::Array))
}

/// `number` as a count of values, as a double.
pub(super) fn count(number: usize) -> f64 {
    u32::try_from(number).map_or_else(|_error| f64::from(u32::MAX), f64::from)
}

/// `argument` worked out as a function of one value takes it (section 18.17.2.4): outside an array
/// formula, one value, as [`Context::value`] gives it; in an array formula (section 18.17.2.7),
/// an array or the cells of a reference as an array, so that the function is worked out for each
/// element.
///
/// # Errors
///
/// A [`Why`] to pass on.
pub(super) fn operand(context: &mut Context<'_>, argument: Argument<'_>) -> Result<Operand, Why> {
    if !context.array_formula() {
        return context.value(&argument).map(Operand::Value);
    }
    match context.operand(&argument)? {
        Operand::References(references) => cells(context, &references),
        other @ (Operand::Array(_) | Operand::Value(_)) => Ok(other),
    }
}

/// `number` cut to its whole part; `None` for a number that is not finite or is past 2^53, above
/// which a double holds no whole number of its own.
pub(super) fn whole(number: f64) -> Option<i64> {
    const LIMIT: f64 = 9_007_199_254_740_992.0;
    if !number.is_finite() || number.abs() >= LIMIT {
        return None;
    }
    format!("{:.0}", number.trunc()).parse().ok()
}

/// `function` of the values `operands` give, element by element where one is an array (section
/// 18.17.2.7): an array of the larger number of rows and of columns, an element one array lacks
/// `#N/A`, a value paired with every element. With no array, one value. A reference left in an
/// operand is `#VALUE!`; [`operand`] makes none.
pub(super) fn zip(operands: &[Operand], function: impl Fn(&[&Value]) -> Value) -> Operand {
    let shape = operands
        .iter()
        .filter_map(|each| match each {
            Operand::Array(array) => Some((array.rows(), array.columns())),
            Operand::References(_) | Operand::Value(_) => None,
        })
        .reduce(|(rows, columns), (more_rows, more_columns)| {
            (rows.max(more_rows), columns.max(more_columns))
        });
    let Some((rows, columns)) = shape else {
        let values: Vec<&Value> = operands.iter().map(|each| element(each, 0, 0)).collect();
        return Operand::Value(function(&values));
    };
    let mut results = Vec::with_capacity(rows * columns);
    for row in 0..rows {
        for column in 0..columns {
            let values: Vec<&Value> = operands
                .iter()
                .map(|each| element(each, row, column))
                .collect();
            let lacking = operands.iter().any(|each| match each {
                Operand::Array(array) => array.get(row, column).is_none(),
                Operand::References(_) | Operand::Value(_) => false,
            });
            results.push(if lacking {
                MISSING.clone()
            } else {
                function(&values)
            });
        }
    }
    Array::new(columns, results).map_or_else(|| Operand::Value(UNREAD.clone()), Operand::Array)
}

/// The value of `operand` at `row` and `column`: an array's element, or the one value.
fn element(operand: &Operand, row: usize, column: usize) -> &Value {
    match operand {
        Operand::Array(array) => array.get(row, column).unwrap_or(&MISSING),
        Operand::References(_) => &UNREAD,
        Operand::Value(value) => value,
    }
}
