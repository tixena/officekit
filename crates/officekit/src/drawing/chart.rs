//! A chart: its parts, from a graphic's chart reference or a chart sheet to the loaded chart,
//! and its data, from the chart elements of a plot area to each series' stored values as lists.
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
//! A standard chart's data is its series' stored values (sections 21.2.2.145, 21.2.2.199,
//! 21.2.2.120 and the series elements), with a blank where the file leaves a point out. The lists
//! are what the file holds: a number stays the file's text.
//!
//! None of this reads a style's content or a shape, works out an axis, stacks values or formats a
//! number.

#[cfg(test)]
mod tests;

use crate::parts::{
    chart, chart_color_style, chart_drawing, chart_style, chartsheet, drawings, extended_chart,
    theme_override,
};
use crate::xlsx::Xlsx;
use crate::xlsx::number_format::DateSystem;
use crate::xlsx::sheets::{SheetEntry, SheetKind};
use officekit_markup::chart::{
    self as chart_nodes, Area3DChart, AreaChartSeries, AreaCharts, AxisDataSourceContent, AxisID,
    Bar3DChart, BarChartSeries, BarCharts, BubbleChartSeries, BubbleCharts, ChartSpace,
    DoughnutCharts, FormatCode, Index, Line3DChart, LineChartSeries, LineCharts,
    MultiLevelStringReference, NumberDataSourceContent, NumberReference, NumericPoint, Order,
    Pie3DChart, PieChartSeries, PieCharts, PieOfPieCharts, PlotAreaChartContent, PointCount,
    RadarChartSeries, RadarCharts, ScatterChartSeries, ScatterCharts, SeriesText,
    SeriesTextContent, StockCharts, StringPoint, StringReference, Surface3DChart,
    SurfaceChartSeries, SurfaceCharts,
};
use officekit_markup::drawing::{AnyElementContent, GraphicObjectData, ThemeOverride};
use officekit_markup::{
    office_drawing_2012_chart_style, office_drawing_2014_chartex, spreadsheet, spreadsheet_drawing,
};
use officekit_xml::element::Node;
use officekit_xml::name::Namespace;
use officekit_xml::packaging::error::PackageError;
use officekit_xml::packaging::package::{OpenOptions, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelatedPart, RelationshipType, Target};
use officekit_xml::values::parse::boolean;

/// The series of a `c:ser` that holds `c:cat` and `c:val`: a bar, line, pie, area, radar or
/// surface series. A macro because those six node types share the fields and no trait.
macro_rules! by_category {
    ($node:expr, $element:expr) => {{
        let mut series = bare(
            $node,
            &$element.index,
            &$element.order,
            $element.text.as_deref(),
        );
        series.categories = $element
            .category_axis_data_cat
            .as_deref()
            .and_then(|categories| labels(&categories.content));
        series.values = $element
            .values
            .as_deref()
            .and_then(|values| numbers(&values.content));
        series
    }};
}

/// The series of a `c:ser` that holds `c:xVal` and `c:yVal`: a scatter or bubble series.
macro_rules! by_value {
    ($node:expr, $element:expr) => {{
        let mut series = bare(
            $node,
            &$element.index,
            &$element.order,
            $element.text.as_deref(),
        );
        series.x = $element
            .x_values
            .as_deref()
            .and_then(|x| labels(&x.content));
        series.y = $element
            .y_values
            .as_deref()
            .and_then(|y| numbers(&y.content));
        series
    }};
}

const CHARTEX_NAMESPACE: &str = "http://schemas.microsoft.com/office/drawing/2014/chartex";
const RELATIONSHIPS_NAMESPACE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The most points a list holds: a list whose count is larger is cut to it.
pub const POINT_LIMIT: usize = 1_000_000;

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

/// The data of `c:xVal`, which takes the five sources `c:cat` takes (section 21.2.2.234).
pub type Axis<'chart> = Labels<'chart>;

/// One chart element of a plot area, with its series (section 21.2.2.145).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Group<'chart> {
    /// The `c:axId` values it names, in order; none for a pie or a doughnut chart.
    pub axes: Vec<u32>,
    /// Which of the sixteen chart elements it is.
    pub kind: Kind,
    /// The element, for everything a caller reads itself.
    pub node: GroupNode<'chart>,
    /// Its `c:ser` elements, in order.
    pub series: Vec<Series<'chart>>,
}

/// A chart element of a plot area as its typed node.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum GroupNode<'chart> {
    /// `c:areaChart`.
    Area(&'chart AreaCharts),
    /// `c:area3DChart`.
    Area3D(&'chart Area3DChart),
    /// `c:barChart`.
    Bar(&'chart BarCharts),
    /// `c:bar3DChart`.
    Bar3D(&'chart Bar3DChart),
    /// `c:bubbleChart`.
    Bubble(&'chart BubbleCharts),
    /// `c:doughnutChart`.
    Doughnut(&'chart DoughnutCharts),
    /// `c:lineChart`.
    Line(&'chart LineCharts),
    /// `c:line3DChart`.
    Line3D(&'chart Line3DChart),
    /// `c:ofPieChart`.
    OfPie(&'chart PieOfPieCharts),
    /// `c:pieChart`.
    Pie(&'chart PieCharts),
    /// `c:pie3DChart`.
    Pie3D(&'chart Pie3DChart),
    /// `c:radarChart`.
    Radar(&'chart RadarCharts),
    /// `c:scatterChart`.
    Scatter(&'chart ScatterCharts),
    /// `c:stockChart`.
    Stock(&'chart StockCharts),
    /// `c:surfaceChart`.
    Surface(&'chart SurfaceCharts),
    /// `c:surface3DChart`.
    Surface3D(&'chart Surface3DChart),
}

impl GroupNode<'_> {
    const fn kind(self) -> Kind {
        match self {
            Self::Area(_) => Kind::Area,
            Self::Area3D(_) => Kind::Area3D,
            Self::Bar(_) => Kind::Bar,
            Self::Bar3D(_) => Kind::Bar3D,
            Self::Bubble(_) => Kind::Bubble,
            Self::Doughnut(_) => Kind::Doughnut,
            Self::Line(_) => Kind::Line,
            Self::Line3D(_) => Kind::Line3D,
            Self::OfPie(_) => Kind::OfPie,
            Self::Pie(_) => Kind::Pie,
            Self::Pie3D(_) => Kind::Pie3D,
            Self::Radar(_) => Kind::Radar,
            Self::Scatter(_) => Kind::Scatter,
            Self::Stock(_) => Kind::Stock,
            Self::Surface(_) => Kind::Surface,
            Self::Surface3D(_) => Kind::Surface3D,
        }
    }
}

/// The sixteen chart elements a plot area holds (section 21.2.2.145).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Kind {
    /// `c:areaChart`.
    Area,
    /// `c:area3DChart`.
    Area3D,
    /// `c:barChart`.
    Bar,
    /// `c:bar3DChart`.
    Bar3D,
    /// `c:bubbleChart`.
    Bubble,
    /// `c:doughnutChart`.
    Doughnut,
    /// `c:lineChart`.
    Line,
    /// `c:line3DChart`.
    Line3D,
    /// `c:ofPieChart`.
    OfPie,
    /// `c:pieChart`.
    Pie,
    /// `c:pie3DChart`.
    Pie3D,
    /// `c:radarChart`.
    Radar,
    /// `c:scatterChart`.
    Scatter,
    /// `c:stockChart`.
    Stock,
    /// `c:surfaceChart`.
    Surface,
    /// `c:surface3DChart`.
    Surface3D,
}

/// One label of a [`Labels`] list.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Label<'chart> {
    /// The point's own `formatCode`, which only a numeric source has.
    pub format: Option<&'chart str>,
    /// The label as the file writes it; a number of a numeric source as an XML Schema double.
    pub text: &'chart str,
}

/// The labels of `c:cat` or `c:xVal`, from any of their five sources (section 21.2.2.24).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Labels<'chart> {
    /// The cache's `c:ptCount`, else the largest index plus one, cut to [`POINT_LIMIT`].
    pub count: usize,
    /// The `c:formatCode` of a numeric source.
    pub format: Option<&'chart str>,
    /// The levels of a `c:multiLvlStrRef` (section 21.2.2.115), the innermost first as the file
    /// orders `c:lvl`, each of `count` entries; empty for a source of one level.
    pub levels: Vec<Vec<Option<&'chart str>>>,
    /// Whether the source is `c:numRef` or `c:numLit`: the texts are numbers a caller formats, as
    /// a date axis's values are.
    pub numbers: bool,
    /// The label at each index from 0 to `count` − 1, `None` for a blank; for a multi-level
    /// source, its innermost level.
    pub points: Vec<Option<Label<'chart>>>,
    /// Where the labels come from.
    pub source: Source<'chart>,
    /// The count before the cut to [`POINT_LIMIT`]; `None` when there was no cut.
    pub uncut: Option<u64>,
}

impl Labels<'_> {
    /// Whether the count was larger than [`POINT_LIMIT`] and the list stops there.
    #[must_use = "this only answers the question"]
    pub const fn cut(&self) -> bool {
        self.uncut.is_some()
    }
}

/// One number of a [`Numbers`] list.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Number<'chart> {
    /// The point's own `formatCode`.
    pub format: Option<&'chart str>,
    /// The value as the file writes it, an XML Schema double.
    pub text: &'chart str,
}

/// The numbers of `c:val`, `c:yVal` or `c:bubbleSize`: the `c:numCache` of a `c:numRef`, or a
/// `c:numLit` (section 21.2.2.120).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Numbers<'chart> {
    /// The cache's `c:ptCount`, else the largest index plus one, cut to [`POINT_LIMIT`].
    pub count: usize,
    /// The cache's `c:formatCode`.
    pub format: Option<&'chart str>,
    /// The number at each index from 0 to `count` − 1, `None` for a blank.
    pub points: Vec<Option<Number<'chart>>>,
    /// Where the numbers come from.
    pub source: Source<'chart>,
    /// The count before the cut to [`POINT_LIMIT`]; `None` when there was no cut.
    pub uncut: Option<u64>,
}

impl Numbers<'_> {
    /// Whether the count was larger than [`POINT_LIMIT`] and the list stops there.
    #[must_use = "this only answers the question"]
    pub const fn cut(&self) -> bool {
        self.uncut.is_some()
    }
}

/// One `c:ser` of a chart element, with its name and its data as lists.
///
/// Which lists a series fills is by its element's content model: `categories` and `values` for a
/// bar, line, pie, area, radar or surface series; `x` and `y` for a scatter series; `x`, `y` and
/// `sizes` for a bubble series.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Series<'chart> {
    /// `c:cat`.
    pub categories: Option<Labels<'chart>>,
    /// `c:idx`; 0 when it is no number.
    pub index: u32,
    /// `c:tx`.
    pub name: Option<Text<'chart>>,
    /// The `c:ser` element, for everything a caller reads itself: its shape properties, its data
    /// points, its labels, its marker.
    pub node: SeriesNode<'chart>,
    /// `c:order`; 0 when it is no number.
    pub order: u32,
    /// `c:bubbleSize`.
    pub sizes: Option<Numbers<'chart>>,
    /// `c:val`.
    pub values: Option<Numbers<'chart>>,
    /// `c:xVal`.
    pub x: Option<Axis<'chart>>,
    /// `c:yVal`.
    pub y: Option<Numbers<'chart>>,
}

impl Series<'_> {
    /// Whether a reference of the series holds no stored values, so its list has a count of 0:
    /// the chart's stored values were never written. A caller lists such a chart, or fills it
    /// first with [`refresh`](crate::docx::chart::refresh).
    #[must_use = "this only answers the question"]
    pub fn unfilled(&self) -> bool {
        [
            self.name.map(|name| name.source),
            self.categories.as_ref().map(|labels| labels.source),
            self.values.as_ref().map(|numbers| numbers.source),
            self.x.as_ref().map(|labels| labels.source),
            self.y.as_ref().map(|numbers| numbers.source),
            self.sizes.as_ref().map(|numbers| numbers.source),
        ]
        .into_iter()
        .flatten()
        .any(|source| matches!(source, Source::Unfilled(_)))
    }
}

/// A `c:ser` element as its typed node, one of the eight series types.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum SeriesNode<'chart> {
    /// An area series (section 21.2.2.168).
    Area(&'chart AreaChartSeries),
    /// A bar series (section 21.2.2.170).
    Bar(&'chart BarChartSeries),
    /// A bubble series (section 21.2.2.174).
    Bubble(&'chart BubbleChartSeries),
    /// A line series (section 21.2.2.171).
    Line(&'chart LineChartSeries),
    /// A pie series (section 21.2.2.172).
    Pie(&'chart PieChartSeries),
    /// A radar series (section 21.2.2.169).
    Radar(&'chart RadarChartSeries),
    /// A scatter series (section 21.2.2.167).
    Scatter(&'chart ScatterChartSeries),
    /// A surface series (section 21.2.2.173).
    Surface(&'chart SurfaceChartSeries),
}

/// Where a list or a name comes from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Source<'chart> {
    /// Values the chart holds itself: `c:numLit`, `c:strLit`, or a name's `c:v`.
    Literal,
    /// The stored values of a reference to cells, with the reference's `c:f` as text.
    Stored(&'chart str),
    /// A reference that holds no stored values, with its `c:f` as text.
    Unfilled(&'chart str),
}

impl<'chart> Source<'chart> {
    /// The `c:f` of a reference, as text; `None` for a literal.
    #[must_use = "this only returns the value"]
    pub const fn formula(self) -> Option<&'chart str> {
        match self {
            Self::Literal => None,
            Self::Stored(formula) | Self::Unfilled(formula) => Some(formula),
        }
    }
}

/// A series' name, from its `c:tx` (section 21.2.2.215).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Text<'chart> {
    /// Whether the name is the stored value of a `c:strRef` or a literal `c:v`.
    pub source: Source<'chart>,
    /// The literal, or the first value the reference stores; empty when it stores none.
    pub text: &'chart str,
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

/// A series with no list yet.
fn bare<'chart>(
    node: SeriesNode<'chart>,
    index: &Index,
    order: &Order,
    text: Option<&'chart SeriesText>,
) -> Series<'chart> {
    Series {
        categories: None,
        index: unsigned(index.val.as_deref()).unwrap_or(0),
        name: text.and_then(name),
        node,
        order: unsigned(order.val.as_deref()).unwrap_or(0),
        sizes: None,
        values: None,
        x: None,
        y: None,
    }
}

/// The count of a list: its `c:ptCount`, else the largest of `indices` plus one, cut to
/// [`POINT_LIMIT`]; and the count before the cut when there was one.
fn counted<I>(point_count: Option<&PointCount>, indices: I) -> (usize, Option<u64>)
where
    I: IntoIterator<Item = u32>,
{
    let whole = point_count
        .and_then(|count| unsigned(count.val.as_deref()))
        .map_or_else(
            || {
                indices
                    .into_iter()
                    .max()
                    .map_or(0, |last| u64::from(last) + 1)
            },
            u64::from,
        );
    usize::try_from(whole)
        .ok()
        .filter(|count| *count <= POINT_LIMIT)
        .map_or((POINT_LIMIT, Some(whole)), |count| (count, None))
}

/// The date system a date among the chart's values counts in: [`DateSystem::V1904`] when
/// `c:date1904` is on, else [`DateSystem::V1900Transitional`]. With it,
/// [`NumberFormat::number`](crate::xlsx::number_format::NumberFormat::number) formats a value
/// with no workbook.
#[must_use = "this only returns the value"]
pub fn date_system(space: &ChartSpace) -> DateSystem {
    // `c:date1904` is a `CT_Boolean`, whose `val` is true when absent.
    let date1904 = space.date1904.as_deref().is_some_and(|date| {
        date.val
            .as_deref()
            .is_none_or(|val| boolean(val) == Some(true))
    });
    if date1904 {
        DateSystem::V1904
    } else {
        DateSystem::V1900Transitional
    }
}

/// The series of each of `elements`, each made a node by `node`.
fn every<'chart, T>(
    elements: &'chart [T],
    node: fn(&'chart T) -> SeriesNode<'chart>,
) -> Vec<Series<'chart>> {
    elements
        .iter()
        .map(|element| series(node(element)))
        .collect()
}

/// `content` as a group; `None` for an element the schemas do not declare.
fn group(content: &PlotAreaChartContent) -> Option<Group<'_>> {
    let (node, axes, series): (GroupNode<'_>, &[AxisID], Vec<Series<'_>>) = match content {
        PlotAreaChartContent::Area3DChart(chart) => (
            GroupNode::Area3D(chart),
            &chart.axis_id,
            every(&chart.area_chart_series, SeriesNode::Area),
        ),
        PlotAreaChartContent::AreaCharts(chart) => (
            GroupNode::Area(chart),
            &chart.axis_id,
            every(&chart.area_chart_series, SeriesNode::Area),
        ),
        PlotAreaChartContent::Bar3DChart(chart) => (
            GroupNode::Bar3D(chart),
            &chart.axis_id,
            every(&chart.bar_chart_series, SeriesNode::Bar),
        ),
        PlotAreaChartContent::BarCharts(chart) => (
            GroupNode::Bar(chart),
            &chart.axis_id,
            every(&chart.bar_chart_series, SeriesNode::Bar),
        ),
        PlotAreaChartContent::BubbleCharts(chart) => (
            GroupNode::Bubble(chart),
            &chart.axis_id,
            every(&chart.bubble_chart_series, SeriesNode::Bubble),
        ),
        PlotAreaChartContent::DoughnutCharts(chart) => (
            GroupNode::Doughnut(chart),
            &[],
            every(&chart.pie_chart_series, SeriesNode::Pie),
        ),
        PlotAreaChartContent::Line3DChart(chart) => (
            GroupNode::Line3D(chart),
            &chart.axis_id,
            every(&chart.line_chart_series, SeriesNode::Line),
        ),
        PlotAreaChartContent::LineCharts(chart) => (
            GroupNode::Line(chart),
            &chart.axis_id,
            every(&chart.line_chart_series, SeriesNode::Line),
        ),
        PlotAreaChartContent::Pie3DChart(chart) => (
            GroupNode::Pie3D(chart),
            &[],
            every(&chart.pie_chart_series, SeriesNode::Pie),
        ),
        PlotAreaChartContent::PieCharts(chart) => (
            GroupNode::Pie(chart),
            &[],
            every(&chart.pie_chart_series, SeriesNode::Pie),
        ),
        PlotAreaChartContent::PieOfPieCharts(chart) => (
            GroupNode::OfPie(chart),
            &[],
            every(&chart.pie_chart_series, SeriesNode::Pie),
        ),
        PlotAreaChartContent::RadarCharts(chart) => (
            GroupNode::Radar(chart),
            &chart.axis_id,
            every(&chart.radar_chart_series, SeriesNode::Radar),
        ),
        PlotAreaChartContent::ScatterCharts(chart) => (
            GroupNode::Scatter(chart),
            &chart.axis_id,
            every(&chart.scatter_chart_series, SeriesNode::Scatter),
        ),
        PlotAreaChartContent::StockCharts(chart) => (
            GroupNode::Stock(chart),
            &chart.axis_id,
            every(&chart.line_chart_series, SeriesNode::Line),
        ),
        PlotAreaChartContent::Surface3DChart(chart) => (
            GroupNode::Surface3D(chart),
            &chart.axis_id,
            every(&chart.surface_chart_series, SeriesNode::Surface),
        ),
        PlotAreaChartContent::SurfaceCharts(chart) => (
            GroupNode::Surface(chart),
            &chart.axis_id,
            every(&chart.surface_chart_series, SeriesNode::Surface),
        ),
        PlotAreaChartContent::Other(_) | _ => return None,
    };
    Some(Group {
        axes: axes
            .iter()
            .filter_map(|axis| unsigned(axis.val.as_deref()))
            .collect(),
        kind: node.kind(),
        node,
        series,
    })
}

/// The chart elements of `space`'s plot area, in the file's order, each with its series.
#[must_use = "this only returns the value"]
pub fn groups(space: &ChartSpace) -> Vec<Group<'_>> {
    space
        .chart
        .plot_area
        .chart_content
        .iter()
        .filter_map(group)
        .collect()
}

/// The labels of a `CT_AxDataSource`; `None` for an element the schemas do not declare.
fn labels(content: &AxisDataSourceContent) -> Option<Labels<'_>> {
    match content {
        AxisDataSourceContent::MultiLevelStringReference(reference) => Some(multi_level(reference)),
        AxisDataSourceContent::NumberLiteral(literal) => Some(number_labels(number_data(
            literal.format_code.as_deref(),
            literal.point_count.as_deref(),
            &literal.numeric_point,
            Source::Literal,
        ))),
        AxisDataSourceContent::NumberReference(reference) => {
            Some(number_labels(number_reference(reference)))
        }
        AxisDataSourceContent::StringLiteral(literal) => Some(string_data(
            literal.point_count.as_deref(),
            &literal.string_point,
            Source::Literal,
        )),
        AxisDataSourceContent::StringReference(reference) => Some(string_reference(reference)),
        AxisDataSourceContent::Other(_) | _ => None,
    }
}

/// The levels of a `c:multiLvlStrRef`, all of one count: the cache's `c:ptCount`, else the
/// largest index of any level plus one.
fn multi_level(reference: &MultiLevelStringReference) -> Labels<'_> {
    let formula: &str = &reference.formula.value;
    let Some(cache) = reference.multi_level_string_cache.as_deref() else {
        return unfilled_labels(formula);
    };
    let (count, uncut) = counted(
        cache.point_count.as_deref(),
        cache
            .level
            .iter()
            .flat_map(|level| &level.string_point)
            .filter_map(|point| unsigned(point.idx.as_deref())),
    );
    Labels {
        count,
        format: None,
        levels: cache
            .level
            .iter()
            .map(|level| {
                placed(
                    count,
                    level
                        .string_point
                        .iter()
                        .map(|point| (unsigned(point.idx.as_deref()), &*point.numeric_value.value)),
                )
            })
            .collect(),
        numbers: false,
        points: placed(
            count,
            cache
                .level
                .first()
                .into_iter()
                .flat_map(|innermost| &innermost.string_point)
                .map(string_label),
        ),
        source: Source::Stored(formula),
        uncut,
    }
}

/// The name a series' `c:tx` gives; `None` for an element the schemas do not declare.
fn name(text: &SeriesText) -> Option<Text<'_>> {
    match &*text.content {
        SeriesTextContent::NumericValue(value) => Some(Text {
            source: Source::Literal,
            text: &value.value,
        }),
        SeriesTextContent::StringReference(reference) => {
            let stored = string_reference(reference);
            Some(Text {
                source: stored.source,
                text: stored
                    .points
                    .iter()
                    .flatten()
                    .next()
                    .map_or("", |label| label.text),
            })
        }
        SeriesTextContent::Other(_) | _ => None,
    }
}

/// A `CT_NumData`: its format code, its count, and its points in their places.
fn number_data<'chart>(
    format: Option<&'chart FormatCode>,
    point_count: Option<&PointCount>,
    points: &'chart [NumericPoint],
    source: Source<'chart>,
) -> Numbers<'chart> {
    let (count, uncut) = counted(
        point_count,
        points
            .iter()
            .filter_map(|point| unsigned(point.idx.as_deref())),
    );
    Numbers {
        count,
        format: format.map(|code| &*code.value),
        points: placed(
            count,
            points.iter().map(|point| {
                (
                    unsigned(point.idx.as_deref()),
                    Number {
                        format: point.format_code.as_deref(),
                        text: &point.numeric_value.value,
                    },
                )
            }),
        ),
        source,
        uncut,
    }
}

/// `numbers` as labels flagged as numbers.
fn number_labels(numbers: Numbers<'_>) -> Labels<'_> {
    Labels {
        count: numbers.count,
        format: numbers.format,
        levels: Vec::new(),
        numbers: true,
        points: numbers
            .points
            .into_iter()
            .map(|point| point.map(|Number { format, text }| Label { format, text }))
            .collect(),
        source: numbers.source,
        uncut: numbers.uncut,
    }
}

/// The stored values of a `c:numRef`: its `c:numCache`, or a list of count 0 without one.
fn number_reference(reference: &NumberReference) -> Numbers<'_> {
    let formula: &str = &reference.formula.value;
    reference.number_cache.as_deref().map_or_else(
        || Numbers {
            count: 0,
            format: None,
            points: Vec::new(),
            source: Source::Unfilled(formula),
            uncut: None,
        },
        |cache| {
            number_data(
                cache.format_code.as_deref(),
                cache.point_count.as_deref(),
                &cache.numeric_point,
                Source::Stored(formula),
            )
        },
    )
}

/// The numbers of a `CT_NumDataSource`; `None` for an element the schemas do not declare.
fn numbers(content: &NumberDataSourceContent) -> Option<Numbers<'_>> {
    match content {
        NumberDataSourceContent::NumberLiteral(literal) => Some(number_data(
            literal.format_code.as_deref(),
            literal.point_count.as_deref(),
            &literal.numeric_point,
            Source::Literal,
        )),
        NumberDataSourceContent::NumberReference(reference) => Some(number_reference(reference)),
        NumberDataSourceContent::Other(_) | _ => None,
    }
}

/// `points` in a list of `count`, each at its index: the first point of an index wins, and an
/// index that is no number or is at or past `count` is dropped.
fn placed<P, I>(count: usize, points: I) -> Vec<Option<P>>
where
    I: IntoIterator<Item = (Option<u32>, P)>,
{
    let mut list = Vec::new();
    list.resize_with(count, || None);
    for (index, point) in points {
        if let Some(slot) = index
            .and_then(|at| usize::try_from(at).ok())
            .and_then(|at| list.get_mut(at))
            && slot.is_none()
        {
            *slot = Some(point);
        }
    }
    list
}

/// The lists of `node`, as its element's content model gives them.
fn series(node: SeriesNode<'_>) -> Series<'_> {
    match node {
        SeriesNode::Area(element) => by_category!(node, element),
        SeriesNode::Bar(element) => by_category!(node, element),
        SeriesNode::Bubble(element) => {
            let mut series = by_value!(node, element);
            series.sizes = element
                .bubble_size
                .as_deref()
                .and_then(|sizes| numbers(&sizes.content));
            series
        }
        SeriesNode::Line(element) => by_category!(node, element),
        SeriesNode::Pie(element) => by_category!(node, element),
        SeriesNode::Radar(element) => by_category!(node, element),
        SeriesNode::Scatter(element) => by_value!(node, element),
        SeriesNode::Surface(element) => by_category!(node, element),
    }
}

/// A `CT_StrData`: its count and its points in their places.
fn string_data<'chart>(
    point_count: Option<&PointCount>,
    points: &'chart [StringPoint],
    source: Source<'chart>,
) -> Labels<'chart> {
    let (count, uncut) = counted(
        point_count,
        points
            .iter()
            .filter_map(|point| unsigned(point.idx.as_deref())),
    );
    Labels {
        count,
        format: None,
        levels: Vec::new(),
        numbers: false,
        points: placed(count, points.iter().map(string_label)),
        source,
        uncut,
    }
}

fn string_label(point: &StringPoint) -> (Option<u32>, Label<'_>) {
    (
        unsigned(point.idx.as_deref()),
        Label {
            format: None,
            text: &point.numeric_value.value,
        },
    )
}

/// The stored values of a `c:strRef`: its `c:strCache`, or a list of count 0 without one.
fn string_reference(reference: &StringReference) -> Labels<'_> {
    let formula: &str = &reference.formula.value;
    reference.string_cache.as_deref().map_or_else(
        || unfilled_labels(formula),
        |cache| {
            string_data(
                cache.point_count.as_deref(),
                &cache.string_point,
                Source::Stored(formula),
            )
        },
    )
}

const fn unfilled_labels(formula: &str) -> Labels<'_> {
    Labels {
        count: 0,
        format: None,
        levels: Vec::new(),
        numbers: false,
        points: Vec::new(),
        source: Source::Unfilled(formula),
        uncut: None,
    }
}

/// An `xsd:unsignedInt`; `None` when the text is no such number.
fn unsigned(text: Option<&str>) -> Option<u32> {
    text?.trim().parse().ok()
}
