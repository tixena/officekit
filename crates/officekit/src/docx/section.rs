//! What a section of a Word file states of its page, as values (ECMA-376 Part 1, section 17.6).
//!
//! Lengths are in twentieths of a point, as the file writes them. Nothing here reads a section's
//! margins or its page size: the caller passes the width of its text area.

#[cfg(test)]
mod tests;

use officekit_markup::Spelling as _;
use officekit_markup::common_simple_types::{
    MeasurementInTwentiethsOfAPoint, MeasurementInTwentiethsOfAPointMember,
};
use officekit_markup::wordprocessing::{
    ColumnDefinitions, DocumentGrid as MarkupDocumentGrid, DocumentGridTypesMember,
    LineNumberingRestartPositionMember, LineNumberingSettings, PageBorderDisplayOptionsMember,
    PageBorderPositioningBaseMember, PageBorderZOrderMember, PageBorders as MarkupPageBorders,
    SingleColumnDefinition, TableCellVerticalAlignment, VerticalAlignmentTypeMember,
};
use officekit_xml::conformance::ConformanceClass;

use super::lines::{BorderLine, universal_twentieths};

/// The units of `w:charSpace` in a point.
const CHAR_SPACE_UNITS_PER_POINT: f64 = 4096.0_f64;

/// `w:num` when absent: the schema's default for `CT_Columns`.
const DEFAULT_COUNT: i64 = 1;

/// `w:start` of `w:lnNumType` when absent (section 17.6.8: the numbering "shall restart at one
/// (the default)").
const DEFAULT_LINE_START: i64 = 1;

/// Twentieths of a point in a point.
const TWENTIETHS_PER_POINT: f64 = 20.0;

/// `w:space` of `w:cols` when absent: the schema's default for `CT_Columns`.
const DEFAULT_SPACE: u64 = 720;

/// The most columns a section has: `CT_Columns` holds at most 45 `w:col`.
const MOST_COLUMNS: u64 = 45;

/// Where a page border's `w:space` is measured from, `w:offsetFrom` of `w:pgBorders` (section
/// 17.6.10).
///
/// "If the value of this attribute is page, then the space attribute on each page border shall be
/// interpreted as the distance from the edge of the page that shall be left before the page
/// border. If the value of this attribute is text, then the space attribute on each page border
/// shall be interpreted as the distance from the text margins that shall be left before the page
/// border." The standard states no default; the schema's default for `CT_PageBorders` is `text`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum BorderBase {
    /// `page`: from the edge of the page.
    Page,
    /// `text`: from the text margins; the default, for an absent or unknown value.
    #[default]
    Text,
}

/// The pages of a section a page border is drawn on, `w:display` of `w:pgBorders` (section
/// 17.6.10).
///
/// "Specifies the pages in this section on which the page border shall be printed. If this
/// attribute is omitted, then the page borders shall be displayed on all pages in this section
/// (equivalent to a value of allPages)."
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum BorderPages {
    /// `allPages`: every page; the default, for an absent or unknown value.
    #[default]
    All,
    /// `firstPage`: the first page only.
    First,
    /// `notFirstPage`: every page but the first.
    NotFirst,
}

/// One text column of a section.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Column {
    /// The space after the column, in twentieths of a point; 0 for the last column.
    pub gap: u32,
    /// The width of the column's text, in twentieths of a point.
    pub width: u32,
}

impl Column {
    /// A column `width` wide with `gap` after it, both in twentieths of a point.
    #[must_use = "this only builds the value"]
    pub const fn new(width: u32, gap: u32) -> Self {
        Self { gap, width }
    }
}

/// The text columns of a section, `w:cols` (section 17.6.4).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Columns {
    /// The columns, from the first to the last; never empty.
    pub columns: Vec<Column>,
    /// `w:sep`: whether "a vertical line shall be drawn in the center of the spacing between each
    /// column".
    pub separator: bool,
}

impl Columns {
    /// The columns `columns`, with a line between each two when `separator` holds.
    #[must_use = "this only builds the value"]
    pub const fn new(columns: Vec<Column>, separator: bool) -> Self {
        Self { columns, separator }
    }
}

/// A section's document grid, `w:docGrid` (section 17.6.5).
///
/// `w:linePitch` "is specified in twentieths of a point, and defines the pitch for each line of
/// text on this page such that the desired number of single spaced lines of text fits on the
/// current page."
///
/// `w:charSpace` is "the number of characters' worth of space to add or remove from the character
/// pitch", stated as "the difference between the desired character pitch and the character pitch
/// for that character in the font size of the Normal font" times 4096; absent is zero.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct DocumentGrid {
    /// The character space in points, the stated value over 4096; 0 when absent or not a number.
    pub char_space: f64,
    /// The type of the grid; `default` when absent.
    pub kind: GridKind,
    /// The line pitch in twentieths of a point that a page layout uses: `None` for a grid of
    /// type `default`, for an absent line pitch and for a line pitch of 0 or less.
    pub line_pitch: Option<u32>,
}

/// The type of a section's document grid, `w:type` of `w:docGrid` (section 17.6.5, `ST_DocGrid`,
/// section 17.18.14).
///
/// The grid "enables precise layout of full-width East Asian language characters within a
/// document by specifying the desired number of characters per line and lines per page". An
/// absent or unknown type is `default`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum GridKind {
    /// `default`: no grid.
    #[default]
    Default,
    /// `lines`: a grid of lines.
    Lines,
    /// `linesAndChars`: a grid of lines and characters.
    LinesAndChars,
    /// `snapToChars`: a grid of lines, with characters snapped to it.
    SnapToChars,
}

/// A section's page borders, `w:pgBorders` (section 17.6.10): "the page borders for each page in
/// this section", one for each of the four sides.
///
/// `w:zOrder` "specifies whether the page border is positioned above or below intersecting texts
/// and objects in this document"; `back` puts it "behind all intersecting text and objects", and
/// `front`, the schema's default for `CT_PageBorders`, above them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct PageBorders {
    /// Where the `space` of each border is measured from.
    pub base: BorderBase,
    /// The bottom border; `None` when absent.
    pub bottom: Option<BorderLine>,
    /// Whether the borders are over the page's content (`w:zOrder` of `front`, or absent or
    /// unknown) rather than under it (`back`).
    pub front: bool,
    /// The left border; `None` when absent.
    pub left: Option<BorderLine>,
    /// The pages the borders are drawn on.
    pub pages: BorderPages,
    /// The right border; `None` when absent.
    pub right: Option<BorderLine>,
    /// The top border; `None` when absent.
    pub top: Option<BorderLine>,
}

/// A section's line numbering, `w:lnNumType` (section 17.6.8).
///
/// "Although each line has an associated line number, only lines which are an even multiple of
/// this value shall be displayed."
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct LineNumbering {
    /// `w:countBy`: the increment of the numbers shown; at least 1.
    pub count_by: u64,
    /// `w:distance` in points: the space between the text margin and the numbers; `None` when
    /// absent or 0, where the placement is implementation-defined.
    pub distance: Option<f64>,
    /// `w:restart`: when the numbering goes back to `start`; `newPage` when absent.
    pub restart: LineNumberRestart,
    /// `w:start`: the number of the first line after a restart; 1 when absent.
    pub start: i64,
}

impl LineNumbering {
    /// A line numbering of the given increment, distance, restart point and starting value.
    #[must_use = "this only returns the value"]
    pub const fn new(
        count_by: u64,
        distance: Option<f64>,
        restart: LineNumberRestart,
        start: i64,
    ) -> Self {
        Self {
            count_by,
            distance,
            restart,
            start,
        }
    }
}

/// When a section's line numbers go back to their starting value, `w:restart` of `w:lnNumType`
/// (section 17.6.8, `ST_LineNumberRestart`, section 17.18.47). An absent or unknown value is
/// `newPage`, the default.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum LineNumberRestart {
    /// `continuous`: the numbering goes on from the end of the previous section, if any.
    Continuous,
    /// `newPage`: the numbering restarts on every page; the default.
    #[default]
    NewPage,
    /// `newSection`: the numbering restarts where the section begins.
    NewSection,
}

/// A section's vertical alignment, `w:vAlign` (section 17.6.23, `ST_VerticalJc`, section
/// 17.18.101).
///
/// "This element specifies the vertical alignment for text on pages in the current section,
/// relative to the top and bottom margins in the main document story on each page." An absent or
/// unknown value is `top`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum VerticalAlignment {
    /// `both`: justified between the margins.
    Both,
    /// `bottom`: at the bottom margin.
    Bottom,
    /// `center`: centered between the margins.
    Center,
    /// `top`: at the top margin; the default.
    #[default]
    Top,
}

/// The columns of a section whose text area is `width` twentieths of a point wide, "from margin to
/// margin": of one width when `equalWidth` holds, else one for each `w:col` (section 17.6.4).
///
/// - An absent `equalWidth` holds, as `ST_OnOff` says of an omitted attribute: "This is the
///   default value for this attribute, and is implied when the parent element is present, but
///   this attribute is omitted" (section 22.9.2.7). The text of `num` and `space` reads an
///   omitted one as off.
/// - Equal widths: `num` columns, 1 when absent, `space` apart, 720 when absent. The standard's
///   arithmetic: "Take width of page (from margin to margin); Divide by number of columns
///   specified in num attribute; For each column, leave space after as defined in the space
///   attribute; Remaining width of each column is the text column width." It reads two ways: the
///   space after every column, the last too, so that a column is `width / num − space`; or the
///   space between columns, so that a column is `(width − space × (num − 1)) / num` and the
///   columns and their gaps fill `width`. This takes the second, as the standard calls `space`
///   "the spacing between text columns"; the last column takes what the division leaves.
/// - Own widths: one column for each `w:col` that has a `w`, in order, its `space` after it, 0
///   when absent; the `num` and the `space` of `w:cols` are ignored.
/// - The last column's gap is 0: "For the last text column in the section, no spacing is allowed
///   after the column, and, if present, any space value is ignored" (section 17.6.3).
///
/// No `w:cols`, a `w:cols` that gives no column, a `num` of 0 or above 45, and a `space` that
/// leaves a column no width give one column as wide as `width`. A value that is no value of its
/// type is as if absent, and so is a `w:col` length no `u32` holds.
#[must_use = "this only returns the value"]
pub fn columns(cols: Option<&ColumnDefinitions>, width: u32) -> Columns {
    let whole = || alloc::vec![Column::new(width, 0)];
    let Some(definitions) = cols else {
        return Columns::new(whole(), false);
    };
    let equal = definitions
        .equal_width
        .as_ref()
        .and_then(|value| value.value().ok())
        .unwrap_or(true);
    let found = if equal {
        equal_widths(definitions, width)
    } else {
        Some(own_widths(&definitions.single_column_definition))
    };
    let separator = definitions
        .sep
        .as_ref()
        .and_then(|value| value.value().ok())
        .unwrap_or(false);
    Columns::new(
        found.filter(|list| !list.is_empty()).unwrap_or_else(whole),
        separator,
    )
}

/// The document grid `found` states; no `w:docGrid` is a grid of type `default` (section 17.6.5).
#[must_use = "this only returns the value"]
pub fn document_grid(found: Option<&MarkupDocumentGrid>) -> DocumentGrid {
    let kind = found
        .and_then(|grid| grid.r#type.as_ref())
        .and_then(|value| value.value().ok())
        .map_or(GridKind::Default, |member| match member {
            DocumentGridTypesMember::Lines => GridKind::Lines,
            DocumentGridTypesMember::LinesAndChars => GridKind::LinesAndChars,
            DocumentGridTypesMember::SnapToChars => GridKind::SnapToChars,
            DocumentGridTypesMember::Default | _ => GridKind::Default,
        });
    let line_pitch = match kind {
        GridKind::Default => None,
        GridKind::Lines | GridKind::LinesAndChars | GridKind::SnapToChars => found
            .and_then(|grid| grid.line_pitch.as_ref())
            .and_then(|value| value.value().ok())
            .filter(|pitch| *pitch > 0)
            .and_then(|pitch| u32::try_from(pitch).ok()),
    };
    let char_space = found
        .and_then(|grid| grid.char_space.as_ref())
        .and_then(|value| value.value().ok())
        .and_then(|space| i32::try_from(space).ok())
        .map_or(0.0_f64, |space| {
            f64::from(space) / CHAR_SPACE_UNITS_PER_POINT
        });
    DocumentGrid {
        char_space,
        kind,
        line_pitch,
    }
}

/// The line numbering `found` states (section 17.6.8).
///
/// `None` for no `w:lnNumType` and for a `countBy` that is missing, 0, negative or no value, where
/// "no line numbering shall be applied to the section". `start` is 1 and `restart` is `newPage`
/// when absent or no value; a `distance` of 0, absent or no value is `None`.
#[must_use = "this only returns the value"]
pub fn line_numbering(found: Option<&LineNumberingSettings>) -> Option<LineNumbering> {
    let settings = found?;
    let count_by = settings
        .count_by
        .as_ref()
        .and_then(|value| value.value().ok())
        .and_then(|count| u64::try_from(count).ok())
        .filter(|count| *count > 0)?;
    let distance = settings
        .distance
        .as_ref()
        .and_then(twentieths)
        .filter(|twips| *twips > 0)
        .and_then(|twips| u32::try_from(twips).ok())
        .map(|twips| f64::from(twips) / TWENTIETHS_PER_POINT);
    let restart = match settings
        .restart
        .as_ref()
        .and_then(|value| value.value().ok())
    {
        Some(LineNumberingRestartPositionMember::Continuous) => LineNumberRestart::Continuous,
        Some(LineNumberingRestartPositionMember::NewSection) => LineNumberRestart::NewSection,
        _ => LineNumberRestart::NewPage,
    };
    let start = settings
        .start
        .as_ref()
        .and_then(|value| value.value().ok())
        .unwrap_or(DEFAULT_LINE_START);
    Some(LineNumbering::new(count_by, distance, restart, start))
}

/// The page borders `found` states, each attribute with its default (section 17.6.10); an unknown
/// attribute value is as if absent.
#[must_use = "this only returns the value"]
pub fn page_borders(found: &MarkupPageBorders) -> PageBorders {
    let base = match found
        .offset_from
        .as_ref()
        .and_then(|value| value.value().ok())
    {
        Some(PageBorderPositioningBaseMember::Page) => BorderBase::Page,
        _ => BorderBase::Text,
    };
    let pages = match found.display.as_ref().and_then(|value| value.value().ok()) {
        Some(PageBorderDisplayOptionsMember::FirstPage) => BorderPages::First,
        Some(PageBorderDisplayOptionsMember::NotFirstPage) => BorderPages::NotFirst,
        _ => BorderPages::All,
    };
    let front = !matches!(
        found.z_order.as_ref().and_then(|value| value.value().ok()),
        Some(PageBorderZOrderMember::Back)
    );
    PageBorders {
        base,
        bottom: found.bottom_border.as_deref().map(BorderLine::from),
        front,
        left: found.left_border.as_deref().map(BorderLine::from),
        pages,
        right: found.right_border.as_deref().map(BorderLine::from),
        top: found.top_border.as_deref().map(BorderLine::from),
    }
}

/// The vertical alignment `found` states; no `w:vAlign` is `top` (section 17.6.23). The element
/// is the same type as a table cell's.
#[must_use = "this only returns the value"]
pub fn vertical_alignment(found: Option<&TableCellVerticalAlignment>) -> VerticalAlignment {
    match found
        .and_then(|element| element.val.as_ref())
        .and_then(|value| value.value().ok())
    {
        Some(VerticalAlignmentTypeMember::Both) => VerticalAlignment::Both,
        Some(VerticalAlignmentTypeMember::Bottom) => VerticalAlignment::Bottom,
        Some(VerticalAlignmentTypeMember::Center) => VerticalAlignment::Center,
        _ => VerticalAlignment::Top,
    }
}

/// `num` columns of one width `space` apart filling `width`, the last taking the remainder;
/// `None` when `num` is out of range or a column would have no width.
fn equal_widths(definitions: &ColumnDefinitions, width: u32) -> Option<Vec<Column>> {
    let stated = definitions
        .num
        .as_ref()
        .and_then(|value| value.value().ok())
        .unwrap_or(DEFAULT_COUNT);
    let count = u64::try_from(stated)
        .ok()
        .filter(|number| (1..=MOST_COLUMNS).contains(number))?;
    let space = definitions
        .space
        .as_ref()
        .and_then(twentieths)
        .unwrap_or(DEFAULT_SPACE);
    let room = u64::from(width).checked_sub(space.checked_mul(count - 1)?)?;
    let each = room / count;
    if each == 0 {
        return None;
    }
    let column = u32::try_from(each).ok()?;
    let gap = u32::try_from(space).ok()?;
    let last = u32::try_from(each + room % count).ok()?;
    let mut found = alloc::vec![Column::new(column, gap); usize::try_from(count - 1).ok()?];
    found.push(Column::new(last, 0));
    Some(found)
}

/// One column for each of `definitions` that has a `w`, the last with no gap after it.
fn own_widths(definitions: &[SingleColumnDefinition]) -> Vec<Column> {
    let mut found: Vec<Column> = definitions
        .iter()
        .filter_map(|definition| {
            let width = u32::try_from(twentieths(definition.w.as_ref()?)?).ok()?;
            let gap = definition
                .space
                .as_ref()
                .and_then(twentieths)
                .and_then(|space| u32::try_from(space).ok())
                .unwrap_or(0);
            Some(Column::new(width, gap))
        })
        .collect();
    if let Some(last) = found.last_mut() {
        last.gap = 0;
    }
    found
}

/// An `ST_TwipsMeasure` in twentieths of a point; `None` for a text that is no value.
pub(super) fn twentieths(measure: &MeasurementInTwentiethsOfAPoint) -> Option<u64> {
    let number = match measure.value().ok()? {
        MeasurementInTwentiethsOfAPointMember::UnsignedDecimalNumberValue(number) => number,
        MeasurementInTwentiethsOfAPointMember::PositiveUniversalMeasurement(found) => {
            universal_twentieths(
                &measure.spelling(ConformanceClass::Transitional),
                found.unit,
            )?
        }
        _ => return None,
    };
    u64::try_from(number).ok()
}
