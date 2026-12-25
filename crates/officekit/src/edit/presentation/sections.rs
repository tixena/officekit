//! The sections of a presentation, which `PowerPoint` keeps in an extension of the presentation
//! part: listed, added, renamed, moved and deleted, and kept in step with the slides.

#[cfg(test)]
mod tests;

use alloc::collections::BTreeMap;
use std::time::SystemTime;

use officekit_xml::conformance::ConformanceClass;
use officekit_xml::element::{Attribute, Element, NamespaceDeclaration, Node};
use officekit_xml::name::{Namespace, QName};
use officekit_xml::packaging::part_name::PartName;
use serde_json::{Value, json};

use super::slides::{all, child, drop_extension, entry, slide_id, slide_ids};
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::tree::{Loc, P, P14, at, at_mut, is_named, mark, qname, set_attribute, uri_of};
use crate::pptx::Pptx;

/// The name of the section that takes the slides ahead of the first section added.
const DEFAULT_NAME: &str = "Default Section";

/// The `uri` of the `p:ext` that holds the section list.
const SECTIONS_EXTENSION: &str = "{521415D9-36F7-43E2-AB2F-B90AF26B5E84}";

/// One section of a presentation.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SectionEntry {
    /// The section's name, empty when it has none.
    pub name: String,
    /// Its place in the section list, from 1.
    pub number: u32,
    /// Its slides' numbers.
    pub slides: Vec<u32>,
}

/// One section: its element without its slides, and its slides' ids in order.
#[derive(Clone, Debug)]
struct Section {
    /// The `p14:section` as read, its `p14:sldIdLst` emptied; a write puts `slides` back into it.
    element: Element,
    name: String,
    slides: Vec<u32>,
}

impl SectionEntry {
    /// The entry as JSON.
    #[must_use = "this only returns the value"]
    pub fn to_json(&self) -> Value {
        json!({ "number": self.number, "name": self.name, "slides": self.slides })
    }
}

impl Section {
    /// The section `element` is.
    fn from_element(element: &Element) -> Self {
        let mut emptied = element.clone();
        let mut slides = Vec::new();
        if let Some(list) = child_mut(&mut emptied, P14, "sldIdLst") {
            slides.extend(
                list.child_elements()
                    .filter(|held| is_named(held, P14, "sldId"))
                    .filter_map(slide_id),
            );
            list.children.clear();
        }
        Self {
            name: element
                .attribute(&Namespace::None, "name")
                .unwrap_or_default()
                .to_owned(),
            element: emptied,
            slides,
        }
    }

    /// The `p14:section` with its name and its slides.
    fn to_element(&self) -> Element {
        let mut written = self.element.clone();
        if written
            .attribute(&Namespace::None, "name")
            .unwrap_or_default()
            != self.name
        {
            set_attribute(&mut written, "", "", "name", &self.name);
        }
        if child(&written, P14, "sldIdLst").is_none() {
            let list = Element::new(qname(&written.name.prefix, "sldIdLst", P14));
            written.children.insert(0, Node::Element(list));
        }
        if let Some(list) = child_mut(&mut written, P14, "sldIdLst") {
            let prefix = list.name.prefix.to_string();
            list.children = self
                .slides
                .iter()
                .map(|slide| {
                    let mut held = Element::new(qname(&prefix, "sldId", P14));
                    held.attributes = vec![plain("id", slide.to_string())];
                    Node::Element(held)
                })
                .collect();
        }
        written
    }
}

/// Start a section called `name` at the slide `before`: it takes the slides from there to the end
/// of the section they were in, or to the last slide when the presentation has no sections.
///
/// # Errors
///
/// [`EditError::Slide`] for a number no slide has, and [`EditError::Batch`] for a slide that
/// already starts a section or has no id.
pub fn add(
    session: &mut Session<Pptx>,
    now: SystemTime,
    name: &str,
    before: u32,
) -> Result<(), EditError> {
    session.flush()?;
    entry(&all(session.file())?, before)?;
    let main = session.file().presentation_part().clone();
    let root = &session.read(&main)?.root;
    let ids = slide_ids(root);
    let first = ids
        .iter()
        .zip(1_u32..)
        .find(|(_, number)| *number == before)
        .and_then(|(id, _)| *id)
        .ok_or_else(|| {
            EditError::Batch(format!(
                "slide {before} has no id, and a section names its slides by id"
            ))
        })?;
    let prefix = list_place(root)
        .and_then(|loc| at(root, &loc))
        .map_or_else(|| "p14".to_owned(), |list| list.name.prefix.to_string());
    let held = read(root);
    let mut order: Vec<u32> = ids.into_iter().flatten().collect();
    let sections = if let Some(listed) = held {
        let mut settled = settle(listed, &order, &[]);
        let (index, section, place) = settled
            .iter_mut()
            .enumerate()
            .find_map(|(index, section)| {
                let place = section.slides.iter().position(|slide| *slide == first)?;
                Some((index, section, place))
            })
            .ok_or(EditError::Part(main))?;
        if place == 0 {
            return Err(EditError::Batch(format!(
                "slide {before} already starts the section {}; rename_section renames it",
                section.name
            )));
        }
        let rest = section.slides.split_off(place);
        settled.insert(index + 1, started(session, now, (&prefix, name), rest)?);
        settled
    } else {
        let place = order.iter().position(|slide| *slide == first);
        let rest = order.split_off(place.unwrap_or_default());
        let mut made = Vec::new();
        if !order.is_empty() {
            made.push(started(session, now, (&prefix, DEFAULT_NAME), order)?);
        }
        made.push(started(session, now, (&prefix, name), rest)?);
        made
    };
    store(session, sections)?;
    Ok(())
}

/// Add an empty section list to the presentation, in the `p:extLst` that ends it; its place.
fn add_list(presentation: &mut Element, class: ConformanceClass) -> Loc {
    let prefix = presentation.name.prefix.to_string();
    let index = presentation
        .children
        .iter()
        .position(|node| is_node(node, P, "extLst"))
        .unwrap_or_else(|| {
            let holder = Element::new(qname(&prefix, "extLst", P));
            presentation.children.push(Node::Element(holder));
            presentation.children.len() - 1
        });
    let mut list = Element::new(qname("p14", "sectionLst", P14));
    list.namespace_declarations.push(NamespaceDeclaration::new(
        "p14".to_owned(),
        uri_of(&Namespace::from_uri(P14), class),
    ));
    let mut extension = Element::new(qname(&prefix, "ext", P));
    extension.attributes = vec![plain("uri", SECTIONS_EXTENSION.to_owned())];
    extension.children = vec![Node::Element(list)];
    let mut place = 0;
    if let Some(holder) = at_mut(presentation, &[index]) {
        place = holder.children.len();
        holder.children.push(Node::Element(extension));
    }
    vec![index, place, 0]
}

/// The child `local` of `element` in the namespace `uri`, to change.
fn child_mut<'element>(
    element: &'element mut Element,
    uri: &str,
    local: &str,
) -> Option<&'element mut Element> {
    element.children.iter_mut().find_map(|node| {
        if let Node::Element(held) = node
            && is_named(held, uri, local)
        {
            Some(held)
        } else {
            None
        }
    })
}

/// Delete section `number`; its slides join the section before it, or the next one for the first.
///
/// # Errors
///
/// [`EditError::Section`] for a number no section has.
pub fn delete(session: &mut Session<Pptx>, number: u32) -> Result<(), EditError> {
    let mut sections = held(session)?;
    let index = index_of(&sections, number)?;
    let removed = sections.remove(index);
    if let Some(neighbour) = sections.get_mut(index.saturating_sub(1)) {
        let place = if index == 0 {
            0
        } else {
            neighbour.slides.len()
        };
        neighbour.slides.splice(place..place, removed.slides);
    }
    store(session, sections)?;
    Ok(())
}

/// Bring the section list of `presentation`, when it has one, in step with its slides after an
/// operation that added or moved the slides `moved`, or deleted one.
pub fn follow(presentation: &mut Element, moved: &[u32], class: ConformanceClass) {
    if let Some(sections) = read(presentation) {
        let settled = settle(sections, &order_of(presentation), moved);
        write(presentation, &settled, class);
    }
}

/// The sections of the session's presentation, none when it has no list.
fn held(session: &mut Session<Pptx>) -> Result<Vec<Section>, EditError> {
    let main = session.file().presentation_part().clone();
    Ok(read(&session.read(&main)?.root).unwrap_or_default())
}

/// The index in `sections` of section `number`, or [`EditError::Section`].
fn index_of(sections: &[Section], number: u32) -> Result<usize, EditError> {
    sections
        .iter()
        .zip(1_u32..)
        .position(|(_, held)| held == number)
        .ok_or(EditError::Section {
            count: sections.len(),
            number,
        })
}

/// Whether `node` is the element `local` in the namespace `uri`.
fn is_node(node: &Node, uri: &str, local: &str) -> bool {
    matches!(node, Node::Element(found) if is_named(found, uri, local))
}

/// Every section of `pptx`, in order, passing over the slides a section names that are gone.
pub fn list(pptx: &Pptx) -> Result<Vec<SectionEntry>, EditError> {
    let root = pptx.package().tree_at(pptx.presentation_part())?.root;
    let numbers: BTreeMap<u32, u32> = slide_ids(&root)
        .into_iter()
        .zip(1_u32..)
        .filter_map(|(id, number)| Some((id?, number)))
        .collect();
    Ok(read(&root)
        .unwrap_or_default()
        .into_iter()
        .zip(1_u32..)
        .map(|(section, number)| SectionEntry {
            name: section.name,
            number,
            slides: section
                .slides
                .iter()
                .filter_map(|slide| numbers.get(slide).copied())
                .collect(),
        })
        .collect())
}

/// The place of the `p14:sectionLst` of `presentation`.
fn list_place(presentation: &Element) -> Option<Loc> {
    let index = presentation
        .children
        .iter()
        .position(|node| is_node(node, P, "extLst"))?;
    at(presentation, &[index])?
        .children
        .iter()
        .enumerate()
        .find_map(|(place, node)| {
            let Node::Element(extension) = node else {
                return None;
            };
            let is_sections = is_named(extension, P, "ext")
                && extension
                    .attribute(&Namespace::None, "uri")
                    .is_some_and(|uri| uri.eq_ignore_ascii_case(SECTIONS_EXTENSION));
            let inner = extension
                .children
                .iter()
                .position(|held| is_node(held, P14, "sectionLst"))?;
            is_sections.then(|| vec![index, place, inner])
        })
}

/// Move section `number`, with its slides, after the section `after`, 0 for first; both numbers
/// are those before the move.
///
/// # Errors
///
/// [`EditError::Section`] for a number no section has.
pub fn move_section(session: &mut Session<Pptx>, number: u32, after: u32) -> Result<(), EditError> {
    let mut sections = held(session)?;
    let from = index_of(&sections, number)?;
    let to = if after == 0 {
        0
    } else {
        index_of(&sections, after)? + 1
    };
    if to == from || to == from + 1 {
        return Ok(());
    }
    let mut moved = sections.remove(from);
    mark(&mut moved.element);
    let slides = moved.slides.clone();
    sections.insert(if to > from { to - 1 } else { to }, moved);
    let settled = store(session, sections)?;
    let main = session.file().presentation_part().clone();
    order_slides(&mut session.tree(&main)?.root, &settled, &slides);
    Ok(())
}

/// The slide ids of the `p:sldIdLst` of `presentation`, in order.
fn order_of(presentation: &Element) -> Vec<u32> {
    slide_ids(presentation).into_iter().flatten().collect()
}

/// Put the `p:sldId` elements of `presentation` in the order `sections` give, and mark those of
/// the slides `moved`. An entry with no id stays after the one before it.
fn order_slides(presentation: &mut Element, sections: &[Section], moved: &[u32]) {
    let ranks: BTreeMap<u32, usize> = sections
        .iter()
        .flat_map(|section| &section.slides)
        .copied()
        .zip(0_usize..)
        .collect();
    let Some(list) = child_mut(presentation, P, "sldIdLst") else {
        return;
    };
    let mut rank = 0;
    let mut entries = Vec::new();
    for held in list.child_elements() {
        if !is_named(held, P, "sldId") {
            continue;
        }
        let id = slide_id(held);
        rank = id
            .and_then(|slide| ranks.get(&slide).copied())
            .unwrap_or(rank);
        let mut copy = held.clone();
        if id.is_some_and(|slide| moved.contains(&slide)) {
            mark(&mut copy);
        }
        entries.push((rank, copy));
    }
    entries.sort_by_key(|(place, _)| *place);
    let slots = list
        .children
        .iter_mut()
        .filter(|node| is_node(node, P, "sldId"));
    for (slot, (_, held)) in slots.zip(entries) {
        *slot = Node::Element(held);
    }
}

/// The attribute `name`, in no namespace.
fn plain(name: &str, value: String) -> Attribute {
    Attribute::new(QName::unprefixed(name, ""), value)
}

/// The sections of the presentation whose root is `presentation`; `None` when it has no list, or
/// one with no section in it.
fn read(presentation: &Element) -> Option<Vec<Section>> {
    let sections: Vec<Section> = at(presentation, &list_place(presentation)?)?
        .child_elements()
        .filter(|held| is_named(held, P14, "section"))
        .map(Section::from_element)
        .collect();
    (!sections.is_empty()).then_some(sections)
}

/// Name section `number` `name`.
///
/// # Errors
///
/// [`EditError::Section`] for a number no section has.
pub fn rename(session: &mut Session<Pptx>, number: u32, name: &str) -> Result<(), EditError> {
    let mut sections = held(session)?;
    let index = index_of(&sections, number)?;
    if let Some(section) = sections.get_mut(index) {
        name.clone_into(&mut section.name);
        mark(&mut section.element);
    }
    store(session, sections)?;
    Ok(())
}

/// Bring `sections` in step with `order`, the slide ids of `p:sldIdLst` after an operation; `moved`
/// are the slides the operation added or moved. A slide that is moved or in no section joins the
/// section of the slide before it, the first section when it is first, and a section its last slide
/// left is removed.
fn settle(sections: Vec<Section>, order: &[u32], moved: &[u32]) -> Vec<Section> {
    let had: Vec<bool> = sections
        .iter()
        .map(|section| !section.slides.is_empty())
        .collect();
    let mut owner: BTreeMap<u32, usize> = BTreeMap::new();
    for (index, section) in sections.iter().enumerate() {
        for slide in section.slides.iter().filter(|slide| !moved.contains(slide)) {
            owner.entry(*slide).or_insert(index);
        }
    }
    let mut settled: Vec<Section> = sections
        .into_iter()
        .map(|section| Section {
            slides: Vec::new(),
            ..section
        })
        .collect();
    let mut current = 0;
    for slide in order {
        current = owner.get(slide).copied().unwrap_or(current);
        if let Some(section) = settled.get_mut(current) {
            section.slides.push(*slide);
        }
    }
    settled
        .into_iter()
        .zip(had)
        .filter(|(section, had_slides)| !section.slides.is_empty() || !had_slides)
        .map(|(section, _)| section)
        .collect()
}

/// A new section called `name` of the slides `slides`, marked, its element written with `prefix`.
fn started(
    session: &mut Session<Pptx>,
    now: SystemTime,
    (prefix, name): (&str, &str),
    slides: Vec<u32>,
) -> Result<Section, EditError> {
    let first = slides.first().map_or_default(u32::to_string);
    let id = session.new_guid(now, &format!("{name}\n{first}"))?;
    let mut element = Element::new(qname(prefix, "section", P14));
    element.attributes = vec![plain("name", name.to_owned()), plain("id", id)];
    mark(&mut element);
    Ok(Section {
        element,
        name: name.to_owned(),
        slides,
    })
}

/// Write `sections`, settled, into the session's presentation; what was written.
fn store(session: &mut Session<Pptx>, sections: Vec<Section>) -> Result<Vec<Section>, EditError> {
    let class = session.class();
    let main: PartName = session.file().presentation_part().clone();
    let root = &mut session.tree(&main)?.root;
    let settled = settle(sections, &order_of(root), &[]);
    write(root, &settled, class);
    Ok(settled)
}

/// Write `sections` into the presentation's `p14:sectionLst`, made when there is none, and removed
/// with its `p:ext` when `sections` is empty.
fn write(presentation: &mut Element, sections: &[Section], class: ConformanceClass) {
    if sections.is_empty() {
        drop_extension(presentation, SECTIONS_EXTENSION);
        return;
    }
    let loc = list_place(presentation).unwrap_or_else(|| add_list(presentation, class));
    let Some(list) = at_mut(presentation, &loc) else {
        return;
    };
    let is_section = |node: &Node| is_node(node, P14, "section");
    let place = list.children.iter().position(is_section).unwrap_or(0);
    list.children.retain(|node| !is_section(node));
    let written = sections
        .iter()
        .map(|section| Node::Element(section.to_element()));
    list.children.splice(place..place, written);
}
