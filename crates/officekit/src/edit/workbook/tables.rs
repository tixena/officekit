//! The header cells of a table: a text written into one renames the table's column, in the table
//! and in every formula that names it.

use officekit_xml::element::{Element, Node};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::Target;

use super::cells::{Inputs, blocked, cells, contains, one};
use super::reference::{Sheet, worksheets};
use super::value::CellInput;
use super::{child_place, children_mut, sheet_children};
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::text::child_text;
use crate::edit::tree::{Loc, S, at, at_mut, attribute, is_named, locations, set_attribute};
use crate::parts::table_definition;
use crate::xlsx::Xlsx;
use crate::xlsx::formula::same_column;
use crate::xlsx::formula::shift::renamed_column;
use crate::xlsx::reference::{Area, area};
use crate::xlsx::value::{escape, unescape};

/// The elements of a table column that hold a formula.
const COLUMN_FORMULAS: [&str; 2] = ["calculatedColumnFormula", "totalsRowFormula"];

/// A table of a sheet.
struct Table {
    area: Area,
    /// The names of its columns, in order.
    columns: Vec<String>,
    /// The name a formula calls it by.
    name: String,
    part: PartName,
}

/// A column's new name, to write into the formulas that name it.
struct Rename<'names> {
    new: &'names str,
    old: &'names str,
    sheet: &'names Sheet,
    table: &'names Table,
}

impl Rename<'_> {
    /// Rewrite each formula of `part` that names the column: the elements `chosen` gives, each
    /// with whether it belongs to the table and what a refusal calls it.
    fn rewrite<P>(
        &self,
        session: &mut Session<Xlsx>,
        part: &PartName,
        chosen: P,
    ) -> Result<(), EditError>
    where
        P: Fn(&Element) -> Vec<(Loc, bool, String)>,
    {
        let root = &session.read(part)?.root;
        let mut changed = Vec::new();
        for (loc, own, shown) in chosen(root) {
            let Some(formula) = at(root, &loc) else {
                continue;
            };
            let text = child_text(formula);
            let written = renamed_column(&text, &self.table.name, own, self.old, self.new)
                .map_err(|error| EditError::Blocked {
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

    /// Rewrite the formulas of every sheet, of every table's columns and of the defined names.
    fn run(&self, session: &mut Session<Xlsx>) -> Result<(), EditError> {
        for sheet in worksheets(session)? {
            let is_own = sheet.part.folded() == self.sheet.part.folded();
            self.rewrite(session, &sheet.part, |root| {
                let Some(data) = child_place(root, "sheetData") else {
                    return Vec::new();
                };
                cells(root)
                    .filter_map(|(place, [row, column], held)| {
                        let index = held.children.iter().position(|node| {
                            matches!(node, Node::Element(formula)
                                if is_named(formula, S, "f") && may_name(formula))
                        })?;
                        Some((
                            vec![data, row, column, index],
                            is_own && contains(self.table.area, place),
                            sheet.shown(one(place)),
                        ))
                    })
                    .collect()
            })?;
            for part in table_parts(session, &sheet.part) {
                let own = part.folded() == self.table.part.folded();
                self.rewrite(session, &part, |root| {
                    picked(root, &COLUMN_FORMULAS)
                        .map(|(loc, _)| (loc, own, part.to_string()))
                        .collect()
                })?;
            }
        }
        let main = session.file().workbook_part().clone();
        self.rewrite(session, &main, |root| {
            picked(root, &["definedName"])
                .map(|(loc, element)| {
                    let name = attribute(element, "", "name").unwrap_or_default();
                    (loc, false, name.to_owned())
                })
                .collect()
        })
    }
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
        let Some(mut table) = read(session, &part)? else {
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
            Rename {
                new,
                old: &old,
                sheet,
                table: &table,
            }
            .run(session)?;
            name_column(&mut session.tree(&part)?.root, index, new);
            new.clone_into(&mut table.columns[index]);
        }
    }
    Ok(())
}

/// Whether `formula` may hold a structured reference: a formula names a column in brackets only.
fn may_name(formula: &Element) -> bool {
    child_text(formula).contains('[')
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

/// The elements under `root` named one of `locals` that may name a column, with their places.
fn picked<'tree>(
    root: &'tree Element,
    locals: &[&str],
) -> impl Iterator<Item = (Loc, &'tree Element)> {
    locations(root).into_iter().filter(|(_, element)| {
        locals.iter().any(|local| is_named(element, S, local)) && may_name(element)
    })
}

/// The table `part` holds; `None` for one with no header row or no range.
fn read(session: &mut Session<Xlsx>, part: &PartName) -> Result<Option<Table>, EditError> {
    let root = &session.read(part)?.root;
    let Some(range) = attribute(root, "", "ref").and_then(area) else {
        return Ok(None);
    };
    if attribute(root, "", "headerRowCount").is_some_and(|count| count.trim() == "0") {
        return Ok(None);
    }
    Ok(Some(Table {
        area: range,
        columns: sheet_children(root, "tableColumns")
            .filter(|column| is_named(column, S, "tableColumn"))
            .map(|column| unescape(attribute(column, "", "name").unwrap_or_default()).into_owned())
            .collect(),
        name: unescape(attribute(root, "", "displayName").unwrap_or_default()).into_owned(),
        part: part.clone(),
    }))
}

/// The parts of the tables of the sheet `sheet`.
fn table_parts(session: &Session<Xlsx>, sheet: &PartName) -> Vec<PartName> {
    let package = session.file().package();
    package
        .relationships_of(Some(sheet))
        .into_iter()
        .filter_map(Result::ok)
        .filter(|related| table_definition::RELATIONSHIP_TYPE.matches(&related.type_uri))
        .filter_map(|related| match related.target {
            Target::Part(part) if package.contains(&part) => Some(part),
            Target::Part(_) | Target::External(_) | _ => None,
        })
        .collect()
}
