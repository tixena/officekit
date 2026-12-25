//! Rows and columns inserted into a worksheet or deleted from it, with every reference to its cells
//! moved. What cannot be moved refuses the operation.

mod boxes;
mod breaks;
mod cells;
pub mod drawn;
mod elsewhere;
pub mod formats;
mod formulas;
mod notes;
mod ranges;
mod references;
pub mod refusals;
mod tables;
#[cfg(test)]
mod tests;

use alloc::collections::BTreeSet;
use std::time::SystemTime;

use officekit_xml::packaging::part_name::PartName;

use super::cells::one;
use super::reference::{Sheet, area_text, find_sheet};
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::xlsx::Xlsx;
use crate::xlsx::formula::shift::{Axis, Change, Edit, Refusal, shift};
use crate::xlsx::reference::{Area, LAST_COLUMN, LAST_ROW, cell};

/// The sheets of the workbook an operation changes.
pub struct Sheets {
    changed: Sheet,
    /// Every sheet's name, in the workbook's order.
    names: Vec<String>,
    /// Every sheet but the changed one, those that are no worksheet among them.
    others: Vec<Sheet>,
}

impl Sheets {
    /// The sheets of the workbook, whose trees are all stored; `name` is the one changed.
    fn of(session: &mut Session<Xlsx>, name: &str) -> Result<Self, EditError> {
        let changed = find_sheet(session, name)?;
        let entries = session.file().sheets()?;
        Ok(Self {
            names: entries.iter().map(|entry| entry.name.clone()).collect(),
            others: entries
                .into_iter()
                .filter(|entry| entry.part.folded() != changed.part.folded())
                .map(|entry| Sheet {
                    name: entry.name,
                    part: entry.part,
                })
                .collect(),
            changed,
        })
    }
}

/// `change` as one delete for each run of its lines without those of `kept`, the last run first, so
/// that none moves the lines of the next.
fn around<'book>(change: &Change<'book>, kept: &BTreeSet<u32>) -> Vec<Change<'book>> {
    let Edit::Delete { at, count } = change.edit else {
        return vec![*change];
    };
    if kept.is_empty() {
        return vec![*change];
    }
    let mut runs = Vec::new();
    let mut from = at;
    for stop in kept.iter().copied().chain([at.saturating_add(count)]) {
        if from < stop {
            runs.push(Change {
                edit: Edit::Delete {
                    at: from,
                    count: stop - from,
                },
                ..*change
            });
        }
        from = stop.saturating_add(1);
    }
    runs.reverse();
    runs
}

/// Insert or delete lines of `sheet`, and move every reference to its cells. The first data row of
/// a table whose every data row is deleted stays, with no cell in the table. The ids it gives out
/// are made at `now`.
///
/// # Errors
///
/// [`EditError::NoSheet`], and [`EditError::Blocked`] naming what refuses the operation.
pub fn change_lines(
    session: &mut Session<Xlsx>,
    sheet: &str,
    axis: Axis,
    edit: Edit,
    now: SystemTime,
) -> Result<(), EditError> {
    session.flush()?;
    let book = Sheets::of(session, sheet)?;
    let names: Vec<&str> = book.names.iter().map(String::as_str).collect();
    let change = Change::new(axis, edit, &book.changed.name, &names);
    let emptied = tables::emptied(session, &book, &change)?;
    let kept = emptied.iter().map(|table| table.data_rows().0).collect();
    let runs = around(&change, &kept);
    refusals::check(session, &book, &change, &runs)?;
    // Moved formula cells make the chain wrong even when no formula was added or removed.
    session.file_mut().remove_calculation_chain()?;
    tables::empty(session, &book, &emptied, &kept)?;
    tables::delete(session, &book, &change)?;
    for run in &runs {
        change_run(session, &book, run, now)?;
    }
    Ok(())
}

/// Make `change`, which nothing refuses, and move every reference to the cells of its sheet.
fn change_run(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    change: &Change<'_>,
    now: SystemTime,
) -> Result<(), EditError> {
    formulas::change(session, book, change)?;
    cells::change(session, book, change)?;
    ranges::change(session, book, change)?;
    elsewhere::change(session, change)?;
    references::change(session, book, change)?;
    breaks::change(session, book, change)?;
    tables::change(session, book, change)?;
    formats::change(session, book, change, now)?;
    let shape_ids = drawn::shape_ids(session, &book.changed.part)?;
    notes::change(session, book, change, &shape_ids)?;
    drawn::change(session, book, change, &shape_ids)
}

/// The last line a sheet has on `axis`.
const fn last_line(axis: Axis) -> u32 {
    match axis {
        Axis::Columns => LAST_COLUMN,
        Axis::Rows => LAST_ROW,
    }
}

/// `cells` of the changed sheet after `change`; `None` when none is left.
fn moved_area(change: &Change<'_>, cells: Area) -> Option<Area> {
    let (first, last) = span(change.axis, cells);
    change
        .lines(first, last)
        .map(|lines| with_span(change.axis, cells, lines))
}

/// The parts of the package whose content type is `content_type`.
pub fn parts_of_type(
    session: &Session<Xlsx>,
    content_type: &str,
) -> Result<Vec<PartName>, EditError> {
    let package = session.file().package();
    let mut parts = package.part_names()?;
    parts.retain(|part| package.content_type(part) == Some(content_type));
    Ok(parts)
}

/// `cells` as an attribute that held `stated` names them: whole lines without the other axis only
/// when `stated` left it out.
fn range_text(cells: Area, stated: &str) -> String {
    let corner = |row: u32, column: u32| area_text(one((row, column)));
    let first = corner(cells.first_row, cells.first_column);
    let last = corner(cells.last_row, cells.last_column);
    if first == last {
        first
    } else if stated.split(':').all(|part| cell(part).is_some())
        || (cells.whole_columns() && cells.whole_rows())
    {
        format!("{first}:{last}")
    } else {
        area_text(cells)
    }
}

/// The error for `refusal`, which `range`, a cell, a name or a part, gave.
fn refused(range: String, refusal: &Refusal) -> EditError {
    let reason = match refusal {
        Refusal::SeveralSheets(text) => {
            format!("holds `{text}`, which spans the changed sheet and others")
        }
        Refusal::Unread(error) => format!("holds a formula that cannot be read: {error}"),
    };
    EditError::Blocked { range, reason }
}

/// The formula `text` after `change`, `None` when it stays as it is; `own` as for [`shift`], and
/// `shown` what a refusal calls its place. An empty text is no formula.
fn shifted<N>(
    text: &str,
    own: Option<&str>,
    change: &Change<'_>,
    shown: N,
) -> Result<Option<String>, EditError>
where
    N: FnOnce() -> String,
{
    if text.trim().is_empty() {
        return Ok(None);
    }
    let moved = shift(text, own, change).map_err(|refusal| refused(shown(), &refusal))?;
    Ok((moved != text).then_some(moved))
}

/// The first and the last line of `cells` on `axis`.
const fn span(axis: Axis, cells: Area) -> (u32, u32) {
    match axis {
        Axis::Columns => (cells.first_column, cells.last_column),
        Axis::Rows => (cells.first_row, cells.last_row),
    }
}

/// `cells` with the lines `first` to `last` on `axis`.
const fn with_span(axis: Axis, cells: Area, (first, last): (u32, u32)) -> Area {
    match axis {
        Axis::Columns => Area::new(first, cells.first_row, last, cells.last_row),
        Axis::Rows => Area::new(cells.first_column, first, cells.last_column, last),
    }
}
