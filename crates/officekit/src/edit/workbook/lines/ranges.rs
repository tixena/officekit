//! The ranges of the changed sheet an insert or a delete moves: merged ranges, hyperlinks and the
//! cells of its views; and the places every sheet's hyperlinks name.

use core::iter;

use officekit_xml::element::{Element, Node};

use super::{Sheets, last_line, moved_area, range_text, refused};
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::tree::{Loc, R, S, at, at_mut, attribute, is_named, set_attribute};
use crate::edit::workbook::cells::{contains, drop_attributes, one};
use crate::edit::workbook::reference::{Sheet, area_text};
use crate::edit::workbook::{child_place, children_mut};
use crate::xlsx::Xlsx;
use crate::xlsx::formula::shift::{Axis, Change, Edit, Refusal, shift};
use crate::xlsx::reference::{Area, CellReference, area, cell};

/// Move the merged ranges, the hyperlinks and the views of the changed sheet, and the places the
/// hyperlinks of every sheet name.
///
/// # Errors
///
/// [`EditError::Blocked`] for a hyperlink to a range over the changed sheet and others.
pub fn change(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    change: &Change<'_>,
) -> Result<(), EditError> {
    let root = &mut session.tree(&book.changed.part)?.root;
    merged_ranges(root, change);
    retain_children(root, "hyperlinks", |link| keep_range(link, change));
    for views in children_mut(root, "sheetViews") {
        for view in children_mut(views, "sheetView") {
            move_view(view, change);
        }
    }
    for sheet in iter::once(&book.changed).chain(&book.others) {
        let moved = locations(&session.read(&sheet.part)?.root, sheet, change)?;
        if moved.is_empty() {
            continue;
        }
        let tree = &mut session.tree(&sheet.part)?.root;
        for (loc, text) in moved {
            if let Some(link) = at_mut(tree, &loc) {
                set_attribute(link, "", "", "location", &text);
            }
        }
    }
    Ok(())
}

/// The cell `from` of a view after `change`; the first one left after the deleted lines when it is
/// deleted, and the last one of the sheet when it is pushed off.
pub fn left_cell(from: CellReference, change: &Change<'_>) -> CellReference {
    change.place(from).unwrap_or_else(|| {
        let (Edit::Delete { at, count } | Edit::Insert { at, count }) = change.edit;
        let line = if change.edit == (Edit::Delete { at, count }) {
            at
        } else {
            last_line(change.axis)
        };
        match change.axis {
            Axis::Columns => CellReference::new(line, from.row),
            Axis::Rows => CellReference::new(from.column, line),
        }
    })
}

/// Move the attribute `ref` of `element`; whether a cell of it is left. A `ref` that names no cells
/// stays.
pub fn keep_range(element: &mut Element, change: &Change<'_>) -> bool {
    let Some((text, stated)) =
        attribute(element, "", "ref").and_then(|text| Some((text, area(text)?)))
    else {
        return true;
    };
    let Some(moved) = moved_area(change, stated) else {
        return false;
    };
    if moved != stated {
        let written = range_text(moved, text);
        set_attribute(element, "", "", "ref", &written);
    }
    true
}

/// The new `location` of each hyperlink of the sheet `root` that `change` gives one, with its place.
fn locations(
    root: &Element,
    sheet: &Sheet,
    change: &Change<'_>,
) -> Result<Vec<(Loc, String)>, EditError> {
    let Some((place, links)) =
        child_place(root, "hyperlinks").and_then(|place| Some((place, at(root, &[place])?)))
    else {
        return Ok(Vec::new());
    };
    let mut found = Vec::new();
    for (index, node) in links.children.iter().enumerate() {
        let Node::Element(link) = node else {
            continue;
        };
        // With a relationship, the location is a place in another file.
        if attribute(link, R, "id").is_some() {
            continue;
        }
        let Some(text) = attribute(link, "", "location") else {
            continue;
        };
        match shift(text, None, change) {
            Ok(moved) if moved != text => found.push((vec![place, index], moved)),
            // A text the formula reader does not read names no cells.
            Ok(_) | Err(Refusal::Unread(_)) => {}
            Err(refusal @ Refusal::SeveralSheets(_)) => {
                let cells = attribute(link, "", "ref").unwrap_or_default();
                return Err(refused(
                    format!("the hyperlink at {cells} of {}", sheet.name),
                    &refusal,
                ));
            }
        }
    }
    Ok(found)
}

/// Move the merged ranges of the sheet `root`; one left with no cell or with one goes.
fn merged_ranges(root: &mut Element, change: &Change<'_>) {
    let is_one = |merged: &Element| {
        attribute(merged, "", "ref")
            .and_then(area)
            .is_some_and(|cells| {
                cells.first_column == cells.last_column && cells.first_row == cells.last_row
            })
    };
    retain_children(root, "mergeCells", |merged| {
        let was_one = is_one(merged);
        keep_range(merged, change) && (was_one || !is_one(merged))
    });
}

/// Move the cell the attribute `local` of `element` names.
fn move_cell(element: &mut Element, local: &str, change: &Change<'_>) {
    if let Some(from) = attribute(element, "", local).and_then(cell) {
        let to = left_cell(from, change);
        if to != from {
            set_attribute(element, "", "", local, &area_text(one((to.row, to.column))));
        }
    }
}

/// Move the active cell and the ranges of `selection`.
fn move_selection(selection: &mut Element, change: &Change<'_>) {
    move_cell(selection, "activeCell", change);
    let Some(stated) = attribute(selection, "", "sqref").and_then(|text| {
        text.split_whitespace()
            .map(|part| Some((part, area(part)?)))
            .collect::<Option<Vec<(&str, Area)>>>()
    }) else {
        return;
    };
    let Some((_, first)) = stated.first() else {
        return;
    };
    let mut moved: Vec<(&str, Area)> = stated
        .iter()
        .filter_map(|(text, cells)| Some((*text, moved_area(change, *cells)?)))
        .collect();
    if moved.is_empty() {
        let corner = CellReference::new(first.first_column, first.first_row);
        let to = left_cell(corner, change);
        moved.push(("", one((to.row, to.column))));
    }
    if moved == stated {
        return;
    }
    let written: Vec<String> = moved
        .iter()
        .map(|(text, cells)| range_text(*cells, text))
        .collect();
    let left: Vec<Area> = moved.iter().map(|(_, cells)| *cells).collect();
    let dropped = moved.len() != stated.len();
    set_attribute(selection, "", "", "sqref", &written.join(" "));
    if dropped {
        // `activeCellId` counts the ranges up to the one that holds the active cell.
        let active = attribute(selection, "", "activeCell").and_then(cell);
        let index = active.and_then(|held| {
            left.iter()
                .position(|cells| contains(*cells, (held.row, held.column)))
        });
        drop_attributes(selection, &["activeCellId"]);
        if let Some(found) = index.filter(|found| *found > 0) {
            set_attribute(selection, "", "", "activeCellId", &found.to_string());
        }
    }
}

/// Move the cells `view` names.
pub fn move_view(view: &mut Element, change: &Change<'_>) {
    move_cell(view, "topLeftCell", change);
    for node in &mut view.children {
        if let Node::Element(held) = node {
            if is_named(held, S, "pane") {
                move_cell(held, "topLeftCell", change);
            } else if is_named(held, S, "selection") {
                move_selection(held, change);
            } else {
                // No other child of a view names a cell a change moves.
            }
        }
    }
}

/// Keep each element under the child `local` of `root` that `keep` says, with the `count` it
/// states; the child goes with its last element.
pub fn retain_children<K>(root: &mut Element, local: &str, mut keep: K)
where
    K: FnMut(&mut Element) -> bool,
{
    let Some(place) = child_place(root, local) else {
        return;
    };
    let Some(list) = at_mut(root, &[place]) else {
        return;
    };
    list.children.retain_mut(|node| {
        if let Node::Element(element) = node {
            keep(element)
        } else {
            true
        }
    });
    let count = list.child_elements().count();
    if count == 0 {
        root.children.remove(place);
    } else if attribute(list, "", "count").is_some() {
        set_attribute(list, "", "", "count", &count.to_string());
    } else {
        // The list states no `count`.
    }
}
