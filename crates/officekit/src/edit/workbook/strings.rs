//! The shared string table: the entry of a text, reused or added, and the counts.

use officekit_xml::element::{Element, Node};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::values::parse::boolean;

use super::{new_element, related_or_added};
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::text::child_text;
use crate::edit::tree::{S, XML, attribute, is_named, set_attribute};
use crate::parts::shared_string_table;
use crate::xlsx::Xlsx;
use crate::xlsx::value::{escape, unescape};

/// The shared string table of a workbook that has none.
const EMPTY: &str = r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="0" uniqueCount="0"/>"#;

/// One run of a cell's text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StringRun {
    pub bold: bool,
    pub italic: bool,
    pub text: String,
}

/// Count `added` more cells that name the table and `removed` fewer; a table that states no
/// `count` keeps none.
pub fn count_cells(
    session: &mut Session<Xlsx>,
    added: usize,
    removed: usize,
) -> Result<(), EditError> {
    if added == removed {
        return Ok(());
    }
    if let Some(part) = session.related(&shared_string_table::RELATIONSHIP_TYPE)? {
        let root = &mut session.tree(&part)?.root;
        change_count(root, "count", |count| {
            count.saturating_add(added).saturating_sub(removed)
        });
    }
    Ok(())
}

/// The index of the shared string `runs` give, added when the table has no equal one. The cells
/// that name it are the caller's to [count](count_cells).
///
/// # Errors
///
/// The errors of reading the table and of adding it to a workbook with none.
pub fn shared_string(session: &mut Session<Xlsx>, runs: &[StringRun]) -> Result<u32, EditError> {
    let joined;
    let wanted = if runs.iter().any(|run| run.bold || run.italic) {
        runs
    } else {
        joined = [StringRun {
            text: runs.iter().map(|run| run.text.as_str()).collect(),
            ..StringRun::default()
        }];
        &joined
    };
    let part = table(session)?;
    let root = &session.read(&part)?.root;
    let mut count = 0_u32;
    for item in items(root) {
        if holds(item, wanted) {
            return Ok(count);
        }
        count += 1;
    }
    let place = root
        .children
        .iter()
        .rposition(|node| matches!(node, Node::Element(element) if is_named(element, S, "si")))
        .map_or(0, |last| last + 1);
    let entry = item_of(&root.name.prefix, wanted);
    let written = &mut session.tree(&part)?.root;
    written.children.insert(place, Node::Element(entry));
    change_count(written, "uniqueCount", |unique| unique.saturating_add(1));
    Ok(count)
}

/// Give the attribute `local` of `root`, when it is a number, the number `change` makes of it.
fn change_count<C>(root: &mut Element, local: &str, change: C)
where
    C: FnOnce(usize) -> usize,
{
    if let Some(count) = attribute(root, "", local).and_then(|text| text.trim().parse().ok()) {
        set_attribute(root, "", "", local, &change(count).to_string());
    }
}

/// Whether the entry `item` holds `wanted` and nothing else, phonetic text included.
fn holds(item: &Element, wanted: &[StringRun]) -> bool {
    if let [run] = wanted
        && !run.bold
        && !run.italic
    {
        let mut children = item.child_elements();
        return children.next().is_some_and(|text| is_text(text, run)) && children.next().is_none();
    }
    item.child_elements().count() == wanted.len()
        && item
            .child_elements()
            .zip(wanted)
            .all(|(child, run)| is_run(child, run))
}

/// Whether `element` is an `r` that writes `run`, with no property but bold and italic.
fn is_run(element: &Element, run: &StringRun) -> bool {
    if !is_named(element, S, "r") {
        return false;
    }
    let (mut bold, mut italic, mut text) = (false, false, false);
    for child in element.child_elements() {
        if is_named(child, S, "rPr") {
            for property in child.child_elements() {
                let on = attribute(property, "", "val")
                    .is_none_or(|value| boolean(value).unwrap_or(false));
                if is_named(property, S, "b") {
                    bold = on;
                } else if is_named(property, S, "i") {
                    italic = on;
                } else {
                    return false;
                }
            }
        } else {
            text = is_text(child, run);
        }
    }
    text && bold == run.bold && italic == run.italic
}

/// Whether `element` is a `t` that writes the text of `run`.
fn is_text(element: &Element, run: &StringRun) -> bool {
    is_named(element, S, "t") && unescape(&child_text(element)) == run.text
}

/// The entry that holds `runs`: a `t` for one with no formatting, else an `r` for each.
fn item_of(prefix: &str, runs: &[StringRun]) -> Element {
    let mut item = new_element(prefix, "si");
    if let [run] = runs
        && !run.bold
        && !run.italic
    {
        item.children
            .push(Node::Element(text_element(prefix, &run.text)));
        return item;
    }
    for run in runs {
        let mut element = new_element(prefix, "r");
        let mut properties = new_element(prefix, "rPr");
        for (on, local) in [(run.bold, "b"), (run.italic, "i")] {
            if on {
                properties
                    .children
                    .push(Node::Element(new_element(prefix, local)));
            }
        }
        if !properties.children.is_empty() {
            element.children.push(Node::Element(properties));
        }
        element
            .children
            .push(Node::Element(text_element(prefix, &run.text)));
        item.children.push(Node::Element(element));
    }
    item
}

fn items(root: &Element) -> impl Iterator<Item = &Element> {
    root.child_elements().filter(|item| is_named(item, S, "si"))
}

/// The shared string table's part, added when the workbook has none.
fn table(session: &mut Session<Xlsx>) -> Result<PartName, EditError> {
    related_or_added(
        session,
        &shared_string_table::RELATIONSHIP_TYPE,
        shared_string_table::CONTENT_TYPE,
        "/xl/sharedStrings{}.xml",
        EMPTY,
    )
}

fn text_element(prefix: &str, text: &str) -> Element {
    let space = [' ', '\t', '\r', '\n'];
    let mut element = new_element(prefix, "t");
    if text.starts_with(space) || text.ends_with(space) {
        set_attribute(&mut element, "xml", XML, "space", "preserve");
    }
    element.children.push(Node::Text(escape(text).into_owned()));
    element
}
