//! The presentation editor: find, read and change the slides of one presentation, with every
//! change accepted only when it adds no finding of the validator.

mod comments;
mod markdown;
mod notes;
mod outline;
mod picture;
mod read;
mod search;
mod sections;
mod slides;
#[cfg(test)]
mod tests;
mod text;

pub use comments::{SlideAnchor, SlideComment};
pub use outline::SlideEntry;
pub use search::SlideMatch;
pub use sections::SectionEntry;
pub use slides::SlideRef;

use core::future;
use std::time::SystemTime;

use officekit_xml::element::Element;
use officekit_xml::packaging::part_name::PartName;
use os_shim::System;
use serde_json::Value;

use self::comments::NewComment;
use self::picture::Frame;
use super::address::{Address, Position};
use super::gate::Gate;
use super::operation::ElementOperation;
use super::session::Session;
use super::text::Query;
use super::{Applied, EditError, Form, NoMarkdown, Page, Read, Refused};
use crate::pptx::Pptx;
use crate::validation::error::ValidationError;
use crate::validation::validator::Validator;

/// A presentation open for editing.
///
/// ```rust
/// use officekit::edit::{EditError, Form, Page, PresentationEditor, SlideRef};
/// use officekit::parts::kinds::PresentationKind;
/// use officekit::pptx::Pptx;
/// use officekit::validation::validator::Validator;
/// use officekit_xml::name::OfficeVersion;
///
/// # fn main() -> Result<(), Box<dyn core::error::Error>> {
/// let pptx = Pptx::new(PresentationKind::Presentation)?;
/// let validator = Validator::new(OfficeVersion::Microsoft365);
/// let editor = PresentationEditor::open(pptx, validator, false);
/// assert_eq!(editor.outline()?, []);
/// assert!(matches!(
///     editor.read(SlideRef::Number(1), Form::Json, Page::new(0, 10)),
///     Err(EditError::Slide { count: 0, number: 1 })
/// ));
/// # Ok(())
/// # }
/// ```
#[derive(Debug)]
pub struct PresentationEditor<M = NoMarkdown> {
    gate: Gate<Pptx>,
    markdown: M,
}

/// Turns shape text into markdown and markdown into shape text, for the presentation editor.
pub trait PresentationMarkdown: Sync {
    /// The picture `source` names (a file, a data URI, a web address or a `mermaid` source), added
    /// to `pptx` as an image part related from the slide part `part`: its relationship's id, the
    /// id of its SVG's relationship when it has one, and its size in pixels.
    ///
    /// # Errors
    ///
    /// [`EditError::Markdown`] when the picture cannot be had or its size cannot be read.
    fn picture<S>(
        &self,
        system: &S,
        pptx: &mut Pptx,
        part: &PartName,
        source: &str,
    ) -> impl Future<Output = Result<AddedPicture, EditError>> + Send
    where
        S: System + ?Sized;

    /// Each of `shapes`, which the slide or notes slide part `part` of `pptx` holds, as markdown;
    /// empty for a shape with no text, table or picture. Each shape declares the namespaces it
    /// uses, and a paragraph that shows a bullet or a number holds it in its own `a:pPr`.
    ///
    /// # Errors
    ///
    /// [`EditError::Markdown`] when a shape cannot be converted.
    fn read(
        &self,
        pptx: &Pptx,
        part: &PartName,
        shapes: &[Element],
    ) -> Result<Vec<String>, EditError>;

    /// The paragraphs (`a:p`) `markdown` gives, each link it holds related from the part `part`.
    /// Markdown that holds a picture or a diagram is refused: a shape's text holds none.
    ///
    /// Each paragraph declares the namespaces it uses, and says only what the markdown says: `lvl`
    /// and the bullet, `a:buChar` or `a:buAutoNum`, of a list item; `lvl` alone for a later
    /// paragraph of one; `b`, `i` and `a:hlinkClick` of a run. The editor adds the shape's
    /// formatting.
    ///
    /// # Errors
    ///
    /// [`EditError::Markdown`] when the markdown holds what a shape's text has no form for.
    fn write<S>(
        &self,
        system: &S,
        pptx: &mut Pptx,
        part: &PartName,
        markdown: &str,
    ) -> impl Future<Output = Result<Vec<Element>, EditError>> + Send
    where
        S: System + ?Sized;
}

/// A picture [`PresentationMarkdown::picture`] added to a presentation.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct AddedPicture {
    /// The height in pixels.
    pub height: u32,
    /// The id of the slide's relationship to the image `a:blip` names.
    pub relationship: String,
    /// The id of the slide's relationship to the SVG, for an SVG.
    pub svg: Option<String>,
    /// The width in pixels.
    pub width: u32,
}

/// The kind of a presentation comment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SlideCommentKind {
    /// A `p:cm`, as `PowerPoint` wrote before modern comments.
    Legacy,
    /// A `p188:cm`, as `PowerPoint` 365 writes.
    Modern,
}

/// One change of a presentation batch.
///
/// A modern comment is named by its GUID, a legacy one by `legacy:`, its author's id and its index:
/// `legacy:0:3`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum PresentationOperation {
    /// Add a comment to a slide, or to a shape of it.
    AddComment {
        /// The `x` and `y` of a legacy comment, as `p:pos` holds them; 0, 0 when `None`. Refused
        /// for a modern one.
        at: Option<(i64, i64)>,
        /// The author's name.
        author: String,
        /// The kind of comment to write.
        kind: SlideCommentKind,
        /// The `p:sp`, `p:pic`, `p:graphicFrame`, `p:grpSp` or `p:cxnSp` a modern comment is on;
        /// the slide when `None`. Refused for a legacy one.
        shape: Option<Address>,
        /// The slide's number.
        slide: u32,
        /// The text, plain; a line of it is a paragraph of a modern comment.
        text: String,
    },
    /// Put a picture on a slide, over its other shapes.
    AddPicture {
        /// The `x` and `y` of its top left corner in English Metric Units; centred when `None`.
        at: Option<(i64, i64)>,
        /// The picture, as [`PresentationMarkdown::picture`] reads it.
        picture: String,
        /// Its width and height in English Metric Units, both above 0; when `None`, its size in
        /// pixels at 96 dots an inch, scaled down to fit the slide.
        size: Option<(i64, i64)>,
        /// The slide's number.
        slide: u32,
    },
    /// Start a section at a slide: it takes the slides from there to the end of the section they
    /// were in. In a presentation with no sections, the slides ahead go to a `Default Section`.
    AddSection {
        /// The number of the slide the section starts at.
        before: u32,
        /// The section's name.
        name: String,
    },
    /// Add a slide with an empty copy of each placeholder of a layout, except the date, the footer
    /// and the slide number.
    AddSlide {
        /// The number of the slide it follows, 0 to be the first.
        after: u32,
        /// The layout's name, or its `type` (`blank`) when it has no name, whatever the case.
        layout: String,
    },
    /// Delete a comment with its replies, or one reply.
    DeleteComment {
        /// The name of the comment or reply.
        comment: String,
    },
    /// Remove a section and keep its slides, which join the section before it, or the next one for
    /// the first section.
    DeleteSection {
        /// The section's number.
        section: u32,
    },
    /// Delete a slide, its notes, its comments, every other part only it relates, and what names
    /// it: its entries in the custom shows, the outline view and the sections, and the links that
    /// jump to it.
    DeleteSlide {
        /// The slide's number.
        slide: u32,
    },
    /// Add a copy of a slide and of its notes, without its comments.
    DuplicateSlide {
        /// The number of the slide the copy follows, 0 to be the first.
        after: u32,
        /// The number of the slide copied.
        slide: u32,
    },
    /// `delete`, `insert_after`, `insert_before`, `move` or `replace`, by address.
    Element(ElementOperation),
    /// Move a section with its slides.
    MoveSection {
        /// The number of the section it follows, 0 to be the first, as it is before the move.
        after: u32,
        /// The section's number before the move.
        section: u32,
    },
    /// Move a slide.
    MoveSlide {
        /// The slide's number.
        slide: u32,
        /// Its number once moved.
        to: u32,
    },
    /// Rename a section.
    RenameSection {
        /// The new name.
        name: String,
        /// The section's number.
        section: u32,
    },
    /// Replace the text from `start` to `end`, within one paragraph, with `text`; the new text
    /// takes the formatting of the run `start` is in.
    ReplaceText {
        /// The position after the replaced text.
        end: Position,
        /// The position of the replaced text's first character.
        start: Position,
        /// The new text; a line break becomes `a:br`.
        text: String,
    },
    /// Add a reply to a modern comment.
    ReplyComment {
        /// The author's name.
        author: String,
        /// The comment's name.
        comment: String,
        /// The text, plain; each line is a paragraph.
        text: String,
    },
    /// Mark a modern comment resolved or open.
    ResolveComment {
        /// The comment's name.
        comment: String,
        /// Whether it is resolved.
        resolved: bool,
    },
    /// Replace the speaker notes of a slide, adding its notes slide, and the presentation's notes
    /// master, when there is none.
    SetNotes {
        /// The notes, as markdown.
        markdown: String,
        /// The slide's number.
        slide: u32,
    },
    /// Replace the paragraphs of a shape, in the formatting of its first paragraph and first run.
    SetText {
        /// The text, as markdown.
        markdown: String,
        /// The `p:sp`.
        shape: Address,
    },
}

impl AddedPicture {
    /// The picture of the relationship `relationship`, `svg` that of its SVG, `width` by `height`
    /// pixels.
    #[must_use = "this only builds the value"]
    pub const fn new(
        relationship: String,
        svg: Option<String>,
        (width, height): (u32, u32),
    ) -> Self {
        Self {
            height,
            relationship,
            svg,
            width,
        }
    }
}

impl PresentationMarkdown for NoMarkdown {
    fn picture<S>(
        &self,
        _: &S,
        _: &mut Pptx,
        _: &PartName,
        _: &str,
    ) -> impl Future<Output = Result<AddedPicture, EditError>> + Send
    where
        S: System + ?Sized,
    {
        future::ready(Err(EditError::NoMarkdown))
    }

    fn read(&self, _: &Pptx, _: &PartName, _: &[Element]) -> Result<Vec<String>, EditError> {
        Err(EditError::NoMarkdown)
    }

    fn write<S>(
        &self,
        _: &S,
        _: &mut Pptx,
        _: &PartName,
        _: &str,
    ) -> impl Future<Output = Result<Vec<Element>, EditError>> + Send
    where
        S: System + ?Sized,
    {
        future::ready(Err(EditError::NoMarkdown))
    }
}

impl PresentationOperation {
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

    /// The operation an object gives, by the names and fields of
    /// [`Operation::from_json`](super::Operation::from_json): `delete`, `insert_before`,
    /// `insert_after`, `replace` and `move`, whose content is `"json": <element or array>`,
    /// `replace_text`, `set_text` with `shape` and `markdown`, `set_notes` with `slide` and
    /// `markdown`, `add_slide` with `layout` and `after`, `duplicate_slide` with `slide` and
    /// `after`, `delete_slide` with `slide`, `move_slide` with `slide` and `to`, `add_picture`
    /// with `slide`, `picture` and, when given, `at` as `[x, y]` and `size` as `[cx, cy]`,
    /// `add_comment` with `slide`, `text`, `author`, `kind` (`modern` or `legacy`) and, when given,
    /// `shape` for a modern one or `at` as `[x, y]` for a legacy one, `reply_comment` with
    /// `comment`, `text` and `author`, `resolve_comment` with `comment` and `resolved`,
    /// `delete_comment` with `comment`, `add_section` with `name` and `before`, `rename_section`
    /// with `section` and `name`, `move_section` with `section` and `after`, and `delete_section`
    /// with `section`.
    ///
    /// ```rust
    /// use officekit::edit::PresentationOperation;
    /// use serde_json::json;
    ///
    /// # fn main() -> Result<(), Box<dyn core::error::Error>> {
    /// let operation = PresentationOperation::from_json(&json!({
    ///     "op": "move_slide",
    ///     "slide": 3,
    ///     "to": 1,
    /// }))?;
    /// assert_eq!(operation, PresentationOperation::MoveSlide { slide: 3, to: 1 });
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// [`EditError::Batch`] for an object of another shape, and [`EditError::Address`] for an
    /// address that does not parse.
    pub fn from_json(value: &Value) -> Result<Self, EditError> {
        if let Some(operation) = ElementOperation::from_json(value)? {
            return Ok(Self::Element(operation));
        }
        if let Some(operation) = comments::from_json(value)? {
            return Ok(operation);
        }
        let text = |key: &str| text_of(value, key);
        let position =
            |key: &str| Position::from_json(value.get(key).ok_or_else(|| missing(value, key))?);
        let number = |key: &str| number_of(value, key);
        match text("op")? {
            "add_picture" => Ok(Self::AddPicture {
                at: pair_of(value, "at")?,
                picture: text("picture")?.to_owned(),
                size: pair_of(value, "size")?,
                slide: number("slide")?,
            }),
            "add_section" => Ok(Self::AddSection {
                before: number("before")?,
                name: text("name")?.to_owned(),
            }),
            "add_slide" => Ok(Self::AddSlide {
                after: number("after")?,
                layout: text("layout")?.to_owned(),
            }),
            "delete_section" => Ok(Self::DeleteSection {
                section: number("section")?,
            }),
            "delete_slide" => Ok(Self::DeleteSlide {
                slide: number("slide")?,
            }),
            "duplicate_slide" => Ok(Self::DuplicateSlide {
                after: number("after")?,
                slide: number("slide")?,
            }),
            "move_section" => Ok(Self::MoveSection {
                after: number("after")?,
                section: number("section")?,
            }),
            "move_slide" => Ok(Self::MoveSlide {
                slide: number("slide")?,
                to: number("to")?,
            }),
            "rename_section" => Ok(Self::RenameSection {
                name: text("name")?.to_owned(),
                section: number("section")?,
            }),
            "replace_text" => Ok(Self::ReplaceText {
                end: position("end")?,
                start: position("start")?,
                text: text("text")?.to_owned(),
            }),
            "set_notes" => Ok(Self::SetNotes {
                markdown: text("markdown")?.to_owned(),
                slide: number("slide")?,
            }),
            "set_text" => Ok(Self::SetText {
                markdown: text("markdown")?.to_owned(),
                shape: Address::parse(text("shape")?)?,
            }),
            other => Err(EditError::Batch(format!(
                "no operation of a presentation is called `{other}`"
            ))),
        }
    }
}

impl PresentationEditor<NoMarkdown> {
    /// The editor over `pptx`, holding the findings `validator` reports on it as it is.
    #[must_use = "this only builds the value"]
    pub fn open(pptx: Pptx, validator: Validator, fail_on_warnings: bool) -> Self {
        Self {
            gate: Gate::open(pptx, validator, fail_on_warnings),
            markdown: NoMarkdown,
        }
    }
}

impl<M> PresentationEditor<M>
where
    M: PresentationMarkdown,
{
    /// Apply `batch` to a copy of the presentation, validate the copy once, and keep it when it
    /// adds no finding, unless `dry_run`. Operations apply in order, each addressing the
    /// presentation as the ones before it left it.
    ///
    /// # Errors
    ///
    /// The [`Refused`] batch: the operation that could not be applied, or the findings the batch
    /// adds. The presentation and its findings are as they were.
    pub async fn apply<S>(
        &mut self,
        system: &S,
        batch: &[PresentationOperation],
        dry_run: bool,
    ) -> Result<Applied, Box<Refused>>
    where
        S: System + ?Sized,
    {
        let mut session = self.gate.begin()?;
        let now = system.now();
        for (index, operation) in batch.iter().enumerate() {
            apply(&mut session, &self.markdown, system, now, operation)
                .await
                .map_err(|error| Refused::at(index, error))?;
        }
        self.gate.finish(session, dry_run)
    }

    /// Every comment, slide by slide: a slide's modern comments, then its legacy ones.
    ///
    /// # Errors
    ///
    /// The errors of reading the presentation, slide, comments and authors parts.
    pub fn comments(&self) -> Result<Vec<SlideComment>, EditError> {
        comments::list(&self.gate.file)
    }

    /// The findings the file had when it was opened, or after the last committed batch.
    #[must_use = "this only returns the value"]
    pub fn findings(&self) -> &[ValidationError] {
        &self.gate.findings
    }

    /// The presentation the editor holds, given back.
    #[must_use = "this only returns the value"]
    pub fn into_pptx(self) -> Pptx {
        self.gate.file
    }

    /// One entry per slide, in the order of `p:sldIdLst`.
    ///
    /// # Errors
    ///
    /// The errors of reading the presentation, slide, notes, layout and master parts.
    pub fn outline(&self) -> Result<Vec<SlideEntry>, EditError> {
        outline::outline(&self.gate.file)
    }

    /// The presentation the editor holds.
    #[must_use = "this only returns the value"]
    pub const fn pptx(&self) -> &Pptx {
        &self.gate.file
    }

    /// The shapes of `slide`, each with its address, in `form`; the total is the number of slides.
    /// [`Form::Json`] gives the top-level shapes in the order of the tree. [`Form::Markdown`] gives
    /// the text shapes, tables and pictures, those of groups too, top to bottom, then left to
    /// right, the title as a heading, then the speaker notes under a `Notes` heading. `page` counts
    /// slides and applies to [`SlideRef::All`], which passes over a slide that has no part.
    ///
    /// # Errors
    ///
    /// The errors of the markdown converter for [`Form::Markdown`], [`EditError::Slide`] for a
    /// number no slide has, [`EditError::SlidePart`] for a slide that has no part, and the errors
    /// of reading the parts.
    pub fn read(&self, slide: SlideRef, form: Form, page: Page) -> Result<Read, EditError> {
        match form {
            Form::Json => read::slides(&self.gate.file, slide, page),
            Form::Markdown => read::markdown(&self.gate.file, &self.markdown, slide, page),
        }
    }

    /// The child elements of the element `address` names, in any part, in `page`, in the JSON
    /// form.
    ///
    /// # Errors
    ///
    /// [`EditError::NotFound`] for an address nothing has, and the errors of reading the part.
    pub fn read_element(&self, address: &Address, page: Page) -> Result<Read, EditError> {
        read::element(&self.gate.file, address, page)
    }

    /// Every match of `query` in the text of the slides, in order: each slide's shapes, groups
    /// and table cells included, then its speaker notes.
    ///
    /// # Errors
    ///
    /// [`EditError::Query`] for a regular expression that does not compile, and the errors of
    /// reading the parts.
    pub fn search(&self, query: &Query) -> Result<Vec<SlideMatch>, EditError> {
        search::search(&self.gate.file, query)
    }

    /// The sections, in order; empty when the presentation has no section list.
    ///
    /// # Errors
    ///
    /// The errors of reading the presentation part.
    pub fn sections(&self) -> Result<Vec<SectionEntry>, EditError> {
        sections::list(&self.gate.file)
    }

    /// The same editor, with `markdown` converting markdown reads and markdown content.
    #[must_use = "this only builds the value"]
    pub fn with_markdown<N>(self, markdown: N) -> PresentationEditor<N>
    where
        N: PresentationMarkdown,
    {
        PresentationEditor {
            gate: self.gate,
            markdown,
        }
    }
}

/// Apply `operation` to the session's trees; `now` is the time the batch writes.
async fn apply<M, S>(
    session: &mut Session<Pptx>,
    markdown: &M,
    system: &S,
    now: SystemTime,
    operation: &PresentationOperation,
) -> Result<(), EditError>
where
    M: PresentationMarkdown,
    S: System + ?Sized,
{
    match operation {
        PresentationOperation::AddComment {
            at,
            author,
            kind,
            shape,
            slide,
            text,
        } => {
            let comment = NewComment {
                at: *at,
                author,
                kind: *kind,
                shape: shape.as_ref(),
                slide: *slide,
                text,
            };
            comments::add(session, now, &comment)
        }
        PresentationOperation::AddPicture {
            at,
            picture,
            size,
            slide,
        } => {
            let frame = Frame {
                at: *at,
                size: *size,
            };
            picture::add_picture(session, markdown, system, *slide, picture, frame).await
        }
        PresentationOperation::AddSection { before, name } => {
            sections::add(session, now, name, *before)
        }
        PresentationOperation::AddSlide { after, layout } => {
            slides::add_slide(session, layout, *after)
        }
        PresentationOperation::DeleteComment { comment } => comments::delete(session, comment),
        PresentationOperation::DeleteSection { section } => sections::delete(session, *section),
        PresentationOperation::DeleteSlide { slide } => slides::delete_slide(session, *slide),
        PresentationOperation::DuplicateSlide { after, slide } => {
            slides::duplicate_slide(session, *slide, *after)
        }
        PresentationOperation::Element(element) => element.apply(session),
        PresentationOperation::MoveSection { after, section } => {
            sections::move_section(session, *section, *after)
        }
        PresentationOperation::MoveSlide { slide, to } => slides::move_slide(session, *slide, *to),
        PresentationOperation::RenameSection { name, section } => {
            sections::rename(session, *section, name)
        }
        PresentationOperation::ReplaceText { end, start, text } => {
            text::replace_text(session, start, end, text)
        }
        PresentationOperation::ReplyComment {
            author,
            comment,
            text,
        } => comments::reply(session, now, comment, author, text),
        PresentationOperation::ResolveComment { comment, resolved } => {
            comments::resolve(session, comment, *resolved)
        }
        PresentationOperation::SetNotes {
            markdown: text,
            slide,
        } => notes::set_notes(session, markdown, system, *slide, text).await,
        PresentationOperation::SetText {
            markdown: text,
            shape,
        } => markdown::set_text(session, markdown, system, shape, text).await,
    }
}

/// The refusal of the operation `value`, which has no `key` of the kind it needs.
fn missing(value: &Value, key: &str) -> EditError {
    EditError::Batch(format!("`{key}` is missing in {value}"))
}

/// The whole number `key` holds in the operation `value`.
fn number_of(value: &Value, key: &str) -> Result<u32, EditError> {
    value
        .get(key)
        .and_then(Value::as_u64)
        .and_then(|found| u32::try_from(found).ok())
        .ok_or_else(|| missing(value, key))
}

/// The two whole numbers `key` holds in the operation `value`; `None` without `key`.
fn pair_of(value: &Value, key: &str) -> Result<Option<(i64, i64)>, EditError> {
    value
        .get(key)
        .map(|found| {
            found
                .as_array()
                .and_then(|sides| match &**sides {
                    [first, second] => first.as_i64().zip(second.as_i64()),
                    _ => None,
                })
                .ok_or_else(|| {
                    EditError::Batch(format!("`{key}` is not two whole numbers in {value}"))
                })
        })
        .transpose()
}

/// The text `key` holds in the operation `value`.
fn text_of<'value>(value: &'value Value, key: &str) -> Result<&'value str, EditError> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| missing(value, key))
}
