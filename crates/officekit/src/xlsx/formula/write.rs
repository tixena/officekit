//! A workbook's values written beside its formulas (ECMA-376 Part 1, sections 18.3.1.4, 18.3.1.73,
//! 18.3.1.96, 18.17.5.3, 18.17.6.6 and 18.18.11): every formula worked out through one
//! [`Calculation`], and each value put into its cell's `v` with the cell's `t` to match, the `f`
//! left as it is.

#[cfg(test)]
mod tests;

use alloc::collections::BTreeMap;
use core::mem::take;

use officekit_markup::spreadsheet::{Cell, CellType, CellTypeMember, CellValue, Row, Worksheet};

use super::book::Book;
use super::evaluate::{Calculation, Given, Left, Why};
use super::value::{ErrorValue, Value};
use crate::xlsx::reference::{CellReference, LAST_ROW, cell, column_name};
use crate::xlsx::value::escape;

/// The most cells an array formula's range may have for its values to be written: a range with
/// more is left whole as [`Why::TooLarge`], none of its cells written. officekit's own bound; the
/// standard states none.
const MOST_NEW_CELLS: u64 = 1_000_000;

/// What a recalculation did: how many cells it wrote, and each formula it did not work out.
///
/// A cell is written when its type or its value's text changes; a cell whose worked-out value is
/// the one it already stores is not counted and not touched.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Recalculated {
    /// The formulas that were not worked out, with their reasons, by sheet, then row, then column.
    pub left: Vec<Left>,
    /// How many cells were given a new type or value.
    pub written: usize,
}

/// The values worked out for a sheet, by row and then column.
pub(in crate::xlsx) struct Changes {
    sheet: usize,
    values: BTreeMap<(u32, u32), Value>,
}

impl Changes {
    /// The index of the sheet in the book.
    pub(in crate::xlsx) const fn sheet(&self) -> usize {
        self.sheet
    }
}

/// The value of every cell of `book` that holds a formula or is in an array formula's range, by
/// sheet; and every formula that was not worked out, in order.
pub(in crate::xlsx) fn work(book: &Book<'_>, given: &Given) -> (Vec<Changes>, Vec<Left>) {
    let mut calculation = Calculation::new(book, given);
    let mut changes = Vec::new();
    let mut too_large = Vec::new();
    for sheet in 0..book.sheet_count() {
        let mut values = BTreeMap::new();
        for (at, _cell) in book.cells(sheet, book.used(sheet)) {
            if book.formula(sheet, at).is_some()
                && let Ok(found) = calculation.value(sheet, at)
            {
                values.insert((at.row, at.column), found);
            }
        }
        for (index, array) in book.arrays(sheet).iter().enumerate() {
            let area = array.area;
            let first_row = area.first_row.min(area.last_row);
            let last_row = area.first_row.max(area.last_row);
            let first_column = area.first_column.min(area.last_column);
            let last_column = area.first_column.max(area.last_column);
            let count =
                u64::from(last_row - first_row + 1) * u64::from(last_column - first_column + 1);
            if count > MOST_NEW_CELLS {
                values.retain(|&(row, column), _| {
                    !(first_row..=last_row).contains(&row)
                        || !(first_column..=last_column).contains(&column)
                });
                too_large.push(Left {
                    cell: CellReference::new(first_column, first_row),
                    sheet,
                    why: Why::TooLarge,
                });
                continue;
            }
            for row in first_row..=last_row {
                for column in first_column..=last_column {
                    if book.cell(sheet, CellReference::new(column, row)).is_some() {
                        continue;
                    }
                    if let Ok(found) = calculation.array_element(
                        sheet,
                        index,
                        row - first_row,
                        column - first_column,
                    ) {
                        values.entry((row, column)).or_insert(found);
                    }
                }
            }
        }
        if !values.is_empty() {
            changes.push(Changes { sheet, values });
        }
    }
    let mut left = calculation.left().to_vec();
    for refused in too_large {
        if !left
            .iter()
            .any(|each| each.sheet == refused.sheet && each.cell == refused.cell)
        {
            left.push(refused);
        }
    }
    left.sort_by_key(|each| (each.sheet, each.cell.row, each.cell.column));
    left.dedup();
    (changes, left)
}

/// Put each value of `changes` into its cell of `worksheet`, adding a row or a cell where the
/// sheet holds none; the number of cells whose type or value changed.
pub(in crate::xlsx) fn apply(worksheet: &mut Worksheet, changes: &Changes) -> usize {
    let rows = &mut worksheet.sheet_data.row;
    let places = places_of(rows);
    let mut written = 0;
    let mut added: BTreeMap<u32, Vec<Cell>> = BTreeMap::new();
    let mut needs_numbers = false;
    for (&(row, column), value) in &changes.values {
        let (kind, text) = typed(value);
        if let Some(&(row_index, cell_index)) = places.get(&(row, column)) {
            if let Some(target) = rows
                .get_mut(row_index)
                .and_then(|found| found.cell.get_mut(cell_index))
                && set(target, kind, &text)
            {
                written += 1;
            }
            continue;
        }
        let Some(name) = column_name(column).filter(|_| (1..=LAST_ROW).contains(&row)) else {
            continue;
        };
        let mut created = Cell::default();
        created.r = Some(format!("{name}{row}").into());
        if set(&mut created, kind, &text) {
            written += 1;
        }
        added.entry(row).or_default().push(created);
        needs_numbers = true;
    }
    if needs_numbers {
        number_explicitly(rows);
        merge(rows, added);
    }
    written
}

/// Put the cells `added`, each row's in column order, into the rows `rows`, which all have an `r`,
/// and a row for each number `rows` has none of, in the order of the rows' numbers.
fn merge(rows: &mut Vec<Row>, mut added: BTreeMap<u32, Vec<Cell>>) {
    for row in rows.iter_mut() {
        let Some(new_cells) = row_of(row).and_then(|number| added.remove(&number)) else {
            continue;
        };
        let old = take(&mut row.cell);
        let mut merged = Vec::with_capacity(old.len() + new_cells.len());
        let mut incoming = new_cells.into_iter().peekable();
        for held in old {
            let column = column_of(&held).unwrap_or(0);
            while let Some(next) = incoming.next_if(|next| column_of(next).unwrap_or(0) < column) {
                merged.push(next);
            }
            merged.push(held);
        }
        merged.extend(incoming);
        row.cell = merged;
        row.spans = None;
    }
    if added.is_empty() {
        return;
    }
    let old = take(rows);
    let mut fresh = added.into_iter().peekable();
    for row in old {
        let number = row_of(&row).unwrap_or(0);
        while let Some((new_number, new_cells)) = fresh.next_if(|next| next.0 < number) {
            rows.push(new_row(new_number, new_cells));
        }
        rows.push(row);
    }
    for (new_number, new_cells) in fresh {
        rows.push(new_row(new_number, new_cells));
    }
}

/// A row numbered `number` holding `cells`.
fn new_row(number: u32, cells: Vec<Cell>) -> Row {
    let mut row = Row::default();
    row.r = Some(number.to_string().into());
    row.cell = cells;
    row
}

/// The column of a cell with an explicit `r`.
fn column_of(held: &Cell) -> Option<u32> {
    held.r.as_deref().and_then(cell).map(|place| place.column)
}

/// Give each row and cell that has no `r` the one its place implies, so that a row or a cell put
/// before it moves none.
fn number_explicitly(rows: &mut [Row]) {
    let mut row_number = 0_u32;
    for row in rows {
        row_number = row
            .r
            .as_deref()
            .and_then(|text| text.trim().parse().ok())
            .unwrap_or_else(|| row_number.saturating_add(1));
        if row.r.is_none() {
            row.r = Some(row_number.to_string().into());
        }
        let mut column = 0_u32;
        for held in &mut row.cell {
            let place = held
                .r
                .as_deref()
                .and_then(cell)
                .unwrap_or_else(|| CellReference::new(column.saturating_add(1), row_number));
            column = place.column;
            if held.r.is_none()
                && let Some(letters) = column_name(place.column)
            {
                held.r = Some(format!("{letters}{row_number}").into());
            }
        }
    }
}

/// The index of each cell's row and of the cell in it, by the cell's row and column; of two cells
/// at one place the first.
fn places_of(rows: &[Row]) -> BTreeMap<(u32, u32), (usize, usize)> {
    let mut places = BTreeMap::new();
    let mut row_number = 0_u32;
    for (row_index, row) in rows.iter().enumerate() {
        row_number = row_of(row).unwrap_or_else(|| row_number.saturating_add(1));
        let mut column = 0_u32;
        for (cell_index, held) in row.cell.iter().enumerate() {
            let place = held.r.as_deref().map_or_else(
                || Some(CellReference::new(column.saturating_add(1), row_number)),
                cell,
            );
            let Some(at) = place else { continue };
            column = at.column;
            places
                .entry((at.row, at.column))
                .or_insert((row_index, cell_index));
        }
    }
    places
}

/// The number of a row with an explicit `r`.
fn row_of(row: &Row) -> Option<u32> {
    let text = row.r.as_deref()?;
    text.trim().parse().ok()
}

/// Give `target` the type `kind` and the text `text`; whether either changed.
fn set(target: &mut Cell, kind: CellTypeMember, text: &str) -> bool {
    let preserve =
        text.starts_with([' ', '\t', '\r', '\n']) || text.ends_with([' ', '\t', '\r', '\n']);
    let space = preserve.then(|| Box::<str>::from("preserve"));
    let stored_kind = target
        .t
        .as_ref()
        .and_then(|found| found.value().ok())
        .unwrap_or(CellTypeMember::N);
    let unchanged = stored_kind == kind
        && target.rich_text_inline.is_none()
        && target
            .value
            .as_deref()
            .is_some_and(|stored| &*stored.value == text && stored.space == space);
    if unchanged {
        return false;
    }
    let keeps_n =
        kind == CellTypeMember::N && matches!(target.t, Some(CellType::Member(CellTypeMember::N)));
    target.t = (kind != CellTypeMember::N || keeps_n).then_some(CellType::Member(kind));
    target.rich_text_inline = None;
    let value = target
        .value
        .get_or_insert_with(|| Box::new(CellValue::default()));
    value.value = text.into();
    value.space = space;
    true
}

/// The type and the text of the value `value` as a cell stores it (sections 18.18.11 and
/// 18.17.6.6). A blank is the number 0, what a reference to an empty cell gives; a number no
/// double holds is `#NUM!`.
fn typed(value: &Value) -> (CellTypeMember, String) {
    match value {
        Value::Blank => (CellTypeMember::N, "0".to_owned()),
        Value::Boolean(logical) => (
            CellTypeMember::B,
            if *logical { "1" } else { "0" }.to_owned(),
        ),
        Value::Error(error) => (CellTypeMember::E, error.to_string()),
        Value::Number(number) if number.is_finite() => (CellTypeMember::N, written(*number)),
        Value::Number(_) => (CellTypeMember::E, ErrorValue::Number.to_string()),
        Value::Text(text) => (CellTypeMember::Str, escape(text).into_owned()),
    }
}

/// `number` as the shortest text that reads back as the same double (section 18.17.5.3): the
/// general form with no exponent unless the number is 1E21 or more, or under 1E-6, and then as
/// Excel writes it, `1.5E+21` and `1E-07`. Negative zero is `-0`.
pub(super) fn written(number: f64) -> String {
    if number == 0.0_f64 {
        return if number.is_sign_negative() { "-0" } else { "0" }.to_owned();
    }
    let scientific = format!("{number:e}");
    let Some((mantissa, exponent)) = scientific.split_once('e') else {
        return scientific;
    };
    let Ok(power_of_ten) = exponent.parse::<i32>() else {
        return scientific;
    };
    if (-6..21).contains(&power_of_ten) {
        format!("{number}")
    } else {
        let sign = if power_of_ten < 0 { '-' } else { '+' };
        format!("{mantissa}E{sign}{:02}", power_of_ten.unsigned_abs())
    }
}
