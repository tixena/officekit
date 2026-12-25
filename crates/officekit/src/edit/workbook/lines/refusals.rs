//! What refuses an insert or a delete: a line the sheet does not have, a cell pushed off it, a cut
//! array formula, data table or table, a table's header row, a table's column that a query or a
//! slicer names, a comment pushed off the sheet, a sort map, and a chart, a pivot table or a
//! volatile dependency whose cells would move.

use officekit_xml::element::Element;
use officekit_xml::packaging::part_name::PartName;

use super::{Sheets, elsewhere, last_line, notes, parts_of_type, shifted, span, tables};
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::text::child_text;
use crate::edit::tree::{R, S, attribute, is_named, locations};
use crate::edit::workbook::cells::{blocked, cells, one};
use crate::edit::workbook::tables::table_parts;
use crate::edit::workbook::{child, related_parts, sheet_children};
use crate::parts::{
    chart, extended_chart, pivot_table, pivot_table_cache_definition, worksheet_sort_map,
};
use crate::xlsx::Xlsx;
use crate::xlsx::formula::same_name;
use crate::xlsx::formula::shift::{Axis, Change, Edit};
use crate::xlsx::reference::{Area, area};
use crate::xlsx::value::unescape;

pub const C: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const C15: &str = "http://schemas.microsoft.com/office/drawing/2012/chart";
const CX: &str = "http://schemas.microsoft.com/office/drawing/2014/chartex";

/// The elements of a chart that hold a formula, by the content type of its part.
pub const CHART_FORMULAS: [(&str, &[(&str, &str)]); 2] = [
    (chart::CONTENT_TYPE, &[(C, "f"), (C15, "f"), (C15, "sqref")]),
    (extended_chart::CONTENT_TYPE, &[(CX, "f")]),
];

/// The cells a pivot cache reads, as its definition names them.
struct Source {
    name: Option<String>,
    range: Option<String>,
    sheet: Option<String>,
}

/// Refuse `change` when something of the workbook does not allow it. `runs` are the changes made
/// for it, without the rows its tables keep.
///
/// # Errors
///
/// [`EditError::Blocked`], naming what refuses it.
pub fn check(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    change: &Change<'_>,
    runs: &[Change<'_>],
) -> Result<(), EditError> {
    lines(change)?;
    let sheet = &book.changed;
    let kind = &worksheet_sort_map::RELATIONSHIP_TYPE;
    if let Some(part) = session.related_from(&sheet.part, kind)? {
        return Err(EditError::Blocked {
            range: part.to_string(),
            reason: format!(
                "is the sort map of `{}`, which officekit does not move",
                sheet.name
            ),
        });
    }
    for run in runs {
        stored_cells(&session.read(&sheet.part)?.root, book, run)?;
        charts(session, run)?;
        pivot_tables(session, book, run)?;
        pivot_caches(session, book, run)?;
    }
    tables::check(session, book, change)?;
    for run in runs {
        notes::check(session, book, run)?;
        elsewhere::check(session, book, run)?;
    }
    Ok(())
}

/// Refuse a chart that reads cells which would move.
fn charts(session: &mut Session<Xlsx>, change: &Change<'_>) -> Result<(), EditError> {
    for (content_type, holders) in CHART_FORMULAS {
        for part in parts_of_type(session, content_type)? {
            for (_, element) in locations(&session.read(&part)?.root) {
                if holders
                    .iter()
                    .any(|(uri, local)| is_named(element, uri, local))
                {
                    let text = child_text(element);
                    stays(&text, None, change, &format!("is read by the chart {part}"))?;
                }
            }
        }
    }
    Ok(())
}

/// Whether `change` parts `cells`, or pushes some of them off the sheet.
const fn cuts(change: &Change<'_>, cells: Area) -> bool {
    let (first, last) = span(change.axis, cells);
    match change.edit {
        Edit::Delete { at, count } => {
            let end = at.saturating_add(count);
            at <= last && first < end && (first < at || end <= last)
        }
        Edit::Insert { at, count } => {
            at <= last && (first < at || last.saturating_add(count) > last_line(change.axis))
        }
    }
}

/// Refuse a change of no lines, or at a line no sheet has.
fn lines(change: &Change<'_>) -> Result<(), EditError> {
    let (Edit::Delete { at, count } | Edit::Insert { at, count }) = change.edit;
    let line = match change.axis {
        Axis::Columns => "column",
        Axis::Rows => "row",
    };
    let reason = if !(1..=last_line(change.axis)).contains(&at) {
        format!("has no {line} {at}")
    } else if count == 0 {
        format!("cannot change by a `count` of 0 {line}s")
    } else {
        return Ok(());
    };
    Err(EditError::Blocked {
        range: change.sheet.to_owned(),
        reason,
    })
}

/// The formula of the defined name `name`, the one of the sheet `sheet` before the workbook's.
fn name_formula(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    name: &str,
    sheet: Option<&str>,
) -> Result<Option<String>, EditError> {
    let main = session.file().workbook_part().clone();
    let root = &session.read(&main)?.root;
    let own = sheet
        .and_then(|given| book.names.iter().position(|held| same_name(held, given)))
        .map(|index| index.to_string());
    let find = |scope: Option<&str>| {
        sheet_children(root, "definedNames")
            .find(|element| {
                attribute(element, "", "localSheetId").map(str::trim) == scope
                    && attribute(element, "", "name").is_some_and(|held| same_name(held, name))
            })
            .map(child_text)
    };
    Ok(own
        .as_deref()
        .and_then(|index| find(Some(index)))
        .or_else(|| find(None)))
}

/// Refuse a pivot cache whose source would move.
fn pivot_caches(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    change: &Change<'_>,
) -> Result<(), EditError> {
    for part in parts_of_type(session, pivot_table_cache_definition::CONTENT_TYPE)? {
        let reads = format!("is the source of the pivot cache {part}");
        for source in sources(&session.read(&part)?.root) {
            if let Some((range, sheet)) = source.range.as_ref().zip(source.sheet.as_deref()) {
                stays(range, Some(sheet), change, &reads)?;
            } else if let Some(name) = &source.name {
                if let Some(range) = table_range(session, &book.changed.part, name)? {
                    named_stays(name, &range, Some(change.sheet), change, &reads)?;
                } else if let Some(text) =
                    name_formula(session, book, name, source.sheet.as_deref())?
                {
                    named_stays(name, &text, None, change, &reads)?;
                } else {
                    // The name stands for a table of another sheet, or for nothing.
                }
            } else {
                // The cache reads no cells of the workbook.
            }
        }
    }
    Ok(())
}

/// Refuse a pivot table of the changed sheet that would move.
fn pivot_tables(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    change: &Change<'_>,
) -> Result<(), EditError> {
    for part in related_parts(session, &book.changed.part, &pivot_table::RELATIONSHIP_TYPE) {
        let root = &session.read(&part)?.root;
        if let Some(range) =
            child(root, "location").and_then(|location| attribute(location, "", "ref"))
        {
            let reads = format!("is the place of the pivot table {part}");
            stays(range, Some(change.sheet), change, &reads)?;
        }
    }
    Ok(())
}

/// Refuse when the formula `text`, which the name `name` stands for, would move.
fn named_stays(
    name: &str,
    text: &str,
    own: Option<&str>,
    change: &Change<'_>,
    role: &str,
) -> Result<(), EditError> {
    if shifted(text, own, change, || name.to_owned())?.is_some() {
        return Err(EditError::Blocked {
            range: name.to_owned(),
            reason: format!("{role}, and its range would move"),
        });
    }
    Ok(())
}

/// The sources in this workbook the pivot cache definition `root` reads.
fn sources(root: &Element) -> Vec<Source> {
    let own = |element: &Element, local: &str| attribute(element, "", local).map(str::to_owned);
    locations(root)
        .into_iter()
        .map(|(_, element)| element)
        .filter(|element| {
            ["rangeSet", "worksheetSource"]
                .iter()
                .any(|local| is_named(element, S, local))
                && attribute(element, R, "id").is_none()
        })
        .map(|element| Source {
            name: own(element, "name"),
            range: own(element, "ref"),
            sheet: own(element, "sheet"),
        })
        .collect()
}

/// Refuse when the formula `text`, whose use `role` says, would move.
fn stays(text: &str, own: Option<&str>, change: &Change<'_>, role: &str) -> Result<(), EditError> {
    if shifted(text, own, change, || format!("`{text}`, which {role},"))?.is_some() {
        return Err(EditError::Blocked {
            range: text.to_owned(),
            reason: format!("{role}, and would move"),
        });
    }
    Ok(())
}

/// Refuse a change that cuts an array formula or a data table of the changed sheet `root`, or that
/// pushes a cell off it.
fn stored_cells(root: &Element, book: &Sheets, change: &Change<'_>) -> Result<(), EditError> {
    for (place, _, held) in cells(root) {
        if let Some(formula) = child(held, "f") {
            let kind = match attribute(formula, "", "t") {
                Some("array") => Some("an array formula"),
                Some("dataTable") => Some("a data table"),
                _ => None,
            };
            let range = attribute(formula, "", "ref")
                .and_then(area)
                .unwrap_or_else(|| one(place));
            if let Some(shown) = kind.filter(|_| cuts(change, range)) {
                return Err(blocked(
                    &book.changed,
                    range,
                    format!("is the range of {shown}, which changes only as a whole"),
                ));
            }
        }
        if cuts(change, one(place)) {
            return Err(blocked(
                &book.changed,
                one(place),
                "would be pushed past the sheet's last row or column",
            ));
        }
    }
    Ok(())
}

/// The range of the table `name` of the sheet `sheet`; `None` when it has no such table.
fn table_range(
    session: &mut Session<Xlsx>,
    sheet: &PartName,
    name: &str,
) -> Result<Option<String>, EditError> {
    for part in table_parts(session, sheet) {
        let root = &session.read(&part)?.root;
        if attribute(root, "", "displayName").is_some_and(|held| same_name(&unescape(held), name)) {
            return Ok(attribute(root, "", "ref").map(str::to_owned));
        }
    }
    Ok(None)
}
