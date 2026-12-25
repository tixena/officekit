//! The other references an insert or a delete moves: filters and sorts with the columns they count,
//! protected ranges, watched cells, scenarios, custom views, the extension list, the parts of
//! single-cell tables and of named sheet views, and the ranges a consolidation reads.

#[cfg(test)]
mod tests;

use alloc::collections::BTreeMap;
use core::iter;

use officekit_xml::element::{Element, Node};
use officekit_xml::packaging::part_name::PartName;

use super::formats::{X14, XM, is_rule, outside_cells};
use super::ranges::{left_cell, move_view};
use super::{Sheets, moved_area, range_text, shifted};
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::text::child_text;
use crate::edit::tree::{Loc, R, S, at_mut, attribute, is_named, set_attribute};
use crate::edit::workbook::cells::{drop_attributes, one};
use crate::edit::workbook::reference::{Sheet, area_text};
use crate::edit::workbook::tables::table_parts;
use crate::edit::workbook::{child, children_mut, related_parts, sheet_children};
use crate::parts::{named_sheet_views, single_cell_table_definitions};
use crate::xlsx::Xlsx;
use crate::xlsx::formula::same_name;
use crate::xlsx::formula::shift::{Axis, Change};
use crate::xlsx::reference::{Area, CellReference, area};

const XLRD2: &str = "http://schemas.microsoft.com/office/spreadsheetml/2017/richdata2";
const XNSV: &str = "http://schemas.microsoft.com/office/spreadsheetml/2019/namedsheetviews";

/// The elements that name cells of their sheet, each with the attribute that does. One left with
/// no cell goes, but `scenarios`, which loses the attribute: its scenarios do not depend on it.
const REFERENCES: [(&str, &str, &str); 16] = [
    (S, "autoFilter", "ref"),
    (S, "cellSmartTags", "r"),
    (S, "cellWatch", "r"),
    (S, "ignoredError", "sqref"),
    (S, "inputCells", "r"),
    (S, "protectedRange", "sqref"),
    (S, "scenarios", "sqref"),
    (S, "singleXmlCell", "r"),
    (S, "sortCondition", "ref"),
    (S, "sortState", "ref"),
    (S, "webPublishItem", "sourceRef"),
    (X14, "sortCondition", "ref"),
    (XLRD2, "richSortCondition", "ref"),
    (XNSV, "nsvFilter", "ref"),
    (XNSV, "richSortCondition", "ref"),
    (XNSV, "sortCondition", "ref"),
];

/// The elements whose `colId` counts from the first column of the filter that holds them.
const COLUMN_IDS: [(&str, &str); 4] = [
    (S, "filterColumn"),
    (XNSV, "columnFilter"),
    (XNSV, "filter"),
    (XNSV, "sortRule"),
];

/// The elements that go with the last child of a name; with the last of any for `None`.
const HOLDERS: [(&str, &str, Option<&str>); 15] = [
    (S, "cellWatches", Some("cellWatch")),
    (S, "ext", None),
    (S, "extLst", None),
    (S, "ignoredErrors", Some("ignoredError")),
    (S, "protectedRanges", Some("protectedRange")),
    (S, "scenario", Some("inputCells")),
    (S, "scenarios", Some("scenario")),
    (S, "singleXmlCells", Some("singleXmlCell")),
    (S, "smartTags", Some("cellSmartTags")),
    (S, "webPublishItems", Some("webPublishItem")),
    (X14, "ignoredErrors", Some("ignoredError")),
    (X14, "protectedRanges", Some("protectedRange")),
    (X14, "sparklineGroup", Some("sparklines")),
    (X14, "sparklineGroups", Some("sparklineGroup")),
    (X14, "sparklines", Some("sparkline")),
];

/// The first column of a filter's range, before the change and after it.
#[derive(Clone, Copy)]
struct Origin {
    new: u32,
    old: u32,
}

impl Origin {
    /// The origin of a filter over `cells`; `None` when no cell of it is left.
    fn of(cells: Area, change: &Change<'_>) -> Option<Self> {
        Some(Self {
            new: moved_area(change, cells)?.first_column,
            old: cells.first_column,
        })
    }
}

/// Moves what the elements of one part name.
struct Mover<'change> {
    change: &'change Change<'change>,
    /// The origin of each table of the sheet by its id, for a view's filter that states no range.
    tables: BTreeMap<String, Origin>,
}

impl Mover<'_> {
    /// Move the cells `element` and those under it name; whether it is left. `origin` is that of
    /// the filter that holds it.
    fn keep(&self, element: &mut Element, origin: Option<Origin>) -> bool {
        if let Some(from) = origin
            && COLUMN_IDS
                .iter()
                .any(|(uri, local)| is_named(element, uri, local))
            && !self.keep_column(element, from)
        {
            return false;
        }
        let mut inner = origin;
        if let Some((_, _, name)) = REFERENCES
            .iter()
            .find(|(uri, local, _)| is_named(element, uri, local))
        {
            if let Some(text) = attribute(element, "", name).map(str::to_owned) {
                if is_filter(element) {
                    inner = area(&text).and_then(|cells| Origin::of(cells, self.change));
                }
                match moved_ranges(&text, self.change) {
                    Some(moved) if moved == text => {}
                    Some(moved) => set_attribute(element, "", "", name, &moved),
                    None if is_named(element, S, "scenarios") => {
                        drop_attributes(element, &[name]);
                    }
                    None => return false,
                }
            } else if is_filter(element) {
                inner = attribute(element, "", "tableId")
                    .and_then(|id| self.tables.get(id.trim()))
                    .copied();
            } else {
                // The element names no cells.
            }
        }
        for node in &mut element.children {
            if let Node::Element(held) = node
                && is_named(held, XM, "sqref")
            {
                let text = child_text(held);
                let Some(moved) = moved_ranges(&text, self.change) else {
                    return false;
                };
                if moved != text {
                    held.children = vec![Node::Text(moved)];
                }
            }
        }
        if is_named(element, S, "customSheetView") {
            move_view(element, self.change);
        }
        self.keep_children(element, inner)
    }

    /// Move what the children of `element` name; whether `element` is left. The cells and the rules
    /// of a sheet are not looked at.
    fn keep_children(&self, element: &mut Element, origin: Option<Origin>) -> bool {
        let removed = retain(element, |held| {
            is_named(held, S, "sheetData") || is_rule(held) || self.keep(held, origin)
        });
        if removed.is_empty() {
            return true;
        }
        if is_named(element, S, "scenarios") {
            for name in ["current", "show"] {
                move_index(element, name, &removed);
            }
        }
        HOLDERS
            .iter()
            .find(|(uri, local, _)| is_named(element, uri, local))
            .is_none_or(|(_, _, needed)| {
                element
                    .child_elements()
                    .any(|held| needed.is_none_or(|local| &*held.name.local == local))
            })
    }

    /// Move the `colId` of `element`, counted from `origin`; whether its column is left.
    fn keep_column(&self, element: &mut Element, origin: Origin) -> bool {
        if self.change.axis == Axis::Rows {
            return true;
        }
        let Some(id) =
            attribute(element, "", "colId").and_then(|text| text.trim().parse::<u32>().ok())
        else {
            return true;
        };
        let column = origin.old.saturating_add(id);
        let Some((moved, _)) = self.change.lines(column, column) else {
            return false;
        };
        let new = moved.saturating_sub(origin.new);
        if new != id {
            set_attribute(element, "", "", "colId", &new.to_string());
        }
        true
    }
}

/// Move what the changed sheet, its single-cell tables and its named views name, and the formulas
/// of every sheet's extension list and the sources of every sheet's consolidation.
///
/// # Errors
///
/// [`EditError::Blocked`], naming the sheet, for a formula that cannot be moved.
pub fn change(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    change: &Change<'_>,
) -> Result<(), EditError> {
    for sheet in iter::once(&book.changed).chain(&book.others) {
        extension_formulas(session, sheet, change)?;
        sources(session, sheet, change)?;
    }
    let sheet = &book.changed.part;
    let root = &mut session.tree(sheet)?.root;
    for properties in children_mut(root, "sheetPr") {
        move_anchor(properties, change);
    }
    move_held(root, change);
    for part in related_parts(
        session,
        sheet,
        &single_cell_table_definitions::RELATIONSHIP_TYPE,
    ) {
        if !move_held(&mut session.tree(&part)?.root, change) {
            session.remove_part(&part)?;
        }
    }
    let views = related_parts(session, sheet, &named_sheet_views::RELATIONSHIP_TYPE);
    if !views.is_empty() {
        let mover = Mover {
            change,
            tables: table_origins(session, book, change)?,
        };
        for part in views {
            mover.keep_children(&mut session.tree(&part)?.root, None);
        }
    }
    Ok(())
}

/// Move what the elements under `root` name, the root of a sheet or of a part of it; whether `root`
/// holds what its schema requires.
pub fn move_held(root: &mut Element, change: &Change<'_>) -> bool {
    let mover = Mover {
        change,
        tables: BTreeMap::new(),
    };
    mover.keep_children(root, None)
}

/// Move the formulas of the extension list of `sheet` but those of its rules.
fn extension_formulas(
    session: &mut Session<Xlsx>,
    sheet: &Sheet,
    change: &Change<'_>,
) -> Result<(), EditError> {
    let mut moved: Vec<(Loc, String)> = Vec::new();
    let mut rule: Option<Loc> = None;
    for (loc, element) in outside_cells(&session.read(&sheet.part)?.root) {
        if rule.as_ref().is_some_and(|held| loc.starts_with(held)) {
            continue;
        }
        if is_rule(element) {
            rule = Some(loc);
        } else if is_named(element, XM, "f") {
            let text = child_text(element);
            let shown = || format!("{}, in `{text}`,", sheet.name);
            if let Some(written) = shifted(&text, Some(&sheet.name), change, shown)? {
                moved.push((loc, written));
            }
        } else {
            // Nothing else of an extension holds a formula.
        }
    }
    if !moved.is_empty() {
        let root = &mut session.tree(&sheet.part)?.root;
        for (loc, text) in moved {
            if let Some(element) = at_mut(root, &loc) {
                element.children = vec![Node::Text(text)];
            }
        }
    }
    Ok(())
}

/// Whether the columns under `element` count from the first one of its range.
fn is_filter(element: &Element) -> bool {
    is_named(element, S, "autoFilter") || is_named(element, XNSV, "nsvFilter")
}

/// Whether `element` is a source range on the changed sheet of this workbook.
fn is_source(element: &Element, change: &Change<'_>) -> bool {
    is_named(element, S, "dataRef")
        && attribute(element, R, "id").is_none()
        && attribute(element, "", "sheet").is_some_and(|sheet| same_name(sheet, change.sheet))
}

/// Move the range the views of a sheet scroll from, which its `properties` name.
fn move_anchor(properties: &mut Element, change: &Change<'_>) {
    if let Some(text) = attribute(properties, "", "syncRef").map(str::to_owned)
        && let Some(cells) = area(&text)
    {
        let moved = moved_ranges(&text, change).unwrap_or_else(|| {
            let corner = CellReference::new(cells.first_column, cells.first_row);
            let to = left_cell(corner, change);
            area_text(one((to.row, to.column)))
        });
        if moved != text {
            set_attribute(properties, "", "", "syncRef", &moved);
        }
    }
}

/// Move the attribute `name` of `list`, the index of one of its children, of which those at
/// `removed` are gone; it goes with the one it names.
fn move_index(list: &mut Element, name: &str, removed: &[usize]) {
    if let Some(index) =
        attribute(list, "", name).and_then(|text| text.trim().parse::<usize>().ok())
    {
        if removed.contains(&index) {
            drop_attributes(list, &[name]);
        } else {
            let before = removed.iter().filter(|place| **place < index).count();
            set_attribute(list, "", "", name, &(index - before).to_string());
        }
    }
}

/// The ranges `text`, with spaces between them, after `change`; `None` when no cell of them is
/// left. A text that names no cells stays.
fn moved_ranges(text: &str, change: &Change<'_>) -> Option<String> {
    let stated = text
        .split_whitespace()
        .map(|part| Some((part, area(part)?)))
        .collect::<Option<Vec<(&str, Area)>>>()
        .unwrap_or_default();
    let moved: Vec<(&str, Area)> = stated
        .iter()
        .filter_map(|(part, cells)| Some((*part, moved_area(change, *cells)?)))
        .collect();
    if moved == stated {
        return Some(text.to_owned());
    }
    let written: Vec<String> = moved
        .iter()
        .map(|(part, cells)| range_text(*cells, part))
        .collect();
    (!written.is_empty()).then(|| written.join(" "))
}

/// Remove from the named views of the sheet `sheet` the filters of the table whose id is `table`.
pub fn remove_view_filters(
    session: &mut Session<Xlsx>,
    sheet: &PartName,
    table: &str,
) -> Result<(), EditError> {
    for part in related_parts(session, sheet, &named_sheet_views::RELATIONSHIP_TYPE) {
        for node in &mut session.tree(&part)?.root.children {
            if let Node::Element(view) = node {
                retain(view, |held| {
                    !is_named(held, XNSV, "nsvFilter")
                        || attribute(held, "", "tableId").map(str::trim) != Some(table.trim())
                });
            }
        }
    }
    Ok(())
}

/// Keep each child element of `list` that `keep` says, with the `count` it states; the places among
/// its child elements of those removed.
pub fn retain<K>(list: &mut Element, mut keep: K) -> Vec<usize>
where
    K: FnMut(&mut Element) -> bool,
{
    let mut removed = Vec::new();
    let mut index = 0;
    list.children.retain_mut(|node| {
        let Node::Element(element) = node else {
            return true;
        };
        let is_kept = keep(element);
        if !is_kept {
            removed.push(index);
        }
        index += 1;
        is_kept
    });
    if !removed.is_empty() && attribute(list, "", "count").is_some() {
        let count = list.child_elements().count();
        set_attribute(list, "", "", "count", &count.to_string());
    }
    removed
}

/// Move the ranges of the changed sheet the consolidation of `sheet` reads.
fn sources(
    session: &mut Session<Xlsx>,
    sheet: &Sheet,
    change: &Change<'_>,
) -> Result<(), EditError> {
    let root = &session.read(&sheet.part)?.root;
    let is_read = child(root, "dataConsolidate").is_some_and(|consolidated| {
        sheet_children(consolidated, "dataRefs").any(|source| is_source(source, change))
    });
    if !is_read {
        return Ok(());
    }
    let tree = &mut session.tree(&sheet.part)?.root;
    for consolidated in children_mut(tree, "dataConsolidate") {
        for list in children_mut(consolidated, "dataRefs") {
            retain(list, |source| {
                if !is_source(source, change) {
                    return true;
                }
                let Some(text) = attribute(source, "", "ref").map(str::to_owned) else {
                    return true;
                };
                let Some(moved) = moved_ranges(&text, change) else {
                    return false;
                };
                if moved != text {
                    set_attribute(source, "", "", "ref", &moved);
                }
                true
            });
        }
    }
    Ok(())
}

/// The origin of each table of the changed sheet, not moved yet, by its id.
fn table_origins(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    change: &Change<'_>,
) -> Result<BTreeMap<String, Origin>, EditError> {
    let mut found = BTreeMap::new();
    for part in table_parts(session, &book.changed.part) {
        let root = &session.read(&part)?.root;
        if let Some(id) = attribute(root, "", "id")
            && let Some(origin) = attribute(root, "", "ref")
                .and_then(area)
                .and_then(|cells| Origin::of(cells, change))
        {
            found.insert(id.trim().to_owned(), origin);
        }
    }
    Ok(found)
}
