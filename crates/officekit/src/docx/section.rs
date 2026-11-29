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
use officekit_markup::wordprocessing::{ColumnDefinitions, SingleColumnDefinition};
use officekit_xml::conformance::ConformanceClass;

use super::lines::universal_twentieths;

/// `w:num` when absent: the schema's default for `CT_Columns`.
const DEFAULT_COUNT: i64 = 1;

/// `w:space` of `w:cols` when absent: the schema's default for `CT_Columns`.
const DEFAULT_SPACE: u64 = 720;

/// The most columns a section has: `CT_Columns` holds at most 45 `w:col`.
const MOST_COLUMNS: u64 = 45;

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
fn twentieths(measure: &MeasurementInTwentiethsOfAPoint) -> Option<u64> {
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
