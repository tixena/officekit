//! The formula each cell of a sheet holds: a shared formula's tree moved to the cell that shares
//! it, an array formula over its range, and a data table (ECMA-376 Part 1, sections 18.3.1.40,
//! 18.17.2.7, 18.17.6.2 and 18.17.6.3).

#[cfg(test)]
mod tests;

use alloc::collections::BTreeMap;

use officekit_markup::spreadsheet::{FormulaF, FormulaTypeMember};
use officekit_xml::values::parse::boolean;

use super::book::{Book, Rows};
use super::parse::{Expression, ParseError};
use super::value::ErrorValue;
use crate::xlsx::reference::{
    Area, CellReference, LAST_COLUMN, LAST_ROW, area, column_name, marked_area,
};

/// A cell's formula, whole: what it is and its `ca` flag.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Record {
    /// `ca`: "this formula needs to be recalculated the next time calculation is performed".
    pub calculate: bool,
    /// What the cell holds.
    pub held: Held,
}

/// The formula a cell holds.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Held {
    /// The cell's place in the array formula at index `formula` of [`Book::arrays`]: its offset
    /// from the range's first cell, in columns and in rows.
    Array {
        column: u32,
        formula: usize,
        row: u32,
    },
    /// A cell of a data table (`t="dataTable"`), which the evaluator reports and does not work
    /// out.
    DataTable,
    /// A formula of the cell's own text.
    Own(Expression),
    /// A shared formula's master tree, moved to this cell; the master's own is moved by nothing.
    Shared(Expression),
    /// A formula that cannot be given as a tree, and why.
    Unread(Reason),
}

/// Why a cell's formula is no tree.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Reason {
    /// `bx`: "this formula assigns a value to a name", which officekit does not work out.
    Assigns,
    /// A shared formula whose group has no cell that holds the text.
    NoMaster,
    /// A text the reader refused.
    Unreadable(ParseError),
}

/// An array formula of a sheet (section 18.3.1.40, `t="array"`), worked out once for its range.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Array {
    /// `aca`: "the entire array shall be calculated in full"; when false, "the individual cells of
    /// the array shall be calculated as needed".
    pub always_calculate: bool,
    /// The range, the attribute `ref`.
    pub area: Area,
    /// `ca`: "this formula needs to be recalculated the next time calculation is performed".
    pub calculate: bool,
    /// Whether the formula is a dynamic array formula: its first cell carries `cm`, the cell
    /// metadata index Excel writes for one. Dynamic arrays are Excel's extension and not in
    /// ECMA-376, and the cell metadata part is not read, so any array formula whose cell has a
    /// `cm` attribute is one. Such a formula whose result has more rows or more columns than its
    /// range is `#VALUE!`, the value Excel stores.
    pub dynamic: bool,
    /// The formula.
    pub expression: Expression,
}

/// A sheet's table of formulas.
#[derive(Debug, Default)]
pub(super) struct Formulas {
    arrays: Vec<Array>,
    records: BTreeMap<(u32, u32), Record>,
}

/// A shared group's master: where it is, and what its text gave.
struct Master {
    at: CellReference,
    tree: Result<Expression, Reason>,
}

/// What a part moved off the sheet becomes.
#[derive(Clone, Copy)]
pub(super) enum Beyond {
    /// The whole reference is `#REF!`.
    Error,
    /// The part goes round to the other side of the sheet.
    Wrap,
}

/// How a cell's formula is stored, by `t`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    Array,
    DataTable,
    Own,
    Shared,
}

/// A reference part that leaves the sheet.
struct Off;

impl Book<'_> {
    /// The array formulas of the sheet at index `sheet` whose text could be read, in the order of
    /// the cells that hold them, which [`Held::Array::formula`] indexes.
    #[must_use = "this only returns the value"]
    pub fn arrays(&self, sheet: usize) -> &[Array] {
        self.formulas(sheet)
            .map_or(&[], |table| table.arrays.as_slice())
    }

    /// The formula the cell at `at` of the sheet at index `sheet` holds (sections 18.3.1.40 and
    /// 18.17.6.2): its own, a shared one moved to it, or its place in an array formula or a data
    /// table; `None` for a cell with no `f` outside every array formula and data table.
    ///
    /// Section 18.3.1.40 says of `si`: "The first formula in a group of shared formulas is saved
    /// in the f element. This is considered the 'master' formula cell." and "A cell is shared
    /// only when si is used and t is shared. The formula expression for a cell that is specified
    /// to be part of a shared formula (and is not the master) shall be ignored, and the master
    /// formula shall override." It also says a cell inside the master's range that "does not use
    /// the si and t attributes to indicate that it is shared" keeps its own formula, and "Master
    /// cell references on the same sheet shall not overlap with each other", which is why a group
    /// is found by its `si` on one sheet only. The standard says "Loading and handling of a cell
    /// and formula using an si attribute and whose t value is shared, located outside the range
    /// specified in the master cell associated with the si group, is implementation defined."
    /// officekit's choice for such a cell: it takes the master's tree moved, and the master's
    /// `ref` is not checked.
    ///
    /// The table is built on the first call for a sheet, in time proportional to its cells: the
    /// text of a shared group is read once, at its master, and each cell of the group takes the
    /// master's tree moved by its distance from the master. A cell of an array formula's or a data
    /// table's `ref` is given only when the sheet holds it, so that a `ref` over the whole sheet
    /// costs the cells there are. Of two formulas that claim a cell, the first in the cells' order
    /// holds it; an array formula or a data table is placed before a formula of a cell's own text.
    #[must_use = "this only returns the value"]
    pub fn formula(&self, sheet: usize, at: CellReference) -> Option<&Held> {
        self.record(sheet, at).map(|found| &found.held)
    }

    /// The cell's formula as [`Book::formula`] gives it, with its `ca` flag.
    #[must_use = "this only returns the value"]
    pub fn record(&self, sheet: usize, at: CellReference) -> Option<&Record> {
        self.formulas(sheet)?.records.get(&(at.row, at.column))
    }
}

impl Formulas {
    fn array<R>(
        &mut self,
        rows: &Rows,
        at: CellReference,
        (formula, dynamic): (&FormulaF, bool),
        read: &mut R,
    ) where
        R: FnMut(&str) -> Result<Expression, ParseError>,
    {
        let range = range_of(at, formula);
        let calculate = calculates(formula);
        let held = match tree(formula, read) {
            Ok(expression) => {
                self.arrays.push(Array {
                    always_calculate: formula.aca.as_deref().and_then(boolean).unwrap_or(false),
                    area: range,
                    calculate,
                    dynamic,
                    expression,
                });
                let formula_index = self.arrays.len().saturating_sub(1);
                move |cell: CellReference| Held::Array {
                    column: cell.column.saturating_sub(range.first_column),
                    formula: formula_index,
                    row: cell.row.saturating_sub(range.first_row),
                }
            }
            Err(reason) => return self.unread_range(rows, at, range, calculate, reason),
        };
        self.place(at, calculate, held(at));
        for cell in cells_of(rows, range) {
            self.place(cell, calculate, held(cell));
        }
    }

    fn data_table(&mut self, rows: &Rows, at: CellReference, formula: &FormulaF) {
        let calculate = calculates(formula);
        self.place(at, calculate, Held::DataTable);
        for cell in cells_of(rows, range_of(at, formula)) {
            self.place(cell, calculate, Held::DataTable);
        }
    }

    /// The table of the cells `rows`, each formula's text read by `read`.
    pub(super) fn of<R>(rows: &Rows, read: &mut R) -> Self
    where
        R: FnMut(&str) -> Result<Expression, ParseError>,
    {
        let mut table = Self::default();
        let mut masters: BTreeMap<&str, Master> = BTreeMap::new();
        let formulas: Vec<(CellReference, &FormulaF)> = rows
            .iter()
            .flat_map(|(row, cells)| {
                cells.iter().filter_map(move |(column, held)| {
                    held.formula_f
                        .as_deref()
                        .map(|formula| (CellReference::new(*column, *row), formula))
                })
            })
            .collect();
        for (at, formula) in &formulas {
            if let Some(group) = formula.si.as_deref()
                && kind(formula) == Kind::Shared
                && !formula.value.is_empty()
            {
                masters.entry(group).or_insert_with(|| Master {
                    at: *at,
                    tree: tree(formula, read),
                });
            }
        }
        for (at, formula) in &formulas {
            match kind(formula) {
                Kind::Array => {
                    let dynamic = rows
                        .get(&at.row)
                        .and_then(|cells| cells.get(&at.column))
                        .is_some_and(|held| held.cm.is_some());
                    table.array(rows, *at, (formula, dynamic), read);
                }
                Kind::DataTable => table.data_table(rows, *at, formula),
                Kind::Own | Kind::Shared => {}
            }
        }
        for (at, formula) in &formulas {
            let held = match kind(formula) {
                Kind::Array | Kind::DataTable => continue,
                Kind::Shared => shared(*at, formula, &masters),
                Kind::Own => match tree(formula, read) {
                    Ok(expression) => Held::Own(expression),
                    Err(reason) => Held::Unread(reason),
                },
            };
            table.place(*at, calculates(formula), held);
        }
        table
    }

    fn place(&mut self, at: CellReference, calculate: bool, held: Held) {
        self.records
            .entry((at.row, at.column))
            .or_insert(Record { calculate, held });
    }

    fn unread_range(
        &mut self,
        rows: &Rows,
        at: CellReference,
        range: Area,
        calculate: bool,
        reason: Reason,
    ) {
        self.place(at, calculate, Held::Unread(reason));
        for cell in cells_of(rows, range) {
            self.place(cell, calculate, Held::Unread(reason));
        }
    }
}

/// The cells `rows` hold inside `range`, in order.
fn cells_of(rows: &Rows, range: Area) -> impl Iterator<Item = CellReference> {
    rows.range(range.first_row..=range.last_row)
        .flat_map(move |(row, cells)| {
            cells
                .range(range.first_column..=range.last_column)
                .map(move |(column, _held)| CellReference::new(*column, *row))
        })
}

/// Whether `formula` has `ca`.
fn calculates(formula: &FormulaF) -> bool {
    formula.ca.as_deref().and_then(boolean).unwrap_or(false)
}

/// What `formula`'s `t` makes of it; a `t` that is no value of the type is a formula of the
/// cell's own text.
fn kind(formula: &FormulaF) -> Kind {
    let member = formula.t.as_ref().and_then(|found| found.value().ok());
    if member == Some(FormulaTypeMember::Array) {
        Kind::Array
    } else if member == Some(FormulaTypeMember::DataTable) {
        Kind::DataTable
    } else if member == Some(FormulaTypeMember::Shared) {
        Kind::Shared
    } else {
        Kind::Own
    }
}

/// `expression` as a cell `columns` to the right and `rows` below would hold it: each relative
/// part of each reference moved, each absolute part left (ECMA-376 Part 1, section 18.3.1.40).
///
/// A reference is read with its marks, each part moved and written back: a whole column moves by
/// `columns` only, a whole row by `rows` only, and a reference to another sheet moves the same
/// way. Names, constants and function names are untouched. A part that leaves the sheet, before
/// column A or row 1 or past column XFD or row 1,048,576, makes the whole reference `#REF!`.
/// Sections 18.3.1.40 and 18.17.2.3.1 state no rule for a reference moved off the sheet, so that
/// `#REF!` is officekit's own choice. A reference with a sheet's prefix keeps it before the
/// `#REF!`.
#[must_use = "this only returns the value"]
pub fn moved(expression: &Expression, columns: i64, rows: i64) -> Expression {
    shifted(expression, columns, rows, Beyond::Error)
}

/// `expression` with each relative part of each reference moved `columns` right and `rows` down,
/// wrapping past the sheet's edge to its other side.
///
/// This is how a defined name's formula is read from the cell that uses it, its relative
/// references being relative to A1.
///
/// The references are read and written as [`moved`] does. Sections 18.2.5 and 18.17.2.5 state no
/// rule for a defined name's relative reference; the going round is officekit's own, the value
/// Excel stores.
#[must_use = "this only returns the value"]
pub fn wrapped(expression: &Expression, columns: i64, rows: i64) -> Expression {
    shifted(expression, columns, rows, Beyond::Wrap)
}

/// [`moved`] or [`wrapped`], by `beyond`.
fn shifted(expression: &Expression, columns: i64, rows: i64, beyond: Beyond) -> Expression {
    let again = |inner: &Expression| Box::new(shifted(inner, columns, rows, beyond));
    match expression {
        Expression::Reference(text) => match moved_reference(text, columns, rows, beyond) {
            written if written == "#REF!" => Expression::Error(ErrorValue::Reference),
            written => Expression::Reference(written),
        },
        Expression::Call { arguments, name } => Expression::Call {
            arguments: arguments
                .iter()
                .map(|argument| {
                    argument
                        .as_ref()
                        .map(|inner| shifted(inner, columns, rows, beyond))
                })
                .collect(),
            name: name.clone(),
        },
        Expression::Infix {
            left,
            operator,
            right,
        } => Expression::Infix {
            left: again(left),
            operator: *operator,
            right: again(right),
        },
        Expression::Postfix { operand, operator } => Expression::Postfix {
            operand: again(operand),
            operator: *operator,
        },
        Expression::Prefix { operand, operator } => Expression::Prefix {
            operand: again(operand),
            operator: *operator,
        },
        Expression::Array(_)
        | Expression::Error(_)
        | Expression::Logical(_)
        | Expression::Name(_)
        | Expression::Number(_)
        | Expression::Text(_) => expression.clone(),
        Expression::StructuredReference {
            items: _items,
            table: _table,
        } => expression.clone(),
    }
}

/// The text of the reference `text` moved; `#REF!` after its prefix when a part leaves the sheet.
pub(super) fn moved_reference(text: &str, columns: i64, rows: i64, beyond: Beyond) -> String {
    let (prefix, rest) = split_prefix(text);
    if rest.is_empty() {
        return text.to_owned();
    }
    let parts: Result<Vec<String>, Off> = rest
        .split(':')
        .map(|part| moved_part(part, columns, rows, beyond))
        .collect();
    match parts {
        Ok(written) => format!("{prefix}{}", written.join(":")),
        Err(Off) => format!("{prefix}#REF!"),
    }
}

/// One side of a reference, a cell, a column or a row, moved; as it is when it is none of them.
fn moved_part(part: &str, columns: i64, rows: i64, beyond: Beyond) -> Result<String, Off> {
    let Some((found, marks)) = marked_area(&format!("{part}:{part}")) else {
        return Ok(part.to_owned());
    };
    let first = marks.first;
    let whole_column = found.whole_columns();
    let whole_row = found.whole_rows();
    let column = if whole_row {
        None
    } else {
        Some(shift(
            found.first_column,
            columns,
            first.column,
            LAST_COLUMN,
            beyond,
        )?)
    };
    let row = if whole_column {
        None
    } else {
        Some(shift(found.first_row, rows, first.row, LAST_ROW, beyond)?)
    };
    let dollar = |mark: bool| if mark { "$" } else { "" };
    let mut written = String::new();
    if let Some(number) = column {
        let letters = column_name(number).ok_or(Off)?;
        written.push_str(dollar(first.column));
        written.push_str(&letters);
    }
    if let Some(number) = row {
        written.push_str(dollar(first.row));
        written.push_str(&number.to_string());
    }
    Ok(written)
}

/// The cell's formula when its range or itself is the whole of it.
fn range_of(at: CellReference, formula: &FormulaF) -> Area {
    formula
        .r#ref
        .as_deref()
        .and_then(area)
        .unwrap_or_else(|| Area::new(at.column, at.row, at.column, at.row))
}

/// What the cell at `at` of a shared group, whose own `formula` may hold no text, holds.
fn shared(at: CellReference, formula: &FormulaF, masters: &BTreeMap<&str, Master>) -> Held {
    formula
        .si
        .as_deref()
        .and_then(|group| masters.get(group))
        .map_or(Held::Unread(Reason::NoMaster), |master| {
            match &master.tree {
                Ok(expression) => Held::Shared(moved(
                    expression,
                    i64::from(at.column).saturating_sub(i64::from(master.at.column)),
                    i64::from(at.row).saturating_sub(i64::from(master.at.row)),
                )),
                Err(reason) => Held::Unread(*reason),
            }
        })
}

/// `value` moved by `delta`, left alone when `absolute`; past 1 to `last` it is `Off` or goes
/// round, by `beyond`.
fn shift(value: u32, delta: i64, absolute: bool, last: u32, beyond: Beyond) -> Result<u32, Off> {
    if absolute {
        return Ok(value);
    }
    let moved_value = i64::from(value).saturating_add(delta);
    let placed = match beyond {
        Beyond::Error => moved_value,
        Beyond::Wrap => moved_value
            .saturating_sub(1)
            .rem_euclid(i64::from(last))
            .saturating_add(1),
    };
    u32::try_from(placed)
        .ok()
        .filter(|number| (1..=last).contains(number))
        .ok_or(Off)
}

/// The reference's sheet prefix, with its `!`, and what follows: the last `!` outside a name in
/// apostrophes splits them.
pub(super) fn split_prefix(text: &str) -> (&str, &str) {
    let mut quoted = false;
    let mut end = 0;
    for (index, character) in text.char_indices() {
        match character {
            '\'' => quoted = !quoted,
            '!' if !quoted => end = index.saturating_add(1),
            _ => {}
        }
    }
    text.split_at(end)
}

/// The tree of `formula`'s text, or why there is none.
fn tree<R>(formula: &FormulaF, read: &mut R) -> Result<Expression, Reason>
where
    R: FnMut(&str) -> Result<Expression, ParseError>,
{
    if formula.bx.as_deref().and_then(boolean).unwrap_or(false) {
        return Err(Reason::Assigns);
    }
    read(&formula.value).map_err(Reason::Unreadable)
}
