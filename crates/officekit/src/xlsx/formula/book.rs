//! A workbook as its formulas see it, and what a reference and a name stand for in it (ECMA-376
//! Part 1, sections 18.17.2.3, 18.17.2.5 and 18.2.5).

#[cfg(test)]
mod tests;

use alloc::collections::BTreeMap;

use officekit_markup::spreadsheet::{Cell, DefinedName, Workbook, Worksheet};
use officekit_xml::packaging::error::PackageError;
use officekit_xml::values::parse::boolean;

use super::parse::{ErrorValue, Expression, Infix, ParseError, parse_defined_name};
use crate::parts::worksheet;
use crate::xlsx::Xlsx;
use crate::xlsx::number_format::DateSystem;
use crate::xlsx::reference::{
    Absolute, Area, CellReference, LAST_COLUMN, LAST_ROW, Marks, cell, marked_area,
};
use crate::xlsx::sheets::{self, SheetEntry, SheetKind};
use crate::xlsx::value::SharedStrings;

/// What a reference operator does with the areas of its two operands.
type Operation = fn(&References, &References) -> Result<References, ErrorValue>;

/// The cells of a sheet by row, then by column.
type Rows = BTreeMap<u32, BTreeMap<u32, Cell>>;

/// A view of a workbook as its formulas see it: every sheet's cells by row and column, the
/// sheets' names, the defined names, the shared strings and the date system.
///
/// [`Book::of`] builds it once from an [`Xlsx`]. It gives each cell as the typed tree holds it and
/// works out no value. A sheet is known by its index in the workbook's sheet list, in the list's
/// order, an entry whose part the package lacks passed over as [`Xlsx::sheets`] does.
#[derive(Debug)]
#[non_exhaustive]
pub struct Book<'xlsx> {
    date_system: DateSystem,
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
    name: String,
    /// The index of the sheet's element in the sheet list, the number `localSheetId` holds.
    position: u32,
    rows: Rows,
    /// The smallest area that holds every cell; `None` for a sheet with no cell.
    used: Option<Area>,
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
    /// A structured reference to a table's columns (`Table1[Amount]`) is no defined name: its text
    /// gives `None`, and [`references`] gives `None` for its tree.
    #[must_use = "this only returns the value"]
    pub fn name(&self, name: &str, sheet: usize) -> Option<&Defined> {
        let found = self.names.get(&folded(name))?;
        found
            .iter()
            .find(|defined| defined.sheet == Some(sheet))
            .or_else(|| found.iter().find(|defined| defined.sheet.is_none()))
    }

    /// The view of `xlsx`: each worksheet loaded once and its cells indexed by row and column, the
    /// sheets' names, the defined names each read once, the shared strings and the date system.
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
        Ok(Self {
            date_system: xlsx.date_system()?,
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
        let rows = if entry.kind == SheetKind::Worksheet {
            placed(worksheet::load(
                xlsx.package(),
                &entry.part,
                xlsx.options(),
            )?)
        } else {
            Rows::new()
        };
        let area = used(&rows);
        Ok(Self {
            name: entry.name,
            position: entry.position,
            rows,
            used: area,
        })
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
/// `#VALUE!` for two references on different sheets otherwise: "A cell reference designates one
/// or more cells on the same worksheet" (section 18.17.2.3), and "It the semantics of an operator
/// having a given operand are not specified by ECMA-376, the result is #VALUE!" (section
/// 18.17.2.2).
pub fn range(left: &Reference, right: &Reference) -> Result<Reference, ErrorValue> {
    let sheets = if left.sheets == right.sheets || right.sheets == Sheets::Own {
        left.sheets
    } else {
        return Err(ErrorValue::Value);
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

/// The areas the reference expression `expression` stands for in `book`: a `cell-reference`, or
/// two such expressions joined by the range, union or intersection operator.
///
/// `None` for every other expression, which the evaluator works out: a name, a call, a constant,
/// another operator. A structured reference to a table's columns (`Table1[Amount]`,
/// [`Expression::StructuredReference`]) gives `None` too: section 18.17.2.3's grammar has no such
/// reference, and a later task resolves it with the workbook's tables.
///
/// The `Err` is the error value of [`resolve`] for a reference, of [`range`] and [`intersection`]
/// for an operator, and `#VALUE!` for the range operator on a union, whose meaning section
/// 18.17.2.2 does not give.
#[must_use = "this only returns the value"]
pub fn references(
    expression: &Expression,
    book: &Book<'_>,
) -> Option<Result<References, ErrorValue>> {
    match expression {
        Expression::Reference(text) => Some(resolve(text, book).map(References::from)),
        Expression::Infix {
            left,
            operator,
            right,
        } => {
            let operate = operation(*operator)?;
            let first = references(left, book)?;
            let second = references(right, book)?;
            Some(first.and_then(|one| {
                let other = second?;
                operate(&one, &other)
            }))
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
        Expression::StructuredReference {
            items: _items,
            table: _table,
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
/// A structured reference is no `cell-reference`: [`references`] gives `None` for one.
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
fn operation(operator: Infix) -> Option<Operation> {
    match operator {
        Infix::Intersection => Some(intersection),
        Infix::Range => Some(ranged),
        Infix::Union => Some(|left, right| Ok(union(left, right))),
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

/// The cells of `worksheet` by row, then by column, placed as [`Book::of`] says.
fn placed(worksheet: Worksheet) -> Rows {
    let mut rows = Rows::new();
    let mut row_number = 0_u32;
    for row in worksheet.sheet_data.row {
        row_number = row
            .r
            .as_deref()
            .and_then(row_index)
            .unwrap_or_else(|| row_number.saturating_add(1));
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
    rows
}

/// The sheets the prefix of `text` names in `book`, and the A1 reference after the prefix; no
/// prefix is [`Sheets::Own`].
fn prefixed<'text>(text: &'text str, book: &Book<'_>) -> Result<(Sheets, &'text str), ErrorValue> {
    if let Some(quoted) = text.strip_prefix('\'') {
        let (name, rest) = unquoted(quoted).ok_or(ErrorValue::Reference)?;
        let a1 = rest.strip_prefix('!').ok_or(ErrorValue::Reference)?;
        return Ok((sheets_named(&name, book)?, a1));
    }
    match text.split_once('!') {
        Some((prefix, a1)) => Ok((sheets_named(prefix, book)?, a1)),
        None => Ok((Sheets::Own, text)),
    }
}

/// The range operator on the areas of two operands, each one area.
fn ranged(left: &References, right: &References) -> Result<References, ErrorValue> {
    let ([one], [other]) = (left.areas.as_slice(), right.areas.as_slice()) else {
        return Err(ErrorValue::Value);
    };
    range(one, other).map(References::from)
}

/// The row whose number is `text`, from 1 to [`LAST_ROW`].
fn row_index(text: &str) -> Option<u32> {
    text.trim()
        .parse::<u32>()
        .ok()
        .filter(|number| (1..=LAST_ROW).contains(number))
}

/// Whether `one` and `other` are the same name without regard to case.
fn same_name(one: &str, other: &str) -> bool {
    one.chars()
        .flat_map(char::to_lowercase)
        .eq(other.chars().flat_map(char::to_lowercase))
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
