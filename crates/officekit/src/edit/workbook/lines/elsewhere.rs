//! What names cells outside the sheets and their own parts: the cells that query parameters read and
//! the places that drawings link to, which move, and the cells the volatile dependencies part
//! lists, which refuse a change that would move them.

#[cfg(test)]
mod tests;

use officekit_xml::packaging::part_name::PartName;

use super::{Sheets, parts_of_type, refused};
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::tree::{Loc, S, at_mut, attribute, is_named, locations, set_attribute};
use crate::edit::workbook::cells::{blocked, one};
use crate::edit::workbook::sheet_children;
use crate::parts::{chart_drawing, connections, drawings, volatile_dependencies};
use crate::xlsx::Xlsx;
use crate::xlsx::formula::same_name;
use crate::xlsx::formula::shift::{Change, Refusal, shift};
use crate::xlsx::reference::cell;

/// Move the cells of the workbook's query parameters, and the places its drawings and the
/// shapes of its charts link to.
///
/// # Errors
///
/// [`EditError::Blocked`] for a reference to a range over the changed sheet and others.
pub fn change(session: &mut Session<Xlsx>, change: &Change<'_>) -> Result<(), EditError> {
    for part in parts_of_type(session, connections::CONTENT_TYPE)? {
        parameters(session, &part, change)?;
    }
    for content_type in [drawings::CONTENT_TYPE, chart_drawing::CONTENT_TYPE] {
        for drawing in parts_of_type(session, content_type)? {
            links(session, &drawing, change)?;
        }
    }
    Ok(())
}

/// Refuse a change that moves or deletes a cell the volatile dependencies part lists.
///
/// # Errors
///
/// [`EditError::Blocked`], naming the cell.
pub fn check(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    change: &Change<'_>,
) -> Result<(), EditError> {
    let parts = parts_of_type(session, volatile_dependencies::CONTENT_TYPE)?;
    if parts.is_empty() {
        return Ok(());
    }
    let main = session.file().workbook_part().clone();
    let Some(id) = sheet_children(&session.read(&main)?.root, "sheets")
        .find(|sheet| {
            attribute(sheet, "", "name").is_some_and(|name| same_name(name, &book.changed.name))
        })
        .and_then(|sheet| number(attribute(sheet, "", "sheetId")?))
    else {
        return Ok(());
    };
    for part in parts {
        let moved = locations(&session.read(&part)?.root)
            .into_iter()
            .filter(|(_, element)| {
                is_named(element, S, "tr")
                    && attribute(element, "", "s").and_then(number) == Some(id)
            })
            .filter_map(|(_, element)| cell(attribute(element, "", "r")?))
            .find(|at| change.place(*at) != Some(*at));
        if let Some(at) = moved {
            return Err(blocked(
                &book.changed,
                one((at.row, at.column)),
                "is listed in the volatile dependencies part, which officekit does not move yet",
            ));
        }
    }
    Ok(())
}

/// Move the places of the workbook that the relationships of `drawing` name after a `#`, whatever
/// their `TargetMode`.
fn links(
    session: &mut Session<Xlsx>,
    drawing: &PartName,
    change: &Change<'_>,
) -> Result<(), EditError> {
    let part = PartName::new(&drawing.relationships_part())?;
    if !session.file().package().contains(&part) {
        return Ok(());
    }
    let mut moved: Vec<(Loc, String)> = Vec::new();
    for (loc, relationship) in locations(&session.read(&part)?.root) {
        if let Some(text) =
            attribute(relationship, "", "Target").and_then(|target| target.strip_prefix('#'))
            && let Some(written) = moved_place(text, change, || {
                let id = attribute(relationship, "", "Id").unwrap_or_default();
                format!("the link {id} of {drawing}")
            })?
        {
            moved.push((loc, format!("#{written}")));
        }
    }
    if moved.is_empty() {
        return Ok(());
    }
    write(session, &part, "Target", moved)?;
    session.settle(&part)
}

/// The reference `text` after `change`, `None` when it stays, as a text that cannot be read does;
/// `shown` is what a refusal calls its place.
fn moved_place<N>(text: &str, change: &Change<'_>, shown: N) -> Result<Option<String>, EditError>
where
    N: FnOnce() -> String,
{
    match shift(text, None, change) {
        Ok(moved) => Ok((moved != text).then_some(moved)),
        Err(Refusal::Unread(_)) => Ok(None),
        Err(refusal @ Refusal::SeveralSheets(_)) => Err(refused(shown(), &refusal)),
    }
}

fn number(text: &str) -> Option<u32> {
    text.trim().parse().ok()
}

/// Move the cells that the query parameters of the connections `part` read.
fn parameters(
    session: &mut Session<Xlsx>,
    part: &PartName,
    change: &Change<'_>,
) -> Result<(), EditError> {
    let mut moved: Vec<(Loc, String)> = Vec::new();
    let mut connection = None;
    for (loc, element) in locations(&session.read(part)?.root) {
        if is_named(element, S, "connection") {
            connection = attribute(element, "", "name");
        } else if is_named(element, S, "parameter")
            && let Some(text) = attribute(element, "", "cell")
            && let Some(written) = moved_place(text, change, || {
                connection.map_or_else(|| part.to_string(), str::to_owned)
            })?
        {
            moved.push((loc, written));
        } else {
            // Nothing else of a connection names a cell.
        }
    }
    if moved.is_empty() {
        return Ok(());
    }
    write(session, part, "cell", moved)
}

/// Give the attribute `name` of each element of `part` at a place of `values` its new value.
fn write(
    session: &mut Session<Xlsx>,
    part: &PartName,
    name: &str,
    values: Vec<(Loc, String)>,
) -> Result<(), EditError> {
    let root = &mut session.tree(part)?.root;
    for (loc, value) in values {
        if let Some(element) = at_mut(root, &loc) {
            set_attribute(element, "", "", name, &value);
        }
    }
    Ok(())
}
