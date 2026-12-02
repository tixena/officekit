//! A `SmartArt` diagram's parts: from the relationships its graphic names (ECMA-376 Part 1,
//! section 21.4.2.22) to the drawing Office stores beside it (\[MS-ODRAWXML\], `dsp:drawing`).
//!
//! The graphic names the diagram's data part by `dgm:relIds`. The data part's extension list holds
//! a `dsp:dataModelExt` whose `relId` is the id of a relationship of the part that holds the
//! graphic, and that relationship targets the stored drawing.
//!
//! The same `dgm:relIds` names the diagram's four parts, which [`parts`] loads, and the data part's
//! flat lists of points and connections make the tree [`tree`] gives. Over that tree, [`chosen`]
//! gives the points a layout definition's chain of axes chooses, and [`value`] and [`holds`] the
//! result of its tests.
//!
//! A shape's style label joins the style part and the colours part: [`look`] gives the label's
//! look for one of its shapes, with the colour [`spread`] gives that shape from each list.

mod constraint;
mod select;
#[cfg(test)]
mod tests;

use super::color::{Rgba, between, color};
use super::shape::Formats;
use crate::parts::{
    diagram_colors, diagram_data, diagram_layout_definition, diagram_persist_layout, diagram_style,
};
use alloc::collections::BTreeMap;
pub use constraint::{ConstraintAttributes, RuleAttributes};
use officekit_markup::common_simple_types::HexadecimalColorValue;
use officekit_markup::diagram::{
    ColorApplicationMethodType, ColorApplicationMethodTypeMember, ColorTransformDefinitions,
    ConnectionType, ConnectionTypeMember, DataModel, EffectColorList,
    ExplicitRelationshipsToDiagramParts, FillColorList, LayoutDefinition, LineColorList,
    ModelIdentifier, Point, PointTypeMember, PropertySet, PropertySetCustomizedValue,
    PropertySetCustomizedValueMember, Scene3d, ShapeStyle, Sp3d, StyleDefinition, StyleLabel,
    TextBody, TextEffectColorList, TextFillColorList, TextLineColorList, TextProperties,
};
use officekit_markup::drawing::{
    Alpha, AnyElementContent, ColorContent, ColorTransformContent, PositiveFixedPercentage,
    RGBColorModelHexVariant,
};
use officekit_markup::office_drawing_2008_diagram::{self, Drawing};
use officekit_xml::element::Node as XmlNode;
use officekit_xml::name::Namespace;
use officekit_xml::packaging::error::PackageError;
use officekit_xml::packaging::package::{OpenOptions, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelatedPart, Target};
pub use select::{Context, Selector, Value, Variables, chosen, holds, value};

/// Implements [`Colors`] for each `CT_Colors` node given.
macro_rules! colors {
    ($($list:ty),+ $(,)?) => {$(
        impl Colors for $list {
            fn colors(&self) -> &[ColorContent] {
                &self.content
            }

            fn method(&self) -> Option<&ColorApplicationMethodType> {
                self.meth.as_ref()
            }
        }
    )+};
}

const EMU_PER_POINT: f64 = 12_700.0;
const ANGLE_UNITS_PER_DEGREE: f64 = 60_000.0;
const PERCENT_THOUSANDTHS_PER_UNIT: f64 = 100_000.0;

const DIAGRAM_EXTENSIONS_NAMESPACE: &str =
    "http://schemas.microsoft.com/office/drawing/2008/diagram";

/// One of the six lists of colours of a colours part's style label, each of the schema type
/// `CT_Colors` (ECMA-376 Part 1, sections 21.4.4.7 to 21.4.4.9 and 21.4.4.12 to 21.4.4.14).
pub trait Colors {
    /// The list's colours, in the file's order.
    fn colors(&self) -> &[ColorContent];
    /// The list's `meth`, how its colours go over the shapes that carry its label.
    fn method(&self) -> Option<&ColorApplicationMethodType>;
}

colors!(
    EffectColorList,
    FillColorList,
    LineColorList,
    TextEffectColorList,
    TextFillColorList,
    TextLineColorList,
);

/// The look of a diagram's style label for one of the shapes that carry it: the style part's
/// label, with the colours part's colours for that shape (ECMA-376 Part 1, sections 21.4.4.10 and
/// 21.4.5.10).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Look {
    /// The label's `dgm:sp3d`, the shape's 3-D body.
    pub body: Option<Sp3d>,
    /// The label's `dgm:scene3d`.
    pub scene: Option<Scene3d>,
    /// The label's `dgm:style`, each of its four references with the colour the colours part
    /// gives the shape in place of its own; with no `dgm:style`, references that name nothing.
    pub style: ShapeStyle,
    /// The label's `dgm:txPr`.
    pub text: Option<TextProperties>,
    /// The colour the label's `txEffectClrLst` gives the shape.
    pub text_effect: Option<Rgba>,
    /// The colour the label's `txLinClrLst` gives the shape.
    pub text_line: Option<Rgba>,
}

/// The colour each list of a colours part's style label gives one shape.
#[derive(Default)]
struct Picked {
    effect: Option<Rgba>,
    fill: Option<Rgba>,
    font: Option<Rgba>,
    line: Option<Rgba>,
    text_effect: Option<Rgba>,
    text_line: Option<Rgba>,
}

impl Picked {
    /// The colours `lists` gives the shape at `index` of `count`.
    fn of(lists: &StyleLabel, index: usize, count: usize, formats: Formats<'_>) -> Self {
        Self {
            effect: given(lists.effect_color_list.as_deref(), index, count, formats),
            fill: given(lists.fill_color_list.as_deref(), index, count, formats),
            font: given(lists.text_fill_color_list.as_deref(), index, count, formats),
            line: given(lists.line_color_list.as_deref(), index, count, formats),
            text_effect: given(
                lists.text_effect_color_list.as_deref(),
                index,
                count,
                formats,
            ),
            text_line: given(lists.text_line_color_list.as_deref(), index, count, formats),
        }
    }
}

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
    /// order is kept; and a connection that closes a cycle. Every cycle is cut, at the connection
    /// that leads back to a point a walk has met. The walks start from the root, then from each
    /// point with no parent, then from each point of a cycle left, in the data's order.
    pub skipped: usize,
}

/// The values a presentation point's `dgm:prSet` customizes (ECMA-376 Part 1, section 21.4.3.4):
/// fractions, lengths in points, an angle in degrees and flags.
///
/// Each number is `None` when its attribute is absent or no value of its type. The flags are false
/// when absent or unreadable.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Customized {
    angle: Option<f64>,
    flip_horizontal: bool,
    flip_vertical: bool,
    height: Option<f64>,
    linear_factor_neighbor_x: Option<f64>,
    linear_factor_neighbor_y: Option<f64>,
    linear_factor_x: Option<f64>,
    linear_factor_y: Option<f64>,
    radial_scale_increment: Option<f64>,
    radial_scale_radius: Option<f64>,
    scale_x: Option<f64>,
    scale_y: Option<f64>,
    text_changed: bool,
    width: Option<f64>,
}

impl Customized {
    /// `custAng`, the rotation, in degrees. The standard names no unit for this `xsd:int`; the
    /// unit is `DrawingML`'s angle, 60000ths of a degree (section 20.1.10.3).
    #[must_use = "this only returns the value"]
    pub const fn angle(&self) -> Option<f64> {
        self.angle
    }

    /// `custFlipHor`, whether the shape is flipped horizontally.
    #[must_use = "this only returns the value"]
    pub const fn flip_horizontal(&self) -> bool {
        self.flip_horizontal
    }

    /// `custFlipVert`, whether the shape is flipped vertically.
    #[must_use = "this only returns the value"]
    pub const fn flip_vertical(&self) -> bool {
        self.flip_vertical
    }

    /// `custSzY`, the height override, in points. The standard names no unit for this `xsd:int`;
    /// the unit is `DrawingML`'s length, the EMU (section 20.1.10.16), 12700 to a point.
    #[must_use = "this only returns the value"]
    pub const fn height(&self) -> Option<f64> {
        self.height
    }

    /// `custLinFactNeighborX`, as a fraction, 1.0 being 100 %.
    #[must_use = "this only returns the value"]
    pub const fn linear_factor_neighbor_x(&self) -> Option<f64> {
        self.linear_factor_neighbor_x
    }

    /// `custLinFactNeighborY`, as a fraction, 1.0 being 100 %.
    #[must_use = "this only returns the value"]
    pub const fn linear_factor_neighbor_y(&self) -> Option<f64> {
        self.linear_factor_neighbor_y
    }

    /// `custLinFactX`, as a fraction, 1.0 being 100 %.
    #[must_use = "this only returns the value"]
    pub const fn linear_factor_x(&self) -> Option<f64> {
        self.linear_factor_x
    }

    /// `custLinFactY`, as a fraction, 1.0 being 100 %.
    #[must_use = "this only returns the value"]
    pub const fn linear_factor_y(&self) -> Option<f64> {
        self.linear_factor_y
    }

    /// `custRadScaleInc`, as a fraction, 1.0 being 100 %.
    #[must_use = "this only returns the value"]
    pub const fn radial_scale_increment(&self) -> Option<f64> {
        self.radial_scale_increment
    }

    /// `custRadScaleRad`, as a fraction, 1.0 being 100 %.
    #[must_use = "this only returns the value"]
    pub const fn radial_scale_radius(&self) -> Option<f64> {
        self.radial_scale_radius
    }

    /// `custScaleX`, as a fraction, 1.0 being 100 %.
    #[must_use = "this only returns the value"]
    pub const fn scale_x(&self) -> Option<f64> {
        self.scale_x
    }

    /// `custScaleY`, as a fraction, 1.0 being 100 %.
    #[must_use = "this only returns the value"]
    pub const fn scale_y(&self) -> Option<f64> {
        self.scale_y
    }

    /// `custT`, whether the shape's text is changed.
    #[must_use = "this only returns the value"]
    pub const fn text_changed(&self) -> bool {
        self.text_changed
    }

    /// `custSzX`, the width override, in points, in the unit [`Self::height`] states.
    #[must_use = "this only returns the value"]
    pub const fn width(&self) -> Option<f64> {
        self.width
    }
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
    let mut seen = vec![false; nodes.len()];
    if let Some(start) = root {
        skipped += cut_cycles(&mut nodes, start, &mut seen);
    }
    for start in 0..nodes.len() {
        let unmet = seen.get(start).is_some_and(|flag| !flag);
        if unmet && nodes.get(start).is_some_and(|node| node.parent.is_none()) {
            skipped += cut_cycles(&mut nodes, start, &mut seen);
        }
    }
    for start in 0..nodes.len() {
        let unmet = seen.get(start).is_some_and(|flag| !flag);
        if unmet && on_cycle(&nodes, start) {
            skipped += cut_cycles(&mut nodes, start, &mut seen);
        }
    }
    Tree {
        nodes,
        root,
        skipped,
    }
}

/// Whether the parents of `start`, followed upward, lead back to `start`.
fn on_cycle(nodes: &[Node<'_>], start: usize) -> bool {
    let mut current = start;
    for _ in 0..nodes.len() {
        let Some(parent) = nodes.get(current).and_then(|node| node.parent) else {
            return false;
        };
        if parent == start {
            return true;
        }
        current = parent;
    }
    false
}

/// Cut, from the tree under `start`, each child the walk meets a second time, marking what it
/// meets in `seen`; the number cut.
fn cut_cycles(nodes: &mut [Node<'_>], start: usize, seen: &mut [bool]) -> usize {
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

/// The look of the style label `label` for the shape at `index` of the `count` shapes that carry
/// it (ECMA-376 Part 1, sections 21.4.4.10 and 21.4.5.10).
///
/// It is the style part's references, each with the colours part's colour for that shape. The
/// style part's label gives the shape style, the scene, the body and the text properties. The
/// colours part's label of the same name gives, through [`spread`] with `formats`, the colour of
/// `fillClrLst` to the fill reference, of `linClrLst` to the line reference, of `effectClrLst` to
/// the effect reference and of `txFillClrLst` to the font reference, each in place of the colour
/// the style part wrote there and as the plain `a:srgbClr` a theme's format takes for `phClr`, so
/// [`super::shape::fill`] and [`super::shape::line`] resolve the style as any shape's. A list
/// that is absent or gives no colour leaves the style part's own colour in its reference.
///
/// `None` when the style part has no label of that name. A label the colours part does not have
/// leaves every reference as the style part wrote it; sections 21.4.4.10 and 21.4.5.10 state
/// nothing of a label one part lacks. Of two labels of one name, the first in the file's order is
/// taken. Nothing is resolved against the theme's styles.
#[must_use = "this only returns the value"]
pub fn look(
    style: &StyleDefinition,
    colors: &ColorTransformDefinitions,
    label: &str,
    index: usize,
    count: usize,
    formats: Formats<'_>,
) -> Option<Look> {
    let named = style
        .style_label_style_label
        .iter()
        .find(|found| found.name.as_deref() == Some(label))?;
    let picked = colors
        .style_label
        .iter()
        .find(|found| found.name.as_deref() == Some(label))
        .map_or_default(|lists| Picked::of(lists, index, count, formats));
    let mut shape_style = named.shape_style.as_deref().cloned().unwrap_or_default();
    recolor(&mut shape_style.effect_reference.content, picked.effect);
    recolor(&mut shape_style.fill_reference.content, picked.fill);
    recolor(&mut shape_style.font_reference.content, picked.font);
    recolor(&mut shape_style.line_reference.content, picked.line);
    Some(Look {
        body: named.sp3d.as_deref().cloned(),
        scene: named.scene3d.as_deref().cloned(),
        style: shape_style,
        text: named.text_properties.as_deref().cloned(),
        text_effect: picked.text_effect,
        text_line: picked.text_line,
    })
}

/// The colour `list`, when there is one, gives the shape at `index` of `count`.
fn given<L>(list: Option<&L>, index: usize, count: usize, formats: Formats<'_>) -> Option<Rgba>
where
    L: Colors + ?Sized,
{
    spread(list?, index, count, formats)
}

/// `slot` holding `color` as an `a:srgbClr`, when there is a colour; else as it was.
fn recolor(slot: &mut Option<Box<ColorContent>>, color: Option<Rgba>) {
    if let Some(found) = color {
        *slot = Some(Box::new(plain(found)));
    }
}

/// `color` as an `a:srgbClr`, with an `a:alpha` when it is not opaque.
fn plain(color: Rgba) -> ColorContent {
    let mut hex = RGBColorModelHexVariant::default();
    hex.val = Some(HexadecimalColorValue::from(format!(
        "{:02X}{:02X}{:02X}",
        color.red, color.green, color.blue
    )));
    if color.opacity < 100_000 {
        let mut alpha = Alpha::default();
        alpha.val = Some(PositiveFixedPercentage::from(color.opacity.to_string()));
        hex.content.push(ColorTransformContent::from(alpha));
    }
    ColorContent::from(hex)
}

/// The colour `list` gives, by its `meth`, the shape at `index`, from 0, of the `count` shapes
/// that carry its label.
///
/// `None` when the list holds no colour, when `index` is not below `count`, or when `formats` gives
/// no colour for one the shape needs. Each colour of the list is worked out with its own changes,
/// such as a tint, a shade or an opacity, and the theme's colours in `formats`, as
/// [`super::shape::fill`] works out a colour; a colour between two of the list is worked out on the
/// two worked-out colours, and the result is a plain colour. A list of one colour gives it for
/// every shape. `meth` is `span` when it is absent or no member, the schema's default:
/// `<xsd:attribute name="meth" type="ST_ClrAppMethod" use="optional" default="span"/>`
/// (`CT_Colors`).
///
/// - `repeat`: "The colors will apply from A through B to A through B if A through B were the
///   colors present." The standard shows this in a picture only; the numbers are what files
///   saved by Office show: the shape at `index` takes the list's colour at `index` modulo the
///   list's length.
/// - `span`: "The colors will interpolate from A to B across the entire diagram if A and B were
///   the colors present." The standard shows this in a picture only; the numbers are what files
///   saved by Office show: the shape at `index` lies `index / (count - 1)` of the way along the
///   list, its first shape at the first colour and its last at the last, and one shape takes the
///   first. Between two colours of the list a shape takes the colour that share of the way from
///   one to the other in hue, saturation, luminance and opacity, the hue moving from one hue to
///   the other as each lies from 0 to 360 degrees, never across 0.
/// - `cycle`: "The colors will apply from A to B to A if A and B were the colors present." The
///   standard shows this in a picture only, and no file saved by Office that was read uses it, so
///   the rule is the standard's example, A on the first and the last shape and B between: the
///   list's colours and then the same back to the first, spread as `span` spreads a list.
///
/// `hueDir` changes nothing: \[MS-OI29500\] section 2.1.1630 states "Office ignores the hueDir
/// attribute", and the hue moves as `span` says whichever it states.
#[must_use = "this only returns the value"]
pub fn spread<L>(list: &L, index: usize, count: usize, formats: Formats<'_>) -> Option<Rgba>
where
    L: Colors + ?Sized,
{
    let colors = list.colors();
    let length = colors.len();
    if length == 0 || index >= count {
        return None;
    }
    let worked_out = |at: usize| color(colors.get(at)?, formats.colors, None);
    let method = list
        .method()
        .and_then(|stated| stated.value().ok())
        .unwrap_or(ColorApplicationMethodTypeMember::Span);
    let path: Vec<usize> = match method {
        ColorApplicationMethodTypeMember::Repeat => return worked_out(index % length),
        ColorApplicationMethodTypeMember::Cycle => {
            (0..length).chain((0..length - 1).rev()).collect()
        }
        ColorApplicationMethodTypeMember::Span | _ => (0..length).collect(),
    };
    let steps = count - 1;
    if steps == 0 {
        return worked_out(0);
    }
    let travelled = index.checked_mul(path.len() - 1)?;
    let (leg, part) = (travelled / steps, travelled % steps);
    let from = worked_out(*path.get(leg)?)?;
    if part == 0 {
        return Some(from);
    }
    let to = worked_out(*path.get(leg + 1)?)?;
    Some(between(
        from,
        to,
        i128::try_from(part).ok()?,
        i128::try_from(steps).ok()?,
    ))
}

/// The place of the presentation point `point` among the shapes of its style label, and their
/// number: its `presStyleIdx` and `presStyleCnt` (ECMA-376 Part 1, section 21.4.3.4).
///
/// The place counts from 0. `None` when either is absent or no whole number from 0.
#[must_use = "this only returns the value"]
pub fn stated(point: &Point) -> Option<(usize, usize)> {
    let set = point.property_set.as_deref()?;
    let number = |text: Option<&str>| text?.trim().parse::<usize>().ok();
    Some((
        number(set.pres_style_idx.as_deref())?,
        number(set.pres_style_cnt.as_deref())?,
    ))
}

/// The customized values of the property set `set`, each worked out as [`Customized`] states.
///
/// A fraction is the transitional whole number over 100000 (1000ths of a percent), or the strict
/// `N%` as N over 100 (section 22.9.2.9). A whole number outside the range of `i32` is unreadable.
#[must_use = "this only returns the value"]
pub fn customized(set: &PropertySet) -> Customized {
    let fraction = |value: Option<&PropertySetCustomizedValue>| match value?.value().ok()? {
        PropertySetCustomizedValueMember::Int(whole) => {
            Some(f64::from(i32::try_from(whole).ok()?) / PERCENT_THOUSANDTHS_PER_UNIT)
        }
        PropertySetCustomizedValueMember::PercentageValueWithSign(percent) => {
            Some(percent / 100.0_f64)
        }
        _ => None,
    };
    let whole = |text: Option<&str>| text?.trim().parse::<i32>().ok().map(f64::from);
    let flag = |text: Option<&str>| matches!(text.map(str::trim), Some("true" | "1"));
    Customized {
        angle: whole(set.cust_ang.as_deref()).map(|units| units / ANGLE_UNITS_PER_DEGREE),
        flip_horizontal: flag(set.cust_flip_hor.as_deref()),
        flip_vertical: flag(set.cust_flip_vert.as_deref()),
        height: whole(set.cust_sz_y.as_deref()).map(|emu| emu / EMU_PER_POINT),
        linear_factor_neighbor_x: fraction(set.cust_lin_fact_neighbor_x.as_ref()),
        linear_factor_neighbor_y: fraction(set.cust_lin_fact_neighbor_y.as_ref()),
        linear_factor_x: fraction(set.cust_lin_fact_x.as_ref()),
        linear_factor_y: fraction(set.cust_lin_fact_y.as_ref()),
        radial_scale_increment: fraction(set.cust_rad_scale_inc.as_ref()),
        radial_scale_radius: fraction(set.cust_rad_scale_rad.as_ref()),
        scale_x: fraction(set.cust_scale_x.as_ref()),
        scale_y: fraction(set.cust_scale_y.as_ref()),
        text_changed: flag(set.cust_t.as_deref()),
        width: whole(set.cust_sz_x.as_deref()).map(|emu| emu / EMU_PER_POINT),
    }
}
