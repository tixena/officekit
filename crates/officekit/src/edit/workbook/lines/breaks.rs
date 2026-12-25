//! The page breaks an insert or a delete moves, those of the changed sheet and of its custom views.

#[cfg(test)]
mod tests;

use officekit_xml::element::{Element, Node};
use officekit_xml::values::parse::boolean;

use super::Sheets;
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::tree::{S, attribute, is_named, set_attribute};
use crate::edit::workbook::children_mut;
use crate::xlsx::Xlsx;
use crate::xlsx::formula::shift::{Axis, Change, Edit};

/// Move the page breaks between the lines of the changed axis.
///
/// # Errors
///
/// The errors of reading the sheet.
pub fn change(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    change: &Change<'_>,
) -> Result<(), EditError> {
    let root = &mut session.tree(&book.changed.part)?.root;
    move_breaks(root, change);
    for views in children_mut(root, "customSheetViews") {
        for view in children_mut(views, "customSheetView") {
            move_breaks(view, change);
        }
    }
    Ok(())
}

fn is_manual(node: &Node) -> bool {
    matches!(node, Node::Element(element)
        if attribute(element, "", "man").and_then(boolean) == Some(true))
}

/// The line the break `node` lies after; `None` for any other node.
fn line_of(node: &Node) -> Option<u32> {
    let Node::Element(element) = node else {
        return None;
    };
    if !is_named(element, S, "brk") {
        return None;
    }
    attribute(element, "", "id").map_or(Some(0), |id| id.trim().parse().ok())
}

/// Move the breaks `holder`, a sheet or a custom view, lists for the changed axis. Of two left on
/// one line the first stays, or the manual one.
fn move_breaks(holder: &mut Element, change: &Change<'_>) {
    let local = match change.axis {
        Axis::Columns => "colBreaks",
        Axis::Rows => "rowBreaks",
    };
    for list in children_mut(holder, local) {
        let before = list.children.len();
        let mut kept: Vec<Node> = Vec::with_capacity(before);
        for mut node in list.children.drain(..) {
            if let Some(line) = line_of(&node) {
                let Some(moved) = moved_break(line, change) else {
                    continue;
                };
                if moved != line
                    && let Node::Element(element) = &mut node
                {
                    set_attribute(element, "", "", "id", &moved.to_string());
                }
                if let Some(other) = kept.iter_mut().find(|held| line_of(held) == Some(moved)) {
                    if is_manual(&node) && !is_manual(other) {
                        *other = node;
                    }
                    continue;
                }
            }
            kept.push(node);
        }
        list.children = kept;
        if list.children.len() < before {
            let breaks = || list.children.iter().filter(|node| line_of(node).is_some());
            let counts = [
                ("count", breaks().count()),
                (
                    "manualBreakCount",
                    breaks().filter(|node| is_manual(node)).count(),
                ),
            ];
            for (name, count) in counts {
                if attribute(list, "", name).is_some() {
                    set_attribute(list, "", "", name, &count.to_string());
                }
            }
        }
    }
}

/// The line a break after `line` lies after once `change` is made; `None` when it lies before the
/// first line.
fn moved_break(line: u32, change: &Change<'_>) -> Option<u32> {
    if let Edit::Delete { at, count } = change.edit
        && (at..at.saturating_add(count)).contains(&line)
    {
        return (at > 1).then(|| at - 1);
    }
    change.lines(line, line).map(|(moved, _)| moved)
}
