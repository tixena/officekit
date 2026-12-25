//! The slides of a presentation by number, the parts they relate, and the shapes they hold.

use officekit_xml::element::{Element, Node};
use officekit_xml::name::Namespace;
use officekit_xml::packaging::package::Package;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelationshipType, Target};

use crate::edit::EditError;
use crate::edit::session::is_type;
use crate::edit::text::{TextMarkup, paragraphs};
use crate::edit::tree::{Loc, MC, P, R, at, attribute, find, is_named, is_on, locations};
use crate::pptx::Pptx;
use crate::validation::error::Step;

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

/// Whether the slide `root` is hidden.
pub fn is_hidden(root: &Element) -> bool {
    !is_on(root.attribute(&Namespace::None, "show"))
}

/// Every entry of `p:sldIdLst` of `main`, whose root is `presentation`, in order.
pub fn listed(package: &Package, main: &PartName, presentation: &Element) -> Vec<Listed> {
    let related = package.relationships_of(Some(main));
    child(presentation, P, "sldIdLst")
        .into_iter()
        .flat_map(Element::child_elements)
        .filter(|found| is_named(found, P, "sldId"))
        .zip(1_u32..)
        .map(|(slide, number)| {
            let relationship = attribute(slide, R, "id").unwrap_or_default().to_owned();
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
            Listed {
                number,
                part,
                relationship,
            }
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
