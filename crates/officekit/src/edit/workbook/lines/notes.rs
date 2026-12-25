//! The notes and the threaded comments of the changed sheet, moved with their cells or removed with
//! them, and the VML shapes of the notes.

#[cfg(test)]
mod tests;

use alloc::collections::{BTreeMap, BTreeSet};

use officekit_xml::element::{Element, Node};
use officekit_xml::packaging::part_name::PartName;

use super::drawn::{
    XVML, box_lines, is_note, legacy_drawing, remove_copies, remove_named, shape_ids, with_numbers,
};
use super::ranges::keep_range;
use super::references::retain;
use super::{Sheets, last_line, span};
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::text::child_text;
use crate::edit::tree::{S, attribute, is_named, locations, set_attribute};
use crate::edit::workbook::cells::{blocked, one};
use crate::edit::workbook::{children_mut, related_parts, sheet_children};
use crate::parts::{spreadsheet_comments, worksheet_threaded_comments};
use crate::xlsx::Xlsx;
use crate::xlsx::formula::shift::{Axis, Change, Edit};
use crate::xlsx::reference::{Area, CellReference, area};

const TC: &str = "http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments";
const V: &str = "urn:schemas-microsoft-com:vml";

/// The VML elements that are shapes.
const SHAPES: [&str; 10] = [
    "arc",
    "curve",
    "group",
    "image",
    "line",
    "oval",
    "polyline",
    "rect",
    "roundrect",
    "shape",
];

/// Refuse an insert that pushes the cell of a comment of the changed sheet off it.
///
/// # Errors
///
/// [`EditError::Blocked`], naming the cell.
pub fn check(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    change: &Change<'_>,
) -> Result<(), EditError> {
    let Edit::Insert { at, count } = change.edit else {
        return Ok(());
    };
    let sheet = &book.changed;
    let mut held: Vec<Area> = Vec::new();
    for part in related_parts(
        session,
        &sheet.part,
        &spreadsheet_comments::RELATIONSHIP_TYPE,
    ) {
        let root = &session.read(&part)?.root;
        held.extend(
            sheet_children(root, "commentList")
                .filter_map(|comment| area(attribute(comment, "", "ref")?)),
        );
    }
    let threads = &worksheet_threaded_comments::RELATIONSHIP_TYPE;
    for part in related_parts(session, &sheet.part, threads) {
        let root = &session.read(&part)?.root;
        let cells = thread_cells(root);
        held.extend(
            root.child_elements()
                .filter(|element| is_thread_comment(element))
                .filter_map(|comment| area(cell_of(comment, &cells)?)),
        );
    }
    if let Some((_, part)) = legacy_drawing(session, &sheet.part)? {
        let shapes = locations(&session.read(&part)?.root);
        held.extend(
            shapes
                .into_iter()
                .filter(|(_, element)| is_note(element))
                .filter_map(|(_, data)| note_cell(data))
                .map(|cell| one((cell.row, cell.column))),
        );
    }
    held.into_iter()
        .find(|cells| {
            let (first, _) = span(change.axis, *cells);
            first >= at && first.saturating_add(count) > last_line(change.axis)
        })
        .map_or(Ok(()), |cells| {
            Err(blocked(
                sheet,
                cells,
                "holds a comment that would be pushed past the sheet's last row or column",
            ))
        })
}

/// Move the comments of the changed sheet and the shapes of its notes. A part left with none by the
/// change goes, and the sheet's `legacyDrawing` with its VML part. Of the shape ids `before`, which
/// the comments had, the hidden copy of each one no comment has any more goes.
///
/// # Errors
///
/// The errors of reading the parts.
pub fn change(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    change: &Change<'_>,
    before: &BTreeSet<u32>,
) -> Result<(), EditError> {
    let sheet = &book.changed.part;
    for part in related_parts(session, sheet, &spreadsheet_comments::RELATIONSHIP_TYPE) {
        if !edited(session, &part, |root| move_comments(root, change))? {
            session.remove_part(&part)?;
        }
    }
    let threads = &worksheet_threaded_comments::RELATIONSHIP_TYPE;
    for part in related_parts(session, sheet, threads) {
        if !edited(session, &part, |root| move_threads(root, change))? {
            session.remove_part(&part)?;
        }
    }
    if let Some((loc, part)) = legacy_drawing(session, sheet)?
        && !edited(session, &part, |root| {
            !move_shapes(root, change) || holds_shape(root)
        })?
    {
        remove_named(&mut session.tree(sheet)?.root, &loc);
        session.remove_part(&part)?;
    }
    let left = shape_ids(session, sheet)?;
    remove_copies(session, sheet, &(before - &left))
}

/// The cell the threaded comment `comment` stands on: that of the comment it answers, whose cells
/// `cells` gives, or its own.
fn cell_of<'tree>(
    comment: &'tree Element,
    cells: &'tree BTreeMap<String, String>,
) -> Option<&'tree str> {
    attribute(comment, "", "parentId")
        .and_then(|id| cells.get(id))
        .map(String::as_str)
        .or_else(|| attribute(comment, "", "ref"))
}

/// The child `local` of `data` in its namespace, to change.
fn data_child<'tree>(data: &'tree mut Element, local: &str) -> Option<&'tree mut Element> {
    data.children.iter_mut().find_map(|node| {
        if let Node::Element(child) = node
            && is_named(child, XVML, local)
        {
            Some(child)
        } else {
            None
        }
    })
}

/// Make `edit` in `part`, which is stored only when its tree changes; what `edit` gives, whether
/// the part is to stay.
fn edited<E>(session: &mut Session<Xlsx>, part: &PartName, edit: E) -> Result<bool, EditError>
where
    E: FnOnce(&mut Element) -> bool,
{
    let before = &session.read(part)?.root;
    let mut after = before.clone();
    let is_kept = edit(&mut after);
    if is_kept && after != *before {
        session.tree(part)?.root = after;
    }
    Ok(is_kept)
}

fn holds_shape(root: &Element) -> bool {
    locations(root)
        .iter()
        .any(|(_, element)| SHAPES.iter().any(|local| is_named(element, V, local)))
}

fn is_thread_comment(element: &Element) -> bool {
    is_named(element, TC, "threadedComment")
}

/// Move the comments of the part `root`; whether it is to stay.
fn move_comments(root: &mut Element, change: &Change<'_>) -> bool {
    children_mut(root, "commentList").all(|list| {
        let removed = retain(list, |comment| {
            !is_named(comment, S, "comment") || keep_range(comment, change)
        });
        removed.is_empty()
            || list
                .child_elements()
                .any(|left| is_named(left, S, "comment"))
    })
}

/// Move the cell and the box of the note whose `x:ClientData` is `data`, the box by as much as the
/// cell and never past an edge of the sheet; whether the cell is left.
fn move_note(data: &mut Element, change: &Change<'_>) -> bool {
    let Some(from) = note_cell(data) else {
        return true;
    };
    let Some(to) = change.place(from) else {
        return false;
    };
    if to == from {
        return true;
    }
    let (local, old, new) = match change.axis {
        Axis::Columns => ("Column", from.column, to.column),
        Axis::Rows => ("Row", from.row, to.row),
    };
    if let Some(held) = data_child(data, local) {
        held.children = vec![Node::Text((new - 1).to_string())];
    }
    if let Some(anchor) = data_child(data, "Anchor") {
        let text = child_text(anchor);
        if let Some([(first, start), (last, stop)]) = box_lines(&text, change.axis) {
            let edge = i64::from(last_line(change.axis) - 1);
            let distance = (i64::from(new) - i64::from(old))
                .min(edge - i64::from(start.max(stop)))
                .max(-i64::from(start.min(stop)));
            let moved = |number: u32| u32::try_from(i64::from(number) + distance).unwrap_or(number);
            let written = with_numbers(&text, &[(first, moved(start)), (last, moved(stop))]);
            anchor.children = vec![Node::Text(written)];
        }
    }
    true
}

/// Move the shapes of the notes under `element`; whether one was removed.
fn move_shapes(element: &mut Element, change: &Change<'_>) -> bool {
    let mut is_any_removed = false;
    element.children.retain_mut(|node| {
        let Node::Element(child) = node else {
            return true;
        };
        let note = child
            .children
            .iter()
            .position(|held| matches!(held, Node::Element(data) if is_note(data)));
        let is_kept = if let Some(place) = note
            && let Some(Node::Element(data)) = child.children.get_mut(place)
        {
            move_note(data, change)
        } else {
            is_any_removed |= move_shapes(child, change);
            true
        };
        is_any_removed |= !is_kept;
        is_kept
    });
    is_any_removed
}

/// Move the threaded comments of the part `root`, a reply with the comment it answers; whether the
/// part is to stay.
fn move_threads(root: &mut Element, change: &Change<'_>) -> bool {
    let cells = thread_cells(root);
    let removed = retain(root, |comment| {
        if !is_thread_comment(comment) {
            return true;
        }
        if let Some(text) = cell_of(comment, &cells).map(str::to_owned) {
            set_attribute(comment, "", "", "ref", &text);
        }
        keep_range(comment, change)
    });
    removed.is_empty() || root.child_elements().any(is_thread_comment)
}

/// The cell of the note whose `x:ClientData` is `data`; `None` when it names none.
pub fn note_cell(data: &Element) -> Option<CellReference> {
    let line = |local: &str| {
        let held = data
            .child_elements()
            .find(|child| is_named(child, XVML, local))?;
        child_text(held).trim().parse::<u32>().ok()
    };
    let (row, column) = (line("Row")?, line("Column")?);
    Some(CellReference::new(
        column.saturating_add(1),
        row.saturating_add(1),
    ))
}

/// The cell of each threaded comment of the part `root`, by its id.
fn thread_cells(root: &Element) -> BTreeMap<String, String> {
    root.child_elements()
        .filter(|element| is_thread_comment(element))
        .filter_map(|element| {
            let id = attribute(element, "", "id")?;
            Some((id.to_owned(), attribute(element, "", "ref")?.to_owned()))
        })
        .collect()
}
