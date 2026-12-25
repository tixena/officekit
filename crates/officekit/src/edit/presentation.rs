//! The presentation editor: find, read and change the slides of one presentation, with every
//! change accepted only when it adds no finding of the validator.

mod markdown;
mod notes;
mod outline;
mod read;
mod search;
mod slides;
#[cfg(test)]
mod tests;
mod text;

pub use outline::SlideEntry;
pub use search::SlideMatch;
pub use slides::SlideRef;

use core::future;

use officekit_xml::element::Element;
use officekit_xml::packaging::part_name::PartName;
use os_shim::System;
use serde_json::Value;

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

/// One change of a presentation batch.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum PresentationOperation {
    /// `delete`, `insert_after`, `insert_before`, `move` or `replace`, by address.
    Element(ElementOperation),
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
    /// `replace_text`, `set_text` with `shape` and `markdown`, and `set_notes` with `slide` and
    /// `markdown`.
    ///
    /// # Errors
    ///
    /// [`EditError::Batch`] for an object of another shape, and [`EditError::Address`] for an
    /// address that does not parse.
    pub fn from_json(value: &Value) -> Result<Self, EditError> {
        if let Some(operation) = ElementOperation::from_json(value)? {
            return Ok(Self::Element(operation));
        }
        let missing = |key: &str| EditError::Batch(format!("`{key}` is missing in {value}"));
        let text = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .ok_or_else(|| missing(key))
        };
        let position = |key: &str| Position::from_json(value.get(key).ok_or_else(|| missing(key))?);
        match text("op")? {
            "replace_text" => Ok(Self::ReplaceText {
                end: position("end")?,
                start: position("start")?,
                text: text("text")?.to_owned(),
            }),
            "set_notes" => Ok(Self::SetNotes {
                markdown: text("markdown")?.to_owned(),
                slide: value
                    .get("slide")
                    .and_then(Value::as_u64)
                    .and_then(|number| u32::try_from(number).ok())
                    .ok_or_else(|| missing("slide"))?,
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
        for (index, operation) in batch.iter().enumerate() {
            apply(&mut session, &self.markdown, system, operation)
                .await
                .map_err(|error| Refused::at(index, error))?;
        }
        self.gate.finish(session, dry_run)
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

/// Apply `operation` to the session's trees.
async fn apply<M, S>(
    session: &mut Session<Pptx>,
    markdown: &M,
    system: &S,
    operation: &PresentationOperation,
) -> Result<(), EditError>
where
    M: PresentationMarkdown,
    S: System + ?Sized,
{
    match operation {
        PresentationOperation::Element(element) => element.apply(session),
        PresentationOperation::ReplaceText { end, start, text } => {
            text::replace_text(session, start, end, text)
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
