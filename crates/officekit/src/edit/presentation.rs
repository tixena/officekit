//! The presentation editor: find, read and change the slides of one presentation, with every
//! change accepted only when it adds no finding of the validator.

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

use core::future::{Ready, ready};
use core::marker::PhantomData;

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
    markdown: PhantomData<M>,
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
    /// `insert_after`, `replace` and `move`, whose content is `"json": <element or array>`, and
    /// `replace_text`.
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
            markdown: PhantomData,
        }
    }
}

impl<M> PresentationEditor<M> {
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
            apply(&mut session, system, operation)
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

    /// The top-level shapes of `slide`, each with its address, in `form`; the total is the number
    /// of slides. `page` counts slides and applies to [`SlideRef::All`], which passes over a slide
    /// that has no part.
    ///
    /// # Errors
    ///
    /// [`EditError::NoMarkdown`] for [`Form::Markdown`], [`EditError::Slide`] for a number no
    /// slide has, [`EditError::SlidePart`] for a slide that has no part, and the errors of reading
    /// the parts.
    pub fn read(&self, slide: SlideRef, form: Form, page: Page) -> Result<Read, EditError> {
        match form {
            Form::Json => read::slides(&self.gate.file, slide, page),
            Form::Markdown => Err(EditError::NoMarkdown),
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
}

/// Apply `operation` to the session's trees.
fn apply<S>(
    session: &mut Session<Pptx>,
    _system: &S,
    operation: &PresentationOperation,
) -> Ready<Result<(), EditError>>
where
    S: System + ?Sized,
{
    ready(match operation {
        PresentationOperation::Element(element) => element.apply(session),
        PresentationOperation::ReplaceText { end, start, text } => {
            text::replace_text(session, start, end, text)
        }
    })
}
