//! Search over the text the cells of a workbook show, and over their formulas.

use officekit_markup::spreadsheet::SheetVisibilityTypesMember;
use serde_json::{Value, json};

use super::cells::one;
use super::grid::Grid;
use super::reference::Sheet;
use super::shown::Formats;
use crate::edit::EditError;
use crate::edit::text::{Query, find_all};
use crate::xlsx::Xlsx;
use crate::xlsx::sheets::SheetKind;
use crate::xlsx::value::content;

/// One match in a cell.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CellMatch {
    /// The cell, such as `Data!C5`.
    pub cell: String,
    /// Where the match ends, in `char`s of `text`.
    pub end: usize,
    /// Whether `text` is the cell's formula.
    pub formula: bool,
    /// Whether the sheet, the row or the column is hidden.
    pub hidden: bool,
    /// The text the cell shows.
    pub shown: String,
    /// Where the match starts, in `char`s of `text`.
    pub start: usize,
    /// The text searched: `shown`, or the formula's text.
    pub text: String,
}

impl CellMatch {
    /// The match as JSON.
    #[must_use = "this only returns the value"]
    pub fn to_json(&self) -> Value {
        json!({
            "cell": self.cell,
            "start": self.start,
            "end": self.end,
            "text": self.text,
            "shown": self.shown,
            "formula": self.formula,
            "hidden": self.hidden,
        })
    }
}

/// Every match of `query` in the worksheets of `xlsx`, sheet by sheet, then by row and column; a
/// cell's shown text before its formula.
pub fn search(xlsx: &Xlsx, query: &Query) -> Result<Vec<CellMatch>, EditError> {
    let expression = query.expression()?;
    let strings = xlsx.string_table()?;
    let mut formats = Formats::of(xlsx)?;
    let mut found = Vec::new();
    for entry in xlsx.sheets()? {
        if entry.kind != SheetKind::Worksheet {
            continue;
        }
        let grid = Grid::of(xlsx, &entry.part)?;
        let sheet_hidden = entry.state != SheetVisibilityTypesMember::Visible;
        let sheet = Sheet::from(entry);
        for (place, held) in grid.cells() {
            let shown = formats.shown(&content(held, &strings), grid.style(place));
            let formula = query.formulas.then(|| grid.formula(place)).flatten();
            for (text, is_formula) in [(Some(&shown), false), (formula.as_ref(), true)] {
                let Some(searched) = text else {
                    continue;
                };
                for (start, end) in find_all(&expression, searched) {
                    found.push(CellMatch {
                        cell: sheet.shown(one(place)),
                        end,
                        formula: is_formula,
                        hidden: sheet_hidden || grid.is_hidden(place),
                        shown: shown.clone(),
                        start,
                        text: searched.clone(),
                    });
                }
            }
        }
    }
    Ok(found)
}
