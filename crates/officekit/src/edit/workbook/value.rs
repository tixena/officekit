//! What an operation writes into a cell, and the cell formats that show a date and wrap a text.

use officekit_xml::conformance::ConformanceClass;
use officekit_xml::element::{Element, Node};
use officekit_xml::values::DateTime;
use officekit_xml::values::parse::boolean;
use serde_json::Value;

use super::{child, child_place, children_mut, new_element, related_or_added, sheet_children};
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::tree::{S, attribute, is_named, set_attribute};
use crate::parts::styles;
use crate::xlsx::Xlsx;
use crate::xlsx::format::builtin_code;
use crate::xlsx::number_format::{DateShown, DateSystem, NumberFormat, cell_date, date_serial};

/// The children of `styleSheet` that come after `cellXfs` in its schema sequence.
const AFTER_FORMATS: [&str; 5] = ["cellStyles", "dxfs", "tableStyles", "colors", "extLst"];

/// The attributes of the cell format a workbook with none shows its cells with.
const DEFAULT_FORMAT: [(&str, &str); 5] = [
    ("numFmtId", "0"),
    ("fontId", "0"),
    ("fillId", "0"),
    ("borderId", "0"),
    ("xfId", "0"),
];

/// The styles of a workbook that has none: one font, the two fills every workbook has, one empty
/// border and one cell format.
const MINIMAL: &str = concat!(
    r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#,
    r#"<fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts>"#,
    r#"<fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills>"#,
    r#"<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>"#,
    r#"<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>"#,
    r#"<cellXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/></cellXfs>"#,
    "</styleSheet>",
);

/// What `set_cells` writes into one cell.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum CellInput {
    /// `true` or `false`.
    Boolean(bool),
    /// Nothing: the cell's value and formula are removed and its format kept.
    Clear,
    /// A date, with its time of day when that is not midnight; a zone is ignored.
    Date(DateTime),
    /// A formula, with or without a leading `=`.
    Formula(String),
    /// A number.
    Number(f64),
    /// Text, never read as a formula or a date.
    Text(String),
}

impl CellInput {
    /// The input a JSON value gives: a string, a number, a boolean, `null`, `{"formula": "…"}` or
    /// `{"date": "…"}`.
    pub(super) fn from_json(value: &Value) -> Result<Self, EditError> {
        let wrong = || EditError::Batch(format!("{value} is no cell's value"));
        match value {
            Value::Null => Ok(Self::Clear),
            Value::Bool(logical) => Ok(Self::Boolean(*logical)),
            Value::Number(number) => number.as_f64().map(Self::Number).ok_or_else(wrong),
            Value::String(text) => Ok(Self::Text(text.clone())),
            Value::Object(fields) if fields.len() == 1 => {
                let field = |key: &str| fields.get(key).and_then(Value::as_str);
                if let Some(formula) = field("formula") {
                    return Ok(Self::Formula(formula.to_owned()));
                }
                field("date")
                    .filter(|text| text.contains('-'))
                    .and_then(|text| cell_date(text, false))
                    .map(Self::Date)
                    .ok_or_else(wrong)
            }
            Value::Array(_) | Value::Object(_) => Err(wrong()),
        }
    }
}

/// The index of the cell format that shows what `shown` says of a date and is else the format at
/// index `base`, added when the workbook has none; `None` when `base` shows dates already.
pub fn date_format(
    session: &mut Session<Xlsx>,
    base: u32,
    shown: DateShown,
) -> Result<Option<u32>, EditError> {
    format_with(session, base, |root, entry| {
        if shows_date(root, entry) {
            return None;
        }
        let mut wanted = entry.clone();
        let id = match shown {
            DateShown::Date => "14",
            DateShown::DateTime => "22",
        };
        set_attribute(&mut wanted, "", "", "numFmtId", id);
        set_attribute(&mut wanted, "", "", "applyNumberFormat", "1");
        Some(wanted)
    })
}

/// The index of the cell format that wraps its text and is else the format at index `base`, added
/// when the workbook has none; `None` when `base` wraps already.
pub fn wrapped_format(session: &mut Session<Xlsx>, base: u32) -> Result<Option<u32>, EditError> {
    format_with(session, base, |_, entry| {
        if wraps(entry) {
            return None;
        }
        let mut wanted = entry.clone();
        set_wrap(&mut wanted);
        Some(wanted)
    })
}

/// The index of the cell format `change` makes, given the styles root, of the format at index
/// `base` or of the default one when there is none; added when the workbook has no equal one.
/// `None` when `change` gives none.
fn format_with<F>(
    session: &mut Session<Xlsx>,
    base: u32,
    change: F,
) -> Result<Option<u32>, EditError>
where
    F: FnOnce(&Element, &Element) -> Option<Element>,
{
    // Strict calls a border's sides by the reading direction.
    let minimal = if session.class() == ConformanceClass::Strict {
        MINIMAL.replace("<left/><right/>", "<start/><end/>")
    } else {
        MINIMAL.to_owned()
    };
    let part = related_or_added(
        session,
        &styles::RELATIONSHIP_TYPE,
        styles::CONTENT_TYPE,
        "/xl/styles{}.xml",
        &minimal,
    )?;
    let root = &session.read(&part)?.root;
    let entries: Vec<&Element> = sheet_children(root, "cellXfs")
        .filter(|entry| is_named(entry, S, "xf"))
        .collect();
    let prefix = root.name.prefix.to_string();
    let default = default_format(&prefix);
    let own = usize::try_from(base)
        .ok()
        .and_then(|index| entries.get(index).copied())
        .unwrap_or(&default);
    let Some(wanted) = change(root, own) else {
        return Ok(None);
    };
    let index = entries.iter().position(|entry| same_format(entry, &wanted));
    let count = entries.len();
    if let Some(found) = index {
        return Ok(u32::try_from(found).ok());
    }
    let written = &mut session.tree(&part)?.root;
    let place = formats_place(written, &prefix);
    let Some(Node::Element(formats)) = written.children.get_mut(place) else {
        return Ok(None);
    };
    let mut total = count;
    if count == 0 {
        formats.children.push(Node::Element(default));
        total += 1;
    }
    formats.children.push(Node::Element(wanted));
    if attribute(formats, "", "count").is_some() {
        set_attribute(formats, "", "", "count", &(total + 1).to_string());
    }
    Ok(u32::try_from(total).ok())
}

/// The serial date-time of `date` in `system`, and what of a date it states; `None` for a date
/// outside the system's limits.
pub fn serial(date: &DateTime, system: DateSystem) -> Option<(f64, DateShown)> {
    let day = date_serial(date.year.into(), date.month.into(), date.day.into(), system)?;
    let seconds =
        (u32::from(date.hour) * 60 + u32::from(date.minute)) * 60 + u32::from(date.second);
    let shown = if seconds == 0 && date.nanosecond == 0 {
        DateShown::Date
    } else {
        DateShown::DateTime
    };
    let time = (f64::from(seconds) + f64::from(date.nanosecond) / 1e9_f64) / 86_400.0_f64;
    Some((f64::from(i32::try_from(day).ok()?) + time, shown))
}

fn default_format(prefix: &str) -> Element {
    let mut format = new_element(prefix, "xf");
    for (local, value) in DEFAULT_FORMAT {
        set_attribute(&mut format, "", "", local, value);
    }
    format
}

/// The place of `cellXfs` among the children of `root`, put in when there is none.
fn formats_place(root: &mut Element, prefix: &str) -> usize {
    if let Some(place) = child_place(root, "cellXfs") {
        return place;
    }
    let place = root
        .children
        .iter()
        .position(|node| {
            matches!(node, Node::Element(element)
                if AFTER_FORMATS.iter().any(|local| is_named(element, S, local)))
        })
        .unwrap_or(root.children.len());
    root.children
        .insert(place, Node::Element(new_element(prefix, "cellXfs")));
    place
}

/// Whether two cell formats state the same, whatever the order of their attributes.
fn same_format(one: &Element, other: &Element) -> bool {
    one.attributes.len() == other.attributes.len()
        && one
            .attributes
            .iter()
            .all(|attribute| other.attributes.contains(attribute))
        && one.child_elements().eq(other.child_elements())
}

/// Make the cell format `format` wrap its text, the rest of its alignment kept.
fn set_wrap(format: &mut Element) {
    if child(format, "alignment").is_none() {
        let alignment = new_element(&format.name.prefix, "alignment");
        // The schema puts `alignment` before the other children of `xf`.
        format.children.insert(0, Node::Element(alignment));
    }
    if let Some(alignment) = children_mut(format, "alignment").next() {
        set_attribute(alignment, "", "", "wrapText", "1");
    }
    set_attribute(format, "", "", "applyAlignment", "1");
}

/// Whether the number format of the cell format `entry` of the styles `root` shows a date.
fn shows_date(root: &Element, entry: &Element) -> bool {
    let Some(id) = attribute(entry, "", "numFmtId").and_then(|text| text.trim().parse().ok())
    else {
        return false;
    };
    let own = sheet_children(root, "numFmts")
        .find(|format| {
            attribute(format, "", "numFmtId").and_then(|text| text.trim().parse().ok()) == Some(id)
        })
        .and_then(|format| attribute(format, "", "formatCode"));
    own.or_else(|| builtin_code(id))
        .and_then(|code| NumberFormat::parse(code).ok())
        .is_some_and(|format| format.date_shown().is_some())
}

/// Whether the cell format `entry` wraps its text.
fn wraps(entry: &Element) -> bool {
    child(entry, "alignment")
        .and_then(|alignment| attribute(alignment, "", "wrapText"))
        .and_then(boolean)
        .unwrap_or(false)
}
