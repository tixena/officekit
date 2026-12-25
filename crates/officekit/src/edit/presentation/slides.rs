//! The slides of a presentation by number, the parts they relate and the shapes they hold, and
//! the operations on whole slides: add, duplicate, delete and move.

use alloc::collections::BTreeMap;

use officekit_xml::conformance::ConformanceClass;
use officekit_xml::element::{Attribute, Element, Node};
use officekit_xml::name::{Namespace, QName};
use officekit_xml::packaging::package::Package;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelationshipType, Target};
use officekit_xml::parse::parse;

use super::outline::layout_name;
use super::sections;
use crate::edit::session::{Session, drop_bound_declarations, is_type};
use crate::edit::text::{TextMarkup, paragraphs};
use crate::edit::tree::{
    A, Loc, MC, P, R, at, at_mut, attribute, declare, find, holds_mark, is_named, is_on, locations,
    mark, qname, set_attribute, take_marks, uri_of,
};
use crate::edit::{EditError, standalone};
use crate::parts::slide;
use crate::pptx::Pptx;
use crate::validation::error::Step;

/// The `uri` of the `p:ext` that names a slide's modern comments part.
pub const COMMENTS_EXTENSION: &str = "{6950BFC3-D8DA-4A85-94F7-54DA5524770B}";

/// The lowest id a `p:sldId` may have.
const FIRST_SLIDE_ID: u64 = 256;

/// The types of the layout placeholders a new slide does not get.
const LEFT_OUT: [&str; 3] = ["dt", "ftr", "sldNum"];

/// The type of a slide's relationship to the media its audio or video plays.
const MEDIA: &str = "http://schemas.microsoft.com/office/2007/relationships/media";

/// The types of the relationships whose part a duplicate shares with its source.
const SHARED: [RelationshipType; 6] = [
    RelationshipType::AUDIO,
    RelationshipType::IMAGE,
    RelationshipType::NOTES_MASTER,
    RelationshipType::SLIDE,
    RelationshipType::SLIDE_LAYOUT,
    RelationshipType::VIDEO,
];

/// The properties a new shape tree starts with.
pub const TREE_PROPERTIES: &str =
    r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#;

/// What a duplicate does with a part its source relates.
#[derive(Clone, Copy, Debug)]
enum Carry {
    Copy,
    Drop,
    Share,
}

/// One slide, or every slide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SlideRef {
    /// Every slide, in the order of `p:sldIdLst`.
    All,
    /// The slide at this place in `p:sldIdLst`, from 1.
    Number(u32),
}

/// One entry of `p:sldIdLst`.
#[derive(Clone, Debug)]
pub struct Listed {
    pub number: u32,
    /// The slide part; `None` when the entry's relationship names no part of the package.
    pub part: Option<PartName>,
    pub relationship: String,
}

/// The speaker notes of a slide: the notes slide, and the text of its body placeholder.
#[derive(Debug)]
pub struct Notes {
    pub paragraphs: Vec<Loc>,
    pub part: PartName,
    pub root: Element,
}

impl Listed {
    /// The slide part, or [`EditError::SlidePart`].
    pub fn held(&self) -> Result<&PartName, EditError> {
        self.part.as_ref().ok_or_else(|| EditError::SlidePart {
            number: self.number,
            relationship: self.relationship.clone(),
        })
    }
}

/// Every slide of `pptx`, in order.
pub fn all(pptx: &Pptx) -> Result<Vec<Listed>, EditError> {
    let main = pptx.presentation_part();
    let presentation = pptx.package().tree_at(main)?;
    Ok(listed(pptx.package(), main, &presentation.root))
}

/// The place of the body placeholder of the notes slide `root`.
pub fn body_of_notes(root: &Element) -> Option<Loc> {
    locations(root)
        .into_iter()
        .find(|(_, element)| {
            is_named(element, P, "sp")
                && placeholder(element).is_some_and(|found| placeholder_type(found) == "body")
        })
        .map(|(loc, _)| loc)
}

/// The child `local` of `element` in the namespace `uri`.
pub fn child<'element>(
    element: &'element Element,
    uri: &str,
    local: &str,
) -> Option<&'element Element> {
    element
        .child_elements()
        .find(|found| is_named(found, uri, local))
}

/// The entry numbered `number`, or [`EditError::Slide`].
pub fn entry(listed: &[Listed], number: u32) -> Result<&Listed, EditError> {
    listed
        .iter()
        .find(|slide| slide.number == number)
        .ok_or(EditError::Slide {
            count: listed.len(),
            number,
        })
}

/// The id of the `p:sldId` or `p14:sldId` `held`.
pub fn slide_id(held: &Element) -> Option<u32> {
    held.attribute(&Namespace::None, "id")?.parse().ok()
}

/// The id of each entry of `p:sldIdLst` of `presentation`, in order; `None` for one with no id.
pub fn slide_ids(presentation: &Element) -> Vec<Option<u32>> {
    child(presentation, P, "sldIdLst")
        .into_iter()
        .flat_map(Element::child_elements)
        .filter(|held| is_named(held, P, "sldId"))
        .map(slide_id)
        .collect()
}

/// Whether the slide `root` is hidden.
pub fn is_hidden(root: &Element) -> bool {
    !is_on(root.attribute(&Namespace::None, "show"))
}

/// Every entry of `p:sldIdLst` of `main`, whose root is `presentation`, in order.
pub fn listed(package: &Package, main: &PartName, presentation: &Element) -> Vec<Listed> {
    list_entries(package, main, presentation, ("sldIdLst", "sldId"))
        .into_iter()
        .zip(1_u32..)
        .map(|((relationship, part), number)| Listed {
            number,
            part,
            relationship,
        })
        .collect()
}

/// The entries `item` of the child `list` of `root`, the root of the part `source`, in order: the
/// relationship id each has, empty when it has none, and the part of the package that names.
fn list_entries(
    package: &Package,
    source: &PartName,
    root: &Element,
    (list, item): (&str, &str),
) -> Vec<(String, Option<PartName>)> {
    let related = package.relationships_of(Some(source));
    child(root, P, list)
        .into_iter()
        .flat_map(Element::child_elements)
        .filter(|found| is_named(found, P, item))
        .map(|held| {
            let relationship = attribute(held, R, "id").unwrap_or_default().to_owned();
            let part = related
                .iter()
                .flatten()
                .find(|found| found.id == relationship)
                .and_then(|found| match &found.target {
                    Target::Part(name) => Some(name),
                    Target::External(_) | _ => None,
                })
                .filter(|name| package.contains(name))
                .cloned();
            (relationship, part)
        })
        .collect()
}

/// The places under `root` of the [`members`] of the element at `holder`.
pub fn member_places(root: &Element, holder: &[usize]) -> Vec<Loc> {
    let mut found = Vec::new();
    for (index, node) in at(root, holder)
        .map_or_default(|element| element.children.as_slice())
        .iter()
        .enumerate()
    {
        let Node::Element(member) = node else {
            continue;
        };
        let place = [holder, &[index]].concat();
        if !is_named(member, MC, "AlternateContent") {
            found.push(place);
            continue;
        }
        for (branch, inner) in member.children.iter().enumerate() {
            if matches!(inner, Node::Element(choice) if is_named(choice, MC, "Choice")) {
                found.extend(member_places(root, &[&*place, &[branch]].concat()));
            }
        }
    }
    found
}

/// The elements `holder` holds, each `mc:AlternateContent` standing for what its choices hold.
pub fn members(holder: &Element) -> Vec<&Element> {
    let mut found = Vec::new();
    for member in holder.child_elements() {
        if is_named(member, MC, "AlternateContent") {
            for choice in member.child_elements() {
                if is_named(choice, MC, "Choice") {
                    found.extend(members(choice));
                }
            }
        } else {
            found.push(member);
        }
    }
    found
}

/// The [`members`] of `holder` and of every group under it, in the order of the tree.
pub fn members_of_groups(holder: &Element) -> Vec<&Element> {
    let mut found = Vec::new();
    for member in members(holder) {
        found.push(member);
        if is_named(member, P, "grpSp") {
            found.extend(members_of_groups(member));
        }
    }
    found
}

/// The speaker notes of `slide`; `None` when it relates no notes slide.
pub fn notes(package: &Package, slide: &PartName) -> Result<Option<Notes>, EditError> {
    let Some(part) = related(package, slide, &RelationshipType::NOTES_SLIDE) else {
        return Ok(None);
    };
    let root = package.tree_at(&part)?.root;
    let body = paragraphs(TextMarkup::Drawing, &root)
        .into_iter()
        .filter(|paragraph| {
            shape_of(&root, paragraph)
                .and_then(|shape| placeholder(at(&root, shape)?))
                .is_some_and(|found| placeholder_type(found) == "body")
        })
        .collect();
    Ok(Some(Notes {
        paragraphs: body,
        part,
        root,
    }))
}

/// The `p:ph` of the `p:sp` `shape`.
pub fn placeholder(shape: &Element) -> Option<&Element> {
    child(child(child(shape, P, "nvSpPr")?, P, "nvPr")?, P, "ph")
}

/// The `type` of a `p:ph`, `obj` when it writes none.
pub fn placeholder_type(placeholder: &Element) -> &str {
    placeholder
        .attribute(&Namespace::None, "type")
        .unwrap_or("obj")
}

/// The part of the package `source` relates with `kind`, passing over a target that is no valid
/// part name.
pub fn related(package: &Package, source: &PartName, kind: &RelationshipType) -> Option<PartName> {
    package
        .relationships_of(Some(source))
        .into_iter()
        .flatten()
        .filter(|found| is_type(&found.type_uri, kind))
        .find_map(|found| match found.target {
            Target::Part(name) => package.contains(&name).then_some(name),
            Target::External(_) | _ => None,
        })
}

/// The place of the `p:sp` or `p:graphicFrame` that holds the element at `loc` under `root`.
pub fn shape_of<'loc>(root: &Element, loc: &'loc [usize]) -> Option<&'loc [usize]> {
    (0..loc.len())
        .rev()
        .map(|length| &loc[..length])
        .find(|prefix| {
            at(root, prefix).is_some_and(|element| {
                is_named(element, P, "sp") || is_named(element, P, "graphicFrame")
            })
        })
}

/// The place of the shape tree of the slide, layout or master `root`.
pub fn shape_tree(root: &Element) -> Option<Loc> {
    find(
        root,
        &[
            Step::new("p", P, &root.name.local, 1),
            Step::new("p", P, "cSld", 1),
            Step::new("p", P, "spTree", 1),
        ],
    )
}

/// The root `p:{local}` of a part of `class`, holding `content`.
pub fn sheet(local: &str, class: ConformanceClass, content: &str) -> Result<Element, EditError> {
    let [drawing, presentation, relationships] =
        [A, P, R].map(|uri| uri_of(&Namespace::from_uri(uri), class));
    let xml = format!(
        r#"<p:{local} xmlns:a="{drawing}" xmlns:r="{relationships}" xmlns:p="{presentation}">{content}</p:{local}>"#
    );
    parse(xml.as_bytes())
        .map(|document| document.root)
        .map_err(|error| EditError::Markdown(error.to_string()))
}

/// The id a new shape under `root` takes, one above the highest.
pub fn next_shape_id(root: &Element) -> usize {
    locations(root)
        .iter()
        .filter(|(_, element)| is_named(element, P, "cNvPr"))
        .filter_map(|(_, element)| element.attribute(&Namespace::None, "id")?.parse().ok())
        .fold(1_usize, usize::max)
        + 1
}

/// Add the shape `content`, markup in the prefixes of [`sheet`], as the last of the shape tree of
/// `part`; its place.
///
/// # Errors
///
/// [`EditError::Part`] when the part has no shape tree, and the errors of reading it.
pub fn add_shape(
    session: &mut Session<Pptx>,
    part: &PartName,
    content: &str,
) -> Result<Loc, EditError> {
    let holder = sheet("sld", session.class(), content)?;
    let missing = || EditError::Part(part.clone());
    let target = &mut session.tree(part)?.root;
    let mut loc = shape_tree(target).ok_or_else(missing)?;
    let mut added = Vec::new();
    for node in holder.children {
        if let Node::Element(mut shape) = node {
            shape
                .namespace_declarations
                .clone_from(&holder.namespace_declarations);
            drop_bound_declarations(target, &loc, &mut shape);
            added.push(Node::Element(shape));
        }
    }
    let tree = at_mut(target, &loc).ok_or_else(missing)?;
    let place = tree
        .children
        .iter()
        .position(|node| is_node(node, "extLst"))
        .unwrap_or(tree.children.len());
    tree.children.splice(place..place, added);
    loc.push(place);
    Ok(loc)
}

/// Whether `node` is the element `local` in the `p` namespace.
fn is_node(node: &Node, local: &str) -> bool {
    matches!(node, Node::Element(found) if is_named(found, P, local))
}

/// Refuse with [`EditError::Slide`] a place `after` no slide of `listed` has; 0 is the first.
fn check_after(listed: &[Listed], after: u32) -> Result<(), EditError> {
    if after > 0 {
        entry(listed, after)?;
    }
    Ok(())
}

/// Add a slide after the slide `after`, 0 for first, from the layout called `layout`. It
/// gets an empty copy of each placeholder of the layout, except the date, the footer and the slide
/// number.
///
/// # Errors
///
/// [`EditError::Slide`] for an `after` no slide has, [`EditError::Layout`] for a name no layout
/// has, and the errors of reading and storing the parts.
pub fn add_slide(session: &mut Session<Pptx>, layout: &str, after: u32) -> Result<(), EditError> {
    session.flush()?;
    check_after(&all(session.file())?, after)?;
    let source = layout_called(session.file(), layout)?;
    let class = session.class();
    let root = slide_from(&session.file().package().tree_at(&source)?.root, class)?;
    let (part, relationship) = add_slide_part(session, root)?;
    session.file_mut().package_mut().relate(
        Some(&part),
        &source,
        RelationshipType::SLIDE_LAYOUT.in_class(class),
    )?;
    list_slide(session, &part, relationship, after)
}

/// Add a slide part with the root `root`, related from the presentation; its name and its
/// relationship's id.
fn add_slide_part(
    session: &mut Session<Pptx>,
    root: Element,
) -> Result<(PartName, String), EditError> {
    let main = session.file().presentation_part().clone();
    session.add_numbered_part(
        &main,
        &slide::RELATIONSHIP_TYPE,
        slide::CONTENT_TYPE,
        "/ppt/slides/slide{}.xml",
        root,
    )
}

/// The layout called `wanted`, whatever its case: the first in the order of the masters, then of
/// each master's layouts.
fn layout_called(pptx: &Pptx, wanted: &str) -> Result<PartName, EditError> {
    let package = pptx.package();
    let held = |source: &PartName, list: (&str, &str)| -> Result<Vec<PartName>, EditError> {
        let root = package.tree_at(source)?.root;
        Ok(list_entries(package, source, &root, list)
            .into_iter()
            .filter_map(|(_, part)| part)
            .collect())
    };
    let mut names = Vec::new();
    for master in held(pptx.presentation_part(), ("sldMasterIdLst", "sldMasterId"))? {
        for layout in held(&master, ("sldLayoutIdLst", "sldLayoutId"))? {
            let name = layout_name(&package.tree_at(&layout)?.root);
            if name.to_lowercase() == wanted.to_lowercase() {
                return Ok(layout);
            }
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    Err(EditError::Layout {
        name: wanted.to_owned(),
        names,
    })
}

/// The places of the `p:sp` with a `p:ph` under the shape tree or group at `holder`.
fn placeholder_places(root: &Element, holder: &[usize]) -> Vec<Loc> {
    let mut found = Vec::new();
    for place in member_places(root, holder) {
        let Some(member) = at(root, &place) else {
            continue;
        };
        if is_named(member, P, "grpSp") {
            found.extend(placeholder_places(root, &place));
        } else if is_named(member, P, "sp") && placeholder(member).is_some() {
            found.push(place);
        } else {
            // A shape of the layout's own, which shows through on its slides.
        }
    }
    found
}

/// The root of a slide of `class` from the layout `layout`.
fn slide_from(layout: &Element, class: ConformanceClass) -> Result<Element, EditError> {
    let places: Vec<Loc> = shape_tree(layout)
        .map_or_default(|tree| placeholder_places(layout, &tree))
        .into_iter()
        .filter(|place| {
            at(layout, place)
                .and_then(placeholder)
                .is_some_and(|found| !LEFT_OUT.contains(&placeholder_type(found)))
        })
        .collect();
    let shapes: Vec<String> = (2_usize..)
        .take(places.len())
        .map(|id| {
            format!(
                r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name=""/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p/></p:txBody></p:sp>"#
            )
        })
        .collect();
    let mut root = sheet(
        "sld",
        class,
        &format!(
            "<p:cSld><p:spTree>{TREE_PROPERTIES}{}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>",
            shapes.concat()
        ),
    )?;
    let written: Vec<Loc> = shape_tree(&root)
        .map_or_default(|tree| member_places(&root, &tree))
        .into_iter()
        .filter(|place| at(&root, place).is_some_and(|member| is_named(member, P, "sp")))
        .collect();
    for (place, target) in places.iter().zip(written) {
        let nested = |path: &[&str]| copy_under(layout, place, path, &root);
        let name = nested(&["nvSpPr", "cNvPr"])
            .and_then(|found| Some(found.attribute(&Namespace::None, "name")?.to_owned()))
            .unwrap_or_default();
        let locks = nested(&["nvSpPr", "cNvSpPr"])
            .unwrap_or_else(|| Element::new(qname("p", "cNvSpPr", P)));
        let mut own = Element::new(qname("p", "nvPr", P));
        own.children
            .extend(nested(&["nvSpPr", "nvPr", "ph"]).map(Node::Element));
        if let Some(properties) = at_mut(&mut root, &[&*target, &[0]].concat()) {
            if let Some(Node::Element(identity)) = properties.children.first_mut() {
                set_attribute(identity, "", "", "name", &name);
            }
            properties.children.extend([locks, own].map(Node::Element));
        }
    }
    Ok(root)
}

/// A copy of the `p:` element `path` leads to from the element at `loc` under `root`, without the
/// batch's marks, declaring what it needs under the root `target`.
fn copy_under(root: &Element, loc: &[usize], path: &[&str], target: &Element) -> Option<Element> {
    let mut place = loc.to_vec();
    for local in path {
        let index = at(root, &place)?
            .children
            .iter()
            .position(|node| is_node(node, local))?;
        place.push(index);
    }
    let mut copy = standalone(root, &place, at(root, &place)?);
    take_marks(&mut copy);
    drop_bound_declarations(target, &[], &mut copy);
    Some(copy)
}

/// List the slide `part`, which the presentation relates with `relationship`, after the slide
/// `after`, and mark its entry and its root.
fn list_slide(
    session: &mut Session<Pptx>,
    part: &PartName,
    relationship: String,
    after: u32,
) -> Result<(), EditError> {
    mark(&mut session.tree(part)?.root);
    let class = session.class();
    let main = session.file().presentation_part().clone();
    let presentation = &mut session.tree(&main)?.root;
    let prefix = declare(presentation, "r", R, class);
    let index = slide_list(presentation);
    let list = at_mut(presentation, &[index]).ok_or(EditError::Part(main))?;
    let id = list
        .child_elements()
        .filter(|held| is_named(held, P, "sldId"))
        .filter_map(|held| held.attribute(&Namespace::None, "id")?.parse::<u64>().ok())
        .max()
        .map_or(FIRST_SLIDE_ID, |highest| {
            highest.saturating_add(1).max(FIRST_SLIDE_ID)
        });
    let mut held = Element::new(qname(&list.name.prefix, "sldId", P));
    held.attributes = vec![
        Attribute::new(QName::unprefixed("id", ""), id.to_string()),
        Attribute::new(qname(&prefix, "id", R), relationship),
    ];
    mark(&mut held);
    let place = place_after(list, after);
    list.children.insert(place, Node::Element(held));
    sections::follow(presentation, u32::try_from(id).ok().as_slice(), class);
    Ok(())
}

/// The index of the `p:sldIdLst` of `presentation`, added where the schema orders it when there is
/// none.
fn slide_list(presentation: &mut Element) -> usize {
    let children = &presentation.children;
    if let Some(index) = children.iter().position(|node| is_node(node, "sldIdLst")) {
        return index;
    }
    let place = children
        .iter()
        .rposition(|node| {
            ["sldMasterIdLst", "notesMasterIdLst", "handoutMasterIdLst"]
                .iter()
                .any(|local| is_node(node, local))
        })
        .map_or(0, |index| index + 1);
    let list = Element::new(qname(&presentation.name.prefix, "sldIdLst", P));
    presentation.children.insert(place, Node::Element(list));
    place
}

/// The index right after the entry numbered `number` in the `p:sldIdLst` `list`; 0 for number 0.
fn place_after(list: &Element, number: u32) -> usize {
    list.children
        .iter()
        .enumerate()
        .filter(|(_, node)| is_node(node, "sldId"))
        .zip(1_u32..)
        .find(|(_, held)| *held == number)
        .map_or(0, |((index, _), _)| index + 1)
}

/// Move the entry of slide `number` so that it is number `to`, in the section of the slide then
/// before it. A slide moved to its own number stays in its section.
///
/// # Errors
///
/// [`EditError::Slide`] for a number no slide has, and [`EditError::SlidePart`] for a slide that
/// has no part.
pub fn move_slide(session: &mut Session<Pptx>, number: u32, to: u32) -> Result<(), EditError> {
    session.flush()?;
    let listed = all(session.file())?;
    entry(&listed, number)?.held()?;
    entry(&listed, to)?;
    let class = session.class();
    let main = session.file().presentation_part().clone();
    let presentation = &mut session.tree(&main)?.root;
    let index = slide_list(presentation);
    let list = at_mut(presentation, &[index]).ok_or(EditError::Part(main))?;
    let mut moved = list.children.remove(place_after(list, number) - 1);
    let id = if let Node::Element(held) = &mut moved {
        mark(held);
        slide_id(held).filter(|_| number != to)
    } else {
        None
    };
    let place = place_after(list, to - 1);
    list.children.insert(place, moved);
    sections::follow(presentation, id.as_slice(), class);
    Ok(())
}

/// Delete slide `number`: its entry, its part, what names it, and the parts only it related, its
/// notes and its comments among them.
///
/// # Errors
///
/// [`EditError::Slide`] for a number no slide has, [`EditError::SlidePart`] for a slide that has no
/// part, and the errors of reading and storing the parts.
pub fn delete_slide(session: &mut Session<Pptx>, number: u32) -> Result<(), EditError> {
    session.flush()?;
    let listed = all(session.file())?;
    let part = entry(&listed, number)?.held()?;
    drop_references(session, part)?;
    let class = session.class();
    let main = session.file().presentation_part().clone();
    sections::follow(&mut session.tree(&main)?.root, &[], class);
    session.remove_part(part)
}

/// Remove from every part that relates the slide `part` the elements that name it: the entries of
/// the slide list, of the custom shows and of the outline view, and the links that jump to it.
fn drop_references(session: &mut Session<Pptx>, part: &PartName) -> Result<(), EditError> {
    let folded = part.folded();
    let package = session.file().package();
    let mut sources = package.part_names()?;
    sources.retain(|source| source.folded() != folded);
    let related: Vec<(PartName, Vec<String>)> = sources
        .into_iter()
        .map(|source| {
            let ids = package
                .relationships_of(Some(&source))
                .into_iter()
                .flatten()
                .filter(
                    |held| matches!(&held.target, Target::Part(name) if name.folded() == folded),
                )
                .map(|held| held.id)
                .collect();
            (source, ids)
        })
        .collect();
    for (source, ids) in related {
        if ids.is_empty() {
            continue;
        }
        let places: Vec<Loc> = locations(&session.read(&source)?.root)
            .into_iter()
            .filter(|(_, element)| {
                is_reference(element)
                    && attribute(element, R, "id").is_some_and(|id| ids.iter().any(|own| own == id))
            })
            .map(|(loc, _)| loc)
            .collect();
        if !places.is_empty() {
            remove_places(&mut session.tree(&source)?.root, &places);
        }
    }
    Ok(())
}

/// Whether `element` is one that names a slide by its relationship.
fn is_reference(element: &Element) -> bool {
    ["sldId", "sld"]
        .iter()
        .any(|local| is_named(element, P, local))
        || ["hlinkClick", "hlinkMouseOver", "hlinkHover"]
            .iter()
            .any(|local| is_named(element, A, local))
}

/// Remove the elements at `places`, which are in document order, under `root`.
pub fn remove_places(root: &mut Element, places: &[Loc]) {
    for loc in places.iter().rev() {
        if let Some((index, parent)) = loc.split_last()
            && let Some(holder) = at_mut(root, parent)
        {
            holder.children.remove(*index);
        }
    }
}

/// Add a copy of slide `number` after the slide `after`, 0 for first, with its own copy of its
/// notes slide and of every other part that belongs to one slide, and no comments.
///
/// # Errors
///
/// [`EditError::Slide`] for a number no slide has, [`EditError::SlidePart`] for a slide that has no
/// part, and the errors of reading and storing the parts.
pub fn duplicate_slide(
    session: &mut Session<Pptx>,
    number: u32,
    after: u32,
) -> Result<(), EditError> {
    session.flush()?;
    let listed = all(session.file())?;
    let source = entry(&listed, number)?.held()?;
    check_after(&listed, after)?;
    let mut root = session.file().package().tree_at(source)?.root;
    take_marks(&mut root);
    drop_comments_extension(&mut root);
    let (copy, relationship) = add_slide_part(session, root)?;
    carry_parts(session, source, &copy)?;
    list_slide(session, &copy, relationship, after)
}

/// Remove from the slide `root` the extension that names its modern comments part, and the
/// `p:extLst` it leaves empty.
pub fn drop_comments_extension(root: &mut Element) {
    drop_extension(root, COMMENTS_EXTENSION);
}

/// Remove from the part `root` each `p:ext` of the `uri` `wanted`, and the `p:extLst` it leaves
/// empty.
pub fn drop_extension(root: &mut Element, wanted: &str) {
    let places: Vec<Loc> = locations(root)
        .into_iter()
        .filter(|(_, element)| {
            is_named(element, P, "ext")
                && element
                    .attribute(&Namespace::None, "uri")
                    .is_some_and(|uri| uri.eq_ignore_ascii_case(wanted))
        })
        .map(|(loc, _)| loc)
        .collect();
    remove_places(root, &places);
    let mut emptied: Vec<Loc> = places
        .iter()
        .filter_map(|loc| Some(loc.split_last()?.1.to_vec()))
        .filter(|list| at(root, list).is_some_and(|held| held.child_elements().next().is_none()))
        .collect();
    emptied.dedup();
    remove_places(root, &emptied);
}

/// What a duplicate does with a part its source relates with the type `kind`.
fn carry(kind: &str) -> Carry {
    let is_one_of = |known: &[RelationshipType]| known.iter().any(|one| is_type(kind, one));
    if is_one_of(&[
        RelationshipType::COMMENTS,
        RelationshipType::POWER_POINT_COMMENT,
    ]) {
        Carry::Drop
    } else if kind == MEDIA || is_one_of(&SHARED) {
        Carry::Share
    } else {
        Carry::Copy
    }
}

/// Give the slide `copy` the relationships of the slide `source`, under their ids: to the same
/// target, or to a copy of a part that belongs to one slide, whose own relationships are carried
/// the same way.
fn carry_parts(
    session: &mut Session<Pptx>,
    source: &PartName,
    copy: &PartName,
) -> Result<(), EditError> {
    let mut copies = BTreeMap::from([(source.folded(), copy.clone())]);
    let mut pending = vec![(source.clone(), copy.clone())];
    while let Some((from, to)) = pending.pop() {
        for held in session.file().package().related(Some(&from))? {
            let target = match held.target {
                Target::Part(name) => {
                    let known = copies.get(&name.folded()).cloned();
                    let part = match (known, carry(&held.type_uri)) {
                        (Some(own), _) => own,
                        (None, Carry::Drop) => continue,
                        (None, Carry::Copy) if session.file().package().contains(&name) => {
                            let own = copy_part(session, &name)?;
                            copies.insert(name.folded(), own.clone());
                            pending.push((name, own.clone()));
                            own
                        }
                        (None, Carry::Copy | Carry::Share) => name,
                    };
                    Target::Part(part)
                }
                external @ (Target::External(_) | _) => external,
            };
            session.file_mut().package_mut().add_relationship(
                Some(&to),
                &held.id,
                &target,
                &held.type_uri,
            )?;
        }
    }
    Ok(())
}

/// Store the bytes of `part` again, without the batch's marks, under the first free number of its
/// name; the copy's name.
fn copy_part(session: &mut Session<Pptx>, part: &PartName) -> Result<PartName, EditError> {
    let package = session.file().package();
    let bytes = package.part_bytes(part)?;
    let content_type = package
        .content_type(part)
        .unwrap_or("application/octet-stream")
        .to_owned();
    let copy = package.free_part_name(&numbered_template(part))?;
    session
        .file_mut()
        .package_mut()
        .set_part_bytes(&copy, &content_type, &bytes)?;
    if holds_mark(&bytes) {
        take_marks(&mut session.tree(&copy)?.root);
    }
    Ok(copy)
}

/// The name of `part` with `{}` in place of the digits its file name ends with.
fn numbered_template(part: &PartName) -> String {
    let name = part.as_str();
    let stop = name
        .rfind('.')
        .filter(|&dot| dot > part.directory().len())
        .unwrap_or(name.len());
    let (stem, extension) = name.split_at(stop);
    let bare = stem.trim_end_matches(|character: char| character.is_ascii_digit());
    // The digits of a percent-encoded character are not a number.
    let is_encoded = bare.rfind('%').is_some_and(|sign| bare.len() - sign < 3);
    let kept = if is_encoded { stem } else { bare };
    format!("{kept}{{}}{extension}")
}
