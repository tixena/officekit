//! The tables an insert or a delete moves: their ranges, their columns with the header cells of
//! those added, the formulas of their columns, and every formula that names a deleted column. A
//! table that loses every column is deleted, and one that loses every data row keeps the first,
//! empty.

#[cfg(test)]
mod tests;

use alloc::collections::BTreeSet;
use core::iter;

use officekit_xml::element::{Element, Node};
use officekit_xml::packaging::part_name::PartName;

use super::formats::{formula_of, outside_cells, write_formula};
use super::ranges::retain_children;
use super::references::{move_held, remove_view_filters};
use super::{Sheets, last_line, parts_of_type, range_text, refused, shifted, span, with_span};
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::text::child_text;
use crate::edit::tree::{Loc, R, S, at_mut, attribute, is_named, locations, set_attribute};
use crate::edit::workbook::cells::{blocked, drop_attributes, one, remove, set};
use crate::edit::workbook::reference::{CellRange, Sheet};
use crate::edit::workbook::tables::{
    COLUMN_FORMULAS, Table, may_name_column, read, rewrite_formulas, table_parts,
};
use crate::edit::workbook::value::CellInput;
use crate::edit::workbook::{child, children_mut, new_element, related_parts, sheet_children};
use crate::parts::{query_table, slicer_cache};
use crate::xlsx::Xlsx;
use crate::xlsx::formula::shift::{Axis, Change, Edit, Refusal, without_column, without_table};
use crate::xlsx::formula::{ParseError, same_column};
use crate::xlsx::reference::{Area, area};

const X15: &str = "http://schemas.microsoft.com/office/spreadsheetml/2010/11/main";

/// Move the tables of the changed sheet, their columns, and every table's formulas.
///
/// # Errors
///
/// [`EditError::Blocked`], naming the place of a formula that cannot be moved.
pub fn change(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    change: &Change<'_>,
) -> Result<(), EditError> {
    for sheet in iter::once(&book.changed).chain(&book.others) {
        for part in table_parts(session, &sheet.part) {
            column_formulas(session, &part, sheet, change)?;
        }
    }
    for part in table_parts(session, &book.changed.part) {
        if let Some(table) = read(session, &part)? {
            move_table(session, book, table, change)?;
        }
    }
    Ok(())
}

/// Refuse a change that deletes a table's header row, that pushes a part of a table off the sheet,
/// that changes the columns of one a query fills, or that deletes a column a slicer names.
///
/// # Errors
///
/// [`EditError::Blocked`], naming the table, and the column a slicer names.
pub fn check(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    change: &Change<'_>,
) -> Result<(), EditError> {
    for part in table_parts(session, &book.changed.part) {
        let Some(table) = read(session, &part)? else {
            continue;
        };
        let (first, last) = span(change.axis, table.area);
        let refusal = |lines: (u32, u32), reason: String| {
            blocked(
                &book.changed,
                with_span(change.axis, table.area, lines),
                reason,
            )
        };
        let name = &table.name;
        let (at, end) = match change.edit {
            Edit::Delete { at, count } => (at, at.saturating_add(count)),
            Edit::Insert { at, count } => {
                if at <= last && last.saturating_add(count) > last_line(change.axis) {
                    return Err(refusal(
                        (first, last),
                        format!(
                            "is the table `{name}`, which would be pushed past the sheet's last \
                             row or column"
                        ),
                    ));
                }
                if change.axis == Axis::Columns && first < at && at <= last {
                    not_queried(session, &book.changed, &table)?;
                }
                continue;
            }
        };
        if change.axis == Axis::Columns {
            if at <= last && first < end {
                not_queried(session, &book.changed, &table)?;
                not_sliced(session, &book.changed, &table, (at.max(first), end - 1))?;
            }
            continue;
        }
        let data = table.data_rows().0;
        if first < data && at < data && first < end {
            return Err(refusal(
                (first, data - 1),
                format!("is the header row of the table `{name}`, which must keep it"),
            ));
        }
    }
    Ok(())
}

/// Delete the tables of the changed sheet whose every column `change` deletes, and write `#REF!`
/// for each reference to them.
///
/// # Errors
///
/// [`EditError::Blocked`], naming the place of a formula that cannot be read.
pub fn delete(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    change: &Change<'_>,
) -> Result<(), EditError> {
    if change.axis == Axis::Rows {
        return Ok(());
    }
    for part in table_parts(session, &book.changed.part) {
        let Some(table) = read(session, &part)? else {
            continue;
        };
        if is_deleted(change, span(Axis::Columns, table.area)) {
            rewrite_all(
                session,
                book,
                &table,
                |text| !text.trim().is_empty(),
                |text, own| without_table(text, &table.name, own),
            )?;
            remove_table(session, &book.changed.part, &part)?;
        }
    }
    Ok(())
}

/// Remove from the changed sheet the cells of each of `tables` in the rows `kept`, and say in the
/// part of one left with one data row that the row is empty.
///
/// # Errors
///
/// [`EditError::Blocked`] for an array formula or a data table the row is a part of.
pub fn empty(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    tables: &[Table],
    kept: &BTreeSet<u32>,
) -> Result<(), EditError> {
    for table in tables {
        let (first, last) = table.data_rows();
        let rows: Vec<u32> = kept.range(first..=last).copied().collect();
        for row in &rows {
            let cells = CellRange {
                area: with_span(Axis::Rows, table.area, (*row, *row)),
                sheet: book.changed.name.clone(),
            };
            remove(session, &cells)?;
        }
        if rows.len() == 1 {
            let root = &mut session.tree(&table.part)?.root;
            set_attribute(root, "", "", "insertRow", "1");
        }
    }
    Ok(())
}

/// The tables of the changed sheet whose every data row `change` deletes.
///
/// # Errors
///
/// The errors of reading the tables.
pub fn emptied(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    change: &Change<'_>,
) -> Result<Vec<Table>, EditError> {
    let mut found = Vec::new();
    if change.axis == Axis::Rows {
        for part in table_parts(session, &book.changed.part) {
            found.extend(
                read(session, &part)?.filter(|table| is_deleted(change, table.data_rows())),
            );
        }
    }
    Ok(found)
}

/// Add `count` columns at `index` of the table `root`, whose columns are named `taken`; their
/// names.
fn add_columns(
    root: &mut Element,
    index: usize,
    count: u32,
    mut taken: Vec<String>,
) -> Vec<String> {
    let mut names = Vec::new();
    for _ in 0..count {
        let name = free_column_name(&taken);
        taken.push(name.clone());
        names.push(name);
    }
    let Some(list) = children_mut(root, "tableColumns").next() else {
        return names;
    };
    let highest = list
        .child_elements()
        .filter_map(|column| attribute(column, "", "id")?.trim().parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    let prefix = list.name.prefix.to_string();
    let added: Vec<Node> = names
        .iter()
        .zip(highest.saturating_add(1)..)
        .map(|(name, id)| {
            let mut column = new_element(&prefix, "tableColumn");
            set_attribute(&mut column, "", "", "id", &id.to_string());
            set_attribute(&mut column, "", "", "name", name);
            Node::Element(column)
        })
        .collect();
    let place = column_places(list)
        .nth(index)
        .unwrap_or(list.children.len());
    list.children.splice(place..place, added);
    count_columns(list);
    names
}

/// Move the formulas of the columns of the table `part`, which stands on `sheet`.
fn column_formulas(
    session: &mut Session<Xlsx>,
    part: &PartName,
    sheet: &Sheet,
    change: &Change<'_>,
) -> Result<(), EditError> {
    let mut moved: Vec<(Loc, String)> = Vec::new();
    for (loc, element) in locations(&session.read(part)?.root) {
        if COLUMN_FORMULAS
            .iter()
            .any(|local| is_named(element, S, local))
            && let Some(text) = shifted(&child_text(element), Some(&sheet.name), change, || {
                part.to_string()
            })?
        {
            moved.push((loc, text));
        }
    }
    write(session, part, moved)
}

/// The places of the columns among the children of the `tableColumns` `list`.
fn column_places(list: &Element) -> impl Iterator<Item = usize> {
    list.children
        .iter()
        .enumerate()
        .filter(
            |(_, node)| matches!(node, Node::Element(column) if is_named(column, S, "tableColumn")),
        )
        .map(|(place, _)| place)
}

/// Give the `tableColumns` `list` the `count` of its columns, when it states one.
fn count_columns(list: &mut Element) {
    if attribute(list, "", "count").is_some() {
        let count = column_places(list).count();
        set_attribute(list, "", "", "count", &count.to_string());
    }
}

/// The lowest `Column<N>` no name of `taken` is, as a formula compares the names of columns.
fn free_column_name(taken: &[String]) -> String {
    let mut number = 1_u32;
    loop {
        let name = format!("Column{number}");
        if !taken.iter().any(|other| same_column(other, &name)) {
            return name;
        }
        number += 1;
    }
}

/// Whether `change` deletes every one of the lines `first` to `last`, of which there is one or more.
const fn is_deleted(change: &Change<'_>, (first, last): (u32, u32)) -> bool {
    if let Edit::Delete { at, count } = change.edit {
        first <= last && at <= first && last < at.saturating_add(count)
    } else {
        false
    }
}

/// `cells` of a table after `change`, which [`check`] let through. Unlike those of a formula's
/// area, its lines are counted one by one up to the sheet's edge, as its columns are.
fn moved_table(change: &Change<'_>, cells: Area) -> Area {
    let (first, last) = span(change.axis, cells);
    let lines = match change.edit {
        Edit::Delete { at, count } => {
            let end = at.saturating_add(count);
            let deleted_before = |line: u32| end.min(line).saturating_sub(at);
            (
                first - deleted_before(first),
                last - deleted_before(last + 1),
            )
        }
        Edit::Insert { at, count } => {
            let pushed = |line: u32| if line >= at { line + count } else { line };
            (pushed(first), pushed(last))
        }
    };
    with_span(change.axis, cells, lines)
}

/// Move `table` of the changed sheet and what it holds, and add or remove its columns.
fn move_table(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    mut table: Table,
    change: &Change<'_>,
) -> Result<(), EditError> {
    let (first, last) = span(change.axis, table.area);
    let moved = moved_table(change, table.area);
    let root = &mut session.tree(&table.part)?.root;
    // The filter's range follows the table's, which reaches no further than its columns.
    let filter = children_mut(root, "autoFilter")
        .find_map(|held| attribute(held, "", "ref").and_then(area))
        .map(|cells| moved_table(change, cells));
    move_held(root, change);
    if let Some((held, cells)) = children_mut(root, "autoFilter").next().zip(filter) {
        set_attribute(held, "", "", "ref", &range_text(cells, "A1"));
    }
    if moved != table.area {
        set_attribute(root, "", "", "ref", &range_text(moved, "A1"));
    }
    table.area = moved;
    if change.axis == Axis::Rows {
        remove_totals(root, (last, table.totals_rows), change);
        return Ok(());
    }
    let index = |column: u32| usize::try_from(column - first).unwrap_or(usize::MAX);
    if let Edit::Insert { at, count } = change.edit
        && first < at
        && at <= last
    {
        let names = add_columns(root, index(at), count, table.columns);
        if table.header_rows > 0 {
            let headers = CellRange {
                area: one((moved.first_row, at)),
                sheet: book.changed.name.clone(),
            };
            let values: Vec<CellInput> = names.into_iter().map(CellInput::Text).collect();
            set(session, &headers, &[values])?;
        }
    } else if let Edit::Delete { at, count } = change.edit
        && at <= last
        && first < at.saturating_add(count)
    {
        let from = index(at.max(first));
        let to = index(at.saturating_add(count - 1).min(last));
        remove_columns(root, from, to);
        let deleted: Vec<String> = table
            .columns
            .iter()
            .take(to + 1)
            .skip(from)
            .cloned()
            .collect();
        without_columns(session, book, &table, &deleted)?;
    } else {
        // The table keeps its columns.
    }
    Ok(())
}

/// Refuse a change of the columns of `table` of `sheet` when a query fills it.
fn not_queried(session: &mut Session<Xlsx>, sheet: &Sheet, table: &Table) -> Result<(), EditError> {
    let root = &session.read(&table.part)?.root;
    if attribute(root, "", "tableType") == Some("queryTable")
        || !related_parts(session, &table.part, &query_table::RELATIONSHIP_TYPE).is_empty()
    {
        return Err(blocked(
            sheet,
            table.area,
            format!(
                "is the table `{}`, which a query fills; officekit does not change its columns yet",
                table.name
            ),
        ));
    }
    Ok(())
}

/// Refuse the delete of the sheet's columns `first` to `last` when a slicer names one of `table`
/// among them.
fn not_sliced(
    session: &mut Session<Xlsx>,
    sheet: &Sheet,
    table: &Table,
    (first, last): (u32, u32),
) -> Result<(), EditError> {
    let number = |element: &Element, local: &str| {
        attribute(element, "", local).and_then(|text| text.trim().parse::<u32>().ok())
    };
    let root = &session.read(&table.part)?.root;
    let id = number(root, "id");
    let deleted: Vec<(u32, Option<u32>, String)> = child(root, "tableColumns")
        .into_iter()
        .flat_map(Element::child_elements)
        .filter(|column| is_named(column, S, "tableColumn"))
        .map(|column| number(column, "id"))
        .zip(&table.columns)
        .zip(table.area.first_column..)
        .map(|((column, name), place)| (place, column, name.clone()))
        .filter(|(place, _, _)| (first..=last).contains(place))
        .collect();
    for part in parts_of_type(session, slicer_cache::CONTENT_TYPE)? {
        for (_, element) in locations(&session.read(&part)?.root) {
            if is_named(element, X15, "tableSlicerCache")
                && number(element, "tableId") == id
                && let Some(named) = number(element, "column")
                && let Some((place, _, name)) =
                    deleted.iter().find(|(_, column, _)| *column == Some(named))
            {
                return Err(blocked(
                    sheet,
                    with_span(Axis::Columns, table.area, (*place, *place)),
                    format!(
                        "is the column `{name}` of the table `{}`, which a slicer filters",
                        table.name
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// Remove the columns from `from` to `to` of the table `root`.
fn remove_columns(root: &mut Element, from: usize, to: usize) {
    if let Some(list) = children_mut(root, "tableColumns").next() {
        let places: Vec<usize> = column_places(list).take(to + 1).skip(from).collect();
        for place in places.into_iter().rev() {
            list.children.remove(place);
        }
        count_columns(list);
    }
}

/// Remove the table `part` of the sheet `sheet`, its `tablePart`, and its filters in the sheet's
/// views.
fn remove_table(
    session: &mut Session<Xlsx>,
    sheet: &PartName,
    part: &PartName,
) -> Result<(), EditError> {
    let ids: Vec<String> = sheet_children(&session.read(sheet)?.root, "tableParts")
        .filter_map(|entry| attribute(entry, R, "id").map(str::to_owned))
        .collect();
    let mut gone = Vec::new();
    for id in ids {
        if session
            .target_of(sheet, &id)?
            .is_some_and(|target| target.folded() == part.folded())
        {
            gone.push(id);
        }
    }
    retain_children(&mut session.tree(sheet)?.root, "tableParts", |entry| {
        attribute(entry, R, "id").is_none_or(|id| !gone.iter().any(|held| held == id))
    });
    if let Some(id) = attribute(&session.read(part)?.root, "", "id").map(str::to_owned) {
        remove_view_filters(session, sheet, &id)?;
    }
    session.remove_part(part)
}

/// Say in the table `root`, whose last `count` rows up to `last` are totals, which of them `change`
/// leaves. Its columns keep what their totals were.
fn remove_totals(root: &mut Element, (last, count): (u32, u32), change: &Change<'_>) {
    let Edit::Delete { at, count: lines } = change.edit else {
        return;
    };
    let end = last.saturating_add(1);
    let gone = at
        .saturating_add(lines)
        .min(end)
        .saturating_sub(at.max(end.saturating_sub(count)));
    if gone == 0 {
        return;
    }
    if gone < count {
        let left = (count - gone).to_string();
        set_attribute(root, "", "", "totalsRowCount", &left);
    } else {
        drop_attributes(root, &["totalsRowCount"]);
        set_attribute(root, "", "", "totalsRowShown", "0");
    }
}

/// Rewrite with `rewritten` every formula of the workbook that `is_read` picks, for `table` of the
/// changed sheet, as [`rewrite_formulas`] does, those outside the cells of the sheets among them.
fn rewrite_all<R>(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    table: &Table,
    is_read: fn(&str) -> bool,
    rewritten: R,
) -> Result<(), EditError>
where
    R: Fn(&str, bool) -> Result<String, ParseError>,
{
    rewrite_formulas(session, &book.changed.part, table, is_read, &rewritten)?;
    for sheet in iter::once(&book.changed).chain(&book.others) {
        let mut changed: Vec<(Loc, String)> = Vec::new();
        for (loc, element) in outside_cells(&session.read(&sheet.part)?.root) {
            if let Some(text) = formula_of(element).filter(|text| is_read(text)) {
                let written = rewritten(&text, false)
                    .map_err(|error| refused(sheet.name.clone(), &Refusal::Unread(error)))?;
                if written != text {
                    changed.push((loc, written));
                }
            }
        }
        write(session, &sheet.part, changed)?;
    }
    Ok(())
}

/// Write `#REF!` for each reference to the columns `deleted` of `table`, in every formula of the
/// workbook.
fn without_columns(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    table: &Table,
    deleted: &[String],
) -> Result<(), EditError> {
    rewrite_all(session, book, table, may_name_column, |text, own| {
        deleted.iter().try_fold(text.to_owned(), |held, column| {
            without_column(&held, &table.name, own, column)
        })
    })
}

/// Give the elements of `part` at the places of `formulas` their new texts.
fn write(
    session: &mut Session<Xlsx>,
    part: &PartName,
    formulas: Vec<(Loc, String)>,
) -> Result<(), EditError> {
    if !formulas.is_empty() {
        let root = &mut session.tree(part)?.root;
        for (loc, text) in formulas {
            if let Some(element) = at_mut(root, &loc) {
                write_formula(element, &text);
            }
        }
    }
    Ok(())
}
