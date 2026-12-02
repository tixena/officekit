//! Row operations on a table: the trait [`TableRows`], which [`Table`] implements; and the walks
//! [`every_row`] and [`every_cell`] over the rows and cells the document has.

use alloc::boxed::Box;
use alloc::string::ToString as _;
use alloc::vec::Vec;

use officekit_markup::common_simple_types::{
    HorizontalAlignmentLocationMember, MeasurementInTwentiethsOfAPoint,
    MeasurementInTwentiethsOfAPointMember, VerticalAlignmentLocationMember,
};
use officekit_markup::wordprocessing::{
    BlockContent, ContentCellContent, ContentRowContent, MeasurementOrPercentageValueMember,
    Paragraph, ParagraphContent, PreferredTableWidth, RepeatTableRow, Table,
    TableAlignmentException, TableAlignmentTypeMember, TableCell, TableProperties, TableRow,
    TableRowCellSpacing, TableRowProperties, TableRowPropertiesContent, TableWidthUnitsMember,
    Text, TextRun, TextRunContent,
};
use officekit_markup::wordprocessing::{
    FloatingTableAllowsOverlap, FloatingTablePositioning, HorizontalAnchorLocationMember,
    SignedMeasurementInTwentiethsOfPoint, SignedMeasurementInTwentiethsOfPointMember,
    TableOverlapSettingMember, VerticalAnchorLocationMember,
};
use officekit_xml::values::{Measure, MeasureUnit};

use super::lines::{scaled, universal_twentieths};

/// A table's preferred width, `w:tblW`, for a room `room` twentieths of a point wide.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum PreferredWidth {
    /// `auto`: the table's columns decide its width.
    Auto,
    /// A width in twentieths of a point: `dxa` as stated, `pct` as its share of the room.
    Twentieths(u32),
}

/// A table row's alignment (`ST_JcTable`, section 17.18.45), with the transitional `left` and
/// `right` read as `start` and `end`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum RowAlignment {
    /// Centred between the text margins.
    Center,
    /// Against the end margin.
    End,
    /// Against the start margin.
    Start,
}

/// The base object a floating table is positioned from (`ST_HAnchor` and `ST_VAnchor`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum FloatingAnchor {
    /// The text margin, for the column of the anchor paragraph when horizontal.
    Margin,
    /// The page edge.
    Page,
    /// The anchor paragraph: its column when horizontal, its top when vertical.
    Text,
}

/// Where a floating table sits along one axis of its anchor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum FloatingAlignment {
    /// Centred on the anchor.
    Center,
    /// Aligned to the end of the anchor: `right` across, `bottom` down.
    End,
    /// In line with the text; down only (`inline`).
    Inline,
    /// Against the inner edge of the anchor (`inside`).
    Inside,
    /// Against the outer edge of the anchor (`outside`).
    Outside,
    /// Aligned to the start of the anchor: `left` across, `top` down.
    Start,
}

/// A floating table's position along one axis: an alignment, or an offset in twentieths of a
/// point from the start of the anchor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum FloatingPosition {
    /// A relative position, `w:tblpXSpec` or `w:tblpYSpec`.
    Alignment(FloatingAlignment),
    /// An absolute position, `w:tblpX` or `w:tblpY`; negative is before the anchor.
    Offset(i32),
}

/// A floating table's anchor and position along one axis.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct FloatingAxis {
    anchor: FloatingAnchor,
    position: FloatingPosition,
}

impl FloatingAxis {
    /// The base object the position is measured from.
    #[must_use = "this only returns the value"]
    pub const fn anchor(&self) -> FloatingAnchor {
        self.anchor
    }

    pub(super) const fn new(anchor: FloatingAnchor, position: FloatingPosition) -> Self {
        Self { anchor, position }
    }

    /// The position along the axis.
    #[must_use = "this only returns the value"]
    pub const fn position(&self) -> FloatingPosition {
        self.position
    }
}

/// A floating table's placement, as `w:tblpPr` and `w:tblOverlap` state it with the defaults of
/// ECMA-376 Part 1, sections 17.4.56 and 17.4.57 applied.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Floating {
    across: FloatingAxis,
    distances: (u32, u32, u32, u32),
    down: FloatingAxis,
    overlap: bool,
}

impl Floating {
    /// The horizontal anchor and position.
    #[must_use = "this only returns the value"]
    pub const fn across(&self) -> FloatingAxis {
        self.across
    }

    /// The least distances to the text, in twentieths of a point: bottom, left, right, top.
    #[must_use = "this only returns the value"]
    pub const fn distances(&self) -> (u32, u32, u32, u32) {
        self.distances
    }

    /// The vertical anchor and position.
    #[must_use = "this only returns the value"]
    pub const fn down(&self) -> FloatingAxis {
        self.down
    }

    /// Whether other floating tables may overlap this one.
    #[must_use = "this only returns the value"]
    pub const fn overlap(&self) -> bool {
        self.overlap
    }
}

/// Row operations on a [`Table`].
pub trait TableRows {
    /// Appends a row after the last row, with one cell per text, and returns it.
    fn append_row(&mut self, texts: &[&str]) -> &mut TableRow;

    /// Inserts `row` so that it becomes row `index`; an index equal to the row count puts it right
    /// after the last row.
    ///
    /// # Errors
    /// The row, given back, when `index` is above the row count.
    fn insert_row(&mut self, index: usize, row: TableRow) -> Result<(), Box<TableRow>>;

    /// Removes row `index` and returns it; `None` past the last row.
    fn remove_row(&mut self, index: usize) -> Option<TableRow>;

    /// Gives each of the first `count` rows a `w:tblHeader` and removes it from every later row.
    fn repeat_header_rows(&mut self, count: usize);

    /// The table's `w:tr` children in order; a row inside a row-level content control or custom
    /// XML element is not one of them.
    fn table_rows(&self) -> impl Iterator<Item = &TableRow>;
}

impl TableRows for Table {
    fn append_row(&mut self, texts: &[&str]) -> &mut TableRow {
        let content = texts
            .iter()
            .map(|text| {
                let mut cell = TableCell::default();
                cell.content = alloc::vec![BlockContent::from(paragraph_of(text))];
                ContentCellContent::from(cell)
            })
            .collect();
        let mut row = TableRow::default();
        row.content = content;
        self.content_row_content.push(ContentRowContent::from(row));
        table_rows_mut(self).next_back().unwrap()
    }

    fn insert_row(&mut self, index: usize, row: TableRow) -> Result<(), Box<TableRow>> {
        let positions = row_positions(self);
        let at = match positions.get(index) {
            Some(at) => *at,
            None if index == positions.len() => positions
                .last()
                .map_or(self.content_row_content.len(), |last| last + 1),
            None => return Err(Box::new(row)),
        };
        self.content_row_content
            .insert(at, ContentRowContent::from(row));
        Ok(())
    }

    fn remove_row(&mut self, index: usize) -> Option<TableRow> {
        let at = *row_positions(self).get(index)?;
        if let ContentRowContent::TableRow(row) = self.content_row_content.remove(at) {
            Some(*row)
        } else {
            None
        }
    }

    fn repeat_header_rows(&mut self, count: usize) {
        for (index, row) in table_rows_mut(self).enumerate() {
            if index < count {
                mark_header(row);
            } else {
                unmark_header(row);
            }
        }
    }

    fn table_rows(&self) -> impl Iterator<Item = &TableRow> {
        self.content_row_content.iter().filter_map(row_of)
    }
}

/// Every `w:tc` of `row` in order, those inside cell-level custom XML elements and content
/// controls too (ECMA-376 Part 1, sections 17.4.65, 17.5.1.4 and 17.5.2.32).
#[must_use = "this only returns the value"]
pub fn every_cell(row: &TableRow) -> Vec<&TableCell> {
    let mut cells = Vec::new();
    push_cells(&row.content, &mut cells);
    cells
}

/// Every `w:tr` of `table` in order, those inside row-level custom XML elements and content
/// controls too (ECMA-376 Part 1, sections 17.4.78, 17.5.1.5 and 17.5.2.30).
#[must_use = "this only returns the value"]
pub fn every_row(table: &Table) -> Vec<&TableRow> {
    let mut rows = Vec::new();
    push_rows(&table.content_row_content, &mut rows);
    rows
}

/// The preferred width `width`, a `w:tblW`, states for a room of `room` twentieths of a point;
/// `None` for `nil`, for an absent element, and for a value that is no value of its type.
///
/// Section 17.4.63: "This value is specified in the units applied via its type attribute. Any
/// width value of type pct for this element shall be calculated relative to the text extents of
/// the page (page width excluding margins)." That extent is `room`.
///
/// Section 17.4.87: "If this attribute is omitted, then its value shall be assumed to be dxa
/// (twentieths of a point)", so an absent `w:type` reads as `dxa`; and, of `w:w`, "If this
/// attribute is omitted, then its value shall be assumed to be 0". "If the value of the type
/// attribute and the actual measurement specified by the w attribute are contradictory, the type
/// specified by the type attribute shall be ignored": a `w:w` with a percent sign is a share of
/// `room` and one with a unit of length (`72pt`) is that length, whatever the type says.
///
/// Section 17.18.90, for `ST_TblWidth`: `auto` is a width "automatically determined by the table
/// layout algorithm" (so `w:w` is not read); `dxa` is "interpreted as twentieths of a point
/// (1/1440 of an inch)"; `nil` is "No Width", which is no preferred width; and `pct` is
/// "interpreted as whole percentage point when a percent sign (U+0025) is present". A `pct` with
/// a bare number is in fiftieths of a percent: the standard's worked example of a table with
/// `<w:tblW w:w="5000" w:type="pct"/>` calls it "100% of page width" and says "pct specifies a
/// measurement of fiftieths of a percent" (Part 1, Annex L.1.5.1), so `5000` is all of the room.
///
/// A share is rounded to the nearest twentieth, a half away from zero, and a share past 100% is
/// kept as stated. A width below zero is no width, and `None`.
#[must_use = "this only returns the value"]
pub fn preferred_width(width: Option<&PreferredTableWidth>, room: u32) -> Option<PreferredWidth> {
    let stated = width?;
    let units = match &stated.r#type {
        None => TableWidthUnitsMember::Dxa,
        Some(kind) => kind.value().ok()?,
    };
    let percent_of_room = match units {
        TableWidthUnitsMember::Auto => return Some(PreferredWidth::Auto),
        TableWidthUnitsMember::Nil => return None,
        TableWidthUnitsMember::Pct => true,
        TableWidthUnitsMember::Dxa | _ => false,
    };
    let Some(value) = &stated.w else {
        return Some(PreferredWidth::Twentieths(0));
    };
    let twentieths = match value.value().ok()? {
        MeasurementOrPercentageValueMember::PercentageValueWithSign(percent) => {
            scaled(&percent.to_string(), i128::from(room), 100)
        }
        MeasurementOrPercentageValueMember::PercentageValueWithoutPercentSign(number) => {
            if percent_of_room {
                scaled(&number.to_string(), i128::from(room), 5000)
            } else {
                Some(number)
            }
        }
        MeasurementOrPercentageValueMember::UniversalMeasurement(length) => {
            length_twentieths(length)
        }
        _ => None,
    }?;
    u32::try_from(twentieths)
        .ok()
        .map(PreferredWidth::Twentieths)
}

/// The placement of a floating table from its `w:tblpPr` and `w:tblOverlap`; `None` when there
/// is no `w:tblpPr`, and `w:tblOverlap` is then ignored. A value outside its type's list reads as
/// omitted.
///
/// Section 17.4.57: an omitted `w:horzAnchor` or `w:vertAnchor` is "assumed to be page"; an
/// omitted `w:tblpX`, `w:tblpY`, `w:leftFromText`, `w:rightFromText`, `w:topFromText` or
/// `w:bottomFromText` is "assumed to be 0". Of `w:tblpX`: "If the tblpXSpec attribute is also
/// specified, then this value is ignored"; `w:tblpY` likewise under `w:tblpYSpec`, "unless the
/// vertAnchor is set to text, in which case any relative positioning is not allowed, and is
/// itself ignored": with `w:vertAnchor="text"` the position down is `w:tblpY`.
///
/// Section 17.4.56: "If this element is omitted on a given table, then this table shall allow
/// other tables to overlap when displayed"; only `never` gives `false`.
#[must_use = "this only returns the value"]
pub fn floating(
    positioning: Option<&FloatingTablePositioning>,
    overlap: Option<&FloatingTableAllowsOverlap>,
) -> Option<Floating> {
    let stated = positioning?;
    let across_anchor = match stated
        .horz_anchor
        .as_ref()
        .and_then(|anchor| anchor.value().ok())
    {
        Some(HorizontalAnchorLocationMember::Margin) => FloatingAnchor::Margin,
        Some(HorizontalAnchorLocationMember::Text) => FloatingAnchor::Text,
        Some(HorizontalAnchorLocationMember::Page | _) | None => FloatingAnchor::Page,
    };
    let down_anchor = match stated
        .vert_anchor
        .as_ref()
        .and_then(|anchor| anchor.value().ok())
    {
        Some(VerticalAnchorLocationMember::Margin) => FloatingAnchor::Margin,
        Some(VerticalAnchorLocationMember::Text) => FloatingAnchor::Text,
        Some(VerticalAnchorLocationMember::Page | _) | None => FloatingAnchor::Page,
    };
    let across_alignment = stated
        .tblp_x_spec
        .as_ref()
        .and_then(|spec| spec.value().ok())
        .map(|spec| match spec {
            HorizontalAlignmentLocationMember::Inside => FloatingAlignment::Inside,
            HorizontalAlignmentLocationMember::Left => FloatingAlignment::Start,
            HorizontalAlignmentLocationMember::Outside => FloatingAlignment::Outside,
            HorizontalAlignmentLocationMember::Right => FloatingAlignment::End,
            HorizontalAlignmentLocationMember::Center | _ => FloatingAlignment::Center,
        });
    let down_alignment = match down_anchor {
        FloatingAnchor::Text => None,
        FloatingAnchor::Margin | FloatingAnchor::Page => stated
            .tblp_y_spec
            .as_ref()
            .and_then(|spec| spec.value().ok())
            .map(|spec| match spec {
                VerticalAlignmentLocationMember::Bottom => FloatingAlignment::End,
                VerticalAlignmentLocationMember::Inline => FloatingAlignment::Inline,
                VerticalAlignmentLocationMember::Inside => FloatingAlignment::Inside,
                VerticalAlignmentLocationMember::Outside => FloatingAlignment::Outside,
                VerticalAlignmentLocationMember::Top => FloatingAlignment::Start,
                VerticalAlignmentLocationMember::Center | _ => FloatingAlignment::Center,
            }),
    };
    let across_position = across_alignment.map_or_else(
        || FloatingPosition::Offset(offset_of(stated.tblp_x.as_ref())),
        FloatingPosition::Alignment,
    );
    let down_position = down_alignment.map_or_else(
        || FloatingPosition::Offset(offset_of(stated.tblp_y.as_ref())),
        FloatingPosition::Alignment,
    );
    let allows = !overlap
        .and_then(|element| element.val.as_ref())
        .and_then(|setting| setting.value().ok())
        .is_some_and(|setting| matches!(setting, TableOverlapSettingMember::Never));
    Some(Floating {
        across: FloatingAxis {
            anchor: across_anchor,
            position: across_position,
        },
        distances: (
            distance_of(stated.bottom_from_text.as_ref()),
            distance_of(stated.left_from_text.as_ref()),
            distance_of(stated.right_from_text.as_ref()),
            distance_of(stated.top_from_text.as_ref()),
        ),
        down: FloatingAxis {
            anchor: down_anchor,
            position: down_position,
        },
        overlap: allows,
    })
}

/// A distance from the text in twentieths of a point; 0 when omitted, below zero or no value.
fn distance_of(distance: Option<&MeasurementInTwentiethsOfAPoint>) -> u32 {
    twips_of(distance).unwrap_or(0)
}

/// A length in twentieths of a point; `None` when omitted, below zero or no value.
pub(super) fn twips_of(length: Option<&MeasurementInTwentiethsOfAPoint>) -> Option<u32> {
    let value = length
        .and_then(|stated| stated.value().ok())
        .and_then(|member| match member {
            MeasurementInTwentiethsOfAPointMember::PositiveUniversalMeasurement(measure) => {
                length_twentieths(measure)
            }
            MeasurementInTwentiethsOfAPointMember::UnsignedDecimalNumberValue(number) => {
                Some(number)
            }
            _ => None,
        })?;
    u32::try_from(value).ok()
}

/// An absolute offset in twentieths of a point; 0 when omitted or no value.
pub(super) fn offset_of(offset: Option<&SignedMeasurementInTwentiethsOfPoint>) -> i32 {
    offset
        .and_then(|stated| stated.value().ok())
        .and_then(|member| match member {
            SignedMeasurementInTwentiethsOfPointMember::Integer(number) => Some(number),
            SignedMeasurementInTwentiethsOfPointMember::UniversalMeasurement(length) => {
                length_twentieths(length)
            }
            _ => None,
        })
        .and_then(|value| i32::try_from(value).ok())
        .unwrap_or(0)
}

/// The cell spacing in force for a row, in twentieths of a point; `None` for no spacing.
///
/// `own` is the row's `w:tblCellSpacing` in `w:trPr` (section 17.4.43), `excepted` the one in the
/// row's `w:tblPrEx` (section 17.4.44) and `table` the table's in `w:tblPr` (section 17.4.45).
/// Section 17.4.45: the table's spacing "shall be superseded by a table-level exception
/// (§17.4.44) or the row cell spacing value (§17.4.43) in that order"; section 17.4.44: the
/// exception's "shall be superseded by the row cell spacing value (§17.4.43)".
///
/// Sections 17.4.43 to 17.4.45: "Any width value of type pct or auto for this element shall be
/// ignored", so such a level, and one whose value cannot be read, leaves the spacing it would
/// supersede in force. `dxa` is a length in twentieths of a point and an absent `w:type` reads as
/// `dxa` (section 17.4.87); `nil` and a value of 0 are no spacing, and a negative length is 0.
///
/// The caller passes `table` as the table's properties in force give it, the table style
/// included, and `excepted` through the row's properties for that row
/// (`table_style::properties_for_row`).
#[must_use = "this only returns the value"]
pub fn cell_spacing(
    own: Option<&TableRowCellSpacing>,
    excepted: Option<&TableRowCellSpacing>,
    table: Option<&TableRowCellSpacing>,
) -> Option<u32> {
    [own, excepted, table]
        .into_iter()
        .find_map(|level| level.and_then(spacing_level))
        .filter(|twentieths| *twentieths > 0)
}

/// The alignment in force for a row.
///
/// `own` is the row's `w:jc` in `w:trPr` (section 17.4.27): "This element specifies the alignment
/// of a single row in the parent table with respect to the text margins in the current section",
/// and "If this property is omitted on a table, then the justification shall be determined by the
/// default set of table properties on the parent table". So `table`, the row's table properties in
/// force (`table_style::properties_for_row`, with the exception of section 17.4.26 and the table
/// style folded in), gives the alignment when `own` states none. Section 17.4.28: "If this
/// property is omitted on a table, then the justification shall be determined by the associated
/// table style. If this property is not specified in the style hierarchy, then the table shall be
/// left justified", so with neither the row is `Start`.
///
/// A value outside `ST_JcTable` reads as omitted. Section 17.4.27: "The interpretation of property
/// is reversed if the parent table is right to left using the bidiVisual element (section
/// 17.4.1)"; the caller applies that reversal.
#[must_use = "this only returns the value"]
pub fn row_alignment(
    own: Option<&TableAlignmentException>,
    table: &TableProperties,
) -> RowAlignment {
    let stated = |level: Option<&TableAlignmentException>| {
        let val = level.and_then(|jc| jc.val.as_ref())?;
        val.value().ok()
    };
    match stated(own).or_else(|| stated(table.table_alignment_exception.as_deref())) {
        Some(TableAlignmentTypeMember::Center) => RowAlignment::Center,
        Some(TableAlignmentTypeMember::End | TableAlignmentTypeMember::Right) => RowAlignment::End,
        Some(TableAlignmentTypeMember::Left | TableAlignmentTypeMember::Start | _) | None => {
            RowAlignment::Start
        }
    }
}

/// What one level states, with `Some(0)` for no spacing; `None` when the level is ignored.
fn spacing_level(level: &TableRowCellSpacing) -> Option<u32> {
    let units = match &level.r#type {
        None => TableWidthUnitsMember::Dxa,
        Some(kind) => kind.value().ok()?,
    };
    match units {
        TableWidthUnitsMember::Nil => return Some(0),
        TableWidthUnitsMember::Dxa => {}
        TableWidthUnitsMember::Auto | TableWidthUnitsMember::Pct | _ => return None,
    }
    let Some(value) = &level.w else {
        return Some(0);
    };
    let twentieths = match value.value().ok()? {
        MeasurementOrPercentageValueMember::PercentageValueWithoutPercentSign(number) => number,
        MeasurementOrPercentageValueMember::UniversalMeasurement(length) => {
            length_twentieths(length)?
        }
        MeasurementOrPercentageValueMember::PercentageValueWithSign(_) | _ => return None,
    };
    Some(u32::try_from(twentieths.max(0)).unwrap_or(u32::MAX))
}

/// A length in twentieths of a point.
fn length_twentieths(measure: Measure) -> Option<i64> {
    let suffix = match measure.unit {
        MeasureUnit::Centimeters => "cm",
        MeasureUnit::Inches => "in",
        MeasureUnit::Millimeters => "mm",
        MeasureUnit::Picas => "pc",
        MeasureUnit::Points => "pt",
        _ => return None,
    };
    universal_twentieths(&alloc::format!("{}{suffix}", measure.value), measure.unit)
}

const fn is_header(item: &TableRowPropertiesContent) -> bool {
    matches!(item, TableRowPropertiesContent::RepeatTableRow(_))
}

fn mark_header(row: &mut TableRow) {
    let properties = row
        .properties
        .get_or_insert_with(|| Box::new(TableRowProperties::default()));
    if !properties.content.iter().any(is_header) {
        properties
            .content
            .push(TableRowPropertiesContent::from(RepeatTableRow::default()));
    }
}

fn paragraph_of(text: &str) -> Paragraph {
    let mut characters = Text::default();
    characters.space = Some(Box::from("preserve"));
    characters.value = Box::from(text);
    let mut run = TextRun::default();
    run.content = alloc::vec![TextRunContent::from(characters)];
    let mut paragraph = Paragraph::default();
    paragraph.content = alloc::vec![ParagraphContent::from(run)];
    paragraph
}

/// What a cell-level custom XML element or content control holds; nothing for any other item.
fn cell_children(item: &ContentCellContent) -> &[ContentCellContent] {
    if let ContentCellContent::CellLevelCustomXMLElement(element) = item {
        &element.content
    } else if let ContentCellContent::CellLevelStructuredDocumentTag(tag) = item {
        tag.content.as_deref().map_or(&[], |inner| &inner.content)
    } else {
        &[]
    }
}

fn push_cells<'row>(content: &'row [ContentCellContent], cells: &mut Vec<&'row TableCell>) {
    for item in content {
        if let ContentCellContent::TableCell(cell) = item {
            cells.push(cell);
        } else {
            push_cells(cell_children(item), cells);
        }
    }
}

fn push_rows<'table>(content: &'table [ContentRowContent], rows: &mut Vec<&'table TableRow>) {
    for item in content {
        if let ContentRowContent::TableRow(row) = item {
            rows.push(row);
        } else {
            push_rows(row_children(item), rows);
        }
    }
}

/// What a row-level custom XML element or content control holds; nothing for any other item.
fn row_children(item: &ContentRowContent) -> &[ContentRowContent] {
    if let ContentRowContent::RowLevelCustomXMLElement(element) = item {
        &element.content
    } else if let ContentRowContent::RowLevelStructuredDocumentTag(tag) = item {
        tag.content.as_deref().map_or(&[], |inner| &inner.content)
    } else {
        &[]
    }
}

fn row_positions(table: &Table) -> Vec<usize> {
    table
        .content_row_content
        .iter()
        .enumerate()
        .filter_map(|(at, item)| matches!(item, ContentRowContent::TableRow(_)).then_some(at))
        .collect()
}

const fn row_of(item: &ContentRowContent) -> Option<&TableRow> {
    if let ContentRowContent::TableRow(row) = item {
        Some(row)
    } else {
        None
    }
}

const fn row_of_mut(item: &mut ContentRowContent) -> Option<&mut TableRow> {
    if let ContentRowContent::TableRow(row) = item {
        Some(row)
    } else {
        None
    }
}

fn table_rows_mut(table: &mut Table) -> impl DoubleEndedIterator<Item = &mut TableRow> {
    table.content_row_content.iter_mut().filter_map(row_of_mut)
}

fn unmark_header(row: &mut TableRow) {
    if let Some(properties) = row.properties.as_mut() {
        properties.content.retain(|item| !is_header(item));
    }
}

#[cfg(test)]
mod tests;
