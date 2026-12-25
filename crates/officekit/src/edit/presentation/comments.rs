//! The comments of a presentation, modern and legacy: listed slide by slide, added, answered,
//! resolved and deleted with the parts they leave empty.

mod legacy;
mod modern;
#[cfg(test)]
mod tests;

use alloc::collections::BTreeMap;
use core::slice;
use std::time::SystemTime;

use officekit_xml::conformance::ConformanceClass;
use officekit_xml::element::{Attribute, Element, Node};
use officekit_xml::name::{Namespace, QName};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::RelationshipType;
use serde_json::{Value, json};

use super::slides::{all, drop_comments_extension, entry, related, remove_places};
use super::{PresentationOperation, SlideCommentKind, missing, number_of, pair_of, text_of};
use crate::edit::EditError;
use crate::edit::address::Address;
use crate::edit::session::{Session, drop_bound_declarations};
use crate::edit::tree::{A, Loc, R, at, at_mut, declare, is_named, qname};
use crate::pptx::Pptx;

/// The names of the authors of one kind of comment, by id.
type Authors = BTreeMap<String, String>;

/// Where a presentation comment is.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SlideAnchor {
    /// A point of the slide, `p:pos` of a legacy comment.
    Point(i64, i64),
    /// A shape of the slide.
    Shape(Address),
    /// The slide itself.
    Slide,
}

/// One comment of a presentation, with its replies.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SlideComment {
    /// What the comment is on; the slide when its mark names a shape the slide no longer has.
    pub anchor: SlideAnchor,
    /// The author's name, empty when the authors part has no such author.
    pub author: String,
    /// The time as written.
    pub date: Option<String>,
    /// The comment's name: a GUID, or `legacy:{author id}:{index}`.
    pub id: String,
    /// Whether the comment is a modern or a legacy one.
    pub kind: SlideCommentKind,
    /// The replies, in order; a reply's own `replies` is empty and its anchor is its comment's.
    pub replies: Vec<Self>,
    /// Whether the comment is marked resolved; never for a legacy one.
    pub resolved: bool,
    /// The slide's number.
    pub slide: u32,
    /// The text, its paragraphs joined with line breaks.
    pub text: String,
}

/// The comment an operation adds.
#[derive(Clone, Copy, Debug)]
pub struct NewComment<'operation> {
    pub at: Option<(i64, i64)>,
    pub author: &'operation str,
    pub kind: SlideCommentKind,
    pub shape: Option<&'operation Address>,
    pub slide: u32,
    pub text: &'operation str,
}

/// A comment or a reply found by its name.
#[derive(Debug)]
struct Found {
    is_reply: bool,
    kind: SlideCommentKind,
    /// Its place in the comments part.
    loc: Loc,
    /// The comments part.
    part: PartName,
    /// The slide part that relates the comments part.
    slide: PartName,
}

impl SlideComment {
    /// The comment as JSON. `shape` and `at` say what it is on, as the operation `add_comment`
    /// takes them: the address of a shape, or the `x` and `y` of a point; both `null` for the
    /// slide.
    #[must_use = "this only returns the value"]
    pub fn to_json(&self) -> Value {
        let (shape, at) = match &self.anchor {
            SlideAnchor::Point(x, y) => (Value::Null, json!([x, y])),
            SlideAnchor::Shape(address) => (address.to_json(), Value::Null),
            SlideAnchor::Slide => (Value::Null, Value::Null),
        };
        json!({
            "id": self.id,
            "kind": match self.kind {
                SlideCommentKind::Legacy => "legacy",
                SlideCommentKind::Modern => "modern",
            },
            "slide": self.slide,
            "shape": shape,
            "at": at,
            "author": self.author,
            "date": self.date,
            "resolved": self.resolved,
            "text": self.text,
            "replies": self.replies.iter().map(Self::to_json).collect::<Vec<_>>(),
        })
    }
}

/// Add `comment`.
///
/// # Errors
///
/// [`EditError::Slide`] for a number no slide has, [`EditError::SlidePart`] for a slide that has no
/// part, [`EditError::Batch`] for a shape given to a legacy comment, a point given to a modern one
/// and an address that is no shape of the slide, and [`EditError::NotFound`] for one nothing has.
pub fn add(
    session: &mut Session<Pptx>,
    now: SystemTime,
    comment: &NewComment<'_>,
) -> Result<(), EditError> {
    session.flush()?;
    let listed = all(session.file())?;
    let slide = entry(&listed, comment.slide)?;
    let part = slide.held()?;
    match (comment.kind, comment.shape, comment.at) {
        (SlideCommentKind::Legacy, None, point) => {
            legacy::add(session, now, part, comment, point.unwrap_or_default())
        }
        (SlideCommentKind::Modern, shape, None) => {
            modern::add(session, now, (slide, part), comment, shape)
        }
        (SlideCommentKind::Legacy, Some(_), _) => Err(EditError::Batch(
            "a legacy comment is on a point of the slide and has no `shape`".to_owned(),
        )),
        (SlideCommentKind::Modern, _, Some(_)) => Err(EditError::Batch(
            "a modern comment is on the slide or on a shape and has no `at`".to_owned(),
        )),
    }
}

/// Put `child`, which declares the namespaces it uses, last in the element at `loc` of `part`.
fn append(
    session: &mut Session<Pptx>,
    part: &PartName,
    loc: &[usize],
    mut child: Element,
) -> Result<(), EditError> {
    let root = &mut session.tree(part)?.root;
    drop_bound_declarations(root, loc, &mut child);
    at_mut(root, loc)
        .ok_or_else(|| EditError::Part(part.clone()))?
        .children
        .push(Node::Element(child));
    Ok(())
}

/// The names of the authors the presentation's part of the type `kind` lists as `local` elements of
/// the namespace `uri`.
fn authors(
    pptx: &Pptx,
    kind: &RelationshipType,
    (uri, local): (&str, &str),
) -> Result<Authors, EditError> {
    let package = pptx.package();
    let Some(part) = related(package, pptx.presentation_part(), kind) else {
        return Ok(Authors::new());
    };
    Ok(package
        .tree_at(&part)?
        .root
        .child_elements()
        .filter(|author| is_named(author, uri, local))
        .filter_map(|author| {
            let name = plain(author, "name").unwrap_or_default();
            Some((plain(author, "id")?.to_ascii_uppercase(), name.to_owned()))
        })
        .collect())
}

/// The name of the author `id` names among `known`, whatever the case of the id.
fn author_name(known: &Authors, id: Option<&str>) -> String {
    id.and_then(|held| known.get(&held.to_ascii_uppercase()))
        .cloned()
        .unwrap_or_default()
}

/// Every slide part that relates a part of the type `kind`, with that part.
fn commented(pptx: &Pptx, kind: &RelationshipType) -> Result<Vec<(PartName, PartName)>, EditError> {
    Ok(all(pptx)?
        .into_iter()
        .filter_map(|slide| {
            let source = slide.part?;
            let part = related(pptx.package(), &source, kind)?;
            Some((source, part))
        })
        .collect())
}

/// Delete the comment `name` with its replies, or the reply `name` alone, and the comments part
/// when no comment is left in it.
///
/// # Errors
///
/// [`EditError::CommentName`] for a name nothing has.
pub fn delete(session: &mut Session<Pptx>, name: &str) -> Result<(), EditError> {
    let found = find(session, name)?;
    let root = &mut session.tree(&found.part)?.root;
    remove_places(root, slice::from_ref(&found.loc));
    if found.is_reply {
        if let Some((_, list)) = found.loc.split_last()
            && at(root, list).is_some_and(|held| held.child_elements().next().is_none())
        {
            remove_places(root, &[list.to_vec()]);
        }
        return Ok(());
    }
    if root
        .child_elements()
        .any(|child| &*child.name.local == "cm")
    {
        return Ok(());
    }
    session.remove_part(&found.part)?;
    if found.kind == SlideCommentKind::Modern {
        drop_comments_extension(&mut session.tree(&found.slide)?.root);
    }
    Ok(())
}

/// An element `local` of the namespace `uri`, written with `prefix`.
fn element(
    (prefix, uri, local): (&str, &str, &str),
    attributes: &[(&str, &str)],
    children: Vec<Element>,
) -> Element {
    let mut written = Element::new(qname(prefix, local, uri));
    written.attributes = attributes
        .iter()
        .map(|&(name, value)| Attribute::new(QName::unprefixed(name, ""), value.to_owned()))
        .collect();
    written.children = children.into_iter().map(Node::Element).collect();
    written
}

/// The comment or reply called `name`.
fn find(session: &mut Session<Pptx>, name: &str) -> Result<Found, EditError> {
    session.flush()?;
    let found = match legacy::parse_name(name) {
        Some(key) => legacy::find(session, key)?,
        None => modern::find(session, name)?,
    };
    found.ok_or_else(|| EditError::CommentName(name.to_owned()))
}

/// The modern comment called `name`; refused for a legacy comment or a reply, which has no `lacks`.
fn find_thread(session: &mut Session<Pptx>, name: &str, lacks: &str) -> Result<Found, EditError> {
    let found = find(session, name)?;
    let refused = |what: &str| Err(EditError::Batch(format!("{what} has no {lacks}: `{name}`")));
    match found.kind {
        SlideCommentKind::Legacy => refused("a legacy comment"),
        SlideCommentKind::Modern if found.is_reply => refused("a reply"),
        SlideCommentKind::Modern => Ok(found),
    }
}

/// The operation on comments an object gives; `None` when its `op` names none.
///
/// # Errors
///
/// [`EditError::Batch`] for one without its fields, and [`EditError::Address`] for an address that
/// does not parse.
pub fn from_json(value: &Value) -> Result<Option<PresentationOperation>, EditError> {
    let text = |key: &str| text_of(value, key).map(str::to_owned);
    Ok(Some(match text_of(value, "op")? {
        "add_comment" => PresentationOperation::AddComment {
            at: pair_of(value, "at")?,
            author: text("author")?,
            kind: match text_of(value, "kind")? {
                "legacy" => SlideCommentKind::Legacy,
                "modern" => SlideCommentKind::Modern,
                other => {
                    return Err(EditError::Batch(format!(
                        "`kind` is `modern` or `legacy`, not `{other}`"
                    )));
                }
            },
            shape: value
                .get("shape")
                .map(|_| Address::parse(text_of(value, "shape")?))
                .transpose()?,
            slide: number_of(value, "slide")?,
            text: text("text")?,
        },
        "delete_comment" => PresentationOperation::DeleteComment {
            comment: text("comment")?,
        },
        "reply_comment" => PresentationOperation::ReplyComment {
            author: text("author")?,
            comment: text("comment")?,
            text: text("text")?,
        },
        "resolve_comment" => PresentationOperation::ResolveComment {
            comment: text("comment")?,
            resolved: value
                .get("resolved")
                .and_then(Value::as_bool)
                .ok_or_else(|| missing(value, "resolved"))?,
        },
        _ => return Ok(None),
    }))
}

/// The first letter of each word of `name`.
fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|word| word.chars().next())
        .collect()
}

/// Every comment of `pptx`, slide by slide: a slide's modern comments, then its legacy ones.
pub fn list(pptx: &Pptx) -> Result<Vec<SlideComment>, EditError> {
    let modern_authors = modern::authors(pptx)?;
    let legacy_authors = legacy::authors(pptx)?;
    let mut found = Vec::new();
    for slide in all(pptx)? {
        if let Some(part) = &slide.part {
            found.extend(modern::list(pptx, part, slide.number, &modern_authors)?);
            found.extend(legacy::list(pptx, part, slide.number, &legacy_authors)?);
        }
    }
    Ok(found)
}

/// The root `local` of a new part of `class`, of the namespace `uri` written with `prefix`.
fn list_root((prefix, uri, local): (&str, &str, &str), class: ConformanceClass) -> Element {
    let mut root = element((prefix, uri, local), &[], Vec::new());
    for (bound, held) in [("a", A), ("r", R), (prefix, uri)] {
        declare(&mut root, bound, held, class);
    }
    root
}

/// The unprefixed attribute `local` of `element`.
fn plain<'element>(element: &'element Element, local: &str) -> Option<&'element str> {
    element.attribute(&Namespace::None, local)
}

/// Answer the modern comment `name` with `text`.
///
/// # Errors
///
/// [`EditError::CommentName`] for a name nothing has, and [`EditError::Batch`] for a legacy comment
/// or a reply.
pub fn reply(
    session: &mut Session<Pptx>,
    now: SystemTime,
    name: &str,
    author: &str,
    text: &str,
) -> Result<(), EditError> {
    let found = find_thread(session, name, "replies")?;
    modern::reply(session, now, &found, (name, author, text))
}

/// Mark the modern comment `name` resolved, or open again.
///
/// # Errors
///
/// The errors of [`reply`].
pub fn resolve(session: &mut Session<Pptx>, name: &str, resolved: bool) -> Result<(), EditError> {
    let found = find_thread(session, name, "resolved state")?;
    modern::resolve(session, &found, resolved)
}
