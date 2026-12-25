//! What an insert or a delete would have to move and does not: conditional formats and data
//! validations; tables, filters, page breaks and the other ranges; comments and what is drawn over
//! the cells. Each refuses the operation.

use officekit_xml::element::{Element, Node};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::RelationshipType;

use super::{Sheets, parts_of_type, shifted};
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::text::child_text;
use crate::edit::tree::{R, S, attribute, is_named, locations};
use crate::edit::workbook::related_parts;
use crate::parts::{
    chart_drawing, control_properties, drawings, named_sheet_views, single_cell_table_definitions,
    spreadsheet_comments, table_definition, vml_drawing, worksheet_threaded_comments,
};
use crate::xlsx::Xlsx;
use crate::xlsx::formula::shift::Change;

const A14: &str = "http://schemas.microsoft.com/office/drawing/2010/main";
const X14: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
const XM: &str = "http://schemas.microsoft.com/office/excel/2006/main";
const XVML: &str = "urn:schemas-microsoft-com:office:excel";

/// The elements of the changed sheet that are not moved: rules, then ranges, then what is drawn.
const ELEMENTS: [(&str, &str); 22] = [
    (S, "conditionalFormatting"),
    (S, "dataValidations"),
    (X14, "conditionalFormattings"),
    (X14, "dataValidations"),
    (S, "autoFilter"),
    (S, "cellWatches"),
    (S, "colBreaks"),
    (S, "customSheetViews"),
    (S, "dataConsolidate"),
    (S, "ignoredErrors"),
    (S, "protectedRanges"),
    (S, "rowBreaks"),
    (S, "scenarios"),
    (S, "smartTags"),
    (S, "sortState"),
    (S, "webPublishItems"),
    (XM, "f"),
    (XM, "sqref"),
    (S, "controls"),
    (S, "drawing"),
    (S, "legacyDrawing"),
    (S, "oleObjects"),
];

/// The parts of the changed sheet that are not moved: ranges, then what is drawn.
const PARTS: [RelationshipType; 6] = [
    named_sheet_views::RELATIONSHIP_TYPE,
    single_cell_table_definitions::RELATIONSHIP_TYPE,
    table_definition::RELATIONSHIP_TYPE,
    drawings::RELATIONSHIP_TYPE,
    spreadsheet_comments::RELATIONSHIP_TYPE,
    worksheet_threaded_comments::RELATIONSHIP_TYPE,
];

/// The elements of a sheet whose text is a formula: rules, then the extension list's.
const SHEET_TEXTS: [(&str, &str); 4] =
    [(S, "formula"), (S, "formula1"), (S, "formula2"), (XM, "f")];

/// The attributes of a sheet's elements that hold a formula: rules, then controls and objects.
const SHEET_ATTRIBUTES: [(&str, &str, &str); 5] = [
    (S, "cfvo", "val"),
    (S, "controlPr", "linkedCell"),
    (S, "controlPr", "listFillRange"),
    (S, "controlPr", "macro"),
    (S, "objectPr", "macro"),
];

/// The elements of a VML shape whose text is a formula.
const VML_TEXTS: [(&str, &str); 6] = [
    (XVML, "FmlaGroup"),
    (XVML, "FmlaLink"),
    (XVML, "FmlaMacro"),
    (XVML, "FmlaPict"),
    (XVML, "FmlaRange"),
    (XVML, "FmlaTxbx"),
];

/// The attributes of a control properties part that hold a formula.
const CONTROL_ATTRIBUTES: [(&str, &str, &str); 4] = [
    (X14, "formControlPr", "fmlaGroup"),
    (X14, "formControlPr", "fmlaLink"),
    (X14, "formControlPr", "fmlaRange"),
    (X14, "formControlPr", "fmlaTxbx"),
];

/// Refuse `change` when the changed sheet holds something not moved, or when a formula of such a
/// thing elsewhere names cells that would move.
///
/// # Errors
///
/// [`EditError::Blocked`], naming the sheet or the part and what it holds.
pub fn check(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    change: &Change<'_>,
) -> Result<(), EditError> {
    let changed = &book.changed;
    if let Some(local) = held_element(&session.read(&changed.part)?.root) {
        return Err(unmoved(&changed.name, &format!("`{local}`")));
    }
    for kind in &PARTS {
        if let Some(part) = related_parts(session, &changed.part, kind).first() {
            return Err(unmoved(&changed.name, &format!("the part {part}")));
        }
    }
    for sheet in &book.others {
        let root = &session.read(&sheet.part)?.root;
        for element in outside_cells(root) {
            stays(
                &formulas(element, &SHEET_TEXTS, &SHEET_ATTRIBUTES),
                &sheet.name,
                change,
            )?;
            data_reference(element, &sheet.name, change)?;
        }
    }
    parts(session, change)
}

/// Refuse the source range `element`, a `dataRef` of the sheet `holder`, when it would move.
fn data_reference(element: &Element, holder: &str, change: &Change<'_>) -> Result<(), EditError> {
    if is_named(element, S, "dataRef")
        && attribute(element, R, "id").is_none()
        && let Some(range) = attribute(element, "", "ref")
        && let Some(sheet) = attribute(element, "", "sheet")
        && shifted(range, Some(sheet), change, || holder.to_owned())?.is_some()
    {
        return Err(unmoved(
            holder,
            &format!("a `dataRef` to `{sheet}`, {range}"),
        ));
    }
    Ok(())
}

/// The formulas `element` holds: its text when it is one of `texts`, and those of `attributes` it
/// has.
fn formulas(
    element: &Element,
    texts: &[(&str, &str)],
    attributes: &[(&str, &str, &str)],
) -> Vec<String> {
    let text = texts
        .iter()
        .any(|(uri, local)| is_named(element, uri, local))
        .then(|| child_text(element));
    let given = attributes
        .iter()
        .filter(|(uri, local, _)| is_named(element, uri, local))
        .filter_map(|(_, _, name)| attribute(element, "", name).map(str::to_owned));
    text.into_iter().chain(given).collect()
}

/// The name of the first element of the worksheet `root` that is not moved.
fn held_element(root: &Element) -> Option<String> {
    outside_cells(root).into_iter().find_map(|element| {
        if is_named(element, S, "sheetPr") && attribute(element, "", "syncRef").is_some() {
            return Some("syncRef".to_owned());
        }
        ELEMENTS
            .iter()
            .any(|(uri, local)| is_named(element, uri, local))
            .then(|| element.name.local.to_string())
    })
}

/// Every element under the sheet `root` but its cells, in document order.
fn outside_cells(root: &Element) -> Vec<&Element> {
    let mut found = Vec::new();
    let mut stack = vec![root];
    while let Some(element) = stack.pop() {
        found.push(element);
        stack.extend(element.children.iter().rev().filter_map(|node| {
            if let Node::Element(child) = node
                && !is_named(child, S, "sheetData")
            {
                Some(child)
            } else {
                None
            }
        }));
    }
    found
}

/// Refuse when a formula of a table, a control or a shape of any sheet names cells that would move.
fn parts(session: &mut Session<Xlsx>, change: &Change<'_>) -> Result<(), EditError> {
    for part in parts_of_type(session, table_definition::CONTENT_TYPE)? {
        let texts = [(S, "calculatedColumnFormula"), (S, "totalsRowFormula")];
        part_stays(session, &part, change, |element| {
            formulas(element, &texts, &[])
        })?;
    }
    for part in parts_of_type(session, control_properties::CONTENT_TYPE)? {
        part_stays(session, &part, change, |element| {
            formulas(element, &[], &CONTROL_ATTRIBUTES)
        })?;
    }
    for content_type in [drawings::CONTENT_TYPE, chart_drawing::CONTENT_TYPE] {
        for part in parts_of_type(session, content_type)? {
            part_stays(session, &part, change, |element| {
                let mut found = formulas(element, &[], &[(A14, "cameraTool", "cellRange")]);
                found.extend(attribute(element, "", "textlink").map(str::to_owned));
                found
            })?;
        }
    }
    for part in parts_of_type(session, vml_drawing::CONTENT_TYPE)? {
        // A part with no formula is not parsed, so one that is not well-formed refuses nothing.
        let bytes = session.file().package().part_bytes(&part)?;
        if bytes.windows(4).any(|window| window == b"Fmla") {
            part_stays(session, &part, change, |element| {
                formulas(element, &VML_TEXTS, &[])
            })?;
        }
    }
    Ok(())
}

/// Refuse when a formula `held` gives of an element of `part` names cells that would move.
fn part_stays<H>(
    session: &mut Session<Xlsx>,
    part: &PartName,
    change: &Change<'_>,
    held: H,
) -> Result<(), EditError>
where
    H: Fn(&Element) -> Vec<String>,
{
    for (_, element) in locations(&session.read(part)?.root) {
        stays(&held(element), part.as_str(), change)?;
    }
    Ok(())
}

/// Refuse when one of `texts`, formulas `holder` holds, names cells that would move.
fn stays(texts: &[String], holder: &str, change: &Change<'_>) -> Result<(), EditError> {
    for text in texts {
        if shifted(text, None, change, || format!("{holder}, in `{text}`,"))?.is_some() {
            return Err(unmoved(holder, &format!("the formula `{text}`")));
        }
    }
    Ok(())
}

/// The refusal of `what`, which `holder` holds.
fn unmoved(holder: &str, what: &str) -> EditError {
    EditError::Blocked {
        range: holder.to_owned(),
        reason: format!("holds {what}, which officekit does not move yet"),
    }
}
