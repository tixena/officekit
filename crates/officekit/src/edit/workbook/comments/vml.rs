//! The boxes of a sheet's notes: shapes in the VML drawing the sheet's `legacyDrawing` names, which
//! can hold other shapes too, such as those of form controls.

use officekit_xml::conformance::ConformanceClass;
use officekit_xml::element::{Element, Node};
use officekit_xml::packaging::part_name::PartName;

use super::parsed;
use crate::edit::EditError;
use crate::edit::session::{Session, drop_bound_declarations};
use crate::edit::text::child_text;
use crate::edit::tree::{
    MC, R, S, at_mut, attribute, declare, is_named, locations, mark, qname, set_attribute,
};
use crate::edit::workbook::cells::{Place, blocked, one};
use crate::edit::workbook::lines::drawn::{legacy_drawing, remove_named};
use crate::edit::workbook::lines::formats::outside_cells;
use crate::edit::workbook::new_element;
use crate::edit::workbook::reference::Sheet;
use crate::parts::vml_drawing;
use crate::xlsx::Xlsx;
use crate::xlsx::reference::{LAST_COLUMN, LAST_ROW};

/// The last children of `worksheet` in its schema sequence, from `drawing` on.
const LAST: [&str; 10] = [
    "drawing",
    "legacyDrawing",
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
pub const V: &str = "urn:schemas-microsoft-com:vml";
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
pub const BLOCK: u32 = 1024;

/// What a shape's id starts with, before its number.
const SHAPE: &str = "_x0000_s";

/// The box of a note.
#[derive(Clone, Copy)]
pub struct Placed {
    /// The first and last column and row of its anchor, zero-based, each with its offset in pixels:
    /// the order of an `x:Anchor`.
    pub anchor: [u32; 8],
    /// The number of its shape's id; 0 for a shape whose id has none.
    pub number: u32,
}

/// Add the box of the note on the cell at `place` of `sheet`, in a drawing made when the sheet has
/// none. A box the cell already has is kept, and given back.
///
/// # Errors
///
/// [`EditError::Blocked`] when the drawing's block of shape ids has none left after its highest.
pub fn add(session: &mut Session<Xlsx>, sheet: &Sheet, place: Place) -> Result<Placed, EditError> {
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
    if let Some(shape) = root.child_elements().find(|shape| is_box_of(shape, place)) {
        return Ok(Placed {
            anchor: anchor_of(shape).unwrap_or_else(|| place_of(place).0),
            number: numbers(shape).next().unwrap_or(0),
        });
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
    Ok(Placed {
        anchor: place_of(place).0,
        number,
    })
}

/// Delete the box of the note on the cell at `place` of `sheet`, and the drawing when it has no
/// shape left.
pub fn remove(session: &mut Session<Xlsx>, sheet: &Sheet, place: Place) -> Result<(), EditError> {
    let Some((loc, part)) = legacy_drawing(session, &sheet.part)? else {
        return Ok(());
    };
    let root = &mut session.tree(&part)?.root;
    root.children
        .retain(|node| !matches!(node, Node::Element(shape) if is_box_of(shape, place)));
    let is_empty = root
        .child_elements()
        .all(|held| is_named(held, V, "shapetype") || is_named(held, O, "shapelayout"));
    if is_empty {
        remove_named(&mut session.tree(&sheet.part)?.root, &loc);
        session.remove_part(&part)?;
    }
    Ok(())
}

/// The eight numbers of the `x:Anchor` of `shape`; `None` when it has no such text.
fn anchor_of(shape: &Element) -> Option<[u32; 8]> {
    let (_, anchor) = locations(shape)
        .into_iter()
        .find(|(_, held)| is_named(held, X, "Anchor"))?;
    let numbers: Option<Vec<u32>> = child_text(anchor)
        .split(',')
        .map(|number| number.trim().parse().ok())
        .collect();
    numbers?.try_into().ok()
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

/// The VML drawing the `legacyDrawing` of `sheet` names, a direct child or what an
/// `mc:AlternateContent` holds.
fn drawing(session: &mut Session<Xlsx>, sheet: &Sheet) -> Result<Option<PartName>, EditError> {
    Ok(legacy_drawing(session, &sheet.part)?.map(|(_, part)| part))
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

/// Whether `element` comes after `local`, one of [`LAST`], in a worksheet, itself or as what an
/// `mc:AlternateContent` holds.
fn is_after(element: &Element, local: &str) -> bool {
    if is_named(element, MC, "AlternateContent") {
        return element
            .child_elements()
            .flat_map(Element::child_elements)
            .any(|held| is_after(held, local));
    }
    LAST.iter()
        .skip_while(|held| **held != local)
        .skip(1)
        .any(|later| is_named(element, S, later))
}

/// Name a drawing of the sheet `root`, by its relationship `id`, with the element `local`:
/// `drawing`, or `legacyDrawing`, which in Strict, whose schema has no such child, stands inside an
/// `mc:AlternateContent`. An element the sheet already has is given the id.
pub fn name_drawing(root: &mut Element, local: &str, id: &str, class: ConformanceClass) {
    let relationships = declare(root, "r", R, class);
    let named_at = outside_cells(root)
        .find(|(_, element)| is_named(element, S, local))
        .map(|(loc, _)| loc);
    let loc = named_at.unwrap_or_else(|| {
        let before = root
            .children
            .iter()
            .position(|node| matches!(node, Node::Element(held) if is_after(held, local)))
            .unwrap_or(root.children.len());
        let named = new_element(&root.name.prefix, local);
        let (holder, loc) = if class == ConformanceClass::Strict && local == "legacyDrawing" {
            (wrapped(root, named, class), vec![before, 0, 0])
        } else {
            (named, vec![before])
        };
        root.children.insert(before, Node::Element(holder));
        loc
    });
    if let Some(named) = at_mut(root, &loc) {
        set_attribute(named, &relationships, R, "id", id);
        mark(named);
    }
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
    name_drawing(root, "legacyDrawing", &id, class);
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

/// The numbers of the shape ids of `root`, a drawing or a shape.
pub fn numbers(root: &Element) -> impl Iterator<Item = u32> {
    locations(root)
        .into_iter()
        .flat_map(|(_, element)| [attribute(element, "", "id"), attribute(element, O, "spid")])
        .filter_map(|id| id?.strip_prefix(SHAPE)?.parse().ok())
}

/// The anchor and the margins, in points, of the box of a note on the cell. A box that would pass
/// the last row or column ends there.
fn place_of((row, column): Place) -> ([u32; 8], f64, f64) {
    let top = row.saturating_sub(2).min(LAST_ROW - 5);
    let left = column.min(LAST_COLUMN - 3);
    (
        [left, 10, top, 1, left + 2, 20, top + 4, 6],
        48.0_f64.mul_add(f64::from(column - 1), 55.5),
        15.0_f64.mul_add(f64::from(top), 1.0),
    )
}

/// The `v:shape` of the box of the note on the cell at `place`, with the numbers of its id and its
/// `z-index`.
fn shape_of(place: Place, (number, index): (u32, u32)) -> String {
    let (row, column) = place;
    let (numbers, left, top) = place_of(place);
    let anchor = numbers.map(|held| held.to_string()).join(", ");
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

/// An `mc:AlternateContent` whose one choice, for a reader that knows VML, is `named`. `root`, which
/// is to hold it, is given the declarations.
fn wrapped(root: &mut Element, named: Element, class: ConformanceClass) -> Element {
    let compatibility = declare(root, "mc", MC, class);
    let vml = declare(root, "v", V, class);
    let mut choice = Element::new(qname(&compatibility, "Choice", MC));
    set_attribute(&mut choice, "", "", "Requires", &vml);
    choice.children.push(Node::Element(named));
    let mut block = Element::new(qname(&compatibility, "AlternateContent", MC));
    block.children.push(Node::Element(choice));
    block
}
