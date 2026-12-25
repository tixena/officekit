//! The boxes of a sheet's notes: shapes in the VML drawing the sheet's `legacyDrawing` names, which
//! can hold other shapes too, such as those of form controls.

use officekit_xml::element::{Element, Node};
use officekit_xml::packaging::part_name::PartName;

use super::parsed;
use crate::edit::EditError;
use crate::edit::session::{Session, drop_bound_declarations};
use crate::edit::text::child_text;
use crate::edit::tree::{MC, R, S, attribute, declare, is_named, locations, mark, set_attribute};
use crate::edit::workbook::cells::{Place, blocked, one};
use crate::edit::workbook::reference::Sheet;
use crate::edit::workbook::{child, child_place, new_element};
use crate::parts::vml_drawing;
use crate::xlsx::Xlsx;
use crate::xlsx::reference::{LAST_COLUMN, LAST_ROW};

/// The children of `worksheet` that come after `legacyDrawing` in its schema sequence.
const AFTER: [&str; 8] = [
    "legacyDrawingHF",
    "drawingHF",
    "picture",
    "oleObjects",
    "controls",
    "webPublishItems",
    "tableParts",
    "extLst",
];

const O: &str = "urn:schemas-microsoft-com:office:office";
const V: &str = "urn:schemas-microsoft-com:vml";
const X: &str = "urn:schemas-microsoft-com:office:excel";

/// The `v:shapetype` of a note's box, inside a root that declares its namespaces.
const BOX_TYPE: &str = concat!(
    r#"<v:shapetype xmlns:v="urn:schemas-microsoft-com:vml" "#,
    r#"xmlns:o="urn:schemas-microsoft-com:office:office" id="_x0000_t202" "#,
    r#"coordsize="21600,21600" o:spt="202" path="m,l,21600r21600,l21600,xe">"#,
    r#"<v:stroke joinstyle="miter"/><v:path gradientshapeok="t" o:connecttype="rect"/>"#,
    "</v:shapetype>",
);

/// The id of [`BOX_TYPE`].
const BOX_TYPE_ID: &str = "_x0000_t202";

/// How far apart the blocks of shape ids are: the block `N` an `o:idmap` names holds the ids from
/// `N * BLOCK + 1` to `N * BLOCK + BLOCK - 1`.
const BLOCK: u32 = 1024;

/// What a shape's id starts with, before its number.
const SHAPE: &str = "_x0000_s";

/// Add the box of the note on the cell at `place` of `sheet`, in a drawing made when the sheet has
/// none. A box the cell already has is kept.
///
/// # Errors
///
/// [`EditError::Blocked`] when the drawing's block of shape ids has none left after its highest.
pub fn add(session: &mut Session<Xlsx>, sheet: &Sheet, place: Place) -> Result<(), EditError> {
    let part = match drawing(session, sheet)? {
        Some(part) => part,
        None => new_drawing(session, sheet)?,
    };
    let block = match block_of(&session.read(&part)?.root) {
        Some(block) => block,
        None => next_block(session)?,
    };
    let class = session.class();
    let root = &mut session.tree(&part)?.root;
    if root.child_elements().any(|shape| is_box_of(shape, place)) {
        return Ok(());
    }
    let mut added = Vec::new();
    if !root.child_elements().any(|held| {
        is_named(held, V, "shapetype") && attribute(held, "", "id") == Some(BOX_TYPE_ID)
    }) {
        added.push(parsed(BOX_TYPE, &part, class)?);
    }
    let number = next_number(root, block).ok_or_else(|| {
        let reason = "is on a sheet whose drawing has no free shape id left";
        blocked(sheet, one(place), reason)
    })?;
    let mut shape = parsed(&shape_of(place, (number, next_index(root))), &part, class)?;
    mark(&mut shape);
    added.push(shape);
    for mut element in added {
        drop_bound_declarations(root, &[], &mut element);
        root.children.push(Node::Element(element));
    }
    Ok(())
}

/// Delete the box of the note on the cell at `place` of `sheet`, and the drawing when it has no
/// shape left.
pub fn remove(session: &mut Session<Xlsx>, sheet: &Sheet, place: Place) -> Result<(), EditError> {
    let Some(part) = drawing(session, sheet)? else {
        return Ok(());
    };
    let root = &mut session.tree(&part)?.root;
    root.children
        .retain(|node| !matches!(node, Node::Element(shape) if is_box_of(shape, place)));
    let is_empty = root
        .child_elements()
        .all(|held| is_named(held, V, "shapetype") || is_named(held, O, "shapelayout"));
    if is_empty {
        session.tree(&sheet.part)?.root.children.retain(
            |node| !matches!(node, Node::Element(held) if is_named(held, S, "legacyDrawing")),
        );
        session.remove_part(&part)?;
    }
    Ok(())
}

/// The block the next shape id of the drawing `root` is from: the highest an `o:idmap` names, or
/// that of the highest shape id in a drawing with no `o:idmap`; `None` for one with neither.
fn block_of(root: &Element) -> Option<u32> {
    locations(root)
        .into_iter()
        .filter(|(_, element)| is_named(element, O, "idmap"))
        .filter_map(|(_, element)| attribute(element, "", "data"))
        .flat_map(|data| data.split(','))
        .filter_map(|number| number.trim().parse().ok())
        .max()
        .or_else(|| numbers(root).max().map(|number| number / BLOCK))
        .filter(|block| *block > 0)
}

/// The VML drawing the `legacyDrawing` of `sheet` names.
fn drawing(session: &mut Session<Xlsx>, sheet: &Sheet) -> Result<Option<PartName>, EditError> {
    let id = child(&session.read(&sheet.part)?.root, "legacyDrawing")
        .and_then(|held| attribute(held, R, "id"))
        .map(str::to_owned);
    let Some(relationship) = id else {
        return Ok(None);
    };
    Ok(session
        .target_of(&sheet.part, &relationship)?
        .filter(|part| session.file().package().contains(part)))
}

/// Whether `shape` is the box of a note on the cell at `place`.
fn is_box_of(shape: &Element, (row, column): Place) -> bool {
    let number = |data: &Element, local: &str| {
        data.child_elements()
            .find(|held| is_named(held, X, local))
            .and_then(|held| child_text(held).trim().parse::<u32>().ok())
    };
    is_named(shape, V, "shape")
        && shape.child_elements().any(|data| {
            is_named(data, X, "ClientData")
                && attribute(data, "", "ObjectType") == Some("Note")
                && number(data, "Row") == Some(row - 1)
                && number(data, "Column") == Some(column - 1)
        })
}

/// Whether `element` comes after `legacyDrawing` in a worksheet, itself or as what an
/// `mc:AlternateContent` holds.
fn is_after(element: &Element) -> bool {
    if is_named(element, MC, "AlternateContent") {
        return element
            .child_elements()
            .flat_map(Element::child_elements)
            .any(is_after);
    }
    AFTER.iter().any(|local| is_named(element, S, local))
}

/// A VML drawing with no shape, which the `legacyDrawing` of `sheet` names. Its block of shape ids
/// is the one after the last any drawing of the workbook has.
fn new_drawing(session: &mut Session<Xlsx>, sheet: &Sheet) -> Result<PartName, EditError> {
    let block = next_block(session)?;
    let class = session.class();
    let frame = [
        &format!(r#"<xml xmlns:v="{V}" xmlns:o="{O}" xmlns:x="{X}">"#),
        r#"<o:shapelayout v:ext="edit">"#,
        &format!(r#"<o:idmap v:ext="edit" data="{block}"/>"#),
        "</o:shapelayout></xml>",
    ]
    .concat();
    let (part, id) = session.add_numbered_part(
        &sheet.part,
        &vml_drawing::RELATIONSHIP_TYPE,
        vml_drawing::CONTENT_TYPE,
        "/xl/drawings/vmlDrawing{}.vml",
        parsed(&frame, &sheet.part, class)?,
    )?;
    let root = &mut session.tree(&sheet.part)?.root;
    let relationships = declare(root, "r", R, class);
    let place = child_place(root, "legacyDrawing").unwrap_or_else(|| {
        let before = root
            .children
            .iter()
            .position(|node| matches!(node, Node::Element(held) if is_after(held)))
            .unwrap_or(root.children.len());
        let named = new_element(&root.name.prefix, "legacyDrawing");
        root.children.insert(before, Node::Element(named));
        before
    });
    if let Some(Node::Element(named)) = root.children.get_mut(place) {
        set_attribute(named, &relationships, R, "id", &id);
        mark(named);
    }
    Ok(part)
}

/// The block after the last any VML drawing of the workbook has.
fn next_block(session: &mut Session<Xlsx>) -> Result<u32, EditError> {
    let mut last = 0_u32;
    for part in session.file().package().part_names()? {
        if session.file().package().content_type(&part) == Some(vml_drawing::CONTENT_TYPE) {
            last = last.max(block_of(&session.read(&part)?.root).unwrap_or(0));
        }
    }
    Ok(last.saturating_add(1))
}

/// The `z-index` of the next shape of the drawing `root`: one above the highest it has.
fn next_index(root: &Element) -> u32 {
    locations(root)
        .into_iter()
        .filter_map(|(_, element)| attribute(element, "", "style"))
        .flat_map(|style| style.split(';'))
        .filter_map(|property| property.split_once(':'))
        .filter(|(name, _)| name.trim() == "z-index")
        .filter_map(|(_, value)| value.trim().parse::<u32>().ok())
        .max()
        .unwrap_or(0)
        .saturating_add(1)
}

/// The number of the id of the next shape of the drawing `root`: one above the highest it has in
/// `block`; `None` when that is the block's last.
fn next_number(root: &Element, block: u32) -> Option<u32> {
    let before = block.checked_mul(BLOCK)?;
    let last = before.checked_add(BLOCK - 1)?;
    let highest = numbers(root)
        .filter(|number| (before..=last).contains(number))
        .max()
        .unwrap_or(before);
    (highest < last).then(|| highest + 1)
}

/// The numbers of the shape ids of the drawing `root`.
fn numbers(root: &Element) -> impl Iterator<Item = u32> {
    locations(root)
        .into_iter()
        .flat_map(|(_, element)| [attribute(element, "", "id"), attribute(element, O, "spid")])
        .filter_map(|id| id?.strip_prefix(SHAPE)?.parse().ok())
}

/// The anchor and the margins, in points, of the box of a note on the zero-based cell. A box that
/// would pass the last row or column ends there.
fn place_of(column: u32, row: u32) -> (String, f64, f64) {
    let top = row.saturating_sub(1).min(LAST_ROW - 5);
    let left = (column + 1).min(LAST_COLUMN - 3);
    let anchor = format!("{left}, 10, {top}, 1, {}, 20, {}, 6", left + 2, top + 4);
    (
        anchor,
        48.0_f64.mul_add(f64::from(column), 55.5),
        15.0_f64.mul_add(f64::from(top), 1.0),
    )
}

/// The `v:shape` of the box of the note on the cell at `place`, with the numbers of its id and its
/// `z-index`.
fn shape_of((row, column): Place, (number, index): (u32, u32)) -> String {
    let (anchor, left, top) = place_of(column - 1, row - 1);
    [
        &format!(r#"<v:shape xmlns:v="{V}" xmlns:o="{O}" xmlns:x="{X}" "#),
        &format!(r##"id="{SHAPE}{number}" type="#{BOX_TYPE_ID}" style="position:absolute;"##),
        &format!("margin-left:{left}pt;margin-top:{top}pt;width:104pt;height:61.5pt;"),
        &format!(r#"z-index:{index};visibility:hidden" "#),
        r#"fillcolor="infoBackground [80]" strokecolor="none [81]" o:insetmode="auto">"#,
        r#"<v:fill color2="infoBackground [80]"/><v:shadow color="none [81]" obscured="t"/>"#,
        r#"<v:path o:connecttype="none"/><v:textbox style="mso-direction-alt:auto">"#,
        r#"<div style="text-align:left"></div></v:textbox>"#,
        r#"<x:ClientData ObjectType="Note"><x:MoveWithCells/><x:SizeWithCells/>"#,
        &format!("<x:Anchor>{anchor}</x:Anchor><x:AutoFill>False</x:AutoFill>"),
        &format!("<x:Row>{}</x:Row>", row - 1),
        &format!("<x:Column>{}</x:Column>", column - 1),
        "</x:ClientData></v:shape>",
    ]
    .concat()
}
