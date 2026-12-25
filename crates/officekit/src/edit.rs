//! The editor: find, read and change one Word document, element by element, with every change
//! accepted only when it adds no finding of the validator.
//!
//! An [`Editor`] opens any [`Docx`] and keeps it with the [findings](Editor::findings) the
//! validator reports on it. It lists the document's
//! [outline](Editor::outline), [searches](Editor::search) the text Word shows,
//! [reads](Editor::read) any block container as JSON or markdown, and
//! [lists the comments](Editor::comments) with their replies. Every element has an [`Address`]:
//! its part and its path, in the form `officekit validate` prints.
//!
//! Changes come in batches of [`Operation`]s. [`Editor::apply`] applies a batch to a copy of the
//! document, validates the copy once, and keeps it only when it holds no finding the document did
//! not already have. A batch that changes a list of children that already has a finding, or gives
//! one more element a duplicated value, is refused unless it repairs it. A committed batch returns
//! the addresses of the elements it created or changed, and sets `w:updateFields`, so Word offers
//! to refresh the document's fields when it opens it.
//!
//! Markdown, in a read or in an operation's content, goes through a [`Markdown`] converter the
//! caller gives with [`Editor::with_markdown`]; the crate `officekit-markdown` has one.
//!
//! A [`WorkbookEditor`] does the same for a workbook, its cells named as formulas name them.
//!
//! A [`PresentationEditor`] does the same for a [`Pptx`](crate::pptx::Pptx) with
//! [`PresentationOperation`]s, and names a slide by its number; its markdown goes through a
//! [`PresentationMarkdown`] converter.
//!
//! ```rust
//! # #[cfg(feature = "transitional")]
//! # fn main() -> Result<(), Box<dyn core::error::Error>> {
//! use officekit::docx::Docx;
//! use officekit::edit::{Editor, Operation, Query};
//! use officekit::parts::kinds::WordprocessingKind;
//! use officekit::validation::validator::Validator;
//! use officekit_xml::name::OfficeVersion;
//! use officekit_xml::ready::ready_now;
//! use os_shim::mock::MemorySystem;
//!
//! let docx = Docx::new(WordprocessingKind::Document)?;
//! let mut editor = Editor::open(docx, Validator::new(OfficeVersion::Microsoft365), false);
//! assert_eq!(editor.findings(), []);
//! let body = editor.outline()?;
//! assert!(body.is_empty());
//!
//! let paragraph = officekit::edit::Address::parse("/word/document.xml /w:document[1]/w:body[1]/w:p[1]")?;
//! let batch = [Operation::from_json(&serde_json::json!({
//!     "op": "insert_after",
//!     "target": paragraph.to_string(),
//!     "json": {
//!         "name": "w:p",
//!         "namespaces": {"w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main"},
//!         "children": [{"name": "w:r", "children": [{"name": "w:t", "children": ["Hello"]}]}],
//!     },
//! }))?];
//! let applied = ready_now(editor.apply(&MemorySystem::new(), &batch, false))
//!     .map_err(|refused| format!("{refused:?}"))?;
//! assert_eq!(applied.changed.len(), 1);
//! assert_eq!(editor.search(&Query::new("hello"))?.len(), 1);
//! # Ok(())
//! # }
//! # #[cfg(not(feature = "transitional"))]
//! # fn main() {}
//! ```

mod address;
mod carry;
mod comments;
mod file;
mod gate;
pub mod json;
mod operation;
mod presentation;
mod session;
mod settings;
mod stamp;
#[cfg(test)]
mod tests;
mod text;
mod tree;
mod workbook;

pub use address::{Address, Position};
pub use comments::CommentEntry;
pub use file::EditedFile;
pub use operation::{Content, ElementOperation, Operation};
pub use presentation::{
    AddedPicture, PresentationEditor, PresentationMarkdown, PresentationOperation, SectionEntry,
    SlideAnchor, SlideComment, SlideCommentKind, SlideEntry, SlideMatch, SlideRef,
};
pub use text::{Match, OutlineEntry, OutlineKind, Query};
pub use workbook::{
    CellInput, CellMatch, CellPage, CellRange, CellRead, DrawnEntry, DrawnKind, MarkdownCell,
    MarkdownRow, MarkdownRun, NameEntry, SheetOutline, TableEntry, WorkbookComment,
    WorkbookCommentKind, WorkbookEditor, WorkbookMarkdown, WorkbookOperation, WorkbookOutline,
};

use core::future;
use std::io;

use officekit_xml::conformance::ConformanceClass;
use officekit_xml::element::{Element, NamespaceDeclaration, Node};
use officekit_xml::name::Namespace;
use officekit_xml::packaging::error::PackageError;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::RelationshipType;
use os_shim::System;
use serde_json::{Value, json};

use crate::docx::Docx;
use crate::validation::error::ValidationError;
use crate::validation::validator::Validator;
use gate::Gate;
use session::{related_part, resolve};
use text::TextMarkup;
use tree::{W, is_w, path_of};

/// A Word document open for editing.
#[derive(Debug)]
pub struct Editor<M = NoMarkdown> {
    gate: Gate<Docx>,
    markdown: M,
}

/// Why an editor function could not run, or why an operation could not be applied.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum EditError {
    /// The text is not an address.
    #[error("not an address: {0}")]
    Address(String),
    /// A batch or one of its operations is not in the form the editor reads.
    #[error("not an operation: {0}")]
    Batch(String),
    /// Cells the operation cannot write, and why: `Data!F1:G2 is a merged range`.
    #[error("{range} {reason}")]
    Blocked {
        /// The cells, or what else blocks the operation.
        range: String,
        /// What about them blocks it.
        reason: String,
    },
    /// The operation would drop content it must keep, or that its content cannot carry: the
    /// addresses of the elements that blocked it.
    #[error("{reason}: {}", addresses_text(.addresses))]
    Carries {
        /// The elements that blocked the operation.
        addresses: Vec<Address>,
        /// Why they block it.
        reason: String,
    },
    /// The text is not a cell reference.
    #[error("not a cell reference: {0}")]
    CellReference(String),
    /// The document has no comment with this id.
    #[error("no comment has the id {0}")]
    Comment(u32),
    /// The file has no comment with this name.
    #[error("no comment is called `{0}`")]
    CommentName(String),
    /// The JSON is not an element in the editor's form.
    #[error("not an element: {0}")]
    Json(String),
    /// No layout has this name.
    #[error("no layout is called `{name}`; the layouts are {}", .names.join(", "))]
    Layout {
        /// The name asked for.
        name: String,
        /// The names of the layouts the presentation has.
        names: Vec<String>,
    },
    /// The markdown converter failed.
    #[error("markdown: {0}")]
    Markdown(String),
    /// Markdown was given, and the editor has no markdown converter.
    #[error("the editor has no markdown converter")]
    NoMarkdown,
    /// The workbook has no worksheet of this name.
    #[error("no worksheet is called `{name}`; the workbook has {}", .sheets.join(", "))]
    NoSheet {
        /// The name asked for.
        name: String,
        /// The names of the workbook's worksheets.
        sheets: Vec<String>,
    },
    /// The element is not a container of blocks.
    #[error("{0} holds no blocks")]
    NotAContainer(Address),
    /// No element has the address.
    #[error("no element at {0}")]
    NotFound(Address),
    /// A part could not be read or written.
    #[error(transparent)]
    Package(#[from] PackageError),
    /// The package has no such part.
    #[error("no part {0}")]
    Part(PartName),
    /// The positions do not name a stretch of one paragraph's text.
    #[error("{0}")]
    Position(String),
    /// The search expression does not compile.
    #[error("the search does not compile: {0}")]
    Query(String),
    /// The presentation has no section of this number.
    #[error("the presentation has {count} sections, and no section {number}")]
    Section {
        /// How many sections the presentation lists.
        count: usize,
        /// The number asked for.
        number: u32,
    },
    /// The presentation has no slide of this number.
    #[error("the presentation has {count} slides, and no slide {number}")]
    Slide {
        /// How many slides the presentation lists.
        count: usize,
        /// The number asked for.
        number: u32,
    },
    /// The presentation lists the slide, and its relationship names no part of the package.
    #[error("slide {number} has no part: its relationship `{relationship}` names none")]
    SlidePart {
        /// The slide's number.
        number: u32,
        /// The relationship id the slide's entry has, empty when it has none.
        relationship: String,
    },
    /// A payload uses a prefix no `namespaces` object in its scope declares.
    #[error("the prefix `{0}` is not declared")]
    UndeclaredPrefix(String),
}

/// The form a read returns its blocks in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Form {
    /// The JSON form of the element tree, as [`json::element_to_json`] writes it.
    Json,
    /// Markdown, through the editor's [`Markdown`] or [`PresentationMarkdown`] converter.
    Markdown,
}

/// Turns blocks into markdown and markdown into blocks, for the editor.
pub trait Markdown: Sync {
    /// Each of `blocks`, which the part `part` of `docx` holds, as markdown. A block is given as
    /// the paragraphs of its container before it that share its list, then the block itself, so
    /// that a numbered item reads with the number Word shows.
    ///
    /// # Errors
    ///
    /// [`EditError::Markdown`] when a block cannot be converted.
    fn read(
        &self,
        docx: &Docx,
        part: &PartName,
        blocks: &[Vec<Element>],
    ) -> Result<Vec<String>, EditError>;

    /// The blocks `markdown` gives, written for `docx`: the styles, lists, pictures and links
    /// they use are added to its parts, each relationship from its main document part. Each
    /// block declares the namespaces it uses.
    ///
    /// # Errors
    ///
    /// [`EditError::Markdown`] when the markdown cannot be converted.
    fn write<S>(
        &self,
        system: &S,
        docx: &mut Docx,
        markdown: &str,
    ) -> impl Future<Output = Result<Vec<Element>, EditError>> + Send
    where
        S: System + ?Sized;
}

/// The converter of an editor that has none: every markdown read or write fails with
/// [`EditError::NoMarkdown`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct NoMarkdown;

/// Which blocks of a container a read returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Page {
    /// The most blocks to return.
    pub limit: usize,
    /// How many blocks to pass over first.
    pub offset: usize,
}

/// The blocks a read returns.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Read {
    /// The blocks read, each with its address, in the form asked for.
    pub blocks: Vec<(Address, String)>,
    /// How many blocks the container holds.
    pub total: usize,
}

/// A committed batch, or what a dry run would commit.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Applied {
    /// The addresses of the elements the batch created or changed, in the document as it now is.
    pub changed: Vec<Address>,
    /// The warnings the result holds, when warnings do not fail.
    pub warnings: Vec<ValidationError>,
}

/// A refused batch: the document is as it was.
#[derive(Debug)]
#[non_exhaustive]
pub struct Refused {
    /// An error that belongs to no operation, such as a part the result could not store.
    pub error: Option<EditError>,
    /// The findings the batch adds, and those of a broken list or a duplicated value it changed.
    pub findings: Vec<ValidationError>,
    /// The operation that could not be applied, by its index in the batch, and why.
    pub operation: Option<(usize, EditError)>,
}

/// A future that cannot finish at once, for `ready_now`, refuses the batch.
impl From<io::Error> for Box<Refused> {
    fn from(error: io::Error) -> Self {
        Refused::of(EditError::Package(error.into()))
    }
}

impl Markdown for NoMarkdown {
    fn read(&self, _: &Docx, _: &PartName, _: &[Vec<Element>]) -> Result<Vec<String>, EditError> {
        Err(EditError::NoMarkdown)
    }

    fn write<S>(
        &self,
        _: &S,
        _: &mut Docx,
        _: &str,
    ) -> impl Future<Output = Result<Vec<Element>, EditError>> + Send
    where
        S: System + ?Sized,
    {
        future::ready(Err(EditError::NoMarkdown))
    }
}

impl Page {
    /// `limit` blocks from `offset` on.
    #[must_use = "this only builds the value"]
    pub const fn new(offset: usize, limit: usize) -> Self {
        Self { limit, offset }
    }
}

impl Applied {
    /// The result as JSON: the changed addresses and the warnings' lines.
    #[must_use = "this only returns the value"]
    pub fn to_json(&self) -> Value {
        json!({
            "committed": true,
            "changed": self.changed.iter().map(ToString::to_string).collect::<Vec<_>>(),
            "warnings": self.warnings.iter().map(ValidationError::line).collect::<Vec<_>>(),
        })
    }
}

impl Refused {
    /// A refusal of the operation `index`.
    fn at(index: usize, error: EditError) -> Box<Self> {
        Box::new(Self {
            error: None,
            findings: Vec::new(),
            operation: Some((index, error)),
        })
    }

    /// A refusal for an error that belongs to no operation.
    fn of(error: EditError) -> Box<Self> {
        Box::new(Self {
            error: Some(error),
            findings: Vec::new(),
            operation: None,
        })
    }

    /// The refusal as JSON: the findings' lines, the failed operation and the error.
    #[must_use = "this only returns the value"]
    pub fn to_json(&self) -> Value {
        json!({
            "committed": false,
            "findings": self.findings.iter().map(ValidationError::line).collect::<Vec<_>>(),
            "operation": self.operation.as_ref().map(|(index, error)| json!({ "index": index, "error": error.to_string() })),
            "error": self.error.as_ref().map(ToString::to_string),
        })
    }
}

impl Read {
    /// The read as JSON: each block's address and content, and the total.
    #[must_use = "this only returns the value"]
    pub fn to_json(&self) -> Value {
        json!({
            "total": self.total,
            "blocks": self.blocks.iter().map(|(address, content)| json!({ "address": address.to_string(), "content": content })).collect::<Vec<_>>(),
        })
    }
}

impl Editor<NoMarkdown> {
    /// The editor over `docx`, holding the findings `validator` reports on it as it is.
    #[must_use = "this only builds the value"]
    pub fn open(docx: Docx, validator: Validator, fail_on_warnings: bool) -> Self {
        Self {
            gate: Gate::open(docx, validator, fail_on_warnings),
            markdown: NoMarkdown,
        }
    }
}

impl<M> Editor<M>
where
    M: Markdown,
{
    /// Apply `batch` to a copy of the document, validate the copy once, and keep it when it adds
    /// no finding, unless `dry_run`. Operations apply in order, each addressing the document as the
    /// ones before it left it. A committed batch sets `w:updateFields` in the settings.
    ///
    /// # Errors
    ///
    /// The [`Refused`] batch: the operation that could not be applied, or the findings the
    /// batch adds. The document and its findings are as they were.
    pub async fn apply<S>(
        &mut self,
        system: &S,
        batch: &[Operation],
        dry_run: bool,
    ) -> Result<Applied, Box<Refused>>
    where
        S: System + ?Sized,
    {
        let mut session = self.gate.begin()?;
        for (index, operation) in batch.iter().enumerate() {
            operation::apply(&mut session, &self.markdown, system, operation)
                .await
                .map_err(|error| Refused::at(index, error))?;
        }
        self.gate.finish(session, dry_run)
    }

    /// Every comment, each top-level one with its replies under it, in the order of the comments
    /// part.
    ///
    /// # Errors
    ///
    /// The errors of reading the comments part and the stories.
    pub fn comments(&self) -> Result<Vec<CommentEntry>, EditError> {
        comments::list(&self.gate.file)
    }

    /// The document the editor holds.
    #[must_use = "this only returns the value"]
    pub const fn docx(&self) -> &Docx {
        &self.gate.file
    }

    /// The findings the file had when it was opened, or after the last committed batch.
    #[must_use = "this only returns the value"]
    pub fn findings(&self) -> &[ValidationError] {
        &self.gate.findings
    }

    /// The document the editor holds, given back.
    #[must_use = "this only returns the value"]
    pub fn into_docx(self) -> Docx {
        self.gate.file
    }

    /// Every heading, table, picture and section break of the main document, in document order.
    ///
    /// # Errors
    ///
    /// The errors of reading the main document and styles parts.
    pub fn outline(&self) -> Result<Vec<OutlineEntry>, EditError> {
        let package = self.gate.file.package();
        let main = self.gate.file.main_document_part();
        let document = package.tree_at(main)?;
        let styles = related_part(package, main, &RelationshipType::STYLES)?
            .map(|part| package.tree_at(&part))
            .transpose()?;
        let levels = text::style_levels(styles.as_ref().map(|found| &found.root));
        let Some(body) = document
            .root
            .children
            .iter()
            .position(|node| matches!(node, Node::Element(element) if is_w(element, "body")))
        else {
            return Ok(Vec::new());
        };
        let class = self.gate.file.conformance_class();
        Ok(text::outline(&document.root, &[body], &levels)
            .into_iter()
            .map(|(loc, kind, text)| OutlineEntry {
                address: Address::new(main.clone(), path_of(&document.root, &loc, class)),
                kind,
                text,
            })
            .collect())
    }

    /// The blocks of `container` in `page`, in `form`, each with its address. A container is any
    /// element that holds paragraphs and tables: the body, a table cell, a header, a footer, a
    /// footnote, a comment, a text box. In markdown an item of a numbered list reads with the
    /// number Word shows.
    ///
    /// # Errors
    ///
    /// [`EditError::NotFound`] for an address no element has, [`EditError::NotAContainer`] for an
    /// element that holds no blocks, and the errors of the markdown converter.
    pub fn read(&self, container: &Address, form: Form, page: Page) -> Result<Read, EditError> {
        let document = self.gate.file.package().tree_at(&container.part)?;
        let loc = resolve(&document, container)?;
        let element =
            tree::at(&document.root, &loc).ok_or_else(|| EditError::NotFound(container.clone()))?;
        let blocks: Vec<(usize, &Element)> = element
            .children
            .iter()
            .enumerate()
            .filter_map(|(index, node)| {
                if let Node::Element(child) = node
                    && child.name.namespace == Namespace::from_uri(W)
                    && matches!(&*child.name.local, "p" | "tbl" | "sdt")
                {
                    Some((index, child))
                } else {
                    None
                }
            })
            .collect();
        if blocks.is_empty() && !is_container(element) {
            return Err(EditError::NotAContainer(container.clone()));
        }
        let total = blocks.len();
        let chosen: Vec<(usize, &Element)> = blocks
            .iter()
            .copied()
            .skip(page.offset)
            .take(page.limit)
            .collect();
        let class = self.gate.file.conformance_class();
        let places: Vec<usize> = chosen.iter().map(|&(index, _)| index).collect();
        let source = (&container.part, &document.root, class);
        let read = match form {
            Form::Json => json_blocks(source, &loc, &places),
            Form::Markdown => {
                let elements: Vec<Vec<Element>> = chosen
                    .iter()
                    .map(|&(index, block)| {
                        let list = list_of(block);
                        blocks
                            .iter()
                            .copied()
                            .filter(|&(earlier, sibling)| {
                                earlier < index && list.is_some() && list_of(sibling) == list
                            })
                            .chain([(index, block)])
                            .map(|(at, member)| {
                                let mut inner = loc.clone();
                                inner.push(at);
                                standalone(&document.root, &inner, member)
                            })
                            .collect()
                    })
                    .collect();
                places
                    .iter()
                    .map(|&index| child_address(source, &loc, index))
                    .zip(
                        self.markdown
                            .read(&self.gate.file, &container.part, &elements)?,
                    )
                    .collect()
            }
        };
        Ok(Read {
            blocks: read,
            total,
        })
    }

    /// Every match of `query` in the text Word shows, in every story of the document: the main
    /// document, headers, footers, footnotes, endnotes, comments, and the text boxes inside them.
    /// Deleted text and field codes are not searched; hidden text is, and its matches are marked.
    ///
    /// # Errors
    ///
    /// [`EditError::Query`] for a regular expression that does not compile, and the errors of
    /// reading the parts.
    pub fn search(&self, query: &Query) -> Result<Vec<Match>, EditError> {
        let class = self.gate.file.conformance_class();
        let mut found = Vec::new();
        for part in session::stories(&self.gate.file)? {
            let document = self.gate.file.package().tree_at(&part)?;
            let root = &document.root;
            for paragraph in text::paragraphs(TextMarkup::Word, root) {
                let source = (&part, root, class);
                found.extend(text::matches(query, TextMarkup::Word, source, &paragraph)?);
            }
        }
        Ok(found)
    }

    /// The same editor, with `markdown` converting markdown reads and markdown content.
    #[must_use = "this only builds the value"]
    pub fn with_markdown<N>(self, markdown: N) -> Editor<N>
    where
        N: Markdown,
    {
        Editor {
            gate: self.gate,
            markdown,
        }
    }
}

fn addresses_text(addresses: &[Address]) -> String {
    addresses
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// The declarations in scope at the parent of the element at `loc` under `root`.
fn scope_at(root: &Element, loc: &[usize]) -> json::Scope {
    let mut scope = json::Scope::new();
    let mut current = root;
    let mut chain = vec![root];
    for index in &loc[..loc.len().saturating_sub(1)] {
        if let Some(Node::Element(child)) = current.children.get(*index) {
            chain.push(child);
            current = child;
        }
    }
    for element in chain {
        for declaration in &element.namespace_declarations {
            scope.insert(declaration.prefix.clone(), declaration.uri.clone());
        }
    }
    scope
}

/// The address in `part` of the child `index` of the element at `loc` under `root`.
fn child_address(
    (part, root, class): (&PartName, &Element, ConformanceClass),
    loc: &[usize],
    index: usize,
) -> Address {
    let mut inner = loc.to_vec();
    inner.push(index);
    Address::new(part.clone(), path_of(root, &inner, class))
}

/// The children of the element at `loc` under `root` whose places are `chosen`, each with its
/// address in `part` and its JSON.
fn json_blocks(
    (part, root, class): (&PartName, &Element, ConformanceClass),
    loc: &[usize],
    chosen: &[usize],
) -> Vec<(Address, String)> {
    chosen
        .iter()
        .filter_map(|&index| {
            let mut inner = loc.to_vec();
            inner.push(index);
            let block = tree::at(root, &inner)?;
            Some((
                child_address((part, root, class), loc, index),
                json::element_to_json(block, &scope_at(root, &inner)).to_string(),
            ))
        })
        .collect()
}

/// A copy of `block`, the element at `loc` under `root`, that declares every namespace its
/// ancestors declare and it does not.
fn standalone(root: &Element, loc: &[usize], block: &Element) -> Element {
    let mut copy = block.clone();
    for (prefix, uri) in scope_at(root, loc) {
        if !copy
            .namespace_declarations
            .iter()
            .any(|declaration| declaration.prefix == prefix)
        {
            copy.namespace_declarations
                .push(NamespaceDeclaration::new(prefix, uri));
        }
    }
    copy
}

/// The `w:numId` of the paragraph `block`, when it has one.
fn list_of(block: &Element) -> Option<&str> {
    if !is_w(block, "p") {
        return None;
    }
    block
        .child_elements()
        .find(|child| is_w(child, "pPr"))?
        .child_elements()
        .find(|child| is_w(child, "numPr"))?
        .child_elements()
        .find(|child| is_w(child, "numId"))?
        .attribute(&Namespace::from_uri(W), "val")
}

/// Whether `element` is one of the elements that hold blocks, even when it holds none.
fn is_container(element: &Element) -> bool {
    element.name.namespace == Namespace::from_uri(W)
        && matches!(
            &*element.name.local,
            "body"
                | "tc"
                | "hdr"
                | "ftr"
                | "footnote"
                | "endnote"
                | "comment"
                | "txbxContent"
                | "sdtContent"
        )
}
