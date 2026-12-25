//! Reads: the top-level shapes of slides and the children of any element as JSON, and the shapes
//! and speaker notes of slides as markdown.

use core::{mem, ptr};

use officekit_xml::element::{Element, Node};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::RelationshipType;

use super::PresentationMarkdown;
use super::markdown::{ancestors, shown};
use super::outline::{placeholder_title, position, topmost_text};
use super::slides::{
    Listed, SlideRef, all, body_of_notes, entry, member_places, related, shape_tree,
};
use crate::edit::address::Address;
use crate::edit::tree::{A, Loc, P, at, find, is_named, path_of, qname};
use crate::edit::{EditError, Page, Read, json_blocks};
use crate::pptx::Pptx;

/// The entries of `listed` that `slide` names, or that are in `page` for every slide.
fn chosen(listed: &[Listed], slide: SlideRef, page: Page) -> Result<Vec<&Listed>, EditError> {
    match slide {
        SlideRef::All => Ok(listed.iter().skip(page.offset).take(page.limit).collect()),
        SlideRef::Number(number) => {
            let found = entry(listed, number)?;
            found.held()?;
            Ok(vec![found])
        }
    }
}

/// The child elements of the element `address` names, in `page`.
pub fn element(pptx: &Pptx, address: &Address, page: Page) -> Result<Read, EditError> {
    let absent = || EditError::NotFound(address.clone());
    if !pptx.package().contains(&address.part) {
        return Err(absent());
    }
    let root = pptx.package().tree_at(&address.part)?.root;
    let loc = find(&root, &address.path).ok_or_else(absent)?;
    let children = places(at(&root, &loc).ok_or_else(absent)?, |_| true);
    let chosen: Vec<usize> = children
        .iter()
        .copied()
        .skip(page.offset)
        .take(page.limit)
        .collect();
    let source = (&address.part, &root, pptx.conformance_class());
    Ok(Read {
        blocks: json_blocks(source, &loc, &chosen),
        total: children.len(),
    })
}

/// Whether `child`, of a shape tree, is a shape: anything but the tree's properties and
/// extensions.
fn is_shape(child: &Element) -> bool {
    !["nvGrpSpPr", "grpSpPr", "extLst"]
        .iter()
        .any(|local| is_named(child, P, local))
}

/// The shape `title`, a copy that stands on its own, as a heading holds it: one paragraph with no
/// properties, a space for each paragraph end and line break, and no bold or italic of its own.
fn heading(mut title: Element) -> Element {
    for node in &mut title.children {
        let Node::Element(body) = node else {
            continue;
        };
        if !is_named(body, P, "txBody") {
            continue;
        }
        let mut line: Option<Element> = None;
        for held in mem::take(&mut body.children) {
            let Node::Element(mut paragraph) = held else {
                continue;
            };
            if !is_named(&paragraph, A, "p") {
                continue;
            }
            let space = {
                let mut content = Element::new(qname(&paragraph.name.prefix, "t", A));
                content.children.push(Node::Text(" ".to_owned()));
                let mut run = Element::new(qname(&paragraph.name.prefix, "r", A));
                run.children.push(Node::Element(content));
                Node::Element(run)
            };
            let pieces: Vec<Node> = mem::take(&mut paragraph.children)
                .into_iter()
                .filter_map(|piece| heading_piece(piece, &space))
                .collect();
            if let Some(first) = &mut line {
                first.children.push(space);
                first.children.extend(pieces);
            } else {
                paragraph.children = pieces;
                line = Some(paragraph);
            }
        }
        body.children.extend(line.map(Node::Element));
    }
    title
}

/// What `piece`, a node of an `a:p`, is in a heading: a run or field with no bold or italic,
/// `space` for a line break, and nothing for the rest.
fn heading_piece(piece: Node, space: &Node) -> Option<Node> {
    let Node::Element(mut run) = piece else {
        return None;
    };
    if is_named(&run, A, "br") {
        return Some(space.clone());
    }
    if !is_named(&run, A, "r") && !is_named(&run, A, "fld") {
        return None;
    }
    for node in &mut run.children {
        if let Node::Element(properties) = node
            && is_named(properties, A, "rPr")
        {
            properties
                .attributes
                .retain(|attribute| !matches!(&*attribute.name.local, "b" | "i"));
        }
    }
    Some(Node::Element(run))
}

/// `text`, the markdown of one line, as the text of a heading: a last word of `#` alone, which
/// would close the heading, is escaped.
fn heading_text(text: &str) -> String {
    let words = text.trim_end_matches('#');
    if words.len() < text.len() && (words.is_empty() || words.ends_with(' ')) {
        format!("{words}\\{}", &text[words.len()..])
    } else {
        text.to_owned()
    }
}

/// The text shapes, tables and pictures of `slide`, or of the slides in `page`, in reading order,
/// each as markdown, the title as a heading; after each slide's, its speaker notes.
pub fn markdown<M>(
    pptx: &Pptx,
    converter: &M,
    slide: SlideRef,
    page: Page,
) -> Result<Read, EditError>
where
    M: PresentationMarkdown,
{
    let listed = all(pptx)?;
    let mut blocks = Vec::new();
    for part in chosen(&listed, slide, page)?
        .iter()
        .filter_map(|found| found.part.as_ref())
    {
        blocks.extend(slide_markdown(pptx, converter, part)?);
        blocks.extend(notes_markdown(pptx, converter, part)?);
    }
    Ok(Read {
        blocks,
        total: listed.len(),
    })
}

/// The speaker notes of the slide `slide` under a `Notes` heading; `None` when they hold no text.
fn notes_markdown<M>(
    pptx: &Pptx,
    converter: &M,
    slide: &PartName,
) -> Result<Option<(Address, String)>, EditError>
where
    M: PresentationMarkdown,
{
    let package = pptx.package();
    let Some(part) = related(package, slide, &RelationshipType::NOTES_SLIDE) else {
        return Ok(None);
    };
    let root = package.tree_at(&part)?.root;
    let above = ancestors(package, &part, &root)?;
    let Some((loc, body)) =
        body_of_notes(&root).and_then(|loc| Some((loc.clone(), shown(&root, &loc, &above)?)))
    else {
        return Ok(None);
    };
    let path = path_of(&root, &loc, pptx.conformance_class());
    Ok(converter
        .read(pptx, &part, &[body])?
        .into_iter()
        .find(|text| !text.is_empty())
        .map(|text| (Address::new(part, path), format!("## Notes\n\n{text}"))))
}

/// The places of the child elements of `holder` that `wanted` takes.
fn places(holder: &Element, wanted: impl Fn(&Element) -> bool) -> Vec<usize> {
    holder
        .children
        .iter()
        .enumerate()
        .filter(|(_, node)| matches!(node, Node::Element(child) if wanted(child)))
        .map(|(index, _)| index)
        .collect()
}

/// The places of the shapes under the element at `holder`, top to bottom, then left to right. A
/// group stands at its own place, its shapes in the same order; a shape with no place comes last.
fn reading_order(root: &Element, holder: &[usize], above: &[&Element]) -> Vec<Loc> {
    let mut places: Vec<Loc> = member_places(root, holder)
        .into_iter()
        .filter(|loc| at(root, loc).is_some_and(is_shape))
        .collect();
    places.sort_by_cached_key(|loc| {
        let place = at(root, loc).and_then(|member| position(member, above));
        (place.is_none(), place)
    });
    places
        .into_iter()
        .flat_map(|loc| {
            if at(root, &loc).is_some_and(|member| is_named(member, P, "grpSp")) {
                reading_order(root, &loc, above)
            } else {
                vec![loc]
            }
        })
        .collect()
}

/// The shapes of the slide part `part` in reading order, each with its address and its markdown,
/// passing over those that give none.
fn slide_markdown<M>(
    pptx: &Pptx,
    converter: &M,
    part: &PartName,
) -> Result<Vec<(Address, String)>, EditError>
where
    M: PresentationMarkdown,
{
    let root = pptx.package().tree_at(part)?.root;
    let above = ancestors(pptx.package(), part, &root)?;
    let places: Vec<&Element> = above.iter().collect();
    let Some(holder) = shape_tree(&root) else {
        return Ok(Vec::new());
    };
    let title = at(&root, &holder)
        .and_then(|tree| placeholder_title(tree).or_else(|| topmost_text(tree, &places)));
    let mut found = Vec::new();
    let mut shapes = Vec::new();
    for loc in reading_order(&root, &holder, &places) {
        let is_title = title
            .zip(at(&root, &loc))
            .is_some_and(|(wanted, shape)| ptr::eq(wanted, shape));
        if let Some(copy) = shown(&root, &loc, &above) {
            shapes.push(if is_title { heading(copy) } else { copy });
            found.push((loc, is_title));
        }
    }
    let class = pptx.conformance_class();
    Ok(found
        .into_iter()
        .zip(converter.read(pptx, part, &shapes)?)
        .filter(|(_, text)| !text.is_empty())
        .map(|((loc, is_title), text)| {
            let address = Address::new(part.clone(), path_of(&root, &loc, class));
            let written = if is_title {
                format!("# {}", heading_text(&text))
            } else {
                text
            };
            (address, written)
        })
        .collect())
}

/// The top-level shapes of `slide`, or of the slides in `page`.
pub fn slides(pptx: &Pptx, slide: SlideRef, page: Page) -> Result<Read, EditError> {
    let listed = all(pptx)?;
    let mut blocks = Vec::new();
    for part in chosen(&listed, slide, page)?
        .iter()
        .filter_map(|found| found.part.as_ref())
    {
        let root = pptx.package().tree_at(part)?.root;
        if let Some(loc) = shape_tree(&root)
            && let Some(tree) = at(&root, &loc)
        {
            let source = (part, &root, pptx.conformance_class());
            blocks.extend(json_blocks(source, &loc, &places(tree, is_shape)));
        }
    }
    Ok(Read {
        blocks,
        total: listed.len(),
    })
}
