//! A `DrawingML` table's style laid over its cells (ECMA-376 Part 1, sections 20.1.4.2 and
//! 21.1.3.15): which of a style's thirteen parts reach a cell, and what they give it.
//!
//! A cell's fill, the lines of its edges and its text properties are its own `a:tcPr` over the
//! parts that reach it; the table's background is its own fill over the style's `a:tblBg`.
//! Drawing the lines is the caller's; [`TableFormat::shared`] gives the one line of an edge two
//! cells share.

#[cfg(test)]
mod tests;

use core::ops::Range;

use officekit_markup::common_simple_types::Guid;
use officekit_markup::drawing::{
    Band1Horizontal, Band1Vertical, Band2Horizontal, Band2Vertical, ColorContent,
    EffectPropertiesContent, FillPropertiesContent, FirstColumn, FirstRow,
    FontCollectionIndexMember, FontFontCollection, LastColumn, LastRow, NortheastCell,
    NorthwestCell, OnOffStyleType, OnOffStyleTypeMember, SoutheastCell, SouthwestCell,
    TableBackground, TableBackgroundEffectContent, TableCellBorders, TableCellProperties,
    TableCellStyle, TableCellTextStyle, TableCellTextStyleFontContent, TableProperties,
    TablePropertiesStyleContent, TableStyle, TableStyleList, TableStyleTblStyle,
    ThemeableFillStyleContent, ThemeableLineStyleContent, WholeTable,
};
use officekit_xml::values::parse::boolean;

use super::color::{Rgba, color};
use super::shape::{
    CellEdge, Effect, Fill, Formats, Line, cell_line, read_effects, read_fill, referenced_effects,
    referenced_fill, referenced_line, stated_line,
};
use super::solid::{self, Cell};

/// Implements `From<&part>` for [`PartStyle`] for each `CT_TablePartStyle` node given but
/// `a:wholeTbl`, whose fields are named otherwise.
macro_rules! part_style {
    ($($part:ty),+ $(,)?) => {$(
        impl<'style> From<&'style $part> for PartStyle<'style> {
            fn from(part: &'style $part) -> Self {
                Self {
                    cell: part.table_cell_style.as_deref(),
                    text: part.table_cell_text_style.as_deref(),
                }
            }
        }
    )+};
}

/// Implements `From<&style>` for [`Style`] for each `CT_TableStyle` node given: `a:tableStyle`
/// and `a:tblStyle` are one schema type read into two node types.
macro_rules! table_style {
    ($($style:ty),+ $(,)?) => {$(
        impl<'style> From<&'style $style> for Style<'style> {
            fn from(style: &'style $style) -> Self {
                Self {
                    background: style.table_background.as_deref(),
                    parts: ORDER.map(|part| match part {
                        Part::Band1Horizontal => {
                            style.band_1_horizontal.as_deref().map(PartStyle::from)
                        }
                        Part::Band1Vertical => {
                            style.band_1_vertical.as_deref().map(PartStyle::from)
                        }
                        Part::Band2Horizontal => {
                            style.band_2_horizontal.as_deref().map(PartStyle::from)
                        }
                        Part::Band2Vertical => {
                            style.band_2_vertical.as_deref().map(PartStyle::from)
                        }
                        Part::FirstColumn => style.first_column.as_deref().map(PartStyle::from),
                        Part::FirstRow => style.first_row.as_deref().map(PartStyle::from),
                        Part::LastColumn => style.last_column.as_deref().map(PartStyle::from),
                        Part::LastRow => style.last_row.as_deref().map(PartStyle::from),
                        Part::NortheastCell => style.northeast_cell.as_deref().map(PartStyle::from),
                        Part::NorthwestCell => style.northwest_cell.as_deref().map(PartStyle::from),
                        Part::SoutheastCell => style.southeast_cell.as_deref().map(PartStyle::from),
                        Part::SouthwestCell => style.southwest_cell.as_deref().map(PartStyle::from),
                        Part::WholeTable => style.whole_table.as_deref().map(PartStyle::from),
                    }),
                }
            }
        }
    )+};
}

/// The bits of [`TableFormat`]'s switches, one for each attribute of `a:tblPr` that turns parts
/// on (section 21.1.3.15). The schema gives each the default `false`.
const BAND_COLUMNS: u8 = 1;
const BAND_ROWS: u8 = 1 << 1;
const FIRST_COLUMN: u8 = 1 << 2;
const FIRST_ROW: u8 = 1 << 3;
const LAST_COLUMN: u8 = 1 << 4;
const LAST_ROW: u8 = 1 << 5;

/// The parts of a table style, each laid over those before it where two state the same thing.
///
/// The standard states no order between parts. This one is officekit's: layoutkit measures it
/// against another engine's drawing of the same tables, and a measurement that contradicts it
/// changes this list.
pub const ORDER: [Part; 13] = [
    Part::WholeTable,
    Part::Band1Horizontal,
    Part::Band2Horizontal,
    Part::Band1Vertical,
    Part::Band2Vertical,
    Part::LastColumn,
    Part::FirstColumn,
    Part::LastRow,
    Part::FirstRow,
    Part::NorthwestCell,
    Part::NortheastCell,
    Part::SouthwestCell,
    Part::SoutheastCell,
];

/// Which way two cells that share an edge stand.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Between {
    /// The first is left of the second: the first's right edge and the second's left.
    Columns,
    /// The first is above the second: the first's bottom edge and the second's top.
    Rows,
}

impl Between {
    /// The edge of the first cell and the edge of the second that are the one they share.
    const fn edges(self) -> (CellEdge, CellEdge) {
        match self {
            Self::Columns => (CellEdge::Right, CellEdge::Left),
            Self::Rows => (CellEdge::Bottom, CellEdge::Top),
        }
    }
}

/// The background of a table: the shape as large as the whole table behind its cells (section
/// 20.1.4.2.25).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Background {
    /// The table's own `a:effectLst` or `a:effectDag` in `a:tblPr`, else the `a:effect` or
    /// `a:effectRef` of the style's `a:tblBg`, read as a shape's effects; empty when neither.
    pub effect: Vec<Effect>,
    /// The table's own fill in `a:tblPr`, else the `a:fill` or `a:fillRef` of the style's
    /// `a:tblBg`; [`Fill::None`] when neither.
    pub fill: Fill,
}

/// The font a table style's `a:tcTxStyle` gives a cell's text (section 20.1.4.2.30).
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum CellFont {
    /// `a:font`: the typefaces it states, as stated (section 20.1.4.2.13).
    Stated(FontFontCollection),
    /// `a:fontRef`: the theme's major or minor font, or `none` (section 20.1.4.1.17).
    Theme(FontCollectionIndexMember),
}

/// What is in force for one cell of a table: its own `a:tcPr` over the parts of the table's style
/// that reach it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CellFormat {
    bottom: Option<Line>,
    bottom_left_to_top_right: Option<Line>,
    fill: Fill,
    left: Option<Line>,
    right: Option<Line>,
    solid: Option<Cell>,
    /// The edges whose line the cell or a part of the style states.
    stated: Vec<CellEdge>,
    text: CellText,
    top: Option<Line>,
    top_left_to_bottom_right: Option<Line>,
}

impl CellFormat {
    /// The cell's fill: its own from its `a:tcPr` when it states one, `a:noFill` included, else
    /// that of the last part in [`ORDER`] whose `a:tcStyle` states an `a:fill` or an `a:fillRef`
    /// (sections 20.1.4.2.9 and 20.1.4.2.10); [`Fill::None`] when none does.
    #[must_use = "this only returns the value"]
    pub fn fill(&self) -> Fill {
        self.fill.clone()
    }

    /// Whether the cell or a part of the style states the line of `edge`, one that names no line of
    /// the theme included.
    #[must_use = "this only returns the value"]
    pub fn is_stated(&self, edge: CellEdge) -> bool {
        self.stated.contains(&edge)
    }

    /// The line of `edge`: the cell's own, as [`cell_line`] reads it, when it states one, else the
    /// style's; `None` when neither gives one.
    ///
    /// The style's is that of the last part in [`ORDER`] whose `a:tcBdr` states it (section
    /// 20.1.4.2.28). An edge on the outline of the part's region (the table for `a:wholeTbl`, the
    /// row for `a:firstRow`, the one row or column for a band, the one cell for a corner) takes
    /// the part's `left`, `right`, `top` or `bottom`; an edge between two cells of the region takes
    /// its `insideV` or `insideH`. The diagonals take `tl2br` and `tr2bl`. That reading is
    /// officekit's, measured with [`ORDER`]. An `a:lnRef` is read as a shape's, in its own colour
    /// for `phClr`, and one that names no line style of the theme gives no line.
    #[must_use = "this only returns the value"]
    pub fn line(&self, edge: CellEdge) -> Option<Line> {
        match edge {
            CellEdge::Bottom => self.bottom.clone(),
            CellEdge::BottomLeftToTopRight => self.bottom_left_to_top_right.clone(),
            CellEdge::Left => self.left.clone(),
            CellEdge::Right => self.right.clone(),
            CellEdge::Top => self.top.clone(),
            CellEdge::TopLeftToBottomRight => self.top_left_to_bottom_right.clone(),
        }
    }

    /// The cell's 3-D form: its own `a:cell3D` from its `a:tcPr` when it states one, else that of
    /// the last part in [`ORDER`] whose `a:tcStyle` states one (sections 21.1.3.1 and
    /// 20.1.4.2.29); `None` when none does.
    #[must_use = "this only returns the value"]
    pub fn solid(&self) -> Option<Cell> {
        self.solid.clone()
    }

    /// The text properties the style gives the cell.
    #[must_use = "this only returns the value"]
    pub fn text(&self) -> CellText {
        self.text.clone()
    }
}

/// The text properties a table style gives a cell, each from the `a:tcTxStyle` of the last part
/// in [`ORDER`] that states it (section 20.1.4.2.30).
///
/// A run's own properties are not laid over these: the caller lays a run's own over them, as it
/// does for a shape's text.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct CellText {
    /// `b`: `on` or `off`; `def`, "follow parent settings" (section 20.1.10.36), leaves the part
    /// below in force. `None` when no part turns it on or off.
    pub bold: Option<bool>,
    /// The colour the part states, else the colour of its `a:fontRef`; `None` when no part states
    /// one or nothing gives the one stated.
    pub color: Option<Rgba>,
    /// `a:font` or `a:fontRef`; `None` when no part states one.
    pub font: Option<CellFont>,
    /// `i`, as `bold` is read.
    pub italic: Option<bool>,
}

/// One of the thirteen parts of a table style (sections 20.1.4.2.1 to 20.1.4.2.34).
///
/// Which parts reach a cell, by the switches of `a:tblPr`, each off when absent:
///
/// - `wholeTbl` reaches every cell. The standard writes that it is "applied to the table as a
///   whole when it is in its default state with no formatting options (first row, last row, etc)
///   enabled" (section 20.1.4.2.34); officekit reads it as the base every other part lays over.
/// - `firstRow`, `lastRow`, `firstCol` and `lastCol` reach the cells of their row or column when
///   their switch is on.
/// - "Two different row formatting are applied to the table alternating in order to create a
///   banding effect" (section 20.1.4.2.1): with `bandRow` on, rows alternate between `band1H` and
///   `band2H`, counted from the row after the first when `firstRow` is on, and stopping before the
///   last row when `lastRow` is on, whether or not the style holds those rows' parts. `band1V` and
///   `band2V` alternate over columns likewise with `bandCol`, `firstCol` and `lastCol`.
/// - `neCell` is "the cell in the northeast corner of a table when both the first row formatting
///   and last column formatting are enabled. This formatting is only applied to the single cell
///   which overlaps between the two formatting options" (section 20.1.4.2.20); `nwCell`, `swCell`
///   and `seCell` likewise with their row's and column's switches.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Part {
    /// `a:band1H`.
    Band1Horizontal,
    /// `a:band1V`.
    Band1Vertical,
    /// `a:band2H`.
    Band2Horizontal,
    /// `a:band2V`.
    Band2Vertical,
    /// `a:firstCol`.
    FirstColumn,
    /// `a:firstRow`.
    FirstRow,
    /// `a:lastCol`.
    LastColumn,
    /// `a:lastRow`.
    LastRow,
    /// `a:neCell`.
    NortheastCell,
    /// `a:nwCell`.
    NorthwestCell,
    /// `a:seCell`.
    SoutheastCell,
    /// `a:swCell`.
    SouthwestCell,
    /// `a:wholeTbl`.
    WholeTable,
}

/// What one part of a style holds for a cell.
#[derive(Clone, Copy, Debug)]
struct PartStyle<'style> {
    cell: Option<&'style TableCellStyle>,
    text: Option<&'style TableCellTextStyle>,
}

impl<'style> From<&'style WholeTable> for PartStyle<'style> {
    fn from(part: &'style WholeTable) -> Self {
        Self {
            cell: part.cell_style.as_deref(),
            text: part.cell_text_style.as_deref(),
        }
    }
}

/// Where a cell is in its table: its first row and column, and the rows and columns it spans.
///
/// A cell that spans several rows or columns takes the parts of its first row and its first
/// column, and is in the last row or column when its span reaches it. That reading is officekit's.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Position {
    /// The cell's first column, from 0.
    pub column: usize,
    /// How many columns the cell spans; 0 is read as 1.
    pub columns: usize,
    /// The cell's first row, from 0.
    pub row: usize,
    /// How many rows the cell spans; 0 is read as 1.
    pub rows: usize,
}

impl Position {
    /// The column after the last the cell spans.
    fn end_column(self) -> usize {
        self.column.saturating_add(self.columns.max(1))
    }

    /// The row after the last the cell spans.
    fn end_row(self) -> usize {
        self.row.saturating_add(self.rows.max(1))
    }

    /// The cell of one row and one column at `row` and `column`, from 0.
    #[must_use = "this only builds the value"]
    pub const fn new(row: usize, column: usize) -> Self {
        Self::spanning(row, column, 1, 1)
    }

    /// The cell at `row` and `column`, from 0, that spans `rows` rows and `columns` columns.
    #[must_use = "this only builds the value"]
    pub const fn spanning(row: usize, column: usize, rows: usize, columns: usize) -> Self {
        Self {
            column,
            columns,
            row,
            rows,
        }
    }
}

/// The rows and columns a part covers, whose outline its outer lines draw.
struct Region {
    columns: Range<usize>,
    rows: Range<usize>,
}

/// The parts and the background of one table style, `a:tableStyle` or `a:tblStyle`.
#[derive(Clone, Copy, Debug)]
struct Style<'style> {
    background: Option<&'style TableBackground>,
    /// Each part of [`ORDER`] the style holds, in its place.
    parts: [Option<PartStyle<'style>>; 13],
}

/// Which style a table's `a:tblPr` names, and whether it was found.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Styled {
    /// The table holds an `a:tableStyle`, or its `a:tableStyleId` names a style of the list.
    Found,
    /// The table's `a:tableStyleId` names a style no style of the list answers.
    Missing,
    /// The table names no style.
    None,
}

/// A table's style and the switches of its `a:tblPr`, from which a cell's formatting in force is
/// asked by the cell's place (sections 20.1.4.2 and 21.1.3.15).
#[derive(Clone, Debug)]
pub struct TableFormat<'table> {
    columns: usize,
    /// The table's own `a:effectLst` or `a:effectDag`.
    effects: Option<&'table EffectPropertiesContent>,
    /// The table's own fill.
    fill: Option<&'table FillPropertiesContent>,
    rows: usize,
    style: Option<Style<'table>>,
    styled: Styled,
    /// The bits of the switches that are on.
    switches: u8,
}

impl<'table> TableFormat<'table> {
    /// Whether `part` reaches the cell at `position`.
    fn applies(&self, part: Part, position: Position) -> bool {
        let first_row = self.on(FIRST_ROW) && position.row == 0;
        let last_row = self.on(LAST_ROW) && position.end_row() >= self.rows;
        let first_column = self.on(FIRST_COLUMN) && position.column == 0;
        let last_column = self.on(LAST_COLUMN) && position.end_column() >= self.columns;
        match part {
            Part::Band1Horizontal | Part::Band2Horizontal => {
                self.row_band(position.row) == Some(part)
            }
            Part::Band1Vertical | Part::Band2Vertical => {
                self.column_band(position.column) == Some(part)
            }
            Part::FirstColumn => first_column,
            Part::FirstRow => first_row,
            Part::LastColumn => last_column,
            Part::LastRow => last_row,
            Part::NortheastCell => first_row && last_column,
            Part::NorthwestCell => first_row && first_column,
            Part::SoutheastCell => last_row && last_column,
            Part::SouthwestCell => last_row && first_column,
            Part::WholeTable => true,
        }
    }

    /// The table's background, its colours worked out with `formats`.
    #[must_use = "this only returns the value"]
    pub fn background(&self, formats: Formats<'_>) -> Background {
        let styled = self.style.and_then(|found| found.background);
        let fill = self
            .fill
            .map(|own| read_fill(own, formats.colors, None))
            .or_else(|| themeable_fill(styled?.themeable_fill_style_content.as_deref()?, formats))
            .unwrap_or(Fill::None);
        let effect = self
            .effects
            .and_then(|own| read_effects(own, formats.colors, None))
            .or_else(|| match styled?.effect_content.as_deref()? {
                TableBackgroundEffectContent::Effect(effect) => {
                    read_effects(&effect.content, formats.colors, None)
                }
                TableBackgroundEffectContent::EffectReference(reference) => {
                    referenced_effects(reference, formats)
                }
                TableBackgroundEffectContent::Other(_) | _ => None,
            })
            .unwrap_or_default();
        Background { effect, fill }
    }

    /// The rows or columns, of `count`, that bands alternate over: all of them but the first when
    /// the switch `first` is on and the last when `last` is on.
    const fn bands(&self, count: usize, first: u8, last: u8) -> Range<usize> {
        let start = if self.on(first) { 1 } else { 0 };
        let end = if self.on(last) {
            count.saturating_sub(1)
        } else {
            count
        };
        start..end
    }

    /// What is in force for the cell at `position` whose own properties are `own`: its own over
    /// the parts of the table's style that reach it, colours worked out with `formats`.
    #[must_use = "this only returns the value"]
    pub fn cell(
        &self,
        position: Position,
        own: Option<&TableCellProperties>,
        formats: Formats<'_>,
    ) -> CellFormat {
        let layers = self.layers(position);
        let mut stated = Vec::new();
        let [
            bottom,
            bottom_left_to_top_right,
            left,
            right,
            top,
            top_left_to_bottom_right,
        ] = [
            CellEdge::Bottom,
            CellEdge::BottomLeftToTopRight,
            CellEdge::Left,
            CellEdge::Right,
            CellEdge::Top,
            CellEdge::TopLeftToBottomRight,
        ]
        .map(|edge| {
            let found = own
                .and_then(|properties| cell_line(properties, edge, formats))
                .map(Some)
                .or_else(|| {
                    let (_rank, line) = self.style_line(&layers, position, edge, formats)?;
                    Some(line)
                });
            if found.is_some() {
                stated.push(edge);
            }
            found.flatten()
        });
        let fill = own
            .and_then(|properties| properties.content.as_deref())
            .map_or_else(
                || style_fill(&layers, formats),
                |content| read_fill(content, formats.colors, None),
            );
        let solid = own.and_then(solid::cell).or_else(|| {
            layers
                .iter()
                .rev()
                .find_map(|(_part, held)| held.cell?.cell_3_d.as_deref())
                .map(solid::cell_form)
        });
        CellFormat {
            bottom,
            bottom_left_to_top_right,
            fill,
            left,
            right,
            solid,
            stated,
            text: style_text(&layers, formats),
            top,
            top_left_to_bottom_right,
        }
    }

    /// The band of columns `column` is in; `None` when `bandCol` is off or it is in none.
    fn column_band(&self, column: usize) -> Option<Part> {
        if !self.on(BAND_COLUMNS) {
            return None;
        }
        let bands = self.bands(self.columns, FIRST_COLUMN, LAST_COLUMN);
        Some(if first_band(column, bands)? {
            Part::Band1Vertical
        } else {
            Part::Band2Vertical
        })
    }

    /// The parts of the style that reach `position` and that the style holds, in [`ORDER`].
    fn layers(&self, position: Position) -> Vec<(Part, PartStyle<'table>)> {
        let Some(style) = self.style else {
            return Vec::new();
        };
        ORDER
            .into_iter()
            .zip(style.parts)
            .filter_map(|(part, held)| Some((part, held?)))
            .filter(|&(part, _)| self.applies(part, position))
            .collect()
    }

    /// The format of a table whose `a:tblPr` is `properties`, in a presentation whose table
    /// styles are `styles`, of `size` rows and columns.
    ///
    /// The style is the `a:tableStyle` the table holds when it holds one, else the style of
    /// `styles` whose `styleId` is the table's `a:tableStyleId`.
    #[must_use = "this only builds the value"]
    pub fn new(
        properties: Option<&'table TableProperties>,
        styles: Option<&'table TableStyleList>,
        (rows, columns): (usize, usize),
    ) -> Self {
        let switch = |value: Option<&str>, bit: u8| {
            if value.and_then(boolean).unwrap_or(false) {
                bit
            } else {
                0
            }
        };
        let switches = properties.map_or(0, |found| {
            switch(found.band_col.as_deref(), BAND_COLUMNS)
                | switch(found.band_row.as_deref(), BAND_ROWS)
                | switch(found.first_col.as_deref(), FIRST_COLUMN)
                | switch(found.first_row.as_deref(), FIRST_ROW)
                | switch(found.last_col.as_deref(), LAST_COLUMN)
                | switch(found.last_row.as_deref(), LAST_ROW)
        });
        let (style, outcome) = match properties.and_then(|found| found.style_content.as_deref()) {
            Some(TablePropertiesStyleContent::TableStyle(inline)) => {
                (Some(Style::from(&**inline)), Styled::Found)
            }
            Some(TablePropertiesStyleContent::TableStyleID(id)) => styles
                .and_then(|list| {
                    list.table_style_tbl_style.iter().find(|listed| {
                        listed
                            .style_id
                            .as_ref()
                            .is_some_and(|found| guid(found) == guid(&id.value))
                    })
                })
                .map_or((None, Styled::Missing), |listed| {
                    (Some(Style::from(listed)), Styled::Found)
                }),
            Some(TablePropertiesStyleContent::Other(_) | _) | None => (None, Styled::None),
        };
        Self {
            columns,
            effects: properties.and_then(|found| found.effect_properties_content.as_deref()),
            fill: properties.and_then(|found| found.fill_properties_content.as_deref()),
            rows,
            style,
            styled: outcome,
            switches,
        }
    }

    /// Whether the switch of `bit` is on.
    const fn on(&self, bit: u8) -> bool {
        self.switches & bit != 0
    }

    /// The parts that reach the cell at `position`, in [`ORDER`], whether or not the style holds
    /// them.
    #[must_use = "this only returns the value"]
    pub fn parts(&self, position: Position) -> Vec<Part> {
        ORDER
            .into_iter()
            .filter(|&part| self.applies(part, position))
            .collect()
    }

    /// The rows and columns `part` covers, for the cell at `position` that it reaches.
    const fn region(&self, part: Part, position: Position) -> Region {
        let every_row = 0..self.rows;
        let every_column = 0..self.columns;
        let last_row = self.rows.saturating_sub(1)..self.rows;
        let last_column = self.columns.saturating_sub(1)..self.columns;
        let (rows, columns) = match part {
            Part::Band1Horizontal | Part::Band2Horizontal => {
                (position.row..position.row.saturating_add(1), every_column)
            }
            Part::Band1Vertical | Part::Band2Vertical => (
                every_row,
                position.column..position.column.saturating_add(1),
            ),
            Part::FirstColumn => (every_row, 0..1),
            Part::FirstRow => (0..1, every_column),
            Part::LastColumn => (every_row, last_column),
            Part::LastRow => (last_row, every_column),
            Part::NortheastCell => (0..1, last_column),
            Part::NorthwestCell => (0..1, 0..1),
            Part::SoutheastCell => (last_row, last_column),
            Part::SouthwestCell => (last_row, 0..1),
            Part::WholeTable => (every_row, every_column),
        };
        Region { columns, rows }
    }

    /// The band of rows `row` is in; `None` when `bandRow` is off or it is in none.
    fn row_band(&self, row: usize) -> Option<Part> {
        if !self.on(BAND_ROWS) {
            return None;
        }
        let bands = self.bands(self.rows, FIRST_ROW, LAST_ROW);
        Some(if first_band(row, bands)? {
            Part::Band1Horizontal
        } else {
            Part::Band2Horizontal
        })
    }

    /// The line drawn at the edge the cells `first` and `second`, with their own properties,
    /// share, `first` above or left of `second` as `between` says.
    ///
    /// A cell's own line wins over every line of the style: the second's own when it states one,
    /// else the first's. Else the line of the part later in [`ORDER`] of the two parts that give
    /// the two cells their lines for the edge, the second's when it is the same part. A part that
    /// states no line for the edge leaves the earlier part's. `None` when nothing gives a line.
    /// That reading is officekit's, measured with [`ORDER`] against another engine's drawing.
    #[must_use = "this only returns the value"]
    pub fn shared(
        &self,
        (first, first_own): (Position, Option<&TableCellProperties>),
        (second, second_own): (Position, Option<&TableCellProperties>),
        between: Between,
        formats: Formats<'_>,
    ) -> Option<Line> {
        let (first_edge, second_edge) = between.edges();
        if let Some(line) = second_own.and_then(|own| cell_line(own, second_edge, formats)) {
            return Some(line);
        }
        if let Some(line) = first_own.and_then(|own| cell_line(own, first_edge, formats)) {
            return Some(line);
        }
        let first_style = self.style_line(&self.layers(first), first, first_edge, formats);
        let second_style = self.style_line(&self.layers(second), second, second_edge, formats);
        match (first_style, second_style) {
            (Some((first_rank, first_line)), Some((second_rank, second_line))) => {
                if first_rank > second_rank {
                    first_line
                } else {
                    second_line
                }
            }
            (Some((_, line)), None) | (None, Some((_, line))) => line,
            (None, None) => None,
        }
    }

    /// Whether a cell or a part of the style states the line of the edge that `first` and `second`
    /// share, one that names no line of the theme included.
    #[must_use = "this only returns the value"]
    pub fn shared_is_stated(
        &self,
        (first, first_own): (Position, Option<&TableCellProperties>),
        (second, second_own): (Position, Option<&TableCellProperties>),
        between: Between,
        formats: Formats<'_>,
    ) -> bool {
        let (first_edge, second_edge) = between.edges();
        [
            (first, first_own, first_edge),
            (second, second_own, second_edge),
        ]
        .into_iter()
        .any(|(position, own, edge)| {
            own.and_then(|properties| cell_line(properties, edge, formats))
                .is_some()
                || self
                    .style_line(&self.layers(position), position, edge, formats)
                    .is_some()
        })
    }

    /// The style's line for `edge` of the cell at `position`, from `layers`: the rank in
    /// [`ORDER`] of the last part whose `a:tcBdr` states it, and the line it gives, `None` for an
    /// `a:lnRef` that names no line of the theme. `None` when no part states it.
    fn style_line(
        &self,
        layers: &[(Part, PartStyle<'_>)],
        position: Position,
        edge: CellEdge,
        formats: Formats<'_>,
    ) -> Option<(usize, Option<Line>)> {
        layers.iter().rev().find_map(|&(part, style)| {
            let borders = style.cell?.table_cell_borders.as_deref()?;
            let line = match border(borders, edge, position, &self.region(part, position))? {
                ThemeableLineStyleContent::LineReference(reference) => {
                    referenced_line(reference, formats)
                }
                ThemeableLineStyleContent::Outline(outline) => {
                    Some(stated_line(outline, formats.colors))
                }
                ThemeableLineStyleContent::Other(_) | _ => return None,
            };
            let rank = ORDER.iter().position(|&listed| listed == part)?;
            Some((rank, line))
        })
    }

    /// Whether the table names no style, names one that was found, or names one no style
    /// answers.
    #[must_use = "this only returns the value"]
    pub const fn styled(&self) -> Styled {
        self.styled
    }
}

part_style!(
    Band1Horizontal,
    Band1Vertical,
    Band2Horizontal,
    Band2Vertical,
    FirstColumn,
    FirstRow,
    LastColumn,
    LastRow,
    NortheastCell,
    NorthwestCell,
    SoutheastCell,
    SouthwestCell,
);

table_style!(TableStyle, TableStyleTblStyle);

/// The border of `borders` that gives `edge` to the cell at `position` in `region`: the outer one
/// where the edge is on the region's outline, the inside one where it is between two of its cells.
fn border<'style>(
    borders: &'style TableCellBorders,
    edge: CellEdge,
    position: Position,
    region: &Region,
) -> Option<&'style ThemeableLineStyleContent> {
    let inside_horizontal = || {
        borders
            .inside_horizontal_border
            .as_deref()
            .map(|border| &*border.content)
    };
    let inside_vertical = || {
        borders
            .inside_vertical_border
            .as_deref()
            .map(|border| &*border.content)
    };
    match edge {
        CellEdge::Bottom => {
            if position.end_row() >= region.rows.end {
                borders
                    .bottom_border
                    .as_deref()
                    .map(|border| &*border.content)
            } else {
                inside_horizontal()
            }
        }
        CellEdge::BottomLeftToTopRight => borders
            .top_right_to_bottom_left_border
            .as_deref()
            .map(|border| &*border.content),
        CellEdge::Left => {
            if position.column <= region.columns.start {
                borders
                    .left_border
                    .as_deref()
                    .map(|border| &*border.content)
            } else {
                inside_vertical()
            }
        }
        CellEdge::Right => {
            if position.end_column() >= region.columns.end {
                borders
                    .right_border
                    .as_deref()
                    .map(|border| &*border.content)
            } else {
                inside_vertical()
            }
        }
        CellEdge::Top => {
            if position.row <= region.rows.start {
                borders.top_border.as_deref().map(|border| &*border.content)
            } else {
                inside_horizontal()
            }
        }
        CellEdge::TopLeftToBottomRight => borders
            .top_left_to_bottom_right_border
            .as_deref()
            .map(|border| &*border.content),
    }
}

/// Whether `index` is in the first of two bands that alternate over `bands`; `None` outside them.
fn first_band(index: usize, bands: Range<usize>) -> Option<bool> {
    bands
        .contains(&index)
        .then(|| index.saturating_sub(bands.start).is_multiple_of(2))
}

/// The font `text` states; `None` when it states none, or an `a:fontRef` whose `idx` is absent or
/// no member.
fn font(text: &TableCellTextStyle) -> Option<CellFont> {
    match text.font_content.as_deref()? {
        TableCellTextStyleFontContent::FontFontCollection(font) => {
            Some(CellFont::Stated(FontFontCollection::clone(font)))
        }
        TableCellTextStyleFontContent::FontReference(reference) => {
            reference.idx.as_ref()?.value().ok().map(CellFont::Theme)
        }
        TableCellTextStyleFontContent::Other(_) | _ => None,
    }
}

/// The text of a style id, the value it spells or else as stated.
fn guid(id: &Guid) -> &str {
    id.value().unwrap_or(&id.0)
}

/// What an `ST_OnOffStyleType` turns: `on` on and `off` off; `def`, an absent value and no member
/// nothing (section 20.1.10.36).
fn on_off(value: Option<&OnOffStyleType>) -> Option<bool> {
    match value?.value().ok()? {
        OnOffStyleTypeMember::On => Some(true),
        OnOffStyleTypeMember::Off => Some(false),
        OnOffStyleTypeMember::Def | _ => None,
    }
}

/// The colour `text` states, else the colour its `a:fontRef` holds.
fn stated_color(text: &TableCellTextStyle) -> Option<&ColorContent> {
    text.color_content
        .as_deref()
        .or_else(|| match text.font_content.as_deref()? {
            TableCellTextStyleFontContent::FontReference(reference) => reference.content.as_deref(),
            TableCellTextStyleFontContent::FontFontCollection(_)
            | TableCellTextStyleFontContent::Other(_)
            | _ => None,
        })
}

/// The fill of the last of `layers` whose `a:tcStyle` states one; [`Fill::None`] when none does.
fn style_fill(layers: &[(Part, PartStyle<'_>)], formats: Formats<'_>) -> Fill {
    layers
        .iter()
        .rev()
        .find_map(|(_, style)| themeable_fill(style.cell?.content.as_deref()?, formats))
        .unwrap_or(Fill::None)
}

/// The text properties of `layers`, each from the last that states it.
fn style_text(layers: &[(Part, PartStyle<'_>)], formats: Formats<'_>) -> CellText {
    let texts = || layers.iter().rev().filter_map(|(_, style)| style.text);
    CellText {
        bold: texts().find_map(|text| on_off(text.b.as_ref())),
        color: texts()
            .find_map(stated_color)
            .and_then(|content| color(content, formats.colors, None)),
        font: texts().find_map(font),
        italic: texts().find_map(|text| on_off(text.i.as_ref())),
    }
}

/// The fill an `a:fill` or an `a:fillRef` gives; a reference that names no fill style is no fill.
/// `None` for a node the schemas do not declare, which states neither.
fn themeable_fill(content: &ThemeableFillStyleContent, formats: Formats<'_>) -> Option<Fill> {
    match content {
        ThemeableFillStyleContent::Fill(fill) => {
            Some(read_fill(&fill.content, formats.colors, None))
        }
        ThemeableFillStyleContent::FillReference(reference) => {
            Some(referenced_fill(reference, formats).unwrap_or(Fill::None))
        }
        ThemeableFillStyleContent::Other(_) | _ => None,
    }
}
