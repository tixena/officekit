//! What is drawn over the cells: the anchors of drawings, embedded objects, controls, comments and
//! VML shapes an insert or a delete moves, and the formulas that shapes and controls hold on every
//! sheet.

#[cfg(test)]
mod tests;

use alloc::collections::BTreeSet;
use core::iter;

use officekit_xml::element::{Element, Node};
use officekit_xml::packaging::part_name::PartName;

use super::boxes::Boxes;
use super::formats::{X14, outside_cells};
use super::{Sheets, last_line, shifted};
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::text::child_text;
use crate::edit::tree::{Loc, MC, R, S, at, at_mut, attribute, is_named, locations, set_attribute};
use crate::edit::workbook::cells::{blocked, one};
use crate::edit::workbook::reference::Sheet;
use crate::edit::workbook::{number, related_parts, sheet_children};
use crate::parts::{
    chart, chart_drawing, control_properties, drawings, extended_chart, spreadsheet_comments,
    vml_drawing,
};
use crate::xlsx::Xlsx;
use crate::xlsx::formula::shift::{Axis, Change, Edit};

const A14: &str = "http://schemas.microsoft.com/office/drawing/2010/main";
pub const XDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
pub const XVML: &str = "urn:schemas-microsoft-com:office:excel";

/// The attributes that hold a formula, but `textlink`, which several elements have.
pub const ATTRIBUTES: [(&str, &str, &str); 9] = [
    (A14, "cameraTool", "cellRange"),
    (S, "controlPr", "linkedCell"),
    (S, "controlPr", "listFillRange"),
    (S, "controlPr", "macro"),
    (S, "objectPr", "macro"),
    (X14, "formControlPr", "fmlaGroup"),
    (X14, "formControlPr", "fmlaLink"),
    (X14, "formControlPr", "fmlaRange"),
    (X14, "formControlPr", "fmlaTxbx"),
];

/// The elements of a VML shape whose text is a formula.
pub const TEXTS: [&str; 6] = [
    "FmlaGroup",
    "FmlaLink",
    "FmlaMacro",
    "FmlaPict",
    "FmlaRange",
    "FmlaTxbx",
];

/// An end of an anchor on the changed axis: its zero-based line, and where the line and the offset
/// in it are written.
struct End {
    line: u32,
    line_loc: Loc,
    offset: Option<Loc>,
}

impl End {
    /// The end `local` of `anchor`, which is at `loc`.
    fn of(anchor: &Element, loc: &[usize], local: &str, axis: Axis) -> Option<Self> {
        let (line, offset) = match axis {
            Axis::Columns => ("col", "colOff"),
            Axis::Rows => ("row", "rowOff"),
        };
        let (place, end) = part_of(anchor, local)?;
        let (line_place, held) = part_of(end, line)?;
        let under = |index: usize| [loc, &[place, index]].concat();
        Some(Self {
            line: child_text(held).trim().parse().ok()?,
            line_loc: under(line_place),
            offset: part_of(end, offset).map(|(index, _)| under(index)),
        })
    }

    /// What writes the end at `line`, its offset 0 unless it stays.
    fn writes(self, (line, is_offset_kept): (u32, bool)) -> Vec<(Loc, Write)> {
        let text = |number: u32| Write::Text(number.to_string());
        let moved = (line != self.line).then(|| (self.line_loc, text(line)));
        let offset = self.offset.filter(|_| !is_offset_kept);
        moved
            .into_iter()
            .chain(offset.map(|loc| (loc, text(0))))
            .collect()
    }
}

/// How the ends of an anchor move.
#[derive(Clone, Copy)]
pub enum Moves {
    /// Each with its line, never past the sheet's last one.
    Cut,
    /// Each with its line; one pushed off the sheet refuses the change.
    Ends,
    /// The second by as much as the first; one pushed off the sheet refuses the change.
    OneCell,
    /// To these zero-based lines, with their offsets.
    To([u32; 2]),
}

/// What an element is to hold.
enum Write {
    /// The value of the attribute of a name.
    Attribute(&'static str, String),
    Text(String),
}

/// Move the anchors of the changed sheet, and the formulas of the shapes and the controls of every
/// sheet. The comments and the VML shapes of their notes have moved: the other copies of a note's
/// box take its lines. `shape_ids` are the shape ids the changed sheet's comments had.
///
/// # Errors
///
/// [`EditError::Blocked`], naming the part, for a formula that cannot be moved, and naming the cell,
/// for an anchor that is not a comment's with an end an insert would push off the sheet.
pub fn change(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    change: &Change<'_>,
    shape_ids: &BTreeSet<u32>,
) -> Result<(), EditError> {
    let legacy = legacy_drawing(session, &book.changed.part)?.map(|(_, part)| part.folded());
    let boxes = Boxes::of(session, &book.changed.part, change.axis, shape_ids)?;
    let mut seen = BTreeSet::new();
    for sheet in iter::once(&book.changed).chain(&book.others) {
        let is_changed = sheet.part == book.changed.part;
        let elements = outside_cells(&session.read(&sheet.part)?.root);
        let anchored = is_changed.then_some(&boxes);
        let written = writes(elements, &sheet.part, sheet, anchored, change)?;
        apply(session, &sheet.part, written)?;
        let mut parts = drawn_parts(session, &sheet.part);
        if is_changed {
            let kind = &spreadsheet_comments::RELATIONSHIP_TYPE;
            let comments = related_parts(session, &sheet.part, kind);
            parts.extend(comments.into_iter().map(|part| (part, false)));
        }
        for (part, is_vml) in parts {
            if !seen.insert(part.folded()) {
                continue;
            }
            let is_anchored = is_changed && (!is_vml || legacy == Some(part.folded()));
            // A VML part with nothing to move is not parsed, so one that is not well-formed
            // refuses nothing.
            if is_vml && !is_anchored && !holds_formula(session, &part)? {
                continue;
            }
            let held = locations(&session.read(&part)?.root).into_iter();
            let copied = is_anchored.then_some(&boxes);
            let moved = writes(held, &part, sheet, copied, change)?;
            apply(session, &part, moved)?;
        }
    }
    Ok(())
}

/// What moves `anchor`, which is at `loc`, as `moves` says.
fn anchor_writes(
    anchor: &Element,
    loc: &[usize],
    moves: Moves,
    sheet: &Sheet,
    change: &Change<'_>,
) -> Result<Vec<(Loc, Write)>, EditError> {
    let Some(from) = End::of(anchor, loc, "from", change.axis) else {
        return Ok(Vec::new());
    };
    let edge = last_line(change.axis) - 1;
    let placed = |line: u32| {
        moved_end(line, change).or_else(|| matches!(moves, Moves::Cut).then_some((edge, true)))
    };
    let refusal = || {
        let [column, row] = [Axis::Columns, Axis::Rows]
            .map(|axis| End::of(anchor, loc, "from", axis).map_or(0, |end| end.line));
        pushed_off(sheet, column, row)
    };
    let old = from.line;
    let start = match moves {
        Moves::To([first, _]) => Some((first, true)),
        Moves::Cut | Moves::Ends | Moves::OneCell => placed(old),
    }
    .ok_or_else(refusal)?;
    let mut found = from.writes(start);
    if let Some(to) = End::of(anchor, loc, "to", change.axis) {
        let stop = match moves {
            Moves::To([_, last]) => Some((last, true)),
            Moves::OneCell => {
                let line = to.line.saturating_add(start.0).saturating_sub(old);
                let is_pushed = line > edge && line > to.line;
                (!is_pushed).then_some((line.min(edge), true))
            }
            Moves::Cut | Moves::Ends => placed(to.line),
        }
        .ok_or_else(refusal)?;
        found.extend(to.writes(stop));
    }
    Ok(found)
}

/// Make `written` in `part`, which is left alone when there is nothing to write.
fn apply(
    session: &mut Session<Xlsx>,
    part: &PartName,
    written: Vec<(Loc, Write)>,
) -> Result<(), EditError> {
    if !written.is_empty() {
        let root = &mut session.tree(part)?.root;
        for (loc, write) in written {
            if let Some(element) = at_mut(root, &loc) {
                match write {
                    Write::Attribute(name, value) => set_attribute(element, "", "", name, &value),
                    Write::Text(text) => element.children = vec![Node::Text(text)],
                }
            }
        }
    }
    Ok(())
}

/// The two numbers of the `x:Anchor` `text` that are lines of `axis`, each with its place among the
/// eight; `None` for any other text.
pub fn box_lines(text: &str, axis: Axis) -> Option<[(usize, u32); 2]> {
    let numbers: Vec<&str> = text.split(',').map(str::trim).collect();
    if numbers.len() != 8 {
        return None;
    }
    let (first, last) = match axis {
        Axis::Columns => (0, 4),
        Axis::Rows => (2, 6),
    };
    Some([
        (first, numbers[first].parse().ok()?),
        (last, numbers[last].parse().ok()?),
    ])
}

/// The ids of the shapes of the drawing's anchor `anchor`.
fn ids_of(anchor: &Element) -> impl Iterator<Item = u32> {
    anchor
        .child_elements()
        .flat_map(Element::child_elements)
        .flat_map(Element::child_elements)
        .filter(|held| is_named(held, XDR, "cNvPr"))
        .filter_map(|held| number(attribute(held, "", "id")?))
}

/// Whether `node`, a child of a drawing's root, is the block of a comment's hidden copy: an
/// `mc:AlternateContent` whose fallback anchors a shape with one of `shape_ids`.
pub fn is_copy_block(node: &Node, shape_ids: &BTreeSet<u32>) -> bool {
    let Node::Element(block) = node else {
        return false;
    };
    is_named(block, MC, "AlternateContent")
        && block
            .child_elements()
            .filter(|branch| is_named(branch, MC, "Fallback"))
            .flat_map(Element::child_elements)
            .any(|anchor| {
                is_cell_anchor(anchor) && ids_of(anchor).any(|id| shape_ids.contains(&id))
            })
}

fn is_cell_anchor(element: &Element) -> bool {
    is_named(element, XDR, "twoCellAnchor") || is_named(element, XDR, "oneCellAnchor")
}

/// The parts of what is drawn over the sheet `sheet`, those of its charts' own shapes among them,
/// each with whether it is a VML part.
fn drawn_parts(session: &Session<Xlsx>, sheet: &PartName) -> Vec<(PartName, bool)> {
    let of = |source: &PartName, kind| related_parts(session, source, kind);
    let mut found = of(sheet, &control_properties::RELATIONSHIP_TYPE);
    for drawing in of(sheet, &drawings::RELATIONSHIP_TYPE) {
        for kind in [
            &chart::RELATIONSHIP_TYPE,
            &extended_chart::RELATIONSHIP_TYPE,
        ] {
            for held in of(&drawing, kind) {
                found.extend(of(&held, &chart_drawing::RELATIONSHIP_TYPE));
            }
        }
        found.push(drawing);
    }
    let vml = of(sheet, &vml_drawing::RELATIONSHIP_TYPE);
    found
        .into_iter()
        .map(|part| (part, false))
        .chain(vml.into_iter().map(|part| (part, true)))
        .collect()
}

/// The shape id `comment` names; `None` for 0, which names no shape.
pub fn shape_id(comment: &Element) -> Option<u32> {
    number(attribute(comment, "", "shapeId")?).filter(|id| *id != 0)
}

/// The shape ids the comments of the sheet `sheet` name.
pub fn shape_ids(
    session: &mut Session<Xlsx>,
    sheet: &PartName,
) -> Result<BTreeSet<u32>, EditError> {
    let mut found = BTreeSet::new();
    for part in related_parts(session, sheet, &spreadsheet_comments::RELATIONSHIP_TYPE) {
        found
            .extend(sheet_children(&session.read(&part)?.root, "commentList").filter_map(shape_id));
    }
    Ok(found)
}

/// Delete the hidden copies the drawings of the sheet `sheet` hold of the comments' boxes with
/// `shape_ids`, and each drawing this leaves with nothing in it.
pub fn remove_copies(
    session: &mut Session<Xlsx>,
    sheet: &PartName,
    shape_ids: &BTreeSet<u32>,
) -> Result<(), EditError> {
    for part in related_parts(session, sheet, &drawings::RELATIONSHIP_TYPE) {
        let is_copy = |node: &Node| is_copy_block(node, shape_ids);
        if !session.read(&part)?.root.children.iter().any(is_copy) {
            continue;
        }
        let root = &mut session.tree(&part)?.root;
        root.children.retain(|node| !is_copy(node));
        if root.child_elements().next().is_some() {
            continue;
        }
        if let Some((loc, named)) = named_part(session, sheet, "drawing")?
            && named.folded() == part.folded()
        {
            remove_named(&mut session.tree(sheet)?.root, &loc);
        }
        session.remove_part(&part)?;
    }
    Ok(())
}

/// Remove the element at `loc` under the sheet `root`, which names a part. In a branch of an
/// `mc:AlternateContent`, those of the other branches that name the same part go too, and the
/// block with them when nothing is left in it.
pub fn remove_named(root: &mut Element, loc: &[usize]) {
    let Some(named) = at(root, loc).cloned() else {
        return;
    };
    let block = loc.len().checked_sub(2).map(|depth| &loc[..depth]);
    let place = if let Some(above) = block
        && let Some(held) = at_mut(root, above)
        && is_named(held, MC, "AlternateContent")
    {
        for branch in &mut held.children {
            if let Node::Element(inner) = branch {
                inner.children.retain(|node| {
                    !matches!(node, Node::Element(other)
                        if other.name.local == named.name.local
                            && other.name.namespace == named.name.namespace
                            && attribute(other, R, "id") == attribute(&named, R, "id"))
                });
            }
        }
        if held
            .child_elements()
            .any(|branch| branch.child_elements().next().is_some())
        {
            return;
        }
        above
    } else {
        loc
    };
    if let Some((last, above)) = place.split_last()
        && let Some(holder) = at_mut(root, above)
    {
        holder.children.remove(*last);
    }
}

/// Whether the VML part `part` holds an element that can hold a formula.
pub fn holds_formula(session: &Session<Xlsx>, part: &PartName) -> Result<bool, EditError> {
    let bytes = session.file().package().part_bytes(part)?;
    Ok(bytes.windows(4).any(|window| window == b"Fmla"))
}

/// Whether `data`, the `x:ClientData` of a shape, says the shape is a note's.
pub fn is_note(data: &Element) -> bool {
    is_named(data, XVML, "ClientData") && attribute(data, "", "ObjectType") == Some("Note")
}

/// The `legacyDrawing` of the sheet `sheet` and the VML part it names, which holds the shapes that
/// stand on its cells; `None` when the package has no such part.
pub fn legacy_drawing(
    session: &mut Session<Xlsx>,
    sheet: &PartName,
) -> Result<Option<(Loc, PartName)>, EditError> {
    named_part(session, sheet, "legacyDrawing")
}

/// The first element `local` of the sheet `sheet` with an `r:id`, a direct child or in an
/// `mc:AlternateContent`, and the part it names; `None` when the package has no such part.
pub fn named_part(
    session: &mut Session<Xlsx>,
    sheet: &PartName,
    local: &str,
) -> Result<Option<(Loc, PartName)>, EditError> {
    let named = outside_cells(&session.read(sheet)?.root)
        .filter(|(_, element)| is_named(element, S, local))
        .find_map(|(loc, element)| Some((loc, attribute(element, R, "id")?.to_owned())));
    let Some((loc, id)) = named else {
        return Ok(None);
    };
    Ok(session
        .target_of(sheet, &id)?
        .filter(|part| session.file().package().contains(part))
        .map(|part| (loc, part)))
}

/// The `x:Anchor` `text` of a shape that is no note, each end moved with its line; `None` when it
/// stays.
fn moved_box(text: &str, sheet: &Sheet, change: &Change<'_>) -> Result<Option<String>, EditError> {
    let Some(ends) = box_lines(text, change.axis) else {
        return Ok(None);
    };
    let mut numbers = Vec::new();
    for (place, line) in ends {
        let (moved, is_offset_kept) = moved_end(line, change).ok_or_else(|| {
            let [column, row] = [Axis::Columns, Axis::Rows]
                .map(|axis| box_lines(text, axis).map_or(0, |[(_, first), _]| first));
            pushed_off(sheet, column, row)
        })?;
        numbers.push((place, moved));
        if !is_offset_kept {
            numbers.push((place + 1, 0));
        }
    }
    let moved = with_numbers(text, &numbers);
    Ok((moved != text).then_some(moved))
}

/// Where the zero-based line `line` of an anchor's end goes, and whether its offset stays; `None`
/// when an insert would push it past the sheet's last line.
fn moved_end(line: u32, change: &Change<'_>) -> Option<(u32, bool)> {
    let number = line.saturating_add(1);
    if let Some((moved, _)) = change.lines(number, number) {
        Some((moved - 1, true))
    } else if let Edit::Delete { at, count } = change.edit
        && (at..at.saturating_add(count)).contains(&number)
    {
        // The first line left after the deleted ones takes the number `at`.
        Some((at - 1, false))
    } else {
        None
    }
}

/// The child `local` of an anchor or of its end, with its place, in the namespace of drawings or in
/// that of the sheet, which holds the anchors of controls, objects and comments.
fn part_of<'tree>(element: &'tree Element, local: &str) -> Option<(usize, &'tree Element)> {
    element
        .children
        .iter()
        .enumerate()
        .find_map(|(index, node)| {
            if let Node::Element(child) = node
                && (is_named(child, XDR, local) || is_named(child, S, local))
            {
                Some((index, child))
            } else {
                None
            }
        })
}

/// The refusal of an insert that pushes off `sheet` an end of the drawing whose first end is in the
/// zero-based `column` and `row`.
fn pushed_off(sheet: &Sheet, column: u32, row: u32) -> EditError {
    let number = |line: u32, axis| line.saturating_add(1).min(last_line(axis));
    blocked(
        sheet,
        one((number(row, Axis::Rows), number(column, Axis::Columns))),
        "holds a drawing that would be pushed past the sheet's last row or column",
    )
}

/// `text`, numbers with commas between them, with each of `numbers` at its place.
pub fn with_numbers(text: &str, numbers: &[(usize, u32)]) -> String {
    let written: Vec<String> = text
        .split(',')
        .enumerate()
        .map(|(index, held)| {
            numbers
                .iter()
                .find(|(place, _)| *place == index)
                .map_or_else(
                    || held.to_owned(),
                    |(_, number)| held.replacen(held.trim(), &number.to_string(), 1),
                )
        })
        .collect();
    written.join(",")
}

/// What `change` writes into `elements` of `part`, which `sheet` holds: the formulas moved, and,
/// when `boxes` is given, the anchors, an absolute one only when it is a comment's hidden copy.
fn writes<'tree, I>(
    elements: I,
    part: &PartName,
    sheet: &Sheet,
    boxes: Option<&Boxes>,
    change: &Change<'_>,
) -> Result<Vec<(Loc, Write)>, EditError>
where
    I: Iterator<Item = (Loc, &'tree Element)>,
{
    let moved = |text: &str| {
        shifted(text, Some(&sheet.name), change, || {
            format!("{part}, in `{text}`,")
        })
    };
    let mut found = Vec::new();
    let mut comment: Option<(Loc, Moves)> = None;
    for (loc, element) in elements {
        let names = ATTRIBUTES
            .iter()
            .filter(|(uri, local, _)| is_named(element, uri, local))
            .map(|(_, _, name)| *name)
            .chain(["textlink"]);
        for name in names {
            if let Some(text) = attribute(element, "", name)
                && let Some(written) = moved(text)?
            {
                found.push((loc.clone(), Write::Attribute(name, written)));
            }
        }
        if TEXTS.iter().any(|local| is_named(element, XVML, local))
            && let Some(written) = moved(&child_text(element))?
        {
            found.push((loc.clone(), Write::Text(written)));
        }
        let Some(notes) = boxes else {
            continue;
        };
        if is_cell_anchor(element) {
            let kind =
                ids_of(element)
                    .find_map(|id| notes.of_copy(id))
                    .or_else(|| match attribute(element, "", "editAs") {
                        Some("absolute") => None,
                        Some("oneCell") => Some(Moves::OneCell),
                        _ => Some(Moves::Ends),
                    });
            if let Some(held) = kind {
                found.extend(anchor_writes(element, &loc, held, sheet, change)?);
            }
        } else if is_named(element, S, "comment") {
            comment = Some((loc, notes.of_comment(element)));
        } else if is_named(element, S, "anchor") {
            let kind = comment
                .as_ref()
                .filter(|(above, _)| loc.starts_with(above))
                .map_or(Moves::Ends, |(_, held)| *held);
            found.extend(anchor_writes(element, &loc, kind, sheet, change)?);
        } else if is_named(element, XVML, "ClientData") && !is_note(element) {
            for (index, node) in element.children.iter().enumerate() {
                if let Node::Element(held) = node
                    && is_named(held, XVML, "Anchor")
                    && let Some(text) = moved_box(&child_text(held), sheet, change)?
                {
                    found.push(([&*loc, &[index]].concat(), Write::Text(text)));
                }
            }
        } else {
            // Nothing else stands on cells.
        }
    }
    Ok(found)
}
