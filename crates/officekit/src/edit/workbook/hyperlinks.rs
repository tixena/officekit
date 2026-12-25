//! The hyperlinks of a worksheet's cells: each its entry in `hyperlinks`, and the relationship that
//! names an address outside the workbook.

use alloc::collections::{BTreeMap, BTreeSet};

use officekit_xml::element::{Element, Node};
use officekit_xml::name::Namespace;
use officekit_xml::packaging::relationship::{RelationshipType, Target};

use super::cells::{Place, one};
use super::reference::{Sheet, area_text};
use super::{child_place, new_element};
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::tree::{R, S, attribute, declare, is_named, locations, set_attribute};
use crate::xlsx::Xlsx;
use crate::xlsx::reference::area;

/// The children of `worksheet` from `sheetData` on that come before `hyperlinks` in its schema
/// sequence.
const BEFORE: [&str; 13] = [
    "sheetData",
    "sheetCalcPr",
    "sheetProtection",
    "protectedRanges",
    "scenarios",
    "autoFilter",
    "sortState",
    "dataConsolidate",
    "customSheetViews",
    "mergeCells",
    "phoneticPr",
    "conditionalFormatting",
    "dataValidations",
];

/// Where a hyperlink goes.
enum Goes {
    /// The id of the sheet's relationship to an address.
    Outside(String),
    /// A place in the workbook.
    Within(String),
}

/// The place of `hyperlinks` among the children of the worksheet `root`, put in when there is none.
fn holder_place(root: &mut Element, prefix: &str) -> usize {
    if let Some(place) = child_place(root, "hyperlinks") {
        return place;
    }
    let place = root
        .children
        .iter()
        .rposition(|node| {
            matches!(node, Node::Element(element)
                if BEFORE.iter().any(|local| is_named(element, S, local)))
        })
        .map_or(0, |last| last + 1);
    root.children
        .insert(place, Node::Element(new_element(prefix, "hyperlinks")));
    place
}

/// Make each cell of `links` a hyperlink to its target, in place of the one it has: a target that
/// starts with `#` is a place in the workbook, any other an address outside it.
pub fn link(
    session: &mut Session<Xlsx>,
    sheet: &Sheet,
    links: &BTreeMap<Place, &str>,
) -> Result<(), EditError> {
    if links.is_empty() {
        return Ok(());
    }
    session.flush()?;
    let class = session.class();
    let mut added = Vec::new();
    for (place, target) in links {
        let goes = if let Some(location) = target.strip_prefix('#') {
            Goes::Within(location.to_owned())
        } else {
            Goes::Outside(session.file_mut().package_mut().relate_external(
                Some(&sheet.part),
                target,
                RelationshipType::HYPERLINK.in_class(class),
            )?)
        };
        added.push((*place, goes));
    }
    let root = &mut session.tree(&sheet.part)?.root;
    let prefix = root.name.prefix.to_string();
    let place = holder_place(root, &prefix);
    let mut replaced = BTreeSet::new();
    let mut entries = Vec::new();
    for (cell, goes) in added {
        let mut entry = new_element(&prefix, "hyperlink");
        set_attribute(&mut entry, "", "", "ref", &area_text(one(cell)));
        match goes {
            Goes::Outside(id) => {
                let relationships = declare(root, "r", R, class);
                set_attribute(&mut entry, &relationships, R, "id", &id);
            }
            Goes::Within(location) => set_attribute(&mut entry, "", "", "location", &location),
        }
        entries.push(Node::Element(entry));
    }
    if let Some(Node::Element(holder)) = root.children.get_mut(place) {
        holder.children.retain(|node| {
            let Node::Element(held) = node else {
                return true;
            };
            let is_replaced = attribute(held, "", "ref")
                .and_then(area)
                .is_some_and(|range| links.keys().any(|cell| one(*cell) == range));
            if is_replaced {
                replaced.extend(attribute(held, R, "id").map(str::to_owned));
            }
            !is_replaced
        });
        holder.children.extend(entries);
    }
    replaced.retain(|id| !names_relationship(root, id));
    let package = session.file_mut().package_mut();
    for related in package.relationships_of(Some(&sheet.part)) {
        if let Ok(found) = related
            && matches!(found.target, Target::External(_))
            && replaced.contains(&found.id)
        {
            package.remove_relationship(Some(&sheet.part), &found.id)?;
        }
    }
    Ok(())
}

/// Whether an element under `root` names the relationship `id`.
fn names_relationship(root: &Element, id: &str) -> bool {
    let namespace = Namespace::from_uri(R);
    locations(root).iter().any(|(_, element)| {
        element
            .attributes
            .iter()
            .any(|found| found.name.namespace == namespace && found.value == id)
    })
}
