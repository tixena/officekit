//! The equation in a `DrawingML` text (the `a14:m` element of the 2010 drawing extension), as the
//! typed math nodes of ECMA-376 Part 1, section 22.1.

#[cfg(test)]
mod tests;

use officekit_markup::Read as _;
use officekit_markup::drawing::{TextParagraphs, TextParagraphsContent, TextRunProperties};
use officekit_markup::math::{
    self, ControlPropertiesContent, OfficeMath, OfficeMathParagraph, RunContent,
};
use officekit_xml::element::{Element, Node};
use officekit_xml::mc::is_mc;
use officekit_xml::name::Namespace;

const DRAWING: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const DRAWING_2010: &str = "http://schemas.microsoft.com/office/drawing/2010/main";
const MATH: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";

/// The equation of an `a14:m` element.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Equation {
    /// An `m:oMath`.
    Inline(OfficeMath),
    /// An `m:oMathPara`.
    Paragraph(OfficeMathParagraph),
}

/// The equation `item` holds: the content of its `a14:m`, found directly or in the choice of an
/// alternate content block that requires the extension.
#[must_use = "this only returns the value"]
pub fn equation(item: &TextParagraphsContent) -> Option<Equation> {
    if let TextParagraphsContent::M(held) = item {
        return equation_among(
            held.unknown
                .iter()
                .flat_map(|unknown| unknown.children.iter().map(|extra| &extra.node)),
        );
    }
    let TextParagraphsContent::Other(node) = item else {
        return None;
    };
    block_equation(node)
}

/// Each equation of the paragraph `paragraph`, in document order.
///
/// These are the equations its content items hold and those of kept `mc:AlternateContent` blocks
/// the reader keeps among the paragraph's unknown children, each at the place its `after` names
/// among the items.
#[must_use = "this only returns the value"]
pub fn equations(paragraph: &TextParagraphs) -> Vec<Equation> {
    let extras = paragraph
        .unknown
        .iter()
        .flat_map(|unknown| unknown.children.iter())
        .collect::<Vec<_>>();
    let mut found = Vec::new();
    let mut next = 0;
    for (index, item) in paragraph.content.iter().enumerate() {
        while let Some(extra) = extras.get(next).filter(|extra| extra.after <= index) {
            found.extend(block_equation(&extra.node));
            next += 1;
        }
        found.extend(equation(item));
    }
    for extra in extras.iter().skip(next) {
        found.extend(block_equation(&extra.node));
    }
    found
}

fn block_equation(node: &Node) -> Option<Equation> {
    let Node::Element(block) = node else {
        return None;
    };
    if !is_alternate_content(block) {
        return None;
    }
    let held = block
        .child_elements()
        .find(|choice| requires_extension(block, choice))?
        .child_elements()
        .find(|held| named(held, DRAWING_2010, "m"))?;
    equation_among(held.children.iter())
}

/// The `a:rPr` of a math run.
///
/// The schema data of the Open XML SDK declares `m:rPr`, `w:rPr` and the content among the
/// children of `m:r` (`CT_R`) and no `a:rPr`, so a read keeps the element as an `Other` item of the
/// run's content, or among its unknown children.
#[must_use = "this only returns the value"]
pub fn run_properties(run: &math::Run) -> Option<TextRunProperties> {
    let held = run.content.iter().filter_map(|item| {
        if let RunContent::Other(node) = item {
            Some(&**node)
        } else {
            None
        }
    });
    properties_among(
        held.chain(
            run.unknown
                .iter()
                .flat_map(|unknown| unknown.children.iter().map(|extra| &extra.node)),
        ),
    )
}

/// The `a:rPr` of the control properties of a math object (`m:ctrlPr`), which a `DrawingML` text
/// writes where a Word file writes `w:rPr`.
#[must_use = "this only returns the value"]
pub fn control_properties(properties: &math::ControlProperties) -> Option<TextRunProperties> {
    let held = match properties.content.as_deref() {
        Some(ControlPropertiesContent::Other(node)) => Some(&**node),
        _ => None,
    };
    properties_among(
        held.into_iter().chain(
            properties
                .unknown
                .iter()
                .flat_map(|unknown| unknown.children.iter().map(|extra| &extra.node)),
        ),
    )
}

fn equation_among<'node>(nodes: impl Iterator<Item = &'node Node>) -> Option<Equation> {
    nodes.filter_map(as_element).find_map(|element| {
        if named(element, MATH, "oMathPara") {
            Some(Equation::Paragraph(OfficeMathParagraph::read(element)))
        } else if named(element, MATH, "oMath") {
            Some(Equation::Inline(OfficeMath::read(element)))
        } else {
            None
        }
    })
}

fn properties_among<'node>(nodes: impl Iterator<Item = &'node Node>) -> Option<TextRunProperties> {
    nodes
        .filter_map(as_element)
        .find(|element| named(element, DRAWING, "rPr"))
        .map(TextRunProperties::read)
}

const fn as_element(node: &Node) -> Option<&Element> {
    if let Node::Element(element) = node {
        Some(element)
    } else {
        None
    }
}

fn named(element: &Element, uri: &str, local: &str) -> bool {
    &*element.name.local == local && element.name.namespace == Namespace::from_uri(uri)
}

fn is_alternate_content(element: &Element) -> bool {
    is_mc(&element.name.namespace) && &*element.name.local == "AlternateContent"
}

/// Whether `choice` of `block` names, in its `Requires`, a prefix bound to the 2010 drawing
/// namespace: by the choice's declarations, else the block's, else, for a prefix declared above
/// the block, by the choice's own `a14:m` child written with that prefix.
fn requires_extension(block: &Element, choice: &Element) -> bool {
    if !(is_mc(&choice.name.namespace) && &*choice.name.local == "Choice") {
        return false;
    }
    let extension = Namespace::from_uri(DRAWING_2010);
    let Some(requires) = choice.attribute(&Namespace::None, "Requires") else {
        return false;
    };
    requires.split_whitespace().any(|prefix| {
        [choice, block]
            .into_iter()
            .flat_map(|element| &element.namespace_declarations)
            .find(|declaration| declaration.prefix == prefix)
            .map_or_else(
                || {
                    choice
                        .child_elements()
                        .any(|held| named(held, DRAWING_2010, "m") && &*held.name.prefix == prefix)
                },
                |declaration| Namespace::from_uri(&declaration.uri) == extension,
            )
    })
}
