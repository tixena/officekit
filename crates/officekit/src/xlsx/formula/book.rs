//! A workbook as its formulas see it, and what a reference and a name stand for in it (ECMA-376
//! Part 1, sections 18.17.2.3, 18.17.2.5 and 18.2.5).

#[cfg(test)]
mod tests;

use alloc::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use officekit_markup::spreadsheet::{
    AutoFilterSettings, Cell, DefinedName, Table, Workbook, Worksheet,
};
use officekit_xml::packaging::error::PackageError;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::Target;
use officekit_xml::values::parse::boolean;

use super::functions::function;
use super::parse::{Expression, Infix, ParseError, StructuredItem, parse, parse_defined_name};
use super::shared::{Formulas, Held};
use super::value::ErrorValue;
use crate::parts::{table_definition, worksheet};
use crate::xlsx::Xlsx;
use crate::xlsx::number_format::DateSystem;
use crate::xlsx::reference::{
    Absolute, Area, CellReference, LAST_COLUMN, LAST_ROW, Marks, area, cell, marked_area,
};
use crate::xlsx::sheets::{self, SheetEntry, SheetKind};
use crate::xlsx::value::{SharedStrings, unescape};

/// The keyword items of a structured reference, one bit each.
const ALL: u8 = 1;
const DATA: u8 = 2;
const HEADERS: u8 = 4;
const THIS_ROW: u8 = 8;
const TOTALS: u8 = 16;

/// A row or a column of an R1C1-style reference, and whether it is absolute.
type Edge = (u32, bool);

/// The row and the column one R1C1-style reference writes, each `None` when it is not written.
type Edges = (Option<Edge>, Option<Edge>);

/// What a reference operator does with the areas of its two operands.
type Operation = fn(&References, &References, Option<usize>) -> Result<References, ErrorValue>;

/// The cells of a sheet by row, then by column.
pub(super) type Rows = BTreeMap<u32, BTreeMap<u32, Cell>>;

/// A view of a workbook as its formulas see it: every sheet's cells by row and column, the
/// sheets' names, the defined names, the shared strings and the date system.
///
/// It also holds the calculation properties of section 18.2.2 that change a formula's value.
///
/// [`Book::of`] builds it once from an [`Xlsx`]. It gives each cell as the typed tree holds it and
/// works out no value. A sheet is known by its index in the workbook's sheet list, in the list's
/// order, an entry whose part the package lacks passed over as [`Xlsx::sheets`] does.
#[derive(Debug)]
#[non_exhaustive]
pub struct Book<'xlsx> {
    date_system: DateSystem,
    full_precision: bool,
    iterate: bool,
    /// The defined names by their name folded to lower case.
    names: BTreeMap<String, Vec<Defined>>,
    sheets: Vec<Sheet>,
    strings: SharedStrings,
    xlsx: &'xlsx Xlsx,
}

/// A mark on a defined name that ties it to code (section 18.2.5): the name stands for no formula
/// officekit can work out, and the evaluator reports it.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Code {
    /// `function`: "the defined name refers to a user-defined function".
    Function,
    /// `xlm`: "the defined name is related to an external function, command, or other executable
    /// code".
    Macro,
    /// `vbProcedure`: "the defined name is related to an external function, command, or other
    /// executable code".
    Procedure,
}

/// A defined name of the workbook (section 18.2.5), read once when the [`Book`] is built.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Defined {
    /// What the name stands for.
    pub definition: Definition,
    /// The name as the workbook writes it.
    pub name: String,
    /// The index in the book of the sheet the name is local to, by its `localSheetId`; `None` for
    /// a name of the whole workbook.
    pub sheet: Option<usize>,
}

/// What a defined name stands for: "A name is an alias for a constant, a cell reference, or a
/// formula" (section 18.17.2.5).
///
/// A relative reference in the formula, one with no `$` on a part, is relative to cell A1 and
/// moves with the cell that uses the name: from column `c` and row `r` each relative part moves
/// `c - 1` columns and `r - 1` rows, and a part past the last column or row goes round to the
/// first (see [`wrapped`](super::shared::wrapped)). Sections 18.2.5 and 18.17.2.5 state no rule
/// for it; this one is officekit's own, the value Excel stores.
///
/// A reference in the formula with no sheet's prefix is on [`Sheets::Own`], the sheet of the cell
/// that uses the name. Sections 18.2.5 and 18.17.2.5 name no sheet for it, and section 18.17.2.3
/// says "By default, a cell reference is understood to refer to one or more cells in the current
/// worksheet". Excel writes none: [MS-OI29500] 3.2.3.1.4 says "If a name is defined as an alias
/// for a formula then that formula shall contain 3-D references only".
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Definition {
    /// A name marked as code, whose formula is not read.
    Code(Code),
    /// The name's formula, read by [`parse_defined_name`].
    Formula(Expression),
    /// The name's formula, which [`parse_defined_name`] could not read, and why.
    Unreadable(ParseError),
}

/// The cells a `cell-reference` names (section 18.17.2.3): an area, the `$` marks of its edges,
/// and its sheets.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Reference {
    /// Which of the area's edges were written with `$`.
    pub absolute: Absolute,
    /// The rectangle of cells, its edges in order; whole rows or columns reach the sheet's limits.
    pub area: Area,
    /// The sheets the area is on.
    pub sheets: Sheets,
}

/// The areas the union and the intersection of references give (section 18.17.2.2).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct References {
    /// The areas, in the order the operands give them; two of them may overlap.
    pub areas: Vec<Reference>,
}

/// A sheet of a [`Book`]: its name, its place in the sheet list, and its cells.
#[derive(Debug)]
struct Sheet {
    /// The areas of the sheet's filters that hold a condition, the label row included: the sheet's
    /// own autofilter, and its tables'.
    filters: Vec<Area>,
    /// The table of the cells' formulas, built on the first lookup.
    formulas: OnceLock<Formulas>,
    /// The rows the sheet marks hidden.
    hidden: BTreeSet<u32>,
    name: String,
    /// The index of the sheet's element in the sheet list, the number `localSheetId` holds.
    position: u32,
    rows: Rows,
    /// The tables the sheet's part relates to.
    tables: Vec<TableRange>,
    /// The smallest area that holds every cell; `None` for a sheet with no cell.
    used: Option<Area>,
}

/// A table of a worksheet (section 18.5.1.2) as a structured reference needs it, read once when
/// the [`Book`] is built.
#[derive(Debug)]
struct TableRange {
    /// The table's range, `ref`.
    area: Area,
    /// The names of the table's columns in order, empty for a column that states none, each read
    /// with its `_xHHHH_` escapes undone (section 22.9.2.19, `ST_Xstring`).
    columns: Vec<String>,
    /// `displayName`, an `ST_Xstring` read with its escapes undone; empty when the table states
    /// none.
    display_name: String,
    /// The area of the table's autofilter when it holds a condition.
    filter: Option<Area>,
    /// `headerRowCount`, 1 when absent.
    header_rows: u32,
    /// `totalsRowCount`, 0 when absent.
    totals_rows: u32,
}

/// The sheets a reference is on (section 18.17.2.3), each by its index in the [`Book`].
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Sheets {
    /// A sheet of another workbook, written with the workbook in brackets: `[1]Sheet1!A1`. Nothing
    /// here reads another workbook; the evaluator reports it.
    External,
    /// One sheet of the book: `Sheet2!A1`.
    One(usize),
    /// The sheet of the cell that holds the formula, for a reference with no sheet's prefix.
    Own,
    /// The sheets from the first to the second in the workbook's order, both included:
    /// `Jan:Mar!C3`.
    Span(usize, usize),
}

impl<'xlsx> Book<'xlsx> {
    /// The cell at `at` on the sheet at index `sheet`, as the typed tree holds it; `None` when the
    /// sheet has no cell there. The lookup takes time logarithmic in the sheet's rows and the
    /// row's cells.
    #[must_use = "this only returns the value"]
    pub fn cell(&self, sheet: usize, at: CellReference) -> Option<&Cell> {
        self.sheets.get(sheet)?.rows.get(&at.row)?.get(&at.column)
    }

    /// The cells of `area` on the sheet at index `sheet` that exist, with each one's place, row
    /// by row and each row from left to right.
    ///
    /// Only the cells the sheet holds are walked, so a whole column costs its cells and not its
    /// million rows. Two edges out of order are put in order.
    pub fn cells(&self, sheet: usize, area: Area) -> impl Iterator<Item = (CellReference, &Cell)> {
        let first_row = area.first_row.min(area.last_row);
        let last_row = area.first_row.max(area.last_row);
        let first_column = area.first_column.min(area.last_column);
        let last_column = area.first_column.max(area.last_column);
        self.sheets.get(sheet).into_iter().flat_map(move |found| {
            found
                .rows
                .range(first_row..=last_row)
                .flat_map(move |(row, cells)| {
                    cells
                        .range(first_column..=last_column)
                        .map(move |(column, held)| (CellReference::new(*column, *row), held))
                })
        })
    }

    /// The workbook's date system, as [`Xlsx::date_system`] gives it.
    #[must_use = "this only returns the value"]
    pub const fn date_system(&self) -> DateSystem {
        self.date_system
    }

    /// Whether a filter of the sheet at index `sheet` hides the row `row`: the row is marked hidden
    /// and inside the area of an autofilter, the sheet's own or a table's, that holds a condition,
    /// below its label row.
    ///
    /// Section 18.17.7.305 says `SUBTOTAL` "shall ignore any rows that are not included in the
    /// result of a filter". A file records a filter's result as the rows it hides, and nothing tells
    /// a row a filter hid from one a person hid inside the same area: officekit takes both as
    /// filtered.
    #[must_use = "this only returns the value"]
    pub fn filtered(&self, sheet: usize, row: u32) -> bool {
        self.sheets.get(sheet).is_some_and(|found| {
            found.hidden.contains(&row)
                && found
                    .filters
                    .iter()
                    .any(|area| area.first_row < row && row <= area.last_row)
        })
    }

    /// The table of formulas of the sheet at index `sheet`, built on the first call.
    pub(super) fn formulas(&self, sheet: usize) -> Option<&Formulas> {
        let found = self.sheets.get(sheet)?;
        Some(
            found
                .formulas
                .get_or_init(|| Formulas::of(&found.rows, &mut |text| parse(text))),
        )
    }

    /// Whether the workbook's calculation properties ask for its stored values (section 18.2.2,
    /// `calcPr/@fullPrecision`): "A value of 1 or true indicates the application uses the stored
    /// values of the referenced cells when performing calculations. A value of 0 or false
    /// indicates the application uses the display values of the referenced cells when performing
    /// calculations." The schema's default is true.
    #[must_use = "this only returns the value"]
    pub const fn full_precision(&self) -> bool {
        self.full_precision
    }

    /// Whether the sheet at index `sheet` marks the row `row` hidden (section 18.3.1.73, `row`'s
    /// `hidden`: "1 if the row is hidden, e.g., due to a collapsed outline or by manually selecting
    /// and hiding a row").
    #[must_use = "this only returns the value"]
    pub fn hidden(&self, sheet: usize, row: u32) -> bool {
        self.sheets
            .get(sheet)
            .is_some_and(|found| found.hidden.contains(&row))
    }

    /// Whether the workbook's calculation properties ask that a cycle be iterated (section
    /// 18.2.2, `calcPr/@iterate`): "A value of on, 1, or true indicates the application should
    /// attempt to calculate circular references." The schema's default is false.
    #[must_use = "this only returns the value"]
    pub const fn iterate(&self) -> bool {
        self.iterate
    }

    /// The defined name `name` as a formula on the sheet at index `sheet` sees it: "A name is an
    /// alias for a constant, a cell reference, or a formula", and "names are not case-sensitive"
    /// (section 18.17.2.5).
    ///
    /// The sheet's own name comes first, then the workbook's. Section 18.2.5 says `localSheetId`
    /// "Specifies the sheet index in this workbook where data from an external reference is
    /// displayed"; [MS-OI29500] 2.1.568 says "Office uses this index for sheet-local names to
    /// specify the sheet on which the name is defined". A name with no `localSheetId` is the
    /// workbook's.
    ///
    /// A `name` written with a prefix is looked up from the sheet the prefix names, in that order:
    /// `Sheet2!Rate` from `Sheet2`, with the sheet's name compared without regard to case and in
    /// apostrophes when it needs them, and a bare `!Rate` from `sheet`, as no prefix is. Neither
    /// section 18.2.5 nor section 18.17.2.5 says what a sheet's prefix finds when that sheet has
    /// no local name of that name: officekit takes the workbook's. A workbook's prefix
    /// (`[1]!Rate`) and a span of sheets (`Jan:Mar!Rate`) give `None`: nothing here reads another
    /// workbook, which the evaluator reports as it reports [`Sheets::External`], and no name is
    /// local to a span. A sheet the workbook lacks gives `None`.
    ///
    /// A structured reference to a table's columns (`Table1[Amount]`) is no defined name: its text
    /// gives `None`, and [`references`] resolves its tree. A table's name alone (`Table1`) is no
    /// defined name either, and gives `None`; [`table_data`] reads it. The standard states no rule
    /// for a name that no defined name and no table holds, and a defined name of the same text as
    /// a table's name comes first: both are officekit's own rules, the value Excel stores.
    #[must_use = "this only returns the value"]
    pub fn name(&self, name: &str, sheet: usize) -> Option<&Defined> {
        let (sheets, bare) = prefixed(name, self).ok()?;
        let from = match sheets {
            Sheets::Own => sheet,
            Sheets::One(named) => named,
            Sheets::External | Sheets::Span(..) => return None,
        };
        let found = self.names.get(&folded(bare))?;
        found
            .iter()
            .find(|defined| defined.sheet == Some(from))
            .or_else(|| found.iter().find(|defined| defined.sheet.is_none()))
    }

    /// The view of `xlsx`: each worksheet loaded once and its cells indexed by row and column, the
    /// sheets' names, the defined names each read once, the shared strings, the date system and
    /// the calculation properties (`calcPr`).
    ///
    /// A chart sheet, a dialog sheet, a macro sheet or a part of another kind is a sheet with no
    /// cell. A cell with no `r` is in "the column with the index that is 1 greater than that of
    /// the previous cell in the parent row collection", the first for the first ([MS-OI29500]
    /// 2.1.590); a row with no `r` is the one after the row before it, the first for the first. A
    /// cell whose `r` names no cell is passed over, and of two cells at one place the first is
    /// kept. A defined name whose `localSheetId` names no sheet of the book is left out: no cell
    /// of the book can use it.
    ///
    /// # Errors
    ///
    /// The errors of [`Xlsx::workbook`], [`Xlsx::sheets`], [`worksheet::load`],
    /// [`Xlsx::date_system`] and [`Xlsx::string_table`].
    pub fn of(xlsx: &'xlsx Xlsx) -> Result<Self, PackageError> {
        let workbook = xlsx.workbook()?;
        let sheets = sheets::of(xlsx.package(), xlsx.workbook_part(), &workbook)?
            .into_iter()
            .map(|entry| Sheet::of(xlsx, entry))
            .collect::<Result<Vec<_>, _>>()?;
        let calculation = workbook.calculation_properties.as_deref();
        let flag =
            |attribute: Option<&str>, absent: bool| attribute.and_then(boolean).unwrap_or(absent);
        Ok(Self {
            date_system: xlsx.date_system()?,
            full_precision: flag(
                calculation.and_then(|properties| properties.full_precision.as_deref()),
                true,
            ),
            iterate: flag(
                calculation.and_then(|properties| properties.iterate.as_deref()),
                false,
            ),
            names: defined_names(&workbook, &sheets),
            sheets,
            strings: xlsx.string_table()?,
            xlsx,
        })
    }

    /// The index of the sheet named `name`, compared without regard to case.
    ///
    /// Section 18.2.19 says of a sheet's name only "This name shall be unique", and section
    /// 18.17.2.3 says nothing of its case; [MS-OI29500] 2.1.578 says "Office requires that sheet
    /// names are case-insensitive unique in any locale". Each character is taken in its lower
    /// case, as Unicode maps it.
    #[must_use = "this only returns the value"]
    pub fn sheet(&self, name: &str) -> Option<usize> {
        self.sheets
            .iter()
            .position(|found| same_name(&found.name, name))
    }

    /// The number of sheets.
    #[must_use = "this only returns the value"]
    pub const fn sheet_count(&self) -> usize {
        self.sheets.len()
    }

    /// The name of the sheet at index `sheet`; empty when the file states none.
    #[must_use = "this only returns the value"]
    pub fn sheet_name(&self, sheet: usize) -> Option<&str> {
        self.sheets.get(sheet).map(|found| found.name.as_str())
    }

    /// The shared strings, as [`Xlsx::string_table`] gives them.
    #[must_use = "this only returns the value"]
    pub const fn strings(&self) -> &SharedStrings {
        &self.strings
    }

    /// Whether the formula of the cell `at` of the sheet at index `sheet` contains a call of
    /// `SUBTOTAL`, which a `SUBTOTAL` that reads the cell leaves out: section 18.17.7.305, "If any
    /// argument contains a SUBTOTAL function call, that call shall be ignored to avoid double
    /// counting."
    ///
    /// The call may be the formula or any part of it; a defined name's formula is not looked into.
    #[must_use = "this only returns the value"]
    pub fn subtotal(&self, sheet: usize, at: CellReference) -> bool {
        match self.formula(sheet, at) {
            Some(Held::Own(tree) | Held::Shared(tree)) => calls_subtotal(tree),
            Some(Held::Array {
                formula,
                column: _column,
                row: _row,
            }) => self
                .arrays(sheet)
                .get(*formula)
                .is_some_and(|found| calls_subtotal(&found.expression)),
            Some(Held::DataTable | Held::Unread(_)) | None => false,
        }
    }

    /// The smallest area that holds every cell of the sheet at index `sheet`, so that a whole row
    /// or column is walked over the sheet's cells; `A1` alone for a sheet with no cell, and for an
    /// index past the last sheet.
    #[must_use = "this only returns the value"]
    pub fn used(&self, sheet: usize) -> Area {
        self.sheets
            .get(sheet)
            .and_then(|found| found.used)
            .unwrap_or(Area::new(1, 1, 1, 1))
    }

    /// The workbook the view was built from.
    #[must_use = "this only returns the value"]
    pub const fn xlsx(&self) -> &'xlsx Xlsx {
        self.xlsx
    }
}

impl Defined {
    /// The defined name `element`, whose `name` attribute is `name`, local to the sheet at index
    /// `sheet` of the book when there is one; a mark is looked for in the order section 18.2.5
    /// lists the attributes.
    fn of(element: &DefinedName, name: &str, sheet: Option<usize>) -> Self {
        let marked = |attribute: Option<&str>| attribute.and_then(boolean).unwrap_or(false);
        let definition = if marked(element.function.as_deref()) {
            Definition::Code(Code::Function)
        } else if marked(element.vb_procedure.as_deref()) {
            Definition::Code(Code::Procedure)
        } else if marked(element.xlm.as_deref()) {
            Definition::Code(Code::Macro)
        } else {
            parse_defined_name(&element.value)
                .map_or_else(Definition::Unreadable, Definition::Formula)
        };
        Self {
            definition,
            name: name.to_owned(),
            sheet,
        }
    }
}

impl Reference {
    /// The reference to `area` on `sheets`, its edges marked by `absolute`.
    #[must_use = "this only builds the value"]
    pub const fn new(area: Area, absolute: Absolute, sheets: Sheets) -> Self {
        Self {
            absolute,
            area,
            sheets,
        }
    }
}

impl From<Reference> for References {
    fn from(reference: Reference) -> Self {
        Self::new(vec![reference])
    }
}

impl References {
    /// The areas `areas`, in order.
    #[must_use = "this only builds the value"]
    pub const fn new(areas: Vec<Reference>) -> Self {
        Self { areas }
    }
}

impl Sheet {
    /// The sheet `entry` names: its cells when it is a worksheet, none when it is another kind.
    fn of(xlsx: &Xlsx, entry: SheetEntry) -> Result<Self, PackageError> {
        let (rows, hidden, mut filters, tables) = if entry.kind == SheetKind::Worksheet {
            let loaded = worksheet::load(xlsx.package(), &entry.part, xlsx.options())?;
            let own_filter = loaded
                .autofilter_settings
                .as_deref()
                .and_then(filter_area)
                .into_iter()
                .collect::<Vec<_>>();
            let (rows, hidden) = placed(loaded);
            (rows, hidden, own_filter, tables_of(xlsx, &entry.part)?)
        } else {
            (Rows::new(), BTreeSet::new(), Vec::new(), Vec::new())
        };
        filters.extend(tables.iter().filter_map(|table| table.filter));
        let area = used(&rows);
        Ok(Self {
            filters,
            formulas: OnceLock::new(),
            hidden,
            name: entry.name,
            position: entry.position,
            rows,
            tables,
            used: area,
        })
    }
}

impl TableRange {
    /// The first and the last column the column items of `items` name; `None` when a column is
    /// unknown or more than one item names columns.
    fn columns(&self, items: &[StructuredItem]) -> Option<(u32, u32)> {
        let place = |name: &str| {
            let index = self
                .columns
                .iter()
                .position(|held| same_column(held, name))?;
            let column = self
                .area
                .first_column
                .checked_add(u32::try_from(index).ok()?)?;
            (column <= self.area.last_column).then_some(column)
        };
        let mut named = items.iter().filter_map(|item| match item {
            StructuredItem::Column(name) => Some((name, name)),
            StructuredItem::ColumnRange(first, last) => Some((first, last)),
            StructuredItem::All
            | StructuredItem::Data
            | StructuredItem::Headers
            | StructuredItem::ThisRow
            | StructuredItem::Totals => None,
        });
        let Some((first, last)) = named.next() else {
            return Some((self.area.first_column, self.area.last_column));
        };
        if named.next().is_some() {
            return None;
        }
        let (one, other) = (place(first)?, place(last)?);
        Some((one.min(other), one.max(other)))
    }

    /// The data rows, the rows of `area` between its header and totals rows.
    const fn data(&self) -> Option<(u32, u32)> {
        span(
            self.area.first_row.saturating_add(self.header_rows),
            self.area.last_row.saturating_sub(self.totals_rows),
        )
    }

    /// The header rows; `None` when the table has none.
    const fn headers(&self) -> Option<(u32, u32)> {
        span(
            self.area.first_row,
            self.area
                .first_row
                .saturating_add(self.header_rows)
                .saturating_sub(1),
        )
    }

    /// The first and the last row the keyword items of `items` name, `at` being the formula's
    /// own cell when it is on the table's sheet.
    fn rows(
        &self,
        items: &[StructuredItem],
        at: Option<(usize, CellReference)>,
    ) -> Option<(u32, u32)> {
        let keywords = items.iter().fold(0_u8, |kept, item| {
            kept | match item {
                StructuredItem::All => ALL,
                StructuredItem::Data => DATA,
                StructuredItem::Headers => HEADERS,
                StructuredItem::ThisRow => THIS_ROW,
                StructuredItem::Totals => TOTALS,
                StructuredItem::Column(_) | StructuredItem::ColumnRange(..) => 0,
            }
        });
        let hull = |first: Option<(u32, u32)>, last: Option<(u32, u32)>| {
            let (start, _end) = first?;
            let (_start, end) = last?;
            Some((start, end))
        };
        match keywords {
            0 | DATA => self.data(),
            ALL => Some((self.area.first_row, self.area.last_row)),
            HEADERS => self.headers(),
            TOTALS => self.totals(),
            value if value == HEADERS | DATA => hull(self.headers(), self.data()),
            value if value == DATA | TOTALS => hull(self.data(), self.totals()),
            THIS_ROW => {
                let (_sheet, cell_at) = at?;
                let (first, last) = self.data()?;
                (first..=last)
                    .contains(&cell_at.row)
                    .then_some((cell_at.row, cell_at.row))
            }
            _ => None,
        }
    }

    /// The totals rows; `None` when the table has none.
    const fn totals(&self) -> Option<(u32, u32)> {
        span(
            self.area
                .last_row
                .saturating_sub(self.totals_rows)
                .saturating_add(1),
            self.area.last_row,
        )
    }
}

/// The cells both `left` and `right` hold, the intersection operator's result: each area common
/// to an area of `left` and one of `right` on the same sheets, in `left`'s order.
///
/// Section 18.17.2.2: the operator "results in one reference to those, possibly non-contiguous,
/// cells that are common". Sheets meet only when they are written alike: [`Sheets::Own`] meets
/// only itself. Each edge keeps the mark of the operand it comes from, `left`'s when both share
/// it.
///
/// # Errors
///
/// `#NULL!` when no cell is common: "If the intersection is empty, the result is #NULL!".
pub fn intersection(left: &References, right: &References) -> Result<References, ErrorValue> {
    let areas: Vec<Reference> = left
        .areas
        .iter()
        .flat_map(|one| {
            right
                .areas
                .iter()
                .filter_map(move |other| common(one, other))
        })
        .collect();
    if areas.is_empty() {
        Err(ErrorValue::Null)
    } else {
        Ok(References::new(areas))
    }
}

/// The area that holds both `left` and `right`, the range operator's result: "one reference to
/// the cells inclusive of, and between, those references" (section 18.17.2.2).
///
/// Each edge keeps the mark of the operand it comes from: `left`'s for a first edge both share,
/// `right`'s for a last one, as `$A1:A5` is read. A reference with no sheet's prefix on the right
/// takes the left's sheets, as the reader parts `Sheet2!A1:B2` into `Sheet2!A1`, `:` and `B2`.
///
/// # Errors
///
/// `#VALUE!` for two references on different sheets otherwise. `own` is the index of the sheet of
/// the formula, when known: a reference with no sheet's prefix on one side stands for it, so it
/// meets a reference that names that sheet, and the range is on that named sheet. A reference with
/// no sheet's prefix on both sides stays on [`Sheets::Own`]. "A cell reference designates one
/// or more cells on the same worksheet" (section 18.17.2.3), and "It the semantics of an operator
/// having a given operand are not specified by ECMA-376, the result is #VALUE!" (section
/// 18.17.2.2).
pub fn range(
    left: &Reference,
    right: &Reference,
    own: Option<usize>,
) -> Result<Reference, ErrorValue> {
    let sheets = match (left.sheets, right.sheets) {
        (one, other) if one == other => one,
        (one, Sheets::Own) => one,
        (Sheets::Own, Sheets::One(named)) if own == Some(named) => Sheets::One(named),
        _ => return Err(ErrorValue::Value),
    };
    let (one, other) = (edges(left), edges(right));
    Ok(from_edges(
        [
            lower(one[0], other[0]),
            lower(one[1], other[1]),
            higher(other[2], one[2]),
            higher(other[3], one[3]),
        ],
        sheets,
    ))
}

/// The areas the reference expression `expression` stands for in `book`: a `cell-reference`, a
/// structured reference, or two such expressions joined by the range, union or intersection
/// operator.
///
/// `None` for every other expression, which the evaluator works out: a name, a call, a constant,
/// another operator. A structured reference to a table's columns (`Table1[Amount]`,
/// [`Expression::StructuredReference`]) is resolved by [`structured`] with no formula cell: one
/// that needs the cell, as `[@Amount]` and an unnamed `[Amount]` do, gives `None`. Use
/// [`references_at`] for a formula whose cell is known.
///
/// The `Err` is the error value of [`resolve`] for a reference, of [`range`] and [`intersection`]
/// for an operator.
#[must_use = "this only returns the value"]
pub fn references(
    expression: &Expression,
    book: &Book<'_>,
) -> Option<Result<References, ErrorValue>> {
    references_at(expression, book, None)
}

/// [`references`] for a formula in the cell `at` of the sheet at index `sheet`, given as `(sheet,
/// cell)`: [`structured`] takes the table of an unnamed structured reference and the row of
/// `[@Column]` from it.
#[must_use = "this only returns the value"]
pub fn references_at(
    expression: &Expression,
    book: &Book<'_>,
    at: Option<(usize, CellReference)>,
) -> Option<Result<References, ErrorValue>> {
    match expression {
        Expression::Reference(text) => Some(resolve(text, book).map(References::from)),
        Expression::Infix {
            left,
            operator,
            right,
        } => {
            let operate = operation(*operator)?;
            let first = references_at(left, book, at)?;
            let second = references_at(right, book, at)?;
            Some(first.and_then(|one| {
                let other = second?;
                operate(&one, &other, at.map(|(sheet, _cell)| sheet))
            }))
        }
        Expression::StructuredReference { items, table } => {
            structured(items, table.as_deref(), book, at).map(|found| Ok(References::from(found)))
        }
        Expression::Call {
            arguments: _arguments,
            name: _name,
        } => None,
        Expression::Postfix {
            operand: _operand,
            operator: _postfix,
        } => None,
        Expression::Prefix {
            operand: _operand,
            operator: _prefix,
        } => None,
        Expression::Array(_)
        | Expression::Error(_)
        | Expression::Logical(_)
        | Expression::Name(_)
        | Expression::Number(_)
        | Expression::Text(_) => None,
    }
}

/// The cells the reference `text` names in `book` (sections 18.17.2.3 and 18.17.2.3.1).
///
/// The reference is in the A1 style: a cell (`C3`), a rectangle (`C3:D9`), whole columns (`C:C`)
/// or rows (`3:3`), each edge with or without `$`, its edges put in order with their marks. A
/// `work-sheet-prefix` before it names its sheets: a sheet (`Sheet2!`), a span of sheets
/// (`Jan:Mar!`), each name in apostrophes when it needs them, two apostrophes for one
/// (`'It''s'!`), and compared without regard to case as [`Book::sheet`] does. A prefix with a
/// workbook in brackets (`[1]Sheet1!`, `[Book2.xlsx]Sheet1!`) gives [`Sheets::External`], and none
/// gives [`Sheets::Own`].
///
/// A structured reference is no `cell-reference`: [`structured`] resolves it.
///
/// ```
/// use officekit::parts::kinds::SpreadsheetKind;
/// use officekit::xlsx::Xlsx;
/// use officekit::xlsx::formula::{Book, ErrorValue, Sheets, resolve};
/// use officekit::xlsx::reference::Area;
///
/// let xlsx = Xlsx::new(SpreadsheetKind::Workbook)?;
/// let book = Book::of(&xlsx)?;
/// let reference = resolve("'sheet1'!$A$1:B2", &book);
/// assert_eq!(reference.map(|found| found.sheets), Ok(Sheets::One(0)));
/// assert_eq!(reference.map(|found| found.area), Ok(Area::new(1, 1, 2, 2)));
/// assert_eq!(
///     reference.map(|found| (found.absolute.first.column, found.absolute.last.row)),
///     Ok((true, false))
/// );
/// assert_eq!(resolve("Nope!A1", &book), Err(ErrorValue::Reference));
/// # Ok::<(), officekit_xml::packaging::error::PackageError>(())
/// ```
///
/// # Errors
///
/// `#REF!` for a sheet's name the workbook does not have, for a text that holds `#REF!`, and for a
/// text that is no reference.
pub fn resolve(text: &str, book: &Book<'_>) -> Result<Reference, ErrorValue> {
    let (sheets, a1) = prefixed(text, book)?;
    if a1.contains(ErrorValue::Reference.text()) {
        return Err(ErrorValue::Reference);
    }
    let (area, absolute) = marked_area(a1).ok_or(ErrorValue::Reference)?;
    Ok(Reference::new(area, absolute, sheets))
}

/// The cells the R1C1-style reference `text` names in `book` for a formula in the cell `at`
/// (section 18.17.2.3.2).
///
/// A row is `R` and a number, absolute and marked `$`; `R[n]`, `n` rows from the row of `at`
/// with an optional `-`; or `R` alone, the row of `at`. A column is the same with `C`. A row then
/// a column is a cell (`R2C2`, `R[-1]C`); "A whole row is referenced by omitting the column, and
/// a whole column is referenced by omitting the row"; and two of one kind joined by `:` are the
/// area between them, its edges put in order with their marks. A `work-sheet-prefix` is read as
/// [`resolve`] reads it. The section writes `R` and `C` in capitals; officekit reads them in
/// either case too, as section 18.17.2.3.1 reads a column's letters.
///
/// # Errors
///
/// `#REF!` for a sheet's name the workbook does not have, for a row or a column off the sheet, and
/// for a text that is no R1C1-style reference.
pub fn resolve_r1c1(
    text: &str,
    at: CellReference,
    book: &Book<'_>,
) -> Result<Reference, ErrorValue> {
    let (sheets, written) = prefixed(text, book)?;
    let (start, end) = written.split_once(':').unwrap_or((written, written));
    let first = r1c1_edges(start, at).ok_or(ErrorValue::Reference)?;
    let last = r1c1_edges(end, at).ok_or(ErrorValue::Reference)?;
    let [left, top, right, bottom] = match (first, last) {
        ((Some(top), Some(left)), (Some(bottom), Some(right))) => [left, top, right, bottom],
        ((Some(top), None), (Some(bottom), None)) => {
            [(1, false), top, (LAST_COLUMN, false), bottom]
        }
        ((None, Some(left)), (None, Some(right))) => [left, (1, false), right, (LAST_ROW, false)],
        _ => return Err(ErrorValue::Reference),
    };
    Ok(from_edges(
        [
            lower(left, right),
            lower(top, bottom),
            higher(right, left),
            higher(bottom, top),
        ],
        sheets,
    ))
}

/// The area a structured reference names in `book`, on the sheet that holds its table.
///
/// `items` and `table` are those of [`Expression::StructuredReference`], and `at` is the formula's
/// own cell as `(sheet, cell)`.
///
/// Section 18.5.1.2 says of a table's `displayName`: "This is the name that shall be used in
/// formula references, and displayed in the UI to the spreadsheet user". `table` is matched
/// against it without regard to case; a book prefix (`[1]!Table1`) names another workbook and
/// gives `None`. With no `table`, the table is the one whose `ref` holds `at`, and `None` when
/// no table does or `at` is `None`. The grammar and the keywords are those of [MS-OI29500]
/// 3.2.3.1.1. From the table's `ref`, its `headerRowCount` (1 when absent) and its
/// `totalsRowCount` (0 when absent), the rows are:
///
/// - no keyword or `[#Data]`: the data rows, `ref` without its header and totals rows;
/// - `[#All]`: every row of `ref`;
/// - `[#Headers]` and `[#Totals]`: those rows, `None` when the table has none;
/// - `[#Headers]` with `[#Data]`, or `[#Data]` with `[#Totals]`: both, as one rectangle;
/// - `[#This Row]`: the row of `at` when it is one of the data rows on the table's sheet.
///
/// Any other keywords give `None`: the rows would not be one rectangle. The columns are every
/// column of `ref` for no column item, the column named by a `Column`, and the columns from one
/// named by a `ColumnRange` to the other, whichever comes first. A column is found by its
/// `tableColumn`'s `name`, read with its `_xHHHH_` escapes undone (section 22.9.2.19), without
/// regard to case and to the spaces at the ends of either name (the value Excel stores; the
/// standard is silent), and its place counts from the first column of `ref`. An unknown column,
/// or more than one column item, gives `None`.
///
/// The edges carry no `$` mark.
#[must_use = "this only returns the value"]
pub fn structured(
    items: &[StructuredItem],
    table: Option<&str>,
    book: &Book<'_>,
    at: Option<(usize, CellReference)>,
) -> Option<Reference> {
    let (sheet, found) = if let Some(wanted) = table {
        if wanted.contains(['!', '[']) {
            return None;
        }
        book.sheets.iter().enumerate().find_map(|(index, held)| {
            held.tables
                .iter()
                .find(|listed| same_name(&listed.display_name, wanted))
                .map(|listed| (index, listed))
        })?
    } else {
        let (own, cell_at) = at?;
        let listed = book.sheets.get(own)?.tables.iter().find(|listed| {
            let range = listed.area;
            (range.first_column..=range.last_column).contains(&cell_at.column)
                && (range.first_row..=range.last_row).contains(&cell_at.row)
        })?;
        (own, listed)
    };
    let (first_row, last_row) = found.rows(items, at.filter(|(own, _cell)| *own == sheet))?;
    let (first_column, last_column) = found.columns(items)?;
    Some(Reference::new(
        Area::new(first_column, first_row, last_column, last_row),
        Absolute::default(),
        Sheets::One(sheet),
    ))
}

/// The data rows of the table whose `displayName` is `name`, without regard to case, as a
/// structured reference with no items gives them (`Table1` is `Table1[]`); `None` when no table
/// has that name. Section 18.17.3 states no rule for a table's name written alone; this one is
/// officekit's own, the value Excel stores.
#[must_use = "this only returns the value"]
pub fn table_data(name: &str, book: &Book<'_>) -> Option<References> {
    structured(&[], Some(name), book, None).map(References::from)
}

/// The cells of `left` and those of `right`, the union operator's result: "one reference to all
/// those, possibly non-contiguous, cells" (section 18.17.2.2), the areas of `left` first.
#[must_use = "this only returns the value"]
pub fn union(left: &References, right: &References) -> References {
    References::new(left.areas.iter().chain(&right.areas).copied().collect())
}

/// The area common to `one` and `other` when they are on the same sheets and meet.
fn common(one: &Reference, other: &Reference) -> Option<Reference> {
    if one.sheets != other.sheets {
        return None;
    }
    let (first, second) = (edges(one), edges(other));
    let met = [
        higher(first[0], second[0]),
        higher(first[1], second[1]),
        lower(first[2], second[2]),
        lower(first[3], second[3]),
    ];
    (met[0].0 <= met[2].0 && met[1].0 <= met[3].0).then(|| from_edges(met, one.sheets))
}

/// Whether `tree` holds a call of `SUBTOTAL`, a defined name not looked into.
fn calls_subtotal(tree: &Expression) -> bool {
    match tree {
        Expression::Array(rows) => rows.iter().flatten().any(calls_subtotal),
        Expression::Call { arguments, name } => {
            function(name).is_some_and(|found| found.name == "SUBTOTAL")
                || arguments.iter().flatten().any(calls_subtotal)
        }
        Expression::Infix {
            left,
            operator: _operator,
            right,
        } => calls_subtotal(left) || calls_subtotal(right),
        Expression::Postfix {
            operand,
            operator: _operator,
        } => calls_subtotal(operand),
        Expression::Prefix {
            operand,
            operator: _operator,
        } => calls_subtotal(operand),
        Expression::StructuredReference {
            items: _items,
            table: _table,
        } => false,
        Expression::Error(_)
        | Expression::Logical(_)
        | Expression::Name(_)
        | Expression::Number(_)
        | Expression::Reference(_)
        | Expression::Text(_) => false,
    }
}

/// The area `filter` names when it holds a condition (section 18.3.2.7, `filterColumn`).
fn filter_area(filter: &AutoFilterSettings) -> Option<Area> {
    if filter.autofilter_column.is_empty() {
        return None;
    }
    let range = filter.r#ref.as_deref().and_then(area)?;
    Some(Area::new(
        range.first_column.min(range.last_column),
        range.first_row.min(range.last_row),
        range.first_column.max(range.last_column),
        range.first_row.max(range.last_row),
    ))
}

/// The defined names of `workbook` by their name folded to lower case, each read once, the sheet
/// a name is local to given by its index in `sheets`.
fn defined_names(workbook: &Workbook, sheets: &[Sheet]) -> BTreeMap<String, Vec<Defined>> {
    let mut names: BTreeMap<String, Vec<Defined>> = BTreeMap::new();
    for element in workbook
        .defined_names
        .iter()
        .flat_map(|list| &list.defined_name)
    {
        let Some(name) = element.name.as_deref() else {
            continue;
        };
        let sheet = match element.local_sheet_id.as_deref() {
            None => None,
            Some(id) => {
                let wanted = id.trim().parse::<u32>().ok();
                let Some(index) = wanted.and_then(|position| {
                    sheets.iter().position(|found| found.position == position)
                }) else {
                    continue;
                };
                Some(index)
            }
        };
        names
            .entry(folded(name))
            .or_default()
            .push(Defined::of(element, name, sheet));
    }
    names
}

/// The four edges of `reference`, each with its mark: the first column, the first row, the last
/// column and the last row.
const fn edges(reference: &Reference) -> [(u32, bool); 4] {
    let area = reference.area;
    let marks = reference.absolute;
    [
        (area.first_column, marks.first.column),
        (area.first_row, marks.first.row),
        (area.last_column, marks.last.column),
        (area.last_row, marks.last.row),
    ]
}

/// `name` with each character in its lower case.
fn folded(name: &str) -> String {
    name.chars().flat_map(char::to_lowercase).collect()
}

/// The reference on `sheets` whose edges, each with its mark, are `edges`, in the order
/// [`edges`] gives them.
const fn from_edges(edges: [(u32, bool); 4], sheets: Sheets) -> Reference {
    let [
        (first_column, first_column_mark),
        (first_row, first_row_mark),
        (last_column, last_column_mark),
        (last_row, last_row_mark),
    ] = edges;
    Reference::new(
        Area::new(first_column, first_row, last_column, last_row),
        Absolute::new(
            Marks::new(first_column_mark, first_row_mark),
            Marks::new(last_column_mark, last_row_mark),
        ),
        sheets,
    )
}

/// The higher of the edges `kept` and `other`; `kept` when they are the same.
const fn higher(kept: (u32, bool), other: (u32, bool)) -> (u32, bool) {
    if other.0 > kept.0 { other } else { kept }
}

/// The lower of the edges `kept` and `other`; `kept` when they are the same.
const fn lower(kept: (u32, bool), other: (u32, bool)) -> (u32, bool) {
    if other.0 < kept.0 { other } else { kept }
}

/// What the reference operator `operator` does; `None` for an operator that takes no reference.
pub(super) fn operation(operator: Infix) -> Option<Operation> {
    match operator {
        Infix::Intersection => Some(|left, right, _own| intersection(left, right)),
        Infix::Range => Some(ranged),
        Infix::Union => Some(|left, right, _own| Ok(union(left, right))),
        Infix::Add
        | Infix::Concatenate
        | Infix::Divide
        | Infix::Equal
        | Infix::Greater
        | Infix::GreaterOrEqual
        | Infix::Less
        | Infix::LessOrEqual
        | Infix::Multiply
        | Infix::NotEqual
        | Infix::Power
        | Infix::Subtract => None,
    }
}

/// The cells of `worksheet` by row, then by column, placed as [`Book::of`] says, and the rows it
/// marks hidden.
fn placed(worksheet: Worksheet) -> (Rows, BTreeSet<u32>) {
    let mut rows = Rows::new();
    let mut hidden = BTreeSet::new();
    let mut row_number = 0_u32;
    for row in worksheet.sheet_data.row {
        row_number = row
            .r
            .as_deref()
            .and_then(row_index)
            .unwrap_or_else(|| row_number.saturating_add(1));
        if row.hidden.as_deref().and_then(boolean).unwrap_or(false) {
            hidden.insert(row_number);
        }
        let mut column = 0_u32;
        for found in row.cell {
            let place = found
                .r
                .as_deref()
                .map_or_else(|| Some(CellReference::new(column + 1, row_number)), cell);
            let Some(at) =
                place.filter(|at| at.column <= LAST_COLUMN && (1..=LAST_ROW).contains(&at.row))
            else {
                continue;
            };
            column = at.column;
            rows.entry(at.row)
                .or_default()
                .entry(at.column)
                .or_insert(found);
        }
    }
    (rows, hidden)
}

/// The sheets the prefix of `text` names in `book`, and the A1 reference or the name after the
/// prefix; no prefix, and a bare `!`, is [`Sheets::Own`]. A defined name's formula may write `!A1`
/// ([MS-OI29500] 3.2.3.1.4 lists `"!", A1-reference` and `"!", name`) without saying which sheet
/// it names: officekit takes the sheet of the cell that uses the name, as for a reference with no
/// prefix (section 18.17.2.3: "By default, a cell reference is understood to refer to one or more
/// cells in the current worksheet").
pub(super) fn prefixed<'text>(
    text: &'text str,
    book: &Book<'_>,
) -> Result<(Sheets, &'text str), ErrorValue> {
    if let Some(quoted) = text.strip_prefix('\'') {
        let (name, rest) = unquoted(quoted).ok_or(ErrorValue::Reference)?;
        let a1 = rest.strip_prefix('!').ok_or(ErrorValue::Reference)?;
        return Ok((sheets_named(&name, book)?, a1));
    }
    match text.split_once('!') {
        Some(("", a1)) => Ok((Sheets::Own, a1)),
        Some((prefix, a1)) => Ok((sheets_named(prefix, book)?, a1)),
        None => Ok((Sheets::Own, text)),
    }
}

/// The row or the column `text` starts with after `letter`, in either case: from 1 to `last`,
/// with whether it is absolute, `here` for the letter alone, and the text after it. `None` in place
/// of the edge when `text` does not start with the letter; `None` for an edge off the sheet.
fn r1c1_edge(text: &str, letter: char, here: u32, last: u32) -> Option<(Option<Edge>, &str)> {
    let Some(after) = text.strip_prefix([letter, letter.to_ascii_lowercase()]) else {
        return Some((None, text));
    };
    if let Some(bracketed) = after.strip_prefix('[') {
        let (offset, rest) = bracketed.split_once(']')?;
        let digits = offset.strip_prefix('-').unwrap_or(offset);
        if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let place = i64::from(here).checked_add(offset.parse::<i64>().ok()?)?;
        let edge = u32::try_from(place)
            .ok()
            .filter(|edge| (1..=last).contains(edge))?;
        return Some((Some((edge, false)), rest));
    }
    let end = after
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(after.len());
    let (digits, rest) = after.split_at(end);
    if digits.is_empty() {
        return Some((Some((here, false)), rest));
    }
    let number = digits
        .parse::<u32>()
        .ok()
        .filter(|number| (1..=last).contains(number))?;
    Some((Some((number, true)), rest))
}

/// The row and the column one R1C1-style reference writes for a formula in the cell `at`, each
/// `None` when it is not written; `None` for a text that is no such reference.
fn r1c1_edges(text: &str, at: CellReference) -> Option<Edges> {
    let (row, after_row) = r1c1_edge(text, 'R', at.row, LAST_ROW)?;
    let (column, rest) = r1c1_edge(after_row, 'C', at.column, LAST_COLUMN)?;
    (rest.is_empty() && (row.is_some() || column.is_some())).then_some((row, column))
}

/// The range operator on the areas of two operands: "Binary range operator, which takes two cell
/// reference (section 18.17.2.3) operands, and results in one reference to the cells inclusive
/// of, and between, those references" (section 18.17.2.2).
///
/// A union is a cell reference, so the result is the one rectangle that includes every area of
/// both operands: [`range`] folds over them in order, and areas on two different sheets give
/// `#VALUE!`.
fn ranged(
    left: &References,
    right: &References,
    own: Option<usize>,
) -> Result<References, ErrorValue> {
    let mut areas = left.areas.iter().chain(&right.areas);
    let first = *areas.next().ok_or(ErrorValue::Value)?;
    areas
        .try_fold(first, |spanned, area| range(&spanned, area, own))
        .map(References::from)
}

/// The row whose number is `text`, from 1 to [`LAST_ROW`].
fn row_index(text: &str) -> Option<u32> {
    text.trim()
        .parse::<u32>()
        .ok()
        .filter(|number| (1..=LAST_ROW).contains(number))
}

/// Whether `one` and `other` are the same name without regard to case.
pub(super) fn same_name(one: &str, other: &str) -> bool {
    one.chars()
        .flat_map(char::to_lowercase)
        .eq(other.chars().flat_map(char::to_lowercase))
}

/// Whether `one` and `other` name the same table column: the same name without regard to case
/// once the spaces at the ends of both are removed. Section 18.17.3 is silent on a column's name
/// with spaces at its ends, so this is the value Excel stores; the names of sheets, tables and
/// defined names are compared by [`same_name`] alone.
pub(super) fn same_column(one: &str, other: &str) -> bool {
    same_name(one.trim_matches(' '), other.trim_matches(' '))
}

/// The sheets `prefix`, a `work-sheet-prefix` without its apostrophes and its `!`, names in
/// `book`: another workbook's when it has a workbook in brackets, which no sheet's name may hold;
/// the sheets from one to the other for two names and `:`; else the sheet of that name.
fn sheets_named(prefix: &str, book: &Book<'_>) -> Result<Sheets, ErrorValue> {
    if prefix.contains('[') {
        return Ok(Sheets::External);
    }
    let index = |name: &str| book.sheet(name).ok_or(ErrorValue::Reference);
    match prefix.split_once(':') {
        Some((first, last)) => {
            let (start, end) = (index(first)?, index(last)?);
            Ok(if start == end {
                Sheets::One(start)
            } else {
                Sheets::Span(start.min(end), start.max(end))
            })
        }
        None => index(prefix).map(Sheets::One),
    }
}

/// The rows from `first` to `last`; `None` when they are none.
const fn span(first: u32, last: u32) -> Option<(u32, u32)> {
    if first <= last {
        Some((first, last))
    } else {
        None
    }
}

/// The tables the worksheet part `sheet` relates to, each read once.
fn tables_of(xlsx: &Xlsx, sheet: &PartName) -> Result<Vec<TableRange>, PackageError> {
    let package = xlsx.package();
    let mut tables = Vec::new();
    for related in package.related_by_type(Some(sheet), &table_definition::RELATIONSHIP_TYPE)? {
        let Target::Part(part) = related.target else {
            continue;
        };
        if !package.contains(&part) {
            continue;
        }
        let table: Table = table_definition::load(package, &part, xlsx.options())?;
        let count = |text: Option<&str>, absent: u32| {
            text.map_or(absent, |held| held.trim().parse().unwrap_or(absent))
        };
        let Some(range) = table.r#ref.as_deref().and_then(area) else {
            continue;
        };
        tables.push(TableRange {
            area: Area::new(
                range.first_column.min(range.last_column),
                range.first_row.min(range.last_row),
                range.first_column.max(range.last_column),
                range.first_row.max(range.last_row),
            ),
            columns: table
                .columns
                .table_column
                .iter()
                .map(|column| unescape(column.name.as_deref().unwrap_or_default()).into_owned())
                .collect(),
            display_name: unescape(table.display_name.as_deref().unwrap_or_default()).into_owned(),
            filter: table.autofilter_settings.as_deref().and_then(filter_area),
            header_rows: count(table.header_row_count.as_deref(), 1),
            totals_rows: count(table.totals_row_count.as_deref(), 0),
        });
    }
    Ok(tables)
}

/// The name in apostrophes whose opening one ends before `text`, two apostrophes read as one, and
/// the text after the closing one; `None` when no apostrophe closes it.
fn unquoted(text: &str) -> Option<(String, &str)> {
    let mut name = String::new();
    let mut rest = text;
    loop {
        let (part, after) = rest.split_once('\'')?;
        name.push_str(part);
        let Some(doubled) = after.strip_prefix('\'') else {
            return Some((name, after));
        };
        name.push('\'');
        rest = doubled;
    }
}

/// The smallest area that holds every cell of `rows`; `None` when it holds none.
fn used(rows: &Rows) -> Option<Area> {
    let (first_row, _first_cells) = rows.first_key_value()?;
    let (last_row, _last_cells) = rows.last_key_value()?;
    let first_column = rows
        .values()
        .filter_map(|cells| cells.first_key_value().map(|(column, _cell)| *column))
        .min()?;
    let last_column = rows
        .values()
        .filter_map(|cells| cells.last_key_value().map(|(column, _cell)| *column))
        .max()?;
    Some(Area::new(first_column, *first_row, last_column, *last_row))
}
