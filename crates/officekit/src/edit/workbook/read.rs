//! A page of a range of cells, as JSON or as a markdown table, and the children of any element.

use core::fmt::Write as _;
use core::iter;

use officekit_xml::element::Node;
use officekit_xml::packaging::part_name::PartName;
use serde_json::{Map, Number, Value, json};

use super::cells::{Place, one};
use super::grid::Grid;
use super::reference::{CellRange, Sheet, area_text, called};
use super::shown::{Formats, joined};
use crate::edit::address::Address;
use crate::edit::tree::{at, find};
use crate::edit::{EditError, Form, Page, Read, json_blocks};
use crate::xlsx::Xlsx;
use crate::xlsx::reference::column_name;
use crate::xlsx::sheets::SheetKind;
use crate::xlsx::value::{CellContent, SharedStrings, content};

/// The rows of a page, in the form asked for.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum CellPage {
    /// The page's rows, each its cells in column order.
    Json(Vec<Vec<Value>>),
    /// A table of the text the cells show, under the column letters and after the row numbers.
    Markdown(String),
}

/// A page of a range.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct CellRead {
    /// The rows read.
    pub page: CellPage,
    /// How many rows the range holds.
    pub total: usize,
}

/// What the cells of a page are read from.
struct Source {
    formats: Formats,
    grid: Grid,
    strings: SharedStrings,
}

impl CellPage {
    /// The page as JSON: an array of rows, or the table's text.
    #[must_use = "this only returns the value"]
    pub fn to_json(&self) -> Value {
        match self {
            Self::Json(rows) => json!(rows),
            Self::Markdown(table) => json!(table),
        }
    }
}

impl CellRead {
    /// The read as JSON: the page, and the total.
    #[must_use = "this only returns the value"]
    pub fn to_json(&self) -> Value {
        json!({ "total": self.total, "page": self.page.to_json() })
    }
}

impl Source {
    /// The cell at `place` as JSON.
    fn json(&mut self, place: Place) -> Value {
        let style = self.grid.style(place);
        let found = held(&self.grid, &self.strings, place);
        let (kind, value) = match &found {
            CellContent::Blank => ("blank", Value::Null),
            CellContent::Boolean(logical) => ("boolean", json!(logical)),
            CellContent::Date(text) => ("date", json!(text.trim())),
            CellContent::Error(text) => ("error", json!(text)),
            CellContent::Number(text) => self
                .formats
                .date(text, style)
                .map_or_else(|| ("number", number(text)), |date| ("date", json!(date))),
            CellContent::Text(runs) => ("text", json!(joined(runs))),
        };
        let shown = self.formats.shown(&found, style);
        let mut object = Map::new();
        object.insert("ref".to_owned(), json!(area_text(one(place))));
        object.insert("type".to_owned(), json!(kind));
        object.insert("value".to_owned(), value);
        object.insert("shown".to_owned(), json!(shown));
        if let Some(formula) = self.grid.formula(place) {
            object.insert("formula".to_owned(), json!(formula));
        }
        object.insert("style".to_owned(), json!(style));
        Value::Object(object)
    }

    /// The markdown table of the text the cells of `columns` show in each of `rows`.
    fn markdown<C, R>(&mut self, columns: &C, rows: R) -> String
    where
        C: Iterator<Item = u32> + Clone,
        R: Iterator<Item = u32>,
    {
        let header = iter::once(String::new())
            .chain(columns.clone().filter_map(column_name))
            .collect();
        let lines = rows.map(|row| {
            iter::once(row.to_string())
                .chain(
                    columns
                        .clone()
                        .map(|column| escaped(&self.shown((row, column)))),
                )
                .collect()
        });
        table(&iter::once(header).chain(lines).collect::<Vec<_>>())
    }

    /// The cells of the worksheet `part`.
    fn of(xlsx: &Xlsx, part: &PartName) -> Result<Self, EditError> {
        Ok(Self {
            formats: Formats::of(xlsx)?,
            grid: Grid::of(xlsx, part)?,
            strings: xlsx.string_table()?,
        })
    }

    /// The text the cell at `place` shows.
    fn shown(&mut self, place: Place) -> String {
        let style = self.grid.style(place);
        let found = held(&self.grid, &self.strings, place);
        self.formats.shown(&found, style)
    }
}

/// The rows `page` takes of `range`, in `form`.
pub fn cells(
    xlsx: &Xlsx,
    range: &CellRange,
    form: Form,
    page: Page,
) -> Result<CellRead, EditError> {
    let sheets = xlsx
        .sheets()?
        .into_iter()
        .filter(|entry| entry.kind == SheetKind::Worksheet)
        .map(Sheet::from)
        .collect();
    let sheet = called(sheets, &range.sheet)?;
    let mut source = Source::of(xlsx, &sheet.part)?;
    let Some(area) = source.grid.cut(range.area) else {
        return Ok(CellRead {
            page: match form {
                Form::Json => CellPage::Json(Vec::new()),
                Form::Markdown => CellPage::Markdown(String::new()),
            },
            total: 0,
        });
    };
    let columns = area.first_column..=area.last_column;
    let rows = area.first_row..=area.last_row;
    let total = rows.clone().count();
    let chosen = rows.skip(page.offset).take(page.limit);
    let read = match form {
        Form::Json => CellPage::Json(
            chosen
                .map(|row| {
                    columns
                        .clone()
                        .map(|column| source.json((row, column)))
                        .collect()
                })
                .collect(),
        ),
        Form::Markdown => CellPage::Markdown(source.markdown(&columns, chosen)),
    };
    Ok(CellRead { page: read, total })
}

/// The markdown table a read gives of `columns` in `rows` of the worksheet `part`.
pub fn lines(
    xlsx: &Xlsx,
    part: &PartName,
    columns: &[u32],
    rows: &[u32],
) -> Result<String, EditError> {
    let mut source = Source::of(xlsx, part)?;
    Ok(source.markdown(&columns.iter().copied(), rows.iter().copied()))
}

/// The child elements of the element `address` names, in `page`.
pub fn element(xlsx: &Xlsx, address: &Address, page: Page) -> Result<Read, EditError> {
    let absent = || EditError::NotFound(address.clone());
    if !xlsx.package().contains(&address.part) {
        return Err(absent());
    }
    let root = xlsx.package().tree_at(&address.part)?.root;
    let loc = find(&root, &address.path).ok_or_else(absent)?;
    let children: Vec<usize> = at(&root, &loc)
        .ok_or_else(absent)?
        .children
        .iter()
        .enumerate()
        .filter(|(_, node)| matches!(node, Node::Element(_)))
        .map(|(index, _)| index)
        .collect();
    let chosen: Vec<usize> = children
        .iter()
        .copied()
        .skip(page.offset)
        .take(page.limit)
        .collect();
    Ok(Read {
        blocks: json_blocks(
            (&address.part, &root, xlsx.conformance_class()),
            &loc,
            &chosen,
        ),
        total: children.len(),
    })
}

/// The place in `text` of the character that makes its start a heading, a list item, a heading's
/// underline or a thematic break in markdown; `None` for any other text, a negative number and a
/// decimal among them. The spaces before it do not count: a table's cell is read without them.
fn block_marker(text: &str) -> Option<usize> {
    const SPACES: [char; 2] = [' ', '\t'];
    let shown = text.trim_start_matches(SPACES);
    let start = text.len() - shown.len();
    let is_break = shown.chars().all(|c| c == '-' || SPACES.contains(&c))
        && shown.bytes().filter(|byte| *byte == b'-').count() >= 3;
    let is_underline = !shown.is_empty() && shown.bytes().all(|byte| byte == b'=');
    if is_break || is_underline {
        return Some(start);
    }
    let digits = shown.bytes().take_while(u8::is_ascii_digit).count();
    let hashes = shown.bytes().take_while(|byte| *byte == b'#').count();
    let rest = match (digits, hashes) {
        (0, 0) => shown.strip_prefix(['+', '-']),
        (0, 1..=6) => Some(&shown[hashes..]),
        (1..=9, _) => shown[digits..].strip_prefix(['.', ')']),
        _ => None,
    }?;
    (rest.is_empty() || rest.starts_with(SPACES)).then_some(start + digits)
}

/// `text` as a table's cell holds it, so that it reads back as the same text and not as markdown.
fn escaped(text: &str) -> String {
    let marker = block_marker(text);
    let mut written = String::with_capacity(text.len());
    let mut characters = text.char_indices().peekable();
    while let Some((place, character)) = characters.next() {
        let is_markup = match character {
            '\r' if characters.peek().is_some_and(|(_, next)| *next == '\n') => continue,
            '\r' | '\n' => {
                written.push_str("<br>");
                continue;
            }
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '&' | '~' | '|' => true,
            _ => marker == Some(place),
        };
        if is_markup {
            written.push('\\');
        }
        written.push(character);
    }
    written
}

/// What the cell at `place` holds.
fn held<'cell>(
    grid: &'cell Grid,
    strings: &'cell SharedStrings,
    place: Place,
) -> CellContent<'cell> {
    grid.cell(place)
        .map_or(CellContent::Blank, |cell| content(cell, strings))
}

/// The number `text` writes; the text itself when it is no number JSON has.
fn number(text: &str) -> Value {
    if let Ok(whole) = text.parse::<i64>() {
        return json!(whole);
    }
    text.parse()
        .ok()
        .and_then(Number::from_f64)
        .map_or_else(|| json!(text), Value::Number)
}

/// The markdown table of `lines`, the header first, each column as wide as its widest cell.
fn table(lines: &[Vec<String>]) -> String {
    let mut widths: Vec<usize> = Vec::new();
    for line in lines {
        widths.resize(widths.len().max(line.len()), 1);
        for (width, text) in widths.iter_mut().zip(line) {
            *width = text.chars().count().max(*width);
        }
    }
    let mut written = String::new();
    for (index, line) in lines.iter().enumerate() {
        written.push('|');
        for (text, width) in line.iter().zip(&widths) {
            let _ = write!(written, " {text:<width$} |");
        }
        written.push('\n');
        if index == 0 {
            written.push('|');
            for width in &widths {
                written.push_str(&"-".repeat(width + 2));
                written.push('|');
            }
            written.push('\n');
        }
    }
    written
}
