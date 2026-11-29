//! A worksheet table's style, and the differential formats it gives each cell of the table.
//!
//! ECMA-376 Part 1, sections 18.5.1.5, 18.8.40 to 18.8.42 and 18.18.77, and Annex G: the regions
//! of the table a cell is in, and the differential formats they give it, in the order the
//! standard applies them.
//!
//! ```
//! use officekit::xlsx::format::CellFormats;
//! use officekit::xlsx::reference::CellReference;
//! use officekit::xlsx::table::{Region, Styled, TableFormat};
//! use officekit_markup::spreadsheet::{Table, TableStyleTableStyleInfo};
//!
//! let mut info = TableStyleTableStyleInfo::default();
//! info.name = Some("TableStyleMedium2".into());
//! info.show_row_stripes = Some("1".into());
//! let mut table = Table::default();
//! table.r#ref = Some("A1:C4".into());
//! table.style_table_style_info = Some(Box::new(info));
//! let formats = CellFormats::default();
//! let format = TableFormat::new(&table, &formats);
//! assert_eq!(format.styled(), Styled::Builtin);
//! let regions: Vec<Region> = format
//!     .formats(CellReference::new(1, 2))
//!     .iter()
//!     .map(|placed| placed.region)
//!     .collect();
//! assert_eq!(regions, [Region::WholeTable, Region::FirstRowStripe]);
//! ```

mod presets;
#[cfg(test)]
mod tests;

use std::sync::LazyLock;

use officekit_markup::spreadsheet::{
    BackgroundColor, Bold, Border, BorderLineStyles, BottomBorder, DataBarColor, Fill, FillContent,
    Font, FontContent, ForegroundColor, FormatId, Formats, Formatting, HorizontalInnerBorders,
    LeadingEdgeBorderLeft, Pattern, PatternType, StyleSheet, Table, TableStyle,
    TableStyleTableStyleElement, TableStyleType, TableStyleTypeMember, TableStyles, TopBorder,
    TrailingEdgeBorderRight, VerticalInnerBorder,
};
use officekit_xml::values::parse::boolean;

use crate::xlsx::format::{CellFormats, Differential};
use crate::xlsx::reference::{Area, CellReference, area};
use presets::PRESETS;

/// The colour node `$node`, a `color`, `fgColor` or `bgColor`, stating the [`ThemeColour`]
/// `$colour`.
macro_rules! colour {
    ($node:ident, $colour:expr) => {{
        let ThemeColour(theme, tint) = $colour;
        let mut node = $node::default();
        node.theme = Some(theme.into());
        node.tint = tint.map(Into::into);
        Box::new(node)
    }};
}

/// The border line node `$node` with the style `$style` and the [`ThemeColour`] `$colour`.
macro_rules! border_line {
    ($node:ident, $style:expr, $colour:expr) => {{
        let mut node = $node::default();
        node.style = Some(BorderLineStyles::from($style.to_owned()));
        node.data_bar_color = Some(colour!(DataBarColor, $colour));
        Some(Box::new(node))
    }};
}

/// The regions of a table's own formats a column names, in the order [`TableFormat::own`] gives
/// them: `headerRowDxfId`, `dataDxfId` and `totalsRowDxfId` (section 18.5.1.3).
const COLUMN_REGIONS: [Region; 3] = [
    Region::ColumnHeader,
    Region::ColumnData,
    Region::ColumnTotal,
];

/// The table style regions in the order section 18.8.41 lays their formats, first to last.
const ORDER: [Region; 13] = [
    Region::WholeTable,
    Region::FirstColumnStripe,
    Region::SecondColumnStripe,
    Region::FirstRowStripe,
    Region::SecondRowStripe,
    Region::LastColumn,
    Region::FirstColumn,
    Region::HeaderRow,
    Region::TotalRow,
    Region::FirstHeaderCell,
    Region::LastHeaderCell,
    Region::FirstTotalCell,
    Region::LastTotalCell,
];

/// The regions of a table's own formats the table names, in the order [`TableFormat::own`] gives
/// them: `tableBorderDxfId`, `headerRowDxfId`, `headerRowBorderDxfId`, `dataDxfId`,
/// `totalsRowDxfId` and `totalsRowBorderDxfId` (section 18.5.1.2).
const TABLE_REGIONS: [Region; 6] = [
    Region::WholeTable,
    Region::HeaderRow,
    Region::HeaderRow,
    Region::Data,
    Region::TotalRow,
    Region::TotalRow,
];

/// The built-in table styles, each a styles part holding its formats and its one table style,
/// built from the generated table the first time one is asked for.
static PRESET_FORMATS: LazyLock<Vec<CellFormats>> =
    LazyLock::new(|| PRESETS.iter().map(Preset::formats).collect());

/// Which band of a stripe a row or a column is in.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Band {
    First,
    Second,
}

/// One line of a built-in format's border.
#[derive(Clone, Copy, Debug)]
enum BorderLine {
    Bottom,
    Horizontal,
    Left,
    Right,
    Top,
    Vertical,
}

/// Where each of a cell's four sides lies in a region.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Edges {
    pub bottom: Side,
    pub left: Side,
    pub right: Side,
    pub top: Side,
}

/// A differential format that reaches a cell, the region it is the format of, and where the
/// cell's sides lie in that region.
///
/// officekit reads the format's `border` by the region: its `left`, `right`, `top` and `bottom`
/// draw the sides that are [`Side::Outer`], on the region's own boundary, and its `vertical` and
/// `horizontal` the sides that are [`Side::Inner`], between two cells of the region. Section
/// 18.8.4 says of a border's `outline` "A boolean value indicating if left, right, top, and
/// bottom borders should be applied only to outside borders of a cell range", and sections
/// 18.8.44 and 18.8.25 say that `vertical` and `horizontal` give "the color and line style for
/// the vertical inner border(s) of a range of cells" and "the color and line style for the
/// horizontal inner border(s) of a range of cells", "Used in the context of dxf elements only".
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Placed<'styles> {
    pub differential: Differential<'styles>,
    /// Where each side of the cell lies in [`Self::region`].
    pub edges: Edges,
    /// The region the format is the format of.
    pub region: Region,
}

/// A built-in table style of the generated table: its elements, each a `type` and the index of
/// its format in `formats`, its differential formats, and its name.
#[derive(Debug)]
struct Preset {
    elements: &'static [(&'static str, u32)],
    formats: &'static [PresetFormat],
    name: &'static str,
}

impl Preset {
    /// The style as a styles part: its formats as the `dxfs` and its elements, which name them by
    /// `dxfId`, in a `tableStyles` of one `tableStyle`.
    fn formats(&self) -> CellFormats {
        let mut dxfs = Formats::default();
        dxfs.formatting = self.formats.iter().map(PresetFormat::dxf).collect();
        let mut style = TableStyle::default();
        style.name = Some(self.name.into());
        style.table_style_element = self
            .elements
            .iter()
            .map(|&(kind, index)| {
                let mut element = TableStyleTableStyleElement::default();
                element.dxf_id = Some(FormatId::from(index.to_string()));
                element.r#type = Some(TableStyleType::from(kind.to_owned()));
                element
            })
            .collect();
        let mut styles = TableStyles::default();
        styles.table_style.push(style);
        let mut sheet = StyleSheet::default();
        sheet.formats = Some(Box::new(dxfs));
        sheet.table_styles = Some(Box::new(styles));
        CellFormats::from_styles(Some(sheet))
    }
}

/// A built-in format's `patternFill`.
#[derive(Debug)]
struct PresetFill {
    background: ThemeColour,
    foreground: ThemeColour,
    pattern: &'static str,
}

/// A built-in format's `font`: a `b` when `bold`, and its `color`.
#[derive(Debug)]
struct PresetFont {
    bold: bool,
    colour: ThemeColour,
}

/// One differential format of a built-in table style.
#[derive(Debug)]
struct PresetFormat {
    border: &'static [(BorderLine, &'static str, ThemeColour)],
    fill: Option<PresetFill>,
    font: Option<PresetFont>,
}

impl PresetFormat {
    /// The format as a `dxf` of the typed tree.
    fn dxf(&self) -> Formatting {
        let mut dxf = Formatting::default();
        if let Some(stated) = &self.font {
            let mut font = Font::default();
            if stated.bold {
                font.content
                    .push(FontContent::Bold(Box::new(Bold::default())));
            }
            font.content.push(FontContent::DataBarColor(colour!(
                DataBarColor,
                stated.colour
            )));
            dxf.font = Some(Box::new(font));
        }
        if let Some(stated) = &self.fill {
            let mut pattern = Pattern::default();
            pattern.pattern_type = Some(PatternType::from(stated.pattern.to_owned()));
            pattern.foreground_color = Some(colour!(ForegroundColor, stated.foreground));
            pattern.background_color = Some(colour!(BackgroundColor, stated.background));
            let mut fill = Fill::default();
            fill.content = Some(Box::new(FillContent::Pattern(Box::new(pattern))));
            dxf.fill = Some(Box::new(fill));
        }
        if !self.border.is_empty() {
            let mut border = Border::default();
            for &(line, style, colour) in self.border {
                match line {
                    BorderLine::Bottom => {
                        border.bottom = border_line!(BottomBorder, style, colour);
                    }
                    BorderLine::Horizontal => {
                        border.horizontal_inner_borders =
                            border_line!(HorizontalInnerBorders, style, colour);
                    }
                    BorderLine::Left => {
                        border.leading_edge_border_left =
                            border_line!(LeadingEdgeBorderLeft, style, colour);
                    }
                    BorderLine::Right => {
                        border.trailing_edge_border_right =
                            border_line!(TrailingEdgeBorderRight, style, colour);
                    }
                    BorderLine::Top => border.top = border_line!(TopBorder, style, colour),
                    BorderLine::Vertical => {
                        border.vertical_inner = border_line!(VerticalInnerBorder, style, colour);
                    }
                }
            }
            dxf.border = Some(Box::new(border));
        }
        dxf
    }
}

/// A region of a table: one of the 13 a table style formats (section 18.18.77), or one a table's
/// own formats name (sections 18.5.1.2 and 18.5.1.3).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Region {
    /// The data cells of the cell's column: a column's own `dataDxfId`.
    ColumnData,
    /// The header row cells of the cell's column: a column's own `headerRowDxfId`.
    ColumnHeader,
    /// The totals row cells of the cell's column: a column's own `totalsRowDxfId`.
    ColumnTotal,
    /// The data area, every row between the header rows and the totals rows: the table's own
    /// `dataDxfId`.
    Data,
    /// `firstColumn`, "table's first column", every row of it, with `showFirstColumn`.
    FirstColumn,
    /// `firstColumnStripe`, "table's first column stripes": with `showColumnStripes`, the data
    /// rows of the columns of each first band.
    FirstColumnStripe,
    /// `firstHeaderCell`, "table's first header row cell": the header row's cell in the first
    /// column.
    FirstHeaderCell,
    /// `firstRowStripe`, "table's first row stripes": with `showRowStripes`, the data rows of each
    /// first band.
    FirstRowStripe,
    /// `firstTotalCell`, "table's first total row cell": the totals row's cell in the first column.
    FirstTotalCell,
    /// `headerRow`, "table's header row": the first `headerRowCount` rows.
    HeaderRow,
    /// `lastColumn`, "table's last column", every row of it, with `showLastColumn`.
    LastColumn,
    /// `lastHeaderCell`, "table's last header row cell": the header row's cell in the last column.
    LastHeaderCell,
    /// `lastTotalCell`, "table's last total row cell": the totals row's cell in the last column.
    LastTotalCell,
    /// `secondColumnStripe`, "table's second column stripes": with `showColumnStripes`, the data
    /// rows of the columns of each second band.
    SecondColumnStripe,
    /// `secondRowStripe`, "table's second row stripes": with `showRowStripes`, the data rows of
    /// each second band.
    SecondRowStripe,
    /// `totalRow`, "table's total row": the last `totalsRowCount` rows.
    TotalRow,
    /// `wholeTable`, "table's entire content": every cell of the table's range.
    WholeTable,
}

impl Region {
    /// The region a table style element of type `member` formats; `None` for a type of a pivot
    /// table.
    const fn of(member: TableStyleTypeMember) -> Option<Self> {
        match member {
            TableStyleTypeMember::FirstColumn => Some(Self::FirstColumn),
            TableStyleTypeMember::FirstColumnStripe => Some(Self::FirstColumnStripe),
            TableStyleTypeMember::FirstHeaderCell => Some(Self::FirstHeaderCell),
            TableStyleTypeMember::FirstRowStripe => Some(Self::FirstRowStripe),
            TableStyleTypeMember::FirstTotalCell => Some(Self::FirstTotalCell),
            TableStyleTypeMember::HeaderRow => Some(Self::HeaderRow),
            TableStyleTypeMember::LastColumn => Some(Self::LastColumn),
            TableStyleTypeMember::LastHeaderCell => Some(Self::LastHeaderCell),
            TableStyleTypeMember::LastTotalCell => Some(Self::LastTotalCell),
            TableStyleTypeMember::SecondColumnStripe => Some(Self::SecondColumnStripe),
            TableStyleTypeMember::SecondRowStripe => Some(Self::SecondRowStripe),
            TableStyleTypeMember::TotalRow => Some(Self::TotalRow),
            TableStyleTypeMember::WholeTable => Some(Self::WholeTable),
            TableStyleTypeMember::BlankRow
            | TableStyleTypeMember::FirstColumnSubheading
            | TableStyleTypeMember::FirstRowSubheading
            | TableStyleTypeMember::FirstSubtotalColumn
            | TableStyleTypeMember::FirstSubtotalRow
            | TableStyleTypeMember::PageFieldLabels
            | TableStyleTypeMember::PageFieldValues
            | TableStyleTypeMember::SecondColumnSubheading
            | TableStyleTypeMember::SecondRowSubheading
            | TableStyleTypeMember::SecondSubtotalColumn
            | TableStyleTypeMember::SecondSubtotalRow
            | TableStyleTypeMember::ThirdColumnSubheading
            | TableStyleTypeMember::ThirdRowSubheading
            | TableStyleTypeMember::ThirdSubtotalColumn
            | TableStyleTypeMember::ThirdSubtotalRow
            | _ => None,
        }
    }

    /// The place of a stripe among the four band sizes of [`TableFormat`]; `None` for a region
    /// that is no stripe.
    const fn stripe(self) -> Option<usize> {
        match self {
            Self::FirstColumnStripe => Some(0),
            Self::SecondColumnStripe => Some(1),
            Self::FirstRowStripe => Some(2),
            Self::SecondRowStripe => Some(3),
            Self::ColumnData
            | Self::ColumnHeader
            | Self::ColumnTotal
            | Self::Data
            | Self::FirstColumn
            | Self::FirstHeaderCell
            | Self::FirstTotalCell
            | Self::HeaderRow
            | Self::LastColumn
            | Self::LastHeaderCell
            | Self::LastTotalCell
            | Self::TotalRow
            | Self::WholeTable => None,
        }
    }
}

/// Where one side of a cell lies in a region.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Side {
    /// Between the cell and another cell of the region: a border's `vertical` or `horizontal`
    /// draws it.
    Inner,
    /// On the region's boundary, the cell across it outside the region: a border's `left`,
    /// `right`, `top` or `bottom` draws it.
    Outer,
}

/// Which table style answers a table's style name ([`TableFormat::styled`]).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Styled {
    /// The built-in style of the table's name (Annex G).
    Builtin,
    /// The style the workbook's `defaultTableStyle` names, the workbook's own or a built-in one:
    /// no style answers the table's name, or the table names none.
    Default,
    /// No style: neither the table's name nor the default answers.
    Unstyled,
    /// The workbook's own style of the table's name.
    Workbook,
}

/// A worksheet table and its style: the differential formats each cell of the table takes from
/// the style, and those the table names itself.
///
/// It gives the formats and does not lay them: [`CellLook::with`](super::format::CellLook::with)
/// lays one over a cell's look, and whether a cell's own format wins over the table's is the
/// caller's to decide.
#[derive(Clone, Debug)]
pub struct TableFormat<'styles> {
    /// The table's range; `None` when its `ref` is absent or names no area.
    area: Option<Area>,
    /// Each table column's own `headerRowDxfId`, `dataDxfId` and `totalsRowDxfId`, in the order
    /// of [`COLUMN_REGIONS`].
    columns: Vec<[Option<Differential<'styles>>; 3]>,
    header_rows: u32,
    /// The table's own formats, in the order of [`TABLE_REGIONS`].
    own: [Option<Differential<'styles>>; 6],
    /// The band size of the first and the second column stripe and of the first and the second
    /// row stripe, 1 for a stripe the style has no element for.
    sizes: [u32; 4],
    /// The style's format of each region of [`ORDER`]; `None` where the style has none, or where
    /// the table's switch for the region is off.
    style: [Option<Differential<'styles>>; 13],
    styled: Styled,
    totals_rows: u32,
}

impl<'styles> TableFormat<'styles> {
    /// The band of the stripes `sizes`, the first's and the second's, that the row or the column
    /// `index` is in, counted from 0; `None` when both bands are 0 wide.
    fn band(index: i64, sizes: [u32; 2]) -> Option<Band> {
        let [first, second] = sizes.map(i64::from);
        let period = first + second;
        if period == 0 {
            return None;
        }
        Some(if index.rem_euclid(period) < first {
            Band::First
        } else {
            Band::Second
        })
    }

    /// Where each side of `cell` lies in `region`: [`Side::Inner`] when the cell across it is in
    /// the region too.
    fn edges(&self, region: Region, cell: CellReference) -> Edges {
        let column = i64::from(cell.column);
        let row = i64::from(cell.row);
        let side = |across: i64, down: i64| {
            if self.holds(region, cell.column, across, down) {
                Side::Inner
            } else {
                Side::Outer
            }
        };
        Edges {
            bottom: side(column, row + 1),
            left: side(column - 1, row),
            right: side(column + 1, row),
            top: side(column, row - 1),
        }
    }

    /// The differential formats of the table's style that reach `cell`, in the order of section
    /// 18.8.41: the last one wins where two state the same property. A cell outside the table's
    /// range has none.
    ///
    /// A cell is in each region by its words in section 18.18.77, and a region with a switch of
    /// `tableStyleInfo` only when the switch is on: `showFirstColumn`, `showLastColumn`,
    /// `showRowStripes` and `showColumnStripes`. The header row is the first `headerRowCount`
    /// rows, the totals row the last `totalsRowCount` rows, and the data rows those between. Row
    /// stripes alternate over the data rows from the first, the first band then the second, each
    /// as many rows as its element's `size`; column stripes alternate likewise over the columns
    /// from the table's first, in the data rows. A stripe the style has no element for is 1 row or
    /// column, and gives its cells no format. The section names no switch for the four corner
    /// cells: each is the first or the last cell of the header row or of the totals row whatever
    /// `showFirstColumn` and `showLastColumn` say.
    #[must_use = "this only returns the value"]
    pub fn formats(&self, cell: CellReference) -> Vec<Placed<'styles>> {
        ORDER
            .iter()
            .zip(&self.style)
            .filter_map(|(&region, differential)| self.placed(region, *differential, cell))
            .collect()
    }

    /// Whether the cell at `column` and `row`, each from 1, is in `region`; `anchor` is the
    /// column of the cell whose formats are asked for, the one a region of a table column's own
    /// formats is in.
    fn holds(&self, region: Region, anchor: u32, column: i64, row: i64) -> bool {
        let Some(range) = self.area else {
            return false;
        };
        let first_column = i64::from(range.first_column);
        let last_column = i64::from(range.last_column);
        let first_row = i64::from(range.first_row);
        let last_row = i64::from(range.last_row);
        if !(first_column..=last_column).contains(&column) || !(first_row..=last_row).contains(&row)
        {
            return false;
        }
        let first_data_row = first_row + i64::from(self.header_rows);
        let header = row < first_data_row;
        let totals = row > last_row - i64::from(self.totals_rows);
        let data = !header && !totals;
        let stripe = |index: i64, first: usize, band: Band| {
            Self::band(index, [self.sizes[first], self.sizes[first + 1]]) == Some(band)
        };
        match region {
            Region::ColumnData => data && column == i64::from(anchor),
            Region::ColumnHeader => header && column == i64::from(anchor),
            Region::ColumnTotal => totals && column == i64::from(anchor),
            Region::Data => data,
            Region::FirstColumn => column == first_column,
            Region::FirstColumnStripe => data && stripe(column - first_column, 0, Band::First),
            Region::FirstHeaderCell => header && column == first_column,
            Region::FirstRowStripe => data && stripe(row - first_data_row, 2, Band::First),
            Region::FirstTotalCell => totals && column == first_column,
            Region::HeaderRow => header,
            Region::LastColumn => column == last_column,
            Region::LastHeaderCell => header && column == last_column,
            Region::LastTotalCell => totals && column == last_column,
            Region::SecondColumnStripe => data && stripe(column - first_column, 0, Band::Second),
            Region::SecondRowStripe => data && stripe(row - first_data_row, 2, Band::Second),
            Region::TotalRow => totals,
            Region::WholeTable => true,
        }
    }

    /// The table part's root `table` with its style, found in `formats`, the workbook's styles.
    ///
    /// The table's range is its `ref`; it has `headerRowCount` header rows, 1 when it states none
    /// as its schema's default says, and `totalsRowCount` totals rows, 0 when it states none. Each
    /// switch of its `tableStyleInfo` is off when absent. The style is the workbook's `tableStyle`
    /// of the table's name when the workbook has one of that name with elements, else the
    /// built-in style of that name ([`builtin`]); else, as section 18.5.1.5 says "If the style
    /// name does not correspond to the name of a table style then the spreadsheet application
    /// should use default style", the style the `defaultTableStyle` of the workbook's
    /// `tableStyles` names, found by the same two steps; else none ([`Self::styled`]).
    ///
    /// Each element of the style formats the region its `type` names with the workbook's `dxf`
    /// its `dxfId` names, counted from 0; an element of a type a table has not, with no `dxfId`
    /// or with one past the `dxfs`, gives no format. Where the style has two elements of one type,
    /// the last is the region's. A stripe's `size` is 1 when the element states none.
    #[must_use = "this only builds the value"]
    pub fn new(table: &Table, formats: &'styles CellFormats) -> Self {
        let info = table.style_table_style_info.as_deref();
        let switch = |value: Option<&str>| value.and_then(boolean).unwrap_or(false);
        let first_column = switch(info.and_then(|found| found.show_first_column.as_deref()));
        let last_column = switch(info.and_then(|found| found.show_last_column.as_deref()));
        let row_stripes = switch(info.and_then(|found| found.show_row_stripes.as_deref()));
        let column_stripes = switch(info.and_then(|found| found.show_column_stripes.as_deref()));
        let off = |region: Region| {
            (!first_column && region == Region::FirstColumn)
                || (!last_column && region == Region::LastColumn)
                || (!row_stripes
                    && matches!(region, Region::FirstRowStripe | Region::SecondRowStripe))
                || (!column_stripes
                    && matches!(
                        region,
                        Region::FirstColumnStripe | Region::SecondColumnStripe
                    ))
        };
        let (answer, styled) = style(info.and_then(|found| found.name.as_deref()), formats);
        let mut style = [None; 13];
        let mut sizes = [1_u32; 4];
        if let Some((style_formats, table_style)) = answer {
            for element in &table_style.table_style_element {
                let Some(region) = element
                    .r#type
                    .as_ref()
                    .and_then(|kind| kind.value().ok())
                    .and_then(Region::of)
                else {
                    continue;
                };
                if let Some(stripe) = region.stripe() {
                    sizes[stripe] = number(element.size.as_deref()).unwrap_or(1);
                }
                if let Some(at) = ORDER.iter().position(|&listed| listed == region) {
                    style[at] = element
                        .dxf_id
                        .as_ref()
                        .filter(|_| !off(region))
                        .and_then(|id| differential(style_formats, id));
                }
            }
        }
        let own = [
            &table.table_border_dxf_id,
            &table.header_row_dxf_id,
            &table.header_row_border_dxf_id,
            &table.data_dxf_id,
            &table.totals_row_dxf_id,
            &table.totals_row_border_dxf_id,
        ]
        .map(|id| differential(formats, id.as_ref()?));
        let columns = table
            .columns
            .table_column
            .iter()
            .map(|column| {
                [
                    &column.header_row_dxf_id,
                    &column.data_dxf_id,
                    &column.totals_row_dxf_id,
                ]
                .map(|id| differential(formats, id.as_ref()?))
            })
            .collect();
        Self {
            area: table.r#ref.as_deref().and_then(area),
            columns,
            header_rows: number(table.header_row_count.as_deref()).unwrap_or(1),
            own,
            sizes,
            style,
            styled,
            totals_rows: number(table.totals_row_count.as_deref()).unwrap_or(0),
        }
    }

    /// The differential formats the table names itself that reach `cell`, apart from its style:
    /// the table's `tableBorderDxfId`, "what border formatting to apply to the borders of this
    /// table", `headerRowDxfId`, "which format to apply to the header row of this table",
    /// `headerRowBorderDxfId`, `dataDxfId`, "the data area", `totalsRowDxfId` and
    /// `totalsRowBorderDxfId` (section 18.5.1.2), in that order, then the `headerRowDxfId`,
    /// `dataDxfId` and `totalsRowDxfId` of the table column `cell` is in (section 18.5.1.3), the
    /// first `tableColumn` being the range's first column. A cell outside the table's range has
    /// none.
    ///
    /// The cells of a saved file often state the same formatting themselves; whether a drawer
    /// lays these formats as well is the caller's to decide.
    #[must_use = "this only returns the value"]
    pub fn own(&self, cell: CellReference) -> Vec<Placed<'styles>> {
        let column = self.area.and_then(|range| {
            let index = usize::try_from(cell.column.checked_sub(range.first_column)?).ok()?;
            self.columns.get(index)
        });
        let table = TABLE_REGIONS.iter().zip(&self.own);
        let columns = COLUMN_REGIONS.iter().zip(column.into_iter().flatten());
        table
            .chain(columns)
            .filter_map(|(&region, differential)| self.placed(region, *differential, cell))
            .collect()
    }

    /// `differential` as the format of `region` for `cell`; `None` with no format, or when `cell`
    /// is not in the region.
    fn placed(
        &self,
        region: Region,
        differential: Option<Differential<'styles>>,
        cell: CellReference,
    ) -> Option<Placed<'styles>> {
        let found = differential?;
        self.holds(
            region,
            cell.column,
            i64::from(cell.column),
            i64::from(cell.row),
        )
        .then(|| Placed {
            differential: found,
            edges: self.edges(region, cell),
            region,
        })
    }

    /// Which style answers the table's style name.
    #[must_use = "this only returns the value"]
    pub const fn styled(&self) -> Styled {
        self.styled
    }
}

/// A colour of a built-in format: a theme colour and its tint, each as `presetTableStyles.xml`
/// writes it.
#[derive(Clone, Copy, Debug)]
struct ThemeColour(&'static str, Option<&'static str>);

/// The built-in table style `name` of Annex G; `None` for a name that is none of the 60.
///
/// The style is given as a styles part holding its differential formats as its `dxfs` and the
/// style as the one `tableStyle` of its `tableStyles`, whose elements name the formats by
/// `dxfId`, counted from 0. The 60 are generated from the standard's `presetTableStyles.xml`: `TableStyleLight1` to `21`,
/// `TableStyleMedium1` to `28` and `TableStyleDark1` to `11`. The file also holds 84 pivot table
/// styles, `PivotStyleLight1` to `28`, `PivotStyleMedium1` to `28` and `PivotStyleDark1` to `28`,
/// which are not given: a pivot table's style is not read here. The colours are theme colours
/// with tints, as the file states them, which a caller resolves against the workbook's theme as
/// any cell colour.
#[must_use = "this only returns the value"]
pub fn builtin(name: &str) -> Option<&'static StyleSheet> {
    preset(name)?.style_sheet()
}

/// The differential format `id` names in `formats`; `None` for an id that is no number or names
/// no format.
fn differential<'styles>(
    formats: &'styles CellFormats,
    id: &FormatId,
) -> Option<Differential<'styles>> {
    formats.differential(u32::try_from(id.value().ok()?).ok()?)
}

/// The `xsd:unsignedInt` `text` states; `None` when it is absent or no such number.
fn number(text: Option<&str>) -> Option<u32> {
    text?.parse().ok()
}

/// The built-in table style `name` as a styles part.
fn preset(name: &str) -> Option<&'static CellFormats> {
    let index = PRESETS
        .binary_search_by_key(&name, |found| found.name)
        .ok()?;
    PRESET_FORMATS.get(index)
}

/// The workbook's `tableStyle` named `name` that has elements.
fn own_style<'styles>(name: &str, formats: &'styles CellFormats) -> Option<&'styles TableStyle> {
    formats
        .style_sheet()?
        .table_styles
        .as_deref()?
        .table_style
        .iter()
        .find(|found| found.name.as_deref() == Some(name) && !found.table_style_element.is_empty())
}

/// The built-in table style `name`, with the styles part that holds its formats.
fn preset_style(name: &str) -> Option<(&'static CellFormats, &'static TableStyle)> {
    let formats = preset(name)?;
    let found = formats
        .style_sheet()?
        .table_styles
        .as_deref()?
        .table_style
        .first()?;
    Some((formats, found))
}

/// The table style that answers the style name `name` in `formats`, with the styles that hold
/// its formats, and which step found it.
fn style<'styles>(
    name: Option<&str>,
    formats: &'styles CellFormats,
) -> (Option<(&'styles CellFormats, &'styles TableStyle)>, Styled) {
    if let Some(wanted) = name {
        if let Some(found) = own_style(wanted, formats) {
            return (Some((formats, found)), Styled::Workbook);
        }
        if let Some(found) = preset_style(wanted) {
            return (Some(found), Styled::Builtin);
        }
    }
    let default = formats
        .style_sheet()
        .and_then(|sheet| sheet.table_styles.as_deref())
        .and_then(|styles| styles.default_table_style.as_deref())
        .and_then(|wanted| {
            own_style(wanted, formats)
                .map(|found| (formats, found))
                .or_else(|| preset_style(wanted))
        });
    default.map_or((None, Styled::Unstyled), |found| {
        (Some(found), Styled::Default)
    })
}
