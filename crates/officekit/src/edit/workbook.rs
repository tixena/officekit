//! The workbook editor: write the cells of a workbook by their references, insert and delete its rows
//! and columns, add, rename, move and delete its sheets, and change any of its elements, with every
//! change accepted only when it adds no finding of the validator.
//!
//! A [`WorkbookEditor`] opens any [`Xlsx`] and applies batches of [`WorkbookOperation`]s as the
//! Word [`Editor`](super::Editor) does. A cell is named by its sheet and its A1 reference, a
//! [`CellRange`], and takes a [`CellInput`]. A finished batch recalculates the workbook, and asks
//! the application to calculate it on opening when a formula is left that officekit does not work
//! out.
//!
//! ```rust
//! # #[cfg(feature = "transitional")]
//! # fn main() -> Result<(), Box<dyn core::error::Error>> {
//! use officekit::edit::{WorkbookEditor, WorkbookOperation};
//! use officekit::parts::{kinds::SpreadsheetKind, worksheet};
//! use officekit::validation::validator::Validator;
//! use officekit::xlsx::Xlsx;
//! use officekit_xml::name::OfficeVersion;
//! use officekit_xml::packaging::part_name::PartName;
//! use officekit_xml::ready::ready_now;
//! use os_shim::mock::MemorySystem;
//!
//! let xlsx = Xlsx::new(SpreadsheetKind::Workbook)?;
//! let mut editor = WorkbookEditor::open(xlsx, Validator::new(OfficeVersion::Microsoft365), false);
//! let batch = WorkbookOperation::batch_from_json(&serde_json::json!([
//!     {"op": "set_cells", "at": "Sheet1!A1", "values": [["Net 30", 2, {"formula": "B1*2"}]]},
//! ]))?;
//! let applied = ready_now(editor.apply(&MemorySystem::new(), &batch, false))
//!     .map_err(|refused| format!("{refused:?}"))?;
//! assert_eq!(
//!     applied.changed[2].to_string(),
//!     "/xl/worksheets/sheet1.xml /worksheet[1]/sheetData[1]/row[1]/c[3]"
//! );
//!
//! let xlsx = editor.into_xlsx();
//! let part = PartName::new("/xl/worksheets/sheet1.xml")?;
//! let sheet = worksheet::load(xlsx.package(), &part, xlsx.options())?;
//! let c1 = sheet.sheet_data.row[0].cell[2].value.as_deref();
//! assert_eq!(c1.map(|stored| &*stored.value), Some("4"));
//! # Ok(())
//! # }
//! # #[cfg(not(feature = "transitional"))]
//! # fn main() {}
//! ```

mod cells;
mod lines;
mod reference;
mod sheets;
mod strings;
mod tables;
#[cfg(test)]
mod tests;
mod value;

pub use reference::CellRange;
pub use value::CellInput;

use alloc::collections::BTreeSet;
use core::future;
use core::task::Poll;
use std::time::SystemTime;

use officekit_xml::element::{Element, Node};
use officekit_xml::packaging::error::PackageError;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelationshipType, Target};
use officekit_xml::parse::parse;
use os_shim::System;
use serde_json::Value;

use super::gate::Gate;
use super::operation::ElementOperation;
use super::session::Session;
use super::tree::{S, is_named, qname};
use super::{Applied, EditError, NoMarkdown, Refused};
use crate::validation::error::ValidationError;
use crate::validation::validator::Validator;
use crate::xlsx::Xlsx;
use crate::xlsx::formula::Given;
use crate::xlsx::formula::shift::{Axis, Edit};
use crate::xlsx::reference::{Area, area};
use crate::xlsx::sheets::SheetKind;

/// A workbook open for editing.
#[derive(Debug)]
pub struct WorkbookEditor<M = NoMarkdown> {
    gate: Gate<Xlsx>,
    markdown: M,
}

/// One change of a workbook's batch.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum WorkbookOperation {
    /// Add an empty worksheet.
    AddSheet {
        /// The sheet it goes after; `None` puts it first.
        after: Option<String>,
        /// The new sheet's name.
        name: String,
    },
    /// Insert or delete rows or columns, moving every reference to the cells that move.
    ChangeLines {
        /// Whether rows or columns are inserted or deleted.
        axis: Axis,
        /// The lines inserted or deleted.
        edit: Edit,
        /// The worksheet's name.
        sheet: String,
    },
    /// Remove the values and the formulas of a range, keeping its cells' formats.
    ClearCells {
        /// The cells.
        range: CellRange,
    },
    /// Delete a sheet and the parts only it relates. Refused while anything outside it names it.
    DeleteSheet {
        /// The sheet's name.
        sheet: String,
    },
    /// Insert, replace, delete or move an element of any part.
    Element(ElementOperation),
    /// Move a sheet in the workbook's order.
    MoveSheet {
        /// The sheet it goes after; `None` puts it first.
        after: Option<String>,
        /// The sheet's name.
        sheet: String,
    },
    /// Rename a sheet, and give every reference to it the new name.
    RenameSheet {
        /// The new name.
        name: String,
        /// The sheet's name before.
        sheet: String,
    },
    /// Write values into the cells from one cell on, row by row.
    SetCells {
        /// The cell the first value goes into.
        at: CellRange,
        /// The rows of values.
        values: Vec<Vec<CellInput>>,
    },
}

impl WorkbookEditor<NoMarkdown> {
    /// The editor over `xlsx`, holding the findings `validator` reports on it as it is.
    #[must_use = "this only builds the value"]
    pub fn open(xlsx: Xlsx, validator: Validator, fail_on_warnings: bool) -> Self {
        Self {
            gate: Gate::open(xlsx, validator, fail_on_warnings),
            markdown: NoMarkdown,
        }
    }
}

impl<M> WorkbookEditor<M> {
    /// Apply `batch` to a copy of the workbook, recalculate it, validate the copy once, and keep
    /// it when it adds no finding, unless `dry_run`. Operations apply in order, each addressing the
    /// workbook as the ones before it left it. [`Applied::changed`] names each cell an operation
    /// wrote, and none that only the recalculation gave a new value.
    ///
    /// # Errors
    ///
    /// The [`Refused`] batch: the operation that could not be applied, or the findings the
    /// batch adds. The workbook and its findings are as they were.
    pub fn apply<S>(
        &mut self,
        system: &S,
        batch: &[WorkbookOperation],
        dry_run: bool,
    ) -> impl Future<Output = Result<Applied, Box<Refused>>>
    where
        S: System + ?Sized,
    {
        let now = system.now();
        future::poll_fn(move |_context| Poll::Ready(self.run(batch, now, dry_run)))
    }

    /// The findings the file had when it was opened, or after the last committed batch.
    #[must_use = "this only returns the value"]
    pub fn findings(&self) -> &[ValidationError] {
        &self.gate.findings
    }

    /// The workbook the editor holds, given back.
    #[must_use = "this only returns the value"]
    pub fn into_xlsx(self) -> Xlsx {
        self.gate.file
    }

    /// The work of [`apply`](Self::apply).
    fn run(
        &mut self,
        batch: &[WorkbookOperation],
        now: SystemTime,
        dry_run: bool,
    ) -> Result<Applied, Box<Refused>> {
        let mut session = self.gate.begin()?;
        for (index, operation) in batch.iter().enumerate() {
            operation
                .apply(&mut session, now)
                .map_err(|error| Refused::at(index, error))?;
        }
        self.gate.finish(session, dry_run)
    }

    /// The editor whose recalculation uses the locale and the moment of `given`.
    #[must_use = "this only builds the value"]
    pub fn with_given(self, given: Given) -> Self {
        let Self { mut gate, markdown } = self;
        gate.given = given;
        Self { gate, markdown }
    }

    /// The workbook the editor holds.
    #[must_use = "this only returns the value"]
    pub const fn xlsx(&self) -> &Xlsx {
        &self.gate.file
    }
}

impl WorkbookOperation {
    fn apply(&self, session: &mut Session<Xlsx>, now: SystemTime) -> Result<(), EditError> {
        match self {
            Self::AddSheet { after, name } => sheets::add(session, name, after.as_deref()),
            Self::ChangeLines { axis, edit, sheet } => {
                lines::change_lines(session, sheet, *axis, *edit, now)
            }
            Self::ClearCells { range } => cells::clear(session, range),
            Self::DeleteSheet { sheet } => sheets::delete(session, sheet),
            Self::Element(operation) => operation.apply(session),
            Self::MoveSheet { after, sheet } => sheets::move_to(session, sheet, after.as_deref()),
            Self::RenameSheet { name, sheet } => sheets::rename(session, sheet, name),
            Self::SetCells { at, values } => cells::set(session, at, values),
        }
    }

    /// The operations of a batch, a JSON array of operations.
    ///
    /// # Errors
    ///
    /// [`EditError::Batch`] for a value that is not an array, and the errors of
    /// [`from_json`](Self::from_json).
    pub fn batch_from_json(value: &Value) -> Result<Vec<Self>, EditError> {
        value
            .as_array()
            .ok_or_else(|| EditError::Batch("a batch is an array of operations".to_owned()))?
            .iter()
            .map(Self::from_json)
            .collect()
    }

    /// The operation an object gives: `op` names it, one of the five of
    /// [`ElementOperation::from_json`], `set_cells`, `clear_cells`, `insert_rows`, `delete_rows`,
    /// `insert_columns`, `delete_columns`, `add_sheet`, `rename_sheet`, `move_sheet` or
    /// `delete_sheet`.
    ///
    /// `set_cells` has `at`, one cell, and `values`, an array of rows; each value is a string, a
    /// number, a boolean, `null` to clear the cell, `{"formula": "SUM(B1:B3)"}`, or
    /// `{"date": "2026-12-17"}`, with a time after a `T`. `clear_cells` has `range`.
    /// The four on rows and columns have `sheet`, a worksheet's name, `count`, and the line the
    /// change starts at: `before` for an insert, `at` for a delete, a row's number or a column's
    /// letters. `add_sheet` has `name`, `rename_sheet` has `sheet` and `name`, `move_sheet` and
    /// `delete_sheet` have `sheet`. `add_sheet` and `move_sheet` take `after`, the name of the sheet
    /// before the new place, which is the first one without it.
    ///
    /// # Errors
    ///
    /// [`EditError::Batch`] for an object of another shape, [`EditError::CellReference`] for a
    /// reference that does not parse, and [`EditError::Address`] for such an address.
    pub fn from_json(value: &Value) -> Result<Self, EditError> {
        if let Some(operation) = ElementOperation::from_json(value)? {
            return Ok(Self::Element(operation));
        }
        let missing = |key: &str| EditError::Batch(format!("`{key}` is missing in {value}"));
        let text = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .ok_or_else(|| missing(key))
        };
        let after = || match value.get("after") {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(name)) => Ok(Some(name.clone())),
            Some(_) => Err(EditError::Batch(format!(
                "`after` is no sheet's name in {value}"
            ))),
        };
        match text("op")? {
            "add_sheet" => Ok(Self::AddSheet {
                after: after()?,
                name: text("name")?.to_owned(),
            }),
            "delete_sheet" => Ok(Self::DeleteSheet {
                sheet: text("sheet")?.to_owned(),
            }),
            "move_sheet" => Ok(Self::MoveSheet {
                after: after()?,
                sheet: text("sheet")?.to_owned(),
            }),
            "rename_sheet" => Ok(Self::RenameSheet {
                name: text("name")?.to_owned(),
                sheet: text("sheet")?.to_owned(),
            }),
            "delete_columns" => Self::lines_from_json(value, Axis::Columns, false),
            "delete_rows" => Self::lines_from_json(value, Axis::Rows, false),
            "insert_columns" => Self::lines_from_json(value, Axis::Columns, true),
            "insert_rows" => Self::lines_from_json(value, Axis::Rows, true),
            "clear_cells" => Ok(Self::ClearCells {
                range: CellRange::parse(text("range")?)?,
            }),
            "set_cells" => Ok(Self::SetCells {
                at: CellRange::parse(text("at")?)?,
                values: value
                    .get("values")
                    .and_then(Value::as_array)
                    .ok_or_else(|| missing("values"))?
                    .iter()
                    .map(|row| {
                        row.as_array()
                            .ok_or_else(|| EditError::Batch(format!("{row} is no row of values")))?
                            .iter()
                            .map(CellInput::from_json)
                            .collect()
                    })
                    .collect::<Result<_, _>>()?,
            }),
            other => Err(EditError::Batch(format!(
                "no operation is called `{other}`"
            ))),
        }
    }

    /// The insert or the delete of lines of `axis` that `value` gives.
    fn lines_from_json(value: &Value, axis: Axis, inserts: bool) -> Result<Self, EditError> {
        let key = if inserts { "before" } else { "at" };
        let wrong =
            |name: &str, what: &str| EditError::Batch(format!("`{name}` is no {what} in {value}"));
        let number = |name: &str| {
            let given = value.get(name).and_then(Value::as_u64)?;
            u32::try_from(given).ok()
        };
        let at = match axis {
            Axis::Columns => value
                .get(key)
                .and_then(Value::as_str)
                .and_then(|letters| area(&format!("{letters}:{letters}")))
                .filter(Area::whole_columns)
                .map(|column| column.first_column)
                .ok_or_else(|| wrong(key, "column's letters"))?,
            Axis::Rows => number(key).ok_or_else(|| wrong(key, "row number"))?,
        };
        let count = number("count").ok_or_else(|| wrong("count", "number of lines"))?;
        Ok(Self::ChangeLines {
            axis,
            edit: if inserts {
                Edit::Insert { at, count }
            } else {
                Edit::Delete { at, count }
            },
            sheet: value
                .get("sheet")
                .and_then(Value::as_str)
                .ok_or_else(|| wrong("sheet", "sheet's name"))?
                .to_owned(),
        })
    }
}

/// Whether the cells that hold a formula are not the same in the two files. Only the worksheets
/// whose bytes differ are read.
pub fn formulas_changed(before: &Xlsx, after: &Xlsx) -> Result<bool, EditError> {
    let mut parts: Vec<PartName> = Vec::new();
    for entry in before.sheets()?.into_iter().chain(after.sheets()?) {
        if entry.kind == SheetKind::Worksheet
            && !parts
                .iter()
                .any(|part| part.folded() == entry.part.folded())
        {
            parts.push(entry.part);
        }
    }
    let bytes = |xlsx: &Xlsx, part: &PartName| {
        let package = xlsx.package();
        package
            .contains(part)
            .then(|| package.part_bytes(part))
            .transpose()
    };
    let formulas = |xlsx: &Xlsx, part: &PartName| -> Result<BTreeSet<cells::Place>, PackageError> {
        let package = xlsx.package();
        if !package.contains(part) {
            return Ok(BTreeSet::new());
        }
        Ok(cells::formula_cells(&package.tree_at(part)?.root))
    };
    for part in &parts {
        if bytes(before, part)? != bytes(after, part)?
            && formulas(before, part)? != formulas(after, part)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The child `local` of `element`.
fn child<'tree>(element: &'tree Element, local: &str) -> Option<&'tree Element> {
    element
        .child_elements()
        .find(|found| is_named(found, S, local))
}

/// The place of the child `local` among the children of `element`.
fn child_place(element: &Element, local: &str) -> Option<usize> {
    element
        .children
        .iter()
        .position(|node| matches!(node, Node::Element(found) if is_named(found, S, local)))
}

/// The children `local` of `element`, to change.
fn children_mut<'tree>(
    element: &'tree mut Element,
    local: &str,
) -> impl Iterator<Item = &'tree mut Element> {
    element.children.iter_mut().filter_map(move |node| {
        if let Node::Element(found) = node
            && is_named(found, S, local)
        {
            Some(found)
        } else {
            None
        }
    })
}

/// An element of the spreadsheet namespace with no attributes or children, prefixed as `prefix`
/// says.
fn new_element(prefix: &str, local: &str) -> Element {
    Element::new(qname(prefix, local, S))
}

/// The whole number an attribute states.
fn number(text: &str) -> Option<u32> {
    text.trim().parse().ok()
}

/// The part the workbook part relates with `kind`; when it relates none, one added with the root
/// `xml` gives, named by `template`.
fn related_or_added(
    session: &mut Session<Xlsx>,
    kind: &RelationshipType,
    content_type: &str,
    template: &str,
    xml: &str,
) -> Result<PartName, EditError> {
    if let Some(part) = session.related(kind)? {
        return Ok(part);
    }
    let part = PartName::new(&template.replace("{}", ""))?;
    let mut root = parse(xml.as_bytes())
        .map_err(|error| PackageError::Xml { error, part })?
        .root;
    root.set_class(session.class());
    session.add_part(kind, content_type, template, root)
}

/// The parts the sheet `sheet` relates with `kind` that the package holds.
fn related_parts(
    session: &Session<Xlsx>,
    sheet: &PartName,
    kind: &RelationshipType,
) -> Vec<PartName> {
    let package = session.file().package();
    package
        .relationships_of(Some(sheet))
        .into_iter()
        .filter_map(Result::ok)
        .filter(|related| kind.matches(&related.type_uri))
        .filter_map(|related| match related.target {
            Target::Part(part) if package.contains(&part) => Some(part),
            Target::Part(_) | Target::External(_) | _ => None,
        })
        .collect()
}

/// The child elements of the child `local` of `root`.
fn sheet_children<'tree>(
    root: &'tree Element,
    local: &str,
) -> impl Iterator<Item = &'tree Element> {
    child(root, local)
        .into_iter()
        .flat_map(Element::child_elements)
}
