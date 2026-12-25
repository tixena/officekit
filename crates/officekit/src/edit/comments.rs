//! Comments: listed with their threads, added on a stretch of text, answered, resolved, and
//! removed with what anchors them. Threads and the resolved state live in
//! `word/commentsExtended.xml`, whose entries name each comment's last paragraph.

use alloc::collections::{BTreeMap, BTreeSet};

use officekit_xml::element::{Element, Node};
use officekit_xml::name::Namespace;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::RelationshipType;
use serde_json::{Value, json};

use super::EditError;
use super::address::{Address, Position};
use super::operation::splice;
use super::session::{Session, related_part, resolve as locate, stories};
use super::text::{TextMarkup, paragraph_text, paragraphs, run_text};
use super::tree::{
    Loc, MC, W, W14, W15, at, at_mut, attribute, declare, is_named, is_w, locations, mark, new_w,
    path_of, qname, set_attribute, w_prefix,
};
use crate::docx::Docx;
use crate::parts::{wordprocessing_comments, wordprocessing_comments_ex};

/// The largest `w14:paraId` Word accepts, plus one.
const PARAGRAPH_IDS: u32 = 0x8000_0000;

/// One comment and its replies.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CommentEntry {
    /// The positions the comment's range starts and ends at, when its range markers sit inside
    /// paragraphs.
    pub anchor: Option<(Position, Position)>,
    /// The author's name.
    pub author: String,
    /// The date as written, when the comment has one.
    pub date: Option<String>,
    /// The comment's id.
    pub id: u32,
    /// The author's initials.
    pub initials: Option<String>,
    /// The replies, in order; a reply's own `replies` is empty.
    pub replies: Vec<Self>,
    /// Whether the comment is marked resolved.
    pub resolved: bool,
    /// The comment's text, its paragraphs joined with line breaks.
    pub text: String,
}

impl CommentEntry {
    /// The comment as JSON.
    #[must_use = "this only returns the value"]
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "author": self.author,
            "initials": self.initials,
            "date": self.date,
            "resolved": self.resolved,
            "text": self.text,
            "anchor": self.anchor.as_ref().map(|(start, end)| json!({ "start": start.to_json(), "end": end.to_json() })),
            "replies": self.replies.iter().map(Self::to_json).collect::<Vec<_>>(),
        })
    }
}

/// The `w14:paraId` of the last paragraph of `comment`.
fn last_paragraph_id(comment: &Element) -> Option<String> {
    comment
        .child_elements()
        .filter(|child| is_w(child, "p"))
        .last()
        .and_then(|paragraph| attribute(paragraph, W14, "paraId"))
        .map(str::to_owned)
}

fn comment_id(comment: &Element) -> Option<u32> {
    attribute(comment, W, "id").and_then(|id| id.parse().ok())
}

/// The threads of `commentsExtended.xml`: each paragraph id to its parent's and whether it is
/// done.
fn extended(root: Option<&Element>) -> BTreeMap<String, (Option<String>, bool)> {
    root.into_iter()
        .flat_map(Element::child_elements)
        .filter(|entry| is_named(entry, W15, "commentEx"))
        .filter_map(|entry| {
            let id = attribute(entry, W15, "paraId")?.to_owned();
            let parent = attribute(entry, W15, "paraIdParent").map(str::to_owned);
            let done = matches!(attribute(entry, W15, "done"), Some("1" | "true" | "on"));
            Some((id, (parent, done)))
        })
        .collect()
}

/// Every comment of `docx`, each top-level one with its replies.
pub fn list(docx: &Docx) -> Result<Vec<CommentEntry>, EditError> {
    let package = docx.package();
    let main = docx.main_document_part();
    let Some(part) = related_part(package, main, &RelationshipType::COMMENTS)? else {
        return Ok(Vec::new());
    };
    let document = package.tree_at(&part)?;
    let thread_part = related_part(package, main, &RelationshipType::COMMENTS_EXTENDED)?
        .map(|name| package.tree_at(&name))
        .transpose()?;
    let threads = extended(thread_part.as_ref().map(|tree| &tree.root));
    let anchors = anchors(docx)?;
    let mut entries = Vec::new();
    let mut by_paragraph = BTreeMap::new();
    for comment in document
        .root
        .child_elements()
        .filter(|child| is_w(child, "comment"))
    {
        let Some(id) = comment_id(comment) else {
            continue;
        };
        let text: Vec<String> = paragraphs(TextMarkup::Word, comment)
            .iter()
            .map(|loc| paragraph_text(TextMarkup::Word, comment, loc).text)
            .collect();
        let paragraph = last_paragraph_id(comment);
        let (parent, resolved) = paragraph
            .as_ref()
            .and_then(|key| threads.get(key))
            .cloned()
            .unwrap_or((None, false));
        if let Some(key) = &paragraph {
            by_paragraph.insert(key.clone(), id);
        }
        entries.push((
            parent,
            CommentEntry {
                anchor: anchors.get(&id).cloned(),
                author: attribute(comment, W, "author")
                    .unwrap_or_default()
                    .to_owned(),
                date: attribute(comment, W, "date").map(str::to_owned),
                id,
                initials: attribute(comment, W, "initials").map(str::to_owned),
                replies: Vec::new(),
                resolved,
                text: text.join("\n"),
            },
        ));
    }
    let parent_of: BTreeMap<u32, u32> = entries
        .iter()
        .filter_map(|(parent, entry)| Some((entry.id, *by_paragraph.get(parent.as_ref()?)?)))
        .collect();
    let top = |mut id: u32| {
        for _ in 0_u8..64 {
            match parent_of.get(&id) {
                Some(parent) if *parent != id => id = *parent,
                _ => break,
            }
        }
        id
    };
    let mut listed: Vec<CommentEntry> = Vec::new();
    let mut replies: Vec<(u32, CommentEntry)> = Vec::new();
    for (_, entry) in entries {
        let root = top(entry.id);
        if root == entry.id {
            listed.push(entry);
        } else {
            replies.push((root, entry));
        }
    }
    for (root, reply) in replies {
        if let Some(parent) = listed.iter_mut().find(|entry| entry.id == root) {
            parent.replies.push(reply);
        }
    }
    Ok(listed)
}

/// The positions each comment's range markers give, where they sit inside paragraphs.
fn anchors(docx: &Docx) -> Result<BTreeMap<u32, (Position, Position)>, EditError> {
    let class = docx.conformance_class();
    let mut starts = BTreeMap::new();
    let mut ends = BTreeMap::new();
    for part in stories(docx)? {
        let document = docx.package().tree_at(&part)?;
        let root = &document.root;
        for paragraph in paragraphs(TextMarkup::Word, root) {
            let shown = paragraph_text(TextMarkup::Word, root, &paragraph);
            for (loc, index) in &shown.markers {
                let Some(marker) = at(root, loc) else {
                    continue;
                };
                let Some(id) = comment_id(marker) else {
                    continue;
                };
                let start = is_w(marker, "commentRangeStart");
                if !start && !is_w(marker, "commentRangeEnd") {
                    continue;
                }
                let place = if start || *index == 0 {
                    shown.position_at(*index, false)
                } else {
                    shown.position_at(*index, true)
                };
                let Some((run, offset)) = place else {
                    continue;
                };
                let position = Position::new(
                    Address::new(part.clone(), path_of(root, &run, class)),
                    offset,
                );
                if start {
                    starts.insert(id, position);
                } else {
                    ends.insert(id, position);
                }
            }
        }
    }
    Ok(starts
        .into_iter()
        .filter_map(|(id, start)| Some((id, (start, ends.get(&id)?.clone()))))
        .collect())
}

/// The comments part, added with an empty `w:comments` root when the document has none.
pub fn comments_part(session: &mut Session<Docx>) -> Result<PartName, EditError> {
    if let Some(part) = session.related(&RelationshipType::COMMENTS)? {
        return Ok(part);
    }
    let class = session.class();
    let mut root = new_w("w", "comments");
    declare(&mut root, "w", W, class);
    declare(&mut root, "w14", W14, class);
    declare(&mut root, "mc", MC, class);
    set_attribute(&mut root, "mc", MC, "Ignorable", "w14");
    session.add_part(
        &RelationshipType::COMMENTS,
        wordprocessing_comments::CONTENT_TYPE,
        "/word/comments{}.xml",
        root,
    )
}

/// The `commentsExtended.xml` part, added with an empty `w15:commentsEx` root when the document
/// has none.
fn extended_part(session: &mut Session<Docx>) -> Result<PartName, EditError> {
    if let Some(part) = session.related(&RelationshipType::COMMENTS_EXTENDED)? {
        return Ok(part);
    }
    let class = session.class();
    let mut root = Element::new(qname("w15", "commentsEx", W15));
    declare(&mut root, "w15", W15, class);
    session.add_part(
        &RelationshipType::COMMENTS_EXTENDED,
        wordprocessing_comments_ex::CONTENT_TYPE,
        "/word/commentsExtended{}.xml",
        root,
    )
}

/// The next `w14:paraId` no paragraph of the document's stories uses.
fn paragraph_ids(session: &mut Session<Docx>) -> Result<u32, EditError> {
    let mut used = BTreeSet::new();
    for part in session.stories()? {
        for (_, element) in locations(&session.read(&part)?.root) {
            if let Some(value) = attribute(element, W14, "paraId")
                .and_then(|text| u32::from_str_radix(text, 16).ok())
            {
                used.insert(value);
            }
        }
    }
    let next = used.last().map_or(1, |last| last + 1);
    if next < PARAGRAPH_IDS - 1 {
        return Ok(next);
    }
    Ok((1..PARAGRAPH_IDS)
        .find(|id| !used.contains(id))
        .unwrap_or(1))
}

/// The `w:comment` `id` with `paragraphs`, each given a fresh `w14:paraId`, the first starting with
/// the annotation reference; the comments root gets the `w14` declaration it needs.
fn comment_element(
    session: &mut Session<Docx>,
    part: &PartName,
    id: u32,
    author: &str,
    initials: &str,
    mut paragraphs: Vec<Element>,
) -> Result<(Element, String), EditError> {
    let next = paragraph_ids(session)?;
    let class = session.class();
    let document = session.tree(part)?;
    let prefix = w_prefix(&document.root);
    let w14 = declare(&mut document.root, "w14", W14, class);
    if paragraphs.is_empty() {
        paragraphs.push(new_w(&prefix, "p"));
    }
    let mut last = String::new();
    for (number, paragraph) in (next..).zip(paragraphs.iter_mut()) {
        last = format!("{number:08X}");
        set_attribute(paragraph, &w14, W14, "paraId", &last);
    }
    if let Some(first) = paragraphs.first_mut() {
        let place = first
            .children
            .iter()
            .position(|node| matches!(node, Node::Element(child) if is_w(child, "pPr")))
            .map_or(0, |found| found + 1);
        let mut run = new_w(&prefix, "r");
        run.children
            .push(Node::Element(new_w(&prefix, "annotationRef")));
        first.children.insert(place, Node::Element(run));
    }
    let mut comment = new_w(&prefix, "comment");
    set_attribute(&mut comment, &prefix, W, "id", &id.to_string());
    set_attribute(&mut comment, &prefix, W, "author", author);
    if !initials.is_empty() {
        set_attribute(&mut comment, &prefix, W, "initials", initials);
    }
    comment
        .children
        .extend(paragraphs.into_iter().map(Node::Element));
    mark(&mut comment);
    Ok((comment, last))
}

/// The next comment id the comments part does not use.
fn next_id(session: &mut Session<Docx>, part: &PartName) -> Result<u32, EditError> {
    Ok(session
        .read(part)?
        .root
        .child_elements()
        .filter(|child| is_w(child, "comment"))
        .filter_map(comment_id)
        .max()
        .map_or(0, |id| id + 1))
}

/// The place in the run's parent where a marker at `offset` in the run at `run` goes: before the
/// run, after it, or between the two runs it is split into.
fn place_at(root: &mut Element, run: &[usize], offset: usize) -> Option<(Loc, usize)> {
    let (index, parent) = run.split_last()?;
    let element = at(root, run)?;
    let length = run_text(element).0.chars().count();
    if offset == 0 {
        return Some((parent.to_vec(), *index));
    }
    if offset >= length {
        return Some((parent.to_vec(), index + 1));
    }
    let mut second = element.clone();
    splice(&mut second, 0, offset, None);
    let first = at_mut(root, run)?;
    splice(first, offset, length, None);
    let holder = at_mut(root, parent)?;
    holder.children.insert(index + 1, Node::Element(second));
    Some((parent.to_vec(), index + 1))
}

/// A `w:<local>` with the `w:id` `id`.
fn marker(prefix: &str, local: &str, id: u32) -> Element {
    let mut element = new_w(prefix, local);
    set_attribute(&mut element, prefix, W, "id", &id.to_string());
    element
}

/// A run holding the `w:commentReference` of `id`.
fn reference_run(prefix: &str, id: u32) -> Element {
    let mut run = new_w(prefix, "r");
    run.children
        .push(Node::Element(marker(prefix, "commentReference", id)));
    mark(&mut run);
    run
}

/// Add a comment with `paragraphs` on the text from `start` to `end`.
pub fn add(
    session: &mut Session<Docx>,
    start: &Position,
    end: &Position,
    author: &str,
    initials: &str,
    paragraphs: Vec<Element>,
) -> Result<(), EditError> {
    let part = comments_part(session)?;
    let id = next_id(session, &part)?;
    let (comment, _) = comment_element(session, &part, id, author, initials, paragraphs)?;
    session
        .tree(&part)?
        .root
        .children
        .push(Node::Element(comment));
    if start.run.part.folded() != end.run.part.folded() {
        return Err(EditError::Position(
            "the start and the end are in different parts".to_owned(),
        ));
    }
    let document = session.tree(&start.run.part)?;
    let start_run = locate(document, &start.run)?;
    let end_run = locate(document, &end.run)?;
    if end_run < start_run || (end_run == start_run && end.offset < start.offset) {
        return Err(EditError::Position(
            "the end comes before the start".to_owned(),
        ));
    }
    let root = &mut document.root;
    let prefix = w_prefix(root);
    let not_a_run =
        |position: &Position| EditError::Position(format!("{} is not a run", position.run));
    let (end_parent, end_index) =
        place_at(root, &end_run, end.offset).ok_or_else(|| not_a_run(end))?;
    let end_holder = at_mut(root, &end_parent).ok_or_else(|| not_a_run(end))?;
    end_holder.children.insert(
        end_index,
        Node::Element(marker(&prefix, "commentRangeEnd", id)),
    );
    end_holder
        .children
        .insert(end_index + 1, Node::Element(reference_run(&prefix, id)));
    let (start_parent, start_index) =
        place_at(root, &start_run, start.offset).ok_or_else(|| not_a_run(start))?;
    let start_holder = at_mut(root, &start_parent).ok_or_else(|| not_a_run(start))?;
    start_holder.children.insert(
        start_index,
        Node::Element(marker(&prefix, "commentRangeStart", id)),
    );
    Ok(())
}

/// The `w:comment` `id` of the comments part, and the paragraph id of its last paragraph, given
/// one when it has none.
fn last_paragraph(
    session: &mut Session<Docx>,
    part: &PartName,
    id: u32,
) -> Result<String, EditError> {
    let next = paragraph_ids(session)?;
    let class = session.class();
    let document = session.tree(part)?;
    let w14 = declare(&mut document.root, "w14", W14, class);
    let comment = document
        .root
        .children
        .iter_mut()
        .find_map(|node| {
            if let Node::Element(child) = node
                && is_w(child, "comment")
                && comment_id(child) == Some(id)
            {
                Some(child)
            } else {
                None
            }
        })
        .ok_or(EditError::Comment(id))?;
    if let Some(found) = last_paragraph_id(comment) {
        return Ok(found);
    }
    let prefix = comment.name.prefix.to_string();
    if !comment.child_elements().any(|child| is_w(child, "p")) {
        comment.children.push(Node::Element(new_w(&prefix, "p")));
    }
    let value = format!("{next:08X}");
    if let Some(Node::Element(paragraph)) = comment
        .children
        .iter_mut()
        .rev()
        .find(|node| matches!(node, Node::Element(child) if is_w(child, "p")))
    {
        set_attribute(paragraph, &w14, W14, "paraId", &value);
    }
    Ok(value)
}

/// The `w15:commentEx` of the paragraph id `paragraph`, added when absent; the place of the entry.
fn thread_entry(
    session: &mut Session<Docx>,
    paragraph: &str,
) -> Result<(PartName, usize), EditError> {
    let part = extended_part(session)?;
    let document = session.tree(&part)?;
    let root = &mut document.root;
    if let Some(place) = root.children.iter().position(|node| {
        matches!(node, Node::Element(entry) if is_named(entry, W15, "commentEx") && attribute(entry, W15, "paraId") == Some(paragraph))
    }) {
        return Ok((part, place));
    }
    let prefix = super::tree::prefix_of(root, &[], W15).unwrap_or_else(|| "w15".to_owned());
    let mut entry = Element::new(qname(&prefix, "commentEx", W15));
    set_attribute(&mut entry, &prefix, W15, "paraId", paragraph);
    set_attribute(&mut entry, &prefix, W15, "done", "0");
    root.children.push(Node::Element(entry));
    Ok((part, root.children.len() - 1))
}

/// Set the attribute `local` of the thread entry at `place`.
fn set_thread(
    session: &mut Session<Docx>,
    part: &PartName,
    place: usize,
    local: &str,
    value: &str,
) -> Result<(), EditError> {
    let document = session.tree(part)?;
    let prefix =
        super::tree::prefix_of(&document.root, &[], W15).unwrap_or_else(|| "w15".to_owned());
    if let Some(Node::Element(entry)) = document.root.children.get_mut(place) {
        set_attribute(entry, &prefix, W15, local, value);
        mark(entry);
    }
    Ok(())
}

/// Answer the comment `parent` with `paragraphs`: a comment anchored on the parent's range and
/// threaded under it.
pub fn reply(
    session: &mut Session<Docx>,
    parent: u32,
    author: &str,
    initials: &str,
    paragraphs: Vec<Element>,
) -> Result<(), EditError> {
    let part = session
        .related(&RelationshipType::COMMENTS)?
        .ok_or(EditError::Comment(parent))?;
    let parent_paragraph = last_paragraph(session, &part, parent)?;
    let id = next_id(session, &part)?;
    let (comment, paragraph) = comment_element(session, &part, id, author, initials, paragraphs)?;
    session
        .tree(&part)?
        .root
        .children
        .push(Node::Element(comment));
    for story in session.stories()? {
        let document = session.tree(&story)?;
        let root = &mut document.root;
        let prefix = w_prefix(root);
        let mut places: Vec<(Loc, Element)> = Vec::new();
        for (loc, element) in locations(root) {
            if comment_id(element) != Some(parent)
                || !element.name.namespace.eq(&Namespace::from_uri(W))
            {
                continue;
            }
            match &*element.name.local {
                "commentRangeStart" => places.push((loc, marker(&prefix, "commentRangeStart", id))),
                "commentRangeEnd" => places.push((loc, marker(&prefix, "commentRangeEnd", id))),
                "commentReference" => {
                    if let Some((_, run)) = loc.split_last() {
                        places.push((run.to_vec(), reference_run(&prefix, id)));
                    }
                }
                _ => {}
            }
        }
        places.sort_by(|left, right| right.0.cmp(&left.0));
        for (loc, element) in places {
            if let Some((index, parent_loc)) = loc.split_last()
                && let Some(holder) = at_mut(root, parent_loc)
            {
                holder.children.insert(index + 1, Node::Element(element));
            }
        }
    }
    let (thread, _) = thread_entry(session, &parent_paragraph)?;
    let (_, place) = thread_entry(session, &paragraph)?;
    set_thread(session, &thread, place, "paraIdParent", &parent_paragraph)
}

/// Mark the comment `id` resolved, or open again.
pub fn resolve(session: &mut Session<Docx>, id: u32, resolved: bool) -> Result<(), EditError> {
    let part = session
        .related(&RelationshipType::COMMENTS)?
        .ok_or(EditError::Comment(id))?;
    let paragraph = last_paragraph(session, &part, id)?;
    let (thread, place) = thread_entry(session, &paragraph)?;
    set_thread(
        session,
        &thread,
        place,
        "done",
        if resolved { "1" } else { "0" },
    )
}

/// Remove the comment `id`, its range markers and references, its thread entry, and its replies.
pub fn remove(session: &mut Session<Docx>, id: u32) -> Result<(), EditError> {
    let Some(part) = session.related(&RelationshipType::COMMENTS)? else {
        return Ok(());
    };
    let paragraph = session
        .read(&part)?
        .root
        .child_elements()
        .find(|child| is_w(child, "comment") && comment_id(child) == Some(id))
        .and_then(last_paragraph_id);
    session.tree(&part)?.root.children.retain(|node| {
        !matches!(node, Node::Element(child) if is_w(child, "comment") && comment_id(child) == Some(id))
    });
    for story in session.stories()? {
        let document = session.tree(&story)?;
        let root = &mut document.root;
        let mut doomed: Vec<Loc> = Vec::new();
        for (loc, element) in locations(root) {
            if comment_id(element) == Some(id)
                && element.name.namespace == Namespace::from_uri(W)
                && matches!(
                    &*element.name.local,
                    "commentRangeStart" | "commentRangeEnd" | "commentReference"
                )
            {
                doomed.push(loc);
            }
        }
        doomed.sort();
        for loc in doomed.iter().rev() {
            if let Some((index, parent)) = loc.split_last()
                && let Some(holder) = at_mut(root, parent)
            {
                holder.children.remove(*index);
                let empty_run = is_w(holder, "r")
                    && !holder
                        .children
                        .iter()
                        .any(|node| matches!(node, Node::Element(child) if !is_w(child, "rPr")));
                if empty_run
                    && let Some((run_index, run_parent)) = parent.split_last()
                    && let Some(run_holder) = at_mut(root, run_parent)
                {
                    run_holder.children.remove(*run_index);
                }
            }
        }
    }
    let Some(last) = paragraph else {
        return Ok(());
    };
    let Some(thread) = session.related(&RelationshipType::COMMENTS_EXTENDED)? else {
        return Ok(());
    };
    let replies: Vec<String> = session
        .read(&thread)?
        .root
        .child_elements()
        .filter(|entry| attribute(entry, W15, "paraIdParent") == Some(last.as_str()))
        .filter_map(|entry| attribute(entry, W15, "paraId").map(str::to_owned))
        .collect();
    session.tree(&thread)?.root.children.retain(|node| {
        !matches!(node, Node::Element(entry) if attribute(entry, W15, "paraId") == Some(last.as_str()))
    });
    let reply_ids: Vec<u32> = session
        .read(&part)?
        .root
        .child_elements()
        .filter(|child| is_w(child, "comment"))
        .filter(|child| last_paragraph_id(child).is_some_and(|found| replies.contains(&found)))
        .filter_map(comment_id)
        .collect();
    for reply in reply_ids {
        remove(session, reply)?;
    }
    Ok(())
}
