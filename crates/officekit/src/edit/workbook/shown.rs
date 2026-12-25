//! The text Excel shows in a cell, and the date a cell's number stands for.

use alloc::collections::BTreeMap;

use crate::edit::EditError;
use crate::xlsx::Xlsx;
use crate::xlsx::format::CellFormats;
use crate::xlsx::formula::number_text;
use crate::xlsx::number_format::{
    DateShown, DateSystem, NumberFormat, cell_date, serial_date, serial_date_time,
};
use crate::xlsx::value::{CellContent, TextRun};

/// Milliseconds in a day.
const DAY: i64 = 86_400_000;

/// The number formats of a workbook's cells and its date system.
pub struct Formats {
    cells: CellFormats,
    dates: DateSystem,
    /// The number format of each cell format asked for, read once; `None` for a code that cannot
    /// be read.
    read: BTreeMap<u32, Option<NumberFormat>>,
}

impl Formats {
    /// The ISO form of the date `number` shows under the cell format `style`; `None` when the
    /// format shows no date, and when the date system has none for the number.
    pub fn date(&mut self, number: &str, style: u32) -> Option<String> {
        let dates = self.dates;
        let shown = self.format(style)?.date_shown()?;
        iso_date(number.parse().ok()?, shown, dates)
    }

    /// The number format of the cell format `style`.
    fn format(&mut self, style: u32) -> Option<&NumberFormat> {
        self.read
            .entry(style)
            .or_insert_with(|| NumberFormat::parse(self.cells.format(style).number_format).ok())
            .as_ref()
    }

    /// The formats and the date system of `xlsx`.
    pub fn of(xlsx: &Xlsx) -> Result<Self, EditError> {
        Ok(Self {
            cells: xlsx.cell_formats()?,
            dates: xlsx.date_system()?,
            read: BTreeMap::new(),
        })
    }

    /// The text Excel shows in a cell that holds `content` under the cell format `style`: a number
    /// or a date its format cannot write reads as it is stored.
    pub fn shown(&mut self, content: &CellContent<'_>, style: u32) -> String {
        match content {
            CellContent::Blank => String::new(),
            CellContent::Boolean(true) => "TRUE".to_owned(),
            CellContent::Boolean(false) => "FALSE".to_owned(),
            CellContent::Date(text) => {
                let date1904 = self.dates == DateSystem::V1904;
                cell_date(text.trim(), date1904)
                    .and_then(|date| serial_date_time(&date, date1904))
                    .and_then(|serial| self.written(&number_text(serial), style))
                    .unwrap_or_else(|| (*text).to_owned())
            }
            CellContent::Error(text) => (*text).to_owned(),
            CellContent::Number(number) => self
                .written(number, style)
                .unwrap_or_else(|| (*number).to_owned()),
            CellContent::Text(runs) => joined(runs),
        }
    }

    /// `number` as the cell format `style` writes it.
    fn written(&mut self, number: &str, style: u32) -> Option<String> {
        let dates = self.dates;
        let shown = self.format(style)?.number(number, dates)?;
        Some(shown.plain())
    }
}

/// The date `serial` stands for in `dates`, in ISO form, with its time when `shown` has one; `None`
/// when `dates` has no date for it.
pub fn iso_date(serial: f64, shown: DateShown, dates: DateSystem) -> Option<String> {
    // A double holds few times of day exactly, so the serial is taken to the millisecond.
    let instant: i64 = format!("{:.0}", serial * 86_400_000.0_f64).parse().ok()?;
    let (year, month, day) = serial_date(instant.div_euclid(DAY), dates)?;
    let date = format!("{year:04}-{month:02}-{day:02}");
    if shown == DateShown::Date {
        return Some(date);
    }
    let time = instant.rem_euclid(DAY).unsigned_abs();
    let (seconds, thousandths) = (time / 1_000, time % 1_000);
    let (hour, minute, second) = (seconds / 3_600, seconds / 60 % 60, seconds % 60);
    let fraction = if thousandths == 0 {
        String::new()
    } else {
        format!(".{thousandths:03}")
    };
    Some(format!(
        "{date}T{hour:02}:{minute:02}:{second:02}{fraction}"
    ))
}

/// The text of `runs`.
pub fn joined(runs: &[TextRun<'_>]) -> String {
    runs.iter().map(|run| &*run.text).collect()
}
