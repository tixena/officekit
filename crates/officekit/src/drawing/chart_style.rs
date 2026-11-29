//! The default formatting of a chart's elements under the chart's style.
//!
//! ECMA-376 Part 1, section 21.2.3.46, Tables 1 to 6: for each of the 48 chart styles, the themed
//! line, fill and effect of each kind of chart element with their colours, and the default of its
//! text. Microsoft's styles 101 to 148 of `c14:style` are the standard's 1 to 48 with the
//! exceptions [MS-ODRAWXML] section 2.7.4.1 states.
//!
//! An element's own properties are laid over this default by the caller, who also resolves a
//! themed entry in the theme's format scheme and a colour with [`super::color`].

mod tables;
#[cfg(test)]
mod tests;

use officekit_markup::UserData;
use officekit_markup::chart::ChartSpaceWith;
use officekit_markup::drawing::StSchemeColorValMember;

/// The style of a chart space that states none.
///
/// The standard does not say which style a chart space with no `c:style` takes; a renderer draws
/// such a chart as style 2, measured with Aspose.Cells 24.6.0 (a chart with no `c:style` drawn the
/// same as one with `c:style` 2, and unlike styles 1 and 10).
pub const ABSENT: Option<u8> = Some(2);

/// The font size in points of a chart that states none: "If the chart does not have a font size
/// set, then the default font size is 10".
pub const DEFAULT_SIZE: u32 = 10;

/// 100 percent in thousandths of a percent, the unit of `ST_PositiveFixedPercentage` (section
/// 20.1.10.45).
const WHOLE: i64 = 100_000;

/// A colour made lighter or darker, with the share of the colour that stays, in thousandths of a
/// percent: `DrawingML`'s `a:tint` and `a:shade`.
///
/// The tables write "50% tint of tx1" and "25% shade of dk1"; this module reads them with the
/// standard's definitions of the two changes, so "50% tint of tx1" is `a:tint` of 50 percent on
/// `tx1`. A caller applies the change as an `a:tint` or `a:shade` with this value, for which
/// [`super::color::color`] follows the same definitions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Change {
    /// `a:shade` (section 20.1.2.3.31): "A 10% shade is 10% of the input color combined with 90%
    /// black."
    Shade(u32),
    /// `a:tint` (section 20.1.2.3.34): "A 10% tint is 10% of the input color combined with 90%
    /// white."
    Tint(u32),
}

/// A colour of the tables: a theme colour by its name, with the tint or shade the table states,
/// and the one a data point's place adds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct ChartColour {
    /// The tint or shade the table states: "50% tint of tx1" is [`Change::Tint`] of 50000.
    pub change: Option<Change>,
    /// The theme colour.
    pub name: Scheme,
    /// The tint or shade of a data point's place, applied after [`change`](Self::change): the
    /// fade's, or that of a set of six past the first six points of a pattern.
    pub place_change: Option<Change>,
}

impl ChartColour {
    /// The theme colour `name` with the change `change` the table states.
    #[must_use = "this only builds the value"]
    pub const fn new(name: Scheme, change: Option<Change>) -> Self {
        Self {
            change,
            name,
            place_change: None,
        }
    }
}

/// A kind of chart element, a row of the standard's Table 1, "Chart element defaults".
///
/// The standard's notes: "Other Lines includes Drop Lines, Error Bars, High Low Lines, Leader
/// Lines, Series Lines, and Trendlines. Fills for Data Points (2-D) includes 2-D bar, filled
/// radar, stock, bubble, pie, doughnut and area charts. Fills for Data Points (3-D) includes all
/// 3-D charts. Lines for Data Points includes lines on 2-D line, scatter, bubble, and radar charts.
/// Markers for Data Points includes markers on 2-D line, scatter, and radar charts."
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Element {
    /// Axis.
    Axis,
    /// Axis Title.
    AxisTitle,
    /// Chart Area.
    ChartArea,
    /// Chart Title.
    ChartTitle,
    /// Data Labels.
    DataLabels,
    /// Data Table.
    DataTable,
    /// Down Bars.
    DownBars,
    /// Fills for Data Points (2-D).
    Fill2D,
    /// Fills for Data Points (3-D).
    Fill3D,
    /// Floor.
    Floor,
    /// Legend.
    Legend,
    /// Lines for Data Points.
    Line,
    /// Major Gridlines.
    MajorGridlines,
    /// Markers for Data Points.
    Marker,
    /// Minor Gridlines.
    MinorGridlines,
    /// Other Lines.
    OtherLines,
    /// Plot Area (2-D charts).
    PlotArea2D,
    /// Plot Area (3-D charts).
    PlotArea3D,
    /// Trendline Labels.
    TrendlineLabels,
    /// Up Bars.
    UpBars,
    /// Walls.
    Walls,
}

/// The default of an element under one style before a data point's place is known.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Entry {
    effect: Planned,
    fill: Planned,
    line: Planned,
    width: Option<u8>,
}

/// The default look of a kind of chart element under a chart style.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Look {
    /// The themed effect, its colour `dk1` where it has one.
    pub effect: Themed,
    /// The themed fill.
    pub fill: Themed,
    /// The themed line.
    pub line: Themed,
    /// For lines for data points, the factor Table 5 gives: "The default line width is determined
    /// by the theme, except for lines for data points it is multipled by the line width value given
    /// in the table." `None` for every other element.
    pub line_width: Option<u8>,
}

/// A colour of the tables before a data point's place is known.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Paint {
    Absent,
    /// Table 5's fade over the colour.
    Fade(Scheme),
    Fixed(ChartColour),
    /// A pattern of Table 6, counted from 0.
    Pattern(usize),
}

/// A data point's place among the series, or among the points of a chart's one series.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Place {
    /// The formatting index of the series, or of the point "when there are is one series" (Table
    /// 6's heading), from 0.
    pub index: u32,
    /// The highest formatting index of all series plus one. A value not above `index` is taken
    /// as `index` plus one.
    pub of: u32,
}

impl Place {
    /// The place of an element that is no data point; its value is never read.
    pub const NONE: Self = Self { index: 0, of: 1 };

    /// `of`, raised to `index` plus one when it is not above `index`.
    fn count(self) -> u32 {
        self.of.max(self.index.saturating_add(1))
    }

    /// The place `index` among `of`.
    #[must_use = "this only builds the value"]
    pub const fn new(index: u32, of: u32) -> Self {
        Self { index, of }
    }
}

/// A [`Themed`] before a data point's place is known.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Planned(Strength, Paint);

impl Planned {
    /// The line, fill or effect of the data point at `place`.
    fn at(self, place: Place) -> Themed {
        let Self(strength, paint) = self;
        let colour = match paint {
            Paint::Absent => None,
            Paint::Fade(name) => Some(ChartColour {
                change: None,
                name,
                place_change: change(shade_tint(place)),
            }),
            Paint::Fixed(colour) => Some(colour),
            Paint::Pattern(pattern) => tables::PATTERNS.get(pattern).and_then(|colours| {
                let position = place.index % 6;
                colours
                    .get(usize::try_from(position).ok()?)
                    .map(|colour| ChartColour {
                        place_change: set_change(place),
                        ..*colour
                    })
            }),
        };
        Themed { colour, strength }
    }
}

/// A theme colour of the tables.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Scheme {
    /// `accent1`.
    Accent1,
    /// `accent2`.
    Accent2,
    /// `accent3`.
    Accent3,
    /// `accent4`.
    Accent4,
    /// `accent5`.
    Accent5,
    /// `accent6`.
    Accent6,
    /// `bg1`.
    Bg1,
    /// `dk1`.
    Dk1,
    /// `lt1`.
    Lt1,
    /// `tx1`.
    Tx1,
}

impl Scheme {
    /// The scheme colour name of `a:schemeClr` (section 20.1.10.54), which [`super::scheme`]
    /// gives the colour of.
    #[must_use = "this only returns the value"]
    pub const fn member(self) -> StSchemeColorValMember {
        match self {
            Self::Accent1 => StSchemeColorValMember::Accent1,
            Self::Accent2 => StSchemeColorValMember::Accent2,
            Self::Accent3 => StSchemeColorValMember::Accent3,
            Self::Accent4 => StSchemeColorValMember::Accent4,
            Self::Accent5 => StSchemeColorValMember::Accent5,
            Self::Accent6 => StSchemeColorValMember::Accent6,
            Self::Bg1 => StSchemeColorValMember::Bg1,
            Self::Dk1 => StSchemeColorValMember::Dk1,
            Self::Lt1 => StSchemeColorValMember::Lt1,
            Self::Tx1 => StSchemeColorValMember::Tx1,
        }
    }
}

/// How strong a themed line, fill or effect is: an entry of the theme's list of line, fill or
/// effect styles (section 20.1.4.1.14).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Strength {
    /// The third entry of the list.
    Intense,
    /// The second entry of the list.
    Moderate,
    /// No line, no fill or no effect: the tables' "No Line", "No Fill", "No Effect", "None" and
    /// "N/A".
    None,
    /// The first entry of the list.
    Subtle,
}

/// The default of an element's text under a chart style.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct TextDefault {
    /// Whether the text is bold: "Axis titles and chart titles are bold by default, while all
    /// other chart elements are normal."
    pub bold: bool,
    /// The colour: "The default font color is the same as the Axis & Major Gridlines Line Color",
    /// Table 2's first column, or Microsoft's for a style of 101 to 148. `None` for a style that
    /// is neither 1 to 48 nor 101 to 148.
    pub colour: Option<ChartColour>,
    /// The size in points where the chart states no font size: [`DEFAULT_SIZE`] times
    /// [`size_factor`](Self::size_factor) over 100, but under a style of 101 to 148 as
    /// [MS-ODRAWXML] section 2.7.4.1 states: "the default font size for the chart is 10 points,
    /// and the default font size for the chart title is 18 points".
    pub default_size: u32,
    /// The size in percent of the chart's: "The default font size for each element is the font
    /// size of the chart, except for the title which is always 120% the font size of the chart."
    pub size_factor: u32,
}

/// A themed line, fill or effect with the colour it is applied in.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Themed {
    /// The colour; `None` where the strength is [`Strength::None`] or the tables give none.
    pub colour: Option<ChartColour>,
    /// The entry of the theme's list.
    pub strength: Strength,
}

/// The change of the note's percent: a shade of the colour for a negative one, a tint for a
/// positive one, none for 0.
///
/// The note's −70 is the colour darkened by 70 percent, the start of a fade that runs "linearly
/// interpolated by shade and tint to the listed color": `a:shade` of 30 percent.
fn change(percent: i32) -> Option<Change> {
    let kept = u32::try_from(WHOLE - i64::from(percent.unsigned_abs())).ok()?;
    match percent.signum() {
        -1 => Some(Change::Shade(kept)),
        1 => Some(Change::Tint(kept)),
        _ => None,
    }
}

/// The default look of `element` under the chart style `style`; `place` is a data point's place
/// among the series and is not read for any other element.
///
/// A style of 101 to 148 is Microsoft's: the standard's style 100 less, with the exceptions of
/// [MS-ODRAWXML] section 2.7.4.1 applied. `None` for a style that is neither 1 to 48 nor 101 to
/// 148.
#[must_use = "this only returns the value"]
pub fn look(style: u8, element: Element, place: Place) -> Option<Look> {
    let (standard, microsoft) = table(element);
    let (styles, first) = match style {
        1..=48 => (standard, 1),
        101..=148 => (microsoft, 101),
        _ => return None,
    };
    let entry = styles.get(usize::from(style.checked_sub(first)?))?;
    Some(Look {
        effect: entry.effect.at(place),
        fill: entry.fill.at(place),
        line: entry.line.at(place),
        line_width: entry.width,
    })
}

/// The colour `name` with no change.
const fn plain(name: Scheme) -> ChartColour {
    ChartColour::new(name, None)
}

/// The tint or shade of the set of six a data point of a Table 6 pattern is in: "The colors repeat
/// every 6 data points, but the tint/shade is changed for each set."
///
/// The standard's pictures show the first sets darker and the last lighter but give no amount, so
/// the note's formula of the fade gives it over the sets, counted from 1: the set `s` of `n` sets
/// takes −70 + 140 × (s / (n + 1)), and the first six of a chart with six points or fewer keep
/// their colours.
fn set_change(place: Place) -> Option<Change> {
    let set = place.index / 6;
    let sets = (place.count() - 1) / 6 + 1;
    change(shade_tint(Place::new(set + 1, sets + 1)))
}

/// The colour `name` with a shade of `share` thousandths of a percent.
const fn shade(name: Scheme, share: u32) -> ChartColour {
    ChartColour::new(name, Some(Change::Shade(share)))
}

/// The percent of the fade of Table 5 at `place`, in thousandths of a percent: the first series
/// is darkened most, the last lightened most.
///
/// The standard leaves the two ends to the application ("The starting shade% and ending tint% are
/// determined by the spreadsheet application") and suggests a formula, which this follows with
/// `place.index` and `place.of`: "shade/tint percent = -70 + 140 * (`SeriesFormattingIndex` /
/// (`HighestFormattingIndexOfAllSeriesOnAllGraphs` + 1)) ... Negative outputs are shades, and
/// positive outputs are tints". The result is rounded to the nearest thousandth, a half upward;
/// [`look`] gives it as a [`Change`] with the share that stays, so −70000 is a shade of 30000.
#[must_use = "this only returns the value"]
pub fn shade_tint(place: Place) -> i32 {
    let count = i64::from(place.count());
    let scaled = 140_000 * i64::from(place.index);
    let rounded = (2 * scaled + count) / (2 * count);
    i32::try_from(rounded - 70_000).unwrap_or(i32::MAX)
}

/// The chart style `space` states: its `c14:style` where that is 101 to 148, else its `c:style`
/// where that is 1 to 48. `None` when neither gives a style.
///
/// A caller takes `style_of(space).or(ABSENT)`.
///
/// [MS-ODRAWXML] section 2.7.3.5: where `c14:style` is present, `c:style` "MUST exist, SHOULD be
/// ignored, and MUST have a val attribute equal to the val attribute of this element minus 100".
#[must_use = "this only returns the value"]
pub fn style_of<X>(space: &ChartSpaceWith<X>) -> Option<u8>
where
    X: UserData,
{
    let microsoft = space
        .c14_style
        .as_deref()
        .and_then(|style| style.val.as_deref())
        .and_then(|value| officekit_markup::integer(value, 101, 148));
    let style = microsoft.or_else(|| space.style.as_deref()?.val.as_ref()?.value().ok())?;
    u8::try_from(style).ok()
}

/// The generated tables of `element`: its entry under each of the standard's styles, from style 1,
/// and under each of Microsoft's, from style 101.
fn table(element: Element) -> (&'static [Entry; 48], &'static [Entry; 48]) {
    match element {
        Element::Axis => (&tables::AXIS, tables::MICROSOFT_AXIS),
        Element::AxisTitle => (&tables::AXIS_TITLE, tables::MICROSOFT_AXIS_TITLE),
        Element::ChartArea => (&tables::CHART_AREA, tables::MICROSOFT_CHART_AREA),
        Element::ChartTitle => (&tables::CHART_TITLE, tables::MICROSOFT_CHART_TITLE),
        Element::DataLabels => (&tables::DATA_LABELS, tables::MICROSOFT_DATA_LABELS),
        Element::DataTable => (&tables::DATA_TABLE, tables::MICROSOFT_DATA_TABLE),
        Element::DownBars => (&tables::DOWN_BARS, tables::MICROSOFT_DOWN_BARS),
        Element::Fill2D => (&tables::FILLS_2D, tables::MICROSOFT_FILLS_2D),
        Element::Fill3D => (&tables::FILLS_3D, tables::MICROSOFT_FILLS_3D),
        Element::Floor => (&tables::FLOOR, tables::MICROSOFT_FLOOR),
        Element::Legend => (&tables::LEGEND, tables::MICROSOFT_LEGEND),
        Element::Line => (&tables::LINES, tables::MICROSOFT_LINES),
        Element::MajorGridlines => (&tables::MAJOR_GRIDLINES, tables::MICROSOFT_MAJOR_GRIDLINES),
        Element::Marker => (&tables::MARKERS, tables::MICROSOFT_MARKERS),
        Element::MinorGridlines => (&tables::MINOR_GRIDLINES, tables::MICROSOFT_MINOR_GRIDLINES),
        Element::OtherLines => (&tables::OTHER_LINES, tables::MICROSOFT_OTHER_LINES),
        Element::PlotArea2D => (&tables::PLOT_AREA_2D, tables::MICROSOFT_PLOT_AREA_2D),
        Element::PlotArea3D => (&tables::PLOT_AREA_3D, tables::MICROSOFT_PLOT_AREA_3D),
        Element::TrendlineLabels => (
            &tables::TRENDLINE_LABELS,
            tables::MICROSOFT_TRENDLINE_LABELS,
        ),
        Element::UpBars => (&tables::UP_BARS, tables::MICROSOFT_UP_BARS),
        Element::Walls => (&tables::WALLS, tables::MICROSOFT_WALLS),
    }
}

/// The default of the text of `element` under the chart style `style`.
#[must_use = "this only returns the value"]
pub fn text(style: u8, element: Element) -> TextDefault {
    let colour = look(style, Element::Axis, Place::NONE).and_then(|axis| axis.line.colour);
    let title = matches!(element, Element::ChartTitle);
    let size_factor = if title { 120 } else { 100 };
    let default_size = match style {
        101..=148 if title => tables::MICROSOFT_TITLE_SIZE,
        101..=148 => tables::MICROSOFT_SIZE,
        _ => DEFAULT_SIZE * size_factor / 100,
    };
    TextDefault {
        bold: matches!(element, Element::AxisTitle | Element::ChartTitle),
        colour,
        default_size,
        size_factor,
    }
}

/// The colour `name` with a tint of `share` thousandths of a percent.
const fn tint(name: Scheme, share: u32) -> ChartColour {
    ChartColour::new(name, Some(Change::Tint(share)))
}
