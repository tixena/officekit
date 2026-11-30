//! The row and the column of a cell reference, and the rows and columns of an area (ECMA-376
//! Part 1, sections 18.18.7 and 18.18.62, in the A1 style of section 18.17.2.3.1).
//!
//! ```
//! use officekit::xlsx::reference::{Absolute, Area, CellReference, Marks, area, cell};
//! use officekit::xlsx::reference::{column_name, marked_area};
//!
//! assert_eq!(cell("AD58"), Some(CellReference::new(30, 58)));
//! assert_eq!(area("$C$3:$A$1"), Some(Area::new(1, 1, 3, 3)));
//! assert_eq!(column_name(30).as_deref(), Some("AD"));
//! let first = Marks::new(true, false);
//! assert_eq!(
//!     marked_area("$A3:B$4"),
//!     Some((Area::new(1, 3, 2, 4), Absolute::new(first, Marks::new(false, true))))
//! );
//! ```

#[cfg(test)]
mod tests;

/// The last column a sheet has, `XFD`: 16,384.
pub const LAST_COLUMN: u32 = 0x4000;
/// The last row a sheet has: 1,048,576.
pub const LAST_ROW: u32 = 0x0010_0000;

/// Which edges of an area were written with `$`, absolute, and which without, relative (section
/// 18.17.2.3.1).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct Absolute {
    /// The marks of the first column and the first row.
    pub first: Marks,
    /// The marks of the last column and the last row.
    pub last: Marks,
}

impl Absolute {
    /// The marks `first` of the first column and row and `last` of the last ones.
    #[must_use = "this only builds the value"]
    pub const fn new(first: Marks, last: Marks) -> Self {
        Self { first, last }
    }
}

/// A rectangle of cells, each edge counted from 1 and the last ones included.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Area {
    pub first_column: u32,
    pub first_row: u32,
    pub last_column: u32,
    pub last_row: u32,
}

impl Area {
    /// The area from `first_column` and `first_row` to `last_column` and `last_row`.
    #[must_use = "this only builds the value"]
    pub const fn new(first_column: u32, first_row: u32, last_column: u32, last_row: u32) -> Self {
        Self {
            first_column,
            first_row,
            last_column,
            last_row,
        }
    }

    /// Whether the area is whole columns: every row of the sheet.
    #[must_use = "this only returns the value"]
    pub const fn whole_columns(&self) -> bool {
        self.first_row == 1 && self.last_row == LAST_ROW
    }

    /// Whether the area is whole rows: every column of the sheet.
    #[must_use = "this only returns the value"]
    pub const fn whole_rows(&self) -> bool {
        self.first_column == 1 && self.last_column == LAST_COLUMN
    }
}

/// A cell: its column and its row, each from 1.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct CellReference {
    pub column: u32,
    pub row: u32,
}

impl CellReference {
    /// The cell at `column` and `row`.
    #[must_use = "this only builds the value"]
    pub const fn new(column: u32, row: u32) -> Self {
        Self { column, row }
    }
}

/// Whether a column and a row were written with `$`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct Marks {
    /// Whether the column was written with `$`.
    pub column: bool,
    /// Whether the row was written with `$`.
    pub row: bool,
}

impl Marks {
    /// The marks of a column, `column`, and of a row, `row`.
    #[must_use = "this only builds the value"]
    pub const fn new(column: bool, row: bool) -> Self {
        Self { column, row }
    }
}

/// The area `reference` names: a cell, two cells, whole rows or whole columns, each with or
/// without `$`, two edges put in order (section 18.17.2.3.1).
#[must_use = "this only returns the value"]
pub fn area(reference: &str) -> Option<Area> {
    marked_area(reference).map(|(found, _marks)| found)
}

/// The cell `reference` names, such as `AD58` or `$B$12`: its letters in either case, then its
/// row, each after an optional `$` (sections 18.18.7 and 18.17.2.3.1).
#[must_use = "this only returns the value"]
pub fn cell(reference: &str) -> Option<CellReference> {
    marked_cell(reference).map(|(found, _marks)| found)
}

/// The letters of column `column`, from `A` for 1 to `XFD` for [`LAST_COLUMN`] (section
/// 18.17.2.3.1); `None` outside them.
#[must_use = "this only returns the value"]
pub fn column_name(column: u32) -> Option<String> {
    if !(1..=LAST_COLUMN).contains(&column) {
        return None;
    }
    let mut letters = Vec::new();
    let mut rest = column;
    while rest > 0 {
        letters.push(char::from(b'A' + u8::try_from((rest - 1) % 26).ok()?));
        rest = (rest - 1) / 26;
    }
    Some(letters.iter().rev().collect())
}

/// The area `reference` names, as [`area`] reads it, and which of its edges were written with
/// `$`.
///
/// Each mark stays with its edge when two edges are put in order: `$D9:C$3` is `C3:D9` with its
/// last column and first row absolute.
#[must_use = "this only returns the value"]
pub fn marked_area(reference: &str) -> Option<(Area, Absolute)> {
    let Some((first, last)) = reference.split_once(':') else {
        let (one, marks) = marked_cell(reference)?;
        return Some((
            Area::new(one.column, one.row, one.column, one.row),
            Absolute::new(marks, marks),
        ));
    };
    if let Some(((start, start_marks), (end, end_marks))) =
        marked_cell(first).zip(marked_cell(last))
    {
        let [(left, left_mark), (right, right_mark)] = ordered(
            (start.column, start_marks.column),
            (end.column, end_marks.column),
        );
        let [(top, top_mark), (bottom, bottom_mark)] =
            ordered((start.row, start_marks.row), (end.row, end_marks.row));
        return Some((
            Area::new(left, top, right, bottom),
            Absolute::new(
                Marks::new(left_mark, top_mark),
                Marks::new(right_mark, bottom_mark),
            ),
        ));
    }
    if let Some((start, end)) = row(first).zip(row(last)) {
        let [(first_row, first_mark), (last_row, last_mark)] = ordered(start, end);
        return Some((
            Area::new(1, first_row, LAST_COLUMN, last_row),
            Absolute::new(Marks::new(false, first_mark), Marks::new(false, last_mark)),
        ));
    }
    let [(first_column, first_mark), (last_column, last_mark)] =
        ordered(whole_column(first)?, whole_column(last)?);
    Some((
        Area::new(first_column, 1, last_column, LAST_ROW),
        Absolute::new(Marks::new(first_mark, false), Marks::new(last_mark, false)),
    ))
}

/// The column of the letters `text` starts with after an optional `$`, whether the `$` is there,
/// and the text after the letters.
fn column(text: &str) -> Option<(u32, bool, &str)> {
    let (unsigned, mark) = text
        .strip_prefix('$')
        .map_or((text, false), |rest| (rest, true));
    let end = unsigned
        .find(|character: char| !character.is_ascii_alphabetic())
        .unwrap_or(unsigned.len());
    let (letters, rest) = unsigned.split_at(end);
    if letters.is_empty() {
        return None;
    }
    let number = letters.bytes().try_fold(0_u32, |number, letter| {
        number
            .checked_mul(26)?
            .checked_add(u32::from(letter.to_ascii_uppercase() - b'A' + 1))
    })?;
    (number <= LAST_COLUMN).then_some((number, mark, rest))
}

/// The cell `reference` names, as [`cell`] reads it, and the marks of its column and its row.
fn marked_cell(reference: &str) -> Option<(CellReference, Marks)> {
    let (column_number, column_mark, rest) = column(reference)?;
    let (row_number, row_mark) = row(rest)?;
    Some((
        CellReference::new(column_number, row_number),
        Marks::new(column_mark, row_mark),
    ))
}

/// The two edges `start` and `end`, each a number and its mark, the lower first; `start` first
/// when they are the same number.
const fn ordered(start: (u32, bool), end: (u32, bool)) -> [(u32, bool); 2] {
    if end.0 < start.0 {
        [end, start]
    } else {
        [start, end]
    }
}

/// The row `text` is, digits after an optional `$`, from 1 to [`LAST_ROW`], and whether the `$`
/// is there.
fn row(text: &str) -> Option<(u32, bool)> {
    let (digits, mark) = text
        .strip_prefix('$')
        .map_or((text, false), |rest| (rest, true));
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let number: u32 = digits.parse().ok()?;
    (1..=LAST_ROW).contains(&number).then_some((number, mark))
}

/// The column `text` is, letters after an optional `$` and nothing else, and whether the `$` is
/// there.
fn whole_column(text: &str) -> Option<(u32, bool)> {
    let (number, mark, rest) = column(text)?;
    rest.is_empty().then_some((number, mark))
}
