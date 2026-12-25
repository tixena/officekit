//! The outline of a workbook: its sheets, tables and defined names, and the charts and pivot
//! tables with the cells they stand over.

use officekit_markup::spreadsheet::SheetVisibilityTypesMember;
use officekit_xml::element::Element;
use officekit_xml::packaging::package::Package;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelationshipType, Target};
use serde_json::{Value, json};

use super::reference::{Sheet, on_sheet};
use super::{child, sheet_children};
use crate::edit::EditError;
use crate::edit::text::child_text;
use crate::edit::tree::{R, S, attribute, is_named, locations};
use crate::parts::{chart, drawings, extended_chart, pivot_table, table_definition};
use crate::xlsx::Xlsx;
use crate::xlsx::reference::{Area, area};
use crate::xlsx::sheets::{SheetEntry, SheetKind};
use crate::xlsx::value::unescape;

const XDR: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";

/// What a workbook holds, each list in the order of the sheets.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct WorkbookOutline {
    /// The charts and the pivot tables.
    pub drawn: Vec<DrawnEntry>,
    /// The defined names, in the order the workbook lists them.
    pub names: Vec<NameEntry>,
    /// The sheets.
    pub sheets: Vec<SheetOutline>,
    /// The tables.
    pub tables: Vec<TableEntry>,
}

/// A chart or a pivot table.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct DrawnEntry {
    /// Which of the two it is.
    pub kind: DrawnKind,
    /// Its part.
    pub part: PartName,
    /// The cells it stands over, such as `Data!I2:P16`; `None` for a chart that no cell anchors.
    pub range: Option<String>,
}

/// What a [`DrawnEntry`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DrawnKind {
    /// A chart, of either kind of chart part.
    Chart,
    /// A pivot table.
    PivotTable,
}

/// A defined name.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct NameEntry {
    /// The name.
    pub name: String,
    /// The formula it stands for, such as `Data!$D$5`.
    pub refers_to: String,
    /// The sheet it is defined in; `None` for a name of the whole workbook.
    pub sheet: Option<String>,
}

/// One sheet of the outline.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SheetOutline {
    /// How many ranges have conditional formats.
    pub conditional_formats: usize,
    /// What kind of sheet it is.
    pub kind: SheetKind,
    /// How many merged ranges it has.
    pub merged: usize,
    /// Its name.
    pub name: String,
    /// Whether the workbook shows it.
    pub state: SheetVisibilityTypesMember,
    /// The used range its `dimension` states; `None` when it states none.
    pub used: Option<String>,
    /// How many data validations it has.
    pub validations: usize,
}

/// A table of a sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TableEntry {
    /// The names of its columns, in order.
    pub columns: Vec<String>,
    /// The name formulas call it by.
    pub name: String,
    /// Its cells, such as `Data!A1:C4`; `None` when the part states none.
    pub range: Option<String>,
}

impl WorkbookOutline {
    /// The outline as JSON.
    #[must_use = "this only returns the value"]
    pub fn to_json(&self) -> Value {
        json!({
            "sheets": self.sheets.iter().map(SheetOutline::to_json).collect::<Vec<_>>(),
            "tables": self.tables.iter().map(TableEntry::to_json).collect::<Vec<_>>(),
            "names": self.names.iter().map(NameEntry::to_json).collect::<Vec<_>>(),
            "drawn": self.drawn.iter().map(DrawnEntry::to_json).collect::<Vec<_>>(),
        })
    }
}

impl DrawnEntry {
    /// The entry as JSON.
    #[must_use = "this only returns the value"]
    pub fn to_json(&self) -> Value {
        let kind = match self.kind {
            DrawnKind::Chart => "chart",
            DrawnKind::PivotTable => "pivot_table",
        };
        json!({ "kind": kind, "part": self.part.as_str(), "range": self.range })
    }
}

impl NameEntry {
    /// The entry as JSON.
    #[must_use = "this only returns the value"]
    pub fn to_json(&self) -> Value {
        json!({ "name": self.name, "sheet": self.sheet, "refers_to": self.refers_to })
    }
}

impl SheetOutline {
    /// The used range as a formula names it, `Data!A1:G5`; the whole sheet, `Data!`, when it
    /// states none.
    #[must_use = "this only returns the value"]
    pub fn reference(&self) -> String {
        on_sheet(&self.name, self.used.as_deref().unwrap_or_default())
    }

    /// The entry as JSON.
    #[must_use = "this only returns the value"]
    pub fn to_json(&self) -> Value {
        let kind = match self.kind {
            SheetKind::Chartsheet => "chartsheet",
            SheetKind::Dialogsheet => "dialogsheet",
            SheetKind::Macrosheet => "macrosheet",
            SheetKind::Other => "other",
            SheetKind::Worksheet => "worksheet",
        };
        json!({
            "name": self.name,
            "kind": kind,
            "state": self.state.as_str(),
            "used": self.used,
            "merged": self.merged,
            "validations": self.validations,
            "conditional_formats": self.conditional_formats,
        })
    }
}

impl TableEntry {
    /// The entry as JSON.
    #[must_use = "this only returns the value"]
    pub fn to_json(&self) -> Value {
        json!({ "name": self.name, "range": self.range, "columns": self.columns })
    }
}

/// The outline of `xlsx`.
pub fn outline(xlsx: &Xlsx) -> Result<WorkbookOutline, EditError> {
    let package = xlsx.package();
    let entries = xlsx.sheets()?;
    let mut found = WorkbookOutline {
        drawn: Vec::new(),
        names: names(&package.tree_at(xlsx.workbook_part())?.root, &entries),
        sheets: Vec::new(),
        tables: Vec::new(),
    };
    for entry in entries {
        let root = package.tree_at(&entry.part)?.root;
        found.sheets.push(sheet_outline(&entry, &root));
        let is_worksheet = entry.kind == SheetKind::Worksheet;
        let sheet = Sheet::from(entry);
        for (_, part) in related(package, &sheet.part, &[table_definition::RELATIONSHIP_TYPE]) {
            found
                .tables
                .push(table(&sheet, &package.tree_at(&part)?.root));
        }
        for (_, part) in related(package, &sheet.part, &[drawings::RELATIONSHIP_TYPE]) {
            for (chart, cells) in charts(package, &part)? {
                found.drawn.push(DrawnEntry {
                    kind: DrawnKind::Chart,
                    part: chart,
                    range: cells.filter(|_| is_worksheet).map(|over| sheet.shown(over)),
                });
            }
        }
        for (_, part) in related(package, &sheet.part, &[pivot_table::RELATIONSHIP_TYPE]) {
            let pivot = package.tree_at(&part)?.root;
            let cells = child(&pivot, "location").and_then(range_of);
            found.drawn.push(DrawnEntry {
                kind: DrawnKind::PivotTable,
                part,
                range: cells.map(|over| sheet.shown(over)),
            });
        }
    }
    Ok(found)
}

/// The cells the anchor `anchor` of a drawing runs over: from the cell of its `xdr:from` to that
/// of its `xdr:to`, or its first cell when it has no `xdr:to`.
fn anchored(anchor: &Element) -> Option<Area> {
    let corner = |local: &str| {
        let marker = anchor
            .child_elements()
            .find(|found| is_named(found, XDR, local))?;
        let line = |axis: &str| {
            let written = marker
                .child_elements()
                .find(|found| is_named(found, XDR, axis))?;
            child_text(written)
                .trim()
                .parse::<u32>()
                .ok()?
                .checked_add(1)
        };
        Some((line("col")?, line("row")?))
    };
    let (left, top) = corner("from")?;
    let (right, bottom) = corner("to").unwrap_or((left, top));
    Some(Area::new(left, top, right, bottom))
}

/// The chart parts the drawing `part` shows, in its order, each with the cells it is anchored
/// over.
fn charts(package: &Package, part: &PartName) -> Result<Vec<(PartName, Option<Area>)>, EditError> {
    let root = package.tree_at(part)?.root;
    let kinds = [chart::RELATIONSHIP_TYPE, extended_chart::RELATIONSHIP_TYPE];
    let parts = related(package, part, &kinds);
    let mut found = Vec::new();
    for (_, anchor) in locations(&root) {
        if !["absoluteAnchor", "oneCellAnchor", "twoCellAnchor"]
            .iter()
            .any(|local| is_named(anchor, XDR, local))
        {
            continue;
        }
        for (_, element) in locations(anchor) {
            if &*element.name.local == "chart"
                && let Some(id) = attribute(element, R, "id")
                && let Some((_, shown)) = parts.iter().find(|(own, _)| own == id)
            {
                found.push((shown.clone(), anchored(anchor)));
            }
        }
    }
    Ok(found)
}

/// How many children `item` the child `list` of `root` has.
fn count(root: &Element, list: &str, item: &str) -> usize {
    sheet_children(root, list)
        .filter(|found| is_named(found, S, item))
        .count()
}

/// The defined names of the workbook part's root `root`, whose sheets are `sheets`.
fn names(root: &Element, sheets: &[SheetEntry]) -> Vec<NameEntry> {
    sheet_children(root, "definedNames")
        .filter(|found| is_named(found, S, "definedName"))
        .map(|found| {
            let position = attribute(found, "", "localSheetId")
                .and_then(|text| text.trim().parse::<u32>().ok());
            NameEntry {
                name: attribute(found, "", "name").unwrap_or_default().to_owned(),
                refers_to: child_text(found),
                sheet: sheets
                    .iter()
                    .find(|sheet| Some(sheet.position) == position)
                    .map(|sheet| sheet.name.clone()),
            }
        })
        .collect()
}

/// The cells the `ref` of `element` names.
fn range_of(element: &Element) -> Option<Area> {
    attribute(element, "", "ref").and_then(area)
}

/// The parts of the package `source` relates with one of `kinds`, each with its relationship's id,
/// passing over a target that is no valid part name.
fn related(
    package: &Package,
    source: &PartName,
    kinds: &[RelationshipType],
) -> Vec<(String, PartName)> {
    package
        .relationships_of(Some(source))
        .into_iter()
        .flatten()
        .filter(|found| kinds.iter().any(|kind| kind.matches(&found.type_uri)))
        .filter_map(|found| match found.target {
            Target::Part(part) if package.contains(&part) => Some((found.id, part)),
            Target::Part(_) | Target::External(_) | _ => None,
        })
        .collect()
}

/// The entry of the sheet `entry`, whose part's root is `root`.
fn sheet_outline(entry: &SheetEntry, root: &Element) -> SheetOutline {
    SheetOutline {
        conditional_formats: root
            .child_elements()
            .filter(|found| is_named(found, S, "conditionalFormatting"))
            .count(),
        kind: entry.kind,
        merged: count(root, "mergeCells", "mergeCell"),
        name: entry.name.clone(),
        state: entry.state,
        used: child(root, "dimension")
            .and_then(|dimension| attribute(dimension, "", "ref"))
            .map(str::to_owned),
        validations: count(root, "dataValidations", "dataValidation"),
    }
}

/// The table of `sheet` whose part's root is `root`.
fn table(sheet: &Sheet, root: &Element) -> TableEntry {
    let named = |element: &Element, local: &str| {
        unescape(attribute(element, "", local).unwrap_or_default()).into_owned()
    };
    TableEntry {
        columns: sheet_children(root, "tableColumns")
            .filter(|column| is_named(column, S, "tableColumn"))
            .map(|column| named(column, "name"))
            .collect(),
        name: named(root, "displayName"),
        range: range_of(root).map(|cells| sheet.shown(cells)),
    }
}
