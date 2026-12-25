//! Reads as JSON: the top-level shapes of slides, and the children of any element.

use officekit_xml::element::{Element, Node};

use super::slides::{Listed, SlideRef, all, entry, shape_tree};
use crate::edit::address::Address;
use crate::edit::tree::{P, at, find, is_named};
use crate::edit::{EditError, Page, Read, json_blocks};
use crate::pptx::Pptx;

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

/// The top-level shapes of `slide`, or of the slides in `page`.
pub fn slides(pptx: &Pptx, slide: SlideRef, page: Page) -> Result<Read, EditError> {
    let listed = all(pptx)?;
    let chosen: Vec<&Listed> = match slide {
        SlideRef::All => listed.iter().skip(page.offset).take(page.limit).collect(),
        SlideRef::Number(number) => {
            let found = entry(&listed, number)?;
            found.held()?;
            vec![found]
        }
    };
    let mut blocks = Vec::new();
    for part in chosen.iter().filter_map(|found| found.part.as_ref()) {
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
