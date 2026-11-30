//! Strict date cells in a Transitional save.
//!
//! Transitional has no date cell type, so each date cell (`t="d"`) becomes a
//! number cell holding the date's serial date-time in the workbook's date
//! system (ECMA-376 Part 4, 15.3.4), and the save reports each cell it
//! converted.

use core::fmt;
use core::mem;

use officekit_markup::Spelling as _;
use officekit_markup::spreadsheet::Worksheet;
use officekit_xml::conformance::ConformanceClass;
use officekit_xml::packaging::part_name::PartName;

pub use crate::xlsx::number_format::serial_date_time;
use crate::xlsx::number_format::{cell_date, in_transitional_1900};

#[cfg(test)]
mod tests;

/// Something a save changed that its caller may want to know.
///
/// It prints as one line:
///
/// ```text
/// /xl/worksheets/sheet1.xml A1: the date 2026-10-14T00:00:00 was written as the number 46309
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SaveWarning {
    /// A Strict date cell written as a number cell: the cell's reference, the
    /// date text it held, the part, and the serial date-time written.
    DateCellConverted {
        /// The cell's reference, such as `A1`; empty when the cell had none.
        cell: String,
        /// The date text the cell held.
        date: String,
        /// The worksheet part the cell is in.
        part: PartName,
        /// The serial date-time written in its place.
        serial: String,
    },
}

impl fmt::Display for SaveWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DateCellConverted {
                cell,
                date,
                part,
                serial,
            } => write!(
                f,
                "{part} {cell}: the date {date} was written as the number {serial}"
            ),
        }
    }
}

/// Turn every date cell of `worksheet` into a number cell holding its serial
/// date-time, keeping its reference and style; one warning per converted cell.
///
/// The serial is in the 1900 date system, or the 1904 one when `date1904`. A
/// date cell with no value loses its type alone; a date cell whose text is
/// not a date, or whose date comes before the 1900 system's range (ECMA-376
/// Part 4, 15.3.4: 1900-01-01, so that 1899-12-30 and 1899-12-31 are before it; a time of day
/// alone stands on the base date, 1899-12-30, and is before it too), stays, and a Transitional
/// write refuses it.
pub fn convert_date_cells(
    worksheet: &mut Worksheet,
    date1904: bool,
    part: &PartName,
) -> Vec<SaveWarning> {
    let mut warnings = Vec::new();
    for row in &mut worksheet.sheet_data.row {
        for cell in &mut row.cell {
            if cell
                .t
                .as_ref()
                .is_none_or(|kind| kind.spelling(ConformanceClass::Transitional) != "d")
            {
                continue;
            }
            let Some(value) = cell.value.as_mut() else {
                cell.t = None;
                continue;
            };
            let Some(serial) = cell_date(&value.value, date1904)
                .and_then(|date| serial_date_time(&date, date1904))
                .filter(|serial| date1904 || in_transitional_1900(*serial))
            else {
                continue;
            };
            let written = serial.to_string();
            let date = mem::replace(&mut value.value, Box::from(written.as_str()));
            cell.t = None;
            warnings.push(SaveWarning::DateCellConverted {
                cell: cell.r.as_deref().map_or_default(String::from),
                date: date.into_string(),
                part: part.clone(),
                serial: written,
            });
        }
    }
    warnings
}

/// The serial date-time, in the 1900 date system, of an ISO 8601 date-time's text; `None` when
/// the text is no date.
pub(crate) fn serial_text(text: &str) -> Option<String> {
    cell_date(text, false)
        .and_then(|date| serial_date_time(&date, false))
        .map(|serial| serial.to_string())
}
