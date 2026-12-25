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
//! It lists the workbook's [outline](WorkbookEditor::outline), [searches](WorkbookEditor::search)
//! the text Excel shows, and [reads](WorkbookEditor::read) a range by pages of rows, as JSON or as
//! a markdown table. The operation `set_markdown` writes markdown into the cells, such a table back
//! into the cells it names, through the [`WorkbookMarkdown`] converter the caller gives with
//! [`WorkbookEditor::with_markdown`]; the crate `officekit-markdown` has one.
//!
//! It [lists the comments](WorkbookEditor::comments) of the cells, and writes both kinds Excel has,
//! threads and notes.
//!
//! ```rust
//! # #[cfg(feature = "transitional")]
//! # fn main() -> Result<(), Box<dyn core::error::Error>> {
//! use officekit::edit::{CellPage, CellRange, Form, Page, Query};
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
//! let found = editor.search(&Query::new("net 30"))?;
//! assert_eq!(found[0].cell, "Sheet1!A1");
//! let read = editor.read(&CellRange::parse("Sheet1!")?, Form::Markdown, Page::new(0, 50))?;
//! let table = "|   | A      | B | C |\n|---|--------|---|---|\n| 1 | Net 30 | 2 | 4 |\n";
//! assert_eq!(read.page, CellPage::Markdown(table.to_owned()));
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
mod comments;
mod grid;
mod hyperlinks;
mod lines;
mod markdown;
mod outline;
mod read;
mod reference;
mod search;
mod sheets;
mod shown;
mod strings;
mod tables;
#[cfg(test)]
mod tests;
mod value;

pub use comments::{WorkbookComment, WorkbookCommentKind};
pub use markdown::{MarkdownCell, MarkdownRow, MarkdownRun, WorkbookMarkdown};
pub use outline::{DrawnEntry, DrawnKind, NameEntry, SheetOutline, TableEntry, WorkbookOutline};
pub use read::{CellPage, CellRead};
pub use reference::CellRange;
pub use search::CellMatch;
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
use super::{Address, Applied, EditError, Form, NoMarkdown, Page, Query, Read, Refused};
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
    /// Start a thread on a cell, or add a note to it. Both need the sheet's `legacyDrawing`, which
    /// the Strict class has not, so the first comment of a Strict workbook's sheet is refused.
    AddComment {
        /// The author's name.
        author: String,
        /// The one cell the comment goes on.
        cell: CellRange,
        /// Which of the two kinds to write.
        kind: WorkbookCommentKind,
        /// The text.
        text: String,
    },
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
    /// Delete a note, or a thread with its replies and its note.
    DeleteComment {
        /// The comment, by the id [`WorkbookEditor::comments`] gives it.
        comment: String,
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
    /// Add a reply to a thread.
    ReplyComment {
        /// The author's name.
        author: String,
        /// The thread, by the id of its first comment.
        comment: String,
        /// The text.
        text: String,
    },
    /// Mark a thread resolved, or open it again.
    ResolveComment {
        /// The thread, by the id of its first comment.
        comment: String,
        /// Whether it is resolved.
        resolved: bool,
    },
    /// Write values into the cells from one cell on, row by row.
    SetCells {
        /// The cell the first value goes into.
        at: CellRange,
        /// The rows of values.
        values: Vec<Vec<CellInput>>,
    },
    /// Write markdown's blocks into the cells from `at` down, a read's own table back into the
    /// cells it names.
    SetMarkdown {
        /// The cell the first block goes into.
        at: CellRange,
        /// The markdown.
        markdown: String,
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

impl<M> WorkbookEditor<M>
where
    M: WorkbookMarkdown,
{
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
                .apply(&mut session, &self.markdown, now)
                .map_err(|error| Refused::at(index, error))?;
        }
        self.gate.finish(session, dry_run)
    }
}

impl<M> WorkbookEditor<M> {
    /// The comments of the cells, sheet by sheet: each thread with its replies, then each note that
    /// is not a thread's.
    ///
    /// # Errors
    ///
    /// The errors of reading the workbook, persons, threaded comments and comments parts.
    pub fn comments(&self) -> Result<Vec<WorkbookComment>, EditError> {
        comments::list(&self.gate.file)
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

    /// The sheets, the tables, the defined names, and the charts and pivot tables of the workbook.
    ///
    /// # Errors
    ///
    /// The errors of reading the workbook, sheet, table, drawing and pivot table parts.
    pub fn outline(&self) -> Result<WorkbookOutline, EditError> {
        outline::outline(&self.gate.file)
    }

    /// The rows of `range` in `page`, in `form`, with the number of rows the range holds. A whole
    /// sheet, whole columns and whole rows are cut to the rows and columns the sheet stores cells
    /// in.
    ///
    /// In JSON a cell has `ref`, `type` (`blank`, `boolean`, `date`, `error`, `number` or `text`),
    /// `value`, `shown`, the text Excel shows, `formula` when it holds one, and `style`, the index
    /// of its cell format. In markdown the page is a table of the shown text, which needs no
    /// converter.
    ///
    /// # Errors
    ///
    /// [`EditError::NoSheet`] for a sheet the workbook has not, and the errors of reading the
    /// workbook, sheet, styles and shared strings parts.
    pub fn read(&self, range: &CellRange, form: Form, page: Page) -> Result<CellRead, EditError> {
        read::cells(&self.gate.file, range, form, page)
    }

    /// The child elements of the element `address` names, in any part, in `page`, in the JSON
    /// form.
    ///
    /// # Errors
    ///
    /// [`EditError::NotFound`] for an address nothing has, and the errors of reading the part.
    pub fn read_element(&self, address: &Address, page: Page) -> Result<Read, EditError> {
        read::element(&self.gate.file, address, page)
    }

    /// Every match of `query` in the text Excel shows in the cells, and in their formulas when the
    /// query asks for them, sheet by sheet, then by row and column.
    ///
    /// # Errors
    ///
    /// [`EditError::Query`] for a regular expression that does not compile, and the errors of
    /// reading the workbook, sheet, styles and shared strings parts.
    pub fn search(&self, query: &Query) -> Result<Vec<CellMatch>, EditError> {
        search::search(&self.gate.file, query)
    }

    /// The editor whose recalculation uses the locale and the moment of `given`.
    #[must_use = "this only builds the value"]
    pub fn with_given(self, given: Given) -> Self {
        let Self { mut gate, markdown } = self;
        gate.given = given;
        Self { gate, markdown }
    }

    /// The same editor, reading markdown with `markdown`.
    #[must_use = "this only builds the value"]
    pub fn with_markdown<N>(self, markdown: N) -> WorkbookEditor<N>
    where
        N: WorkbookMarkdown,
    {
        WorkbookEditor {
            gate: self.gate,
            markdown,
        }
    }

    /// The workbook the editor holds.
    #[must_use = "this only returns the value"]
    pub const fn xlsx(&self) -> &Xlsx {
        &self.gate.file
    }
}

impl WorkbookOperation {
    fn apply<M>(
        &self,
        session: &mut Session<Xlsx>,
        converter: &M,
        now: SystemTime,
    ) -> Result<(), EditError>
    where
        M: WorkbookMarkdown,
    {
        match self {
            Self::AddComment {
                author,
                cell,
                kind,
                text,
            } => comments::add(session, now, cell, *kind, (author, text)),
            Self::AddSheet { after, name } => sheets::add(session, name, after.as_deref()),
            Self::ChangeLines { axis, edit, sheet } => {
                lines::change_lines(session, sheet, *axis, *edit, now)
            }
            Self::ClearCells { range } => cells::clear(session, range),
            Self::DeleteComment { comment } => comments::remove(session, comment),
            Self::DeleteSheet { sheet } => sheets::delete(session, sheet),
            Self::Element(operation) => operation.apply(session),
            Self::MoveSheet { after, sheet } => sheets::move_to(session, sheet, after.as_deref()),
            Self::RenameSheet { name, sheet } => sheets::rename(session, sheet, name),
            Self::ReplyComment {
                author,
                comment,
                text,
            } => comments::reply(session, now, comment, (author, text)),
            Self::ResolveComment { comment, resolved } => {
                comments::resolve(session, comment, *resolved)
            }
            Self::SetCells { at, values } => cells::set(session, at, values),
            Self::SetMarkdown { at, markdown } => markdown::set(session, converter, at, markdown),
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
    /// [`ElementOperation::from_json`], `set_cells`, `set_markdown`, `clear_cells`, `insert_rows`,
    /// `delete_rows`, `insert_columns`, `delete_columns`, `add_sheet`, `rename_sheet`, `move_sheet`,
    /// `delete_sheet`, `add_comment`, `reply_comment`, `resolve_comment` or `delete_comment`.
    ///
    /// `set_cells` has `at`, one cell, and `values`, an array of rows; each value is a string, a
    /// number, a boolean, `null` to clear the cell, `{"formula": "SUM(B1:B3)"}`, or
    /// `{"date": "2026-12-17"}`, with a time after a `T`. `clear_cells` has `range`.
    /// `set_markdown` has `at`, one cell, and `markdown`: a table takes a row for each of its own,
    /// any other block one cell, and an empty cell is left as it is.
    ///
    /// `add_comment` has `cell`, one cell, `text`, `author` and `kind`, `"threaded"` or `"note"`.
    /// The others name a comment by the id [`WorkbookEditor::comments`] gives it, in `comment`:
    /// `reply_comment` has `text` and `author` too, and `resolve_comment` has `resolved`, `true` or
    /// `false`.
    ///
    /// `insert_rows`, `delete_rows`, `insert_columns` and `delete_columns` have `sheet`, a
    /// worksheet's name, `count`, and the line the change starts at: `before` for an insert, `at`
    /// for a delete, a row's number or a column's letters.
    ///
    /// `add_sheet` has `name`, `rename_sheet` has `sheet` and `name`, `move_sheet` and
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
            "add_comment" => Ok(Self::AddComment {
                author: text("author")?.to_owned(),
                cell: CellRange::parse(text("cell")?)?,
                kind: match text("kind")? {
                    "note" => WorkbookCommentKind::Note,
                    "threaded" => WorkbookCommentKind::Threaded,
                    other => {
                        return Err(EditError::Batch(format!(
                            "no kind of comment is called `{other}`"
                        )));
                    }
                },
                text: text("text")?.to_owned(),
            }),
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
            "delete_comment" => Ok(Self::DeleteComment {
                comment: text("comment")?.to_owned(),
            }),
            "reply_comment" => Ok(Self::ReplyComment {
                author: text("author")?.to_owned(),
                comment: text("comment")?.to_owned(),
                text: text("text")?.to_owned(),
            }),
            "resolve_comment" => Ok(Self::ResolveComment {
                comment: text("comment")?.to_owned(),
                resolved: value
                    .get("resolved")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| missing("resolved"))?,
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
            "set_markdown" => Ok(Self::SetMarkdown {
                at: CellRange::parse(text("at")?)?,
                markdown: text("markdown")?.to_owned(),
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
