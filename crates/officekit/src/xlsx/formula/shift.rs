//! The references of a formula's own text, changed in place with every other byte kept.
//!
//! A reference moves for rows and columns inserted and deleted, takes a sheet's new name, or names
//! a table's column anew.

#[cfg(test)]
mod tests;

use alloc::collections::BTreeMap;
use core::iter;

use super::book::{same_column, same_name};
use super::parse::{Kind, Token, column_names, tokens, write_column_name};
use super::shared::{Beyond, moved_reference, split_prefix};
use super::{ErrorValue, Infix, ParseError, parse_defined_name};
use crate::xlsx::reference::{
    CellReference, LAST_COLUMN, LAST_ROW, area, cell, column_name, marked_area,
};

/// Rows or columns.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Axis {
    Columns,
    Rows,
}

/// Lines, rows or columns, inserted before line `at`, or deleted from line `at` on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Edit {
    Delete { at: u32, count: u32 },
    Insert { at: u32, count: u32 },
}

/// An insert or a delete on a sheet.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Change<'book> {
    /// Whether rows or columns are inserted or deleted.
    pub axis: Axis,
    /// The lines inserted or deleted.
    pub edit: Edit,
    /// The sheet changed.
    pub sheet: &'book str,
    /// Every sheet's name in the workbook's order, which says what a range over sheets spans.
    pub sheets: &'book [&'book str],
}

/// Why a formula's references are not moved.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Refusal {
    /// A range over several sheets, as written, that spans the changed sheet and others.
    SeveralSheets(String),
    /// The formula cannot be read.
    Unread(ParseError),
}

/// Cells that hold one formula, each moved to its own place.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Group {
    /// The other cells of the group, in the order they were given.
    pub cells: Vec<CellReference>,
    /// The first cell of the group and its formula.
    pub definition: (CellReference, String),
}

/// New text for the bytes from the first place to the second.
type Splice = (usize, usize, String);

/// The first and the last sheet a prefix names, the same one twice for one sheet.
type Span = (String, String);

/// A structured reference to a table, or its name alone: where it starts and ends, and the columns
/// it names as [`column_names`] gives them.
type TableReference = (usize, usize, Vec<(usize, usize, String)>);

/// An end of an area: the bytes that write its line, and the line.
struct End {
    from: usize,
    number: u32,
    to: usize,
}

/// How the sheets a reference is to stand to the changed one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Reach {
    /// The changed sheet alone.
    Changed,
    /// Other sheets, or none.
    Others,
    /// The changed sheet and others.
    Several,
}

impl<'book> Change<'book> {
    /// The new lines of the ends `ends` of one area; `None` when none of its lines is left.
    fn area(&self, ends: &[End]) -> Option<Vec<Splice>> {
        let numbers = || ends.iter().map(|end| end.number);
        let Some((low, high)) = numbers().min().zip(numbers().max()) else {
            return Some(Vec::new());
        };
        let (start, stop) = self.lines(low, high)?;
        if (start, stop) == (low, high) {
            return Some(Vec::new());
        }
        let splices = ends
            .iter()
            .filter_map(|end| {
                let line = if end.number == low {
                    start
                } else if end.number == high {
                    stop
                } else {
                    self.lines(end.number, end.number)
                        .map_or(start, |(line, _last)| line.clamp(start, stop))
                };
                (line != end.number).then(|| (end.from, end.to, self.line_text(line)))
            })
            .collect();
        Some(splices)
    }

    /// The ends of the reference `text`, whose first byte is at `at`; none when it has no line on
    /// the changed axis.
    fn ends(&self, text: &str, at: usize) -> Vec<End> {
        let (prefix, rest) = parted(text);
        let mut from = at + prefix.len();
        let mut found = Vec::new();
        for part in rest.split(':') {
            let digits = part
                .find(|character: char| character.is_ascii_digit())
                .unwrap_or(part.len());
            let (letters, row) = part.split_at(digits);
            let line = match self.axis {
                Axis::Columns => letters.trim_matches('$'),
                Axis::Rows => row,
            };
            let start = match self.axis {
                Axis::Columns => from + letters.len() - letters.trim_start_matches('$').len(),
                Axis::Rows => from + digits,
            };
            let number = area(&format!("{line}:{line}")).map(|lines| match self.axis {
                Axis::Columns => lines.first_column,
                Axis::Rows => lines.first_row,
            });
            if let Some(line_number) = number {
                found.push(End {
                    from: start,
                    number: line_number,
                    to: start + line.len(),
                });
            }
            from += part.len() + 1;
        }
        found
    }

    /// The line's number, or its letters for a column.
    fn line_text(&self, line: u32) -> String {
        match self.axis {
            Axis::Columns => column_name(line).unwrap_or_default(),
            Axis::Rows => line.to_string(),
        }
    }

    /// Lines `first` to `last` after the edit; `None` when none is left.
    ///
    /// Lines that are every one of the sheet's stay. An insert that pushes the last line past the
    /// sheet's edge leaves it at the edge; on a delete, several lines that end at the edge keep
    /// that end.
    #[must_use = "this only returns the value"]
    pub fn lines(&self, first: u32, last: u32) -> Option<(u32, u32)> {
        let last_line = match self.axis {
            Axis::Columns => LAST_COLUMN,
            Axis::Rows => LAST_ROW,
        };
        if first == 1 && last == last_line {
            return Some((first, last));
        }
        match self.edit {
            Edit::Insert { at, count } => {
                let push = |line: u32| {
                    if line >= at {
                        line.saturating_add(count)
                    } else {
                        line
                    }
                };
                let start = push(first);
                (start <= last_line).then(|| (start, push(last).min(last_line)))
            }
            Edit::Delete { at, count } => {
                let end = at.saturating_add(count);
                if first >= at && last < end {
                    return None;
                }
                let start = if first < at {
                    first
                } else {
                    first.max(end) - count
                };
                let stop = if (last == last_line && first != last) || last < at {
                    last
                } else if last < end {
                    at - 1
                } else {
                    last - count
                };
                Some((start, stop))
            }
        }
    }

    /// The edit `edit` of the lines `axis` of `sheet`, one of the workbook's `sheets`.
    #[must_use = "this only builds the value"]
    pub const fn new(
        axis: Axis,
        edit: Edit,
        sheet: &'book str,
        sheets: &'book [&'book str],
    ) -> Self {
        Self {
            axis,
            edit,
            sheet,
            sheets,
        }
    }

    /// Where the cell `at` of the changed sheet goes; `None` when it is deleted or pushed off.
    #[must_use = "this only returns the value"]
    pub fn place(&self, at: CellReference) -> Option<CellReference> {
        match self.axis {
            Axis::Columns => self
                .lines(at.column, at.column)
                .map(|(column, _last)| CellReference::new(column, at.row)),
            Axis::Rows => self
                .lines(at.row, at.row)
                .map(|(row, _last)| CellReference::new(at.column, row)),
        }
    }

    /// How the sheets `span` stand to the changed one. A range whose first or last sheet the
    /// workbook does not hold is to none.
    fn reach(&self, span: Option<&Span>) -> Reach {
        let Some((first, last)) = span else {
            return Reach::Others;
        };
        if same_name(first, last) {
            return if same_name(first, self.sheet) {
                Reach::Changed
            } else {
                Reach::Others
            };
        }
        let index = |name: &str| self.sheets.iter().position(|sheet| same_name(sheet, name));
        match (index(first), index(last)) {
            (Some(one), Some(other))
                if self.sheets[one.min(other)..=one.max(other)]
                    .iter()
                    .any(|sheet| same_name(sheet, self.sheet)) =>
            {
                Reach::Several
            }
            _ => Reach::Others,
        }
    }
}

/// `text` as a cell `columns` right and `rows` down of its own holds it: what
/// [`moved`](super::moved) does to a tree, done to the text.
///
/// # Errors
///
/// [`ParseError`] when `text` cannot be read.
pub fn moved_text(text: &str, columns: i64, rows: i64) -> Result<String, ParseError> {
    let mut splices = Vec::new();
    for (token, end) in spans(text)? {
        if let Kind::Reference(reference) = token.kind {
            let written = moved_reference(&reference, columns, rows, Beyond::Error);
            splices.push((token.at, end, written));
        }
    }
    Ok(spliced(text, splices))
}

/// The cell of `definition` and `cells`, which share its formula and stand on the changed sheet,
/// after `change`, grouped by formula. A deleted cell is in no group.
///
/// The groups come in the order of their first cell, and which one stays shared is the caller's
/// choice.
///
/// # Errors
///
/// [`Refusal`] when [`shift`] refuses a cell's formula.
pub fn regrouped(
    definition: &(CellReference, String),
    cells: &[CellReference],
    change: &Change<'_>,
) -> Result<Vec<Group>, Refusal> {
    let (from, formula) = definition;
    let mut groups: Vec<Group> = Vec::new();
    let mut places: BTreeMap<String, usize> = BTreeMap::new();
    for at in iter::once(from).chain(cells) {
        let Some(place) = change.place(*at) else {
            continue;
        };
        let own = if at == from {
            formula.clone()
        } else {
            moved_text(
                formula,
                i64::from(at.column) - i64::from(from.column),
                i64::from(at.row) - i64::from(from.row),
            )
            .map_err(Refusal::Unread)?
        };
        let text = shift(&own, Some(change.sheet), change)?;
        let key = relative(&text, place).map_err(Refusal::Unread)?;
        if let Some(index) = places.get(&key) {
            groups[*index].cells.push(place);
        } else {
            places.insert(key, groups.len());
            groups.push(Group {
                cells: Vec::new(),
                definition: (place, text),
            });
        }
    }
    Ok(groups)
}

/// The lines of `axis` the references of the formula `text` name, on any sheet, each with whether a
/// `$` holds it.
///
/// # Errors
///
/// [`ParseError`] when `text` cannot be read.
pub(crate) fn named_lines(text: &str, axis: Axis) -> Result<Vec<(u32, bool)>, ParseError> {
    let mut found = Vec::new();
    for (token, _end) in spans(text)? {
        let Kind::Reference(reference) = token.kind else {
            continue;
        };
        let (_prefix, rest) = parted(&reference);
        for part in rest.split(':') {
            let Some((lines, marks)) = marked_area(&format!("{part}:{part}")) else {
                continue;
            };
            match axis {
                Axis::Columns if !lines.whole_rows() => {
                    found.push((lines.first_column, marks.first.column));
                }
                Axis::Rows if !lines.whole_columns() => {
                    found.push((lines.first_row, marks.first.row));
                }
                Axis::Columns | Axis::Rows => {}
            }
        }
    }
    Ok(found)
}

/// `text` with each reference, name and table prefixed by the sheet `old` prefixed by `new`.
///
/// # Errors
///
/// [`ParseError`] when `text` cannot be read.
pub fn renamed(text: &str, old: &str, new: &str) -> Result<String, ParseError> {
    let mut splices = Vec::new();
    for (token, _end) in spans(text)? {
        let (Kind::Reference(written) | Kind::Name(written) | Kind::Structured(Some(written), _)) =
            &token.kind
        else {
            continue;
        };
        let (prefix, _rest) = parted(written);
        let Some((first, last)) = sheets_of(prefix) else {
            continue;
        };
        if !same_name(&first, old) && !same_name(&last, old) {
            continue;
        }
        let given = |name: String| {
            if same_name(&name, old) {
                new.to_owned()
            } else {
                name
            }
        };
        let (start, stop) = (given(first), given(last));
        let quote = needs_quotes(&start) || needs_quotes(&stop);
        let names = if prefix.contains(':') {
            format!("{start}:{stop}")
        } else {
            start
        };
        let written_names = if quote {
            format!("'{}'!", names.replace('\'', "''"))
        } else {
            format!("{names}!")
        };
        splices.push((token.at, token.at + prefix.len(), written_names));
    }
    Ok(spliced(text, splices))
}

/// `text` with the column `old` of the table `table` named `new` in each structured reference.
/// `own` says that the formula belongs to the table, so that a reference with no table's name,
/// `[@Total]`, is to it.
///
/// # Errors
///
/// [`ParseError`] when `text` cannot be read.
pub fn renamed_column(
    text: &str,
    table: &str,
    own: bool,
    old: &str,
    new: &str,
) -> Result<String, ParseError> {
    let mut name = String::new();
    write_column_name(&mut name, new);
    let mut splices = Vec::new();
    for (at, _end, columns) in table_references(text, table, own)? {
        for (from, to, column) in columns {
            if same_column(&column, old) {
                // A name bare after the `@` takes brackets, the form that holds any character.
                let written = if text[at..from].ends_with('@') {
                    format!("[{name}]")
                } else {
                    name.clone()
                };
                splices.push((from, to, written));
            }
        }
    }
    Ok(spliced(text, splices))
}

/// The formula `text` after `change`. `own` is the sheet the formula stands on, which a reference
/// with no sheet's name is to; `None` for a defined name's.
///
/// A reference whose every cell is deleted, or pushed off the sheet, is `#REF!` after its sheet's
/// name. Cells joined by `:` move as one area, the smallest that holds them; with every cell
/// deleted, the first two are one `#REF!` and each one after them another, as Excel reads
/// `B2:C3:D4`. A formula none of whose areas changes is given back as it is.
///
/// # Errors
///
/// [`Refusal`] when `text` cannot be read, or holds a range over the changed sheet and others.
pub fn shift(text: &str, own: Option<&str>, change: &Change<'_>) -> Result<String, Refusal> {
    let read: Vec<(Token, usize)> = spans(text)
        .map_err(Refusal::Unread)?
        .into_iter()
        .filter(|(token, _end)| token.kind != Kind::Space)
        .collect();
    let mut splices = Vec::new();
    let mut sheets: Option<Span> = None;
    let mut index = 0;
    while let Some((token, _end)) = read.get(index) {
        let first = index;
        index += 1;
        let Kind::Reference(reference) = &token.kind else {
            continue;
        };
        let (prefix, rest) = parted(reference);
        let follows = first > 0 && is_range(&read, first - 1);
        let joined = follows && first > 1 && matches!(read[first - 2].0.kind, Kind::Reference(_));
        // `Data!A:A:B5` is on Data to its end.
        if !(joined && prefix.is_empty()) {
            sheets = target(prefix, own);
        }
        if rest == ErrorValue::Reference.text() {
            continue;
        }
        let mut ends = change.ends(reference, token.at);
        let mut stop = read[first].1;
        let mut later = Vec::new();
        if !follows && cell(rest).is_some() {
            while let Some((part, end)) = next_cell(&read, index, sheets.as_ref(), own) {
                if let Kind::Reference(written) = &part.kind {
                    ends.extend(change.ends(written, part.at));
                    if index > first + 1 {
                        later.push((part.at + parted(written).0.len(), end));
                    } else {
                        stop = end;
                    }
                }
                index += 2;
            }
        }
        match change.reach(sheets.as_ref()) {
            Reach::Others => {}
            Reach::Several => {
                let end = later.last().map_or(stop, |(_from, end)| *end);
                return Err(Refusal::SeveralSheets(text[token.at..end].to_owned()));
            }
            Reach::Changed => {
                if let Some(moved) = change.area(&ends) {
                    splices.extend(moved);
                } else {
                    let error = ErrorValue::Reference.text();
                    splices.push((token.at, stop, format!("{prefix}{error}")));
                    splices.extend(
                        later
                            .into_iter()
                            .map(|(from, end)| (from, end, error.to_owned())),
                    );
                }
            }
        }
    }
    Ok(spliced(text, splices))
}

/// `text` with each structured reference that names the deleted column `column` of `table`
/// replaced by `#REF!`; `own` as for [`renamed_column`].
///
/// # Errors
///
/// [`ParseError`] when `text` cannot be read.
pub fn without_column(
    text: &str,
    table: &str,
    own: bool,
    column: &str,
) -> Result<String, ParseError> {
    let splices = table_references(text, table, own)?
        .into_iter()
        .filter(|(_at, _end, columns)| {
            columns
                .iter()
                .any(|(_from, _to, name)| same_column(name, column))
        })
        .map(|(at, end, _columns)| (at, end, ErrorValue::Reference.text().to_owned()))
        .collect();
    Ok(spliced(text, splices))
}

/// `text` with each reference to the table `table` replaced by `#REF!`: the table is deleted.
/// `own` as for [`renamed_column`].
///
/// # Errors
///
/// [`ParseError`] when `text` cannot be read.
pub fn without_table(text: &str, table: &str, own: bool) -> Result<String, ParseError> {
    let splices = table_references(text, table, own)?
        .into_iter()
        .map(|(at, end, _columns)| (at, end, ErrorValue::Reference.text().to_owned()))
        .collect();
    Ok(spliced(text, splices))
}

/// Whether the token at `index` of `read` is the range operator.
fn is_range(read: &[(Token, usize)], index: usize) -> bool {
    read.get(index)
        .is_some_and(|(token, _end)| token.kind == Kind::Infix(Infix::Range))
}

/// Whether a sheet's name stands in apostrophes before a `!`: it holds a character other than a
/// letter, a digit or `_`, starts with a digit, or reads as a cell, as R1C1, or as a logical.
pub(crate) fn needs_quotes(name: &str) -> bool {
    let plain = name
        .chars()
        .all(|character| character.is_alphanumeric() || character == '_');
    let upper = name.to_ascii_uppercase();
    let after_row = upper.strip_prefix('R').map_or(upper.as_str(), |rest| {
        rest.trim_start_matches(|character: char| character.is_ascii_digit())
    });
    let after_column = after_row.strip_prefix('C').unwrap_or(after_row);
    !plain
        || name.starts_with(|character: char| character.is_ascii_digit())
        || cell(name).is_some()
        || after_column
            .chars()
            .all(|character| character.is_ascii_digit())
        || matches!(upper.as_str(), "TRUE" | "FALSE")
}

/// The cell after the `:` at `index` of `read` and the byte it ends at, when it is on `sheets`,
/// the sheets of the chain it continues.
fn next_cell<'read>(
    read: &'read [(Token, usize)],
    index: usize,
    sheets: Option<&Span>,
    own: Option<&str>,
) -> Option<(&'read Token, usize)> {
    if !is_range(read, index) {
        return None;
    }
    let (token, end) = read.get(index + 1)?;
    let Kind::Reference(text) = &token.kind else {
        return None;
    };
    let (prefix, rest) = parted(text);
    let same = prefix.is_empty()
        || target(prefix, own)
            .as_ref()
            .zip(sheets)
            .is_some_and(|(one, other)| same_name(&one.0, &other.0) && same_name(&one.1, &other.1));
    (same && cell(rest).is_some()).then_some((token, *end))
}

/// The sheet prefix of the reference or name `text`, with its `!`, and what follows it, the
/// `#REF!` of a reference with no cell left included.
fn parted(text: &str) -> (&str, &str) {
    let error = ErrorValue::Reference.text();
    text.strip_suffix(error)
        .map_or_else(|| split_prefix(text), |prefix| (prefix, error))
}

/// The formula `text` of the cell `at` with each relative row and column written as its distance
/// from the cell: the same text for two cells exactly when one's formula is the other's moved.
fn relative(text: &str, at: CellReference) -> Result<String, ParseError> {
    let distance = |letter: char, line: u32, own: u32, absolute: bool| {
        if absolute {
            format!("{letter}{line}")
        } else {
            format!("{letter}[{}]", i64::from(line) - i64::from(own))
        }
    };
    let mut splices = Vec::new();
    for (token, end) in spans(text)? {
        let Kind::Reference(reference) = token.kind else {
            continue;
        };
        let (prefix, rest) = parted(&reference);
        let parts: Vec<String> = rest
            .split(':')
            .map(|part| {
                let Some((lines, marks)) = marked_area(&format!("{part}:{part}")) else {
                    return part.to_owned();
                };
                let mut written = String::new();
                if !lines.whole_columns() {
                    written.push_str(&distance('R', lines.first_row, at.row, marks.first.row));
                }
                if !lines.whole_rows() {
                    written.push_str(&distance(
                        'C',
                        lines.first_column,
                        at.column,
                        marks.first.column,
                    ));
                }
                written
            })
            .collect();
        splices.push((token.at, end, format!("{prefix}{}", parts.join(":"))));
    }
    Ok(spliced(text, splices))
}

/// The sheets of this workbook `prefix` names; `None` for no prefix, a `!` alone and another
/// workbook's.
fn sheets_of(prefix: &str) -> Option<Span> {
    let written = prefix.strip_suffix('!')?;
    let names = written
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
        .map_or_else(|| written.to_owned(), |quoted| quoted.replace("''", "'"));
    if names.is_empty() || names.contains('[') {
        return None;
    }
    let (first, last) = names.split_once(':').unwrap_or((&names, &names));
    Some((first.to_owned(), last.to_owned()))
}

/// The tokens of the formula `text`, each with the byte it ends at, once the whole of it reads.
fn spans(text: &str) -> Result<Vec<(Token, usize)>, ParseError> {
    parse_defined_name(text)?;
    let read = tokens(text, usize::from(text.starts_with('=')))?;
    let ends: Vec<usize> = read
        .iter()
        .skip(1)
        .map(|token| token.at)
        .chain([text.len()])
        .collect();
    Ok(read.into_iter().zip(ends).collect())
}

/// `text` with each of `splices`, in order, in place of its bytes.
fn spliced(text: &str, splices: Vec<Splice>) -> String {
    let mut written = String::with_capacity(text.len());
    let mut done = 0;
    for (start, end, new) in splices {
        written.push_str(&text[done..start]);
        written.push_str(&new);
        done = end;
    }
    written.push_str(&text[done..]);
    written
}

/// The references of `text` to `table` of this workbook, structured or by its name alone, `own` as
/// for [`renamed_column`].
fn table_references(text: &str, table: &str, own: bool) -> Result<Vec<TableReference>, ParseError> {
    let names_table = |name: &str| {
        let (prefix, bare) = split_prefix(name);
        !prefix.contains('[') && same_name(bare, table)
    };
    let mut found = Vec::new();
    for (token, end) in spans(text)? {
        if let Kind::Structured(written, _items) = token.kind {
            if written.as_deref().map_or(own, names_table) {
                let bracket = token.at + written.map_or(0, |name| name.len());
                found.push((token.at, end, column_names(text, bracket, end)?));
            }
        } else if let Kind::Name(name) = token.kind
            && names_table(&name)
        {
            found.push((token.at, end, Vec::new()));
        } else {
            // No other token names a table.
        }
    }
    Ok(found)
}

/// The sheets a reference with `prefix` is to in a formula on the sheet `own`.
fn target(prefix: &str, own: Option<&str>) -> Option<Span> {
    if prefix.is_empty() {
        own.map(|sheet| (sheet.to_owned(), sheet.to_owned()))
    } else {
        sheets_of(prefix)
    }
}
