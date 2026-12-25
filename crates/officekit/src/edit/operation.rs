//! The operations of a batch, read from JSON, and how each changes the document's trees.

use alloc::collections::BTreeMap;
use core::mem;

use officekit_xml::element::{Element, Node};
use officekit_xml::name::Namespace;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::Target;
use os_shim::System;
use serde_json::Value;

use super::address::{Address, Position};
use super::file::EditedFile;
use super::session::{Session, drop_bound_declarations, resolve};
use super::text::{ParagraphText, TextMarkup, paragraph_text};
use super::tree::{Loc, R, W, XML, at, at_mut, is_w, mark, new_w, set_attribute};
use super::{EditError, Markdown, carry, comments, json};
use crate::docx::Docx;

/// What an insert or a replace writes.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Content {
    /// One element or an array of elements, in the JSON form.
    Json(Value),
    /// Markdown, converted by the editor's [`Markdown`] converter into blocks written into this
    /// document's styles, numbering and relationships.
    Markdown(String),
}

/// One change of a batch.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Operation {
    /// Add a comment on the text from `start` to `end`, of one paragraph or across paragraphs.
    AddComment {
        /// The author's name.
        author: String,
        /// The position after the commented text.
        end: Position,
        /// The author's initials.
        initials: String,
        /// The position of the commented text's first character.
        start: Position,
        /// The comment's text, markdown when the editor has a converter, else plain text whose
        /// lines are paragraphs.
        text: String,
    },
    /// Delete an element; what a deleted paragraph carries follows the editor's rules.
    Delete {
        /// The element.
        target: Address,
    },
    /// Insert content after an element, as its next siblings.
    InsertAfter {
        /// What to insert.
        content: Content,
        /// The element.
        target: Address,
    },
    /// Insert content before an element, as its previous siblings.
    InsertBefore {
        /// What to insert.
        content: Content,
        /// The element.
        target: Address,
    },
    /// Move an element before another.
    Move {
        /// The element it goes before.
        before: Address,
        /// The element moved.
        target: Address,
    },
    /// Replace an element with content.
    Replace {
        /// What replaces it.
        content: Content,
        /// The element.
        target: Address,
    },
    /// Replace the text from `start` to `end`, within one paragraph, with `text`; the new text
    /// takes the formatting of the run `start` is in.
    ReplaceText {
        /// The position after the replaced text.
        end: Position,
        /// The position of the replaced text's first character.
        start: Position,
        /// The new text; a tab becomes `w:tab` and a line break `w:br`.
        text: String,
    },
    /// Answer a comment.
    ReplyToComment {
        /// The author's name.
        author: String,
        /// The author's initials.
        initials: String,
        /// The id of the comment answered.
        parent: u32,
        /// The reply's text, as for [`AddComment`](Self::AddComment).
        text: String,
    },
    /// Mark a comment resolved, or open it again.
    ResolveComment {
        /// The comment's id.
        id: u32,
        /// Whether it is resolved.
        resolved: bool,
    },
}

/// One of the five operations every file kind has, its content in the JSON form.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum ElementOperation {
    /// Delete an element, with everything under it and nothing else.
    Delete {
        /// The element.
        target: Address,
    },
    /// Insert content after an element, as its next siblings.
    InsertAfter {
        /// One element or an array of elements.
        json: Value,
        /// The element.
        target: Address,
    },
    /// Insert content before an element, as its previous siblings.
    InsertBefore {
        /// One element or an array of elements.
        json: Value,
        /// The element.
        target: Address,
    },
    /// Move an element before another.
    Move {
        /// The element it goes before.
        before: Address,
        /// The element moved.
        target: Address,
    },
    /// Replace an element with content.
    Replace {
        /// One element or an array of elements.
        json: Value,
        /// The element.
        target: Address,
    },
}

/// A stretch of one paragraph's text, resolved from two positions.
#[derive(Debug)]
pub struct TextRange {
    /// The place of the run the stretch starts in.
    pub first: Loc,
    /// Where the stretch starts in the paragraph's text, in `char`s.
    pub from: usize,
    pub paragraph: Loc,
    pub shown: ParagraphText,
    /// Where the stretch ends in the paragraph's text, in `char`s.
    pub to: usize,
}

/// Where inserted elements go, against the target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    After,
    Before,
    Instead,
}

impl Operation {
    /// The operations of a batch, a JSON array of operations.
    ///
    /// # Errors
    ///
    /// [`EditError::Batch`] for a value that is not an array, and the errors of
    /// [`from_json`](Self::from_json).
    pub fn batch_from_json(value: &Value) -> Result<Vec<Self>, EditError> {
        value
            .as_array()
            .ok_or_else(|| EditError::Batch("a batch is an array of operations".to_owned()))?
            .iter()
            .map(Self::from_json)
            .collect()
    }

    /// The operation an object gives: `op` names it (`delete`, `insert_before`, `insert_after`,
    /// `replace`, `move`, `replace_text`, `add_comment`, `reply_to_comment`, `resolve_comment`),
    /// an address is its text form, a position is `{"run": "<address>", "offset": n}`, and
    /// content is `"json": <element or array>` or `"markdown": "<text>"`.
    ///
    /// ```rust
    /// use officekit::edit::Operation;
    /// use serde_json::json;
    ///
    /// # fn main() -> Result<(), Box<dyn core::error::Error>> {
    /// let operation = Operation::from_json(&json!({
    ///     "op": "replace",
    ///     "target": "/word/document.xml /w:document[1]/w:body[1]/w:p[2]",
    ///     "markdown": "## Scope",
    /// }))?;
    /// assert!(matches!(operation, Operation::Replace { .. }));
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// [`EditError::Batch`] for an object of another shape, and [`EditError::Address`] for an
    /// address that does not parse.
    pub fn from_json(value: &Value) -> Result<Self, EditError> {
        let missing = |key: &str| EditError::Batch(format!("`{key}` is missing in {value}"));
        let text = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| missing(key))
        };
        let address = |key: &str| Address::parse(&text(key)?);
        let position = |key: &str| Position::from_json(value.get(key).ok_or_else(|| missing(key))?);
        let id = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_u64)
                .and_then(|id| u32::try_from(id).ok())
                .ok_or_else(|| missing(key))
        };
        let content = || {
            value.get("json").map_or_else(
                || text("markdown").map(Content::Markdown),
                |json| Ok(Content::Json(json.clone())),
            )
        };
        let op = text("op")?;
        Ok(match op.as_str() {
            "add_comment" => Self::AddComment {
                author: text("author")?,
                end: position("end")?,
                initials: text("initials").unwrap_or_default(),
                start: position("start")?,
                text: text("text")?,
            },
            "delete" => Self::Delete {
                target: address("target")?,
            },
            "insert_after" => Self::InsertAfter {
                content: content()?,
                target: address("target")?,
            },
            "insert_before" => Self::InsertBefore {
                content: content()?,
                target: address("target")?,
            },
            "move" => Self::Move {
                before: address("before")?,
                target: address("target")?,
            },
            "replace" => Self::Replace {
                content: content()?,
                target: address("target")?,
            },
            "replace_text" => Self::ReplaceText {
                end: position("end")?,
                start: position("start")?,
                text: text("text")?,
            },
            "reply_to_comment" => Self::ReplyToComment {
                author: text("author")?,
                initials: text("initials").unwrap_or_default(),
                parent: id("parent")?,
                text: text("text")?,
            },
            "resolve_comment" => Self::ResolveComment {
                id: id("id")?,
                resolved: value
                    .get("resolved")
                    .and_then(Value::as_bool)
                    .unwrap_or(true),
            },
            other => {
                return Err(EditError::Batch(format!(
                    "no operation is called `{other}`"
                )));
            }
        })
    }
}

impl ElementOperation {
    /// Apply the operation to the session's trees.
    ///
    /// # Errors
    ///
    /// [`EditError::NotFound`] for an address no element has, [`EditError::Position`] for a part's
    /// root, and [`EditError::Json`] for content that is no element.
    pub fn apply<F>(&self, session: &mut Session<F>) -> Result<(), EditError>
    where
        F: EditedFile,
    {
        match self {
            Self::Delete { target } => remove(session, target),
            Self::InsertAfter { json, target } => {
                insert(session, target, json_elements(json)?, Place::After)
            }
            Self::InsertBefore { json, target } => {
                insert(session, target, json_elements(json)?, Place::Before)
            }
            Self::Move { before, target } => move_before(session, target, before),
            Self::Replace { json, target } => {
                insert(session, target, json_elements(json)?, Place::Instead)
            }
        }
    }

    /// The element operation `value` gives, by the names and fields of
    /// [`Operation::from_json`]; `None` when its `op` names none of the five.
    ///
    /// # Errors
    ///
    /// [`EditError::Batch`] for one of the five without its fields, `markdown` in place of `json`
    /// among them, and [`EditError::Address`] for an address that does not parse.
    pub fn from_json(value: &Value) -> Result<Option<Self>, EditError> {
        let missing = |key: &str| EditError::Batch(format!("`{key}` is missing in {value}"));
        let address = |key: &str| {
            Address::parse(
                value
                    .get(key)
                    .and_then(Value::as_str)
                    .ok_or_else(|| missing(key))?,
            )
        };
        let content = || value.get("json").cloned().ok_or_else(|| missing("json"));
        Ok(Some(match value.get("op").and_then(Value::as_str) {
            Some("delete") => Self::Delete {
                target: address("target")?,
            },
            Some("insert_after") => Self::InsertAfter {
                json: content()?,
                target: address("target")?,
            },
            Some("insert_before") => Self::InsertBefore {
                json: content()?,
                target: address("target")?,
            },
            Some("move") => Self::Move {
                before: address("before")?,
                target: address("target")?,
            },
            Some("replace") => Self::Replace {
                json: content()?,
                target: address("target")?,
            },
            _ => return Ok(None),
        }))
    }
}

/// Apply `operation` to the session's trees.
pub async fn apply<M, S>(
    session: &mut Session<Docx>,
    markdown: &M,
    system: &S,
    operation: &Operation,
) -> Result<(), EditError>
where
    M: Markdown,
    S: System + ?Sized,
{
    match operation {
        Operation::AddComment {
            author,
            end,
            initials,
            start,
            text,
        } => {
            let paragraphs = comment_paragraphs(session, markdown, system, text).await?;
            comments::add(session, start, end, author, initials, paragraphs)
        }
        Operation::Delete { target } => carry::delete(session, target),
        Operation::InsertAfter { content, target } => {
            let elements = elements(session, markdown, system, content, &target.part).await?;
            insert(session, target, elements, Place::After)
        }
        Operation::InsertBefore { content, target } => {
            let elements = elements(session, markdown, system, content, &target.part).await?;
            insert(session, target, elements, Place::Before)
        }
        Operation::Move { before, target } => move_before(session, target, before),
        Operation::Replace { content, target } => {
            let elements = elements(session, markdown, system, content, &target.part).await?;
            match content {
                Content::Json(_) => insert(session, target, elements, Place::Instead),
                Content::Markdown(_) => carry::replace_markdown(session, target, elements),
            }
        }
        Operation::ReplaceText { end, start, text } => replace_text(session, start, end, text),
        Operation::ReplyToComment {
            author,
            initials,
            parent,
            text,
        } => {
            let paragraphs = comment_paragraphs(session, markdown, system, text).await?;
            comments::reply(session, *parent, author, initials, paragraphs)
        }
        Operation::ResolveComment { id, resolved } => comments::resolve(session, *id, *resolved),
    }
}

/// The paragraphs of a comment's text: the converter's blocks for the comments part, or, with no
/// converter, one paragraph per line.
async fn comment_paragraphs<M, S>(
    session: &mut Session<Docx>,
    markdown: &M,
    system: &S,
    text: &str,
) -> Result<Vec<Element>, EditError>
where
    M: Markdown,
    S: System + ?Sized,
{
    session.flush()?;
    match markdown.write(system, session.file_mut(), text).await {
        Ok(blocks) => {
            let part = comments::comments_part(session)?;
            relate_from(session, &part, blocks)
        }
        Err(EditError::NoMarkdown) => Ok(text
            .lines()
            .map(|line| {
                let mut paragraph = new_w("w", "p");
                if !line.is_empty() {
                    let mut run = new_w("w", "r");
                    run.children.extend(text_nodes("w", line));
                    paragraph.children.push(Node::Element(run));
                }
                paragraph
            })
            .collect()),
        Err(error) => Err(error),
    }
}

/// The elements `content` gives, for the part `part`.
async fn elements<M, S>(
    session: &mut Session<Docx>,
    markdown: &M,
    system: &S,
    content: &Content,
    part: &PartName,
) -> Result<Vec<Element>, EditError>
where
    M: Markdown,
    S: System + ?Sized,
{
    match content {
        Content::Json(value) => json_elements(value),
        Content::Markdown(text) => {
            session.flush()?;
            let blocks = markdown.write(system, session.file_mut(), text).await?;
            relate_from(session, part, blocks)
        }
    }
}

/// Put `elements` beside or instead of the element `target` names, each marked, each dropping the
/// declarations the scope there already makes; the place of the first.
pub fn insert<F>(
    session: &mut Session<F>,
    target: &Address,
    elements: Vec<Element>,
    place: Place,
) -> Result<(), EditError>
where
    F: EditedFile,
{
    let document = session.tree(&target.part)?;
    let loc = resolve(document, target)?;
    let Some((index, parent)) = loc.split_last() else {
        return Err(EditError::Position(format!("{target} is the part's root")));
    };
    let root = &mut document.root;
    let mut position = match place {
        Place::After => index + 1,
        Place::Before | Place::Instead => *index,
    };
    let mut prepared = Vec::new();
    for mut element in elements {
        drop_bound_declarations(root, parent, &mut element);
        mark(&mut element);
        prepared.push(element);
    }
    let holder = at_mut(root, parent).ok_or_else(|| EditError::NotFound(target.clone()))?;
    if place == Place::Instead {
        holder.children.remove(*index);
    }
    for element in prepared {
        holder.children.insert(position, Node::Element(element));
        position += 1;
    }
    session.settle(&target.part)
}

/// The elements `value` gives in the JSON form: one element, or an array of them.
pub fn json_elements(value: &Value) -> Result<Vec<Element>, EditError> {
    let scope = json::Scope::new();
    value.as_array().map_or_else(
        || Ok(vec![json::element_from_json(value, &scope)?]),
        |items| {
            items
                .iter()
                .map(|item| json::element_from_json(item, &scope))
                .collect()
        },
    )
}

/// Move the element `target` names before the one `before` names.
pub fn move_before<F>(
    session: &mut Session<F>,
    target: &Address,
    before: &Address,
) -> Result<(), EditError>
where
    F: EditedFile,
{
    let target_loc = resolve(session.read(&target.part)?, target)?;
    let mut before_loc = resolve(session.read(&before.part)?, before)?;
    let same_part = target.part.folded() == before.part.folded();
    if same_part && before_loc.starts_with(&target_loc) {
        return Err(EditError::Position(format!("{before} is inside {target}")));
    }
    let Some((index, parent)) = target_loc.split_last() else {
        return Err(EditError::Position(format!("{target} is the part's root")));
    };
    let source = session.tree(&target.part)?;
    let source_holder =
        at_mut(&mut source.root, parent).ok_or_else(|| EditError::NotFound(target.clone()))?;
    let Node::Element(mut moved) = source_holder.children.remove(*index) else {
        return Err(EditError::NotFound(target.clone()));
    };
    if same_part
        && before_loc.len() > parent.len()
        && before_loc.starts_with(parent)
        && before_loc[parent.len()] > *index
    {
        before_loc[parent.len()] -= 1;
    }
    let Some((before_index, before_parent)) = before_loc.split_last() else {
        return Err(EditError::Position(format!("{before} is the part's root")));
    };
    let destination = session.tree(&before.part)?;
    drop_bound_declarations(&destination.root, before_parent, &mut moved);
    mark(&mut moved);
    let holder = at_mut(&mut destination.root, before_parent)
        .ok_or_else(|| EditError::NotFound(before.clone()))?;
    holder.children.insert(*before_index, Node::Element(moved));
    session.settle(&target.part)?;
    session.settle(&before.part)
}

/// Remove the element `target` names, with everything under it and nothing else.
pub fn remove<F>(session: &mut Session<F>, target: &Address) -> Result<(), EditError>
where
    F: EditedFile,
{
    let document = session.tree(&target.part)?;
    let loc = resolve(document, target)?;
    let Some((index, parent)) = loc.split_last() else {
        return Err(EditError::Position(format!("{target} is the part's root")));
    };
    at_mut(&mut document.root, parent)
        .ok_or_else(|| EditError::NotFound(target.clone()))?
        .children
        .remove(*index);
    session.settle(&target.part)
}

/// Relate from `part` what each relationship attribute of `blocks` names from the main part, when
/// `part` is not the main part: the converter relates everything from the main part.
fn relate_from(
    session: &mut Session<Docx>,
    part: &PartName,
    mut blocks: Vec<Element>,
) -> Result<Vec<Element>, EditError> {
    let main = session.file().main_document_part().clone();
    if part.folded() == main.folded() {
        return Ok(blocks);
    }
    let related = session.file().package().related(Some(&main))?;
    let mut mapped: BTreeMap<String, String> = BTreeMap::new();
    let namespace = Namespace::from_uri(R);
    for block in &mut blocks {
        let mut stack = vec![block];
        while let Some(element) = stack.pop() {
            for attribute in &mut element.attributes {
                if attribute.name.namespace != namespace {
                    continue;
                }
                if let Some(id) = mapped.get(&attribute.value) {
                    attribute.value.clone_from(id);
                    continue;
                }
                let Some(found) = related.iter().find(|found| found.id == attribute.value) else {
                    continue;
                };
                let id = match &found.target {
                    Target::Part(name) => session.file_mut().package_mut().relate(
                        Some(part),
                        name,
                        &found.type_uri,
                    )?,
                    Target::External(uri) => session.file_mut().package_mut().relate_external(
                        Some(part),
                        uri,
                        &found.type_uri,
                    )?,
                    _ => continue,
                };
                mapped.insert(attribute.value.clone(), id.clone());
                attribute.value = id;
            }
            for node in &mut element.children {
                if let Node::Element(child) = node {
                    stack.push(child);
                }
            }
        }
    }
    Ok(blocks)
}

/// Whether `run` holds any child element besides its properties.
fn holds_content(run: &Element) -> bool {
    run.child_elements().any(|child| !is_w(child, "rPr"))
}

/// The nearest paragraph that holds the element at `loc`.
fn paragraph_of(markup: TextMarkup, root: &Element, loc: &[usize]) -> Option<Loc> {
    (0..loc.len())
        .rev()
        .map(|length| &loc[..length])
        .find(|prefix| at(root, prefix).is_some_and(|element| markup.is_paragraph(element)))
        .map(<[usize]>::to_vec)
}

/// The stretch of one paragraph's text from `start` to `end`.
///
/// # Errors
///
/// [`EditError::NotFound`] for a run nothing has, and [`EditError::Position`] for positions that
/// name no stretch of one paragraph.
pub fn text_range<F>(
    session: &mut Session<F>,
    markup: TextMarkup,
    start: &Position,
    end: &Position,
) -> Result<TextRange, EditError>
where
    F: EditedFile,
{
    if start.run.part.folded() != end.run.part.folded() {
        return Err(EditError::Position(
            "the start and the end are in different parts".to_owned(),
        ));
    }
    let document = session.read(&start.run.part)?;
    let start_run = resolve(document, &start.run)?;
    let end_run = resolve(document, &end.run)?;
    let root = &document.root;
    let paragraph = paragraph_of(markup, root, &start_run)
        .ok_or_else(|| EditError::Position(format!("{} is in no paragraph", start.run)))?;
    if paragraph_of(markup, root, &end_run).as_ref() != Some(&paragraph) {
        return Err(EditError::Position(
            "the start and the end are in different paragraphs".to_owned(),
        ));
    }
    let shown = paragraph_text(markup, root, &paragraph);
    let outside = |position: &Position| {
        EditError::Position(format!("{} is outside its run's text", position.run))
    };
    let from = shown
        .index_of(&start_run, start.offset)
        .ok_or_else(|| outside(start))?;
    let to = shown
        .index_of(&end_run, end.offset)
        .ok_or_else(|| outside(end))?;
    if to < from {
        return Err(EditError::Position(
            "the end comes before the start".to_owned(),
        ));
    }
    Ok(TextRange {
        first: start_run,
        from,
        paragraph,
        shown,
        to,
    })
}

/// Replace the text from `start` to `end` with `text`.
fn replace_text(
    session: &mut Session<Docx>,
    start: &Position,
    end: &Position,
    text: &str,
) -> Result<(), EditError> {
    let range = text_range(session, TextMarkup::Word, start, end)?;
    let (from, to) = (range.from, range.to);
    let root = &mut session.tree(&start.run.part)?.root;
    let mut emptied = Vec::new();
    for run in &range.shown.runs {
        let first = run.loc == range.first;
        if !first && !run.overlaps(from, to) {
            continue;
        }
        let element =
            at_mut(root, &run.loc).ok_or_else(|| EditError::NotFound(start.run.clone()))?;
        let low = from.max(run.start) - run.start;
        let high = to.min(run.start + run.len).max(run.start) - run.start;
        let inserted = first.then_some(text);
        splice(element, low, high.max(low), inserted);
        if first {
            mark(element);
        } else if !holds_content(element) {
            emptied.push(run.loc.clone());
        } else {
            // A run that keeps content other than its properties stays.
        }
    }
    for loc in emptied.iter().rev() {
        if let Some((index, parent)) = loc.split_last()
            && let Some(holder) = at_mut(root, parent)
        {
            holder.children.remove(*index);
        }
    }
    Ok(())
}

/// Remove the characters `from..to` of a run's shown text, and insert `text` at `from`.
pub fn splice(run: &mut Element, from: usize, to: usize, text: Option<&str>) {
    let prefix = run.name.prefix.to_string();
    let mut offset = 0;
    let mut pending = text;
    let mut kept = Vec::new();
    for node in mem::take(&mut run.children) {
        let Node::Element(child) = node else {
            kept.push(node);
            continue;
        };
        let length = match &*child.name.local {
            _ if child.name.namespace != Namespace::from_uri(W) => 0,
            "t" => super::text::child_text(&child).chars().count(),
            "tab" | "ptab" | "br" | "cr" | "noBreakHyphen" => 1,
            _ => 0,
        };
        if length == 0 && !is_w(&child, "t") {
            kept.push(Node::Element(child));
            continue;
        }
        if is_w(&child, "t") {
            let chars: Vec<char> = super::text::child_text(&child).chars().collect();
            let cut_low = from.saturating_sub(offset).min(length);
            let cut_high = to.saturating_sub(offset).min(length);
            let before: String = chars[..cut_low].iter().collect();
            let after: String = chars[cut_high..].iter().collect();
            if !before.is_empty() {
                kept.push(Node::Element(text_element(&prefix, &before)));
            }
            if (offset..=offset + length).contains(&from)
                && let Some(inserted) = pending.take()
            {
                kept.extend(text_nodes(&prefix, inserted));
            }
            if !after.is_empty() {
                kept.push(Node::Element(text_element(&prefix, &after)));
            }
        } else {
            if offset == from
                && let Some(inserted) = pending.take()
            {
                kept.extend(text_nodes(&prefix, inserted));
            }
            if !(from <= offset && offset < to) {
                kept.push(Node::Element(child));
            }
        }
        offset += length;
    }
    if let Some(inserted) = pending {
        kept.extend(text_nodes(&prefix, inserted));
    }
    run.children = kept;
}

/// A `w:t` holding `text`, its spaces kept.
fn text_element(prefix: &str, text: &str) -> Element {
    let mut element = new_w(prefix, "t");
    set_attribute(&mut element, "xml", XML, "space", "preserve");
    element.children.push(Node::Text(text.to_owned()));
    element
}

/// The run content of `text`: `w:t` for its text, `w:tab` for a tab, `w:br` for a line break.
pub fn text_nodes(prefix: &str, text: &str) -> Vec<Node> {
    let mut nodes = Vec::new();
    let mut current = String::new();
    for character in text.chars() {
        let special = match character {
            '\t' => Some("tab"),
            '\n' => Some("br"),
            _ => None,
        };
        if let Some(local) = special {
            if !current.is_empty() {
                nodes.push(Node::Element(text_element(
                    prefix,
                    &mem::take(&mut current),
                )));
            }
            nodes.push(Node::Element(new_w(prefix, local)));
        } else if character != '\r' {
            current.push(character);
        } else {
            // A carriage return before a line feed adds nothing.
        }
    }
    if !current.is_empty() {
        nodes.push(Node::Element(text_element(prefix, &current)));
    }
    nodes
}
