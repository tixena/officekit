//! The markdown converter of `officekit`'s editor: blocks read as markdown, and markdown written
//! into an existing document's styles, numbering and relationships, with diagrams drawn by the
//! caller's renderer and web pictures fetched by the caller's fetcher.

#[cfg(test)]
mod tests;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use core::future;
use std::path::{Path, PathBuf};

use arky::parser::ast::{Block, Document, MarkdownBlock, RawDocument};
use arky::parser::parse;
use arky::writer::{self, WriteOptions};
use officekit::docx::Docx;
use officekit::edit::{EditError, Markdown};
use officekit_markup::wordprocessing::write::document_body;
use officekit_markup::wordprocessing::{BlockContent, DocumentBody};
use officekit_xml::element::{Document as XmlDocument, Element, Node};
use officekit_xml::name::Namespace;
use officekit_xml::packaging::error::PackageError;
use officekit_xml::packaging::package::Package;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelationshipType, Target};
use officekit_xml::write::{Scope, WriteOptions as XmlWriteOptions};
use os_shim::System;

use super::{MarkdownError, MarkdownOptions, docx_of, picture, to_arky, to_word};

/// The code block languages the converter draws as pictures.
const DIAGRAM_LANGUAGES: [&str; 1] = ["mermaid"];

/// The `w` elements whose `w:val` names a style.
const STYLE_REFERENCES: [&str; 8] = [
    "basedOn",
    "link",
    "next",
    "numStyleLink",
    "pStyle",
    "rStyle",
    "styleLink",
    "tblStyle",
];

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// Draws a diagram given by its source text.
pub trait DiagramRenderer: Sync {
    /// The SVG of `source`, a diagram in the language `language` names (`mermaid`), with its text
    /// drawn as paths: the PNG stored beside it draws no `<text>` and no `<foreignObject>`.
    ///
    /// # Errors
    ///
    /// A [`RenderError`] when the source does not draw.
    fn render(
        &self,
        language: &str,
        source: &str,
    ) -> impl Future<Output = Result<Vec<u8>, RenderError>> + Send;
}

/// Gets the bytes of a picture named by a web address.
pub trait PictureFetcher: Sync {
    /// The bytes at `url`.
    ///
    /// # Errors
    ///
    /// A [`FetchError`] when they cannot be had.
    fn fetch(&self, url: &str) -> impl Future<Output = Result<Vec<u8>, FetchError>> + Send;
}

/// Why a diagram did not draw.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
#[non_exhaustive]
pub struct RenderError(pub String);

/// Why a picture could not be fetched.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
#[non_exhaustive]
pub struct FetchError(pub String);

/// The renderer of a converter that has none: every diagram fails.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct NoRenderer;

/// The fetcher of a converter that has none: every web picture fails.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct NoFetcher;

/// The markdown converter for `officekit`'s [`Editor`](officekit::edit::Editor).
///
/// It reads blocks as markdown, pictures inside as data URIs. It writes markdown as blocks of the
/// edited document: a heading takes the document's style named `heading n`, a style the document
/// lacks is added, a style the converter marks as a default becomes the document's default of the
/// same type, or none, and lists, pictures and links get fresh ids. A picture comes from a file,
/// found from [`folder`](Self::with_folder), a data URI, or a web address through the fetcher; a
/// `mermaid` code block becomes the picture the renderer draws. With no fetcher or no renderer,
/// markdown that needs one fails, and the editor refuses the batch.
///
/// ```rust
/// use officekit::docx::Docx;
/// use officekit::edit::{Address, Content, Editor, Form, Operation, Page};
/// use officekit::parts::kinds::WordprocessingKind;
/// use officekit::validation::validator::Validator;
/// use officekit_markdown::EditorMarkdown;
/// use officekit_xml::name::OfficeVersion;
/// use officekit_xml::ready::ready_now;
/// use os_shim::mock::MemorySystem;
///
/// # fn main() -> Result<(), Box<dyn core::error::Error>> {
/// let docx = Docx::new(WordprocessingKind::Document)?;
/// let mut editor = Editor::open(docx, Validator::new(OfficeVersion::Microsoft365), false)
///     .with_markdown(EditorMarkdown::new());
/// let batch = [Operation::Replace {
///     content: Content::Markdown("# Scope\n\nThe **first** part.".to_owned()),
///     target: Address::parse("/word/document.xml /w:document[1]/w:body[1]/w:p[1]")?,
/// }];
/// ready_now(editor.apply(&MemorySystem::new(), &batch, false))
///     .map_err(|refused| format!("{refused:?}"))?;
/// let body = Address::parse("/word/document.xml /w:document[1]/w:body[1]")?;
/// let read = editor.read(&body, Form::Markdown, Page::new(0, 10))?;
/// assert_eq!(read.blocks[1].1, "The **first** part.");
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct EditorMarkdown<R = NoRenderer, F = NoFetcher> {
    fetcher: F,
    folder: Option<PathBuf>,
    renderer: R,
}

impl FetchError {
    /// The error `reason` gives.
    #[must_use = "this only builds the value"]
    pub fn new(reason: &str) -> Self {
        Self(reason.to_owned())
    }
}

impl RenderError {
    /// The error `reason` gives.
    #[must_use = "this only builds the value"]
    pub fn new(reason: &str) -> Self {
        Self(reason.to_owned())
    }
}

impl DiagramRenderer for NoRenderer {
    fn render(
        &self,
        language: &str,
        _: &str,
    ) -> impl Future<Output = Result<Vec<u8>, RenderError>> + Send {
        future::ready(Err(RenderError(format!(
            "no renderer draws {language} diagrams"
        ))))
    }
}

impl PictureFetcher for NoFetcher {
    fn fetch(&self, url: &str) -> impl Future<Output = Result<Vec<u8>, FetchError>> + Send {
        future::ready(Err(FetchError(format!(
            "{url} is a web address, and nothing fetches pictures"
        ))))
    }
}

impl EditorMarkdown {
    /// A converter with no renderer, no fetcher, and no folder for relative picture paths.
    #[must_use = "this only builds the value"]
    pub const fn new() -> Self {
        Self {
            fetcher: NoFetcher,
            folder: None,
            renderer: NoRenderer,
        }
    }
}

impl<R, F> EditorMarkdown<R, F>
where
    R: DiagramRenderer,
    F: PictureFetcher,
{
    /// The pictures' bytes, by target: the files read through `system`, the web addresses
    /// fetched, and each diagram drawn under its key.
    async fn files<S>(&self, system: &S, body: &MarkdownBlock) -> Result<picture::Files, EditError>
    where
        S: System + ?Sized,
    {
        let targets = to_word::targets(body);
        let mut files = picture::files(system, self.folder.as_deref(), targets.clone()).await;
        for target in targets
            .iter()
            .filter(|target| picture::is_web_address(target))
        {
            let bytes = fetched(&self.fetcher, target).await?;
            files.insert(target.clone(), Ok(bytes));
        }
        for (language, source) in to_word::code_blocks(body) {
            if !is_diagram(&language) {
                continue;
            }
            let bytes = drawn(&self.renderer, &language, &source).await?;
            files.insert(to_word::diagram_key(&language, &source), Ok(bytes));
        }
        Ok(files)
    }

    /// The same converter, fetching web pictures with `fetcher`.
    #[must_use = "this only builds the value"]
    pub fn with_fetcher<N>(self, fetcher: N) -> EditorMarkdown<R, N>
    where
        N: PictureFetcher,
    {
        EditorMarkdown {
            fetcher,
            folder: self.folder,
            renderer: self.renderer,
        }
    }

    /// The same converter, finding a relative picture path from `folder`.
    #[must_use = "this only builds the value"]
    pub fn with_folder(mut self, folder: &Path) -> Self {
        self.folder = Some(folder.to_path_buf());
        self
    }
    /// The same converter, drawing diagrams with `renderer`.
    #[must_use = "this only builds the value"]
    pub fn with_renderer<N>(self, renderer: N) -> EditorMarkdown<N, F>
    where
        N: DiagramRenderer,
    {
        EditorMarkdown {
            fetcher: self.fetcher,
            folder: self.folder,
            renderer,
        }
    }
}

impl<R, F> Markdown for EditorMarkdown<R, F>
where
    R: DiagramRenderer,
    F: PictureFetcher,
{
    fn read(
        &self,
        docx: &Docx,
        part: &PartName,
        blocks: &[Vec<Element>],
    ) -> Result<Vec<String>, EditError> {
        let mut copy = Docx::from_package(docx.package().duplicate()?, docx.options())?;
        let main = copy.main_document_part().clone();
        let mut tree = copy.package().tree_at(&main)?;
        let Some(body) = tree
            .root
            .children
            .iter()
            .position(|node| matches!(node, Node::Element(element) if is_w(element, "body")))
        else {
            return Err(EditError::Markdown(
                "the main document has no body".to_owned(),
            ));
        };
        let section = match tree.root.children.get(body) {
            Some(Node::Element(element)) => element
                .child_elements()
                .filter(|child| is_w(child, "sectPr"))
                .last()
                .cloned(),
            _ => None,
        };
        let mut read = Vec::new();
        for group in blocks {
            let mut moved = group.clone();
            if part.folded() != main.folded() {
                for element in &mut moved {
                    relate_again(copy.package_mut(), part, &main, element)?;
                }
            }
            if let Some(Node::Element(holder)) = tree.root.children.get_mut(body) {
                holder.children = moved.into_iter().map(Node::Element).collect();
                if let Some(properties) = &section {
                    holder.children.push(Node::Element(properties.clone()));
                }
            }
            let content_type = copy
                .package()
                .content_type(&main)
                .unwrap_or_default()
                .to_owned();
            copy.package_mut().store_tree(
                &main,
                &content_type,
                &tree,
                XmlWriteOptions::default(),
            )?;
            let options = MarkdownOptions {
                embed_images: true,
                ..MarkdownOptions::default()
            };
            let mut exported = to_arky(&copy, copy.options(), "media", options)
                .map_err(|error| conversion_error(&error))?;
            if group.len() > 1 {
                keep_last_item(&mut exported.document);
            }
            let text = writer::write(
                &RawDocument::Valid(exported.document),
                &WriteOptions::default(),
            )
            .map_err(|error| EditError::Markdown(error.to_string()))?;
            read.push(text.trim_end().to_owned());
        }
        Ok(read)
    }

    async fn write<S>(
        &self,
        system: &S,
        docx: &mut Docx,
        markdown: &str,
    ) -> Result<Vec<Element>, EditError>
    where
        S: System + ?Sized,
    {
        let document: Document = match parse(markdown).document {
            RawDocument::Valid(document) => document,
            RawDocument::Invalid(invalid) => Document::new(invalid.body, None),
            _ => Document::new(MarkdownBlock::new(Vec::new()), None),
        };
        let mut files = self.files(system, &document.body).await?;
        let mut source =
            docx_of(&mut files, &document.body).map_err(|error| conversion_error(&error))?;
        map_styles(&mut source, docx)?;
        let mut target = docx.main_document()?;
        let blocks = docx.import_body(&mut target, &source)?;
        Ok(blocks.iter().filter_map(element_of).collect())
    }
}

/// The element a typed block writes, declaring every namespace it uses.
fn element_of(block: &BlockContent) -> Option<Element> {
    let mut body = DocumentBody::default();
    body.content = vec![block.clone()];
    let written = document_body(&body, &mut Scope::default());
    let declarations = written.namespace_declarations.clone();
    written.children.into_iter().find_map(|node| {
        if let Node::Element(mut element) = node {
            for declaration in declarations.iter().rev() {
                if !element
                    .namespace_declarations
                    .iter()
                    .any(|own| own.prefix == declaration.prefix)
                {
                    element
                        .namespace_declarations
                        .insert(0, declaration.clone());
                }
            }
            Some(element)
        } else {
            None
        }
    })
}

/// Whether `element` is `local` in the `w` namespace.
fn is_w(element: &Element, local: &str) -> bool {
    &*element.name.local == local && element.name.namespace == Namespace::from_uri(W)
}

fn keep_last_item(document: &mut Document) {
    let mut section = document.body.sections.last_mut();
    while let Some(current) = section {
        if current.subsections.is_empty() {
            if let Some(Block::List(list)) = current.blocks.last_mut()
                && let Some(kept) = list.items.len().checked_sub(1)
            {
                list.start = list.start.map(|first| first + kept as u64);
                list.items.drain(..kept);
            }
            return;
        }
        section = current.subsections.last_mut();
    }
}

pub fn conversion_error(error: &MarkdownError) -> EditError {
    EditError::Markdown(error.to_string())
}

/// The SVG `renderer` draws of the diagram `source` in `language`.
///
/// # Errors
///
/// [`EditError::Markdown`] naming the diagram when it does not draw.
pub async fn drawn<R>(renderer: &R, language: &str, source: &str) -> Result<Vec<u8>, EditError>
where
    R: DiagramRenderer,
{
    renderer.render(language, source).await.map_err(|error| {
        let first = source.lines().next().unwrap_or_default();
        EditError::Markdown(format!(
            "the {language} block starting `{first}` does not draw: {error}"
        ))
    })
}

/// The bytes `fetcher` gets from the web address `target`.
///
/// # Errors
///
/// [`EditError::Markdown`] naming the address when they cannot be had.
pub async fn fetched<F>(fetcher: &F, target: &str) -> Result<Vec<u8>, EditError>
where
    F: PictureFetcher,
{
    fetcher
        .fetch(target)
        .await
        .map_err(|error| EditError::Markdown(format!("{target}: {error}")))
}

/// Whether the converter draws a code block of `language` as a picture.
pub fn is_diagram(language: &str) -> bool {
    DIAGRAM_LANGUAGES.contains(&language)
}

/// The style of `element`, a `w:style`: its id, its type, its name in lower case, and whether it
/// is a default.
fn style_of(element: &Element) -> Option<(String, String, String, bool)> {
    let id = w_value(element, "styleId")?.to_owned();
    let kind = w_value(element, "type").unwrap_or("paragraph").to_owned();
    let name = element
        .child_elements()
        .find(|child| is_w(child, "name"))
        .and_then(|child| w_value(child, "val"))
        .unwrap_or(&id)
        .to_lowercase();
    let default = matches!(w_value(element, "default"), Some("1" | "true" | "on"));
    Some((id, kind, name, default))
}

/// The styles part `docx`'s main part relates, as a tree.
fn styles_tree(docx: &Docx) -> Result<Option<(PartName, XmlDocument)>, PackageError> {
    let main = docx.main_document_part();
    let part = docx
        .package()
        .related(Some(main))?
        .into_iter()
        .find_map(|related| match related.target {
            Target::Part(name)
                if related.type_uri == RelationshipType::STYLES.transitional
                    || related.type_uri == RelationshipType::STYLES.strict =>
            {
                Some(name)
            }
            Target::Part(_) | Target::External(_) | _ => None,
        });
    part.map(|name| docx.package().tree_at(&name).map(|tree| (name, tree)))
        .transpose()
}

/// Make the styles `source`'s blocks name fit `target`: a style `target` has under the same name
/// is named by `target`'s id, and a default style is named as `target`'s default of its type, or
/// not at all when `target` has none. Every style reference of `source`'s main document, styles
/// and numbering parts changes so.
fn map_styles(source: &mut Docx, target: &Docx) -> Result<(), EditError> {
    let Some((source_part, mut source_styles)) = styles_tree(source)? else {
        return Ok(());
    };
    let target_styles: Vec<(String, String, String, bool)> =
        styles_tree(target)?.map_or_else(Vec::new, |(_, tree)| {
            tree.root
                .child_elements()
                .filter(|child| is_w(child, "style"))
                .filter_map(style_of)
                .collect()
        });
    let mut mapped: BTreeMap<String, Option<String>> = BTreeMap::new();
    for style in source_styles
        .root
        .child_elements()
        .filter(|child| is_w(child, "style"))
    {
        let Some((id, kind, name, default)) = style_of(style) else {
            continue;
        };
        if default {
            let target_default = target_styles
                .iter()
                .find(|(_, other_kind, _, other_default)| *other_default && *other_kind == kind)
                .map(|(other_id, _, _, _)| other_id.clone());
            mapped.insert(id, target_default);
        } else if let Some((other_id, _, _, _)) = target_styles
            .iter()
            .find(|(_, other_kind, other_name, _)| *other_name == name && *other_kind == kind)
        {
            mapped.insert(id, Some(other_id.clone()));
        } else {
            // A style the target lacks is copied by the import.
        }
    }
    if mapped.is_empty() {
        return Ok(());
    }
    let defaults: BTreeSet<String> = mapped.keys().cloned().collect();
    source_styles.root.children.retain(|node| {
        !matches!(node, Node::Element(style) if is_w(style, "style")
            && w_value(style, "styleId").is_some_and(|id| defaults.contains(id)))
    });
    rename_styles(&mut source_styles.root, &mapped);
    let styles_type = source
        .package()
        .content_type(&source_part)
        .unwrap_or_default()
        .to_owned();
    source.package_mut().store_tree(
        &source_part,
        &styles_type,
        &source_styles,
        XmlWriteOptions::default(),
    )?;
    let main = source.main_document_part().clone();
    let mut parts = vec![main.clone()];
    for related in source.package().related(Some(&main))? {
        if let Target::Part(name) = related.target
            && (related.type_uri == RelationshipType::NUMBERING.transitional
                || related.type_uri == RelationshipType::NUMBERING.strict)
        {
            parts.push(name);
        }
    }
    for part in parts {
        let mut tree = source.package().tree_at(&part)?;
        rename_styles(&mut tree.root, &mapped);
        let content_type = source
            .package()
            .content_type(&part)
            .unwrap_or_default()
            .to_owned();
        source
            .package_mut()
            .store_tree(&part, &content_type, &tree, XmlWriteOptions::default())?;
    }
    Ok(())
}

/// Relate from `main` what each relationship attribute of `element` names from `part`.
fn relate_again(
    package: &mut Package,
    part: &PartName,
    main: &PartName,
    element: &mut Element,
) -> Result<(), PackageError> {
    let related = package.related(Some(part))?;
    let namespace = Namespace::from_uri(RELATIONSHIPS);
    let mut stack = vec![element];
    while let Some(current) = stack.pop() {
        for attribute in &mut current.attributes {
            if attribute.name.namespace != namespace {
                continue;
            }
            let Some(found) = related.iter().find(|found| found.id == attribute.value) else {
                continue;
            };
            attribute.value = match &found.target {
                Target::Part(name) => package.relate(Some(main), name, &found.type_uri)?,
                Target::External(uri) => {
                    package.relate_external(Some(main), uri, &found.type_uri)?
                }
                _ => continue,
            };
        }
        for node in &mut current.children {
            if let Node::Element(child) = node {
                stack.push(child);
            }
        }
    }
    Ok(())
}

/// Rename or drop each style reference under `element` that `mapped` names.
fn rename_styles(element: &mut Element, mapped: &BTreeMap<String, Option<String>>) {
    element.children.retain(|node| {
        !matches!(node, Node::Element(child) if is_style_reference(child)
            && w_value(child, "val").is_some_and(|id| matches!(mapped.get(id), Some(None))))
    });
    for node in &mut element.children {
        let Node::Element(child) = node else {
            continue;
        };
        if is_style_reference(child) {
            let renamed = w_value(child, "val").and_then(|id| mapped.get(id).cloned().flatten());
            if let (Some(new_id), Some(attribute)) = (
                renamed,
                child.attributes.iter_mut().find(|attribute| {
                    &*attribute.name.local == "val"
                        && attribute.name.namespace == Namespace::from_uri(W)
                }),
            ) {
                attribute.value = new_id;
            }
        }
        rename_styles(child, mapped);
    }
}

fn is_style_reference(element: &Element) -> bool {
    element.name.namespace == Namespace::from_uri(W)
        && STYLE_REFERENCES.contains(&&*element.name.local)
}

fn w_value<'element>(element: &'element Element, local: &str) -> Option<&'element str> {
    element.attribute(&Namespace::from_uri(W), local)
}
