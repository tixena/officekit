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
//! A newer chart keeps its stored values apart from its series, in the `cx:data` elements of
//! `cx:chartData`, which a series names by `cx:dataId` (\[MS-ODRAWXML\] section 2.24); its series
//! give the same lists, and a map chart's series the outlines its geography cache stores.
//!
//! None of this reads a style's content or a shape, works out an axis, stacks values, formats a
//! number, or lays out a newer chart's bins, running totals or rectangles.

#[cfg(test)]
mod tests;

use crate::parts::{
    chart, chart_color_style, chart_drawing, chart_style, chartsheet, drawings, extended_chart,
    theme_override,
};
use crate::xlsx::Xlsx;
use crate::xlsx::number_format::DateSystem;
use crate::xlsx::sheets::{SheetEntry, SheetKind};
use alloc::collections::BTreeMap;
use officekit_markup::chart::{
    self as chart_nodes, Area3DChart, AreaChartSeries, AreaCharts, AxisDataSourceContent, AxisID,
    Bar3DChart, BarChartSeries, BarCharts, BubbleChartSeries, BubbleCharts, BuiltInUnitMember,
    ChartSpace, DisplayUnits, DisplayUnitsContent, DoughnutCharts, FormatCode, Index, Line3DChart,
    LineChartSeries, LineCharts, MultiLevelStringReference, NumberDataSourceContent,
    NumberReference, NumericPoint, Order, Pie3DChart, PieChartSeries, PieCharts, PieOfPieCharts,
    PlotAreaChartContent, PointCount, RadarChartSeries, RadarCharts, ScatterChartSeries,
    ScatterCharts, SeriesText, SeriesTextContent, StockCharts, StringPoint, StringReference,
    Surface3DChart, SurfaceChartSeries, SurfaceCharts,
};
use officekit_markup::drawing::{AnyElementContent, GraphicObjectData, ThemeOverride};
use officekit_markup::office_drawing_2007_8_2_chart::{InvertSolidFillFmt, SpPr};
use officekit_markup::office_drawing_2014_chartex::{
    self as chartex, Clear, DataContent, GeoPolygon, GeographyCacheContent, LvlStringLevel, NumDim,
    NumericDimensionContent, NumericDimensionType, NumericDimensionTypeMember, SeriesLayout,
    SeriesLayoutMember, StrDim, StringDimensionContent, StringDimensionType,
    StringDimensionTypeMember, TextContent, TextDataContent, Tx,
};
use officekit_markup::{
    Read as _, office_drawing_2012_chart_style, spreadsheet, spreadsheet_drawing,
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

const SERIES_FORMAT_NAMESPACE: &str = "http://schemas.microsoft.com/office/drawing/2007/8/2/chart";
const CHARTEX_NAMESPACE: &str = "http://schemas.microsoft.com/office/drawing/2014/chartex";
const RELATIONSHIPS_NAMESPACE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The most points a list holds: a list whose count is larger is cut to it.
pub const POINT_LIMIT: usize = 1_000_000;

/// The characters of the point compression algorithm, each at the number it stands for.
const PCA_DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-";
/// The most characters one number of the algorithm takes: eleven of 5 bits hold the 51 bits the
/// algorithm says a point can need.
const PCA_NUMBER_DIGITS: u32 = 11;
/// 90°, 180° and 360° in the algorithm's hundred-thousandths of a degree.
const QUARTER_TURN: i64 = 9_000_000;
const HALF_TURN: i64 = 18_000_000;
const TURN: i64 = 36_000_000;

/// The root of a chart part: the kind of chart space the graphic names.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Chart {
    /// The root `cx:chartSpace` of a newer kind of chart.
    Extended(chartex::ChartSpace),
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

/// One `cx:series` of a newer chart's plot area (\[MS-ODRAWXML\] `CT_Series`), with its name and
/// the dimensions of the `cx:data` its `cx:dataId` names, each as a list.
///
/// A numeric dimension gives the points of its first `cx:lvl`. A string dimension gives the points
/// of its first `cx:lvl` and, when it holds more than one, every level in [`Labels::levels`]: the
/// branches of a treemap or a sunburst. The levels keep the file's order; \[MS-ODRAWXML\] does not
/// state which end of a hierarchy is the leaf.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct ExtendedSeries<'chart> {
    /// The `cx:axisId` values it names, in order.
    pub axes: Vec<u32>,
    /// The `cx:data` its `cx:dataId` names; `None` without a `cx:dataId`, or when it names none.
    pub data: Option<&'chart chartex::Data>,
    /// `formatIdx`, the index of the format its default look takes.
    pub format_index: Option<u32>,
    /// `hidden`.
    pub hidden: bool,
    /// The string dimensions of its data, in the file's order, each with its `type`.
    pub labels: Vec<(LabelKind, Labels<'chart>)>,
    /// `layoutId`.
    pub layout: Layout,
    /// The name its `cx:tx` gives; `None` without one, or for a `cx:rich`.
    pub name: Option<Text<'chart>>,
    /// The `cx:series` element, for everything a caller reads itself: its layout properties in
    /// `cx:layoutPr` (binning, subtotals, the parent label layout, the statistics, the geography),
    /// its data points and its labels.
    pub node: &'chart chartex::Series,
    /// The numeric dimensions of its data, in the file's order, each with its `type`.
    pub numbers: Vec<(NumberKind, Numbers<'chart>)>,
    /// `ownerIdx`: the index, among the plot area's series, of the series this one belongs to, as
    /// a Pareto line belongs to its columns.
    pub owner: Option<u32>,
}

impl ExtendedSeries<'_> {
    /// Whether the series' stored values were never written: its `cx:dataId` names no `cx:data`,
    /// or a `cx:f` of its name or of a dimension comes with no stored values.
    #[must_use = "this only answers the question"]
    pub fn unfilled(&self) -> bool {
        let unnamed = self.node.data_id.is_some() && self.data.is_none();
        unnamed
            || self
                .name
                .map(|name| name.source)
                .into_iter()
                .chain(self.numbers.iter().map(|(_, numbers)| numbers.source))
                .chain(self.labels.iter().map(|(_, labels)| labels.source))
                .any(|source| matches!(source, Source::Unfilled(_)))
    }
}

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

/// What a string dimension of a newer chart's data holds: its `type` (\[MS-ODRAWXML\]
/// `ST_StringDimensionType`).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum LabelKind {
    /// `cat`: the categories.
    Category,
    /// `colorStr`: the strings a colour goes with.
    ColorString,
    /// `entityId`: the geographical entity of each point of a map series.
    EntityId,
    /// A type the enumeration does not list, or none.
    Unknown,
}

/// How a series of a newer chart is laid out: its `layoutId` (\[MS-ODRAWXML\] `ST_SeriesLayout`).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Layout {
    /// `boxWhisker`.
    BoxWhisker,
    /// `clusteredColumn`: the columns of a histogram or of a Pareto chart.
    ClusteredColumn,
    /// `funnel`.
    Funnel,
    /// `paretoLine`: the line of a Pareto chart.
    ParetoLine,
    /// `regionMap`: a map whose regions are coloured by value.
    RegionMap,
    /// `sunburst`.
    Sunburst,
    /// `treemap`.
    Treemap,
    /// A layout the enumeration does not list, or none.
    Unknown,
    /// `waterfall`.
    Waterfall,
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
    /// orders `c:lvl`, or of a `cx:strDim` of more than one `cx:lvl`, in the file's order; each of
    /// `count` entries, and empty for a source of one level.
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

/// What a numeric dimension of a newer chart's data holds: its `type` (\[MS-ODRAWXML\]
/// `ST_NumericDimensionType`).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum NumberKind {
    /// `colorVal`: the values that set a colour, as a map's.
    ColorValue,
    /// `size`: the sizes, as a treemap's or a sunburst's.
    Size,
    /// A type the enumeration does not list, or none.
    Unknown,
    /// `val`: the values.
    Value,
    /// `x`: the x-coordinates.
    X,
    /// `y`: the y-coordinates.
    Y,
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

/// One region of a map chart: a `cx:geoData` of a map series' geography cache, with its outline.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Region<'chart> {
    /// The `entityId` of the `cx:geoData`.
    pub entity: Option<&'chart str>,
    /// The label of the data point the region belongs to, at the first `cx:lvl` of the series'
    /// `cat` dimension; `None` when no point names the region's entity.
    pub label: Option<&'chart str>,
    /// The `cx:geoData`, for its `entityName`, its bounding box and its copyrights.
    pub node: &'chart chartex::GeoData,
    /// The index of that data point in the series' dimensions; `None` likewise.
    pub point: Option<usize>,
    /// The outline: one ring for each `cx:geoPolygon` that decodes, each point a longitude and a
    /// latitude in degrees.
    pub rings: Vec<Vec<(f64, f64)>>,
    /// The index of the series among the plot area's series, as [`extended`] lists them.
    pub series: usize,
}

/// The regions of a map chart, with what could not be read.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Regions<'chart> {
    /// The geography caches' `cx:binary` children: \[MS-ODRAWXML\] does not define their bytes,
    /// so no region of theirs is read.
    pub binary: usize,
    /// The `cx:geoPolygon` elements left out because their `pcaRings` does not decode.
    pub left_out: usize,
    /// The regions, in the file's order.
    pub list: Vec<Region<'chart>>,
}

/// The data points of a map series, by the string dimensions of its data.
struct Points<'chart> {
    /// The first dimension of type `cat`.
    categories: Option<Labels<'chart>>,
    /// The first dimension of type `entityId`.
    entities: Option<Labels<'chart>>,
}

impl<'chart> Points<'chart> {
    /// The entity of each point: as the `entityId` dimension names it, else as the geography
    /// cache's queries map the point's names to one.
    fn entities(&self, clear: &'chart Clear) -> Vec<Option<&'chart str>> {
        if let Some(stated) = &self.entities {
            return stated
                .points
                .iter()
                .map(|point| point.map(|label| label.text))
                .collect();
        }
        let Some(categories) = &self.categories else {
            return Vec::new();
        };
        let mut by_name: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for at in 0..categories.count {
            for name in self.names(at) {
                by_name.entry(name).or_default().push(at);
            }
        }
        let places: Vec<(&chartex::GeoDataPointQuery, &str)> = clear
            .geo_data_point_to_entity_query_results
            .iter()
            .flat_map(|results| &results.geo_data_point_to_entity_query_result)
            .filter_map(|result| {
                let entity = result.geo_data_point_to_entity_query.as_deref()?;
                Some((
                    result.geo_data_point_query.as_deref()?,
                    entity.entity_id.as_deref()?,
                ))
            })
            .collect();
        let mut entities = vec![None; categories.count];
        let results = clear
            .geo_location_query_results
            .iter()
            .flat_map(|results| &results.geo_location_query_result);
        for result in results {
            let Some(query) = result.geo_location_query.as_deref() else {
                continue;
            };
            let Some(location) = result
                .geo_locations
                .as_deref()
                .and_then(|locations| locations.geo_location.as_deref())
            else {
                continue;
            };
            let Some(entity) = places.iter().find_map(|(place, entity)| {
                (same_number(place.latitude.as_deref(), location.latitude.as_deref())
                    && same_number(place.longitude.as_deref(), location.longitude.as_deref()))
                .then_some(*entity)
            }) else {
                continue;
            };
            let query_names: Vec<&str> = [
                &query.postal_code,
                &query.admin_district2,
                &query.admin_district1,
                &query.country_region,
            ]
            .into_iter()
            .filter_map(|name| name.as_deref())
            .collect();
            let Some(candidates) = query_names.first().and_then(|first| by_name.get(first)) else {
                continue;
            };
            for at in candidates {
                let point_names = self.names(*at);
                if let Some(slot) = entities.get_mut(*at)
                    && slot.is_none()
                    && query_names.iter().all(|name| point_names.contains(name))
                {
                    *slot = Some(entity);
                }
            }
        }
        entities
    }

    fn label(&self, at: usize) -> Option<&'chart str> {
        let label = self
            .categories
            .as_ref()?
            .points
            .get(at)
            .copied()
            .flatten()?;
        Some(label.text)
    }

    /// The names of the point at `at`: its category at every level.
    fn names(&self, at: usize) -> Vec<&'chart str> {
        let Some(categories) = &self.categories else {
            return Vec::new();
        };
        if categories.levels.is_empty() {
            return self.label(at).into_iter().collect();
        }
        categories
            .levels
            .iter()
            .filter_map(|level| level.get(at).copied().flatten())
            .collect()
    }

    fn of(data: Option<&'chart chartex::Data>) -> Self {
        let mut points = Self {
            categories: None,
            entities: None,
        };
        for item in data.into_iter().flat_map(|found| &found.content) {
            let DataContent::StrDim(dimension) = item else {
                continue;
            };
            let slot = match label_kind(dimension.r#type.as_ref()) {
                LabelKind::Category => &mut points.categories,
                LabelKind::EntityId => &mut points.entities,
                LabelKind::ColorString | LabelKind::Unknown => continue,
            };
            if slot.is_none() {
                *slot = Some(dimension_labels(dimension));
            }
        }
        points
    }

    /// The regions of `clear`, and the polygons left out.
    fn regions(&self, series: usize, clear: &'chart Clear) -> (Vec<Region<'chart>>, usize) {
        let entities = self.entities(clear);
        let mut left_out = 0;
        let list = clear
            .geo_data_entity_query_results
            .iter()
            .flat_map(|results| &results.geo_data_entity_query_result)
            .filter_map(|result| result.geo_data.as_deref())
            .map(|node| {
                let entity = node.entity_id.as_deref();
                let point = entity.and_then(|id| entities.iter().position(|at| *at == Some(id)));
                let decoded: Vec<Option<Vec<(f64, f64)>>> = node
                    .geo_polygons
                    .iter()
                    .flat_map(|polygons| &polygons.geo_polygon)
                    .map(ring)
                    .collect();
                left_out += decoded.iter().filter(|outline| outline.is_none()).count();
                Region {
                    entity,
                    label: point.and_then(|at| self.label(at)),
                    node,
                    point,
                    rings: decoded.into_iter().flatten().collect(),
                    series,
                }
            })
            .collect();
        (list, left_out)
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
    /// Values the chart holds itself: `c:numLit`, `c:strLit`, a name's `c:v` or `cx:v`, or the
    /// `cx:lvl` of a dimension with no `cx:f`.
    Literal,
    /// The stored values of a reference to cells, with the reference's `c:f` or `cx:f` as text.
    Stored(&'chart str),
    /// A reference that holds no stored values, with its `c:f` or `cx:f` as text.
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

/// A series' name, from its `c:tx` (section 21.2.2.215) or its `cx:tx`.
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

/// The colour a bar or bubble series draws its negative points in, the `c14:spPr` of the
/// `c14:invertSolidFillFmt` that an `ext` of the series' `c:extLst` holds.
///
/// [MS-ODRAWXML] section 2.7.1.1 says the element is "A `CT_InvertSolidFillFmt` element that
/// specifies the color of the negative data points of the chart series"; its `c14:spPr` "MUST have
/// a child `CT_SolidColorFillProperties` element". `None` for a series with no such extension, and
/// for a kind of series that is no bar or bubble series, whose list cannot hold it.
#[must_use = "this only returns the value"]
pub fn inverted_fill(node: SeriesNode<'_>) -> Option<SpPr> {
    let list = match node {
        SeriesNode::Bar(series) => series.chart_extensibility.as_deref(),
        SeriesNode::Bubble(series) => series.chart_extensibility.as_deref(),
        SeriesNode::Area(_)
        | SeriesNode::Line(_)
        | SeriesNode::Pie(_)
        | SeriesNode::Radar(_)
        | SeriesNode::Scatter(_)
        | SeriesNode::Surface(_) => None,
    }?;
    let format = Namespace::from_uri(SERIES_FORMAT_NAMESPACE);
    list.extension.iter().find_map(|extension| {
        if let AnyElementContent::Other(other) = &*extension.content
            && let Node::Element(element) = &**other
            && &*element.name.local == "invertSolidFillFmt"
            && element.name.namespace == format
        {
            Some(*InvertSolidFillFmt::read(element).sp_pr)
        } else {
            None
        }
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

/// The count of a list: its stated `ptCount`, else the largest of `indices` plus one, cut to
/// [`POINT_LIMIT`]; and the count before the cut when there was one.
fn counted<I>(stated: Option<&str>, indices: I) -> (usize, Option<u64>)
where
    I: IntoIterator<Item = u32>,
{
    let whole = unsigned(stated).map_or_else(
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

/// The number the display units `units` divide an axis's values by; `None` for a unit that is
/// no value, or a custom value that is not positive.
///
/// A built-in unit gives its power of ten, a custom unit its positive value.
///
/// ECMA-376 Part 1, section 21.2.3.6 gives each built-in member as "Specifies the values on the
/// chart shall be divided by" a number: `hundreds` by 100, `thousands` by 1,000, `tenThousands`
/// by 10,000, `hundredThousands` by 100,000, `millions` by 1,000,000, `tenMillions` by
/// 10,000,000, `hundredMillions` by 100,000,000, `billions` by 1,000,000,000 and `trillions` by
/// 1,000,000,000,000. Each member has its number there. Section 21.2.2.36 says only that
/// `c:custUnit` "specifies a custom value for the display unit", an `xsd:double`; a custom value
/// that is zero, negative or not finite divides nothing, so it gives `None`.
#[must_use = "this only returns the value"]
pub fn display_divisor(units: &DisplayUnits) -> Option<f64> {
    match &*units.content {
        DisplayUnitsContent::BuiltInDisplayUnitValue(unit) => {
            let member = unit.val.as_ref()?.value().ok()?;
            Some(match member {
                BuiltInUnitMember::Hundreds => 1e2,
                BuiltInUnitMember::Thousands => 1e3,
                BuiltInUnitMember::TenThousands => 1e4,
                BuiltInUnitMember::HundredThousands => 1e5,
                BuiltInUnitMember::Millions => 1e6,
                BuiltInUnitMember::TenMillions => 1e7,
                BuiltInUnitMember::HundredMillions => 1e8,
                BuiltInUnitMember::Billions => 1e9,
                BuiltInUnitMember::Trillions => 1e12,
                _ => return None,
            })
        }
        DisplayUnitsContent::CustomDisplayUnit(unit) => unit
            .val
            .as_deref()?
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite() && value.total_cmp(&0.0_f64).is_gt()),
        DisplayUnitsContent::Other(_) | _ => None,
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
        stated(cache.point_count.as_deref()),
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
        stated(point_count),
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
        stated(point_count),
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

fn stated(point_count: Option<&PointCount>) -> Option<&str> {
    point_count?.val.as_deref()
}

const fn empty_labels(source: Source<'_>) -> Labels<'_> {
    Labels {
        count: 0,
        format: None,
        levels: Vec::new(),
        numbers: false,
        points: Vec::new(),
        source,
        uncut: None,
    }
}

const fn empty_numbers(source: Source<'_>) -> Numbers<'_> {
    Numbers {
        count: 0,
        format: None,
        points: Vec::new(),
        source,
        uncut: None,
    }
}

/// The series of a newer chart's plot area (\[MS-ODRAWXML\] `cx:plotAreaRegion`), in the file's
/// order, each with the dimensions of the data it names.
#[must_use = "this only returns the value"]
pub fn extended(space: &chartex::ChartSpace) -> Vec<ExtendedSeries<'_>> {
    space
        .chart_chart
        .plot_area
        .region
        .series
        .iter()
        .map(|node| extended_series(space, node))
        .collect()
}

fn extended_series<'chart>(
    space: &'chart chartex::ChartSpace,
    node: &'chart chartex::Series,
) -> ExtendedSeries<'chart> {
    let data = data_of(space, node);
    let mut numbers = Vec::new();
    let mut labels = Vec::new();
    for item in data.into_iter().flat_map(|found| &found.content) {
        match item {
            DataContent::NumDim(dimension) => numbers.push((
                number_kind(dimension.r#type.as_ref()),
                dimension_numbers(dimension),
            )),
            DataContent::StrDim(dimension) => labels.push((
                label_kind(dimension.r#type.as_ref()),
                dimension_labels(dimension),
            )),
            DataContent::Other(_) | _ => {}
        }
    }
    ExtendedSeries {
        axes: node
            .axis_id
            .iter()
            .filter_map(|axis| unsigned(axis.val.as_deref()))
            .collect(),
        data,
        format_index: unsigned(node.format_idx.as_deref()),
        hidden: node.hidden.as_deref().and_then(boolean) == Some(true),
        labels,
        layout: layout_of(node.layout_id.as_ref()),
        name: node.tx.as_deref().and_then(extended_name),
        node,
        numbers,
        owner: unsigned(node.owner_idx.as_deref()),
    }
}

/// The first `cx:data` whose `id` is the number `node`'s `cx:dataId` states.
fn data_of<'chart>(
    space: &'chart chartex::ChartSpace,
    node: &chartex::Series,
) -> Option<&'chart chartex::Data> {
    let id = unsigned(node.data_id.as_deref()?.val.as_deref())?;
    space
        .chart_data
        .data
        .iter()
        .find(|data| unsigned(data.id.as_deref()) == Some(id))
}

fn layout_of(stated: Option<&SeriesLayout>) -> Layout {
    let Some(member) = stated.and_then(|layout| layout.value().ok()) else {
        return Layout::Unknown;
    };
    [
        (SeriesLayoutMember::BoxWhisker, Layout::BoxWhisker),
        (SeriesLayoutMember::ClusteredColumn, Layout::ClusteredColumn),
        (SeriesLayoutMember::Funnel, Layout::Funnel),
        (SeriesLayoutMember::ParetoLine, Layout::ParetoLine),
        (SeriesLayoutMember::RegionMap, Layout::RegionMap),
        (SeriesLayoutMember::Sunburst, Layout::Sunburst),
        (SeriesLayoutMember::Treemap, Layout::Treemap),
        (SeriesLayoutMember::Waterfall, Layout::Waterfall),
    ]
    .into_iter()
    .find_map(|(candidate, layout)| (candidate == member).then_some(layout))
    .unwrap_or(Layout::Unknown)
}

fn number_kind(stated: Option<&NumericDimensionType>) -> NumberKind {
    let Some(member) = stated.and_then(|kind| kind.value().ok()) else {
        return NumberKind::Unknown;
    };
    [
        (NumericDimensionTypeMember::ColorVal, NumberKind::ColorValue),
        (NumericDimensionTypeMember::Size, NumberKind::Size),
        (NumericDimensionTypeMember::Val, NumberKind::Value),
        (NumericDimensionTypeMember::X, NumberKind::X),
        (NumericDimensionTypeMember::Y, NumberKind::Y),
    ]
    .into_iter()
    .find_map(|(candidate, kind)| (candidate == member).then_some(kind))
    .unwrap_or(NumberKind::Unknown)
}

fn label_kind(stated: Option<&StringDimensionType>) -> LabelKind {
    let Some(member) = stated.and_then(|kind| kind.value().ok()) else {
        return LabelKind::Unknown;
    };
    [
        (StringDimensionTypeMember::Cat, LabelKind::Category),
        (StringDimensionTypeMember::ColorStr, LabelKind::ColorString),
        (StringDimensionTypeMember::EntityId, LabelKind::EntityId),
    ]
    .into_iter()
    .find_map(|(candidate, kind)| (candidate == member).then_some(kind))
    .unwrap_or(LabelKind::Unknown)
}

/// A `cx:numDim` as numbers: the points of its first `cx:lvl`, of that level's `ptCount`.
fn dimension_numbers(dimension: &NumDim) -> Numbers<'_> {
    let formula = dimension.content.iter().find_map(|item| {
        if let NumericDimensionContent::F(formula) = item {
            Some(&*formula.value)
        } else {
            None
        }
    });
    let first = dimension.content.iter().find_map(|item| {
        if let NumericDimensionContent::LvlNumericLevel(level) = item {
            Some(level)
        } else {
            None
        }
    });
    let Some(level) = first else {
        return empty_numbers(formula.map_or(Source::Literal, Source::Unfilled));
    };
    let (count, uncut) = counted(
        level.pt_count.as_deref(),
        level
            .pt_numeric_value
            .iter()
            .filter_map(|point| unsigned(point.idx.as_deref())),
    );
    Numbers {
        count,
        format: level.format_code.as_deref(),
        points: placed(
            count,
            level.pt_numeric_value.iter().map(|point| {
                (
                    unsigned(point.idx.as_deref()),
                    Number {
                        format: None,
                        text: &point.value,
                    },
                )
            }),
        ),
        source: formula.map_or(Source::Literal, Source::Stored),
        uncut,
    }
}

/// A `cx:strDim` as labels: the points of its first `cx:lvl`, and every level when it holds more
/// than one, all of the first level's `ptCount`, else of the largest index of any level plus one.
fn dimension_labels(dimension: &StrDim) -> Labels<'_> {
    let formula = dimension.content.iter().find_map(|item| {
        if let StringDimensionContent::F(formula) = item {
            Some(&*formula.value)
        } else {
            None
        }
    });
    let levels: Vec<&LvlStringLevel> = dimension
        .content
        .iter()
        .filter_map(|item| {
            if let StringDimensionContent::LvlStringLevel(level) = item {
                Some(&**level)
            } else {
                None
            }
        })
        .collect();
    let Some(first) = levels.first() else {
        return empty_labels(formula.map_or(Source::Literal, Source::Unfilled));
    };
    let (count, uncut) = counted(
        first.pt_count.as_deref(),
        levels
            .iter()
            .flat_map(|level| &level.pt_string_value)
            .filter_map(|point| unsigned(point.idx.as_deref())),
    );
    Labels {
        count,
        format: None,
        levels: if levels.len() > 1 {
            levels
                .iter()
                .map(|level| level_texts(count, level))
                .collect()
        } else {
            Vec::new()
        },
        numbers: false,
        points: placed(
            count,
            first.pt_string_value.iter().map(|point| {
                (
                    unsigned(point.idx.as_deref()),
                    Label {
                        format: None,
                        text: &point.value,
                    },
                )
            }),
        ),
        source: formula.map_or(Source::Literal, Source::Stored),
        uncut,
    }
}

fn level_texts(count: usize, level: &LvlStringLevel) -> Vec<Option<&str>> {
    placed(
        count,
        level
            .pt_string_value
            .iter()
            .map(|point| (unsigned(point.idx.as_deref()), &*point.value)),
    )
}

/// The name a `cx:tx` gives: a literal `cx:v`, or a `cx:f` with the `cx:v` it stores; `None` for
/// a `cx:rich`.
fn extended_name(text: &Tx) -> Option<Text<'_>> {
    let TextContent::TxData(data) = &*text.content else {
        return None;
    };
    let mut items = data.content.iter();
    match items.next()? {
        TextDataContent::F(reference) => {
            let formula: &str = &reference.value;
            let stored = items.find_map(|item| {
                if let TextDataContent::V(value) = item {
                    Some(&*value.value)
                } else {
                    None
                }
            });
            Some(stored.map_or(
                Text {
                    source: Source::Unfilled(formula),
                    text: "",
                },
                |cached| Text {
                    source: Source::Stored(formula),
                    text: cached,
                },
            ))
        }
        TextDataContent::V(value) => Some(Text {
            source: Source::Literal,
            text: &value.value,
        }),
        TextDataContent::Other(_) | _ => None,
    }
}

/// The regions of the map series of `space`, those of `layoutId` `regionMap`, from the geography
/// cache each holds in `cx:layoutPr`, `cx:geography`, `cx:geoCache`, `cx:clear`.
///
/// Each `cx:geoData` of a cache's `cx:geoDataEntityQueryResults` is a region, with one ring for
/// each of its `cx:geoPolygon` elements. \[MS-ODRAWXML\] section 2.24.3.61 defines the polygon:
///
/// > **numPoints:** An integer attribute that specifies the number of latitude and longitude pairs
/// > composing a polygon in the composition of the returned geographic polygon.
/// >
/// > **pcaRings:** A string attribute that specifies a set of latitude and longitude pairs,
/// > compressed using Bing Point Compression Algorithm
/// > (<https://msdn.microsoft.com/en-us/library/jj158958.aspx>), that specifies a polygon in the
/// > composition of the returned geographic polygon.
///
/// That algorithm takes each pair, latitude first, in hundred-thousandths of a degree rounded,
/// as its difference from the pair before, a longitude difference past 180° taken the other way
/// round; doubles each difference and makes a negative one positive less 1; writes the pair as
/// `(lat + lon)(lat + lon + 1)/2 + lat`; and writes that number in base 32, lowest digit first,
/// 32 added to every digit but the last, each digit the character at its place in `A`–`Z`,
/// `a`–`z`, `0`–`9`, `_`, `-`. A ring is those steps undone. A polygon whose `pcaRings` holds
/// another character, ends inside a number, puts a point off the globe, or does not give
/// `numPoints` pairs, is left out and counted in [`Regions::left_out`].
///
/// A region belongs to the data point whose `entityId` dimension names its entity; without that
/// dimension, to each point all of whose names a `cx:geoLocationQuery` states at its levels,
/// where a `cx:geoDataPointQuery` at the latitude and longitude of the query's `cx:geoLocation`
/// maps to the entity. A map series without a geography cache gives no region.
#[must_use = "this only returns the value"]
pub fn regions(space: &chartex::ChartSpace) -> Regions<'_> {
    let mut found = Regions {
        binary: 0,
        left_out: 0,
        list: Vec::new(),
    };
    for (series, node) in space.chart_chart.plot_area.region.series.iter().enumerate() {
        if layout_of(node.layout_id.as_ref()) != Layout::RegionMap {
            continue;
        }
        let Some(cache) = node
            .layout_pr
            .as_deref()
            .and_then(|properties| properties.geography.as_deref())
            .and_then(|geography| geography.geo_cache.as_deref())
        else {
            continue;
        };
        let points = Points::of(data_of(space, node));
        for item in &cache.content {
            match item {
                GeographyCacheContent::Binary(_) => found.binary += 1,
                GeographyCacheContent::Clear(clear) => {
                    let (list, left_out) = points.regions(series, clear);
                    found.list.extend(list);
                    found.left_out += left_out;
                }
                GeographyCacheContent::Other(_) | _ => {}
            }
        }
    }
    found
}

/// Whether two `xsd:double` texts state the same number.
fn same_number(one: Option<&str>, other: Option<&str>) -> bool {
    let parsed = |text: Option<&str>| text?.trim().parse::<f64>().ok();
    matches!(
        (parsed(one), parsed(other)),
        (Some(first), Some(second)) if first.total_cmp(&second).is_eq()
    )
}

/// The ring a `cx:geoPolygon` writes, each point a longitude and a latitude in degrees; `None`
/// when its `pcaRings` is not the point compression algorithm's text of `numPoints` pairs.
fn ring(polygon: &GeoPolygon) -> Option<Vec<(f64, f64)>> {
    let text = polygon.pca_rings.as_deref()?;
    let count: usize = polygon.num_points.as_deref()?.trim().parse().ok()?;
    // Each pair takes one character at least.
    if count > text.len() {
        return None;
    }
    let mut points = Vec::with_capacity(count);
    let (mut latitude, mut longitude) = (0_i64, 0_i64);
    let (mut number, mut digits) = (0_u64, 0_u32);
    for byte in text.bytes() {
        let digit = u64::try_from(PCA_DIGITS.iter().position(|known| *known == byte)?).ok()?;
        number |= (digit & 31) << (5 * digits);
        digits += 1;
        if digit >= 32 {
            if digits == PCA_NUMBER_DIGITS {
                return None;
            }
            continue;
        }
        let (north, east) = unpaired(number)?;
        latitude += north;
        longitude += east;
        longitude += if longitude > HALF_TURN {
            -TURN
        } else if longitude < -HALF_TURN {
            TURN
        } else {
            0
        };
        if latitude.abs() > QUARTER_TURN || longitude.abs() > HALF_TURN || points.len() == count {
            return None;
        }
        points.push((degrees(longitude)?, degrees(latitude)?));
        (number, digits) = (0, 0);
    }
    (digits == 0 && points.len() == count).then_some(points)
}

/// The latitude and the longitude differences one number of the algorithm pairs.
fn unpaired(number: u64) -> Option<(i64, i64)> {
    let sum = ((8 * number + 1).isqrt() - 1) / 2;
    let north = number - sum * (sum + 1) / 2;
    Some((signed(north)?, signed(sum - north)?))
}

/// A difference the algorithm doubled, a negative one made positive less 1.
fn signed(doubled: u64) -> Option<i64> {
    let half = i64::try_from(doubled / 2).ok()?;
    Some(if doubled.is_multiple_of(2) {
        half
    } else {
        -half - 1
    })
}

/// `hundred_thousandths` of a degree in degrees: the `f64` nearest the decimal it writes.
fn degrees(hundred_thousandths: i64) -> Option<f64> {
    format!("{hundred_thousandths}e-5").parse().ok()
}
