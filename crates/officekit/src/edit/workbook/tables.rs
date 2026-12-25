//! What a write into the cells of a table changes in it: a text written into a header cell renames
//! the table's column, in the table and in every formula that names it, and a value written into the
//! one empty row of a table with no data makes it a data row.

use officekit_xml::element::{Element, Node};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::values::parse::boolean;

use super::cells::{Inputs, blocked, cells, contains, drop_attributes, one};
use super::reference::{Sheet, worksheets};
use super::value::CellInput;
use super::{child_place, children_mut, related_parts, sheet_children};
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::text::child_text;
use crate::edit::tree::{Loc, S, at, at_mut, attribute, is_named, locations, mark, set_attribute};
use crate::parts::table_definition;
use crate::xlsx::Xlsx;
use crate::xlsx::formula::shift::renamed_column;
use crate::xlsx::formula::{ParseError, same_column};
use crate::xlsx::reference::{Area, area};
use crate::xlsx::value::{escape, unescape};

/// The elements of a table column that hold a formula.
pub const COLUMN_FORMULAS: [&str; 2] = ["calculatedColumnFormula", "totalsRowFormula"];

/// A table of a sheet.
pub struct Table {
    pub area: Area,
    /// The names of its columns, in order.
    pub columns: Vec<String>,
    /// How many of its first rows are headers.
    pub header_rows: u32,
    /// The name a formula calls it by.
    pub name: String,
    pub part: PartName,
    /// How many of its last rows are totals.
    pub totals_rows: u32,
}

impl Table {
    /// Its first and its last data row; the last is before the first when it has none.
    pub const fn data_rows(&self) -> (u32, u32) {
        (
            self.area.first_row.saturating_add(self.header_rows),
            self.area.last_row.saturating_sub(self.totals_rows),
        )
    }
}

/// Remove `insertRow`, which says that a table's one row is empty, from each table of `sheet` that
/// `inputs` gives a value in its data rows.
pub fn fill_insert_rows(
    session: &mut Session<Xlsx>,
    sheet: &Sheet,
    inputs: &Inputs<'_>,
) -> Result<(), EditError> {
    for part in table_parts(session, &sheet.part) {
        let is_empty = attribute(&session.read(&part)?.root, "", "insertRow").and_then(boolean);
        if is_empty != Some(true) {
            continue;
        }
        let Some(table) = read(session, &part)? else {
            continue;
        };
        let (first_row, last_row) = table.data_rows();
        let rows = Area {
            first_row,
            last_row,
            ..table.area
        };
        if inputs
            .iter()
            .any(|(place, input)| **input != CellInput::Clear && contains(rows, *place))
        {
            let root = &mut session.tree(&part)?.root;
            drop_attributes(root, &["insertRow"]);
            mark(root);
        }
    }
    Ok(())
}

/// Rename the table column of each header cell `inputs` gives a text.
///
/// # Errors
///
/// [`EditError::Blocked`], naming the table, for a header cell given anything but a text or the
/// name of another of the table's columns; and for a formula that may name the column and cannot
/// be read.
pub fn write_headers(
    session: &mut Session<Xlsx>,
    sheet: &Sheet,
    inputs: &Inputs<'_>,
) -> Result<(), EditError> {
    for part in table_parts(session, &sheet.part) {
        let Some(mut table) = read(session, &part)?.filter(|table| table.header_rows > 0) else {
            continue;
        };
        let row = table.area.first_row;
        for (&place, input) in
            inputs.range((row, table.area.first_column)..=(row, table.area.last_column))
        {
            let refused = |reason: &str| {
                blocked(
                    sheet,
                    one(place),
                    format!("is a header of the table `{}`, {reason}", table.name),
                )
            };
            let CellInput::Text(new) = *input else {
                return Err(refused("which takes text only"));
            };
            if new.trim().is_empty() {
                return Err(refused("which takes a text that is not empty"));
            }
            let index = usize::try_from(place.1 - table.area.first_column).unwrap_or(usize::MAX);
            let Some(old) = table.columns.get(index).cloned() else {
                continue;
            };
            if old == *new {
                continue;
            }
            if table
                .columns
                .iter()
                .enumerate()
                .any(|(other, name)| other != index && same_column(name, new))
            {
                return Err(refused(&format!("which has another column `{new}`")));
            }
            rewrite_formulas(
                session,
                &sheet.part,
                &table,
                may_name_column,
                |text, own| renamed_column(text, &table.name, own, &old, new),
            )?;
            name_column(&mut session.tree(&part)?.root, index, new);
            new.clone_into(&mut table.columns[index]);
        }
    }
    Ok(())
}

/// Whether the formula `text` may name a table's column, which stands in brackets only.
pub fn may_name_column(text: &str) -> bool {
    text.contains('[')
}

/// Name the column at `index` of the table `root`.
fn name_column(root: &mut Element, index: usize, name: &str) {
    let column = children_mut(root, "tableColumns")
        .next()
        .and_then(|columns| children_mut(columns, "tableColumn").nth(index));
    if let Some(found) = column {
        // An attribute's line break is escaped as `ST_Xstring` escapes a character.
        let written = escape(name)
            .replace('\r', "_x000d_")
            .replace('\n', "_x000a_");
        set_attribute(found, "", "", "name", &written);
    }
}

/// The elements under `root` named one of `locals` whose formula `is_read` picks, with their places.
fn picked<'tree>(
    root: &'tree Element,
    locals: &[&str],
    is_read: fn(&str) -> bool,
) -> impl Iterator<Item = (Loc, &'tree Element)> {
    locations(root).into_iter().filter(move |(_, element)| {
        locals.iter().any(|local| is_named(element, S, local)) && is_read(&child_text(element))
    })
}

/// The table `part` holds; `None` for one with no range.
pub fn read(session: &mut Session<Xlsx>, part: &PartName) -> Result<Option<Table>, EditError> {
    let root = &session.read(part)?.root;
    let Some(range) = attribute(root, "", "ref").and_then(area) else {
        return Ok(None);
    };
    let rows = |local: &str, absent: u32| {
        attribute(root, "", local)
            .and_then(|count| count.trim().parse().ok())
            .unwrap_or(absent)
    };
    Ok(Some(Table {
        area: range,
        columns: sheet_children(root, "tableColumns")
            .filter(|column| is_named(column, S, "tableColumn"))
            .map(|column| unescape(attribute(column, "", "name").unwrap_or_default()).into_owned())
            .collect(),
        header_rows: rows("headerRowCount", 1),
        name: unescape(attribute(root, "", "displayName").unwrap_or_default()).into_owned(),
        part: part.clone(),
        totals_rows: rows("totalsRowCount", 0),
    }))
}

/// Give each formula of `part` that `chosen` picks the text `rewritten` makes of it and of
/// whether it belongs to the table: the elements `chosen` gives, each with that and with what a
/// refusal calls it.
fn rewrite<P, R>(
    session: &mut Session<Xlsx>,
    part: &PartName,
    chosen: P,
    rewritten: &R,
) -> Result<(), EditError>
where
    P: Fn(&Element) -> Vec<(Loc, bool, String)>,
    R: Fn(&str, bool) -> Result<String, ParseError>,
{
    let root = &session.read(part)?.root;
    let mut changed = Vec::new();
    for (loc, own, shown) in chosen(root) {
        let Some(formula) = at(root, &loc) else {
            continue;
        };
        let text = child_text(formula);
        let written = rewritten(&text, own).map_err(|error| EditError::Blocked {
            range: shown,
            reason: format!("holds a formula that cannot be read: {error}"),
        })?;
        if written != text {
            changed.push((loc, written));
        }
    }
    if changed.is_empty() {
        return Ok(());
    }
    let tree = &mut session.tree(part)?.root;
    for (loc, text) in changed {
        if let Some(formula) = at_mut(tree, &loc) {
            formula.children = vec![Node::Text(text)];
        }
    }
    Ok(())
}

/// Rewrite with `rewritten` the formulas `is_read` picks, for `table`, which stands on the sheet
/// `part`: those of every sheet's cells, of every table's columns and of the defined names.
/// `rewritten` takes a formula and whether it belongs to the table.
///
/// # Errors
///
/// [`EditError::Blocked`], naming the place of a formula that cannot be read.
pub fn rewrite_formulas<R>(
    session: &mut Session<Xlsx>,
    part: &PartName,
    table: &Table,
    is_read: fn(&str) -> bool,
    rewritten: R,
) -> Result<(), EditError>
where
    R: Fn(&str, bool) -> Result<String, ParseError>,
{
    for sheet in worksheets(session)? {
        let is_own = sheet.part.folded() == part.folded();
        let of_cells = |root: &Element| {
            let Some(data) = child_place(root, "sheetData") else {
                return Vec::new();
            };
            cells(root)
                .filter_map(|(place, [row, column], held)| {
                    let index = held.children.iter().position(|node| {
                        matches!(node, Node::Element(formula)
                            if is_named(formula, S, "f") && is_read(&child_text(formula)))
                    })?;
                    Some((
                        vec![data, row, column, index],
                        is_own && contains(table.area, place),
                        sheet.shown(one(place)),
                    ))
                })
                .collect()
        };
        rewrite(session, &sheet.part, of_cells, &rewritten)?;
        for other in table_parts(session, &sheet.part) {
            let own = other.folded() == table.part.folded();
            let of_columns = |root: &Element| {
                picked(root, &COLUMN_FORMULAS, is_read)
                    .map(|(loc, _)| (loc, own, other.to_string()))
                    .collect()
            };
            rewrite(session, &other, of_columns, &rewritten)?;
        }
    }
    let main = session.file().workbook_part().clone();
    let of_names = |root: &Element| {
        picked(root, &["definedName"], is_read)
            .map(|(loc, element)| {
                let name = attribute(element, "", "name").unwrap_or_default();
                (loc, false, name.to_owned())
            })
            .collect()
    };
    rewrite(session, &main, of_names, &rewritten)
}

/// The parts of the tables of the sheet `sheet`.
pub fn table_parts(session: &Session<Xlsx>, sheet: &PartName) -> Vec<PartName> {
    related_parts(session, sheet, &table_definition::RELATIONSHIP_TYPE)
}
