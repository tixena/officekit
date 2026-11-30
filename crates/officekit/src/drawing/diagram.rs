//! A `SmartArt` diagram's parts: from the relationships its graphic names (ECMA-376 Part 1,
//! section 21.4.2.22) to the drawing Office stores beside it (\[MS-ODRAWXML\], `dsp:drawing`).
//!
//! The graphic names the diagram's data part by `dgm:relIds`. The data part's extension list holds
//! a `dsp:dataModelExt` whose `relId` is the id of a relationship of the part that holds the
//! graphic, and that relationship targets the stored drawing.
//!
//! The same `dgm:relIds` names the diagram's four parts, which [`parts`] loads, and the data part's
//! flat lists of points and connections make the tree [`tree`] gives.

#[cfg(test)]
mod tests;

use crate::parts::{
    diagram_colors, diagram_data, diagram_layout_definition, diagram_persist_layout, diagram_style,
};
use alloc::collections::BTreeMap;
use officekit_markup::diagram::{
    ColorTransformDefinitions, ConnectionType, ConnectionTypeMember, DataModel,
    ExplicitRelationshipsToDiagramParts, LayoutDefinition, ModelIdentifier, Point, PointTypeMember,
    StyleDefinition, TextBody,
};
use officekit_markup::drawing::AnyElementContent;
use officekit_markup::office_drawing_2008_diagram::{self, Drawing};
use officekit_xml::element::Node as XmlNode;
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

/// The four parts of a diagram, each loaded or `None`, with the name of each part found.
#[derive(Debug)]
#[non_exhaustive]
pub struct Parts {
    /// The colours definition, the target of `r:cs`.
    pub colors: Option<ColorTransformDefinitions>,
    /// The name of the colours part.
    pub colors_name: Option<PartName>,
    /// The data model, the target of `r:dm`.
    pub data: Option<DataModel>,
    /// The name of the data part, which resolves the relationships of the data, such as a point's
    /// picture.
    pub data_name: Option<PartName>,
    /// The layout definition, the target of `r:lo`.
    pub layout: Option<LayoutDefinition>,
    /// The name of the layout part.
    pub layout_name: Option<PartName>,
    /// The style definition, the target of `r:qs`.
    pub style: Option<StyleDefinition>,
    /// The name of the style part.
    pub style_name: Option<PartName>,
}

type Loaded<T> = (Option<PartName>, Option<T>);

/// The kind of a point of a diagram's data (`ST_PtType`, ECMA-376 Part 1, section 21.4.7.51).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Kind {
    /// An assistant node, `asst`.
    Asst,
    /// The document point, `doc`, the root of the tree.
    Doc,
    /// A node, `node`: the type a point has when the attribute is absent, the schema's default.
    Node,
    /// The transition between a parent and a child, `parTrans`.
    ParTrans,
    /// A point of the layout Office already made, `pres`.
    Pres,
    /// The transition between a child and its next sibling, `sibTrans`.
    SibTrans,
    /// A type the schema does not list, kept as read by the point.
    Unknown,
}

/// A point of a diagram's data, placed in its [`Tree`].
#[derive(Debug)]
#[non_exhaustive]
pub struct Node<'data> {
    /// The indexes of the children, in `srcOrd` order; two with the same `srcOrd` keep the file's
    /// order.
    pub children: Vec<usize>,
    /// The point's kind.
    pub kind: Kind,
    /// The index of the parent, `None` for the root and for a point no `parOf` connection gives
    /// a parent.
    pub parent: Option<usize>,
    /// The index of the point that `parTransId` of the connection to the parent names, the
    /// transition between the parent and this node.
    pub parent_transition: Option<usize>,
    /// The `dgm:pt`.
    pub point: &'data Point,
    /// The index of the point that `sibTransId` of the connection to the parent names, the
    /// transition between this node and its next sibling.
    pub sibling_transition: Option<usize>,
}

/// The points of a diagram's data as the tree its `parOf` connections make (ECMA-376 Part 1,
/// sections 21.4.3.2 and 21.4.3.5). Every point is a node, at the index it has in the point list.
#[derive(Debug)]
#[non_exhaustive]
pub struct Tree<'data> {
    /// The nodes, one for each `dgm:pt`, in the file's order.
    pub nodes: Vec<Node<'data>>,
    /// The index of the first point of the type `doc`; `None` when the data has none.
    pub root: Option<usize>,
    /// The number of connections the tree left out because of bad data: a `parOf` connection
    /// whose `srcId` or `destId` is absent or names no point of the list, or that joins a point to
    /// itself; a connection that gives a point a second parent, where the first by the file's
    /// order is kept; and a connection that closes a cycle, cut where the walk from the root meets
    /// a point a second time.
    pub skipped: usize,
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
            let XmlNode::Element(element) = &**other else {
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

/// The four parts that `ids` names among the relationships of `holder`, each loaded or `None`
/// when `holder` has no such relationship or its target is not in the package.
///
/// # Errors
///
/// The errors of resolving the relationships of `holder`, and of the loader of a part that is
/// there and cannot be read.
pub fn parts(
    package: &Package,
    holder: &PartName,
    ids: &ExplicitRelationshipsToDiagramParts,
    options: OpenOptions,
) -> Result<Parts, PackageError> {
    let related = package.related(Some(holder))?;
    let (colors_name, colors) = load_part(
        package,
        &related,
        ids.cs.as_deref(),
        options,
        diagram_colors::load,
    )?;
    let (data_name, data) = load_part(
        package,
        &related,
        ids.dm.as_deref(),
        options,
        diagram_data::load,
    )?;
    let (layout_name, layout) = load_part(
        package,
        &related,
        ids.lo.as_deref(),
        options,
        diagram_layout_definition::load,
    )?;
    let (style_name, style) = load_part(
        package,
        &related,
        ids.qs.as_deref(),
        options,
        diagram_style::load,
    )?;
    Ok(Parts {
        colors,
        colors_name,
        data,
        data_name,
        layout,
        layout_name,
        style,
        style_name,
    })
}

fn load_part<T>(
    package: &Package,
    related: &[RelatedPart],
    id: Option<&str>,
    options: OpenOptions,
    load: fn(&Package, &PartName, OpenOptions) -> Result<T, PackageError>,
) -> Result<Loaded<T>, PackageError> {
    let Some(name) = id
        .and_then(|wanted| related.iter().find(|part| part.id == wanted))
        .and_then(part_of)
        .filter(|candidate| package.contains(candidate))
    else {
        return Ok((None, None));
    };
    let root = load(package, &name, options)?;
    Ok((Some(name), Some(root)))
}

/// The points of `data` as the tree its `parOf` connections make (ECMA-376 Part 1, sections
/// 21.4.3.2 and 21.4.3.5).
///
/// A connection of the type `parOf`, the type when the attribute is absent, makes the point
/// `srcId` names the parent of the point `destId` names. The types `presOf`, `presParOf` and
/// `unknownRelationship` make no edge. A `srcOrd` that is no unsigned integer sorts last.
#[must_use = "this only returns the value"]
pub fn tree(data: &DataModel) -> Tree<'_> {
    let mut nodes: Vec<Node<'_>> = data
        .point_list
        .point
        .iter()
        .map(|point| Node {
            children: Vec::new(),
            kind: kind_of(point),
            parent: None,
            parent_transition: None,
            point,
            sibling_transition: None,
        })
        .collect();
    let mut index: BTreeMap<String, usize> = BTreeMap::new();
    for (position, point) in data.point_list.point.iter().enumerate() {
        if let Some(key) = point.model_id.as_ref().and_then(identifier) {
            index.entry(key).or_insert(position);
        }
    }
    let lookup = |id: Option<&ModelIdentifier>| {
        let key = id.and_then(identifier)?;
        index.get(&key).copied()
    };
    let mut skipped = 0_usize;
    let mut ordered: Vec<(usize, u32, usize)> = Vec::new();
    let connections = data
        .connection_list
        .as_deref()
        .map_or(&[][..], |list| list.connection.as_slice());
    for connection in connections
        .iter()
        .filter(|connection| is_parent_of(connection.r#type.as_ref()))
    {
        let (Some(parent), Some(child)) = (
            lookup(connection.src_id.as_ref()),
            lookup(connection.dest_id.as_ref()),
        ) else {
            skipped += 1;
            continue;
        };
        let taken = nodes.get(child).is_none_or(|node| node.parent.is_some());
        if parent == child || taken {
            skipped += 1;
            continue;
        }
        let order = connection
            .src_ord
            .as_deref()
            .and_then(|text| text.trim().parse::<u32>().ok())
            .unwrap_or(u32::MAX);
        let parent_transition = lookup(connection.par_trans_id.as_ref());
        let sibling_transition = lookup(connection.sib_trans_id.as_ref());
        if let Some(node) = nodes.get_mut(child) {
            node.parent = Some(parent);
            node.parent_transition = parent_transition;
            node.sibling_transition = sibling_transition;
        }
        ordered.push((parent, order, child));
    }
    ordered.sort_by_key(|&(_, order, _)| order);
    for (parent, _, child) in ordered {
        if let Some(node) = nodes.get_mut(parent) {
            node.children.push(child);
        }
    }
    let root = nodes.iter().position(|node| node.kind == Kind::Doc);
    if let Some(start) = root {
        skipped += cut_cycles(&mut nodes, start);
    }
    Tree {
        nodes,
        root,
        skipped,
    }
}

/// Cut, from the tree under `start`, each child the walk meets a second time; the number cut.
fn cut_cycles(nodes: &mut [Node<'_>], start: usize) -> usize {
    let mut seen = vec![false; nodes.len()];
    if let Some(flag) = seen.get_mut(start) {
        *flag = true;
    }
    let mut cut = 0_usize;
    let mut stack = vec![start];
    while let Some(current) = stack.pop() {
        let children = nodes
            .get(current)
            .map_or_else(Vec::new, |node| node.children.clone());
        let mut kept = Vec::with_capacity(children.len());
        for child in children {
            let met = seen.get(child).copied().unwrap_or(true);
            if met {
                cut += 1;
                if let Some(node) = nodes.get_mut(child) {
                    node.parent = None;
                    node.parent_transition = None;
                    node.sibling_transition = None;
                }
            } else {
                if let Some(flag) = seen.get_mut(child) {
                    *flag = true;
                }
                kept.push(child);
                stack.push(child);
            }
        }
        if let Some(node) = nodes.get_mut(current) {
            node.children = kept;
        }
    }
    cut
}

fn is_parent_of(kind: Option<&ConnectionType>) -> bool {
    kind.is_none_or(|stated| {
        stated
            .value()
            .is_ok_and(|member| member == ConnectionTypeMember::ParOf)
    })
}

fn kind_of(point: &Point) -> Kind {
    let Some(stated) = &point.r#type else {
        return Kind::Node;
    };
    let Ok(member) = stated.value() else {
        return Kind::Unknown;
    };
    [
        (PointTypeMember::Asst, Kind::Asst),
        (PointTypeMember::Doc, Kind::Doc),
        (PointTypeMember::Node, Kind::Node),
        (PointTypeMember::ParTrans, Kind::ParTrans),
        (PointTypeMember::Pres, Kind::Pres),
        (PointTypeMember::SibTrans, Kind::SibTrans),
    ]
    .into_iter()
    .find_map(|(candidate, found)| (candidate == member).then_some(found))
    .unwrap_or(Kind::Unknown)
}

/// The key two spellings of one identifier share; `None` for a text that is no `ST_ModelId`.
fn identifier(id: &ModelIdentifier) -> Option<String> {
    id.value().ok().map(|member| member.to_string())
}

/// The point's text, its `dgm:t`.
#[must_use = "this only returns the value"]
pub fn text<'data>(node: &Node<'data>) -> Option<&'data TextBody> {
    node.point.text_body.as_deref()
}

/// The placeholder text of a point that is a placeholder; `None` for any other point.
///
/// ECMA-376 Part 1, section 21.4.3.4 says of `phldr` (Placeholder): "Indicates that the point is a
/// placeholder or sample item", an `xsd:boolean`, and of `phldrT` (Placeholder Text): "The text
/// used for display in the element if the placeholder flag is set to true. If this property is
/// not set then the default placeholder text is used." A placeholder with no `phldrT` gives the
/// empty text: the text to show is the application's default.
#[must_use = "this only returns the value"]
pub fn placeholder<'data>(node: &Node<'data>) -> Option<&'data str> {
    let set = node.point.property_set.as_deref()?;
    let flag = set.phldr.as_deref()?.trim();
    if flag != "true" && flag != "1" {
        return None;
    }
    Some(set.phldr_t.as_deref().unwrap_or_default())
}
