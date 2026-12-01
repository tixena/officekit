//! A formula worked out on demand (ECMA-376 Part 1, section 18.17): [`evaluate`] for one formula
//! at one cell, and a [`Calculation`] that works any cell's formula out over a [`Book`], keeps
//! each result, finds cycles, and records what it left and why.
//!
//! The value of a referenced cell that holds a formula is that formula worked out, on demand,
//! and kept for the rest of the calculation; a cell with no formula gives its stored value. No
//! order of the cells is fixed before the work starts, for a function that builds a reference
//! chooses its cells only while it is worked out. The standard's own order is not used: section
//! 18.17.6.4 says "The order in which formulas are evaluated is determined by the order of their
//! corresponding c elements in the `calcChain` element of the Calculation Chain part", and a file
//! that a program other than Excel wrote may have no such chain, or one that no longer matches
//! its formulas.
//!
//! A formula is worked out whole or not at all. One the tree alone shows cannot be worked out is
//! left before any of it is worked out; one left for any reason keeps its cell's stored value,
//! which every formula that reads the cell reads. No cell gets a value the calculation is not
//! sure of.
//!
//! ```
//! use officekit::parts::kinds::SpreadsheetKind;
//! use officekit::xlsx::Xlsx;
//! use officekit::xlsx::formula::{Book, Given, Value, Why, evaluate};
//! use officekit::xlsx::reference::cell;
//!
//! let xlsx = Xlsx::new(SpreadsheetKind::Workbook)?;
//! let book = Book::of(&xlsx)?;
//! let at = cell("C5").ok_or("a cell")?;
//! assert_eq!(evaluate("1+2*3", 0, at, &book, &Given::new()), Ok(Value::Number(7.0)));
//! assert_eq!(
//!     evaluate("XIRR(A1:A3,B1:B3)", 0, at, &book, &Given::new()),
//!     Err(Why::UnknownFunction("XIRR".to_owned()))
//! );
//! # Ok::<(), Box<dyn core::error::Error>>(())
//! ```

#[cfg(test)]
mod tests;

use alloc::collections::BTreeMap;
use core::cell::RefCell;
use core::mem;

use officekit_markup::spreadsheet::Cell;

use super::book::{
    Book, Definition, Reference, References, Sheets, operation, prefixed, resolve, structured,
    table_data,
};
use super::functions::{Argument, Context, FUNCTIONS, Function, Source, Work, find};
use super::parse::{Expression, Infix, MAX_DEPTH, Postfix, Prefix, parse};
use super::shared::{Held, moved, wrapped};
use super::value::{self, Array, ErrorValue, Locale, Operand, Reading, Value};
use crate::xlsx::number_format::{DateSystem, cell_date, in_transitional_1900, serial_date_time};
use crate::xlsx::reference::{Area, CellReference};
use crate::xlsx::value::{CellContent, content};

/// The most values a dense array of a reference holds, in an array formula or in an argument that
/// allows a range, and the most results of a call an array formula works out once per element:
/// past it the formula is left as [`Why::TooLarge`] and nothing is allocated. officekit's own
/// bound; the standard states none.
const MOST_ARRAY_VALUES: usize = 50_000_000;

/// A calculation over a [`Book`]: each formula worked out once, on demand, its result kept; the
/// cycles found; and what was left, and why.
///
/// It reads no clock and no other workbook; what the file cannot give, the caller gives in a
/// [`Given`].
#[derive(Debug)]
#[non_exhaustive]
pub struct Calculation<'book> {
    book: &'book Book<'book>,
    given: Given,
    /// What the work kept, taken out while a call works and put back after it, so that a call
    /// that only asks needs no `&mut`.
    kept: RefCell<Kept>,
    table: &'book [Function],
}

/// What a calculation keeps between calls.
#[derive(Debug, Default)]
struct Kept {
    /// The formula [`evaluate`] or a rule's formula was given.
    root: Option<Root>,
    state: State,
}

/// An argument of a call in an array formula, worked out once and kept for the call's runs.
#[derive(Clone, Debug)]
struct KeptArgument {
    /// The rows and the columns of a single-value argument of several values, which the call is
    /// worked out once per element of; `None` for an argument the call reads as it is.
    each: Option<(usize, usize)>,
    /// What the call reads.
    operand: Operand,
}

/// A calculation while a call works: [`Calculation`] with what it kept in hand.
#[derive(Debug)]
struct Working<'work> {
    book: &'work Book<'work>,
    given: &'work Given,
    root: Option<Root>,
    state: State,
    table: &'work [Function],
}

/// What a walk of a tree gave: an array formula's array, or one value, which fills an array
/// formula's range.
#[derive(Debug)]
enum Done {
    Array(Array),
    Value(Value),
}

/// A formula being worked out, on the list of those waiting for the cells they read.
#[derive(Debug)]
struct Frame {
    /// The cells it read that were not worked out yet, to work out before it is walked again.
    children: Vec<Key>,
    /// Whether it reads a cell that is waiting for it: it is in a cycle.
    cyclic: bool,
    key: Key,
    /// The first of `children` not yet visited.
    next: usize,
}

/// What a caller gives that no file holds: the moment `NOW` and `TODAY` answer with, and the
/// locale a text is read as a number in.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Given {
    /// The locale a text in a date or a currency form is read as a number in, as [`Locale`]
    /// says; `None` when the caller gives none, and then only section 18.17.5.3's lexical form
    /// of a number is read.
    pub locale: Option<Locale>,
    /// The moment, a serial date-time in the workbook's date system (section 18.17.4); `None`
    /// when the caller gives none.
    pub now: Option<f64>,
}

/// A formula worked out once: a cell's own or shared formula, an array formula, or the formula
/// [`evaluate`] was given.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Key {
    /// The array formula at index `formula` of the sheet's [`Book::arrays`].
    Array {
        formula: usize,
        sheet: usize,
    },
    Cell {
        column: u32,
        row: u32,
        sheet: usize,
    },
    Given,
}

/// A formula a calculation did not work out: its cell, and why. For an array formula, its
/// range's first cell.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Left {
    /// The cell.
    pub cell: CellReference,
    /// The index of the cell's sheet in the [`Book`].
    pub sheet: usize,
    /// Why the formula was not worked out.
    pub why: Why,
}

/// What a cell's value comes from: its formula and, in an array formula, the cell's offsets from
/// the range's first cell.
#[derive(Clone, Copy, Debug)]
struct Place {
    column: u32,
    key: Key,
    row: u32,
}

/// A defined name: the index of the sheet it is local to, and its name.
type NameKey = (Option<usize>, String);

/// What a read of a cell found.
#[derive(Debug)]
enum Look {
    /// The cell's value.
    Known(Value),
    /// The formula the value waits for.
    Missing(Key),
}

/// The formula [`evaluate`] was given and its place.
#[derive(Debug)]
struct Root {
    at: CellReference,
    /// Whether it stands for its cell's own formula, which a formula that reads the cell then
    /// reaches; a rule's formula only has the cell as its place.
    replaces: bool,
    sheet: usize,
    tree: Expression,
}

/// Where a formula's work stands.
#[derive(Clone, Debug)]
enum Slot {
    /// An array formula's result of more than one value.
    Array(Array),
    /// Left, for this reason: its cells give their stored values.
    Left(Why),
    /// A cell's result, or an array formula's result of one value.
    Value(Value),
    /// Being worked out, or waiting with a cycle for one below it.
    Visiting(Visit),
}

/// What a calculation changes as it works.
#[derive(Debug, Default)]
struct State {
    /// The height of each defined name's formula, its names put in place, that passed the check,
    /// by the sheet of the cell that used it and the name.
    checked: BTreeMap<(usize, NameKey), usize>,
    /// The next order of visit.
    counter: usize,
    /// The formulas being worked out, each waiting for the one after it.
    frames: Vec<Frame>,
    left: Vec<Left>,
    /// Whether a rule's formula that is left is not listed in `left`: it is no cell's formula.
    quiet: bool,
    slots: BTreeMap<Key, Slot>,
    /// The visited formulas that are not settled yet, in the order of visit.
    stack: Vec<Key>,
}

/// A formula visited and not settled yet: its order of visit, and the lowest order it reaches
/// among those still waiting.
#[derive(Clone, Copy, Debug)]
struct Visit {
    index: usize,
    lowlink: usize,
}

/// The walk of one formula's tree, in its place.
struct Walk<'work> {
    book: &'work Book<'work>,
    /// The arguments of the calls of an array formula being worked out, the innermost last, each
    /// kept once worked out.
    calls: Vec<Vec<Option<KeptArgument>>>,
    /// The levels of the tree the walk is in, names' formulas counted.
    depth: usize,
    /// Whether a cell not worked out yet is read as unknown, `#GETTING_DATA`, rather than
    /// stopping the walk: the formula is in a cycle, and the walk only finds what it reads.
    discover: bool,
    given: &'work Given,
    here: (usize, CellReference),
    /// The defined names this walk is working out (`None`) or has worked out, each with
    /// [`Walk::whole`] as it was, which the name's operators read references by.
    names: Vec<((NameKey, bool), Option<Operand>)>,
    /// The range of an array formula; `None` for any other formula.
    range: Option<Area>,
    /// The cycle the walk read a cell of, which leaves the formula with it unless the workbook
    /// iterates.
    read_cycle: Option<Why>,
    /// How the walk reads a text as a number.
    reading: Reading<'work>,
    root: Option<&'work Root>,
    state: &'work mut State,
    /// Whether the walk stopped at a cell not worked out yet.
    stopped: bool,
    table: &'work [Function],
    /// The formulas whose cells the walk read before they were worked out.
    wait: Vec<Key>,
    /// Whether the walk is in an argument that allows a range (section 18.17.2.4), whose
    /// operators read references whole, as arrays, outside an array formula too.
    whole: bool,
}

/// What a walk of a formula gave, and the formulas it waits for.
#[derive(Debug)]
struct Walked {
    result: Result<Done, Why>,
    wait: Vec<Key>,
}

/// Why a formula was not worked out. Its cell keeps its stored value, and a formula that reads
/// the cell reads that value, except for [`Why::Cycle`].
#[derive(Clone, Debug, Eq, Hash, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum Why {
    /// The formula reaches itself through its references, or through a defined name that reaches
    /// itself, or it reads a cell that does. Every cell of the cycle keeps its stored value, and
    /// so does a cell that reads a cell of a cycle, directly or through other formulas: it is left
    /// with the cycle. Section 18.2.2 (`calcPr`, `iterate`) says: "A value of 0 or false indicates
    /// that the application should not attempt to calculate formulas with circular references.
    /// The calculation engine stops on the first iteration when it encounters a circular
    /// references." Working out such a cell encounters the cycle, so the engine stops there, as
    /// Excel does. A cycle is reported and not iterated: the workbook's `iterate` setting
    /// ([`Book::iterate`] reads it) is not obeyed, for an iteration's values depend on how many
    /// rounds are run; a workbook that iterates keeps the reading of a cycle's cell from outside
    /// it as that cell's stored value.
    #[error("the formula reaches itself through its references")]
    Cycle,
    /// The cell belongs to a data table (`t="dataTable"`, section 18.3.1.40: "A data table is a
    /// range of cells that shows how changing certain values in one or more formulas affects the
    /// results of those formulas"), whose values officekit does not work out.
    #[error("the cell belongs to a data table")]
    DataTable,
    /// The formula reads another workbook, which officekit does not read.
    #[error("the formula reads another workbook")]
    ExternalWorkbook,
    /// The formula reaches a function that answers with the moment, or reads as a number a text
    /// of a day and a month alone, which the caller's [`Locale`] puts in the moment's year, and
    /// the caller gave no moment ([`Given::now`]). officekit reads no clock.
    #[error("the formula needs the moment, and the caller gave none")]
    NoMoment,
    /// The workbook calculates with the values its cells show (section 18.2.2, `calcPr`,
    /// `fullPrecision` off, which [`Book::full_precision`] reads): "A value of 0 or false
    /// indicates the application uses the display values of the referenced cells when performing
    /// calculations", and "when `fullPrecision` is false, the calculated value as displayed must be
    /// saved to file". Every value would have to be rounded by its cell's number format before
    /// another formula reads it, so no formula of such a workbook is worked out.
    #[error("the workbook calculates with the values its cells show")]
    PrecisionAsShown,
    /// A formula whose arrays would hold more values than officekit works out at once (an array
    /// formula's, those of an argument that allows a range, or the results of a call an array
    /// formula works out once per element), or an array formula whose range has more cells than a
    /// recalculation writes at once.
    #[error("the formula's arrays would hold more values than officekit works out at once")]
    TooLarge,
    /// The formula calls a function [`FUNCTIONS`] does not have; the name as the formula writes
    /// it.
    #[error("the formula calls a function officekit does not work out: {0}")]
    UnknownFunction(String),
    /// The formula gives a date as text, in a form officekit does not read. Section 18.17.7.78 and
    /// its like allow "any date and/or time format", which depends on a place: only the ISO 8601
    /// forms of section 18.17.4 are read, and the date forms of the caller's [`Locale`] when it
    /// gives one. No date is guessed.
    #[error("the formula gives a date as text in a form officekit does not read")]
    UnreadDate,
    /// The formula cannot be read or cannot be worked out as written: a text the reader refused,
    /// a shared formula whose group has no master, a formula that assigns a value to a name
    /// (`bx`), a call with fewer or more arguments than its function takes, a defined name marked
    /// as a function, a macro or a procedure or whose formula the reader refused, or a formula
    /// nested deeper than [`MAX_DEPTH`] once its names' formulas are put in place.
    #[error("the formula cannot be read or worked out as written")]
    UnreadFormula,
}

impl<'book> Calculation<'book> {
    /// The element of the array formula at index `formula` of the sheet at index `sheet`'s
    /// [`Book::arrays`] that the cell `row` rows and `column` columns from its range's first cell
    /// takes, for a cell the sheet holds no element for.
    ///
    /// # Errors
    ///
    /// The [`Why`] of an array formula that is not worked out.
    pub(super) fn array_element(
        &self,
        sheet: usize,
        formula: usize,
        row: u32,
        column: u32,
    ) -> Result<Value, Why> {
        self.working(|working| working.array_element(sheet, formula, row, column))
    }

    /// The value of `tree` as the cell `at` of the sheet at index `sheet` holds it, worked out
    /// in place of the cell's own formula.
    fn formula(&self, tree: Expression, sheet: usize, at: CellReference) -> Result<Value, Why> {
        self.working(|working| working.formula(tree, sheet, at, true, false))
    }

    /// Whether the formula of a conditional format rule holds for the cell `cell` of the sheet at
    /// index `sheet`, its range's top-left cell being `first`: each relative reference of the
    /// formula is moved by the distance from `first`, and the formula is worked out with `cell` as
    /// its place, so that `ROW()` is the cell's row.
    ///
    /// The formula holds when its value is a logical true or a number other than zero (section
    /// 18.3.1.43: "The content of this element is a formula whose calculated value specifies the
    /// criteria for the conditional formatting rule"). A logical false, zero and a blank do not
    /// hold. The standard says nothing of text or an error value: officekit's reading is that the
    /// rule does not hold for either.
    ///
    /// Unlike [`evaluate`], the formula does not stand for any cell's own: a formula that reads
    /// `cell` reads the value the cell has. Each cell it reads is worked out once for the whole
    /// calculation, and a formula that is not worked out is not listed by [`left`](Self::left).
    ///
    /// # Errors
    ///
    /// [`Why::UnreadFormula`] for a text the reader refuses, and the [`Why`] of a formula that is
    /// not worked out.
    pub fn holds(
        &self,
        formula: &str,
        sheet: usize,
        first: CellReference,
        cell: CellReference,
    ) -> Result<bool, Why> {
        Ok(match self.worked(formula, sheet, first, cell)? {
            Value::Boolean(logical) => logical,
            Value::Number(number) => number != 0.0,
            Value::Blank | Value::Error(_) | Value::Text(_) => false,
        })
    }

    /// Every formula the calculation did not work out so far, in the order it found them.
    #[must_use = "this only returns the value"]
    pub fn left(&mut self) -> &[Left] {
        &self.kept.get_mut().state.left
    }

    /// A calculation over `book`, the caller giving `given`, with every function of
    /// [`FUNCTIONS`].
    #[must_use = "this only builds the value"]
    pub fn new(book: &'book Book<'_>, given: &Given) -> Self {
        Self::with_table(book, given, FUNCTIONS)
    }

    /// The value of the cell `at` of the sheet at index `sheet`: its formula worked out, or the
    /// value it stores when it holds no formula.
    ///
    /// A cell's stored value is read as section 18.17.6.6 writes it: a number's text as a double,
    /// a shared or an inline string as text, a logical value, an error's text as its error value,
    /// and no value as a blank. A date cell (section 18.17.6.7: "the value of the cell is
    /// expressed as a string conforming to one of the ISO 8601 lexical formats specified in
    /// §18.17.4") is its serial date-time in the workbook's 1900 or 1904 date system, by the
    /// conversion officekit makes of a date cell when it saves a Transitional file
    /// ([`serial_date_time`]). In a Transitional workbook of the 1900 system a date before
    /// 1900-01-01 is `#NUM!`: ECMA-376 Part 4, section 15.3.4 makes a serial date-time below 1
    /// invalid, and section 18.17.3 names `#NUM!` for "a value that is outside the domain over
    /// which that function is defined", the nearest error the standard gives; the choice is
    /// officekit's. A Strict workbook keeps Part 1's serials. A stored value its type cannot read
    /// is a blank, as [`CellContent::Blank`] holds it.
    ///
    /// # Errors
    ///
    /// The [`Why`] of a formula that is not worked out.
    pub fn value(&mut self, sheet: usize, at: CellReference) -> Result<Value, Why> {
        self.working(|working| working.value(sheet, at))
    }

    /// A calculation over `book` with the functions of `table`, sorted by name.
    fn with_table(book: &'book Book<'_>, given: &Given, table: &'book [Function]) -> Self {
        Self {
            book,
            given: given.clone(),
            kept: RefCell::new(Kept::default()),
            table,
        }
    }

    /// The value of the formula of a rule written for `first`, moved to `cell` and worked out
    /// there, as [`holds`](Self::holds) reads it.
    pub(crate) fn worked(
        &self,
        formula: &str,
        sheet: usize,
        first: CellReference,
        cell: CellReference,
    ) -> Result<Value, Why> {
        let written = parse(formula).map_err(|_error| Why::UnreadFormula)?;
        let tree = if first == cell {
            written
        } else {
            moved(
                &written,
                i64::from(cell.column) - i64::from(first.column),
                i64::from(cell.row) - i64::from(first.row),
            )
        };
        self.working(|working| working.formula(tree, sheet, cell, false, true))
    }

    /// Run `work` over what the calculation kept, and keep what it leaves.
    fn working<T>(&self, work: impl FnOnce(&mut Working<'_>) -> T) -> T {
        let kept = self.kept.take();
        let mut working = Working {
            book: self.book,
            given: &self.given,
            root: kept.root,
            state: kept.state,
            table: self.table,
        };
        let found = work(&mut working);
        self.kept.replace(Kept {
            root: working.root,
            state: working.state,
        });
        found
    }
}

impl Working<'_> {
    /// The element of the array formula at index `formula` of the sheet at index `sheet`'s
    /// [`Book::arrays`] that the cell `row` rows and `column` columns from its range's first cell
    /// takes.
    fn array_element(
        &mut self,
        sheet: usize,
        formula: usize,
        row: u32,
        column: u32,
    ) -> Result<Value, Why> {
        let key = Key::Array { formula, sheet };
        self.work(key);
        match self.state.slots.get(&key) {
            Some(Slot::Array(array)) => Ok(element(array, row, column)),
            Some(Slot::Value(found)) => Ok(found.clone()),
            Some(Slot::Left(why)) => Err(why.clone()),
            Some(Slot::Visiting(_)) | None => Err(Why::Cycle),
        }
    }

    /// The value of `tree` as the cell `at` of the sheet at index `sheet` holds it, worked out
    /// in place of the cell's own formula when `replaces`.
    fn formula(
        &mut self,
        tree: Expression,
        sheet: usize,
        at: CellReference,
        replaces: bool,
        quiet: bool,
    ) -> Result<Value, Why> {
        self.root = Some(Root {
            at,
            replaces,
            sheet,
            tree,
        });
        self.state.quiet = quiet;
        self.state.slots.remove(&Key::Given);
        self.work(Key::Given);
        match self.state.slots.get(&Key::Given) {
            Some(Slot::Value(value)) => Ok(value.clone()),
            Some(Slot::Left(why)) => Err(why.clone()),
            Some(Slot::Array(_) | Slot::Visiting(_)) | None => Err(Why::UnreadFormula),
        }
    }

    /// Settle `key` after a walk: wait for the cells it read, walk it again to find what a
    /// formula of a cycle reads, or keep its result.
    fn settle(&mut self, key: Key, cyclic: bool, walked: Walked) {
        let mut unvisited = Vec::new();
        let mut waiting = cyclic;
        for wanted in walked.wait {
            match self.state.slots.get(&wanted) {
                None => unvisited.push(wanted),
                Some(Slot::Visiting(_)) => {
                    waiting = true;
                    self.state.lower(key, wanted);
                }
                Some(Slot::Array(_) | Slot::Left(_) | Slot::Value(_)) => {}
            }
        }
        unvisited.sort_unstable();
        unvisited.dedup();
        let Some(frame) = self.state.frames.last_mut() else {
            return;
        };
        if waiting && !cyclic {
            frame.cyclic = true;
            return;
        }
        if !unvisited.is_empty() {
            frame.children = unvisited;
            return;
        }
        self.state.frames.pop();
        if waiting {
            if self.state.is_root(key) {
                while let Some(popped) = self.state.stack.pop() {
                    let place = place_of(self.book, self.root.as_ref(), popped);
                    self.state.resolve(popped, Slot::Left(Why::Cycle), place);
                    if popped == key {
                        break;
                    }
                }
            }
            return;
        }
        while let Some(popped) = self.state.stack.pop() {
            if popped == key {
                break;
            }
            self.state.slots.remove(&popped);
        }
        let slot = match walked.result {
            Ok(Done::Array(array)) => Slot::Array(array),
            Ok(Done::Value(found)) => Slot::Value(found),
            Err(why) => Slot::Left(why),
        };
        let place = place_of(self.book, self.root.as_ref(), key);
        self.state.resolve(key, slot, place);
    }

    /// The value of the cell `at` of the sheet at index `sheet`.
    fn value(&mut self, sheet: usize, at: CellReference) -> Result<Value, Why> {
        let Some(place) = key_of(self.book, self.root.as_ref(), &mut self.state, sheet, at) else {
            return Ok(stored_at(self.book, sheet, at));
        };
        self.work(place.key);
        match self.state.slots.get(&place.key) {
            Some(Slot::Value(found)) => Ok(found.clone()),
            Some(Slot::Array(array)) => Ok(element(array, place.row, place.column)),
            Some(Slot::Left(why)) => Err(why.clone()),
            Some(Slot::Visiting(_)) | None => Err(Why::Cycle),
        }
    }

    /// Visit `key`: leave it when it cannot be worked out, else put it on the list to walk.
    fn visit(&mut self, key: Key) {
        let book = self.book;
        let table = self.table;
        let Self {
            book: _book,
            given: _given,
            root,
            state,
            table: _table,
        } = self;
        let found = if book.full_precision() {
            formula_of(book, root.as_ref(), key).map_or(
                Some(Why::UnreadFormula),
                |(tree, here, _)| {
                    Check {
                        book,
                        checked: &mut state.checked,
                        open: Vec::new(),
                        sheet: here.0,
                        table,
                    }
                    .tree(tree, 1)
                    .err()
                },
            )
        } else {
            Some(Why::PrecisionAsShown)
        };
        if let Some(why) = found {
            let place = place_of(book, root.as_ref(), key);
            state.resolve(key, Slot::Left(why), place);
            return;
        }
        let index = state.counter;
        state.counter += 1;
        state.slots.insert(
            key,
            Slot::Visiting(Visit {
                index,
                lowlink: index,
            }),
        );
        state.stack.push(key);
        state.frames.push(Frame {
            children: Vec::new(),
            cyclic: false,
            key,
            next: 0,
        });
    }

    /// Walk the formula of `key` once, a cell not worked out yet read as unknown when
    /// `discover`. A formula that read a day and a month alone as a number with no moment given
    /// is left as [`Why::NoMoment`].
    fn walk(&mut self, key: Key, discover: bool) -> Walked {
        let book = self.book;
        let given = self.given;
        let table = self.table;
        let Self {
            book: _book,
            given: _given,
            root,
            state,
            table: _table,
        } = self;
        let Some((tree, here, range)) = formula_of(book, root.as_ref(), key) else {
            return Walked {
                result: Err(Why::UnreadFormula),
                wait: Vec::new(),
            };
        };
        let mut walk = Walk {
            book,
            calls: Vec::new(),
            depth: 0,
            discover,
            given,
            here,
            names: Vec::new(),
            range,
            read_cycle: None,
            reading: Reading::new(given.locale.as_ref(), given.now, book.date_system()),
            root: root.as_ref(),
            state,
            stopped: false,
            table,
            wait: Vec::new(),
            whole: false,
        };
        let result = match walk.work(tree) {
            Ok(_done) if walk.read_cycle.is_some() => Err(Why::Cycle),
            _ if walk.reading.missed() => Err(Why::NoMoment),
            Ok(Done::Array(array)) if overflows(book, key, &array) => {
                Ok(Done::Value(Value::Error(ErrorValue::Value)))
            }
            other => other,
        };
        Walked {
            result,
            wait: walk.wait,
        }
    }

    /// Work `start` out, and every formula it reads first, with a list of the formulas waiting
    /// rather than by recursion, so that a chain of cells as long as a sheet takes no stack.
    ///
    /// The formulas are visited depth first. A walk that reads a cell not worked out yet stops,
    /// visits that cell's formula, and is walked again once it is worked out. A walk that reads a
    /// cell still waiting below it has found a cycle: the formulas that reach each other through
    /// what they read (the strongly connected components of Tarjan's algorithm over those reads)
    /// are each left as a cycle together.
    fn work(&mut self, start: Key) {
        if self.state.slots.contains_key(&start) {
            return;
        }
        self.visit(start);
        while let Some(frame) = self.state.frames.last_mut() {
            if let Some(child) = frame.children.get(frame.next).copied() {
                frame.next += 1;
                if !self.state.slots.contains_key(&child) {
                    self.visit(child);
                }
                continue;
            }
            let key = frame.key;
            let cyclic = frame.cyclic;
            let children = mem::take(&mut frame.children);
            frame.next = 0;
            for child in children {
                self.state.lower(key, child);
            }
            let walked = self.walk(key, cyclic);
            self.settle(key, cyclic, walked);
        }
    }
}

/// The static check of a formula: what the tree alone shows cannot be worked out, found before
/// any of it is worked out.
struct Check<'work> {
    book: &'work Book<'work>,
    checked: &'work mut BTreeMap<(usize, NameKey), usize>,
    /// The defined names whose formulas are being checked.
    open: Vec<NameKey>,
    /// The sheet of the formula's cell.
    sheet: usize,
    table: &'work [Function],
}

impl Check<'_> {
    /// The height of the defined name `text` at level `level`, its formula put in place.
    fn name(&mut self, text: &str, level: usize) -> Result<usize, Why> {
        if matches!(prefixed(text, self.book), Ok((Sheets::External, _))) {
            return Err(Why::ExternalWorkbook);
        }
        let book = self.book;
        let Some(defined) = book.name(text, self.sheet) else {
            return Ok(1);
        };
        let open = (defined.sheet, defined.name.clone());
        if self.open.contains(&open) {
            return Err(Why::Cycle);
        }
        let cached = (self.sheet, open.clone());
        if let Some(height) = self.checked.get(&cached) {
            return if level + height > MAX_DEPTH {
                Err(Why::UnreadFormula)
            } else {
                Ok(height + 1)
            };
        }
        let tree = match &defined.definition {
            Definition::Formula(tree) => tree,
            Definition::Code(_) | Definition::Unreadable(_) => return Err(Why::UnreadFormula),
        };
        self.open.push(open);
        let height = self.tree(tree, level + 1);
        self.open.pop();
        let found = height?;
        self.checked.insert(cached, found);
        Ok(found + 1)
    }

    /// The height of `tree`, whose root is at level `level`, each name's formula put in place;
    /// the first reason in the tree's order why it cannot be worked out.
    fn tree(&mut self, tree: &Expression, level: usize) -> Result<usize, Why> {
        if level > MAX_DEPTH {
            return Err(Why::UnreadFormula);
        }
        let below = match tree {
            Expression::Array(rows) => {
                let mut highest = 0;
                for item in rows.iter().flatten() {
                    highest = highest.max(self.tree(item, level + 1)?);
                }
                highest
            }
            Expression::Call { arguments, name } => {
                let function =
                    find(self.table, name).ok_or_else(|| Why::UnknownFunction(name.clone()))?;
                if !function.arguments.contains(&arguments.len()) {
                    return Err(Why::UnreadFormula);
                }
                let mut highest = 0;
                for argument in arguments.iter().flatten() {
                    highest = highest.max(self.tree(argument, level + 1)?);
                }
                highest
            }
            Expression::Infix {
                left,
                operator: _operator,
                right,
            } => {
                let first = self.tree(left, level + 1)?;
                first.max(self.tree(right, level + 1)?)
            }
            Expression::Name(text) => return self.name(text, level),
            Expression::Postfix {
                operand,
                operator: Postfix::Percent,
            }
            | Expression::Prefix {
                operand,
                operator: Prefix::Minus | Prefix::Plus,
            } => self.tree(operand, level + 1)?,
            Expression::Reference(text) => {
                if resolve(text, self.book)
                    .is_ok_and(|reference| reference.sheets == Sheets::External)
                {
                    return Err(Why::ExternalWorkbook);
                }
                0
            }
            Expression::StructuredReference {
                items: _items,
                table,
            } => {
                if external_table(table.as_deref()) {
                    return Err(Why::ExternalWorkbook);
                }
                0
            }
            Expression::Error(_)
            | Expression::Logical(_)
            | Expression::Number(_)
            | Expression::Text(_) => 0,
        };
        Ok(below + 1)
    }
}

impl Given {
    /// What a caller gives when it gives nothing: no locale and no moment.
    #[must_use = "this only builds the value"]
    pub const fn new() -> Self {
        Self {
            locale: None,
            now: None,
        }
    }

    /// `self` with the locale `locale`, which a text is read as a number in.
    #[must_use = "this only builds the value"]
    pub fn with_locale(self, locale: Locale) -> Self {
        Self {
            locale: Some(locale),
            ..self
        }
    }

    /// `self` with the moment `serial`, a serial date-time in the workbook's date system.
    #[must_use = "this only builds the value"]
    pub fn with_now(self, serial: f64) -> Self {
        Self {
            now: Some(serial),
            ..self
        }
    }
}

impl State {
    /// Whether `key` is the first visited of the formulas that reach each other with it.
    fn is_root(&self, key: Key) -> bool {
        matches!(
            self.slots.get(&key),
            Some(Slot::Visiting(visit)) if visit.index == visit.lowlink
        )
    }

    /// Lower the lowest order `key` reaches to that of `wanted`, when both are waiting.
    fn lower(&mut self, key: Key, wanted: Key) {
        let Some(Slot::Visiting(reached)) = self.slots.get(&wanted) else {
            return;
        };
        let lowest = reached.lowlink;
        if let Some(Slot::Visiting(visit)) = self.slots.get_mut(&key) {
            visit.lowlink = visit.lowlink.min(lowest);
        }
    }

    /// Settle `key` as `slot`, recording it at `place` when it is left.
    fn resolve(&mut self, key: Key, slot: Slot, place: (usize, CellReference)) {
        if let Slot::Left(why) = &slot
            && !(self.quiet && key == Key::Given)
        {
            self.left.push(Left {
                cell: place.1,
                sheet: place.0,
                why: why.clone(),
            });
        }
        self.slots.insert(key, slot);
    }
}

impl Walk<'_> {
    /// Every value of `operand`, after reading every cell of a reference at once.
    fn all(&mut self, operand: &Operand) -> Result<Vec<(Value, Source)>, Why> {
        match operand {
            Operand::Array(array) => Ok(array
                .values()
                .iter()
                .map(|found| (found.clone(), Source::Formula))
                .collect()),
            Operand::References(references) => {
                let mut values = Vec::new();
                let mut missing = Vec::new();
                for reference in &references.areas {
                    let sheets = match reference.sheets {
                        Sheets::External => return Err(Why::ExternalWorkbook),
                        Sheets::One(sheet) => sheet..=sheet,
                        Sheets::Own => self.here.0..=self.here.0,
                        Sheets::Span(first, last) => first..=last,
                    };
                    for sheet in sheets {
                        for (_at, found) in self.gather(sheet, reference.area, &mut missing) {
                            values.push((found, Source::Cell));
                        }
                    }
                }
                self.missed(missing)?;
                Ok(values)
            }
            Operand::Value(found) => Ok(vec![(found.clone(), Source::Formula)]),
        }
    }

    /// The values of the cells of one area, row by row, as an array.
    ///
    /// So that a whole column costs the cells the sheet holds, an area is cut past both the last
    /// row the sheet holds a cell in and the rows of the array formula's range, and likewise for
    /// its columns: every cell cut is blank, and no cell of the range loses its element.
    fn array_of(&mut self, references: &References) -> Result<Operand, Why> {
        let [reference] = references.areas.as_slice() else {
            return Ok(Operand::Value(Value::Error(ErrorValue::Value)));
        };
        let Some(sheet) = self.sheet_of(reference.sheets)? else {
            return Ok(Operand::Value(Value::Error(ErrorValue::Value)));
        };
        let used = self.book.used(sheet);
        let whole = reference.area;
        let range = self.range.unwrap_or(Area::new(1, 1, 1, 1));
        let reach = |first: u32, last: u32, used_last: u32, range_first: u32, range_last: u32| {
            let wanted = first.saturating_add(range_last.saturating_sub(range_first));
            last.min(used_last.max(wanted).max(first))
        };
        let area = Area::new(
            whole.first_column,
            whole.first_row,
            reach(
                whole.first_column,
                whole.last_column,
                used.last_column,
                range.first_column,
                range.last_column,
            ),
            reach(
                whole.first_row,
                whole.last_row,
                used.last_row,
                range.first_row,
                range.last_row,
            ),
        );
        let columns =
            usize::try_from(area.last_column.saturating_sub(area.first_column) + 1).unwrap_or(0);
        let rows = usize::try_from(area.last_row.saturating_sub(area.first_row) + 1).unwrap_or(0);
        let size = columns
            .checked_mul(rows)
            .filter(|size| *size <= MOST_ARRAY_VALUES)
            .ok_or(Why::TooLarge)?;
        let mut missing = Vec::new();
        let found = self.gather(sheet, area, &mut missing);
        self.missed(missing)?;
        let mut values = vec![Value::Blank; size];
        for (at, held) in found {
            let row = usize::try_from(at.row.saturating_sub(area.first_row)).unwrap_or(0);
            let column = usize::try_from(at.column.saturating_sub(area.first_column)).unwrap_or(0);
            if let Some(slot) = values.get_mut(row * columns + column) {
                *slot = held;
            }
        }
        Ok(Array::new(columns, values).map_or(
            Operand::Value(Value::Error(ErrorValue::Value)),
            Operand::Array,
        ))
    }

    /// A call of the function `name` with `arguments`; in an array formula, one that takes a
    /// single-value argument is [`lifted`](Self::lifted).
    fn call(&mut self, name: &str, arguments: &[Option<Expression>]) -> Result<Operand, Why> {
        let function =
            find(self.table, name).ok_or_else(|| Why::UnknownFunction(name.to_owned()))?;
        if !function.arguments.contains(&arguments.len()) {
            return Err(Why::UnreadFormula);
        }
        let single = (0..arguments.len())
            .any(|place| !function.ranges.allows(place) && !function.passed.contains(&place));
        if self.range.is_none() || !single {
            let given: Vec<Argument<'_>> = arguments
                .iter()
                .enumerate()
                .map(|(place, argument)| {
                    Argument::new(
                        argument.as_ref(),
                        function.ranges.allows(place),
                        function.passed.contains(&place),
                        None,
                    )
                })
                .collect();
            return self.run(function, &given);
        }
        let call = self.calls.len();
        self.calls.push(vec![None; arguments.len()]);
        let result = self.lifted(function, arguments, call);
        self.calls.truncate(call);
        result
    }

    /// The value of the first cell of the first area of `references`, the cell a formula reads
    /// where it needs one value and does no implicit intersection; `#VALUE!` for no area or for a
    /// span of sheets.
    fn first_cell(&mut self, references: &References) -> Result<Value, Why> {
        let Some(reference) = references.areas.first() else {
            return Ok(Value::Error(ErrorValue::Value));
        };
        let at = CellReference::new(reference.area.first_column, reference.area.first_row);
        self.sheet_of(reference.sheets)?
            .map_or(Ok(Value::Error(ErrorValue::Value)), |sheet| {
                self.read(sheet, at)
            })
    }

    /// The cells of `area` on the sheet at index `sheet` that the sheet holds, each with its
    /// value; the formulas not worked out yet go to `missing`, and their cells are unknown.
    fn gather(
        &mut self,
        sheet: usize,
        area: Area,
        missing: &mut Vec<Key>,
    ) -> Vec<(CellReference, Value)> {
        let book = self.book;
        book.cells(sheet, area)
            .map(|(at, held)| {
                let found = match self.look(sheet, at, Some(held)) {
                    Look::Known(found) => found,
                    Look::Missing(key) => {
                        missing.push(key);
                        unknown()
                    }
                };
                (at, found)
            })
            .collect()
    }

    /// The infix operator `operator` on `left` and `right`.
    fn infix(
        &mut self,
        left: &Expression,
        operator: Infix,
        right: &Expression,
    ) -> Result<Operand, Why> {
        let first = self.tree(left)?;
        let second = self.tree(right)?;
        if let Some(operate) = operation(operator) {
            return Ok(match (&first, &second) {
                (Operand::References(one), Operand::References(other)) => {
                    operate(one, other, Some(self.here.0)).map_or_else(
                        |error| Operand::Value(Value::Error(error)),
                        Operand::References,
                    )
                }
                _ => value::infix_operands(operator, &first, &second),
            });
        }
        let first_read = self.values(first)?;
        let second_read = self.values(second)?;
        Ok(value::infix_operands_with(
            operator,
            &first_read,
            &second_read,
            Some(&self.reading),
        ))
    }

    /// A call of `function` with `arguments` in an array formula, its arguments kept at index
    /// `call` of [`Walk::calls`]: worked out once per element of its single-value arguments of
    /// several values.
    ///
    /// Section 18.17.2.7 lists among what array formulas do: "Executing one formula several times
    /// to generate an array of results. [Example: The array formula SIN(A1:A3) returns an array
    /// with three elements, those being the sines of A1, A2 and A3, respectively. end example]".
    /// Section 18.17.2.4's example: "SQRT(A1:A4) ... If it is used in an array formula spanning
    /// multiple contiguous cells in a column, it will return 1, 1.41, 1.73, 2, #N/A, …,
    /// respectively, in the cells in its vertical output range."
    ///
    /// The single-value arguments are those the function's [`Function::ranges`] does not allow
    /// and its [`Function::passed`] does not list. The call is run once, each argument worked out
    /// when the function first reads it and kept, an argument passed through kept whole; when no
    /// single-value argument it read holds several values, that run is the result, so an argument
    /// the function does not read, as the branch `IF` does not take, is never worked out.
    /// Otherwise every argument that allows no range is worked out, an argument passed through
    /// read as a single-value one is, and the call is run once per place of the broadcast shape of
    /// those of several values, the largest rows and columns among them: an argument of one row is
    /// repeated down the rows and one of one column across the columns, and a place an argument
    /// lacks is `#N/A`. Each run reads each such argument's element at its place, a reference's as
    /// the reference to that one cell of the cut [`Walk::array_of`] reads, and every other
    /// argument as given; it gives one value, the first of what the function gives. A shape of
    /// more than [`MOST_ARRAY_VALUES`] places leaves the formula as [`Why::TooLarge`].
    fn lifted(
        &mut self,
        function: &Function,
        arguments: &[Option<Expression>],
        call: usize,
    ) -> Result<Operand, Why> {
        let given: Vec<Argument<'_>> = arguments
            .iter()
            .enumerate()
            .map(|(place, argument)| {
                let kept = argument.as_ref().map(|_tree| (call, place));
                Argument::new(
                    argument.as_ref(),
                    function.ranges.allows(place),
                    function.passed.contains(&place),
                    kept,
                )
            })
            .collect();
        let once = self.run(function, &given)?;
        let lifts = self
            .calls
            .get(call)
            .is_some_and(|kept| kept.iter().flatten().any(|found| found.each.is_some()));
        if !lifts {
            return Ok(once);
        }
        let mut several = Vec::new();
        for (place, argument) in given.iter().enumerate() {
            if argument.range() {
                continue;
            }
            let worked = Work::operand(self, argument)?;
            let whole = if argument.passed() {
                let spread = self.spread(worked)?;
                if let Some(slot) = self
                    .calls
                    .get_mut(call)
                    .and_then(|kept| kept.get_mut(place))
                {
                    *slot = Some(spread.clone());
                }
                spread
            } else {
                match self.calls.get(call).and_then(|kept| kept.get(place)) {
                    Some(Some(found)) => found.clone(),
                    Some(None) | None => continue,
                }
            };
            if whole.each.is_some() {
                several.push((place, whole));
            }
        }
        let (rows, columns) = several
            .iter()
            .filter_map(|(_place, whole)| whole.each)
            .fold((1, 1), |(rows, columns), (more_rows, more_columns)| {
                (rows.max(more_rows), columns.max(more_columns))
            });
        let size = rows
            .checked_mul(columns)
            .filter(|size| *size <= MOST_ARRAY_VALUES)
            .ok_or(Why::TooLarge)?;
        let mut values = Vec::with_capacity(size);
        for row in 0..rows {
            for column in 0..columns {
                values.push(self.run_at(function, &given, call, &several, (row, column))?);
            }
        }
        Ok(Array::new(columns, values).map_or(
            Operand::Value(Value::Error(ErrorValue::Value)),
            Operand::Array,
        ))
    }

    /// What the cell at `at` of the sheet at index `sheet`, whose element is `held` when known,
    /// gives a formula that reads it.
    fn look(&mut self, sheet: usize, at: CellReference, held: Option<&Cell>) -> Look {
        let Some(place) = key_of(self.book, self.root, self.state, sheet, at) else {
            return Look::Known(held.map_or(Value::Blank, |found| stored(self.book, found)));
        };
        match self.state.slots.get(&place.key) {
            Some(Slot::Value(found)) => Look::Known(found.clone()),
            Some(Slot::Array(array)) => Look::Known(element(array, place.row, place.column)),
            Some(Slot::Left(why)) => {
                if *why == Why::Cycle && !self.book.iterate() {
                    self.read_cycle = Some(Why::Cycle);
                }
                Look::Known(stored_at(self.book, sheet, at))
            }
            Some(Slot::Visiting(_)) | None => Look::Missing(place.key),
        }
    }

    /// Record the formulas `missing` the walk waits for: a walk that finds what it reads goes on
    /// with them unknown, and any other stops.
    fn missed(&mut self, missing: Vec<Key>) -> Result<(), Why> {
        if missing.is_empty() {
            return Ok(());
        }
        self.wait.extend(missing);
        if self.discover {
            Ok(())
        } else {
            self.stopped = true;
            Err(waiting())
        }
    }

    /// The defined name `text` worked out where it is used.
    fn name(&mut self, text: &str) -> Result<Operand, Why> {
        if matches!(prefixed(text, self.book), Ok((Sheets::External, _))) {
            return Err(Why::ExternalWorkbook);
        }
        let book = self.book;
        let Some(defined) = book.name(text, self.here.0) else {
            return Ok(table_data(text, book).map_or(
                Operand::Value(Value::Error(ErrorValue::Name)),
                Operand::References,
            ));
        };
        let tree = match &defined.definition {
            Definition::Formula(tree) => tree,
            Definition::Code(_) | Definition::Unreadable(_) => return Err(Why::UnreadFormula),
        };
        let key = ((defined.sheet, defined.name.clone()), self.whole);
        match self.names.iter().find(|(open, _done)| *open == key) {
            Some((_open, Some(done))) => return Ok(done.clone()),
            Some((_open, None)) => return Err(Why::Cycle),
            None => {}
        }
        let index = self.names.len();
        self.names.push((key, None));
        let moved = wrapped(
            tree,
            i64::from(self.here.1.column) - 1,
            i64::from(self.here.1.row) - 1,
        );
        let result = self.tree(&moved);
        match result.as_ref().ok().filter(|_done| !self.stopped) {
            Some(done) => {
                if let Some(entry) = self.names.get_mut(index) {
                    entry.1 = Some(done.clone());
                }
            }
            None => {
                self.names.remove(index);
            }
        }
        result
    }

    /// The node `tree` worked out.
    fn node(&mut self, tree: &Expression) -> Result<Operand, Why> {
        Ok(match tree {
            Expression::Array(rows) => {
                let columns = rows.first().map_or(0, Vec::len);
                let mut values = Vec::new();
                for item in rows.iter().flatten() {
                    values.push(match self.tree(item)? {
                        Operand::Value(found) => found,
                        Operand::Array(_) | Operand::References(_) => {
                            Value::Error(ErrorValue::Value)
                        }
                    });
                }
                Array::new(columns, values).map_or(
                    Operand::Value(Value::Error(ErrorValue::Value)),
                    Operand::Array,
                )
            }
            Expression::Call { arguments, name } => return self.call(name, arguments),
            Expression::Error(error) => Operand::Value(Value::Error(*error)),
            Expression::Infix {
                left,
                operator,
                right,
            } => return self.infix(left, *operator, right),
            Expression::Logical(logical) => Operand::Value(Value::Boolean(*logical)),
            Expression::Name(text) => return self.name(text),
            Expression::Number(number) => Operand::Value(Value::Number(*number)),
            Expression::Postfix { operand, operator } => {
                let found = self.tree(operand)?;
                let read = self.values(found)?;
                value::postfix_operand_with(*operator, &read, Some(&self.reading))
            }
            Expression::Prefix { operand, operator } => {
                let found = self.tree(operand)?;
                let read = self.values(found)?;
                value::prefix_operand_with(*operator, &read, Some(&self.reading))
            }
            Expression::Reference(text) => match resolve(text, self.book) {
                Ok(reference) if reference.sheets == Sheets::External => {
                    return Err(Why::ExternalWorkbook);
                }
                Ok(reference) => Operand::References(References::from(reference)),
                Err(error) => Operand::Value(Value::Error(error)),
            },
            Expression::StructuredReference { items, table } => {
                if external_table(table.as_deref()) {
                    return Err(Why::ExternalWorkbook);
                }
                structured(items, table.as_deref(), self.book, Some(self.here)).map_or(
                    Operand::Value(Value::Error(ErrorValue::Reference)),
                    |reference| Operand::References(References::from(reference)),
                )
            }
            Expression::Text(text) => Operand::Value(Value::Text(text.clone())),
        })
    }

    /// The one cell of `references` a formula outside an array formula reads, by
    /// [`value::single`], and its value.
    fn one(&mut self, references: &References) -> Result<Value, Why> {
        let at = match value::single(references, self.here.1) {
            Ok(at) => at,
            Err(error) => return Ok(Value::Error(error)),
        };
        let sheets = references
            .areas
            .iter()
            .find(|reference| covers(reference.area, at))
            .map_or(Sheets::Own, |reference| reference.sheets);
        self.sheet_of(sheets)?
            .map_or(Ok(Value::Error(ErrorValue::Value)), |sheet| {
                self.read(sheet, at)
            })
    }

    /// The value of the cell `at` of the sheet at index `sheet`.
    fn read(&mut self, sheet: usize, at: CellReference) -> Result<Value, Why> {
        if self.stopped {
            return Err(waiting());
        }
        let book = self.book;
        match self.look(sheet, at, book.cell(sheet, at)) {
            Look::Known(found) => Ok(found),
            Look::Missing(key) => {
                self.missed(vec![key])?;
                Ok(unknown())
            }
        }
    }

    /// `function` run on `given`; the walk's reason to stop when it waits for a cell.
    fn run(&mut self, function: &Function, given: &[Argument<'_>]) -> Result<Operand, Why> {
        let run = function.run;
        let result = run(given, &mut Context::new(self));
        if self.stopped { Err(waiting()) } else { result }
    }

    /// The value of a [`lifted`](Self::lifted) call's run at `place`, a row and a column of its
    /// shape: each argument of `several`, by its place in the call kept at index `call` of
    /// [`Walk::calls`], read at its element there; `#N/A` where one lacks it.
    fn run_at(
        &mut self,
        function: &Function,
        given: &[Argument<'_>],
        call: usize,
        several: &[(usize, KeptArgument)],
        place: (usize, usize),
    ) -> Result<Value, Why> {
        for (argument_place, whole) in several {
            let Some(operand) = element_of(whole, place.0, place.1) else {
                return Ok(Value::Error(ErrorValue::NotAvailable));
            };
            if let Some(slot) = self
                .calls
                .get_mut(call)
                .and_then(|kept| kept.get_mut(*argument_place))
            {
                *slot = Some(KeptArgument {
                    each: None,
                    operand,
                });
            }
        }
        let result = self.run(function, given)?;
        self.single(&result)
    }

    /// The sheet `sheets` names for a formula here; `None` for a span of sheets.
    const fn sheet_of(&self, sheets: Sheets) -> Result<Option<usize>, Why> {
        match sheets {
            Sheets::External => Err(Why::ExternalWorkbook),
            Sheets::One(sheet) => Ok(Some(sheet)),
            Sheets::Own => Ok(Some(self.here.0)),
            Sheets::Span(..) => Ok(None),
        }
    }

    /// The one value of `operand` a cell takes: a value, an array's first value, or the first
    /// cell of the first area of references.
    fn single(&mut self, operand: &Operand) -> Result<Value, Why> {
        match operand {
            Operand::Array(_) => Ok(value::first(operand)),
            Operand::References(references) => self.first_cell(references),
            Operand::Value(found) => Ok(found.clone()),
        }
    }

    /// An argument of a call in an array formula read as a single-value one, worked out to
    /// `operand`, as the call keeps it: an array of several values, or a reference whose cells
    /// [`Walk::array_of`] reads as several values, is given to the call one element at a time; a
    /// reference it reads as one value stays the reference, and one it cannot read is the error
    /// it gives.
    fn spread(&mut self, operand: Operand) -> Result<KeptArgument, Why> {
        let each = match &operand {
            Operand::Array(array) => several(array),
            Operand::References(references) => match self.array_of(references)? {
                Operand::Array(array) => several(&array),
                read @ (Operand::References(_) | Operand::Value(_)) => {
                    return Ok(KeptArgument {
                        each: None,
                        operand: read,
                    });
                }
            },
            Operand::Value(_) => None,
        };
        Ok(KeptArgument { each, operand })
    }

    /// `tree` worked out, one level deeper.
    fn tree(&mut self, tree: &Expression) -> Result<Operand, Why> {
        if self.stopped {
            return Err(waiting());
        }
        if self.depth >= MAX_DEPTH {
            return Err(Why::UnreadFormula);
        }
        self.depth += 1;
        let result = self.node(tree);
        self.depth -= 1;
        result
    }

    /// `operand` with its references read: in an array formula and in an argument that allows a
    /// range as the array of their cells, elsewhere as the one cell [`value::single`] picks.
    fn values(&mut self, operand: Operand) -> Result<Operand, Why> {
        let Operand::References(references) = operand else {
            return Ok(operand);
        };
        if self.range.is_some() || self.whole {
            self.array_of(&references)
        } else {
            self.one(&references).map(Operand::Value)
        }
    }

    /// The formula's tree worked out to its result: one value, or an array formula's array.
    ///
    /// Section 18.17.2.6 says "Each expression has a type. `SpreadsheetML` formulas support the
    /// following types: array, error, logical, number, and text.", so a result has no blank:
    /// an empty cell's value as a result, and each such element of an array, is the number 0.
    /// Inside the formula a reference to an empty cell stays a blank.
    fn work(&mut self, tree: &Expression) -> Result<Done, Why> {
        let worked = self.tree(tree)?;
        let read = self.values(worked)?;
        Ok(match read {
            Operand::Array(array) if self.range.is_some() => Done::Array(array.mapped(unblanked)),
            Operand::Value(found) => Done::Value(unblanked(&found)),
            Operand::Array(_) | Operand::References(_) => {
                Done::Value(unblanked(&value::first(&read)))
            }
        })
    }

    /// `tree` worked out as an argument, a reference kept, in an argument that allows a range
    /// when `range`.
    fn worked(&mut self, tree: &Expression, range: bool) -> Result<Operand, Why> {
        let outer = mem::replace(&mut self.whole, range);
        let result = self.tree(tree);
        self.whole = outer;
        result
    }
}

impl Work for Walk<'_> {
    fn array(&mut self, references: &References) -> Result<Operand, Why> {
        self.array_of(references)
    }

    fn array_formula(&self) -> bool {
        self.range.is_some()
    }

    fn book(&self) -> &Book<'_> {
        self.book
    }

    fn cell(&mut self, sheet: usize, at: CellReference) -> Result<Value, Why> {
        self.read(sheet, at)
    }

    fn each(
        &mut self,
        operand: &Operand,
        visit: &mut dyn FnMut(&Value, Source),
    ) -> Result<(), Why> {
        for (found, source) in self.all(operand)? {
            visit(&found, source);
        }
        Ok(())
    }

    fn here(&self) -> (usize, CellReference) {
        self.here
    }

    fn moment(&self) -> Result<f64, Why> {
        self.given.now.ok_or(Why::NoMoment)
    }

    fn operand(&mut self, argument: &Argument<'_>) -> Result<Operand, Why> {
        let Some(tree) = argument.tree() else {
            return Ok(Operand::Value(Value::Blank));
        };
        let Some((call, place)) = argument.kept() else {
            return self.worked(tree, argument.range());
        };
        if let Some(Some(found)) = self.calls.get(call).and_then(|kept| kept.get(place)) {
            return Ok(found.operand.clone());
        }
        let worked = self.worked(tree, argument.range())?;
        let found = if argument.range() || argument.passed() {
            KeptArgument {
                each: None,
                operand: worked,
            }
        } else {
            self.spread(worked)?
        };
        let operand = found.operand.clone();
        if let Some(slot) = self
            .calls
            .get_mut(call)
            .and_then(|kept| kept.get_mut(place))
        {
            *slot = Some(found);
        }
        Ok(operand)
    }

    fn reading(&self) -> &Reading<'_> {
        &self.reading
    }

    fn value(&mut self, argument: &Argument<'_>) -> Result<Value, Why> {
        Ok(match self.operand(argument)? {
            Operand::Value(found) => found,
            Operand::Array(array) => value::first(&Operand::Array(array)),
            Operand::References(references) => {
                if self.range.is_some() || argument.range() {
                    self.first_cell(&references)?
                } else {
                    self.one(&references)?
                }
            }
        })
    }
}

/// The value of `formula` as the cell `at` of the sheet at index `sheet` holds it, or why it was
/// not worked out.
///
/// The formula is read by [`parse`] and worked out in a new [`Calculation`] over `book`, in place
/// of the cell's own formula: a formula that reads `at` reaches itself. Every cell it reads is
/// worked out on demand as [`Calculation::value`] says.
///
/// # Errors
///
/// [`Why::UnreadFormula`] for a text the reader refuses, and the [`Why`] of a formula that is not
/// worked out.
pub fn evaluate(
    formula: &str,
    sheet: usize,
    at: CellReference,
    book: &Book<'_>,
    given: &Given,
) -> Result<Value, Why> {
    evaluate_with(FUNCTIONS, formula, sheet, at, book, given)
}

/// Whether a conditional format rule's formula holds for `cell` of the sheet at index `sheet`.
///
/// `first` is the top-left cell of the rule's range, for which the file writes the formula. The
/// answer is `None` when the formula is not worked out.
///
/// This is [`Calculation::holds`] over a calculation of its own, an error turned into `None`.
#[must_use = "this only returns the value"]
pub fn holds(
    formula: &str,
    sheet: usize,
    first: CellReference,
    cell: CellReference,
    book: &Book<'_>,
    given: &Given,
) -> Option<bool> {
    Calculation::new(book, given)
        .holds(formula, sheet, first, cell)
        .ok()
}

/// [`evaluate`] with the functions of `table`, sorted by name.
fn evaluate_with(
    table: &[Function],
    formula: &str,
    sheet: usize,
    at: CellReference,
    book: &Book<'_>,
    given: &Given,
) -> Result<Value, Why> {
    let tree = parse(formula).map_err(|_error| Why::UnreadFormula)?;
    Calculation::with_table(book, given, table).formula(tree, sheet, at)
}

/// The value the cell at `row` and `column` from an array formula's range's first cell takes
/// from its result `array` (section 18.17.2.7).
///
/// The section: "If the cell group and values have the same shape (i.e., the same number of rows
/// and columns), each cell takes on the value corresponding to its relative position. If the
/// cell group has fewer columns than the values, the left-most columns of the values are stored
/// in the cells. If the cell group has fewer rows than the values, the top-most rows of the
/// values are stored in the cells." When the group has more columns than the values, "For a cell
/// group 1xN array or a two-dimensional array, the excess right-most cells take on an
/// unspecified value. For a cell group Nx1 array, the excess columns are clones of the first
/// column"; and for more rows, "For a cell group Nx1 array or a two-dimensional array, the excess
/// bottom-most cells take on an unspecified value. For a cell group 1xN array, the excess rows are
/// clones of the first row." Its Case 4 reads the shape as the values': a one-row result over two
/// rows fills the second row with a copy of the first. So a result of one row fills every row, a
/// result of one column fills every column, and a result of one value fills the range ("When an
/// array formula results in a single value, all of the cells spanned by the array formula take on
/// that value"). The section leaves the excess cells' value unspecified; officekit's is `#N/A`,
/// the value Excel stores there.
fn element(array: &Array, row: u32, column: u32) -> Value {
    let wanted_row = if array.rows() == 1 {
        0
    } else {
        usize::try_from(row).unwrap_or(usize::MAX)
    };
    let wanted_column = if array.columns() == 1 {
        0
    } else {
        usize::try_from(column).unwrap_or(usize::MAX)
    };
    array
        .get(wanted_row, wanted_column)
        .cloned()
        .unwrap_or(Value::Error(ErrorValue::NotAvailable))
}

/// What `whole`, an argument of several values, gives a lifted call's run at `row` and `column`
/// of its shape: its element there, one row repeated down the rows and one column across the
/// columns, a reference's as the reference to that one cell; `None` for a place it lacks.
fn element_of(whole: &KeptArgument, row: usize, column: usize) -> Option<Operand> {
    let (rows, columns) = whole.each?;
    let wanted_row = if rows == 1 { 0 } else { row };
    let wanted_column = if columns == 1 { 0 } else { column };
    if wanted_row >= rows || wanted_column >= columns {
        return None;
    }
    match &whole.operand {
        Operand::Array(array) => array
            .get(wanted_row, wanted_column)
            .cloned()
            .map(Operand::Value),
        Operand::References(references) => {
            let reference = references.areas.first()?;
            let at_column = reference
                .area
                .first_column
                .checked_add(u32::try_from(wanted_column).ok()?)?;
            let at_row = reference
                .area
                .first_row
                .checked_add(u32::try_from(wanted_row).ok()?)?;
            Some(Operand::References(References::from(Reference::new(
                Area::new(at_column, at_row, at_column, at_row),
                reference.absolute,
                reference.sheets,
            ))))
        }
        Operand::Value(_) => None,
    }
}

/// The rows and the columns of `array` when it holds several values.
fn several(array: &Array) -> Option<(usize, usize)> {
    (array.values().len() > 1).then_some((array.rows(), array.columns()))
}

/// Whether a structured reference's table, `[1]!Table1`, is in another workbook.
fn external_table(table: Option<&str>) -> bool {
    table.is_some_and(|name| name.contains('['))
}

/// The tree of `key`'s formula, the sheet and cell it is worked out at, and an array formula's
/// range.
fn formula_of<'work>(
    book: &'work Book<'work>,
    root: Option<&'work Root>,
    key: Key,
) -> Option<(&'work Expression, (usize, CellReference), Option<Area>)> {
    match key {
        Key::Array { formula, sheet } => {
            let array = book.arrays(sheet).get(formula)?;
            let first = CellReference::new(array.area.first_column, array.area.first_row);
            Some((&array.expression, (sheet, first), Some(array.area)))
        }
        Key::Cell { column, row, sheet } => {
            let at = CellReference::new(column, row);
            let (Held::Own(tree) | Held::Shared(tree)) = book.formula(sheet, at)? else {
                return None;
            };
            Some((tree, (sheet, at), None))
        }
        Key::Given => root.map(|given| (&given.tree, (given.sheet, given.at), None)),
    }
}

/// Whether `key` is a dynamic array formula whose result `array` has more rows or more columns
/// than its range.
fn overflows(book: &Book<'_>, key: Key, array: &Array) -> bool {
    let Key::Array { formula, sheet } = key else {
        return false;
    };
    book.arrays(sheet).get(formula).is_some_and(|held| {
        let rows = held.area.last_row.saturating_sub(held.area.first_row);
        let columns = held.area.last_column.saturating_sub(held.area.first_column);
        held.dynamic
            && (array.rows() > usize::try_from(rows).map_or(usize::MAX, |most| most + 1)
                || array.columns() > usize::try_from(columns).map_or(usize::MAX, |most| most + 1))
    })
}

/// Whether `area` holds `at`.
const fn covers(area: Area, at: CellReference) -> bool {
    area.first_column <= at.column
        && at.column <= area.last_column
        && area.first_row <= at.row
        && at.row <= area.last_row
}

/// The formula whose result the cell at `at` of the sheet at index `sheet` takes; `None` for a
/// cell that holds none. A data table's cell, an unread formula's, and every formula's of a
/// workbook that calculates with the values shown, is left here, once.
fn key_of(
    book: &Book<'_>,
    root: Option<&Root>,
    state: &mut State,
    sheet: usize,
    at: CellReference,
) -> Option<Place> {
    if root.is_some_and(|given| given.replaces && given.sheet == sheet && given.at == at) {
        return Some(Place {
            column: 0,
            key: Key::Given,
            row: 0,
        });
    }
    let held = book.formula(sheet, at)?;
    let cell = Key::Cell {
        column: at.column,
        row: at.row,
        sheet,
    };
    let (place, held_reason) = match held {
        Held::Array {
            column,
            formula,
            row,
        } => (
            Place {
                column: *column,
                key: Key::Array {
                    formula: *formula,
                    sheet,
                },
                row: *row,
            },
            None,
        ),
        Held::DataTable => (whole(cell), Some(Why::DataTable)),
        Held::Own(_) | Held::Shared(_) => (whole(cell), None),
        Held::Unread(_) => (whole(cell), Some(Why::UnreadFormula)),
    };
    let reason = if book.full_precision() {
        held_reason
    } else {
        Some(Why::PrecisionAsShown)
    };
    if let Some(why) = reason
        && !state.slots.contains_key(&place.key)
    {
        let first = place_of(book, root, place.key);
        state.resolve(place.key, Slot::Left(why), first);
    }
    Some(place)
}

/// The sheet and the cell a left formula of `key` is recorded at.
fn place_of(book: &Book<'_>, root: Option<&Root>, key: Key) -> (usize, CellReference) {
    match key {
        Key::Array { formula, sheet } => (
            sheet,
            book.arrays(sheet)
                .get(formula)
                .map_or(CellReference::new(1, 1), |array| {
                    CellReference::new(array.area.first_column, array.area.first_row)
                }),
        ),
        Key::Cell { column, row, sheet } => (sheet, CellReference::new(column, row)),
        Key::Given => root.map_or((0, CellReference::new(1, 1)), |given| {
            (given.sheet, given.at)
        }),
    }
}

/// The value `cell` stores, read as [`Calculation::value`] says.
fn stored(book: &Book<'_>, cell: &Cell) -> Value {
    match content(cell, book.strings()) {
        CellContent::Blank => Value::Blank,
        CellContent::Boolean(logical) => Value::Boolean(logical),
        CellContent::Date(text) => {
            let system = book.date_system();
            let date1904 = system == DateSystem::V1904;
            let written = trimmed(text);
            cell_date(written, date1904)
                .and_then(|date| serial_date_time(&date, date1904))
                .map_or(Value::Blank, |serial| {
                    let before_range =
                        system == DateSystem::V1900Transitional && !in_transitional_1900(serial);
                    if before_range {
                        Value::Error(ErrorValue::Number)
                    } else {
                        Value::Number(serial)
                    }
                })
        }
        CellContent::Error(text) => {
            ErrorValue::parse(trimmed(text)).map_or(Value::Blank, Value::Error)
        }
        CellContent::Number(text) => text
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
            .map_or(Value::Blank, Value::Number),
        CellContent::Text(runs) => Value::Text(runs.iter().map(|run| &*run.text).collect()),
    }
}

/// `found`, with a blank as the number 0 (section 18.17.2.6 gives a formula's value no blank).
fn unblanked(found: &Value) -> Value {
    match found {
        Value::Blank => Value::Number(0.0_f64),
        Value::Boolean(_) | Value::Error(_) | Value::Number(_) | Value::Text(_) => found.clone(),
    }
}

/// The value the cell at `at` of the sheet at index `sheet` stores; a blank for no cell.
fn stored_at(book: &Book<'_>, sheet: usize, at: CellReference) -> Value {
    book.cell(sheet, at)
        .map_or(Value::Blank, |cell| stored(book, cell))
}

/// `text` with the XML white space at its ends taken off.
fn trimmed(text: &str) -> &str {
    text.trim_matches([' ', '\t', '\r', '\n'])
}

/// What a cell not worked out yet reads as while a walk only finds what a formula reads:
/// `#GETTING_DATA`, "Intended to indicate when a cell reference cannot be evaluated because the
/// value for the cell has not been retrieved or calculated" (section 18.17.3).
const fn unknown() -> Value {
    Value::Error(ErrorValue::GettingData)
}

/// What a read gives a function while the walk waits for a cell: the walk is thrown away and
/// walked again, so the reason is never a result. The calculation tells it from a cycle by the
/// walk's having stopped.
const fn waiting() -> Why {
    Why::Cycle
}

/// The place of a cell's own formula.
const fn whole(key: Key) -> Place {
    Place {
        column: 0,
        key,
        row: 0,
    }
}
