//! What a deleted element, or one replaced with markdown, carries: its section's properties, its
//! bookmark and comment ranges, the notes and comments it references, and content markdown
//! cannot write.

use alloc::collections::BTreeSet;

use officekit_xml::element::{Element, Node};
use officekit_xml::name::Namespace;

use super::EditError;
use super::address::Address;
use super::comments;
use super::operation::{Place, insert, remove};
use super::session::{Session, resolve};
use super::tree::{Loc, W, at, at_mut, attribute, is_named, is_w, locations, new_w, path_of};
use crate::docx::Docx;
use officekit_xml::packaging::relationship::RelationshipType;

const PICTURE: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";

/// A range start or end inside the element.
struct Marker {
    element: Element,
    family: &'static str,
    id: String,
    start: bool,
}

/// What an element carries.
#[derive(Default)]
struct Carried {
    /// Fields, content controls, drawings other than pictures, embedded objects and tracked
    /// changes.
    complex: Vec<Loc>,
    markers: Vec<Marker>,
    /// Footnote, endnote and comment references: the element's local name, its id, its place.
    references: Vec<(String, String, Loc)>,
    sections: Vec<(Loc, Element)>,
}

/// What the element at `loc` under `root` carries; places are under `root`.
fn carried(root: &Element, loc: &[usize]) -> Carried {
    let mut found = Carried::default();
    let Some(element) = at(root, loc) else {
        return found;
    };
    for (inner, child) in locations(element) {
        let mut whole = loc.to_vec();
        whole.extend(inner);
        if child.name.namespace != Namespace::from_uri(W) {
            if is_named(child, "urn:schemas-microsoft-com:vml", "shape")
                || &*child.name.local == "OLEObject"
            {
                found.complex.push(whole);
            }
            continue;
        }
        let local = &*child.name.local;
        let id = || attribute(child, W, "id").unwrap_or_default().to_owned();
        match local {
            "bookmarkStart" | "bookmarkEnd" | "commentRangeStart" | "commentRangeEnd" => {
                found.markers.push(Marker {
                    element: child.clone(),
                    family: if local.starts_with("bookmark") {
                        "bookmark"
                    } else {
                        "comment"
                    },
                    id: id(),
                    start: local.ends_with("Start"),
                });
            }
            "footnoteReference" | "endnoteReference" | "commentReference" => {
                found.references.push((local.to_owned(), id(), whole));
            }
            "sectPr" => found.sections.push((whole, child.clone())),
            "fldChar" | "fldSimple" | "instrText" | "sdt" | "pict" | "object" | "ins" | "del"
            | "moveFrom" | "moveTo" | "rPrChange" | "pPrChange" | "tblPrChange" | "trPrChange"
            | "tcPrChange" | "sectPrChange" => found.complex.push(whole),
            "drawing" => {
                let picture = locations(child)
                    .iter()
                    .any(|(_, descendant)| is_named(descendant, PICTURE, "pic"));
                if !picture {
                    found.complex.push(whole);
                }
            }
            _ => {}
        }
    }
    found
}

/// The addresses of `locs` in `part`.
fn addresses(
    session: &mut Session<Docx>,
    part: &Address,
    locs: &[Loc],
) -> Result<Vec<Address>, EditError> {
    locs.iter()
        .map(|loc| session.address(&part.part, loc))
        .collect()
}

/// Delete the element `target` names. A section's properties inside refuse it. A bookmark or
/// comment range whose start and end are both inside goes with it; one whose other end is outside
/// moves to the nearest kept paragraph. A footnote, endnote or comment it references is deleted
/// with it.
pub fn delete(session: &mut Session<Docx>, target: &Address) -> Result<(), EditError> {
    let original = session.read(&target.part)?;
    let loc = resolve(original, target)?;
    let Some((index, parent)) = loc.split_last() else {
        return Err(EditError::Position(format!("{target} is the part's root")));
    };
    let found = carried(&original.root, &loc);
    if !found.sections.is_empty() {
        let locs: Vec<Loc> = found
            .sections
            .iter()
            .map(|(inner, _)| inner.clone())
            .collect();
        return Err(EditError::Carries {
            addresses: addresses(session, target, &locs)?,
            reason: "deleting a section's properties would merge two sections".to_owned(),
        });
    }
    let deleted_comments: BTreeSet<String> = found
        .references
        .iter()
        .filter(|(local, _, _)| local == "commentReference")
        .map(|(_, id, _)| id.clone())
        .collect();
    let kept: Vec<&Marker> = found
        .markers
        .iter()
        .filter(|marker| {
            let partner_inside = found.markers.iter().any(|other| {
                other.family == marker.family
                    && other.id == marker.id
                    && other.start != marker.start
            });
            let gone = marker.family == "comment" && deleted_comments.contains(&marker.id);
            !partner_inside && !gone
        })
        .collect();
    remove(session, target)?;
    let document = session.tree(&target.part)?;
    let holder =
        at_mut(&mut document.root, parent).ok_or_else(|| EditError::NotFound(target.clone()))?;
    let starts: Vec<Element> = kept
        .iter()
        .filter(|marker| marker.start)
        .map(|marker| marker.element.clone())
        .collect();
    let ends: Vec<Element> = kept
        .iter()
        .filter(|marker| !marker.start)
        .map(|marker| marker.element.clone())
        .collect();
    place_kept(holder, *index, starts, ends);
    session.settle(&target.part)?;
    for (local, id, _) in &found.references {
        match local.as_str() {
            "footnoteReference" => {
                remove_note(session, &RelationshipType::FOOTNOTES, "footnote", id)?;
            }
            "endnoteReference" => remove_note(session, &RelationshipType::ENDNOTES, "endnote", id)?,
            _ => {
                if let Ok(number) = id.parse() {
                    comments::remove(session, number)?;
                }
            }
        }
    }
    Ok(())
}

/// Put the range `starts` and `ends` of a deleted element, the child `index` of `holder`: the
/// starts at the start of the next paragraph, the ends at the end of the previous one, each beside
/// the deleted element's place when the sibling there is not a paragraph.
fn place_kept(holder: &mut Element, index: usize, starts: Vec<Element>, ends: Vec<Element>) {
    let next = holder
        .children
        .iter()
        .enumerate()
        .skip(index)
        .find_map(|(place, node)| paragraph_place(place, node));
    let previous = holder.children[..index]
        .iter()
        .enumerate()
        .rev()
        .find_map(|(place, node)| paragraph_place(place, node));
    match next {
        Some(place) if place != usize::MAX => {
            if let Some(Node::Element(paragraph)) = holder.children.get_mut(place) {
                prepend(paragraph, starts);
            }
        }
        _ => {
            for (offset, start) in starts.into_iter().enumerate() {
                holder.children.insert(index + offset, Node::Element(start));
            }
        }
    }
    match previous {
        Some(place) if place != usize::MAX => {
            if let Some(Node::Element(paragraph)) = holder.children.get_mut(place) {
                paragraph
                    .children
                    .extend(ends.into_iter().map(Node::Element));
            }
        }
        _ => {
            for (offset, end) in ends.into_iter().enumerate() {
                holder.children.insert(index + offset, Node::Element(end));
            }
        }
    }
}

/// For an element node, `place` when it is a paragraph and `usize::MAX` when it is another
/// element; `None` for any other node.
fn paragraph_place(place: usize, node: &Node) -> Option<usize> {
    if let Node::Element(child) = node {
        Some(if is_w(child, "p") { place } else { usize::MAX })
    } else {
        None
    }
}

/// Put `markers` at the start of `paragraph`, after its properties.
fn prepend(paragraph: &mut Element, markers: Vec<Element>) {
    let place = paragraph
        .children
        .iter()
        .position(|node| matches!(node, Node::Element(child) if is_w(child, "pPr")))
        .map_or(0, |found| found + 1);
    for (offset, marker) in markers.into_iter().enumerate() {
        paragraph
            .children
            .insert(place + offset, Node::Element(marker));
    }
}

/// Remove the footnote or endnote `id` from the part the main part relates with `kind`.
fn remove_note(
    session: &mut Session<Docx>,
    kind: &RelationshipType,
    local: &str,
    id: &str,
) -> Result<(), EditError> {
    let Some(part) = session.related(kind)? else {
        return Ok(());
    };
    let document = session.tree(&part)?;
    document.root.children.retain(|node| {
        !matches!(node, Node::Element(entry) if is_w(entry, local) && attribute(entry, W, "id") == Some(id))
    });
    Ok(())
}

/// Replace the element `target` names with `blocks` written from markdown. A footnote, endnote or
/// comment reference refuses it, as do fields, content controls, drawings other than pictures,
/// embedded objects and tracked changes: markdown cannot write them. A section's properties move
/// to the last new paragraph; range starts go to the start of the first new paragraph, range
/// ends to the end of the last.
pub fn replace_markdown(
    session: &mut Session<Docx>,
    target: &Address,
    mut blocks: Vec<Element>,
) -> Result<(), EditError> {
    let document = session.read(&target.part)?;
    let loc = resolve(document, target)?;
    let found = carried(&document.root, &loc);
    if !found.references.is_empty() {
        let locs: Vec<Loc> = found
            .references
            .iter()
            .map(|(_, _, inner)| inner.clone())
            .collect();
        return Err(EditError::Carries {
            addresses: addresses(session, target, &locs)?,
            reason: "markdown cannot carry a footnote, endnote or comment reference".to_owned(),
        });
    }
    if !found.complex.is_empty() {
        return Err(EditError::Carries {
            addresses: addresses(session, target, &found.complex)?,
            reason: "markdown cannot carry fields, content controls, drawings other than pictures, embedded objects or tracked changes".to_owned(),
        });
    }
    let class = session.class();
    let prefix = path_of(&session.read(&target.part)?.root, &loc, class)
        .last()
        .map_or_else(|| "w".to_owned(), |step| step.prefix.clone());
    let starts: Vec<Element> = found
        .markers
        .iter()
        .filter(|marker| marker.start)
        .map(|marker| marker.element.clone())
        .collect();
    let ends: Vec<Element> = found
        .markers
        .iter()
        .filter(|marker| !marker.start)
        .map(|marker| marker.element.clone())
        .collect();
    if let Some(first) = blocks.iter_mut().find(|block| is_w(block, "p")) {
        prepend(first, starts);
    } else {
        for (offset, start) in starts.into_iter().enumerate() {
            blocks.insert(offset, start);
        }
    }
    let section = found
        .sections
        .into_iter()
        .next()
        .map(|(_, section)| section);
    if section.is_some() && !blocks.last().is_some_and(|block| is_w(block, "p")) {
        blocks.push(new_w(&prefix, "p"));
    }
    if let Some(last) = blocks.iter_mut().rev().find(|block| is_w(block, "p")) {
        if let Some(properties) = section {
            add_section(last, &prefix, properties);
        }
        last.children.extend(ends.into_iter().map(Node::Element));
    } else {
        blocks.extend(ends);
    }
    insert(session, target, blocks, Place::Instead)
}

/// Put `section` at the end of the `w:pPr` of `paragraph`, which gets one first when it has none.
fn add_section(paragraph: &mut Element, prefix: &str, section: Element) {
    if let Some(Node::Element(found)) = paragraph
        .children
        .iter_mut()
        .find(|node| matches!(node, Node::Element(child) if is_w(child, "pPr")))
    {
        found.children.push(Node::Element(section));
        return;
    }
    let mut properties = new_w(prefix, "pPr");
    properties.children.push(Node::Element(section));
    paragraph.children.insert(0, Node::Element(properties));
}
