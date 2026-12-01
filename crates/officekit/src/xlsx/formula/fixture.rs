//! Workbooks built in code for the tests of the functions: the cells of each sheet, the rows
//! hidden, the filters, and the date system.

use alloc::collections::BTreeMap;

use super::{Book, Given, Value, Why, evaluate};
use crate::parts::kinds::SpreadsheetKind;
use crate::parts::part_root::store;
use crate::parts::worksheet;
use crate::xlsx::Xlsx;
use crate::xlsx::reference::{CellReference, cell};
use officekit_markup::spreadsheet::{
    AutoFilterColumn, AutoFilterSettings, Cell, CellType, CellTypeMember, CellValue, FormulaF,
    FormulaType, FormulaTypeMember, Row, SheetInformation, WorkbookProperties, Worksheet,
};
use officekit_xml::conformance::ConformanceClass;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::write::WriteOptions;

/// A workbook being built for a test.
#[derive(Default)]
pub(super) struct Built {
    date1904: bool,
    filters: Vec<(usize, String)>,
    hidden: Vec<(usize, u32)>,
    sheets: Vec<(String, Vec<Cell>)>,
}

impl Built {
    /// The workbook counting in the 1904 date system.
    pub(super) const fn dates_of_1904(mut self) -> Self {
        self.date1904 = true;
        self
    }

    /// The workbook with an autofilter over `area` on the sheet at index `sheet`, holding a
    /// condition.
    pub(super) fn filter(mut self, sheet: usize, area: &str) -> Self {
        self.filters.push((sheet, area.to_owned()));
        self
    }

    /// The workbook with the row `row` of the sheet at index `sheet` marked hidden.
    pub(super) fn hide(mut self, sheet: usize, row: u32) -> Self {
        self.hidden.push((sheet, row));
        self
    }

    /// The workbook with a worksheet named `name` holding `cells`.
    pub(super) fn sheet(mut self, name: &str, cells: Vec<Cell>) -> Self {
        self.sheets.push((name.to_owned(), cells));
        self
    }

    /// The file.
    pub(super) fn xlsx(self) -> Xlsx {
        let mut xlsx = Xlsx::new(SpreadsheetKind::Workbook).unwrap();
        let main = xlsx.workbook_part().clone();
        let mut list = Vec::new();
        for (index, (position, (sheet_name, cells))) in
            (1_u32..).zip(self.sheets.iter().cloned().enumerate())
        {
            let part = PartName::new(&format!("/xl/worksheets/book{index}.xml")).unwrap();
            let mut rows: BTreeMap<u32, Vec<Cell>> = BTreeMap::new();
            for held in cells {
                let row = held.r.as_deref().and_then(cell).map_or(1, |at| at.row);
                rows.entry(row).or_default().push(held);
            }
            for (sheet, row) in &self.hidden {
                if *sheet == position {
                    rows.entry(*row).or_default();
                }
            }
            let mut root = Worksheet::default();
            root.sheet_data.row = rows
                .into_iter()
                .map(|(number, held)| {
                    let mut built = Row::default();
                    built.r = Some(number.to_string().into());
                    built.hidden = self
                        .hidden
                        .contains(&(position, number))
                        .then(|| Box::from("1"));
                    built.cell = held;
                    built
                })
                .collect();
            if let Some((_sheet, area)) = self
                .filters
                .iter()
                .find(|(sheet, _area)| *sheet == position)
            {
                let mut filter = AutoFilterSettings::default();
                filter.r#ref = Some(area.as_str().into());
                filter.autofilter_column = vec![AutoFilterColumn::default()];
                root.autofilter_settings = Some(Box::new(filter));
            }
            store(
                xlsx.package_mut(),
                &part,
                worksheet::CONTENT_TYPE,
                &root,
                ConformanceClass::Transitional,
                WriteOptions::default(),
            )
            .unwrap();
            let id = xlsx
                .package_mut()
                .relate(
                    Some(&main),
                    &part,
                    worksheet::RELATIONSHIP_TYPE.transitional,
                )
                .unwrap();
            let mut information = SheetInformation::default();
            information.id = Some(id.into());
            information.name = Some(sheet_name.into());
            information.sheet_id = Some(index.to_string().into());
            list.push(information);
        }
        let mut root = xlsx.workbook().unwrap();
        root.sheets.sheet_information = list;
        if self.date1904 {
            let mut properties = WorkbookProperties::default();
            properties.date1904 = Some(Box::from("1"));
            root.properties = Some(Box::new(properties));
        }
        xlsx.set_workbook(&root).unwrap();
        xlsx
    }
}

pub(super) fn at(text: &str) -> CellReference {
    cell(text).unwrap()
}

/// The array formula `text` over `range`, in the cell `place`.
pub(super) fn array(place: &str, range: &str, text: &str) -> Cell {
    let mut f = FormulaF::default();
    f.t = Some(FormulaType::Member(FormulaTypeMember::Array));
    f.r#ref = Some(range.into());
    f.value = text.into();
    let mut held = stored(place, None, Some("0"));
    held.formula_f = Some(Box::new(f));
    held
}

/// The cell `place` holding the dynamic array formula `text` over `range`: an array formula whose
/// cell has `cm` and `vm`.
pub(super) fn dynamic_array(place: &str, range: &str, text: &str) -> Cell {
    let mut held = array(place, range, text);
    held.cm = Some("1".into());
    held.vm = Some("1".into());
    held
}

/// The cell `place` that holds nothing but a style.
pub(super) fn blank(place: &str) -> Cell {
    stored(place, None, None)
}

/// The cell `place` of the logical value `value`.
pub(super) fn boolean(place: &str, value: bool) -> Cell {
    stored(
        place,
        Some(CellTypeMember::B),
        Some(if value { "1" } else { "0" }),
    )
}

/// The cell `place` that stores the error `text`, as `#N/A`.
pub(super) fn error(place: &str, text: &str) -> Cell {
    stored(place, Some(CellTypeMember::E), Some(text))
}

/// The cell `place` that holds the formula `text` and stores `value`, a number, when given.
pub(super) fn formula(place: &str, text: &str, value: Option<&str>) -> Cell {
    let mut f = FormulaF::default();
    f.value = text.into();
    let mut held = stored(place, None, value);
    held.formula_f = Some(Box::new(f));
    held
}

/// The number cell `place` storing `value`.
pub(super) fn number(place: &str, value: &str) -> Cell {
    stored(place, None, Some(value))
}

/// A workbook of one sheet, `Sheet1`, holding `cells`.
pub(super) fn one_sheet(cells: Vec<Cell>) -> Xlsx {
    Built::default().sheet("Sheet1", cells).xlsx()
}

/// `formula` worked out in the cell `place` of the first sheet of `book`, nothing given.
pub(super) fn run(formula_text: &str, place: &str, book: &Book<'_>) -> Result<Value, Why> {
    evaluate(formula_text, 0, at(place), book, &Given::new())
}

/// The value `formula_text` gives in the cell `place` of the first sheet of `book`, nothing given.
pub(super) fn value_of(formula_text: &str, place: &str, book: &Book<'_>) -> Value {
    run(formula_text, place, book).unwrap()
}

/// Why `formula_text` is left in the cell `place` of the first sheet of `book`, nothing given.
pub(super) fn why_not(formula_text: &str, place: &str, book: &Book<'_>) -> Why {
    run(formula_text, place, book).unwrap_err()
}

/// The cell at `place` storing `value`, of type `kind` when given.
pub(super) fn stored(place: &str, kind: Option<CellTypeMember>, value: Option<&str>) -> Cell {
    let mut held = Cell::default();
    held.r = Some(place.into());
    held.t = kind.map(CellType::Member);
    held.value = value.map(|text| {
        let mut stored_value = CellValue::default();
        stored_value.value = text.into();
        Box::new(stored_value)
    });
    held
}

/// The cell `place` of the text `value`.
pub(super) fn text(place: &str, value: &str) -> Cell {
    stored(place, Some(CellTypeMember::Str), Some(value))
}
