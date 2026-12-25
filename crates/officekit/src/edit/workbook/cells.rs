//! The cells of a worksheet: found by their references, written, cleared, and what a write
//! changes or refuses around them.

use alloc::collections::{BTreeMap, BTreeSet};
use core::iter;
use core::mem::take;

use officekit_xml::element::{Attribute, Element, Node};
use officekit_xml::name::Namespace;
use officekit_xml::values::parse::boolean;

use super::reference::{CellRange, Sheet, area_text, find_sheet};
use super::strings::{StringRun, count_cells, shared_string};
use super::value::{CellInput, date_format, serial, wrapped_format};
use super::{child, child_place, children_mut, new_element, sheet_children, tables};
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::text::child_text;
use crate::edit::tree::{Loc, S, at_mut, attribute, is_named, mark, qname, set_attribute};
use crate::xlsx::Xlsx;
use crate::xlsx::formula::shift::moved_text;
use crate::xlsx::formula::{number_text, parse};
use crate::xlsx::number_format::DateSystem;
use crate::xlsx::reference::{Area, CellReference, LAST_COLUMN, LAST_ROW, area, cell};

/// A cell's row and column.
pub type Place = (u32, u32);

/// What each cell of an operation is given.
pub type Inputs<'input> = BTreeMap<Place, &'input CellInput>;

/// The runs of each text of an operation that has formatting.
pub type Runs = BTreeMap<Place, Vec<StringRun>>;

/// A cell found in a sheet: its row and column, the places of its row and of itself among their
/// parent's children, and its element.
type Found<'tree> = (Place, [usize; 2], &'tree Element);

/// The shared formula a group's next cell takes over.
struct Handoff {
    loc: Loc,
    range: String,
    text: String,
}

/// What the operation finds at a cell it writes.
#[derive(Default)]
struct Held {
    /// The cell's place in the part; `None` for one the sheet does not hold.
    loc: Option<Loc>,
    /// Whether it names a shared string.
    string: bool,
    /// The format it has, or that its row or its column gives a new cell.
    style: Option<u32>,
}

/// What a cell is to hold.
#[derive(Default)]
struct Written {
    formula: Option<String>,
    /// The attribute `t`.
    kind: Option<&'static str>,
    /// The attribute `s`; `None` keeps a cell's own.
    style: Option<u32>,
    value: Option<String>,
}

/// The cells an operation names.
struct Targets<'input> {
    /// The smallest area that holds them.
    area: Area,
    /// The cells named, when they are not every cell of the area.
    cells: Option<&'input Inputs<'input>>,
}

impl Targets<'_> {
    /// Whether every cell of `other` is one of the targets.
    fn covers(&self, other: Area) -> bool {
        let size = u64::from(other.last_row - other.first_row + 1)
            * u64::from(other.last_column - other.first_column + 1);
        contains(self.area, (other.first_row, other.first_column))
            && contains(self.area, (other.last_row, other.last_column))
            && self.cells.is_none_or(|named| {
                u64::try_from(inside(named, other).count()).is_ok_and(|count| count == size)
            })
    }

    /// Whether a cell of `other` is one of the targets.
    fn meets(&self, other: Area) -> bool {
        self.area.first_row <= other.last_row
            && other.first_row <= self.area.last_row
            && self.area.first_column <= other.last_column
            && other.first_column <= self.area.last_column
            && self
                .cells
                .is_none_or(|named| inside(named, other).next().is_some())
    }
}

/// The refusal of a write from the cell `at` of `sheet` that goes past the sheet's edge.
pub fn beyond(sheet: &Sheet, at: Area) -> EditError {
    blocked(
        sheet,
        at,
        "is too near the sheet's last row or column for the values",
    )
}

/// The refusal of `cells` of `sheet`, for `reason`.
pub fn blocked<T>(sheet: &Sheet, cells: Area, reason: T) -> EditError
where
    T: Into<String>,
{
    EditError::Blocked {
        range: sheet.shown(cells),
        reason: reason.into(),
    }
}

/// The cells of the worksheet `root`, in the file's order. A row or a cell with no `r` counts as
/// the one after the one before it; a cell whose `r` names no cell is passed over.
pub fn cells(root: &Element) -> impl Iterator<Item = Found<'_>> {
    rows(root).flat_map(|(row_place, number, row)| {
        let mut column = 0_u32;
        row.children
            .iter()
            .enumerate()
            .filter_map(move |(place, node)| {
                let held = named(node, "c")?;
                let at = attribute(held, "", "r").map_or_else(
                    || Some(CellReference::new(column.saturating_add(1), number)),
                    cell,
                )?;
                column = at.column;
                Some(((at.row, at.column), [row_place, place], held))
            })
    })
}

/// Remove the values and the formulas of `range`, keeping the formats.
pub fn clear(session: &mut Session<Xlsx>, range: &CellRange) -> Result<(), EditError> {
    let sheet = find_sheet(session, &range.sheet)?;
    let targets = Targets {
        area: range.area,
        cells: None,
    };
    let inputs: Inputs<'_> = cells(&session.read(&sheet.part)?.root)
        .filter(|(place, ..)| contains(range.area, *place))
        .map(|(place, ..)| (place, &CellInput::Clear))
        .collect();
    write(session, &sheet, &targets, &inputs, &Runs::new())
}

/// `cells`, grown to take in the cell at `place`.
fn grown(cells: Area, (row, column): Place) -> Area {
    Area::new(
        cells.first_column.min(column),
        cells.first_row.min(row),
        cells.last_column.max(column),
        cells.last_row.max(row),
    )
}

/// The cells of `inputs` that are in `cells`.
fn inside<'found>(
    inputs: &'found Inputs<'_>,
    cells: Area,
) -> impl Iterator<Item = (&'found Place, &'found CellInput)> {
    inputs
        .range((cells.first_row, 0)..=(cells.last_row, u32::MAX))
        .filter(move |(place, _)| contains(cells, **place))
        .map(|(place, input)| (place, *input))
}

/// The area of the one cell at `place`.
pub const fn one((row, column): Place) -> Area {
    Area::new(column, row, column, row)
}

/// Whether the cell at `place` is in `cells`.
pub const fn contains(cells: Area, (row, column): Place) -> bool {
    cells.first_row <= row
        && row <= cells.last_row
        && cells.first_column <= column
        && column <= cells.last_column
}

/// The one cell `at` names.
///
/// # Errors
///
/// [`EditError::Blocked`] when it names more than one.
pub fn one_cell(sheet: &Sheet, at: Area) -> Result<Place, EditError> {
    if (at.first_row, at.first_column) == (at.last_row, at.last_column) {
        Ok((at.first_row, at.first_column))
    } else {
        Err(blocked(sheet, at, "is not one cell"))
    }
}

/// Write each of `inputs` into its cell of `sheet`, a text that `runs` holds with its formatting.
pub fn place(
    session: &mut Session<Xlsx>,
    sheet: &Sheet,
    inputs: &Inputs<'_>,
    runs: &Runs,
) -> Result<(), EditError> {
    let Some(area) = inputs
        .keys()
        .map(|place| one(*place))
        .reduce(|whole, cell| grown(whole, (cell.first_row, cell.first_column)))
    else {
        return Ok(());
    };
    let targets = Targets {
        area,
        cells: Some(inputs),
    };
    write(session, sheet, &targets, inputs, runs)
}

/// Remove the cells of `range` from their rows.
pub fn remove(session: &mut Session<Xlsx>, range: &CellRange) -> Result<(), EditError> {
    clear(session, range)?;
    let sheet = find_sheet(session, &range.sheet)?;
    let root = &mut session.tree(&sheet.part)?.root;
    number_explicitly(root);
    for data in children_mut(root, "sheetData") {
        for row in children_mut(data, "row") {
            let before = row.children.len();
            row.children.retain(|node| {
                named(node, "c")
                    .and_then(|held| attribute(held, "", "r").and_then(cell))
                    .is_none_or(|at| !contains(range.area, (at.row, at.column)))
            });
            if row.children.len() != before {
                mark(row);
            }
        }
    }
    Ok(())
}

/// The area `values` reach from the one cell `at` of `sheet`; `None` when they reach no cell.
fn reach(sheet: &Sheet, at: Area, values: &[Vec<CellInput>]) -> Result<Option<Area>, EditError> {
    let (row, column) = one_cell(sheet, at)?;
    let widest = values.iter().map(Vec::len).max().unwrap_or(0);
    if widest == 0 {
        return Ok(None);
    }
    let last = |first: u32, count: usize, edge: u32| {
        u32::try_from(count)
            .ok()
            .and_then(|lines| first.checked_add(lines - 1))
            .filter(|line| *line <= edge)
            .ok_or_else(|| beyond(sheet, at))
    };
    Ok(Some(Area::new(
        column,
        row,
        last(column, widest, LAST_COLUMN)?,
        last(row, values.len(), LAST_ROW)?,
    )))
}

/// Write `values` into the cells from the one cell `at`, row by row.
pub fn set(
    session: &mut Session<Xlsx>,
    at: &CellRange,
    values: &[Vec<CellInput>],
) -> Result<(), EditError> {
    let sheet = find_sheet(session, &at.sheet)?;
    let Some(area) = reach(&sheet, at.area, values)? else {
        return Ok(());
    };
    let mut inputs = Inputs::new();
    for (row, line) in (at.area.first_row..).zip(values) {
        for (column, input) in (at.area.first_column..).zip(line) {
            inputs.insert((row, column), input);
        }
    }
    let targets = Targets {
        area,
        cells: Some(&inputs),
    };
    write(session, &sheet, &targets, &inputs, &Runs::new())
}

/// Give each row and cell of the worksheet `root` that has no `r` the one its place implies, so
/// that one put before it moves none.
pub fn number_explicitly(root: &mut Element) {
    let unnumbered: Vec<(usize, u32)> = rows(root)
        .filter(|(_, _, row)| attribute(row, "", "r").is_none())
        .map(|(place, number, _)| (place, number))
        .collect();
    let bare: Vec<([usize; 2], Place)> = cells(root)
        .filter(|(_, _, held)| attribute(held, "", "r").is_none())
        .map(|(place, loc, _)| (loc, place))
        .collect();
    let Some(data) = children_mut(root, "sheetData").next() else {
        return;
    };
    for (place, number) in unnumbered {
        if let Some(row) = at_mut(data, &[place]) {
            set_attribute(row, "", "", "r", &number.to_string());
        }
    }
    for (loc, place) in bare {
        if let Some(held) = at_mut(data, &loc) {
            set_attribute(held, "", "", "r", &area_text(one(place)));
        }
    }
}

/// What the cell at `place`, which holds `held`, is to hold for `input`, a text in `runs` when they
/// are given. The shared string or the cell format it needs is added.
fn prepared(
    session: &mut Session<Xlsx>,
    sheet: &Sheet,
    place: Place,
    (input, runs): (&CellInput, Option<&Vec<StringRun>>),
    held: &Held,
) -> Result<Written, EditError> {
    let refused = |reason: String| blocked(sheet, one(place), reason);
    let mut written = Written {
        style: held.style.filter(|_| held.loc.is_none()),
        ..Written::default()
    };
    match input {
        CellInput::Boolean(logical) => {
            written.kind = Some("b");
            written.value = Some(if *logical { "1" } else { "0" }.to_owned());
        }
        CellInput::Clear => {}
        CellInput::Date(date) => {
            let system = date_system(session)?;
            let (number, shown) = serial(date, system).ok_or_else(|| {
                refused(format!(
                    "cannot hold {:04}-{:02}-{:02}, which the workbook's date system does not count",
                    date.year, date.month, date.day
                ))
            })?;
            written.value = Some(number_text(number));
            if let Some(format) = date_format(session, held.style.unwrap_or(0), shown)? {
                written.style = Some(format);
            }
        }
        CellInput::Formula(text) => {
            let formula = text.trim_start_matches('=');
            parse(formula).map_err(|error| refused(format!("cannot hold `{formula}`: {error}")))?;
            written.formula = Some(formula.to_owned());
        }
        CellInput::Number(number) => {
            if !number.is_finite() {
                return Err(refused(format!("cannot hold {number}, which is no number")));
            }
            written.value = Some(number_text(*number));
        }
        CellInput::Text(text) => {
            let plain = [StringRun {
                text: text.clone(),
                ..StringRun::default()
            }];
            let given = runs.map_or(plain.as_slice(), Vec::as_slice);
            written.kind = Some("s");
            written.value = Some(shared_string(session, given)?.to_string());
            if text.contains('\n')
                && let Some(format) = wrapped_format(session, held.style.unwrap_or(0))?
            {
                written.style = Some(format);
            }
        }
    }
    Ok(written)
}

/// Refuse a value for a cell of a merged range other than its first.
fn check_merged(root: &Element, sheet: &Sheet, inputs: &Inputs<'_>) -> Result<(), EditError> {
    for merged in sheet_children(root, "mergeCells") {
        let Some(range) = attribute(merged, "", "ref").and_then(area) else {
            continue;
        };
        let hidden = inside(inputs, range).any(|(place, input)| {
            *place != (range.first_row, range.first_column) && *input != CellInput::Clear
        });
        if hidden {
            return Err(blocked(
                sheet,
                range,
                "is a merged range, and only its first cell takes a value",
            ));
        }
    }
    Ok(())
}

/// Refuse to change a part of the range of an array formula or of a data table.
fn check_ranges(root: &Element, sheet: &Sheet, targets: &Targets<'_>) -> Result<(), EditError> {
    for (place, _, held) in cells(root) {
        let Some(formula) = child(held, "f") else {
            continue;
        };
        let reason = match attribute(formula, "", "t") {
            Some("array") => "is the range of an array formula, which changes only as a whole",
            Some("dataTable") => "is the range of a data table, which changes only as a whole",
            _ => continue,
        };
        let range = attribute(formula, "", "ref")
            .and_then(area)
            .unwrap_or_else(|| one(place));
        if targets.meets(range) && !targets.covers(range) {
            return Err(blocked(sheet, range, reason));
        }
    }
    Ok(())
}

/// The workbook's date system, as the batch has left the workbook part.
fn date_system(session: &mut Session<Xlsx>) -> Result<DateSystem, EditError> {
    let main = session.file().workbook_part().clone();
    let class = session.class();
    let root = &session.read(&main)?.root;
    let date1904 = child(root, "workbookPr")
        .and_then(|properties| attribute(properties, "", "date1904"))
        .and_then(boolean)
        .unwrap_or(false);
    Ok(DateSystem::of(date1904, class))
}

/// Grow the sheet's `dimension`, when it states one, to take in the cells of `inputs` given a
/// value.
fn grow_dimension(root: &mut Element, inputs: &Inputs<'_>) {
    let Some(dimension) = children_mut(root, "dimension").next() else {
        return;
    };
    let Some(stated) = attribute(dimension, "", "ref").and_then(area) else {
        return;
    };
    let whole = inputs
        .iter()
        .filter(|(_, input)| ***input != CellInput::Clear)
        .fold(stated, |area, (place, _)| grown(area, *place));
    if whole != stated {
        set_attribute(dimension, "", "", "ref", &area_text(whole));
    }
}

/// The next cell of each shared group whose definition `inputs` overwrites, with the definition
/// moved to it.
fn handoffs(root: &Element, sheet: &Sheet, inputs: &Inputs<'_>) -> Result<Vec<Handoff>, EditError> {
    let Some(data) = child_place(root, "sheetData") else {
        return Ok(Vec::new());
    };
    let mut groups: BTreeMap<&str, BTreeMap<Place, ([usize; 2], &Element)>> = BTreeMap::new();
    for (place, loc, held) in cells(root) {
        if let Some(formula) = child(held, "f")
            && attribute(formula, "", "t") == Some("shared")
            && let Some(index) = attribute(formula, "", "si")
        {
            groups
                .entry(index)
                .or_default()
                .entry(place)
                .or_insert((loc, formula));
        }
    }
    let mut found = Vec::new();
    for members in groups.values() {
        let Some((from, text, stated)) = members.iter().find_map(|(place, (_, formula))| {
            let text = child_text(formula);
            (!text.is_empty()).then(|| (*place, text, attribute(formula, "", "ref")))
        }) else {
            continue;
        };
        if !inputs.contains_key(&from) {
            continue;
        }
        let left = || {
            members
                .iter()
                .filter(|(place, _)| !inputs.contains_key(*place))
        };
        let Some((next, (loc, _))) = left().next() else {
            continue;
        };
        let moved = moved_text(
            &text,
            i64::from(next.1) - i64::from(from.1),
            i64::from(next.0) - i64::from(from.0),
        )
        .map_err(|error| {
            blocked(
                sheet,
                one(from),
                format!("holds a shared formula that cannot be read: {error}"),
            )
        })?;
        let first_column = left().map(|(place, _)| place.1).min().unwrap_or(next.1);
        let last = left().fold(*next, |last, (place, _)| {
            (last.0.max(place.0), last.1.max(place.1))
        });
        let range = stated.and_then(area).map_or_else(
            || Area::new(first_column, next.0, last.1, last.0),
            |whole| {
                Area::new(
                    whole.first_column.max(first_column),
                    whole.first_row.max(next.0),
                    whole.last_column.max(last.1),
                    whole.last_row.max(last.0),
                )
            },
        );
        found.push(Handoff {
            loc: iter::once(data).chain(*loc).collect(),
            range: area_text(range),
            text: moved,
        });
    }
    Ok(found)
}

/// What the sheet holds at each cell of `inputs`.
fn held(root: &Element, inputs: &Inputs<'_>) -> BTreeMap<Place, Held> {
    let mut found: BTreeMap<Place, Held> = BTreeMap::new();
    let Some(data) = child_place(root, "sheetData") else {
        return found;
    };
    let index = |element: &Element, local: &str| {
        attribute(element, "", local).and_then(|text| text.trim().parse::<u32>().ok())
    };
    for (place, loc, element) in cells(root) {
        if inputs.contains_key(&place) {
            found.entry(place).or_insert_with(|| Held {
                loc: Some(iter::once(data).chain(loc).collect()),
                string: attribute(element, "", "t") == Some("s"),
                style: index(element, "s"),
            });
        }
    }
    let formatted: BTreeMap<u32, u32> = rows(root)
        .filter(|(_, _, row)| attribute(row, "", "customFormat").and_then(boolean) == Some(true))
        .map(|(_, number, row)| (number, index(row, "s").unwrap_or(0)))
        .collect();
    let columns: Vec<(u32, u32, u32)> = sheet_children(root, "cols")
        .filter_map(|column| {
            Some((
                index(column, "min")?,
                index(column, "max")?,
                index(column, "style").unwrap_or(0),
            ))
        })
        .collect();
    for place in inputs.keys() {
        found.entry(*place).or_insert_with(|| {
            let of_column = || {
                columns
                    .iter()
                    .find(|(first, last, _)| (*first..=*last).contains(&place.1))
                    .map(|(_, _, style)| *style)
            };
            Held {
                style: formatted
                    .get(&place.0)
                    .copied()
                    .or_else(of_column)
                    .filter(|style| *style != 0),
                ..Held::default()
            }
        });
    }
    found
}

/// Put the cells `added` into the worksheet `root`, each row's in the order of their columns, and
/// a row for each number it has none of.
fn insert(root: &mut Element, mut added: BTreeMap<u32, Vec<(u32, Element)>>) {
    number_explicitly(root);
    let Some(data) = children_mut(root, "sheetData").next() else {
        return;
    };
    let prefix = data.name.prefix.to_string();
    for node in &mut data.children {
        if let Node::Element(row) = node
            && is_named(row, S, "row")
            && let Some(new) = number_of(row).and_then(|number| added.remove(&number))
        {
            if attribute(row, "", "spans")
                .is_some_and(|spans| new.iter().any(|(column, _)| !in_spans(spans, *column)))
            {
                drop_attributes(row, &["spans"]);
            }
            merge(&mut row.children, new, |held| {
                attribute(held, "", "r").and_then(cell).map(|at| at.column)
            });
        }
    }
    let fresh = added
        .into_iter()
        .map(|(number, new)| {
            let mut row = new_element(&prefix, "row");
            set_attribute(&mut row, "", "", "r", &number.to_string());
            row.children
                .extend(new.into_iter().map(|(_, held)| Node::Element(held)));
            (number, row)
        })
        .collect();
    merge(&mut data.children, fresh, number_of);
}

/// Whether one of the spans of columns `spans` states, as `1:3 5:8`, holds `column`.
fn in_spans(spans: &str, column: u32) -> bool {
    spans.split_whitespace().any(|span| {
        span.split_once(':')
            .and_then(|(first, last)| Some(first.parse::<u32>().ok()?..=last.parse::<u32>().ok()?))
            .is_some_and(|held| held.contains(&column))
    })
}

/// Put each of `added`, in the order of their numbers, before the first of `children` whose number
/// is higher; the rest go after the last child that has one.
fn merge<N>(children: &mut Vec<Node>, added: Vec<(u32, Element)>, number: N)
where
    N: Fn(&Element) -> Option<u32>,
{
    let of = |node: &Node| {
        if let Node::Element(element) = node {
            number(element)
        } else {
            None
        }
    };
    let end = children
        .iter()
        .rposition(|node| of(node).is_some())
        .map_or(0, |last| last + 1);
    let mut incoming = added.into_iter().peekable();
    let mut merged = Vec::with_capacity(children.len() + incoming.len());
    for (place, node) in take(children).into_iter().enumerate() {
        let before = if place < end {
            of(&node)
        } else {
            Some(u32::MAX)
        };
        if let Some(limit) = before {
            while let Some((_, element)) = incoming.next_if(|(line, _)| *line < limit) {
                merged.push(Node::Element(element));
            }
        }
        merged.push(node);
    }
    merged.extend(incoming.map(|(_, element)| Node::Element(element)));
    *children = merged;
}

/// `node` when it is the element `local` of a sheet.
fn named<'tree>(node: &'tree Node, local: &str) -> Option<&'tree Element> {
    if let Node::Element(element) = node
        && is_named(element, S, local)
    {
        Some(element)
    } else {
        None
    }
}

/// The `r` of a row.
fn number_of(row: &Element) -> Option<u32> {
    attribute(row, "", "r")?.trim().parse().ok()
}

/// Put `written` into the cell `held` in place of what it holds, and mark it.
fn put(held: &mut Element, written: Written) {
    let prefix = held.name.prefix.to_string();
    held.children.retain(|node| {
        !["f", "v", "is"]
            .iter()
            .any(|local| named(node, local).is_some())
    });
    drop_attributes(held, &["t", "cm", "vm"]);
    if let Some(style) = written.style {
        set_attribute(held, "", "", "s", &style.to_string());
    }
    if let Some(kind) = written.kind {
        set_attribute(held, "", "", "t", kind);
    }
    let texts = [("f", written.formula), ("v", written.value)];
    let content = texts.into_iter().filter_map(|(local, text)| {
        let mut element = new_element(&prefix, local);
        element.children.push(Node::Text(text?));
        Some(Node::Element(element))
    });
    held.children.splice(0..0, content);
    mark(held);
}

/// Remove the attributes `locals` of no namespace.
pub fn drop_attributes(element: &mut Element, locals: &[&str]) {
    element.attributes.retain(|found| {
        found.name.namespace != Namespace::None || !locals.contains(&&*found.name.local)
    });
}

/// The rows of the worksheet `root`, each with its place in `sheetData` and its number.
fn rows(root: &Element) -> impl Iterator<Item = (usize, u32, &Element)> {
    let mut number = 0_u32;
    child(root, "sheetData")
        .into_iter()
        .flat_map(|data| data.children.iter().enumerate())
        .filter_map(move |(place, node)| {
            let row = named(node, "row")?;
            number = number_of(row).unwrap_or_else(|| number.saturating_add(1));
            Some((place, number, row))
        })
}

/// Give the shared formula at `handoff`'s cell its text and its range.
fn take_over(root: &mut Element, handoff: Handoff) {
    let Some(formula) = at_mut(root, &handoff.loc).and_then(|held| children_mut(held, "f").next())
    else {
        return;
    };
    drop_attributes(formula, &["ref"]);
    let place = formula
        .attributes
        .iter()
        .position(|found| &*found.name.local == "si")
        .unwrap_or(formula.attributes.len());
    formula
        .attributes
        .insert(place, Attribute::new(qname("", "ref", ""), handoff.range));
    formula.children = vec![Node::Text(handoff.text)];
}

/// Give each cell of `inputs`, the cells of `targets`, what it is to hold, a text that `runs` holds
/// with its formatting.
fn write(
    session: &mut Session<Xlsx>,
    sheet: &Sheet,
    targets: &Targets<'_>,
    inputs: &Inputs<'_>,
    runs: &Runs,
) -> Result<(), EditError> {
    let root = &session.read(&sheet.part)?.root;
    if child(root, "sheetData").is_none() {
        return Err(blocked(
            sheet,
            targets.area,
            "is on a sheet with no `sheetData`",
        ));
    }
    check_merged(root, sheet, inputs)?;
    check_ranges(root, sheet, targets)?;
    tables::write_headers(session, sheet, inputs)?;
    tables::fill_insert_rows(session, sheet, inputs)?;
    let current = &session.read(&sheet.part)?.root;
    let passed = handoffs(current, sheet, inputs)?;
    let mut found = held(current, inputs);
    let mut present = Vec::new();
    let mut added: BTreeMap<u32, Vec<(u32, Written)>> = BTreeMap::new();
    let (mut strings, mut dropped) = (0_usize, 0_usize);
    for (&place, input) in inputs {
        let own = found.remove(&place).unwrap_or_default();
        if own.loc.is_none() && **input == CellInput::Clear {
            continue;
        }
        let written = prepared(session, sheet, place, (*input, runs.get(&place)), &own)?;
        strings += usize::from(written.kind == Some("s"));
        dropped += usize::from(own.string);
        if let Some(loc) = own.loc {
            present.push((loc, written));
        } else {
            added.entry(place.0).or_default().push((place.1, written));
        }
    }
    count_cells(session, strings, dropped)?;
    let tree = &mut session.tree(&sheet.part)?.root;
    for handoff in passed {
        take_over(tree, handoff);
    }
    for (loc, written) in present {
        if let Some(element) = at_mut(tree, &loc) {
            put(element, written);
        }
    }
    if !added.is_empty() {
        let prefix = tree.name.prefix.to_string();
        let new = added
            .into_iter()
            .map(|(row, line)| {
                let elements = line
                    .into_iter()
                    .map(|(column, written)| {
                        let mut element = new_element(&prefix, "c");
                        let name = area_text(one((row, column)));
                        set_attribute(&mut element, "", "", "r", &name);
                        put(&mut element, written);
                        (column, element)
                    })
                    .collect();
                (row, elements)
            })
            .collect();
        insert(tree, new);
    }
    grow_dimension(tree, inputs);
    Ok(())
}

/// The cells of the worksheet `root` that hold a formula.
pub fn formula_cells(root: &Element) -> BTreeSet<Place> {
    cells(root)
        .filter(|(_, _, held)| child(held, "f").is_some())
        .map(|(place, ..)| place)
        .collect()
}
