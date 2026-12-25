//! The rows, the cells and the columns of the changed sheet, moved and deleted, and its dimension.

use officekit_xml::element::{Element, Node};

use super::ranges::retain_children;
use super::{Sheets, last_line, moved_area, range_text};
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::tree::{S, attribute, is_named, mark, set_attribute};
use crate::edit::workbook::cells::{drop_attributes, number_explicitly, one};
use crate::edit::workbook::children_mut;
use crate::edit::workbook::reference::area_text;
use crate::edit::workbook::strings::count_cells;
use crate::xlsx::Xlsx;
use crate::xlsx::formula::shift::{Axis, Change, Edit};
use crate::xlsx::reference::{area, cell};

/// Move the rows, the cells and the columns of the changed sheet, and mark its `sheetData`.
///
/// # Errors
///
/// The errors of reading the sheet and the shared strings.
pub fn change(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    change: &Change<'_>,
) -> Result<(), EditError> {
    let root = &mut session.tree(&book.changed.part)?.root;
    number_explicitly(root);
    let mut strings = 0_usize;
    if let Some(data) = children_mut(root, "sheetData").next() {
        data.children.retain_mut(|node| {
            let Node::Element(row) = node else {
                return true;
            };
            !is_named(row, S, "row") || keep_row(row, change, &mut strings)
        });
        mark(data);
    }
    if change.axis == Axis::Columns {
        columns(root, change);
    }
    dimension(root, change);
    count_cells(session, 0, strings)
}

/// Move and split the ranges of `cols`, which goes with its last one.
fn columns(root: &mut Element, change: &Change<'_>) {
    if let Some(ranges) = children_mut(root, "cols").next() {
        let mut moved = Vec::with_capacity(ranges.children.len());
        for node in ranges.children.drain(..) {
            let lines = if let Node::Element(range) = &node {
                line(range, "min").zip(line(range, "max"))
            } else {
                None
            };
            let (Node::Element(range), Some((first, last))) = (&node, lines) else {
                moved.push(node);
                continue;
            };
            for (min, max) in column_ranges(first, last, change) {
                let mut piece = range.clone();
                set_attribute(&mut piece, "", "", "min", &min.to_string());
                set_attribute(&mut piece, "", "", "max", &max.to_string());
                moved.push(Node::Element(piece));
            }
        }
        ranges.children = moved;
    }
    retain_children(root, "cols", |_| true);
}

/// The columns `first` to `last` after `change`; inserted ones belong to no range.
fn column_ranges(first: u32, last: u32, change: &Change<'_>) -> Vec<(u32, u32)> {
    let Edit::Insert { at, count } = change.edit else {
        return change.lines(first, last).into_iter().collect();
    };
    let before = (first, last.min(at - 1));
    let after = (
        first.max(at).saturating_add(count),
        last.saturating_add(count).min(last_line(change.axis)),
    );
    [before, after]
        .into_iter()
        .filter(|(start, stop)| start <= stop)
        .collect()
}

/// Move the sheet's `dimension`; it is `A1` when its every cell is deleted.
fn dimension(root: &mut Element, change: &Change<'_>) {
    if let Some(held) = children_mut(root, "dimension").next()
        && let Some(text) = attribute(held, "", "ref")
        && let Some(stated) = area(text)
    {
        let moved = moved_area(change, stated).unwrap_or_else(|| one((1, 1)));
        if moved != stated {
            let written = range_text(moved, text);
            set_attribute(held, "", "", "ref", &written);
        }
    }
}

/// Move `row` or its cells; whether it is left. `strings` counts the deleted cells that name a
/// shared string.
fn keep_row(row: &mut Element, change: &Change<'_>, strings: &mut usize) -> bool {
    match change.axis {
        Axis::Columns => drop_attributes(row, &["spans"]),
        Axis::Rows => {
            if let Some(number) = line(row, "r") {
                let Some((moved, _)) = change.lines(number, number) else {
                    *strings += row
                        .child_elements()
                        .filter(|held| names_string(held))
                        .count();
                    return false;
                };
                if moved != number {
                    set_attribute(row, "", "", "r", &moved.to_string());
                }
            }
        }
    }
    row.children.retain_mut(|node| {
        let Node::Element(held) = node else {
            return true;
        };
        if !is_named(held, S, "c") {
            return true;
        }
        let Some(from) = attribute(held, "", "r").and_then(cell) else {
            return true;
        };
        let Some(to) = change.place(from) else {
            *strings += usize::from(names_string(held));
            return false;
        };
        if to != from {
            set_attribute(held, "", "", "r", &area_text(one((to.row, to.column))));
        }
        true
    });
    true
}

/// The line the attribute `local` of `element` numbers.
fn line(element: &Element, local: &str) -> Option<u32> {
    attribute(element, "", local)?.trim().parse().ok()
}

fn names_string(held: &Element) -> bool {
    is_named(held, S, "c") && attribute(held, "", "t") == Some("s")
}
