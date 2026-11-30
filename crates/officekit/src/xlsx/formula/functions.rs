//! The functions of the formula language (ECMA-376 Part 1, section 18.17.7): the table each one
//! is a line of, and the context a function works its arguments out through.
//!
//! A function is one line of [`FUNCTIONS`] and one Rust function, and nothing else knows its
//! name: the reader of formulas and the evaluator look a name up in the table.

#[cfg(test)]
mod tests;

use core::cmp::Ordering;
use core::fmt;
use core::ops::RangeInclusive;

use super::book::{Book, References};
use super::evaluate::Why;
use super::parse::Expression;
use super::value::{self, ErrorValue, Operand, Value};
use super::{dates, logic, lookups, sums, text};
use crate::xlsx::reference::CellReference;

/// Every function officekit works out, sorted by name. A formula that names a function not
/// here is reported as `UnknownFunction`.
pub static FUNCTIONS: &[Function] = &[
    Function {
        arguments: 1..=255,
        name: "AND",
        run: logic::and,
        volatile: false,
    },
    Function {
        arguments: 1..=255,
        name: "AVERAGE",
        run: sums::average,
        volatile: false,
    },
    Function {
        arguments: 1..=255,
        name: "CONCATENATE",
        run: text::concatenate,
        volatile: false,
    },
    Function {
        arguments: 1..=255,
        name: "COUNT",
        run: sums::count_numbers,
        volatile: false,
    },
    Function {
        arguments: 1..=255,
        name: "COUNTA",
        run: sums::counta,
        volatile: false,
    },
    Function {
        arguments: 2..=2,
        name: "COUNTIF",
        run: sums::countif,
        volatile: false,
    },
    Function {
        arguments: 2..=254,
        name: "COUNTIFS",
        run: sums::countifs,
        volatile: false,
    },
    Function {
        arguments: 3..=3,
        name: "DATE",
        run: dates::date,
        volatile: false,
    },
    Function {
        arguments: 3..=3,
        name: "DAVERAGE",
        run: sums::daverage,
        volatile: false,
    },
    Function {
        arguments: 1..=1,
        name: "DAY",
        run: dates::day,
        volatile: false,
    },
    Function {
        arguments: 3..=4,
        name: "HLOOKUP",
        run: lookups::hlookup,
        volatile: false,
    },
    Function {
        arguments: 1..=2,
        name: "HYPERLINK",
        run: lookups::hyperlink,
        volatile: false,
    },
    Function {
        arguments: 2..=3,
        name: "IF",
        run: logic::conditional,
        volatile: false,
    },
    Function {
        arguments: 2..=2,
        name: "IFERROR",
        run: logic::iferror,
        volatile: false,
    },
    Function {
        arguments: 1..=4,
        name: "INDEX",
        run: lookups::index,
        volatile: false,
    },
    Function {
        arguments: 1..=2,
        name: "INDIRECT",
        run: lookups::indirect,
        volatile: false,
    },
    Function {
        arguments: 1..=1,
        name: "ISBLANK",
        run: logic::is_blank,
        volatile: false,
    },
    Function {
        arguments: 1..=1,
        name: "ISNUMBER",
        run: logic::is_number,
        volatile: false,
    },
    Function {
        arguments: 1..=2,
        name: "LEFT",
        run: text::left,
        volatile: false,
    },
    Function {
        arguments: 1..=1,
        name: "LEN",
        run: text::len,
        volatile: false,
    },
    Function {
        arguments: 2..=3,
        name: "LOOKUP",
        run: lookups::lookup,
        volatile: false,
    },
    Function {
        arguments: 2..=3,
        name: "MATCH",
        run: lookups::r#match,
        volatile: false,
    },
    Function {
        arguments: 1..=255,
        name: "MAX",
        run: sums::max,
        volatile: false,
    },
    Function {
        arguments: 1..=255,
        name: "MIN",
        run: sums::min,
        volatile: false,
    },
    Function {
        arguments: 2..=2,
        name: "MOD",
        run: sums::modulo,
        volatile: false,
    },
    Function {
        arguments: 1..=1,
        name: "MONTH",
        run: dates::month,
        volatile: false,
    },
    Function {
        arguments: 1..=1,
        name: "NOT",
        run: logic::not,
        volatile: false,
    },
    Function {
        arguments: 0..=0,
        name: "NOW",
        run: dates::now,
        volatile: true,
    },
    Function {
        arguments: 3..=5,
        name: "OFFSET",
        run: lookups::offset,
        volatile: false,
    },
    Function {
        arguments: 1..=255,
        name: "OR",
        run: logic::or,
        volatile: false,
    },
    Function {
        arguments: 1..=2,
        name: "RIGHT",
        run: text::right,
        volatile: false,
    },
    Function {
        arguments: 2..=2,
        name: "ROUND",
        run: sums::round,
        volatile: false,
    },
    Function {
        arguments: 0..=1,
        name: "ROW",
        run: lookups::row,
        volatile: false,
    },
    Function {
        arguments: 2..=255,
        name: "SUBTOTAL",
        run: sums::subtotal,
        volatile: false,
    },
    Function {
        arguments: 1..=255,
        name: "SUM",
        run: sums::sum,
        volatile: false,
    },
    Function {
        arguments: 2..=3,
        name: "SUMIF",
        run: sums::sumif,
        volatile: false,
    },
    Function {
        arguments: 3..=255,
        name: "SUMIFS",
        run: sums::sumifs,
        volatile: false,
    },
    Function {
        arguments: 0..=0,
        name: "TODAY",
        run: dates::today,
        volatile: true,
    },
    Function {
        arguments: 3..=4,
        name: "VLOOKUP",
        run: lookups::vlookup,
        volatile: false,
    },
    Function {
        arguments: 1..=1,
        name: "YEAR",
        run: dates::year,
        volatile: false,
    },
];

/// An argument of a call, not yet worked out: its tree, or nothing for an argument left empty,
/// as the second of `F(1,,3)`.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Argument<'tree> {
    tree: Option<&'tree Expression>,
}

/// What a function works its arguments out through: the formula's place, the workbook, the
/// cells' values and the caller's moment.
///
/// When a cell it reads is not known yet, a method gives an error and the evaluator works the
/// formula out again once the cell is known: a function passes every [`Why`] on with `?`.
#[non_exhaustive]
pub struct Context<'work> {
    work: &'work mut dyn Work,
}

/// One function of the formula language.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Function {
    /// The least and the most arguments a call may give it; a call outside them is not worked
    /// out.
    pub arguments: RangeInclusive<usize>,
    /// The name, in capitals, as section 18.17.7 writes it.
    pub name: &'static str,
    /// What works a call out.
    pub run: fn(&[Argument<'_>], &mut Context<'_>) -> Result<Operand, Why>,
    /// Whether the function gives a new value each time it is worked out, as `NOW` does.
    pub volatile: bool,
}

/// Where a value [`Context::each`] gives comes from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Source {
    /// A cell of a reference.
    Cell,
    /// The formula: a value or an array written in it or worked out by it.
    Formula,
}

/// What the evaluator does for a [`Context`].
pub(super) trait Work {
    /// The cells of `references` as an array, as an array formula's operator reads them.
    fn array(&mut self, references: &References) -> Result<Operand, Why>;
    /// Whether the formula is an array formula.
    fn array_formula(&self) -> bool;
    /// The workbook.
    fn book(&self) -> &Book<'_>;
    /// The value of the cell `at` of the sheet at index `sheet`.
    fn cell(&mut self, sheet: usize, at: CellReference) -> Result<Value, Why>;
    /// Every value of `operand`, in order.
    fn each(&mut self, operand: &Operand, visit: &mut dyn FnMut(&Value, Source))
    -> Result<(), Why>;
    /// The sheet and the cell of the formula.
    fn here(&self) -> (usize, CellReference);
    /// The caller's moment.
    fn moment(&self) -> Result<f64, Why>;
    /// `tree` worked out, a reference kept; a blank for none.
    fn operand(&mut self, tree: Option<&Expression>) -> Result<Operand, Why>;
    /// `tree` worked out to one value; a blank for none.
    fn value(&mut self, tree: Option<&Expression>) -> Result<Value, Why>;
}

impl<'tree> Argument<'tree> {
    /// Whether the argument was left empty.
    #[must_use = "this only returns the value"]
    pub const fn is_empty(&self) -> bool {
        self.tree.is_none()
    }

    /// The argument whose tree is `tree`, `None` for one left empty.
    pub(super) const fn new(tree: Option<&'tree Expression>) -> Self {
        Self { tree }
    }

    /// The argument's tree; `None` for one left empty.
    #[must_use = "this only returns the value"]
    pub const fn tree(&self) -> Option<&'tree Expression> {
        self.tree
    }
}

impl<'work> Context<'work> {
    /// The cells of `references` as an array, as an operator in an array formula reads them: one
    /// area of one sheet, cut past the sheet's used area and the array formula's own range;
    /// several areas or a span of sheets give `#VALUE!` (section 18.17.2.7).
    ///
    /// # Errors
    ///
    /// A [`Why`] to pass on.
    pub fn array(&mut self, references: &References) -> Result<Operand, Why> {
        self.work.array(references)
    }

    /// Whether the formula is an array formula (section 18.17.2.7), whose functions are given
    /// arrays whole: a function of one value works an array out value by value there.
    #[must_use = "this only returns the value"]
    pub fn array_formula(&self) -> bool {
        self.work.array_formula()
    }

    /// The workbook.
    #[must_use = "this only returns the value"]
    pub fn book(&self) -> &Book<'_> {
        self.work.book()
    }

    /// The value of the cell `at` of the sheet at index `sheet`: its formula worked out, or its
    /// stored value when it holds none or one that is not worked out.
    ///
    /// # Errors
    ///
    /// A [`Why`] to pass on.
    pub fn cell(&mut self, sheet: usize, at: CellReference) -> Result<Value, Why> {
        self.work.cell(sheet, at)
    }

    /// Every value of `operand` in row then column order, each with where it comes from: each
    /// cell a reference's areas hold, area by area and sheet by sheet; each value of an array;
    /// or the one value. A cell the sheet does not hold is blank and is not visited, so that a
    /// whole column costs the cells there are.
    ///
    /// # Errors
    ///
    /// A [`Why`] to pass on.
    pub fn each<F>(&mut self, operand: &Operand, mut visit: F) -> Result<(), Why>
    where
        F: FnMut(&Value, Source),
    {
        self.work.each(operand, &mut visit)
    }

    /// The sheet and the cell of the formula being worked out.
    #[must_use = "this only returns the value"]
    pub fn here(&self) -> (usize, CellReference) {
        self.work.here()
    }

    /// `argument` worked out to one value, then read as a logical value by
    /// [`value::logical`].
    ///
    /// # Errors
    ///
    /// A [`Why`] to pass on; the inner `Err` is the error value the conversion gives.
    pub fn logical(&mut self, argument: &Argument<'_>) -> Result<Result<bool, ErrorValue>, Why> {
        Ok(value::logical(&self.value(argument)?))
    }

    /// The moment `NOW` and `TODAY` answer with: the serial date-time the caller gave. officekit
    /// reads no clock.
    ///
    /// # Errors
    ///
    /// [`Why::NoMoment`] when the caller gave none.
    pub fn moment(&self) -> Result<f64, Why> {
        self.work.moment()
    }

    /// The context that works through `work`.
    pub(super) const fn new(work: &'work mut dyn Work) -> Self {
        Self { work }
    }

    /// `argument` worked out to one value, then read as a number by [`value::number`].
    ///
    /// # Errors
    ///
    /// A [`Why`] to pass on; the inner `Err` is the error value the conversion gives.
    pub fn number(&mut self, argument: &Argument<'_>) -> Result<Result<f64, ErrorValue>, Why> {
        Ok(value::number(&self.value(argument)?))
    }

    /// `argument` worked out, a reference kept as a reference so that a function can read its
    /// cells or give it back; a blank for an argument left empty.
    ///
    /// # Errors
    ///
    /// A [`Why`] to pass on.
    pub fn operand(&mut self, argument: &Argument<'_>) -> Result<Operand, Why> {
        self.work.operand(argument.tree)
    }

    /// `argument` worked out, then read as text by [`value::text`].
    ///
    /// # Errors
    ///
    /// A [`Why`] to pass on; the inner `Err` is the error value the conversion gives.
    pub fn text(&mut self, argument: &Argument<'_>) -> Result<Result<String, ErrorValue>, Why> {
        Ok(value::text(&self.value(argument)?))
    }

    /// `argument` worked out to one value; a blank for an argument left empty.
    ///
    /// Section 18.17.2.4: "When a function expects a single-valued argument but a multi-valued
    /// expression is passed, an attempt can be made to convert that set of values to a single
    /// value. For an array value or constant, the value of the expression is the value of the
    /// first element within that array value or constant. For a cell range, the first element
    /// can be used, or implicit intersection can be performed—the exact behavior is
    /// unspecified." An array gives its first value. officekit's choice for references, the one
    /// that gives the values Excel stores: outside an array formula, the cell [`value::single`]
    /// picks in the formula's row or column; in an array formula, the first cell of the first
    /// area. References on a span of sheets give `#VALUE!`.
    ///
    /// # Errors
    ///
    /// A [`Why`] to pass on.
    pub fn value(&mut self, argument: &Argument<'_>) -> Result<Value, Why> {
        self.work.value(argument.tree)
    }
}

impl fmt::Debug for Context<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (sheet, at) = self.work.here();
        f.debug_struct("Context")
            .field("array_formula", &self.work.array_formula())
            .field("at", &at)
            .field("sheet", &sheet)
            .finish_non_exhaustive()
    }
}

/// The function of [`FUNCTIONS`] named `name`, compared without regard to case, as [`find`]
/// looks it up.
#[must_use = "this only returns the value"]
pub fn function(name: &str) -> Option<&'static Function> {
    find(FUNCTIONS, name)
}

/// The order of two functions' names without regard to case, the order of [`FUNCTIONS`].
pub(super) fn by_name(one: &str, other: &str) -> Ordering {
    one.bytes()
        .map(|byte| byte.to_ascii_uppercase())
        .cmp(other.bytes().map(|byte| byte.to_ascii_uppercase()))
}

/// The function of `table`, which is sorted by name, named `name` by a binary search without
/// regard to case.
///
/// Section 18.17.2.4: "predefined-function-names and user-defined-function-names are not
/// case-sensitive", and section 18.17.7: "All predefined functions can be used with their simple
/// name, with the prefix ECMA. or with the prefix ISO.". A name the table does not hold is looked
/// up again without its prefix `ISO.` or `ECMA.`, so that a function whose own name starts with
/// one, as `ISO.CEILING` does, is found by its own name first.
pub(super) fn find<'table>(table: &'table [Function], name: &str) -> Option<&'table Function> {
    let search = |wanted: &str| {
        let index = table
            .binary_search_by(|line| by_name(line.name, wanted))
            .ok()?;
        table.get(index)
    };
    search(name).or_else(|| {
        ["ISO.", "ECMA."].into_iter().find_map(|prefix| {
            let head = name.get(..prefix.len())?;
            head.eq_ignore_ascii_case(prefix)
                .then(|| search(&name[prefix.len()..]))
                .flatten()
        })
    })
}
