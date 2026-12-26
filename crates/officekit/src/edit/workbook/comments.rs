//! The comments of a workbook's cells: threads, each with the note Excel writes beside it for the
//! versions that show no threads, and notes. A sheet relates its threads, its notes and the drawing
//! of its notes' boxes; the workbook relates the persons who wrote the threads.

mod copy;
pub mod vml;

#[cfg(test)]
mod tests;

use alloc::collections::{BTreeMap, BTreeSet};
use core::iter;
use std::time::SystemTime;

use officekit_xml::conformance::ConformanceClass;
use officekit_xml::element::{Element, Node};
use officekit_xml::name::Namespace;
use officekit_xml::packaging::error::PackageError;
use officekit_xml::packaging::package::Package;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelationshipType, Target};
use officekit_xml::parse::parse;
use officekit_xml::values::parse::boolean;
use serde_json::{Value, json};

use super::cells::{Place, blocked, one};
use super::lines::drawn::{XDR, remove_copies, shape_id};
use super::reference::{CellRange, Sheet, area_text, called, find_sheet, worksheets};
use super::{child, child_place, children_mut, new_element, related_or_added, sheet_children};
use crate::edit::session::{Session, drop_bound_declarations};
use crate::edit::text::child_text;
use crate::edit::tree::{MC, S, XML, attribute, declare, is_named, mark, qname, set_attribute};
use crate::edit::{EditError, stamp};
use crate::parts::{spreadsheet_comments, workbook_person, worksheet_threaded_comments};
use crate::xlsx::Xlsx;
use crate::xlsx::reference::area;
use crate::xlsx::sheets::SheetKind;
use crate::xlsx::value::{escape, unescape};

const NO_NOTES: &str = concat!(
    r#"<comments xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" "#,
    r#"xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" mc:Ignorable="xr" "#,
    r#"xmlns:xr="http://schemas.microsoft.com/office/spreadsheetml/2014/revision">"#,
    "<authors/><commentList/></comments>",
);
const NO_PERSONS: &str = concat!(
    r#"<personList xmlns="http://schemas.microsoft.com/office/spreadsheetml/2018/"#,
    r#"threadedcomments"/>"#,
);
const NO_THREADS: &str = concat!(
    r#"<ThreadedComments xmlns="http://schemas.microsoft.com/office/spreadsheetml/2018/"#,
    r#"threadedcomments"/>"#,
);

/// The English Metric Units of a pixel.
const PIXEL: u32 = 9525;

/// What the name of a note starts with, before its cell.
const NOTE: &str = "note:";

/// What Excel writes at the head of a thread's note.
const NOTICE: &str = concat!(
    "Your version of Excel allows you to read this threaded comment; however, any edits to it ",
    "will get removed if the file is opened in a newer version of Excel. ",
    "Learn more: https://go.microsoft.com/fwlink/?linkid=870924",
);

/// What the author of a thread's note starts with, before the thread's id.
const THREAD_AUTHOR: &str = "tc=";

const XLTC: &str = "http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments";
const XR: &str = "http://schemas.microsoft.com/office/spreadsheetml/2014/revision";

/// A workbook's thread, reply or note.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct WorkbookComment {
    /// The author's name.
    pub author: String,
    /// The cell, as `Data!C5` names it.
    pub cell: String,
    /// The time as written; `None` for a note, which has none.
    pub date: Option<String>,
    /// The GUID of a thread's or a reply's comment; `note:` and the cell for a note.
    pub id: String,
    /// Which kind of comment it is; a reply is of its thread's.
    pub kind: WorkbookCommentKind,
    /// A thread's replies, in order; a reply's and a note's are empty.
    pub replies: Vec<Self>,
    /// Whether the thread is marked resolved.
    pub resolved: bool,
    /// The text; a note's is without the author's name Excel shows above it.
    pub text: String,
}

/// Which of Excel's two kinds a workbook comment is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum WorkbookCommentKind {
    /// A text in a box, with no replies.
    Note,
    /// A comment that takes replies and can be resolved.
    Threaded,
}

/// A note of a sheet that is no thread's.
struct Note {
    /// Its place among the children of `commentList`.
    index: usize,
    place: Place,
    sheet: Sheet,
}

/// A reply of a thread.
struct Reply {
    /// The threaded comments part that holds it.
    part: PartName,
    /// Its place among the children of the part's root.
    place: usize,
    sheet: Sheet,
    /// The id of its thread.
    thread: String,
}

/// A thread of a sheet.
struct Thread {
    id: String,
    /// The threaded comments part that holds it.
    part: PartName,
    place: Place,
    /// Where its comments are among the children of the part's root, the first comment first.
    places: Vec<usize>,
    sheet: Sheet,
}

/// A comment of a threaded comments part.
#[derive(Clone, Copy)]
struct Threaded<'tree> {
    element: &'tree Element,
    /// The index, among the part's comments, of the first comment of its thread; its own for that
    /// one.
    first: usize,
    /// Its place among the children of the part's root.
    place: usize,
}

/// The comment a name names.
enum Named {
    Note(Note),
    Reply(Reply),
    Thread(Thread),
}

impl WorkbookComment {
    /// The comment as JSON.
    #[must_use = "this only returns the value"]
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "kind": match self.kind {
                WorkbookCommentKind::Note => "note",
                WorkbookCommentKind::Threaded => "threaded",
            },
            "cell": self.cell,
            "author": self.author,
            "date": self.date,
            "resolved": self.resolved,
            "text": self.text,
            "replies": self.replies.iter().map(Self::to_json).collect::<Vec<_>>(),
        })
    }
}

/// Start a thread on the one cell `cell`, or add a note to it, as `kind` says.
///
/// # Errors
///
/// [`EditError::Batch`] for more than one cell, [`EditError::NoSheet`], and
/// [`EditError::Blocked`] for a cell that has a thread or a note.
pub fn add(
    session: &mut Session<Xlsx>,
    now: SystemTime,
    cell: &CellRange,
    kind: WorkbookCommentKind,
    (author, text): (&str, &str),
) -> Result<(), EditError> {
    let sheet = find_sheet(session, &cell.sheet)?;
    let place = (cell.area.first_row, cell.area.first_column);
    if cell.area != one(place) {
        return Err(EditError::Batch(format!(
            "a comment goes on one cell, and {} is not one",
            sheet.shown(cell.area)
        )));
    }
    check_free(session, &sheet, place)?;
    match kind {
        WorkbookCommentKind::Note => {
            let id = session.new_guid(now, &purpose(&sheet, place, author, text))?;
            let content = |prefix: &str| note_text(prefix, author, text);
            let written = (author, &*id, Some(text));
            add_note(session, now, (&sheet, place), written, content)
        }
        WorkbookCommentKind::Threaded => {
            let id = post(session, now, (&sheet, place), None, (author, text))?;
            keep_note(session, now, (&sheet, place), &id)
        }
    }
}

/// Answer the thread `name`.
///
/// # Errors
///
/// [`EditError::CommentName`] for a name no comment has, and [`EditError::Blocked`] for a note or
/// a reply.
pub fn reply(
    session: &mut Session<Xlsx>,
    now: SystemTime,
    name: &str,
    written: (&str, &str),
) -> Result<(), EditError> {
    let thread = thread_called(session, name)?;
    let (sheet, place) = (&thread.sheet, thread.place);
    post(session, now, (sheet, place), Some(&thread.id), written)?;
    keep_note(session, now, (sheet, place), &thread.id)
}

/// Mark the thread `name` resolved, or open it again.
///
/// # Errors
///
/// The errors of [`reply`].
pub fn resolve(
    session: &mut Session<Xlsx>,
    now: SystemTime,
    name: &str,
    resolved: bool,
) -> Result<(), EditError> {
    let thread = thread_called(session, name)?;
    let root = &mut session.tree(&thread.part)?.root;
    if let Some(Node::Element(first)) = thread
        .places
        .first()
        .and_then(|place| root.children.get_mut(*place))
    {
        if resolved {
            set_attribute(first, "", "", "done", "1");
        } else {
            first.attributes.retain(|found| {
                found.name.namespace != Namespace::None || &*found.name.local != "done"
            });
        }
        mark(first);
    }
    keep_note(session, now, (&thread.sheet, thread.place), &thread.id)
}

/// Delete the note `name`, the reply `name` alone, or the thread `name` with its replies and its
/// note, and each part this leaves with nothing in it. The note of a reply's thread is written
/// again without the reply.
///
/// # Errors
///
/// [`EditError::CommentName`] for a name no comment has.
pub fn remove(session: &mut Session<Xlsx>, name: &str) -> Result<(), EditError> {
    let thread = match find(session, name)? {
        Named::Note(note) => return remove_note(session, &note.sheet, note.place, note.index),
        Named::Reply(reply) => {
            let root = &mut session.tree(&reply.part)?.root;
            root.children.remove(reply.place);
            rewrite_note(session, &reply.sheet, &reply.thread)?;
            return Ok(());
        }
        Named::Thread(thread) => thread,
    };
    let root = &mut session.tree(&thread.part)?.root;
    let mut places = thread.places;
    places.sort_unstable();
    for place in places.into_iter().rev() {
        root.children.remove(place);
    }
    if threaded(root).is_empty() {
        session.remove_part(&thread.part)?;
    }
    let Some(part) = notes_part(session, &thread.sheet) else {
        return Ok(());
    };
    let index = note_index(&session.read(&part)?.root, |author, _| {
        is_note_of(author, &thread.id)
    });
    index.map_or(Ok(()), |found| {
        remove_note(session, &thread.sheet, thread.place, found)
    })
}

/// The comments of `xlsx`, sheet by sheet: the threads with their replies, then the notes that are
/// no thread's. A comment whose `ref` names no cell is passed over.
pub fn list(xlsx: &Xlsx) -> Result<Vec<WorkbookComment>, EditError> {
    let package = xlsx.package();
    let read = |source: &PartName, kind: &RelationshipType| {
        held_part(package, source, kind)
            .map(|part| package.tree_at(&part))
            .transpose()
    };
    let persons = read(xlsx.workbook_part(), &RelationshipType::PERSON)?;
    let names: BTreeMap<String, String> = persons
        .iter()
        .flat_map(|tree| people(&tree.root))
        .map(|(id, name)| (id.to_ascii_uppercase(), name))
        .collect();
    let mut listed = Vec::new();
    for entry in xlsx.sheets()? {
        if entry.kind != SheetKind::Worksheet {
            continue;
        }
        let sheet = Sheet::from(entry);
        let threads = read(&sheet.part, &RelationshipType::THREADED_COMMENT)?;
        if let Some(tree) = &threads {
            list_threads(&tree.root, &sheet, &names, &mut listed);
        }
        if let Some(tree) = read(&sheet.part, &RelationshipType::COMMENTS)? {
            let ids = threads
                .as_ref()
                .map_or_else(Vec::new, |found| thread_ids(&found.root));
            list_notes(&tree.root, &sheet, &ids, &mut listed);
        }
    }
    Ok(listed)
}

/// Add to `listed` the notes of `sheet` under the comments part's `root` that belong to none of
/// the threads `ids`.
fn list_notes(root: &Element, sheet: &Sheet, ids: &[String], listed: &mut Vec<WorkbookComment>) {
    let authors = authors(root);
    for (_, note) in notes(root) {
        let author = author_of(&authors, note);
        let Some(place) = place_of(note) else {
            continue;
        };
        if ids.iter().any(|id| is_note_of(author, id)) {
            continue;
        }
        let cell = sheet.shown(one(place));
        listed.push(WorkbookComment {
            author: author.to_owned(),
            id: format!("{NOTE}{cell}"),
            cell,
            date: None,
            kind: WorkbookCommentKind::Note,
            replies: Vec::new(),
            resolved: false,
            text: text_of_note(note, author),
        });
    }
}

/// Add to `listed` the threads of `sheet` under the threaded comments part's `root`, `names` giving
/// each person's name by the id in upper case.
fn list_threads(
    root: &Element,
    sheet: &Sheet,
    names: &BTreeMap<String, String>,
    listed: &mut Vec<WorkbookComment>,
) {
    let comments = threaded(root);
    let entry = |comment: &Element, place: Place| WorkbookComment {
        author: attribute(comment, "", "personId")
            .and_then(|id| names.get(&id.to_ascii_uppercase()))
            .cloned()
            .unwrap_or_default(),
        cell: sheet.shown(one(place)),
        date: attribute(comment, "", "dT").map(str::to_owned),
        id: id_of(comment).to_owned(),
        kind: WorkbookCommentKind::Threaded,
        replies: Vec::new(),
        resolved: attribute(comment, "", "done").and_then(boolean) == Some(true),
        text: text_of(comment),
    };
    for (index, comment) in comments.iter().enumerate() {
        if comment.first == index
            && let Some(place) = place_of(comment.element)
        {
            let mut thread = entry(comment.element, place);
            thread.replies = replies(&comments, index)
                .map(|answer| entry(answer.element, place))
                .collect();
            listed.push(thread);
        }
    }
}

/// Add the note `id` by `author` to the cell at `place`, with the text `content` gives for the
/// part's prefix, and its box. In Strict the note names its box's shape and holds the box again for
/// a reader with no VML, and the sheet's drawing gets a hidden copy of the box, which shows `text`,
/// `None` for a thread's note.
fn add_note<C>(
    session: &mut Session<Xlsx>,
    now: SystemTime,
    (sheet, place): (&Sheet, Place),
    (author, id, text): (&str, &str, Option<&str>),
    content: C,
) -> Result<(), EditError>
where
    C: FnOnce(&str) -> Element,
{
    let part = sheet_part(
        session,
        sheet,
        &spreadsheet_comments::RELATIONSHIP_TYPE,
        (spreadsheet_comments::CONTENT_TYPE, "/xl/comments{}.xml"),
        NO_NOTES,
    )?;
    let placed = vml::add(session, sheet, place)?;
    let class = session.class();
    let root = &mut session.tree(&part)?.root;
    let revision = revision_prefix(root, class);
    let prefix = root.name.prefix.to_string();
    let author_id = author_index(root, author);
    let is_strict = class == ConformanceClass::Strict;
    let shape = if is_strict { placed.number } else { 0 };
    let mut note = new_element(&prefix, "comment");
    set_attribute(&mut note, "", "", "ref", &area_text(one(place)));
    set_attribute(&mut note, "", "", "authorId", &author_id.to_string());
    set_attribute(&mut note, "", "", "shapeId", &shape.to_string());
    set_attribute(&mut note, &revision, XR, "uid", id);
    note.children.push(Node::Element(content(&prefix)));
    if is_strict {
        let mut fallback = parsed(&fallback_of(&prefix, placed.anchor), &part, class)?;
        drop_bound_declarations(root, &[], &mut fallback);
        note.children.push(Node::Element(fallback));
    }
    mark(&mut note);
    list_in(root, "commentList", note);
    if is_strict {
        let shown = text.map(|written| (author, written));
        copy::add(session, now, sheet, placed, shown)?;
    }
    Ok(())
}

/// Put `added` into `parent`, before its extension list when it has one.
fn append(parent: &mut Element, added: Element) {
    let place = parent
        .children
        .iter()
        .position(|node| matches!(node, Node::Element(held) if &*held.name.local == "extLst"))
        .unwrap_or(parent.children.len());
    parent.children.insert(place, Node::Element(added));
}

/// The index of `author` in the authors of the comments part's `root`, added when it is not there.
fn author_index(root: &mut Element, author: &str) -> usize {
    let held = authors(root);
    if let Some(index) = held.iter().position(|name| name == author) {
        return index;
    }
    let mut added = new_element(&root.name.prefix, "author");
    added.children.push(Node::Text(escape(author).into_owned()));
    list_in(root, "authors", added);
    held.len()
}

/// The author of `note`, one of `authors`.
fn author_of<'names>(authors: &'names [String], note: &Element) -> &'names str {
    attribute(note, "", "authorId")
        .and_then(|index| index.trim().parse::<usize>().ok())
        .and_then(|index| authors.get(index))
        .map_or("", String::as_str)
}

/// The authors the comments part's `root` lists, in order.
fn authors(root: &Element) -> Vec<String> {
    sheet_children(root, "authors")
        .filter(|author| is_named(author, S, "author"))
        .map(|author| unescape(&child_text(author)).into_owned())
        .collect()
}

/// Refuse a cell that has a thread or a note.
fn check_free(session: &mut Session<Xlsx>, sheet: &Sheet, place: Place) -> Result<(), EditError> {
    if let Some(part) = threads_part(session, sheet)
        && let Some(comment) = threaded(&session.read(&part)?.root)
            .into_iter()
            .find(|comment| place_of(comment.element) == Some(place))
    {
        let reason = format!("already has the thread {}", id_of(comment.element));
        return Err(blocked(sheet, one(place), reason));
    }
    if let Some(part) = notes_part(session, sheet)
        && notes(&session.read(&part)?.root).any(|(_, note)| place_of(note) == Some(place))
    {
        let reason = format!("already has the note {NOTE}{}", sheet.shown(one(place)));
        return Err(blocked(sheet, one(place), reason));
    }
    Ok(())
}

/// The content of the `from` and the `to` of the anchor of a box, given the numbers of its
/// `x:Anchor`: each offset is in English Metric Units.
fn ends_of(anchor: [u32; 8]) -> [String; 2] {
    let end = |column: u32, left: u32, row: u32, top: u32| {
        let (right, down) = (left.saturating_mul(PIXEL), top.saturating_mul(PIXEL));
        [
            &format!("<xdr:col>{column}</xdr:col><xdr:colOff>{right}</xdr:colOff>"),
            &format!("<xdr:row>{row}</xdr:row><xdr:rowOff>{down}</xdr:rowOff>"),
        ]
        .map(String::as_str)
        .concat()
    };
    let [
        left,
        left_offset,
        top,
        top_offset,
        right,
        right_offset,
        bottom,
        bottom_offset,
    ] = anchor;
    [
        end(left, left_offset, top, top_offset),
        end(right, right_offset, bottom, bottom_offset),
    ]
}

/// The `mc:AlternateContent` that gives a reader with no VML the box of a note: its `commentPr`,
/// prefixed as `prefix` says, with the numbers of the box's `x:Anchor` and each offset in English
/// Metric Units.
fn fallback_of(prefix: &str, anchor: [u32; 8]) -> String {
    let (bound, own) = if prefix.is_empty() {
        ("xmlns".to_owned(), String::new())
    } else {
        (format!("xmlns:{prefix}"), format!("{prefix}:"))
    };
    let [from, to] = ends_of(anchor);
    [
        &format!(r#"<mc:AlternateContent xmlns:mc="{MC}" xmlns:xdr="{XDR}" {bound}="{S}">"#),
        &format!(
            r#"<mc:Choice xmlns:v="{}" Requires="v"/><mc:Fallback>"#,
            vml::V
        ),
        &format!(r#"<{own}commentPr defaultSize="0" autoFill="0" autoLine="0"><{own}anchor>"#),
        &format!("<{own}from>{from}</{own}from><{own}to>{to}</{own}to>"),
        &format!("</{own}anchor></{own}commentPr></mc:Fallback></mc:AlternateContent>"),
    ]
    .map(String::as_str)
    .concat()
}

/// The comment `name` names: a thread by the id of its first comment, a reply by its own id, a note
/// by `note:` and its cell.
fn find(session: &mut Session<Xlsx>, name: &str) -> Result<Named, EditError> {
    let unknown = || EditError::CommentName(name.to_owned());
    if let Some(cell) = name.strip_prefix(NOTE) {
        let range = CellRange::parse(cell).ok().ok_or_else(unknown)?;
        let place = (range.area.first_row, range.area.first_column);
        let sheet = called(worksheets(session)?, &range.sheet)
            .ok()
            .filter(|_| range.area == one(place))
            .ok_or_else(unknown)?;
        let part = notes_part(session, &sheet).ok_or_else(unknown)?;
        let ids = match threads_part(session, &sheet) {
            Some(threads) => thread_ids(&session.read(&threads)?.root),
            None => Vec::new(),
        };
        let index = note_index(&session.read(&part)?.root, |author, note| {
            place_of(note) == Some(place) && !ids.iter().any(|id| is_note_of(author, id))
        })
        .ok_or_else(unknown)?;
        return Ok(Named::Note(Note {
            index,
            place,
            sheet,
        }));
    }
    for sheet in worksheets(session)? {
        let Some(part) = threads_part(session, &sheet) else {
            continue;
        };
        let comments = threaded(&session.read(&part)?.root);
        let Some(index) = comments
            .iter()
            .position(|comment| id_of(comment.element).eq_ignore_ascii_case(name))
        else {
            continue;
        };
        let first = comments[comments[index].first];
        let id = id_of(first.element).to_owned();
        if first.first != index {
            let place = comments[index].place;
            return Ok(Named::Reply(Reply {
                part,
                place,
                sheet,
                thread: id,
            }));
        }
        let place = place_of(first.element).ok_or_else(unknown)?;
        let places = iter::once(first.place)
            .chain(replies(&comments, index).map(|answer| answer.place))
            .collect();
        return Ok(Named::Thread(Thread {
            id,
            part,
            place,
            places,
            sheet,
        }));
    }
    Err(unknown())
}

/// The part `source` relates with `kind` that the package holds.
fn held_part(package: &Package, source: &PartName, kind: &RelationshipType) -> Option<PartName> {
    package
        .relationships_of(Some(source))
        .into_iter()
        .filter_map(Result::ok)
        .filter(|related| kind.matches(&related.type_uri))
        .find_map(|related| match related.target {
            Target::Part(part) if package.contains(&part) => Some(part),
            Target::Part(_) | Target::External(_) | _ => None,
        })
}

/// The `id` of a threaded comment.
fn id_of(comment: &Element) -> &str {
    attribute(comment, "", "id").unwrap_or_default()
}

/// Whether a note by `author` is the note of the thread `id`.
fn is_note_of(author: &str, id: &str) -> bool {
    author
        .strip_prefix(THREAD_AUTHOR)
        .is_some_and(|named| named.eq_ignore_ascii_case(id))
}

/// Write the note of the thread `id`, on the cell at `place`, for the comments the thread now has;
/// the note is added when the cell has none.
fn keep_note(
    session: &mut Session<Xlsx>,
    now: SystemTime,
    (sheet, place): (&Sheet, Place),
    id: &str,
) -> Result<(), EditError> {
    if rewrite_note(session, sheet, id)? {
        return Ok(());
    }
    let Some(text) = text_of_thread(session, sheet, id)? else {
        return Ok(());
    };
    if let Some(part) = notes_part(session, sheet)
        && notes(&session.read(&part)?.root).any(|(_, note)| place_of(note) == Some(place))
    {
        return Ok(());
    }
    let author = format!("{THREAD_AUTHOR}{id}");
    let content = |prefix: &str| thread_text(prefix, &text);
    add_note(session, now, (sheet, place), (&author, id, None), content)
}

/// Put `added` last in the child `local` of the comments part's `root`, `authors` or
/// `commentList`, which is made when there is none.
fn list_in(root: &mut Element, local: &str, added: Element) {
    if child_place(root, local).is_none() {
        let place = child_place(root, "authors").map_or(0, |authors| authors + 1);
        let list = new_element(&root.name.prefix, local);
        root.children.insert(place, Node::Element(list));
    }
    if let Some(list) = children_mut(root, local).next() {
        list.children.push(Node::Element(added));
    }
}

/// The place among the children of `commentList` of the first note `wanted` takes, given its
/// author and its element.
fn note_index<W>(root: &Element, wanted: W) -> Option<usize>
where
    W: Fn(&str, &Element) -> bool,
{
    let authors = authors(root);
    notes(root)
        .find(|(_, note)| wanted(author_of(&authors, note), note))
        .map(|(index, _)| index)
}

/// The text of a note by `author`: the name in bold, then `text` on the line after it.
fn note_text(prefix: &str, author: &str, text: &str) -> Element {
    let mut element = new_element(prefix, "text");
    for (bold, written) in [(true, format!("{author}:")), (false, format!("\n{text}"))] {
        let mut properties = new_element(prefix, "rPr");
        if bold {
            properties
                .children
                .push(Node::Element(new_element(prefix, "b")));
        }
        for (local, name, value) in [
            ("sz", "val", "9"),
            ("color", "indexed", "81"),
            ("rFont", "val", "Tahoma"),
            ("charset", "val", "1"),
        ] {
            let mut property = new_element(prefix, local);
            set_attribute(&mut property, "", "", name, value);
            properties.children.push(Node::Element(property));
        }
        let mut run = new_element(prefix, "r");
        run.children.push(Node::Element(properties));
        run.children
            .push(Node::Element(text_element(prefix, &written, !bold)));
        element.children.push(Node::Element(run));
    }
    element
}

/// The notes the comments part's `root` holds, each with its place among the children of
/// `commentList`.
fn notes(root: &Element) -> impl Iterator<Item = (usize, &Element)> {
    child(root, "commentList")
        .into_iter()
        .flat_map(|list| list.children.iter().enumerate())
        .filter_map(|(place, node)| {
            if let Node::Element(note) = node
                && is_named(note, S, "comment")
            {
                Some((place, note))
            } else {
                None
            }
        })
}

fn notes_part(session: &Session<Xlsx>, sheet: &Sheet) -> Option<PartName> {
    let package = session.file().package();
    held_part(package, &sheet.part, &RelationshipType::COMMENTS)
}

/// The root `xml` gives for `part`, in `class`.
fn parsed(xml: &str, part: &PartName, class: ConformanceClass) -> Result<Element, EditError> {
    let mut root = parse(xml.as_bytes())
        .map_err(|error| PackageError::Xml {
            error,
            part: part.clone(),
        })?
        .root;
    root.set_class(class);
    Ok(root)
}

/// The id and the name of each person under the persons part's `root`.
fn people(root: &Element) -> impl Iterator<Item = (&str, String)> {
    root.child_elements()
        .filter(|person| is_named(person, XLTC, "person"))
        .filter_map(|person| {
            let name = attribute(person, "", "displayName").unwrap_or_default();
            Some((attribute(person, "", "id")?, unescape(name).into_owned()))
        })
}

/// The id of the person called `author`, added when the workbook has none of the name.
fn person(session: &mut Session<Xlsx>, now: SystemTime, author: &str) -> Result<String, EditError> {
    let part = related_or_added(
        session,
        &workbook_person::RELATIONSHIP_TYPE,
        workbook_person::CONTENT_TYPE,
        "/xl/persons/person{}.xml",
        NO_PERSONS,
    )?;
    if let Some((id, _)) = people(&session.read(&part)?.root).find(|(_, name)| name == author) {
        return Ok(id.to_owned());
    }
    let id = session.new_guid(now, &format!("person {author}"))?;
    let root = &mut session.tree(&part)?.root;
    let mut added = Element::new(qname(&root.name.prefix, "person", XLTC));
    set_attribute(&mut added, "", "", "displayName", &escape(author));
    set_attribute(&mut added, "", "", "id", &id);
    set_attribute(&mut added, "", "", "providerId", "None");
    mark(&mut added);
    append(root, added);
    Ok(id)
}

/// The cell the `ref` of a comment names.
fn place_of(comment: &Element) -> Option<Place> {
    let cells = area(attribute(comment, "", "ref")?)?;
    Some((cells.first_row, cells.first_column))
}

/// Write a comment on the cell at `place` into the sheet's threads: the answer to the thread
/// `parent`, or the first of a new one. Its id.
fn post(
    session: &mut Session<Xlsx>,
    now: SystemTime,
    (sheet, place): (&Sheet, Place),
    parent: Option<&str>,
    (author, text): (&str, &str),
) -> Result<String, EditError> {
    let person = person(session, now, author)?;
    let id = session.new_guid(now, &purpose(sheet, place, author, text))?;
    // Excel writes hundredths of a second.
    let mut time = stamp::instant(now);
    time.pop();
    let part = sheet_part(
        session,
        sheet,
        &worksheet_threaded_comments::RELATIONSHIP_TYPE,
        (
            worksheet_threaded_comments::CONTENT_TYPE,
            "/xl/threadedComments/threadedComment{}.xml",
        ),
        NO_THREADS,
    )?;
    let root = &mut session.tree(&part)?.root;
    let prefix = root.name.prefix.to_string();
    let mut comment = Element::new(qname(&prefix, "threadedComment", XLTC));
    set_attribute(&mut comment, "", "", "ref", &area_text(one(place)));
    set_attribute(&mut comment, "", "", "dT", &time);
    set_attribute(&mut comment, "", "", "personId", &person);
    set_attribute(&mut comment, "", "", "id", &id);
    if let Some(thread) = parent {
        set_attribute(&mut comment, "", "", "parentId", thread);
    }
    let mut written = Element::new(qname(&prefix, "text", XLTC));
    written.children.push(Node::Text(escape(text).into_owned()));
    comment.children.push(Node::Element(written));
    mark(&mut comment);
    append(root, comment);
    Ok(id)
}

/// What a comment's GUID is made from, besides the time.
fn purpose(sheet: &Sheet, place: Place, author: &str, text: &str) -> String {
    format!("comment {} {author} {text}", sheet.shown(one(place)))
}

/// Delete the note at `index` among the children of `commentList`, on the cell at `place`, with
/// every copy of its box, and the comments part when it was the last.
fn remove_note(
    session: &mut Session<Xlsx>,
    sheet: &Sheet,
    place: Place,
    index: usize,
) -> Result<(), EditError> {
    let mut shape = None;
    if let Some(part) = notes_part(session, sheet) {
        let root = &mut session.tree(&part)?.root;
        if let Some(list) = children_mut(root, "commentList").next()
            && let Node::Element(note) = list.children.remove(index)
        {
            shape = shape_id(&note);
        }
        if notes(root).next().is_none() {
            session.remove_part(&part)?;
        }
    }
    vml::remove(session, sheet, place)?;
    remove_copies(session, &sheet.part, &BTreeSet::from_iter(shape))
}

/// The replies of the thread whose first comment is at `first` among `comments`.
fn replies<'tree>(
    comments: &[Threaded<'tree>],
    first: usize,
) -> impl Iterator<Item = Threaded<'tree>> {
    comments
        .iter()
        .enumerate()
        .filter(move |(index, comment)| *index != first && comment.first == first)
        .map(|(_, comment)| *comment)
}

/// The prefix of the `xr` namespace in the comments part's `root`, declared and ignorable.
fn revision_prefix(root: &mut Element, class: ConformanceClass) -> String {
    let revision = declare(root, "xr", XR, class);
    let compatibility = declare(root, "mc", MC, class);
    let held = attribute(root, MC, "Ignorable").unwrap_or_default();
    if !held.split_whitespace().any(|prefix| prefix == revision) {
        let ignorable = format!("{held} {revision}");
        set_attribute(root, &compatibility, MC, "Ignorable", ignorable.trim());
    }
    revision
}

/// Write the note of the thread `id` again, for the comments the thread now has. Whether the thread
/// has a note.
fn rewrite_note(session: &mut Session<Xlsx>, sheet: &Sheet, id: &str) -> Result<bool, EditError> {
    let Some(text) = text_of_thread(session, sheet, id)? else {
        return Ok(false);
    };
    let Some(part) = notes_part(session, sheet) else {
        return Ok(false);
    };
    let found = note_index(&session.read(&part)?.root, |author, _| {
        is_note_of(author, id)
    });
    let Some(index) = found else {
        return Ok(false);
    };
    let root = &mut session.tree(&part)?.root;
    let prefix = root.name.prefix.to_string();
    if let Some(Node::Element(note)) = children_mut(root, "commentList")
        .next()
        .and_then(|list| list.children.get_mut(index))
    {
        note.children
            .retain(|node| !matches!(node, Node::Element(held) if is_named(held, S, "text")));
        note.children
            .insert(0, Node::Element(thread_text(&prefix, &text)));
        mark(note);
    }
    Ok(true)
}

/// The part `sheet` relates with `kind`; when it relates none, one added with the root `xml`
/// gives.
fn sheet_part(
    session: &mut Session<Xlsx>,
    sheet: &Sheet,
    kind: &RelationshipType,
    (content_type, template): (&str, &str),
    xml: &str,
) -> Result<PartName, EditError> {
    if let Some(part) = held_part(session.file().package(), &sheet.part, kind) {
        return Ok(part);
    }
    let root = parsed(xml, &sheet.part, session.class())?;
    let (part, _) = session.add_numbered_part(&sheet.part, kind, content_type, template, root)?;
    Ok(part)
}

/// A `t` that holds `text`, its white space kept as `preserve` says.
fn text_element(prefix: &str, text: &str, preserve: bool) -> Element {
    let mut element = new_element(prefix, "t");
    if preserve {
        set_attribute(&mut element, "xml", XML, "space", "preserve");
    }
    element.children.push(Node::Text(escape(text).into_owned()));
    element
}

/// The text of a threaded comment.
fn text_of(comment: &Element) -> String {
    comment
        .child_elements()
        .find(|held| is_named(held, XLTC, "text"))
        .map_or_else(String::new, |held| unescape(&child_text(held)).into_owned())
}

/// The text of `note`, without the first run when that is the name of `author` and a colon, and
/// without the line break after it.
fn text_of_note(note: &Element, author: &str) -> String {
    let mut named = false;
    let mut text = String::new();
    for (index, held) in sheet_children(note, "text").enumerate() {
        let written = if is_named(held, S, "r") {
            child(held, "t")
        } else {
            Some(held).filter(|element| is_named(element, S, "t"))
        };
        let piece = written.map_or_else(String::new, child_text);
        let shown = unescape(&piece);
        if index == 0 && is_named(held, S, "r") && shown.strip_suffix(':') == Some(author) {
            named = true;
        } else {
            text.push_str(&shown);
        }
    }
    if named && text.starts_with('\n') {
        text.remove(0);
    }
    text
}

/// The text the note of the thread `id` of `sheet` has for the comments the thread now has; `None`
/// when the sheet has no such thread.
fn text_of_thread(
    session: &mut Session<Xlsx>,
    sheet: &Sheet,
    id: &str,
) -> Result<Option<String>, EditError> {
    let Some(part) = threads_part(session, sheet) else {
        return Ok(None);
    };
    let comments = threaded(&session.read(&part)?.root);
    let first = comments
        .iter()
        .position(|comment| id_of(comment.element) == id);
    Ok(first.map(|index| {
        let answers: Vec<String> = replies(&comments, index)
            .map(|answer| text_of(answer.element))
            .collect();
        thread_note(&text_of(comments[index].element), &answers)
    }))
}

/// The thread `name` names, to answer or resolve.
fn thread_called(session: &mut Session<Xlsx>, name: &str) -> Result<Thread, EditError> {
    let reason = match find(session, name)? {
        Named::Note(_) => "is a note, and only a thread is answered or resolved".to_owned(),
        Named::Reply(answer) => {
            format!(
                "is a reply, and only its thread {} can be named",
                answer.thread
            )
        }
        Named::Thread(thread) => return Ok(thread),
    };
    Err(EditError::Blocked {
        range: name.to_owned(),
        reason,
    })
}

/// The ids of the threads under the threaded comments part's `root`.
fn thread_ids(root: &Element) -> Vec<String> {
    threaded(root)
        .iter()
        .enumerate()
        .filter(|(index, comment)| comment.first == *index)
        .map(|(_, comment)| id_of(comment.element).to_owned())
        .collect()
}

/// The text of the note beside a thread: its first comment, then each reply, with 4 spaces before
/// the first line of each.
fn thread_note(first: &str, answers: &[String]) -> String {
    let mut text = format!("[Threaded comment]\n\n{NOTICE}\n\nComment:\n    {first}");
    for answer in answers {
        text.push_str("\nReply:\n    ");
        text.push_str(answer);
    }
    text
}

/// The `text` of a thread's note, which holds `text`.
fn thread_text(prefix: &str, text: &str) -> Element {
    let mut element = new_element(prefix, "text");
    let preserve = text.ends_with(char::is_whitespace);
    element
        .children
        .push(Node::Element(text_element(prefix, text, preserve)));
    element
}

/// The comments under the threaded comments part's `root`, in order. One whose parent is not there
/// starts a thread of its own.
fn threaded(root: &Element) -> Vec<Threaded<'_>> {
    let held: Vec<(usize, &Element)> = root
        .children
        .iter()
        .enumerate()
        .filter_map(|(place, node)| {
            if let Node::Element(comment) = node
                && is_named(comment, XLTC, "threadedComment")
            {
                Some((place, comment))
            } else {
                None
            }
        })
        .collect();
    let indices: BTreeMap<String, usize> = held
        .iter()
        .enumerate()
        .map(|(index, (_, comment))| (id_of(comment).to_ascii_uppercase(), index))
        .collect();
    let parents: Vec<Option<usize>> = held
        .iter()
        .map(|(_, comment)| {
            let parent = attribute(comment, "", "parentId")?;
            indices.get(&parent.to_ascii_uppercase()).copied()
        })
        .collect();
    held.iter()
        .enumerate()
        .map(|(index, (place, element))| {
            let mut first = index;
            // Parents that name each other in a circle end the walk at the comment itself.
            for _ in &held {
                let Some(parent) = parents[first] else {
                    break;
                };
                first = parent;
                if first == index {
                    break;
                }
            }
            Threaded {
                element,
                first,
                place: *place,
            }
        })
        .collect()
}

fn threads_part(session: &Session<Xlsx>, sheet: &Sheet) -> Option<PartName> {
    let package = session.file().package();
    held_part(package, &sheet.part, &RelationshipType::THREADED_COMMENT)
}
