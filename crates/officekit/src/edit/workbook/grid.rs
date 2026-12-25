//! The cells of a worksheet by row and column, with what its rows, its columns and its shared
//! formulas say of them.

use alloc::collections::BTreeMap;
use core::mem::take;

use officekit_markup::spreadsheet::{Cell, ColumnInformation, FormulaF, FormulaTypeMember, Row};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::values::parse::boolean;

use super::cells::Place;
use crate::edit::EditError;
use crate::parts::worksheet;
use crate::xlsx::Xlsx;
use crate::xlsx::format::CellFormats;
use crate::xlsx::formula::shift::moved_text;
use crate::xlsx::reference::{Area, CellReference, LAST_COLUMN, LAST_ROW, cell};

/// The cells a worksheet stores.
pub struct Grid {
    columns: Vec<ColumnInformation>,
    /// The cell that holds the text of each shared formula, and the text, by the group's `si`.
    masters: BTreeMap<String, (Place, String)>,
    rows: BTreeMap<u32, Line>,
}

/// One row: its cells by column, and its own properties.
#[derive(Default)]
struct Line {
    cells: BTreeMap<u32, Cell>,
    /// The row, its cells taken out.
    row: Row,
}

impl Grid {
    /// The cell at `place`, when the sheet stores one.
    pub fn cell(&self, (row, column): Place) -> Option<&Cell> {
        self.rows.get(&row)?.cells.get(&column)
    }

    /// The cells the sheet stores, by row and then by column.
    pub fn cells(&self) -> impl Iterator<Item = (Place, &Cell)> {
        self.rows.iter().flat_map(|(row, line)| {
            line.cells
                .iter()
                .map(|(column, held)| ((*row, *column), held))
        })
    }

    /// `asked`, cut to the rows and columns the sheet stores cells in when it is whole rows or
    /// whole columns; `None` when that leaves nothing.
    pub fn cut(&self, asked: Area) -> Option<Area> {
        if !asked.whole_columns() && !asked.whole_rows() {
            return Some(asked);
        }
        let stored = self
            .rows
            .iter()
            .filter_map(|(row, line)| {
                let (first, _) = line.cells.first_key_value()?;
                let (last, _) = line.cells.last_key_value()?;
                Some(Area::new(*first, *row, *last, *row))
            })
            .reduce(|whole, line| {
                Area::new(
                    whole.first_column.min(line.first_column),
                    whole.first_row,
                    whole.last_column.max(line.last_column),
                    line.last_row,
                )
            })?;
        let cut = Area::new(
            asked.first_column.max(stored.first_column),
            asked.first_row.max(stored.first_row),
            asked.last_column.min(stored.last_column),
            asked.last_row.min(stored.last_row),
        );
        (cut.first_column <= cut.last_column && cut.first_row <= cut.last_row).then_some(cut)
    }

    /// The text of the formula the cell at `place` holds, a shared one moved to the cell; `None`
    /// for a cell with none, and for a shared one whose text is missing or cannot be read.
    pub fn formula(&self, place: Place) -> Option<String> {
        let formula = self.cell(place)?.formula_f.as_deref()?;
        if !formula.value.is_empty() {
            return Some(formula.value.to_string());
        }
        let (from, text) = self.masters.get(shared_group(formula)?)?;
        moved_text(
            text,
            i64::from(place.1) - i64::from(from.1),
            i64::from(place.0) - i64::from(from.0),
        )
        .ok()
    }

    /// Whether the row or the column of `place` is hidden.
    pub fn is_hidden(&self, (row, column): Place) -> bool {
        let is_on = |hidden: Option<&str>| hidden.and_then(boolean) == Some(true);
        self.rows
            .get(&row)
            .is_some_and(|line| is_on(line.row.hidden.as_deref()))
            || self
                .columns
                .iter()
                .flat_map(|information| &information.column_width_formatting)
                .any(|entry| {
                    is_on(entry.hidden.as_deref())
                        && number(entry.min.as_deref())
                            .zip(number(entry.max.as_deref()))
                            .is_some_and(|(first, last)| (first..=last).contains(&column))
                })
    }

    /// The cells of the worksheet `part`. A row or a cell with no `r` counts as the one after the
    /// one before it, and a cell whose `r` names no cell is passed over.
    pub fn of(xlsx: &Xlsx, part: &PartName) -> Result<Self, EditError> {
        let worksheet = worksheet::load(xlsx.package(), part, xlsx.options())?;
        let mut rows: BTreeMap<u32, Line> = BTreeMap::new();
        let mut current = 0_u32;
        for mut row in worksheet.sheet_data.row {
            current = number(row.r.as_deref()).unwrap_or_else(|| current.saturating_add(1));
            let held = take(&mut row.cell);
            rows.entry(current).or_default().row = row;
            let mut column = 0_u32;
            for found in held {
                let place = found.r.as_deref().map_or_else(
                    || Some(CellReference::new(column.saturating_add(1), current)),
                    cell,
                );
                let Some(at) = place.filter(|at| {
                    (1..=LAST_COLUMN).contains(&at.column) && (1..=LAST_ROW).contains(&at.row)
                }) else {
                    continue;
                };
                column = at.column;
                rows.entry(at.row)
                    .or_default()
                    .cells
                    .entry(at.column)
                    .or_insert(found);
            }
        }
        let mut grid = Self {
            columns: worksheet.column_information,
            masters: BTreeMap::new(),
            rows,
        };
        grid.masters = grid.shared();
        Ok(grid)
    }

    /// The first cell of each shared group that holds the group's text, with the text.
    fn shared(&self) -> BTreeMap<String, (Place, String)> {
        let mut masters = BTreeMap::new();
        for (place, held) in self.cells() {
            if let Some(formula) = held.formula_f.as_deref()
                && !formula.value.is_empty()
                && let Some(group) = shared_group(formula)
            {
                masters
                    .entry(group.to_owned())
                    .or_insert_with(|| (place, formula.value.to_string()));
            }
        }
        masters
    }

    /// The index of the cell format in force at `place`.
    pub fn style(&self, place: Place) -> u32 {
        let bare = Row::default();
        let row = self.rows.get(&place.0).map_or(&bare, |line| &line.row);
        CellFormats::index(&self.columns, row, self.cell(place), place.1)
    }
}

/// The number an attribute's `text` writes.
fn number(text: Option<&str>) -> Option<u32> {
    text?.trim().parse().ok()
}

/// The `si` of a shared formula; `None` for any other.
fn shared_group(formula: &FormulaF) -> Option<&str> {
    let kind = formula.t.as_ref()?.value().ok()?;
    (kind == FormulaTypeMember::Shared)
        .then_some(formula.si.as_deref())
        .flatten()
}
