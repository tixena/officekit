//! Search over the text of the slides and their speaker notes.

use officekit_xml::element::Element;
use officekit_xml::packaging::part_name::PartName;
use serde_json::{Value, json};

use super::slides::{all, is_hidden, notes, shape_of};
use crate::edit::EditError;
use crate::edit::address::Address;
use crate::edit::text::{Match, Query, TextMarkup, matches, paragraphs};
use crate::edit::tree::{Loc, path_of};
use crate::pptx::Pptx;

/// One match in a presentation.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SlideMatch {
    /// The positions, the paragraph and the text; `hidden` says whether the slide is hidden.
    pub found: Match,
    /// The `p:sp` or `p:graphicFrame` that holds the match, on the slide or on its notes slide.
    pub shape: Address,
    /// The slide's number.
    pub slide: u32,
}

impl SlideMatch {
    /// The match as JSON: [`Match::to_json`] with the slide's number and the shape's address.
    #[must_use = "this only returns the value"]
    pub fn to_json(&self) -> Value {
        let mut value = self.found.to_json();
        if let Value::Object(object) = &mut value {
            object.insert("slide".to_owned(), json!(self.slide));
            object.insert("shape".to_owned(), self.shape.to_json());
        }
        value
    }
}

/// Every match of `query` in the slides of `pptx`, each slide's shapes before its notes.
pub fn search(pptx: &Pptx, query: &Query) -> Result<Vec<SlideMatch>, EditError> {
    let package = pptx.package();
    let mut found = Vec::new();
    for slide in all(pptx)? {
        let Some(part) = &slide.part else {
            continue;
        };
        let root = package.tree_at(part)?.root;
        let hidden = is_hidden(&root);
        let mut add = |source: (&PartName, &Element), places: &[Loc]| {
            for paragraph in places {
                for matched in in_paragraph(pptx, query, source, paragraph)? {
                    found.push(SlideMatch {
                        found: Match {
                            hidden,
                            ..matched.0
                        },
                        shape: matched.1,
                        slide: slide.number,
                    });
                }
            }
            Ok::<(), EditError>(())
        };
        add((part, &root), &paragraphs(TextMarkup::Drawing, &root))?;
        if let Some(spoken) = notes(package, part)? {
            add((&spoken.part, &spoken.root), &spoken.paragraphs)?;
        }
    }
    Ok(found)
}

/// The matches in one paragraph, each with the address of its shape: the paragraph's own when no
/// shape holds it.
fn in_paragraph(
    pptx: &Pptx,
    query: &Query,
    (part, root): (&PartName, &Element),
    paragraph: &[usize],
) -> Result<Vec<(Match, Address)>, EditError> {
    let class = pptx.conformance_class();
    let source = (part, root, class);
    let shape = shape_of(root, paragraph).unwrap_or(paragraph);
    Ok(matches(query, TextMarkup::Drawing, source, paragraph)?
        .into_iter()
        .map(|found| {
            let address = Address::new(part.clone(), path_of(root, shape, class));
            (found, address)
        })
        .collect())
}
