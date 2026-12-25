//! The markdown converter of `officekit`'s presentation editor: a shape's text, a table or a
//! picture read as markdown, markdown written as a shape's paragraphs, and a picture added to a
//! slide.

#[cfg(test)]
mod tests;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use core::{future, iter};
use std::path::{Path, PathBuf};

use arky::parser::ast::{
    Alignment, Block, Continues, Document, Inline, Item, Line, LinkInline, List, MarkdownBlock,
    Paragraph, RawDocument, Section, Table, TableCell, TableFormat, TableRow,
};
use arky::parser::parse;
use arky::writer::{self, WriteOptions};
use officekit::edit::{AddedPicture, EditError, PresentationMarkdown};
use officekit::pptx::Pptx;
use officekit_xml::conformance::ConformanceClass;
use officekit_xml::element::{Attribute, Element, NamespaceDeclaration, Node};
use officekit_xml::name::{Namespace, QName};
use officekit_xml::packaging::image::Image;
use officekit_xml::packaging::package::Package;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelationshipType, Target};
use os_shim::System;

use super::editor::{
    DiagramRenderer, NoFetcher, NoRenderer, PictureFetcher, conversion_error, drawn, fetched,
    is_diagram,
};
use super::from_word::{
    Drawing, Links, Marks, Parts, Piece, attribute, descendant, is_named, lines,
};
use super::picture::{self, Files, Picture};
use super::to_word::{self, element, ends_in_break};

const DRAWING: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

/// The deepest level of a paragraph, from 0.
const DEEPEST_LEVEL: usize = 8;

/// The line that opens the source of a diagram.
const DIAGRAM_FENCE: &str = "```mermaid";

const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// The markdown converter for `officekit`'s
/// [`PresentationEditor`](officekit::edit::PresentationEditor).
///
/// It writes paragraphs, lists, bold, italic and links; a heading, a table, a code block, a block
/// quote, a thematic break, an HTML block, a picture and a diagram are refused in a shape's text.
/// It reads a shape's text with its lists, a table with its first row as the header, and a picture
/// as a data URI. A picture to add comes from a file, found from [`folder`](Self::with_folder), a
/// data URI, a web address through the fetcher, or a `mermaid` block the renderer draws.
///
/// ```rust
/// use officekit::edit::{EditError, Form, Page, PresentationEditor, PresentationOperation, SlideRef};
/// use officekit::parts::kinds::PresentationKind;
/// use officekit::pptx::Pptx;
/// use officekit::validation::validator::Validator;
/// use officekit_markdown::PresentationText;
/// use officekit_xml::name::OfficeVersion;
/// use officekit_xml::ready::ready_now;
/// use os_shim::mock::MemorySystem;
///
/// # fn main() -> Result<(), Box<dyn core::error::Error>> {
/// let pptx = Pptx::new(PresentationKind::Presentation)?;
/// let mut editor =
///     PresentationEditor::open(pptx, Validator::new(OfficeVersion::Microsoft365), false)
///         .with_markdown(PresentationText::new());
/// let batch = [PresentationOperation::SetNotes {
///     markdown: "Keep it **short**.".to_owned(),
///     slide: 1,
/// }];
/// let refused = ready_now(editor.apply(&MemorySystem::new(), &batch, false)).unwrap_err();
/// assert!(matches!(
///     refused.operation,
///     Some((0, EditError::Slide { count: 0, number: 1 }))
/// ));
/// assert!(editor.read(SlideRef::All, Form::Markdown, Page::new(0, 10))?.blocks.is_empty());
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct PresentationText<R = NoRenderer, F = NoFetcher> {
    fetcher: F,
    folder: Option<PathBuf>,
    renderer: R,
}

/// The formatting the inline nodes around a stretch of text give it.
#[derive(Clone, Default, PartialEq, Eq)]
struct Format {
    bold: bool,
    italic: bool,
    link: Option<Relation>,
}

/// A link related from the part: its relationship's id and its title.
#[derive(Clone, PartialEq, Eq)]
struct Relation {
    id: String,
    title: Option<String>,
}

/// What a paragraph holds, in order.
enum Written {
    Break(Format),
    Text(Format, String),
}

/// The paragraphs written so far, and what the walk keeps from one block to the next.
struct Writer<'package> {
    /// The bullet of the next paragraph, the first of a list item.
    bullet: Option<Element>,
    class: ConformanceClass,
    /// The depth of the list item whose blocks are being written.
    item: Option<usize>,
    /// The link that goes on into the next line.
    link: Option<Relation>,
    package: &'package mut Package,
    paragraphs: Vec<Element>,
    part: &'package PartName,
    /// What the paragraph being written holds so far.
    written: Vec<Written>,
}

/// What a paragraph shows before its text: a bullet when `number` is `None`, else a number of the
/// scheme, counted from the first.
#[derive(Clone, Default, PartialEq, Eq)]
struct Mark {
    number: Option<(String, u64)>,
}

/// A list still open, and the blocks of each of its items.
struct OpenList {
    items: Vec<Vec<Block>>,
    mark: Mark,
}

/// The blocks of one shape or table cell as they are built, and the lists open, one per level.
#[derive(Default)]
struct Blocks {
    done: Vec<Block>,
    open: Vec<OpenList>,
}

/// Reads the shapes of one part.
struct Reader<'package> {
    /// The addresses of the part's external relationships, by id.
    addresses: BTreeMap<String, String>,
    parts: Parts<'package>,
}

impl PresentationText {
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

impl<R, F> PresentationText<R, F>
where
    R: DiagramRenderer,
    F: PictureFetcher,
{
    /// The bytes of the picture `source` names, and the target they are kept under.
    async fn files<S>(&self, system: &S, source: &str) -> Result<(Files, String), EditError>
    where
        S: System + ?Sized,
    {
        if let Some((language, code)) = diagram(source) {
            let key = to_word::diagram_key(&language, &code);
            let bytes = drawn(&self.renderer, &language, &code).await?;
            return Ok((Files::from([(key.clone(), Ok(bytes))]), key));
        }
        let files = if picture::is_web_address(source) {
            let bytes = fetched(&self.fetcher, source).await?;
            Files::from([(source.to_owned(), Ok(bytes))])
        } else {
            let targets = BTreeSet::from([source.to_owned()]);
            picture::files(system, self.folder.as_deref(), targets).await
        };
        Ok((files, source.to_owned()))
    }

    /// The same converter, fetching web pictures with `fetcher`.
    #[must_use = "this only builds the value"]
    pub fn with_fetcher<N>(self, fetcher: N) -> PresentationText<R, N>
    where
        N: PictureFetcher,
    {
        PresentationText {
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
    pub fn with_renderer<N>(self, renderer: N) -> PresentationText<N, F>
    where
        N: DiagramRenderer,
    {
        PresentationText {
            fetcher: self.fetcher,
            folder: self.folder,
            renderer,
        }
    }
}

impl<R, F> PresentationMarkdown for PresentationText<R, F>
where
    R: DiagramRenderer,
    F: PictureFetcher,
{
    async fn picture<S>(
        &self,
        system: &S,
        pptx: &mut Pptx,
        part: &PartName,
        source: &str,
    ) -> Result<AddedPicture, EditError>
    where
        S: System + ?Sized,
    {
        let (mut files, target) = self.files(system, source).await?;
        let read = picture::read(&mut files, &target).map_err(|error| conversion_error(&error))?;
        let Picture::Stored {
            shown,
            size: Some(size),
            svg,
        } = read
        else {
            return Err(EditError::Markdown(format!(
                "{target}: the picture's size in pixels cannot be read"
            )));
        };
        let class = pptx.conformance_class();
        let relationship = add_image(pptx.package_mut(), class, part, &shown)?;
        let vector = svg
            .map(|image| add_image(pptx.package_mut(), class, part, &image))
            .transpose()?;
        Ok(AddedPicture::new(relationship, vector, size))
    }

    fn read(
        &self,
        pptx: &Pptx,
        part: &PartName,
        shapes: &[Element],
    ) -> Result<Vec<String>, EditError> {
        let package = pptx.package();
        let addresses = package
            .relationships_of(Some(part))
            .into_iter()
            .filter_map(|related| {
                let found = related.ok()?;
                if let Target::External(address) = found.target {
                    Some((found.id, address))
                } else {
                    None
                }
            })
            .collect();
        let mut reader = Reader {
            addresses,
            parts: Parts::read(package, part, "", true)?,
        };
        shapes.iter().map(|shape| reader.shape(shape)).collect()
    }

    fn write<S>(
        &self,
        _: &S,
        pptx: &mut Pptx,
        part: &PartName,
        markdown: &str,
    ) -> impl Future<Output = Result<Vec<Element>, EditError>> + Send
    where
        S: System + ?Sized,
    {
        future::ready(paragraphs(pptx, part, markdown))
    }
}

impl Format {
    /// The `a:rPr` that says this formatting, `None` when there is none.
    fn properties(&self) -> Option<Element> {
        if *self == Self::default() {
            return None;
        }
        let mut attributes = Vec::new();
        if self.bold {
            attributes.push(("b", "1"));
        }
        if self.italic {
            attributes.push(("i", "1"));
        }
        let link = self.link.as_ref().map(|relation| {
            let title = relation.title.as_deref().map(|text| ("tooltip", text));
            let tooltip: Vec<(&str, &str)> = title.into_iter().collect();
            let mut click = element(DRAWING, "a", "hlinkClick", &tooltip, Vec::new());
            click.attributes.insert(
                0,
                Attribute::new(
                    QName::prefixed("r", "id", RELATIONSHIPS),
                    relation.id.clone(),
                ),
            );
            click
        });
        Some(element(
            DRAWING,
            "a",
            "rPr",
            &attributes,
            link.into_iter().collect(),
        ))
    }
}

impl Written {
    /// The `a:r` or `a:br` it is.
    fn element(&self) -> Element {
        match self {
            Self::Break(format) => {
                let unlinked = Format {
                    link: None,
                    ..format.clone()
                };
                let children = unlinked.properties().into_iter().collect();
                element(DRAWING, "a", "br", &[], children)
            }
            Self::Text(format, text) => {
                let mut content = element(DRAWING, "a", "t", &[], Vec::new());
                content.children.push(Node::Text(text.clone()));
                let children = format.properties().into_iter().chain([content]).collect();
                element(DRAWING, "a", "r", &[], children)
            }
        }
    }
}

impl Writer<'_> {
    fn block(&mut self, block: &Block) -> Result<(), EditError> {
        match block {
            Block::BlockQuote(_) => Err(no_form("a block quote")),
            Block::CodeBlock(code) if code.language.as_deref().is_some_and(is_diagram) => {
                Err(no_picture("a diagram"))
            }
            Block::CodeBlock(_) => Err(no_form("a code block")),
            Block::Html(_) => Err(no_form("an HTML block")),
            Block::List(list) => self.list(list),
            Block::Paragraph(paragraph) => self.paragraph(paragraph),
            Block::Table(_) => Err(no_form("a table")),
            Block::ThematicBreak(_) => Err(no_form("a thematic break")),
            _ => Err(no_form("a block of an unknown kind")),
        }
    }

    fn inline(&mut self, inline: &Inline, format: &Format) -> Result<(), EditError> {
        match inline {
            Inline::Code(code) => self.text(&code.value, format),
            Inline::Emphasis(emphasis) => self.inlines(
                &emphasis.children,
                &Format {
                    italic: true,
                    ..format.clone()
                },
            )?,
            Inline::Image(_) => return Err(no_picture("a picture")),
            Inline::LineBreak(_) => self.written.push(Written::Break(format.clone())),
            Inline::Link(link) => {
                let goes_on = matches!(link.continues, Continues::Previous | Continues::Both);
                let relation = match self.link.take() {
                    Some(open) if goes_on => open,
                    _ => self.relate(&link.target, link.title.clone())?,
                };
                let linked = Format {
                    link: Some(relation.clone()),
                    ..format.clone()
                };
                if link.children.is_empty() {
                    self.text(&link.target, &linked);
                }
                for child in &link.children {
                    self.link_inline(child, &linked)?;
                }
                if matches!(link.continues, Continues::Next | Continues::Both) {
                    self.link = Some(relation);
                }
            }
            Inline::Strong(strong) => self.inlines(
                &strong.children,
                &Format {
                    bold: true,
                    ..format.clone()
                },
            )?,
            Inline::Text(text) => self.text(&text.value, format),
            Inline::Html(_) | _ => {}
        }
        Ok(())
    }

    fn inlines(&mut self, inlines: &[Inline], format: &Format) -> Result<(), EditError> {
        inlines
            .iter()
            .try_for_each(|inline| self.inline(inline, format))
    }

    fn link_inline(&mut self, inline: &LinkInline, format: &Format) -> Result<(), EditError> {
        let (children, inner) = match inline {
            LinkInline::Code(code) => {
                self.text(&code.value, format);
                return Ok(());
            }
            LinkInline::Emphasis(emphasis) => (
                &emphasis.children,
                Format {
                    italic: true,
                    ..format.clone()
                },
            ),
            LinkInline::Image(_) => return Err(no_picture("a picture")),
            LinkInline::LineBreak(_) => {
                self.written.push(Written::Break(format.clone()));
                return Ok(());
            }
            LinkInline::Strong(strong) => (
                &strong.children,
                Format {
                    bold: true,
                    ..format.clone()
                },
            ),
            LinkInline::Text(text) => {
                self.text(&text.value, format);
                return Ok(());
            }
            LinkInline::Html(_) | _ => return Ok(()),
        };
        children
            .iter()
            .try_for_each(|child| self.link_inline(child, &inner))
    }

    /// A list one level deeper than the item it is in. An item that holds nothing gives an empty
    /// paragraph, and one that opens with a list gives only that list's.
    fn list(&mut self, list: &List) -> Result<(), EditError> {
        let depth = self.item.map_or(0, |outer| outer + 1);
        let outer = self.item.replace(depth);
        for item in &list.items {
            let holds_nothing = item
                .body
                .sections
                .iter()
                .all(|section| section.heading.is_none() && section.blocks.is_empty());
            let opens_with_list = item
                .body
                .sections
                .first()
                .is_some_and(|section| matches!(section.blocks.first(), Some(Block::List(_))));
            self.bullet = (!opens_with_list).then(|| bullet(list.start));
            if holds_nothing {
                self.push();
            }
            self.markdown_block(&item.body)?;
        }
        self.item = outer;
        Ok(())
    }

    fn markdown_block(&mut self, block: &MarkdownBlock) -> Result<(), EditError> {
        for section in &block.sections {
            if section.heading.is_some() || !section.subsections.is_empty() {
                return Err(no_form("a heading"));
            }
            for inner in &section.blocks {
                self.block(inner)?;
            }
        }
        Ok(())
    }

    /// One paragraph of `paragraph`'s lines, each after the one before and a space, or no space
    /// when the one before ends in a hard line break.
    fn paragraph(&mut self, paragraph: &Paragraph) -> Result<(), EditError> {
        let mut previous: Option<&Line> = None;
        for line in &paragraph.lines {
            if previous.is_some_and(|before| !ends_in_break(&before.children)) {
                let format = Format {
                    link: self.link.clone(),
                    ..Format::default()
                };
                self.text(" ", &format);
            }
            self.inlines(&line.children, &Format::default())?;
            previous = Some(line);
        }
        self.link = None;
        self.push();
        Ok(())
    }

    /// Add the `a:p` of what is written so far, with the level and the bullet of the list item it
    /// is in.
    fn push(&mut self) {
        let mut children = Vec::new();
        let bullet = self.bullet.take();
        if let Some(depth) = self.item {
            let level = depth.min(DEEPEST_LEVEL).to_string();
            children.push(element(
                DRAWING,
                "a",
                "pPr",
                &[("lvl", &level)],
                bullet.into_iter().collect(),
            ));
        }
        let is_linked = self
            .written
            .iter()
            .any(|piece| matches!(piece, Written::Text(format, _) if format.link.is_some()));
        children.extend(self.written.drain(..).map(|piece| piece.element()));
        let mut paragraph = element(DRAWING, "a", "p", &[], children);
        let link = is_linked.then_some(("r", RELATIONSHIPS));
        for (prefix, uri) in iter::once(("a", DRAWING)).chain(link) {
            paragraph
                .namespace_declarations
                .push(NamespaceDeclaration::new(
                    prefix.to_owned(),
                    Namespace::from_uri(uri).uri(self.class).to_owned(),
                ));
        }
        self.paragraphs.push(paragraph);
    }

    fn relate(&mut self, target: &str, title: Option<String>) -> Result<Relation, EditError> {
        let id = self.package.relate_external(
            Some(self.part),
            target,
            RelationshipType::HYPERLINK.in_class(self.class),
        )?;
        Ok(Relation { id, title })
    }

    /// `value` in `format`, joined to the text before it of the same format; a line ending in it
    /// is a line break.
    fn text(&mut self, value: &str, format: &Format) {
        for (row, raw) in value.split('\n').enumerate() {
            if row > 0 {
                self.written.push(Written::Break(format.clone()));
            }
            let line = raw.strip_suffix('\r').unwrap_or(raw);
            if line.is_empty() {
                continue;
            }
            if let Some(Written::Text(before, last)) = self.written.last_mut()
                && before == format
            {
                last.push_str(line);
            } else {
                self.written
                    .push(Written::Text(format.clone(), line.to_owned()));
            }
        }
    }
}

impl Blocks {
    /// Close the lists open past the first `keep`, each into the last item of the one before it.
    fn close(&mut self, keep: usize) {
        while self.open.len() > keep {
            let Some(list) = self.open.pop() else {
                return;
            };
            let items = list
                .items
                .into_iter()
                .map(|blocks| Item::new(section_of(blocks)))
                .collect();
            let block = Block::List(List::new(
                items,
                false,
                list.mark.number.map(|(_, first)| first),
            ));
            self.open
                .last_mut()
                .and_then(|outer| outer.items.last_mut())
                .unwrap_or(&mut self.done)
                .push(block);
        }
    }

    fn finish(mut self) -> MarkdownBlock {
        self.close(0);
        section_of(self.done)
    }

    /// `block` as an item of a list of `mark` at `level`; a level above it with no list open gets
    /// one with an item that holds only the deeper list.
    fn item(&mut self, level: usize, mark: Mark, block: Block) {
        self.close(level + 1);
        if self.open.get(level).is_some_and(|list| list.mark != mark) {
            self.close(level);
        }
        while self.open.len() < level {
            self.open.push(OpenList {
                items: alloc::vec![Vec::new()],
                mark: Mark::default(),
            });
        }
        if self.open.len() == level {
            self.open.push(OpenList {
                items: Vec::new(),
                mark,
            });
        }
        if let Some(list) = self.open.last_mut() {
            list.items.push(alloc::vec![block]);
        }
    }
}

impl Reader<'_> {
    /// The blocks of the paragraphs of `body`, a `p:txBody` or `a:txBody`; a paragraph with no text
    /// gives none.
    fn blocks(&self, body: &Element) -> MarkdownBlock {
        let mut blocks = Blocks::default();
        for paragraph in children(body, "p") {
            let shown = self.lines(paragraph);
            if shown.is_empty() {
                continue;
            }
            let block = Block::Paragraph(Paragraph::new(shown));
            if let Some((level, mark)) = list_mark(paragraph) {
                blocks.item(level, mark, block);
            } else {
                blocks.close(0);
                blocks.done.push(block);
            }
        }
        blocks.finish()
    }

    /// The lines of the `a:p` `paragraph`, none when it holds only white space.
    fn lines(&self, paragraph: &Element) -> Vec<Line> {
        let mut links = Links::default();
        let mut pieces = Vec::new();
        let mut is_blank = true;
        for child in paragraph.child_elements() {
            if is_named(child, "a", "br") {
                pieces.push(Piece::Break);
            } else if is_named(child, "a", "r") || is_named(child, "a", "fld") {
                let text = text_of(child);
                is_blank &= text.trim().is_empty();
                pieces.push(Piece::Text(self.marks(child, &mut links), text));
            } else {
                // The paragraph's properties, or content with no text.
            }
        }
        if is_blank {
            return Vec::new();
        }
        lines(pieces, &links)
    }

    /// Whether the run or field `run` is bold or italic, and the web address it links to.
    fn marks(&self, run: &Element, links: &mut Links) -> Marks {
        let Some(properties) = children(run, "rPr").next() else {
            return Marks::default();
        };
        let is_set = |local: &str| {
            properties
                .attribute(&Namespace::None, local)
                .is_some_and(|value| matches!(value, "1" | "true" | "on"))
        };
        let link = children(properties, "hlinkClick").next().and_then(|click| {
            let address = self.addresses.get(&attribute(click, "r", "id")?)?;
            let title = click.attribute(&Namespace::None, "tooltip");
            Some(links.index(address.clone(), title.map(str::to_owned)))
        });
        Marks {
            bold: is_set("b"),
            code: false,
            italic: is_set("i"),
            link,
        }
    }

    /// The `p:pic` `shape` as a paragraph of one image, its data a data URI.
    fn picture(&mut self, shape: &Element) -> Result<MarkdownBlock, EditError> {
        let Some(blip) = descendant(shape, "a", "blip") else {
            return Ok(section_of(Vec::new()));
        };
        let properties = descendant(shape, "p", "cNvPr");
        let text = |local: &str| {
            properties
                .and_then(|found| found.attribute(&Namespace::None, local))
                .filter(|value| !value.is_empty())
                .map(str::to_owned)
        };
        let image = self.parts.picture(Drawing {
            alt: text("descr").unwrap_or_default(),
            embed: attribute(blip, "r", "embed"),
            link: attribute(blip, "r", "link"),
            svg: descendant(blip, "asvg", "svgBlip").and_then(|svg| attribute(svg, "r", "embed")),
            title: text("title"),
        })?;
        Ok(section_of(
            image
                .map(|found| {
                    let line = Line::new(alloc::vec![Inline::Image(found)]);
                    Block::Paragraph(Paragraph::new(alloc::vec![line]))
                })
                .into_iter()
                .collect(),
        ))
    }

    /// The `p:sp`, `p:pic` or `p:graphicFrame` `shape` as markdown, empty when it has none.
    fn shape(&mut self, shape: &Element) -> Result<String, EditError> {
        let block = if is_named(shape, "p", "pic") {
            self.picture(shape)?
        } else if let Some(table) = descendant(shape, "a", "tbl") {
            section_of(alloc::vec![self.table(table)])
        } else {
            shape
                .child_elements()
                .find(|child| is_named(child, "p", "txBody"))
                .map_or_else(|| MarkdownBlock::new(Vec::new()), |body| self.blocks(body))
        };
        let text = writer::write(
            &RawDocument::Valid(Document::new(block, None)),
            &WriteOptions::default(),
        )
        .map_err(|error| EditError::Markdown(error.to_string()))?;
        Ok(text.trim_end().to_owned())
    }

    /// The `a:tbl` `table`, its first row the header; a cell a merge covers is empty.
    fn table(&self, table: &Element) -> Block {
        let mut rows = children(table, "tr").map(|row| {
            let cells =
                children(row, "tc")
                    .map(|cell| {
                        let is_covered = ["hMerge", "vMerge"].iter().any(|local| {
                            matches!(
                                cell.attribute(&Namespace::None, local),
                                Some("1" | "true" | "on")
                            )
                        });
                        let body = children(cell, "txBody").next().filter(|_| !is_covered);
                        TableCell::new(body.map_or_else(
                            || MarkdownBlock::new(Vec::new()),
                            |held| self.blocks(held),
                        ))
                    })
                    .collect();
            TableRow::new(cells)
        });
        let head: Vec<TableRow> = rows.next().into_iter().collect();
        let width = head.first().map_or(0, |row| row.cells.len());
        Block::Table(Table::new(
            TableFormat::Pipe,
            alloc::vec![Alignment::Default; width],
            head,
            rows.collect(),
        ))
    }
}

/// Store `image` as the next `/ppt/media/image{n}`, related from `part`; the relationship's id.
fn add_image(
    package: &mut Package,
    class: ConformanceClass,
    part: &PartName,
    image: &Image,
) -> Result<String, EditError> {
    let template = format!("/ppt/media/image{{}}.{}", image.format().extension());
    let (_, id) = package.add_part(
        Some(part),
        RelationshipType::IMAGE.in_class(class),
        image.content_type(),
        &template,
        image.bytes(),
    )?;
    Ok(id)
}

/// The body of the document `markdown` gives.
fn body_of(markdown: &str) -> MarkdownBlock {
    match parse(markdown).document {
        RawDocument::Valid(document) => document.body,
        RawDocument::Invalid(invalid) => invalid.body,
        _ => MarkdownBlock::new(Vec::new()),
    }
}

/// The bullet of an item of a list: a number when the list starts at `start`.
fn bullet(start: Option<u64>) -> Element {
    let Some(first) = start else {
        return element(DRAWING, "a", "buChar", &[("char", "\u{2022}")], Vec::new());
    };
    let number = first.to_string();
    let mut attributes = alloc::vec![("type", "arabicPeriod")];
    if first > 1 {
        attributes.push(("startAt", &number));
    }
    element(DRAWING, "a", "buAutoNum", &attributes, Vec::new())
}

/// The `a:` children `local` of `holder`.
fn children<'tree>(holder: &'tree Element, local: &str) -> impl Iterator<Item = &'tree Element> {
    holder
        .child_elements()
        .filter(move |child| is_named(child, "a", local))
}

/// The language and the source of the diagram `source` is; `None` when it names a picture.
fn diagram(source: &str) -> Option<(String, String)> {
    let text = source.trim_start();
    if text.lines().next()?.trim_end() != DIAGRAM_FENCE {
        return None;
    }
    let body = body_of(text);
    if let Some(Block::CodeBlock(code)) = body.sections.first()?.blocks.first() {
        Some((code.language.clone()?, code.value.clone()))
    } else {
        None
    }
}

/// The level of the list item the `a:p` `paragraph` is, and what it shows before its text; `None`
/// when it shows neither a bullet nor a number.
fn list_mark(paragraph: &Element) -> Option<(usize, Mark)> {
    let properties = children(paragraph, "pPr").next()?;
    let value = |element: &Element, local: &str| {
        element
            .attribute(&Namespace::None, local)
            .map(str::to_owned)
    };
    let mark = if let Some(numbered) = children(properties, "buAutoNum").next() {
        let first = value(numbered, "startAt").and_then(|start| start.parse().ok());
        Mark {
            number: Some((
                value(numbered, "type").unwrap_or_default(),
                first.unwrap_or(1),
            )),
        }
    } else {
        ["buChar", "buBlip"]
            .iter()
            .find_map(|local| children(properties, local).next())?;
        Mark::default()
    };
    let level = value(properties, "lvl")
        .and_then(|written| written.parse::<usize>().ok())
        .unwrap_or(0);
    Some((level.min(DEEPEST_LEVEL), mark))
}

fn no_form(block: &str) -> EditError {
    EditError::Markdown(format!("the text of a shape cannot hold {block}"))
}

fn no_picture(what: &str) -> EditError {
    EditError::Markdown(format!(
        "the text of a shape cannot hold {what}; `add_picture` places one on the slide"
    ))
}

/// The `a:p` elements `markdown` gives, its links related from `part`.
fn paragraphs(pptx: &mut Pptx, part: &PartName, markdown: &str) -> Result<Vec<Element>, EditError> {
    let mut writer = Writer {
        bullet: None,
        class: pptx.conformance_class(),
        item: None,
        link: None,
        package: pptx.package_mut(),
        paragraphs: Vec::new(),
        part,
        written: Vec::new(),
    };
    writer.markdown_block(&body_of(markdown))?;
    Ok(writer.paragraphs)
}

/// A markdown block of one section with no heading, or of none for no blocks: arky writes a
/// section with neither as an empty heading.
fn section_of(blocks: Vec<Block>) -> MarkdownBlock {
    if blocks.is_empty() {
        return MarkdownBlock::new(Vec::new());
    }
    MarkdownBlock::new(alloc::vec![Section::new(None, blocks, Vec::new())])
}

/// The text of the `a:t` of `run`, each line ending in it a space.
fn text_of(run: &Element) -> String {
    children(run, "t")
        .flat_map(|text| &text.children)
        .filter_map(|node| {
            if let Node::Text(text) | Node::CData(text) = node {
                Some(text.replace("\r\n", " ").replace(['\r', '\n'], " "))
            } else {
                None
            }
        })
        .collect()
}
