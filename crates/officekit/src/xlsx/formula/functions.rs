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
use super::value::{self, ErrorValue, Operand, Reading, Value};
use super::{dates, logic, lookups, sums, text};
use crate::xlsx::reference::CellReference;

/// The places of `COUNTIFS`'s criteria, the second of each pair from 1: section 18.17.2.4's
/// "criteria1, criteria2, etc.".
const CRITERIA_OF_COUNTIFS: [usize; 127] = every_second(1);

/// The places of `SUMIFS`'s criteria, the second of each pair after `sum-range`, from 2.
const CRITERIA_OF_SUMIFS: [usize; 127] = every_second(2);

/// Every function officekit works out, sorted by name. A formula that names a function not
/// here is reported as `UnknownFunction`.
pub static FUNCTIONS: &[Function] = &[
    Function {
        arguments: 1..=255,
        name: "AND",
        passed: &[],
        ranges: Ranges::All,
        run: logic::and,
        volatile: false,
    },
    Function {
        arguments: 1..=255,
        name: "AVERAGE",
        passed: &[],
        ranges: Ranges::All,
        run: sums::average,
        volatile: false,
    },
    Function {
        arguments: 1..=255,
        name: "CONCATENATE",
        passed: &[],
        ranges: Ranges::None,
        run: text::concatenate,
        volatile: false,
    },
    Function {
        arguments: 1..=255,
        name: "COUNT",
        passed: &[],
        ranges: Ranges::All,
        run: sums::count_numbers,
        volatile: false,
    },
    Function {
        arguments: 1..=255,
        name: "COUNTA",
        passed: &[],
        ranges: Ranges::All,
        run: sums::counta,
        volatile: false,
    },
    Function {
        arguments: 2..=2,
        name: "COUNTIF",
        passed: &[],
        ranges: Ranges::AllBut(&[1]),
        run: sums::countif,
        volatile: false,
    },
    Function {
        arguments: 2..=254,
        name: "COUNTIFS",
        passed: &[],
        ranges: Ranges::AllBut(&CRITERIA_OF_COUNTIFS),
        run: sums::countifs,
        volatile: false,
    },
    Function {
        arguments: 3..=3,
        name: "DATE",
        passed: &[],
        ranges: Ranges::None,
        run: dates::date,
        volatile: false,
    },
    Function {
        arguments: 3..=3,
        name: "DAVERAGE",
        passed: &[],
        ranges: Ranges::All,
        run: sums::daverage,
        volatile: false,
    },
    Function {
        arguments: 1..=1,
        name: "DAY",
        passed: &[],
        ranges: Ranges::None,
        run: dates::day,
        volatile: false,
    },
    Function {
        arguments: 3..=4,
        name: "HLOOKUP",
        passed: &[],
        ranges: Ranges::Only(&[1]),
        run: lookups::hlookup,
        volatile: false,
    },
    Function {
        arguments: 1..=2,
        name: "HYPERLINK",
        passed: &[],
        ranges: Ranges::None,
        run: lookups::hyperlink,
        volatile: false,
    },
    Function {
        arguments: 2..=3,
        name: "IF",
        passed: &[1, 2],
        ranges: Ranges::None,
        run: logic::conditional,
        volatile: false,
    },
    Function {
        arguments: 2..=2,
        name: "IFERROR",
        passed: &[0, 1],
        ranges: Ranges::None,
        run: logic::iferror,
        volatile: false,
    },
    Function {
        arguments: 1..=4,
        name: "INDEX",
        passed: &[],
        ranges: Ranges::Only(&[0]),
        run: lookups::index,
        volatile: false,
    },
    Function {
        arguments: 1..=2,
        name: "INDIRECT",
        passed: &[],
        ranges: Ranges::None,
        run: lookups::indirect,
        volatile: false,
    },
    Function {
        arguments: 1..=1,
        name: "ISBLANK",
        passed: &[],
        ranges: Ranges::None,
        run: logic::is_blank,
        volatile: false,
    },
    Function {
        arguments: 1..=1,
        name: "ISNUMBER",
        passed: &[],
        ranges: Ranges::None,
        run: logic::is_number,
        volatile: false,
    },
    Function {
        arguments: 1..=2,
        name: "LEFT",
        passed: &[],
        ranges: Ranges::None,
        run: text::left,
        volatile: false,
    },
    Function {
        arguments: 1..=1,
        name: "LEN",
        passed: &[],
        ranges: Ranges::None,
        run: text::len,
        volatile: false,
    },
    Function {
        arguments: 2..=3,
        name: "LOOKUP",
        passed: &[],
        ranges: Ranges::AllBut(&[0]),
        run: lookups::lookup,
        volatile: false,
    },
    Function {
        arguments: 2..=3,
        name: "MATCH",
        passed: &[],
        ranges: Ranges::Only(&[1]),
        run: lookups::r#match,
        volatile: false,
    },
    Function {
        arguments: 1..=255,
        name: "MAX",
        passed: &[],
        ranges: Ranges::All,
        run: sums::max,
        volatile: false,
    },
    Function {
        arguments: 1..=255,
        name: "MIN",
        passed: &[],
        ranges: Ranges::All,
        run: sums::min,
        volatile: false,
    },
    Function {
        arguments: 2..=2,
        name: "MOD",
        passed: &[],
        ranges: Ranges::None,
        run: sums::modulo,
        volatile: false,
    },
    Function {
        arguments: 1..=1,
        name: "MONTH",
        passed: &[],
        ranges: Ranges::None,
        run: dates::month,
        volatile: false,
    },
    Function {
        arguments: 1..=1,
        name: "NOT",
        passed: &[],
        ranges: Ranges::None,
        run: logic::not,
        volatile: false,
    },
    Function {
        arguments: 0..=0,
        name: "NOW",
        passed: &[],
        ranges: Ranges::None,
        run: dates::now,
        volatile: true,
    },
    Function {
        arguments: 3..=5,
        name: "OFFSET",
        passed: &[],
        ranges: Ranges::Only(&[0]),
        run: lookups::offset,
        volatile: false,
    },
    Function {
        arguments: 1..=255,
        name: "OR",
        passed: &[],
        ranges: Ranges::All,
        run: logic::or,
        volatile: false,
    },
    Function {
        arguments: 1..=2,
        name: "RIGHT",
        passed: &[],
        ranges: Ranges::None,
        run: text::right,
        volatile: false,
    },
    Function {
        arguments: 2..=2,
        name: "ROUND",
        passed: &[],
        ranges: Ranges::None,
        run: sums::round,
        volatile: false,
    },
    Function {
        arguments: 0..=1,
        name: "ROW",
        passed: &[],
        ranges: Ranges::Only(&[0]),
        run: lookups::row,
        volatile: false,
    },
    Function {
        arguments: 2..=255,
        name: "SUBTOTAL",
        passed: &[],
        ranges: Ranges::AllBut(&[0]),
        run: sums::subtotal,
        volatile: false,
    },
    Function {
        arguments: 1..=255,
        name: "SUM",
        passed: &[],
        ranges: Ranges::All,
        run: sums::sum,
        volatile: false,
    },
    Function {
        arguments: 2..=3,
        name: "SUMIF",
        passed: &[],
        ranges: Ranges::AllBut(&[1]),
        run: sums::sumif,
        volatile: false,
    },
    Function {
        arguments: 3..=255,
        name: "SUMIFS",
        passed: &[],
        ranges: Ranges::AllBut(&CRITERIA_OF_SUMIFS),
        run: sums::sumifs,
        volatile: false,
    },
    Function {
        arguments: 0..=0,
        name: "TODAY",
        passed: &[],
        ranges: Ranges::None,
        run: dates::today,
        volatile: true,
    },
    Function {
        arguments: 3..=4,
        name: "VLOOKUP",
        passed: &[],
        ranges: Ranges::Only(&[1]),
        run: lookups::vlookup,
        volatile: false,
    },
    Function {
        arguments: 1..=1,
        name: "YEAR",
        passed: &[],
        ranges: Ranges::None,
        run: dates::year,
        volatile: false,
    },
];

/// An argument of a call, not yet worked out: its tree, or nothing for an argument left empty,
/// as the second of `F(1,,3)`.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Argument<'tree> {
    /// Where the evaluator keeps the argument once worked out, for a call of an array formula:
    /// the call's place among the calls being worked out, and the argument's place in the call.
    kept: Option<(usize, usize)>,
    /// Whether the function passes the argument through whole, by its [`Function::passed`].
    passed: bool,
    /// Whether the argument allows a range, by its function's [`Function::ranges`].
    range: bool,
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
    /// The arguments, each by its place counted from 0, that the function passes through whole:
    /// it gives the argument back as it is, as `IF`'s value-if-true and value-if-false (section
    /// 18.17.7.147) and `IFERROR`'s value and value-if-error (section 18.17.7.148). In an array
    /// formula such an argument does not work the call out once per element; when another
    /// argument does, it is read element by element with it.
    ///
    /// Section 18.17.2.4 lifts where "a function expects a single-valued argument but a
    /// multi-valued expression is passed", and does not say which places expect one value. The
    /// line is Excel's: an argument the function only tests, compares or reads one value from
    /// (`ISNUMBER`'s value, the criteria of `COUNTIF`, a lookup value) is lifted, whatever type
    /// its section gives it. Every argument that allows no range and is not listed is lifted.
    pub passed: &'static [usize],
    /// The arguments that allow a range, from the list of section 18.17.2.4, which says: "For a
    /// normal (non-array) formula: Implicit intersection (§18.17.2.2) is performed on all
    /// arguments to functions except for those that allow a range." A function the list does
    /// not name is [`Ranges::None`].
    pub ranges: Ranges,
    /// What works a call out.
    pub run: fn(&[Argument<'_>], &mut Context<'_>) -> Result<Operand, Why>,
    /// Whether the function gives a new value each time it is worked out, as `NOW` does.
    pub volatile: bool,
}

/// Which arguments of a function allow a range (section 18.17.2.4).
///
/// Each argument is named by its place in the call, counted from 0. Outside an array formula, an
/// argument that allows a range is worked out with no implicit intersection: the references its
/// operators read are read whole, as arrays.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Ranges {
    /// Every argument.
    All,
    /// Every argument but those at these places.
    AllBut(&'static [usize]),
    /// No argument.
    None,
    /// The arguments at these places.
    Only(&'static [usize]),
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
    /// `argument` worked out, a reference kept; a blank for one left empty. An argument that
    /// allows a range is worked out with no implicit intersection.
    fn operand(&mut self, argument: &Argument<'_>) -> Result<Operand, Why>;
    /// How a text is read as a number.
    fn reading(&self) -> &Reading<'_>;
    /// `argument` worked out to one value; a blank for one left empty.
    fn value(&mut self, argument: &Argument<'_>) -> Result<Value, Why>;
}

impl<'tree> Argument<'tree> {
    /// Whether the argument was left empty.
    #[must_use = "this only returns the value"]
    pub const fn is_empty(&self) -> bool {
        self.tree.is_none()
    }

    /// Where the evaluator keeps the argument once worked out; `None` for an argument worked out
    /// each time it is read.
    pub(super) const fn kept(&self) -> Option<(usize, usize)> {
        self.kept
    }

    /// The argument whose tree is `tree`, `None` for one left empty, allowing a range when
    /// `range`, passed through whole when `passed`, kept by the evaluator at `kept` when given.
    pub(super) const fn new(
        tree: Option<&'tree Expression>,
        range: bool,
        passed: bool,
        kept: Option<(usize, usize)>,
    ) -> Self {
        Self {
            kept,
            passed,
            range,
            tree,
        }
    }

    /// Whether the function passes the argument through whole, by its [`Function::passed`].
    pub(super) const fn passed(&self) -> bool {
        self.passed
    }

    /// Whether the argument allows a range, by its function's [`Function::ranges`].
    pub(super) const fn range(&self) -> bool {
        self.range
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

    /// Whether the formula is an array formula (section 18.17.2.7). There a call that reads a
    /// single-value argument of several values is worked out by the evaluator once per value, and
    /// the function is given one value at a time.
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

    /// `argument` worked out to one value, then read as a number by [`value::number`], and a
    /// text by the caller's [`Locale`](value::Locale) too when it gives one.
    ///
    /// # Errors
    ///
    /// A [`Why`] to pass on; the inner `Err` is the error value the conversion gives.
    pub fn number(&mut self, argument: &Argument<'_>) -> Result<Result<f64, ErrorValue>, Why> {
        let found = self.value(argument)?;
        Ok(self.reading().number(&found))
    }

    /// `argument` worked out, a reference kept as a reference so that a function can read its
    /// cells or give it back; a blank for an argument left empty.
    ///
    /// An argument that allows a range ([`Function::ranges`]) takes no implicit intersection:
    /// outside an array formula too, its operators read references as arrays and work element by
    /// element. In an array formula, a single-value argument of several values is given one
    /// element at a time, an element of a reference as the reference to its one cell; a
    /// single-value reference that [`Context::array`] cannot read is the error it gives. An
    /// argument the function passes through ([`Function::passed`]) is given whole, unless another
    /// argument has the call worked out once per element.
    ///
    /// # Errors
    ///
    /// A [`Why`] to pass on.
    pub fn operand(&mut self, argument: &Argument<'_>) -> Result<Operand, Why> {
        self.work.operand(argument)
    }

    /// How the calculation reads a text as a number: by [`value::number`], and by the caller's
    /// [`Locale`](value::Locale) too when it gives one. A day and a month alone read with no
    /// moment given leave the formula as [`Why::NoMoment`] once it is worked out.
    pub(super) fn reading(&self) -> &Reading<'_> {
        self.work.reading()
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
    /// unspecified." That is the reading outside an array formula; in one, a single-value
    /// argument of several values is given one element at a time, as [`Context::operand`] says.
    /// An array gives its first value. officekit's choice for references, the one that gives the
    /// values Excel stores: outside an array formula, the cell [`value::single`] picks in the
    /// formula's row or column; in an array formula, the first cell of the first area. An
    /// argument that allows a range ([`Function::ranges`]) takes no implicit intersection, as
    /// [`Context::operand`] says, and gives the first cell of the first area outside an array
    /// formula too. References on a span of sheets give `#VALUE!`.
    ///
    /// # Errors
    ///
    /// A [`Why`] to pass on.
    pub fn value(&mut self, argument: &Argument<'_>) -> Result<Value, Why> {
        self.work.value(argument)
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

impl Ranges {
    /// Whether the argument at `place`, counted from 0, allows a range.
    #[must_use = "this only returns the value"]
    pub fn allows(self, place: usize) -> bool {
        match self {
            Self::All => true,
            Self::AllBut(places) => !places.contains(&place),
            Self::None => false,
            Self::Only(places) => places.contains(&place),
        }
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

/// `N` places from `first`, each two past the one before.
const fn every_second<const N: usize>(first: usize) -> [usize; N] {
    let mut places = [0; N];
    let mut index = 0;
    while index < N {
        places[index] = first + 2 * index;
        index += 1;
    }
    places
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
