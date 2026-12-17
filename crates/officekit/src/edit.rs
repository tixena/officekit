//! The editor: find, read and change one Word document, element by element, with every change
//! accepted only when the document still validates.
//!
//! An [`Editor`] opens a [`Docx`] that validates and keeps it. It lists the document's
//! [outline](Editor::outline), [searches](Editor::search) the text Word shows,
//! [reads](Editor::read) any block container as JSON or markdown, and
//! [lists the comments](Editor::comments) with their replies. Every element has an [`Address`]:
//! its part and its path, in the form `officekit validate` prints.
//!
//! Changes come in batches of [`Operation`]s. [`Editor::apply`] applies a batch to a copy of the
//! document, validates the copy once, and keeps it only when it passes. A committed batch returns
//! the addresses of the elements it created or changed, and sets `w:updateFields`, so Word offers
//! to refresh the document's fields when it opens it.
//!
//! Markdown, in a read or in an operation's content, goes through a [`Markdown`] converter the
//! caller gives with [`Editor::with_markdown`]; the crate `officekit-markdown` has one.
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
//! let mut editor = Editor::open(docx, Validator::new(OfficeVersion::Microsoft365), false)
//!     .map_err(|refused| format!("{} findings", refused.errors.len()))?;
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
pub mod json;
mod operation;
mod session;
mod settings;
#[cfg(test)]
mod tests;
mod text;
mod tree;

pub use address::{Address, Position};
pub use comments::CommentEntry;
pub use operation::{Content, Operation};
pub use text::{Match, OutlineEntry, OutlineKind, Query};

use core::future;
use std::io;

use officekit_xml::element::{Element, NamespaceDeclaration, Node};
use officekit_xml::name::Namespace;
use officekit_xml::packaging::error::PackageError;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::RelationshipType;
use os_shim::System;
use serde_json::{Value, json};

use crate::docx::Docx;
use crate::validation::error::{Severity, ValidationError};
use crate::validation::fix::Validation;
use crate::validation::validator::Validator;
use session::{Session, related_part, resolve};
use tree::{W, is_w, path_of};

/// A Word document open for editing.
#[derive(Debug)]
pub struct Editor<M = NoMarkdown> {
    docx: Docx,
    fail_on_warnings: bool,
    markdown: M,
    validator: Validator,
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
    /// The operation would drop content it must keep, or that its content cannot carry: the
    /// addresses of the elements that blocked it.
    #[error("{reason}: {}", addresses_text(.addresses))]
    Carries {
        /// The elements that blocked the operation.
        addresses: Vec<Address>,
        /// Why they block it.
        reason: String,
    },
    /// The document has no comment with this id.
    #[error("no comment has the id {0}")]
    Comment(u32),
    /// The JSON is not an element in the editor's form.
    #[error("not an element: {0}")]
    Json(String),
    /// The markdown converter failed.
    #[error("markdown: {0}")]
    Markdown(String),
    /// Markdown was given, and the editor has no markdown converter.
    #[error("the editor has no markdown converter")]
    NoMarkdown,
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
    /// Markdown, through the editor's [`Markdown`] converter.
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
    /// The findings that failed the result.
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
    /// The editor over `docx`, or the validation that keeps it from opening: a document opens only
    /// when `validator` passes it, with warnings failing it when `fail_on_warnings` is set.
    ///
    /// # Errors
    ///
    /// The [`Validation`] of a document that does not pass.
    pub fn open(
        docx: Docx,
        validator: Validator,
        fail_on_warnings: bool,
    ) -> Result<Self, Validation> {
        let validation = validator.validate(docx.package(), fail_on_warnings);
        if !validation.passed {
            return Err(validation);
        }
        Ok(Self {
            docx,
            fail_on_warnings,
            markdown: NoMarkdown,
            validator,
        })
    }
}

impl<M> Editor<M>
where
    M: Markdown,
{
    /// Apply `batch` to a copy of the document, validate the copy once, and keep it when it
    /// passes, unless `dry_run`. Operations apply in order, each addressing the document as the
    /// ones before it left it. A committed batch sets `w:updateFields` in the settings.
    ///
    /// # Errors
    ///
    /// The [`Refused`] batch: the operation that could not be applied, or the findings of a result
    /// that does not pass. The document is as it was.
    pub async fn apply<S>(
        &mut self,
        system: &S,
        batch: &[Operation],
        dry_run: bool,
    ) -> Result<Applied, Box<Refused>>
    where
        S: System + ?Sized,
    {
        let copy = self
            .docx
            .package()
            .duplicate()
            .and_then(|package| Docx::from_package(package, self.docx.options()))
            .map_err(|error| Refused::of(error.into()))?;
        let mut session = Session::new(copy);
        for (index, operation) in batch.iter().enumerate() {
            if let Err(error) =
                operation::apply(&mut session, &self.markdown, system, operation).await
            {
                return Err(Box::new(Refused {
                    error: None,
                    findings: Vec::new(),
                    operation: Some((index, error)),
                }));
            }
        }
        settings::refresh_fields(&mut session).map_err(Refused::of)?;
        let changed = session.changed_addresses().map_err(Refused::of)?;
        let result = session.into_docx().map_err(Refused::of)?;
        let validation = self
            .validator
            .validate(result.package(), self.fail_on_warnings);
        if !validation.passed {
            let fail_on_warnings = self.fail_on_warnings;
            return Err(Box::new(Refused {
                error: None,
                findings: validation
                    .errors
                    .into_iter()
                    .filter(|error| fail_on_warnings || error.code.severity() == Severity::Error)
                    .collect(),
                operation: None,
            }));
        }
        if !dry_run {
            self.docx = result;
        }
        Ok(Applied {
            changed,
            warnings: validation
                .errors
                .into_iter()
                .filter(|error| error.code.severity() == Severity::Warning)
                .collect(),
        })
    }

    /// Every comment, each top-level one with its replies under it, in the order of the comments
    /// part.
    ///
    /// # Errors
    ///
    /// The errors of reading the comments part and the stories.
    pub fn comments(&self) -> Result<Vec<CommentEntry>, EditError> {
        comments::list(&self.docx)
    }

    /// The document the editor holds.
    #[must_use = "this only returns the value"]
    pub const fn docx(&self) -> &Docx {
        &self.docx
    }

    /// The document the editor holds, given back.
    #[must_use = "this only returns the value"]
    pub fn into_docx(self) -> Docx {
        self.docx
    }

    /// Every heading, table, picture and section break of the main document, in document order.
    ///
    /// # Errors
    ///
    /// The errors of reading the main document and styles parts.
    pub fn outline(&self) -> Result<Vec<OutlineEntry>, EditError> {
        let package = self.docx.package();
        let main = self.docx.main_document_part();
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
        let class = self.docx.conformance_class();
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
        let document = self.docx.package().tree_at(&container.part)?;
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
        let class = self.docx.conformance_class();
        let scope = json::Scope::new();
        let contents: Vec<String> = match form {
            Form::Json => chosen
                .iter()
                .map(|(index, block)| {
                    let mut inner = loc.clone();
                    inner.push(*index);
                    element_to_json_in(&document.root, &inner, block, &scope).to_string()
                })
                .collect(),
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
                self.markdown.read(&self.docx, &container.part, &elements)?
            }
        };
        Ok(Read {
            blocks: chosen
                .iter()
                .zip(contents)
                .map(|((index, _), content)| {
                    let mut inner = loc.clone();
                    inner.push(*index);
                    (
                        Address::new(
                            container.part.clone(),
                            path_of(&document.root, &inner, class),
                        ),
                        content,
                    )
                })
                .collect(),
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
        let class = self.docx.conformance_class();
        let mut found = Vec::new();
        for part in session::stories(&self.docx)? {
            let document = self.docx.package().tree_at(&part)?;
            let root = &document.root;
            for paragraph in text::paragraphs(root) {
                let paragraph_text = text::paragraph_text(root, &paragraph);
                for (start, end) in text::find_all(query, &paragraph_text.text)? {
                    let (Some((start_run, start_offset)), Some((end_run, end_offset))) = (
                        paragraph_text.position_at(start, false),
                        paragraph_text.position_at(end, true),
                    ) else {
                        continue;
                    };
                    let address =
                        |loc: &[usize]| Address::new(part.clone(), path_of(root, loc, class));
                    let hidden = paragraph_text
                        .runs
                        .iter()
                        .any(|run| run.hidden && run.start < end && start < run.start + run.len);
                    found.push(Match {
                        end: Position::new(address(&end_run), end_offset),
                        hidden,
                        paragraph: address(&paragraph),
                        paragraph_text: paragraph_text.text.clone(),
                        start: Position::new(address(&start_run), start_offset),
                        text: paragraph_text
                            .text
                            .chars()
                            .skip(start)
                            .take(end - start)
                            .collect(),
                    });
                }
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
            docx: self.docx,
            fail_on_warnings: self.fail_on_warnings,
            markdown,
            validator: self.validator,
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

/// The JSON of `block`, the element at `loc` under `root`, declaring every prefix it uses.
fn element_to_json_in(root: &Element, loc: &[usize], block: &Element, base: &json::Scope) -> Value {
    let mut scope = base.clone();
    scope.extend(scope_at(root, loc));
    json::element_to_json(block, &scope)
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
