//! Markdown written into cells: the converter's rows typed as Excel types an entry, and a read's
//! own table written back into the cells it names.

#[cfg(test)]
mod tests;

use alloc::collections::BTreeMap;
use core::mem::take;

use super::cells::{Inputs, Place, Runs, beyond, one_cell, place};
use super::hyperlinks::link;
use super::read::lines;
use super::reference::{CellRange, Sheet, find_sheet};
use super::strings::StringRun;
use super::value::CellInput;
use crate::edit::session::Session;
use crate::edit::{EditError, NoMarkdown};
use crate::xlsx::Xlsx;
use crate::xlsx::reference::{LAST_COLUMN, LAST_ROW, cell, column_name};

/// The cells to write, by row and column.
type Cells<'rows> = BTreeMap<Place, &'rows MarkdownCell>;

/// Turns markdown into the rows of cells `set_markdown` writes.
pub trait WorkbookMarkdown: Sync {
    /// The rows of cells `markdown` gives, in order.
    ///
    /// # Errors
    ///
    /// [`EditError::Markdown`] when the markdown cannot be converted.
    fn cells(&self, markdown: &str) -> Result<Vec<MarkdownRow>, EditError>;
}

/// One row of cells a block gives.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct MarkdownRow {
    /// The cells, from the first column on.
    pub cells: Vec<MarkdownCell>,
    /// Whether it is a table's header row.
    pub header: bool,
    /// The table the row belongs to, counted from 0; `None` for any other block.
    pub table: Option<usize>,
}

/// A cell's text as runs, and the link it carries.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct MarkdownCell {
    /// The link's target; one that starts with `#` is a place in the workbook.
    pub link: Option<String>,
    /// The text, no two neighbouring runs formatted alike; none for an empty cell.
    pub runs: Vec<MarkdownRun>,
}

/// A stretch of a cell's text with one formatting.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct MarkdownRun {
    /// Whether the text is bold.
    pub bold: bool,
    /// Whether the text is italic.
    pub italic: bool,
    /// The characters, a line break as `\n`.
    pub text: String,
}

/// The cells a read's own table names.
struct OwnTable<'rows> {
    columns: Vec<u32>,
    rows: Vec<(u32, &'rows MarkdownRow)>,
}

impl WorkbookMarkdown for NoMarkdown {
    fn cells(&self, _: &str) -> Result<Vec<MarkdownRow>, EditError> {
        Err(EditError::NoMarkdown)
    }
}

impl MarkdownCell {
    /// Whether a run is bold or italic.
    fn is_formatted(&self) -> bool {
        self.runs.iter().any(|run| run.bold || run.italic)
    }

    /// The text of a cell with no formatting and no link.
    fn plain(&self) -> Option<String> {
        (self.link.is_none() && !self.is_formatted()).then(|| self.text())
    }

    /// The text of the runs.
    fn text(&self) -> String {
        self.runs.iter().map(|run| run.text.as_str()).collect()
    }
}

impl<'rows> OwnTable<'rows> {
    /// The cells whose content is not what `markdown` gives for a read of them.
    fn changed<M>(
        &self,
        session: &mut Session<Xlsx>,
        markdown: &M,
        sheet: &Sheet,
    ) -> Result<Cells<'rows>, EditError>
    where
        M: WorkbookMarkdown,
    {
        // A read sees only what is stored.
        session.flush()?;
        let numbers: Vec<u32> = self.rows.iter().map(|(number, _)| *number).collect();
        let shown = lines(session.file(), &sheet.part, &self.columns, &numbers)?;
        let held = markdown.cells(&shown)?;
        let mut changed = Cells::new();
        for (index, (number, row)) in self.rows.iter().enumerate() {
            let before = held.get(index + 1);
            for (place, (column, given)) in self
                .columns
                .iter()
                .zip(row.cells.iter().skip(1))
                .enumerate()
            {
                if before.and_then(|line| line.cells.get(place + 1)) != Some(given) {
                    changed.insert((*number, *column), given);
                }
            }
        }
        Ok(changed)
    }

    /// The cells the table `rows` names; `None` when it is not in the form a read gives.
    fn of(rows: &'rows [MarkdownRow]) -> Option<Self> {
        let (header, rest) = rows.split_first()?;
        Some(Self {
            columns: columns_of(header)?,
            rows: rest
                .iter()
                .map(|row| Some((row_of(row)?, row)))
                .collect::<Option<_>>()?,
        })
    }
}

/// The columns a read's own table names, from its header row: an empty first cell, then
/// consecutive column letters. `None` for any other table.
fn columns_of(header: &MarkdownRow) -> Option<Vec<u32>> {
    let (corner, letters) = header.cells.split_first()?;
    if !header.header || letters.is_empty() || !corner.plain()?.is_empty() {
        return None;
    }
    let first = cell(&format!("{}1", letters.first()?.plain()?))?.column;
    (first..)
        .zip(letters)
        .map(|(column, name)| (column_name(column)? == name.plain()?).then_some(column))
        .collect()
}

/// The number `text` writes as Excel reads an entry: digits, with a sign, a fraction and an
/// exponent when it has them.
fn number(text: &str) -> Option<f64> {
    let is_digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let unsigned = text.strip_prefix('-').unwrap_or(text);
    let (mantissa, exponent) = unsigned
        .split_once(['e', 'E'])
        .map_or((unsigned, None), |(before, after)| (before, Some(after)));
    let (whole, fraction) = mantissa
        .split_once('.')
        .map_or((mantissa, None), |(before, after)| (before, Some(after)));
    let is_number = is_digits(whole)
        && fraction.is_none_or(is_digits)
        && exponent.is_none_or(|power| is_digits(power.strip_prefix(['+', '-']).unwrap_or(power)));
    if !is_number {
        return None;
    }
    text.parse().ok().filter(|read: &f64| read.is_finite())
}

/// The row a read's own table names in the first cell of `row`: `1` to [`LAST_ROW`].
fn row_of(row: &MarkdownRow) -> Option<u32> {
    let text = row.cells.first()?.plain()?;
    text.parse()
        .ok()
        .filter(|number: &u32| (1..=LAST_ROW).contains(number) && number.to_string() == text)
}

/// Write the rows `markdown` gives for `text` into the cells from the one cell `at` down, and each
/// table in the form a read gives into the cells it names.
pub fn set<M>(
    session: &mut Session<Xlsx>,
    markdown: &M,
    at: &CellRange,
    text: &str,
) -> Result<(), EditError>
where
    M: WorkbookMarkdown,
{
    let rows = markdown.cells(text)?;
    let sheet = find_sheet(session, &at.sheet)?;
    let (mut next, first) = one_cell(&sheet, at.area)?;
    let mut waiting = Cells::new();
    for block in rows.chunk_by(|row, after| row.table.is_some() && row.table == after.table) {
        if let Some(own) = OwnTable::of(block) {
            write(session, &sheet, &take(&mut waiting))?;
            let changed = own.changed(session, markdown, &sheet)?;
            write(session, &sheet, &changed)?;
            continue;
        }
        for row in block {
            for (column, given) in (first..).zip(&row.cells) {
                if given.runs.is_empty() {
                    continue;
                }
                if next > LAST_ROW || column > LAST_COLUMN {
                    return Err(beyond(&sheet, at.area));
                }
                waiting.insert((next, column), given);
            }
            next += 1;
        }
    }
    write(session, &sheet, &waiting)
}

/// What the cell's text is typed as; `None` leaves the cell as it is.
fn typed(given: &MarkdownCell) -> Option<CellInput> {
    let text = given.text();
    if text.is_empty() {
        None
    } else if given.is_formatted() {
        Some(CellInput::Text(text))
    } else if text.eq_ignore_ascii_case("true") {
        Some(CellInput::Boolean(true))
    } else if text.eq_ignore_ascii_case("false") {
        Some(CellInput::Boolean(false))
    } else {
        Some(number(&text).map_or(CellInput::Text(text), CellInput::Number))
    }
}

/// Write each of `cells` that is not empty, with its formatting and its link.
fn write(session: &mut Session<Xlsx>, sheet: &Sheet, cells: &Cells<'_>) -> Result<(), EditError> {
    let entries: BTreeMap<Place, CellInput> = cells
        .iter()
        .filter_map(|(at, given)| Some((*at, typed(given)?)))
        .collect();
    let inputs: Inputs<'_> = entries.iter().map(|(at, input)| (*at, input)).collect();
    let written = || cells.iter().filter(|(at, _)| entries.contains_key(*at));
    let runs: Runs = written()
        .filter(|(_, given)| given.is_formatted())
        .map(|(at, given)| {
            let runs = given.runs.iter().map(|run| StringRun {
                bold: run.bold,
                italic: run.italic,
                text: run.text.clone(),
            });
            (*at, runs.collect())
        })
        .collect();
    let links = written()
        .filter_map(|(at, given)| Some((*at, given.link.as_deref()?)))
        .collect();
    place(session, sheet, &inputs, &runs)?;
    link(session, sheet, &links)
}
