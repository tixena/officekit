//! A `SmartArt` diagram's parts: from the relationships its graphic names (ECMA-376 Part 1,
//! section 21.4.2.22) to the drawing Office stores beside it (\[MS-ODRAWXML\], `dsp:drawing`).
//!
//! The graphic names the diagram's data part by `dgm:relIds`. The data part's extension list holds
//! a `dsp:dataModelExt` whose `relId` is the id of a relationship of the part that holds the
//! graphic, and that relationship targets the stored drawing.

#[cfg(test)]
mod tests;

use crate::parts::{diagram_data, diagram_persist_layout};
use officekit_markup::diagram::{DataModel, ExplicitRelationshipsToDiagramParts};
use officekit_markup::drawing::AnyElementContent;
use officekit_markup::office_drawing_2008_diagram::{self, Drawing};
use officekit_xml::element::Node;
use officekit_xml::name::Namespace;
use officekit_xml::packaging::error::PackageError;
use officekit_xml::packaging::package::{OpenOptions, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelatedPart, Target};

const DIAGRAM_EXTENSIONS_NAMESPACE: &str =
    "http://schemas.microsoft.com/office/drawing/2008/diagram";

/// The drawing Office stores for a diagram, with the name of its part.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Stored {
    /// The stored drawing's typed root.
    pub drawing: Drawing,
    /// The name of the drawing's part, which resolves the relationships its own shapes use, such
    /// as a picture fill's `r:embed`.
    pub name: PartName,
}

/// The stored drawing of the diagram whose graphic, in the part `holder`, names `ids`; `None`
/// when the file holds none.
///
/// The data part is the target of the relationship `ids.dm` of `holder`. Its `dsp:dataModelExt`
/// gives, in `relId`, the id of the relationship of `holder` that targets the stored drawing.
/// \[MS-ODRAWXML\] says of `relId` only that it "specifies the identifier of the part that
/// contains the Diagram Drawing object"; it does not say whose relationships the id belongs to,
/// and files Office saved put it among those of the part that holds the graphic.
///
/// When the data part holds no `dsp:dataModelExt` with a `relId`, officekit's own rule is that
/// the stored drawing is the one relationship of `holder` of the diagram drawing type, when
/// `holder` has exactly one; with none or with several the result is `None`, since several
/// diagrams in one part cannot be told apart without the extension.
///
/// # Errors
///
/// The errors of the loaders of the data part and of the drawing part, and of resolving the
/// relationships of `holder`.
pub fn stored(
    package: &Package,
    holder: &PartName,
    ids: &ExplicitRelationshipsToDiagramParts,
    options: OpenOptions,
) -> Result<Option<Stored>, PackageError> {
    let Some(data_id) = ids.dm.as_deref() else {
        return Ok(None);
    };
    let related = package.related(Some(holder))?;
    let Some(data_name) = related
        .iter()
        .find(|part| part.id == data_id)
        .and_then(part_of)
        .filter(|name| package.contains(name))
    else {
        return Ok(None);
    };
    let data = diagram_data::load(package, &data_name, options)?;
    let target = drawing_relationship(&related, stated_id(&data).as_deref());
    let Some(name) = target
        .and_then(part_of)
        .filter(|name| package.contains(name))
    else {
        return Ok(None);
    };
    let drawing = diagram_persist_layout::load(package, &name, options)?;
    Ok(Some(Stored { drawing, name }))
}

/// The relationship of the stored drawing: the one `id` names, else the only one of the diagram
/// drawing type.
fn drawing_relationship<'related>(
    related: &'related [RelatedPart],
    id: Option<&str>,
) -> Option<&'related RelatedPart> {
    if let Some(stated) = id {
        return related.iter().find(|part| part.id == stated);
    }
    let mut drawings = related
        .iter()
        .filter(|part| diagram_persist_layout::RELATIONSHIP_TYPE.matches(&part.type_uri));
    let only = drawings.next();
    if drawings.next().is_some() {
        return None;
    }
    only
}

fn part_of(part: &RelatedPart) -> Option<PartName> {
    if let Target::Part(name) = &part.target {
        Some(name.clone())
    } else {
        None
    }
}

/// The `relId` of the first `dsp:dataModelExt` of the data part's extension list that has one.
fn stated_id(data: &DataModel) -> Option<String> {
    let namespace = Namespace::from_uri(DIAGRAM_EXTENSIONS_NAMESPACE);
    data.extension_list
        .as_deref()?
        .extension
        .iter()
        .flat_map(|extension| &extension.content)
        .find_map(|content| {
            let AnyElementContent::Other(other) = content else {
                return None;
            };
            let Node::Element(element) = &**other else {
                return None;
            };
            if &*element.name.local != "dataModelExt" || element.name.namespace != namespace {
                return None;
            }
            office_drawing_2008_diagram::read::data_model_ext(element)
                .rel_id
                .map(String::from)
        })
}
