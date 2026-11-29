//! The parts of a chart: from a graphic's chart reference, or a chart sheet, to the loaded chart.
//!
//! The chart comes with the drawing of its user shapes, its theme override and its style parts
//! (ECMA-376 Part 1, sections 21.2.2.27, 21.2.2.221, 12.3.2 and 20.5.2.1).
//!
//! A graphic holds a chart in its data as one element with a relationship id: `c:chart` of the
//! chart namespace for a standard chart, or `cx:chart` of the namespace
//! `http://schemas.microsoft.com/office/drawing/2014/chartex` for a newer kind of chart, where the
//! graphic data's `uri` is that namespace too (\[MS-ODRAWXML\]). A file wraps a newer chart's
//! frame in `mc:AlternateContent`; a caller reads the frame through the choice. The relationship
//! the id names has the type of the chart part it targets, which tells the two kinds apart.
//!
//! None of this reads a series, a style's content or a shape.

#[cfg(test)]
mod tests;

use crate::parts::{
    chart, chart_color_style, chart_drawing, chart_style, chartsheet, drawings, extended_chart,
    theme_override,
};
use crate::xlsx::Xlsx;
use crate::xlsx::sheets::{SheetEntry, SheetKind};
use officekit_markup::drawing::{AnyElementContent, GraphicObjectData, ThemeOverride};
use officekit_markup::{
    chart as chart_nodes, office_drawing_2012_chart_style, office_drawing_2014_chartex,
    spreadsheet, spreadsheet_drawing,
};
use officekit_xml::element::Node;
use officekit_xml::name::Namespace;
use officekit_xml::packaging::error::PackageError;
use officekit_xml::packaging::package::{OpenOptions, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelatedPart, RelationshipType, Target};

const CHARTEX_NAMESPACE: &str = "http://schemas.microsoft.com/office/drawing/2014/chartex";
const RELATIONSHIPS_NAMESPACE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The root of a chart part: the kind of chart space the graphic names.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Chart {
    /// The root `cx:chartSpace` of a newer kind of chart.
    Extended(office_drawing_2014_chartex::ChartSpace),
    /// The standard's root `c:chartSpace` (section 21.2.2.29).
    Standard(chart_nodes::ChartSpace),
}

/// A chart with the parts its own part relates, each when the file has it.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ChartParts {
    /// The chart style colour part's root.
    pub colours: Option<office_drawing_2012_chart_style::ColorStyle>,
    /// The user shapes' part and its typed root, from the id of `c:userShapes` (section 21.2.2.221).
    pub drawing: Option<(PartName, chart_nodes::UserShapes)>,
    /// The chart part's name, which resolves the relationships of the chart's own content.
    pub name: PartName,
    /// The chart space.
    pub space: Chart,
    /// The chart style part's root.
    pub style: Option<office_drawing_2012_chart_style::ChartStyle>,
    /// The theme override the chart was made with.
    pub theme: Option<ThemeOverride>,
}

/// The chart of a chart sheet's absolute anchor, with the anchor's own words and the page's.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Anchored {
    /// The anchor's size on the sheet's page, as stated.
    pub extent: spreadsheet_drawing::ShapeExtent,
    /// The chart sheet's page margins, when it states them.
    pub margins: Option<spreadsheet::PageMargins>,
    /// The chart sheet's page setup, when it states one.
    pub page_setup: Option<spreadsheet::ChartSheetPageSetup>,
    /// The anchor's position on the page, as stated.
    pub position: spreadsheet_drawing::Position,
}

/// The relationship id a graphic's data states for its chart: the `c:chart` element, or the
/// newer namespace's `cx:chart`; `None` when the data holds neither, or the element has no id.
#[must_use = "this only returns the value"]
pub fn reference(data: &GraphicObjectData) -> Option<&str> {
    let relationships = Namespace::from_uri(RELATIONSHIPS_NAMESPACE);
    let chartex = Namespace::from_uri(CHARTEX_NAMESPACE);
    data.content.iter().find_map(|item| {
        if let AnyElementContent::ReferenceToChartPart(node) = item {
            return node.id.as_deref();
        }
        if let AnyElementContent::Other(other) = item
            && let Node::Element(element) = &**other
            && &*element.name.local == "chart"
            && element.name.namespace == chartex
        {
            return element.attribute(&relationships, "id");
        }
        None
    })
}

/// The chart the graphic of `holder` names by the relationship `reference` (section 21.2.2.27).
///
/// It comes with the parts the chart itself relates; a related part that is missing is `None` in
/// its field. The result is `None` when the file holds no chart: the id names no relationship of
/// `holder`, the relationship is not of a chart part or is external, or its target is missing.
///
/// # Errors
///
/// The errors of reading a part that is there.
pub fn parts(
    package: &Package,
    holder: &PartName,
    reference: &str,
    options: OpenOptions,
) -> Result<Option<ChartParts>, PackageError> {
    let Some(found) = related(package, holder)?
        .into_iter()
        .find(|part| part.id == reference)
    else {
        return Ok(None);
    };
    let Some(name) = part_of(found.target).filter(|name| package.contains(name)) else {
        return Ok(None);
    };
    let space = if chart::RELATIONSHIP_TYPE.matches(&found.type_uri) {
        Chart::Standard(chart::load(package, &name, options)?)
    } else if extended_chart::RELATIONSHIP_TYPE.matches(&found.type_uri) {
        Chart::Extended(extended_chart::load(package, &name, options)?)
    } else {
        return Ok(None);
    };
    let drawing = match &space {
        Chart::Standard(standard) => {
            let id = standard
                .reference_to_chart_drawing_part
                .as_ref()
                .and_then(|node| node.id.as_deref());
            user_shapes(package, &name, id, options)?
        }
        Chart::Extended(_) => None,
    };
    let theme = first_of(package, &name, &theme_override::RELATIONSHIP_TYPE, |part| {
        theme_override::load(package, part, options)
    })?;
    let style = first_of(package, &name, &chart_style::RELATIONSHIP_TYPE, |part| {
        chart_style::load(package, part, options)
    })?;
    let colours = first_of(
        package,
        &name,
        &chart_color_style::RELATIONSHIP_TYPE,
        |part| chart_color_style::load(package, part, options),
    )?;
    Ok(Some(ChartParts {
        colours,
        drawing,
        name,
        space,
        style,
        theme,
    }))
}

/// The chart of a chart sheet, with its anchor's position and extent and the sheet's page.
///
/// The chart is the one in the first absolute anchor (section 20.5.2.1) of the sheet's drawing part
/// whose graphic frame holds one. The result is `None` for a sheet that is not a chart sheet, or
/// whose drawing holds no such chart.
///
/// # Errors
///
/// The errors of reading a part that is there.
pub fn sheet_chart(
    xlsx: &Xlsx,
    sheet: &SheetEntry,
    options: OpenOptions,
) -> Result<Option<(ChartParts, Anchored)>, PackageError> {
    if sheet.kind != SheetKind::Chartsheet {
        return Ok(None);
    }
    let package = xlsx.package();
    if !package.contains(&sheet.part) {
        return Ok(None);
    }
    let page = chartsheet::load(package, &sheet.part, options)?;
    let Some(drawing_id) = page.drawing.id.as_deref() else {
        return Ok(None);
    };
    let Some(drawing_part) = related(package, &sheet.part)?
        .into_iter()
        .find(|part| part.id == drawing_id)
        .and_then(|part| part_of(part.target))
    else {
        return Ok(None);
    };
    if !package.contains(&drawing_part) {
        return Ok(None);
    }
    let drawing = drawings::load(package, &drawing_part, options)?;
    for item in &drawing.content {
        let spreadsheet_drawing::WorksheetDrawingContent::AbsoluteAnchorShapeSize(anchor) = item
        else {
            continue;
        };
        let spreadsheet_drawing::ObjectContent::GraphicFrame(frame) = &*anchor.content else {
            continue;
        };
        let Some(id) = reference(&frame.graphic_object.data) else {
            continue;
        };
        let Some(found) = parts(package, &drawing_part, id, options)? else {
            continue;
        };
        let anchored = Anchored {
            extent: (*anchor.shape_extent).clone(),
            margins: page.page_margins.as_deref().cloned(),
            page_setup: page.page_setup.as_deref().cloned(),
            position: (*anchor.position).clone(),
        };
        return Ok(Some((found, anchored)));
    }
    Ok(None)
}

/// The part a relationship targets inside the package; `None` for an external target.
fn part_of(target: Target) -> Option<PartName> {
    if let Target::Part(name) = target {
        Some(name)
    } else {
        None
    }
}

fn related(package: &Package, source: &PartName) -> Result<Vec<RelatedPart>, PackageError> {
    package.related(Some(source))
}

/// The root of the first part `source` relates by `relationship_type` that the package holds.
fn first_of<T>(
    package: &Package,
    source: &PartName,
    relationship_type: &RelationshipType,
    load: impl FnOnce(&PartName) -> Result<T, PackageError>,
) -> Result<Option<T>, PackageError> {
    let found = package
        .related_by_type(Some(source), relationship_type)?
        .into_iter()
        .find_map(|part| part_of(part.target).filter(|name| package.contains(name)));
    found.map(|name| load(&name)).transpose()
}

/// The drawing of the user shapes the chart space's `c:userShapes` names by `id`.
fn user_shapes(
    package: &Package,
    chart_part: &PartName,
    stated: Option<&str>,
    options: OpenOptions,
) -> Result<Option<(PartName, chart_nodes::UserShapes)>, PackageError> {
    let Some(id) = stated else {
        return Ok(None);
    };
    let target = related(package, chart_part)?
        .into_iter()
        .find(|part| part.id == id && chart_drawing::RELATIONSHIP_TYPE.matches(&part.type_uri))
        .and_then(|part| part_of(part.target))
        .filter(|name| package.contains(name));
    target
        .map(|name| {
            let root = chart_drawing::load(package, &name, options)?;
            Ok((name, root))
        })
        .transpose()
}
