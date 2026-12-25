//! The sheets of a workbook added, renamed, moved and deleted, with every reference to a renamed
//! sheet rewritten. A delete is refused while anything outside the sheet names it.

mod naming;
#[cfg(test)]
mod tests;

use alloc::collections::BTreeMap;

use officekit_xml::element::{Element, Node};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::RelationshipType;

use super::tables::{read, table_parts};
use super::{child, child_place, children_mut, new_element, number, sheet_children};
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::tree::{Loc, R, S, at_mut, attribute, declare, is_named, mark, set_attribute};
use crate::parts::worksheet;
use crate::xlsx::Xlsx;
use crate::xlsx::formula::same_name;
use naming::{Inside, Naming, listed, namings};

/// A sheet of the workbook's sheet list.
struct Entry {
    /// Its `sheetId`.
    id: Option<u32>,
    is_visible: bool,
    name: String,
    /// `None` when the package holds no part for it.
    part: Option<PartName>,
    /// Its place in the list, from 0.
    position: u32,
}

/// Add an empty worksheet called `name` after the sheet `after`, or first.
///
/// # Errors
///
/// [`EditError::Batch`] for a name no sheet can take, and [`EditError::NoSheet`].
pub fn add(session: &mut Session<Xlsx>, name: &str, after: Option<&str>) -> Result<(), EditError> {
    let entries = entries(session)?;
    let at = place_after(&entries, after)?;
    check_name(name, entries.iter())?;
    let class = session.class();
    let mut sheet = new_element("", "worksheet");
    declare(&mut sheet, "", S, class);
    sheet
        .children
        .push(Node::Element(new_element("", "sheetData")));
    let main = session.file().workbook_part().clone();
    let (_, id) = session.add_numbered_part(
        &main,
        &RelationshipType::WORKSHEET,
        worksheet::CONTENT_TYPE,
        "/xl/worksheets/sheet{}.xml",
        sheet,
    )?;
    let highest = entries.iter().filter_map(|entry| entry.id).max();
    let root = &mut session.tree(&main)?.root;
    let pushed = |old: u32| {
        Some(if old >= at {
            old.saturating_add(1)
        } else {
            old
        })
    };
    renumber(root, pushed, None);
    let r = declare(root, "r", R, class);
    let list = sheet_list(root, &main)?;
    let mut entry = new_element(&list.name.prefix, "sheet");
    set_attribute(&mut entry, "", "", "name", name);
    let sheet_id = highest.unwrap_or(0).saturating_add(1);
    set_attribute(&mut entry, "", "", "sheetId", &sheet_id.to_string());
    set_attribute(&mut entry, &r, R, "id", &id);
    insert(list, at, entry);
    Ok(())
}

/// Delete the sheet `name`, the parts only it relates and the names scoped to it.
///
/// # Errors
///
/// [`EditError::NoSheet`]; [`EditError::Blocked`] for the last visible sheet; and
/// [`EditError::Carries`] with the elements outside the sheet that name it.
pub fn delete(session: &mut Session<Xlsx>, name: &str) -> Result<(), EditError> {
    session.flush()?;
    let entries = entries(session)?;
    let sheet = find(&entries, name)?;
    let next = heir(&entries, sheet.position);
    if sheet.is_visible && next.is_none() {
        return Err(EditError::Blocked {
            range: sheet.name.clone(),
            reason: "is the last visible sheet, and a workbook shows one".to_owned(),
        });
    }
    check_unnamed(session, sheet)?;
    if let Some(part) = &sheet.part {
        session.remove_part(part)?;
    }
    let main = session.file().workbook_part().clone();
    let root = &mut session.tree(&main)?.root;
    let active: Vec<usize> = sheet_children(root, "bookViews")
        .filter(|view| is_named(view, S, "workbookView"))
        .enumerate()
        .filter(|(_, view)| tab(view, "activeTab") == Some(sheet.position))
        .map(|(index, _)| index)
        .collect();
    let left = |old: u32| {
        (old != sheet.position).then(|| if old > sheet.position { old - 1 } else { old })
    };
    renumber(root, left, next.map(|entry| entry.position));
    if let Some((old, new)) = sheet.id.zip(next.and_then(|entry| entry.id)) {
        activate(root, old, new);
    }
    let list = sheet_list(root, &main)?;
    take(list, sheet.position);
    if let Some(part) = next.and_then(|entry| entry.part.as_ref())
        && !active.is_empty()
    {
        let shown = &mut session.tree(part)?.root;
        for view in active {
            select(shown, view);
        }
    }
    session.flush()?;
    session.file_mut().remove_calculation_chain()?;
    Ok(())
}

/// Move the sheet `name` after the sheet `after`, or to the first place. After itself, it stays.
///
/// # Errors
///
/// [`EditError::NoSheet`].
pub fn move_to(
    session: &mut Session<Xlsx>,
    name: &str,
    after: Option<&str>,
) -> Result<(), EditError> {
    let entries = entries(session)?;
    let from = find(&entries, name)?.position;
    let before = place_after(&entries, after)?;
    // The places after the sheet's own come down by one once it is taken out.
    let to = if before > from { before - 1 } else { before };
    let main = session.file().workbook_part().clone();
    let root = &mut session.tree(&main)?.root;
    let moved = |old: u32| {
        Some(if old == from {
            to
        } else if from < old && old <= to {
            old - 1
        } else if to <= old && old < from {
            old + 1
        } else {
            old
        })
    };
    renumber(root, moved, None);
    let list = sheet_list(root, &main)?;
    if let Some(entry) = take(list, from) {
        insert(list, to, entry);
    }
    Ok(())
}

/// Give the sheet `sheet` the name `name`, and every reference to it.
///
/// # Errors
///
/// [`EditError::NoSheet`]; [`EditError::Batch`] for a name no sheet can take; and
/// [`EditError::Carries`] with the elements of charts and pivot caches that name the sheet, and
/// those whose formula cannot be read.
pub fn rename(session: &mut Session<Xlsx>, sheet: &str, name: &str) -> Result<(), EditError> {
    session.flush()?;
    let entries = entries(session)?;
    let renamed = find(&entries, sheet)?;
    let others = entries
        .iter()
        .filter(|entry| entry.position != renamed.position);
    check_name(name, others)?;
    let old = &renamed.name;
    let mut places: BTreeMap<String, (PartName, Vec<Naming>)> = BTreeMap::new();
    let mut fixed = Vec::new();
    let mut unread = Vec::new();
    for naming in namings(session, &Inside::default())? {
        match naming.names(old, &[]) {
            Some(false) => {}
            None => unread.push(naming.place()),
            Some(true) if naming.is_fixed() => fixed.push(naming.place()),
            Some(true) => {
                let (_, held) = places
                    .entry(naming.part().folded())
                    .or_insert_with(|| (naming.part().clone(), Vec::new()));
                held.push(naming);
            }
        }
    }
    let reason = format!("a chart or a pivot cache reads the sheet `{old}`");
    refuse(session, old, reason, fixed, unread)?;
    for (part, held) in places.into_values() {
        let root = &mut session.tree(&part)?.root;
        for naming in held {
            naming.rename(root, old, name);
        }
        session.settle(&part)?;
    }
    let main = session.file().workbook_part().clone();
    let list = sheet_list(&mut session.tree(&main)?.root, &main)?;
    let entry = usize::try_from(renamed.position)
        .ok()
        .and_then(|position| children_mut(list, "sheet").nth(position));
    if let Some(element) = entry {
        set_attribute(element, "", "", "name", name);
        mark(element);
    }
    Ok(())
}

/// Give each custom view of the workbook part `workbook` whose active sheet has the `sheetId` `old`
/// the one of the `sheetId` `new`.
fn activate(workbook: &mut Element, old: u32, new: u32) {
    for views in children_mut(workbook, "customWorkbookViews") {
        for view in children_mut(views, "customWorkbookView") {
            if attribute(view, "", "activeSheetId").and_then(number) == Some(old) {
                set_attribute(view, "", "", "activeSheetId", &new.to_string());
            }
        }
    }
}

/// The rule `name` breaks as a sheet's name beside the sheets `others`.
fn broken_rule<'entry, I>(name: &str, mut others: I) -> Option<&'static str>
where
    I: Iterator<Item = &'entry Entry>,
{
    if !(1..=31).contains(&name.chars().count()) {
        Some("a sheet's name has 1 to 31 characters")
    } else if name.contains(['\\', '/', '?', '*', '[', ']', ':']) {
        Some(r"a sheet's name holds none of \ / ? * [ ] :")
    } else if name.starts_with('\'') || name.ends_with('\'') {
        Some("a sheet's name does not start or end with '")
    } else if others.any(|other| same_name(&other.name, name)) {
        Some("another sheet has this name")
    } else {
        None
    }
}

fn check_name<'entry, I>(name: &str, others: I) -> Result<(), EditError>
where
    I: Iterator<Item = &'entry Entry>,
{
    broken_rule(name, others).map_or(Ok(()), |rule| {
        Err(EditError::Batch(format!("`{name}`: {rule}")))
    })
}

/// Refuse the delete of `sheet` while anything outside it names it or one of its tables.
fn check_unnamed(session: &mut Session<Xlsx>, sheet: &Entry) -> Result<(), EditError> {
    let mut tables = Vec::new();
    let mut table_ids = Vec::new();
    if let Some(part) = &sheet.part {
        for table_part in table_parts(session, part) {
            tables.extend(read(session, &table_part)?.map(|table| table.name));
            let root = &session.read(&table_part)?.root;
            table_ids.extend(attribute(root, "", "id").and_then(number));
        }
    }
    let inside = Inside::of(session, sheet.part.as_ref(), sheet.position)?;
    let mut named = Vec::new();
    let mut unread = Vec::new();
    for naming in namings(session, &inside)? {
        match naming.names(&sheet.name, &tables) {
            Some(false) => {}
            None => unread.push(naming.place()),
            Some(true) => named.push(naming.place()),
        }
    }
    if let Some(id) = sheet.id {
        named.extend(listed(session, &inside, id, &table_ids)?);
    }
    let reason = format!(
        "the sheet `{}` or a table of it is named elsewhere",
        sheet.name
    );
    refuse(session, &sheet.name, reason, named, unread)
}

/// The sheets of the workbook as the batch has left it, those with no part among them.
fn entries(session: &mut Session<Xlsx>) -> Result<Vec<Entry>, EditError> {
    let main = session.file().workbook_part().clone();
    let listed: Vec<(Entry, Option<String>)> = sheet_children(&session.read(&main)?.root, "sheets")
        .filter(|sheet| is_named(sheet, S, "sheet"))
        .zip(0..)
        .map(|(sheet, position)| {
            let entry = Entry {
                id: attribute(sheet, "", "sheetId").and_then(number),
                is_visible: !matches!(attribute(sheet, "", "state"), Some("hidden" | "veryHidden")),
                name: attribute(sheet, "", "name").unwrap_or_default().to_owned(),
                part: None,
                position,
            };
            (entry, attribute(sheet, R, "id").map(str::to_owned))
        })
        .collect();
    let mut found = Vec::new();
    for (entry, id) in listed {
        let part = id
            .map(|related| session.target_of(&main, &related))
            .transpose()?
            .flatten()
            .filter(|part| session.file().package().contains(part));
        found.push(Entry { part, ..entry });
    }
    Ok(found)
}

/// The sheet of `entries` called `name`, in any case.
fn find<'entry>(entries: &'entry [Entry], name: &str) -> Result<&'entry Entry, EditError> {
    entries
        .iter()
        .find(|entry| same_name(&entry.name, name))
        .ok_or_else(|| EditError::NoSheet {
            name: name.to_owned(),
            sheets: entries.iter().map(|entry| entry.name.clone()).collect(),
        })
}

/// The sheet shown in place of the one at `position` once it is gone: the next visible one, else
/// the nearest visible one before it.
fn heir(entries: &[Entry], position: u32) -> Option<&Entry> {
    let shown = |entry: &&Entry| entry.is_visible;
    entries
        .iter()
        .filter(shown)
        .find(|entry| entry.position > position)
        .or_else(|| {
            entries
                .iter()
                .rev()
                .filter(shown)
                .find(|entry| entry.position < position)
        })
}

/// Put `entry` at the place `at` of the sheet list `list`, marked.
fn insert(list: &mut Element, at: u32, mut entry: Element) {
    mark(&mut entry);
    let places = sheet_places(list);
    let index = usize::try_from(at)
        .ok()
        .and_then(|place| places.get(place).copied())
        .or_else(|| places.last().map(|last| last + 1))
        .unwrap_or(0);
    list.children.insert(index, Node::Element(entry));
}

/// The place after the sheet `after`, the first one for `None`.
fn place_after(entries: &[Entry], after: Option<&str>) -> Result<u32, EditError> {
    after.map_or(Ok(0), |name| Ok(find(entries, name)?.position + 1))
}

/// Refuse when `named` or `unread` has an element: `reason` says what those of `named` do, and those
/// of `unread` hold a formula that cannot be read.
fn refuse(
    session: &mut Session<Xlsx>,
    sheet: &str,
    reason: String,
    named: Vec<(PartName, Loc)>,
    unread: Vec<(PartName, Loc)>,
) -> Result<(), EditError> {
    if named.is_empty() && unread.is_empty() {
        return Ok(());
    }
    let unread_reason = format!("a formula that cannot be read may name the sheet `{sheet}`");
    let reasons: Vec<String> = [
        (!named.is_empty()).then_some(reason),
        (!unread.is_empty()).then_some(unread_reason),
    ]
    .into_iter()
    .flatten()
    .collect();
    let addresses = named
        .into_iter()
        .chain(unread)
        .map(|(part, loc)| session.address(&part, &loc))
        .collect::<Result<_, _>>()?;
    Err(EditError::Carries {
        addresses,
        reason: reasons.join(", and "),
    })
}

/// Give each `localSheetId`, `activeTab` and `firstSheet` of the workbook part `workbook` the place
/// `place` gives its sheet. A name scoped to a sheet with none is removed, and a view of one takes
/// the sheet whose old place is `heir`.
fn renumber<P>(workbook: &mut Element, place: P, heir: Option<u32>)
where
    P: Fn(u32) -> Option<u32>,
{
    for views in children_mut(workbook, "bookViews") {
        for view in children_mut(views, "workbookView") {
            for name in ["activeTab", "firstSheet"] {
                if let Some(old) = tab(view, name)
                    && let Some(new) = place(old).or_else(|| heir.and_then(&place))
                    && new != old
                {
                    set_attribute(view, "", "", name, &new.to_string());
                }
            }
        }
    }
    let Some(names) = child_place(workbook, "definedNames") else {
        return;
    };
    let Some(list) = at_mut(workbook, &[names]) else {
        return;
    };
    let count = list.children.len();
    list.children.retain_mut(|node| {
        if let Node::Element(name) = node
            && let Some(old) = attribute(name, "", "localSheetId").and_then(number)
        {
            let Some(new) = place(old) else {
                return false;
            };
            if new != old {
                set_attribute(name, "", "", "localSheetId", &new.to_string());
            }
        }
        true
    });
    if list.children.len() < count && list.child_elements().next().is_none() {
        workbook.children.remove(names);
    }
}

/// Show the sheet `root` as selected in the workbook's view at `view`.
fn select(root: &mut Element, view: usize) {
    let prefix = root.name.prefix.to_string();
    if child(root, "sheetViews").is_none() {
        let before = ["sheetPr", "dimension"]
            .iter()
            .filter_map(|local| child_place(root, local))
            .max();
        let views = Node::Element(new_element(&prefix, "sheetViews"));
        root.children
            .insert(before.map_or(0, |place| place + 1), views);
    }
    let Some(views) = children_mut(root, "sheetViews").next() else {
        return;
    };
    let id = view.to_string();
    let own = children_mut(views, "sheetView")
        .find(|held| attribute(held, "", "workbookViewId").map(str::trim) == Some(&*id));
    if let Some(held) = own {
        set_attribute(held, "", "", "tabSelected", "1");
        return;
    }
    let mut added = new_element(&prefix, "sheetView");
    set_attribute(&mut added, "", "", "tabSelected", "1");
    set_attribute(&mut added, "", "", "workbookViewId", &id);
    let last = views
        .children
        .iter()
        .rposition(|node| matches!(node, Node::Element(held) if is_named(held, S, "sheetView")));
    views
        .children
        .insert(last.map_or(0, |place| place + 1), Node::Element(added));
}

/// The sheet list of the workbook part `main`, whose root is `root`.
fn sheet_list<'tree>(
    root: &'tree mut Element,
    main: &PartName,
) -> Result<&'tree mut Element, EditError> {
    children_mut(root, "sheets")
        .next()
        .ok_or_else(|| EditError::Blocked {
            range: main.to_string(),
            reason: "has no list of sheets".to_owned(),
        })
}

/// The places of the sheets among the children of the sheet list `list`.
fn sheet_places(list: &Element) -> Vec<usize> {
    list.children
        .iter()
        .enumerate()
        .filter(|(_, node)| matches!(node, Node::Element(held) if is_named(held, S, "sheet")))
        .map(|(place, _)| place)
        .collect()
}

/// The place of a sheet that the attribute `name` of the workbook view `view` states: the first when
/// it is absent.
fn tab(view: &Element, name: &str) -> Option<u32> {
    attribute(view, "", name).map_or(Some(0), number)
}

/// Take the entry at the place `at` out of the sheet list `list`.
fn take(list: &mut Element, at: u32) -> Option<Element> {
    let index = *sheet_places(list).get(usize::try_from(at).ok()?)?;
    if let Node::Element(entry) = list.children.remove(index) {
        Some(entry)
    } else {
        None
    }
}
