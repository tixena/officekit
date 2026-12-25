//! The outline of a presentation: one entry per slide, with its title and what it holds.

use officekit_markup::drawing::Coordinate;
use officekit_xml::element::Element;
use officekit_xml::name::Namespace;
use officekit_xml::packaging::package::Package;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::RelationshipType;
use serde_json::{Value, json};

use super::slides::{
    Listed, Notes, all, child, is_hidden, members, members_of_groups, notes, placeholder,
    placeholder_type, related, shape_tree,
};
use crate::drawing::solid::coordinate;
use crate::edit::EditError;
use crate::edit::text::{TextMarkup, paragraph_text, paragraphs};
use crate::edit::tree::{A, P, at, is_named, locations};
use crate::pptx::Pptx;

/// One slide of the outline.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SlideEntry {
    /// How many charts it holds, at any depth of groups, as every count here.
    pub charts: usize,
    /// Whether the slide show passes over it.
    pub hidden: bool,
    /// The layout's `p:cSld/@name`, or its `type` (`blank`) when it has no name; `None` for a
    /// slide with no layout.
    pub layout: Option<String>,
    /// Whether it has speaker notes with text.
    pub notes: bool,
    /// Its place in `p:sldIdLst`, from 1.
    pub number: u32,
    /// The slide part; `None` for an entry whose relationship names no part.
    pub part: Option<PartName>,
    /// How many pictures it holds.
    pub pictures: usize,
    /// How many `p:sp` it holds.
    pub shapes: usize,
    /// How many tables it holds.
    pub tables: usize,
    /// The text of its title placeholder, else of its top-most shape that holds text; empty when
    /// it has neither.
    pub title: String,
}

impl SlideEntry {
    /// The entry as JSON.
    #[must_use = "this only returns the value"]
    pub fn to_json(&self) -> Value {
        json!({
            "number": self.number,
            "title": self.title,
            "layout": self.layout,
            "hidden": self.hidden,
            "part": self.part.as_ref().map(PartName::as_str),
            "shapes": self.shapes,
            "pictures": self.pictures,
            "tables": self.tables,
            "charts": self.charts,
            "notes": self.notes,
        })
    }
}

/// One entry per slide of `pptx`, in order.
pub fn outline(pptx: &Pptx) -> Result<Vec<SlideEntry>, EditError> {
    all(pptx)?
        .into_iter()
        .map(|slide| slide_entry(pptx.package(), slide))
        .collect()
}

fn slide_entry(package: &Package, slide: Listed) -> Result<SlideEntry, EditError> {
    let mut entry = SlideEntry {
        charts: 0,
        hidden: false,
        layout: None,
        notes: false,
        number: slide.number,
        part: slide.part,
        pictures: 0,
        shapes: 0,
        tables: 0,
        title: String::new(),
    };
    let Some(part) = &entry.part else {
        return Ok(entry);
    };
    let root = package.tree_at(part)?.root;
    let layout_part = related(package, part, &RelationshipType::SLIDE_LAYOUT);
    let layout = layout_part
        .as_ref()
        .map(|name| package.tree_at(name))
        .transpose()?
        .map(|document| document.root);
    entry.notes = notes(package, part)?.is_some_and(|spoken| has_text(&spoken));
    entry.hidden = is_hidden(&root);
    entry.layout = layout.as_ref().map(layout_name);
    let Some(tree) = shape_tree(&root).and_then(|loc| at(&root, &loc)) else {
        return Ok(entry);
    };
    for member in members_of_groups(tree) {
        if is_named(member, P, "sp") {
            entry.shapes += 1;
        } else if is_named(member, P, "pic") {
            entry.pictures += 1;
        } else if is_named(member, P, "graphicFrame") {
            for (_, held) in locations(member) {
                entry.tables += usize::from(is_named(held, A, "tbl"));
                entry.charts += usize::from(is_chart(held));
            }
        } else {
            // A group, a connector, or the tree's own properties.
        }
    }
    entry.title = if let Some(title) = placeholder_title(tree) {
        text_of(title)
    } else {
        let master = layout_part
            .and_then(|name| related(package, &name, &RelationshipType::SLIDE_MASTER))
            .map(|name| package.tree_at(&name))
            .transpose()?
            .map(|document| document.root);
        let ancestors: Vec<&Element> = layout.iter().chain(&master).collect();
        topmost_text(tree, &ancestors).and_then(text_of)
    }
    .unwrap_or_default();
    Ok(entry)
}

/// The type of master placeholder one of type `kind` inherits from: a master has one title, and one
/// body for every kind of content.
fn family(kind: &str) -> &str {
    match kind {
        "title" | "ctrTitle" => "title",
        "dt" | "ftr" | "hdr" | "sldImg" | "sldNum" => kind,
        _ => "body",
    }
}

fn has_text(spoken: &Notes) -> bool {
    spoken.paragraphs.iter().any(|paragraph| {
        let shown = paragraph_text(TextMarkup::Drawing, &spoken.root, paragraph);
        !shown.text.trim().is_empty()
    })
}

/// The shape of the layout or master `root` that `wanted`, a `p:ph`, inherits from: the one of its
/// `idx`, else of its `type`.
pub fn inherited<'root>(root: &'root Element, wanted: &Element) -> Option<&'root Element> {
    let index = |found: &Element| found.attribute(&Namespace::None, "idx").map(str::to_owned);
    let kind = placeholder_type(wanted);
    let holders: Vec<(&Element, &Element)> = members_of_groups(at(root, &shape_tree(root)?)?)
        .into_iter()
        .filter_map(|shape| Some((shape, placeholder(shape)?)))
        .collect();
    let first = |takes: &dyn Fn(&Element) -> bool| {
        holders
            .iter()
            .find(|(_, found)| takes(found))
            .map(|&(shape, _)| shape)
    };
    let own = index(wanted);
    first(&|found| own.is_some() && index(found) == own)
        .or_else(|| first(&|found| placeholder_type(found) == kind))
        .or_else(|| first(&|found| family(placeholder_type(found)) == family(kind)))
}

/// Whether `element` is the `a:graphicData` of a chart.
fn is_chart(element: &Element) -> bool {
    is_named(element, A, "graphicData")
        && element
            .attribute(&Namespace::None, "uri")
            .is_some_and(|uri| uri.ends_with("/chart") || uri.ends_with("/chartex"))
}

/// The name of the layout `root`, else its type, `cust` when it writes none.
pub fn layout_name(root: &Element) -> String {
    child(root, P, "cSld")
        .and_then(|slide| slide.attribute(&Namespace::None, "name"))
        .filter(|name| !name.is_empty())
        .or_else(|| root.attribute(&Namespace::None, "type"))
        .unwrap_or("cust")
        .to_owned()
}

/// The `y` and `x` of the `a:off` of the shape, group or frame `shape`, in English Metric Units.
fn offset(shape: &Element) -> Option<(i64, i64)> {
    let transform = child(shape, P, "xfrm").or_else(|| {
        let properties = child(shape, P, "spPr").or_else(|| child(shape, P, "grpSpPr"))?;
        child(properties, A, "xfrm")
    })?;
    let place = child(transform, A, "off")?;
    let units = |local: &str| {
        let written = place.attribute(&Namespace::None, local)?.to_owned();
        coordinate(Some(&Coordinate::from(written)))
    };
    Some((units("y")?, units("x")?))
}

/// The title placeholder under `tree` that holds text.
pub fn placeholder_title(tree: &Element) -> Option<&Element> {
    members_of_groups(tree)
        .into_iter()
        .filter(|shape| {
            placeholder(shape).is_some_and(|found| family(placeholder_type(found)) == "title")
        })
        .find(|shape| text_of(shape).is_some())
}

/// Where `shape` stands: its own `y` and `x`, else those of the placeholder it inherits from in
/// `ancestors`, the layout before the master.
pub fn position(shape: &Element, ancestors: &[&Element]) -> Option<(i64, i64)> {
    if let Some(own) = offset(shape) {
        return Some(own);
    }
    let mut wanted = placeholder(shape)?;
    for root in ancestors {
        if let Some(found) = inherited(root, wanted) {
            if let Some(place) = offset(found) {
                return Some(place);
            }
            wanted = placeholder(found)?;
        }
    }
    None
}

/// The paragraphs of the `p:sp` `shape` that hold text, joined with a space; `None` when it is
/// another element or none does.
fn text_of(shape: &Element) -> Option<String> {
    if !is_named(shape, P, "sp") {
        return None;
    }
    let texts: Vec<String> = paragraphs(TextMarkup::Drawing, shape)
        .iter()
        .map(|paragraph| paragraph_text(TextMarkup::Drawing, shape, paragraph).text)
        .filter(|text| !text.trim().is_empty())
        .collect();
    (!texts.is_empty()).then(|| texts.join(" "))
}

/// The top-most shape of `tree` that holds text: the smallest `y`, then the smallest
/// `x`, then the order of the tree. A group stands at its own place for its first
/// shape that holds text, and a shape with no place comes last.
pub fn topmost_text<'tree>(tree: &'tree Element, ancestors: &[&Element]) -> Option<&'tree Element> {
    members(tree)
        .into_iter()
        .filter_map(|member| {
            let holds_text = |shape: &&Element| text_of(shape).is_some();
            let shape = if is_named(member, P, "grpSp") {
                members_of_groups(member).into_iter().find(holds_text)
            } else {
                Some(member).filter(holds_text)
            }?;
            let place = position(member, ancestors);
            Some(((place.is_none(), place), shape))
        })
        .min_by_key(|(place, _)| *place)
        .map(|(_, shape)| shape)
}
