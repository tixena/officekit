//! Cell references, a sheet's name and an area, and the worksheets they name.

use officekit_xml::packaging::part_name::PartName;

use super::sheet_children;
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::tree::{R, S, attribute, is_named};
use crate::parts::worksheet;
use crate::xlsx::Xlsx;
use crate::xlsx::formula::same_name;
use crate::xlsx::formula::shift::needs_quotes;
use crate::xlsx::reference::{Area, LAST_COLUMN, LAST_ROW, area, column_name};
use crate::xlsx::sheets::SheetEntry;

/// Cells of one sheet, as `Data!C5`, `'Q1 sales'!A1:D20` or `Data!` names them.
///
/// ```rust
/// use officekit::edit::CellRange;
/// use officekit::xlsx::reference::Area;
///
/// # fn main() -> Result<(), Box<dyn core::error::Error>> {
/// let range = CellRange::parse("'Q1 sales'!A1:D20")?;
/// assert_eq!(range.sheet, "Q1 sales");
/// assert_eq!(range.area, Area::new(1, 1, 4, 20));
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CellRange {
    /// The cells; the whole sheet for a reference that ends at the `!`.
    pub area: Area,
    /// The sheet's name, without the quotes a formula writes around it.
    pub sheet: String,
}

/// A worksheet of the workbook: its name in the sheet list, and its part.
#[derive(Clone, Debug)]
pub struct Sheet {
    pub name: String,
    pub part: PartName,
}

impl CellRange {
    /// The cells `text` names: the sheet's name as a formula writes it, `!`, and a cell, an area,
    /// or nothing for the whole sheet.
    ///
    /// # Errors
    ///
    /// [`EditError::CellReference`] for any other text.
    pub fn parse(text: &str) -> Result<Self, EditError> {
        let wrong = || EditError::CellReference(text.to_owned());
        let (written, cells) = text.rsplit_once('!').ok_or_else(wrong)?;
        let found = if cells.is_empty() {
            Area::new(1, 1, LAST_COLUMN, LAST_ROW)
        } else {
            area(cells).ok_or_else(wrong)?
        };
        Ok(Self {
            area: found,
            sheet: sheet_name(written).ok_or_else(wrong)?,
        })
    }
}

impl From<SheetEntry> for Sheet {
    fn from(entry: SheetEntry) -> Self {
        Self {
            name: entry.name,
            part: entry.part,
        }
    }
}

impl Sheet {
    /// `cells` of this sheet as a formula names them.
    pub fn shown(&self, cells: Area) -> String {
        on_sheet(&self.name, &area_text(cells))
    }
}

/// `cells` in the A1 style: a cell, an area, whole columns or whole rows; nothing for a whole
/// sheet.
pub fn area_text(cells: Area) -> String {
    let column = |number: u32| column_name(number).unwrap_or_default();
    let (left, right) = (column(cells.first_column), column(cells.last_column));
    let (top, bottom) = (cells.first_row, cells.last_row);
    match (cells.whole_columns(), cells.whole_rows()) {
        (true, true) => String::new(),
        (true, false) => format!("{left}:{right}"),
        (false, true) => format!("{top}:{bottom}"),
        (false, false) if left == right && top == bottom => format!("{left}{top}"),
        (false, false) => format!("{left}{top}:{right}{bottom}"),
    }
}

/// The one of `sheets`, the workbook's worksheets, called `name`, in any case.
///
/// # Errors
///
/// [`EditError::NoSheet`] when none has the name.
pub fn called(sheets: Vec<Sheet>, name: &str) -> Result<Sheet, EditError> {
    sheets
        .iter()
        .find(|sheet| same_name(&sheet.name, name))
        .cloned()
        .ok_or_else(|| EditError::NoSheet {
            name: name.to_owned(),
            sheets: sheets.into_iter().map(|sheet| sheet.name).collect(),
        })
}

/// The worksheet called `name`, in any case.
///
/// # Errors
///
/// [`EditError::NoSheet`] when no worksheet has the name, a sheet of another kind among them.
pub fn find_sheet(session: &mut Session<Xlsx>, name: &str) -> Result<Sheet, EditError> {
    called(worksheets(session)?, name)
}

/// The name `written` before the `!` gives; `None` when it is no sheet's name.
fn sheet_name(written: &str) -> Option<String> {
    let name = if let Some(rest) = written.strip_prefix('\'') {
        let inner = rest.strip_suffix('\'')?;
        if inner.split("''").any(|piece| piece.contains('\'')) {
            return None;
        }
        inner.replace("''", "'")
    } else if written.contains('\'') {
        return None;
    } else {
        written.to_owned()
    };
    (!name.is_empty()).then_some(name)
}

/// `cells`, written in the A1 style, of the sheet `name` as a formula names them.
pub fn on_sheet(name: &str, cells: &str) -> String {
    if needs_quotes(name) {
        format!("'{}'!{cells}", name.replace('\'', "''"))
    } else {
        format!("{name}!{cells}")
    }
}

/// The worksheets of the workbook as the batch has left it, in the order of its sheet list.
pub fn worksheets(session: &mut Session<Xlsx>) -> Result<Vec<Sheet>, EditError> {
    let main = session.file().workbook_part().clone();
    let listed: Vec<(String, String)> = sheet_children(&session.read(&main)?.root, "sheets")
        .filter(|sheet| is_named(sheet, S, "sheet"))
        .filter_map(|sheet| {
            Some((
                attribute(sheet, "", "name").unwrap_or_default().to_owned(),
                attribute(sheet, R, "id")?.to_owned(),
            ))
        })
        .collect();
    let mut sheets = Vec::new();
    for (name, id) in listed {
        if let Some(part) = session.target_of(&main, &id)?
            && session.file().package().content_type(&part) == Some(worksheet::CONTENT_TYPE)
            && session.file().package().contains(&part)
        {
            sheets.push(Sheet { name, part });
        }
    }
    Ok(sheets)
}
