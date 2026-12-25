//! The markdown converter of `officekit`'s workbook editor: markdown read as rows of cells.

#[cfg(test)]
mod tests;

use alloc::borrow::ToOwned as _;
use alloc::format;
use alloc::vec::Vec;

use arky::parser::ast::{
    Block, Continues, Heading, Inline, Link, LinkInline, MarkdownBlock, Paragraph, RawDocument,
    Section, Table, TableRow,
};
use arky::parser::parse;
use officekit::edit::{EditError, MarkdownCell, MarkdownRow, MarkdownRun, WorkbookMarkdown};

/// The markdown converter for `officekit`'s [`WorkbookEditor`](officekit::edit::WorkbookEditor).
///
/// A table gives a row for each of its own. A heading, a paragraph, a list item, a code block and a
/// block quote each give one cell. Bold, italic and links are kept, and `<br>` is a line break. An
/// HTML block, a thematic break and a picture are refused. It reads no file and fetches nothing.
///
/// ```rust
/// use officekit::edit::{CellPage, CellRange, Form, Page, WorkbookEditor, WorkbookOperation};
/// use officekit::parts::kinds::SpreadsheetKind;
/// use officekit::validation::validator::Validator;
/// use officekit::xlsx::Xlsx;
/// use officekit_markdown::WorkbookCells;
/// use officekit_xml::name::OfficeVersion;
/// use officekit_xml::ready::ready_now;
/// use os_shim::mock::MemorySystem;
///
/// # fn main() -> Result<(), Box<dyn core::error::Error>> {
/// let xlsx = Xlsx::new(SpreadsheetKind::Workbook)?;
/// let mut editor = WorkbookEditor::open(xlsx, Validator::new(OfficeVersion::Microsoft365), false)
///     .with_markdown(WorkbookCells::new());
/// let batch = [WorkbookOperation::SetMarkdown {
///     at: CellRange::parse("Sheet1!A1")?,
///     markdown: "| Region | Total |\n|---|---|\n| **North** | 42 |\n".to_owned(),
/// }];
/// ready_now(editor.apply(&MemorySystem::new(), &batch, false))
///     .map_err(|refused| format!("{refused:?}"))?;
/// let read = editor.read(&CellRange::parse("Sheet1!A2:B2")?, Form::Markdown, Page::new(0, 1))?;
/// let table = "|   | A     | B  |\n|---|-------|----|\n| 2 | North | 42 |\n";
/// assert_eq!(read.page, CellPage::Markdown(table.to_owned()));
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct WorkbookCells;

/// The formatting the nodes around a text give it.
#[derive(Clone, Copy, Default)]
struct Format {
    bold: bool,
    italic: bool,
}

/// A piece of a markdown block, its sections taken apart.
enum Piece<'tree> {
    Block(&'tree Block),
    Heading(&'tree Heading),
}

/// The rows written so far, and the number of the next table.
#[derive(Default)]
struct Rows {
    tables: usize,
    written: Vec<MarkdownRow>,
}

/// One cell as it is written.
#[derive(Default)]
struct Writer {
    cell: MarkdownCell,
    /// Whether a block was written, which the next one goes under.
    is_begun: bool,
}

impl WorkbookCells {
    /// The converter.
    #[must_use = "this only builds the value"]
    pub const fn new() -> Self {
        Self
    }
}

impl WorkbookMarkdown for WorkbookCells {
    fn cells(&self, markdown: &str) -> Result<Vec<MarkdownRow>, EditError> {
        let body = match parse(markdown).document {
            RawDocument::Valid(document) => document.body,
            RawDocument::Invalid(invalid) => invalid.body,
            _ => MarkdownBlock::new(Vec::new()),
        };
        let mut rows = Rows::default();
        for piece in pieces(&body) {
            rows.piece(&piece)?;
        }
        Ok(rows.written)
    }
}

impl Rows {
    /// The row of a list's item, then the rows of the lists and tables it holds.
    fn item(&mut self, body: &MarkdownBlock) -> Result<(), EditError> {
        let mut writer = Writer::default();
        let mut inner = Vec::new();
        for piece in pieces(body) {
            if matches!(piece, Piece::Block(Block::List(_) | Block::Table(_))) {
                inner.push(piece);
            } else {
                writer.piece(&piece)?;
            }
        }
        self.push(writer);
        for piece in inner {
            self.piece(&piece)?;
        }
        Ok(())
    }

    fn piece(&mut self, piece: &Piece<'_>) -> Result<(), EditError> {
        match piece {
            Piece::Block(Block::List(list)) => {
                for item in &list.items {
                    self.item(&item.body)?;
                }
            }
            Piece::Block(Block::Table(table)) => self.table(table)?,
            Piece::Block(_) | Piece::Heading(_) => {
                let mut writer = Writer::default();
                writer.piece(piece)?;
                self.push(writer);
            }
        }
        Ok(())
    }

    /// A row of the one cell `writer` wrote.
    fn push(&mut self, writer: Writer) {
        let mut row = MarkdownRow::default();
        row.cells.push(writer.cell);
        self.written.push(row);
    }

    fn table(&mut self, table: &Table) -> Result<(), EditError> {
        let head = table.head.iter().map(|row| (true, row));
        for (is_header, row) in head.chain(table.rows.iter().map(|row| (false, row))) {
            let mut written = MarkdownRow::default();
            written.cells = cells_of(row)?;
            written.header = is_header;
            written.table = Some(self.tables);
            self.written.push(written);
        }
        self.tables += 1;
        Ok(())
    }
}

impl Writer {
    fn inline(&mut self, inline: &Inline, format: Format) -> Result<(), EditError> {
        match inline {
            Inline::Code(code) => self.text(&code.value, format),
            Inline::Emphasis(emphasis) => {
                self.inlines(&emphasis.children, format.italic())?;
            }
            Inline::Html(html) => self.tag(&html.value, format),
            Inline::Image(_) => return Err(no_cell("a picture")),
            Inline::LineBreak(_) => self.text("\n", format),
            Inline::Link(link) => self.link(link, format)?,
            Inline::Strong(strong) => self.inlines(&strong.children, format.bold())?,
            Inline::Text(text) => self.text(&text.value, format),
            _ => {}
        }
        Ok(())
    }

    fn inlines(&mut self, inlines: &[Inline], format: Format) -> Result<(), EditError> {
        for inline in inlines {
            self.inline(inline, format)?;
        }
        Ok(())
    }

    /// How many bytes of text the cell holds.
    fn length(&self) -> usize {
        self.cell.runs.iter().map(|run| run.text.len()).sum()
    }

    /// The text of `link`, its target when it shows none, and the cell's link.
    fn link(&mut self, link: &Link, format: Format) -> Result<(), EditError> {
        if matches!(link.target.as_str(), "" | "#") {
            return Err(EditError::Markdown("a link has no target".to_owned()));
        }
        match &self.cell.link {
            Some(held) if *held != link.target => {
                return Err(EditError::Markdown(format!(
                    "a cell holds one link, and this one has two: {held} and {}",
                    link.target
                )));
            }
            Some(_) => {}
            None => self.cell.link = Some(link.target.clone()),
        }
        let before = self.length();
        self.link_inlines(&link.children, format)?;
        if self.length() == before && link.continues == Continues::Neither {
            self.text(&link.target, format);
        }
        Ok(())
    }

    fn link_inlines(&mut self, inlines: &[LinkInline], format: Format) -> Result<(), EditError> {
        for inline in inlines {
            match inline {
                LinkInline::Code(code) => self.text(&code.value, format),
                LinkInline::Emphasis(emphasis) => {
                    self.link_inlines(&emphasis.children, format.italic())?;
                }
                LinkInline::Html(html) => self.tag(&html.value, format),
                LinkInline::Image(_) => return Err(no_cell("a picture")),
                LinkInline::LineBreak(_) => self.text("\n", format),
                LinkInline::Strong(strong) => {
                    self.link_inlines(&strong.children, format.bold())?;
                }
                LinkInline::Text(text) => self.text(&text.value, format),
                _ => {}
            }
        }
        Ok(())
    }

    /// The lines of `paragraph`, a space between two that no line break parts.
    fn paragraph(&mut self, paragraph: &Paragraph) -> Result<(), EditError> {
        for (index, line) in paragraph.lines.iter().enumerate() {
            let is_parted = self
                .cell
                .runs
                .last()
                .is_some_and(|run| run.text.ends_with('\n'));
            if index > 0 && !is_parted {
                self.text(" ", Format::default());
            }
            self.inlines(&line.children, Format::default())?;
        }
        Ok(())
    }

    /// `piece` under what the cell holds, a list's items and a block quote's lines each on a line.
    fn piece(&mut self, piece: &Piece<'_>) -> Result<(), EditError> {
        if let Piece::Block(Block::List(list)) = piece {
            for item in &list.items {
                for inner in pieces(&item.body) {
                    self.piece(&inner)?;
                }
            }
            return Ok(());
        }
        if self.is_begun {
            self.text("\n", Format::default());
        }
        self.is_begun = true;
        match piece {
            Piece::Block(Block::BlockQuote(quote)) => self.text(&quote.value, Format::default()),
            Piece::Block(Block::CodeBlock(code)) => self.text(&code.value, Format::default()),
            Piece::Block(Block::Html(html)) if is_break(&html.value) => {
                self.text("\n", Format::default());
            }
            Piece::Block(Block::Html(_)) => return Err(no_cell("an HTML block")),
            Piece::Block(Block::Paragraph(paragraph)) => self.paragraph(paragraph)?,
            Piece::Block(Block::Table(_)) => return Err(no_cell("a table inside a cell")),
            Piece::Block(Block::ThematicBreak(_)) => return Err(no_cell("a thematic break")),
            Piece::Block(_) => return Err(no_cell("a block of this kind")),
            Piece::Heading(heading) => self.inlines(&heading.children, Format::default())?,
        }
        Ok(())
    }

    /// The line break the inline tag `value` is; any other tag is dropped.
    fn tag(&mut self, value: &str, format: Format) {
        if is_break(value) {
            self.text("\n", format);
        }
    }

    /// `value` in `format`, joined to the text before it of the same format.
    fn text(&mut self, value: &str, format: Format) {
        if value.is_empty() {
            return;
        }
        if let Some(last) = self.cell.runs.last_mut()
            && (last.bold, last.italic) == (format.bold, format.italic)
        {
            last.text.push_str(value);
            return;
        }
        let mut run = MarkdownRun::default();
        run.bold = format.bold;
        run.italic = format.italic;
        run.text.push_str(value);
        self.cell.runs.push(run);
    }
}

impl Format {
    const fn bold(self) -> Self {
        Self { bold: true, ..self }
    }

    const fn italic(self) -> Self {
        Self {
            italic: true,
            ..self
        }
    }
}

fn cells_of(row: &TableRow) -> Result<Vec<MarkdownCell>, EditError> {
    row.cells
        .iter()
        .map(|cell| {
            let mut writer = Writer::default();
            for piece in pieces(&cell.body) {
                writer.piece(&piece)?;
            }
            Ok(writer.cell)
        })
        .collect()
}

/// Whether the HTML `value` is one `<br>` tag.
fn is_break(value: &str) -> bool {
    let tag = value.trim().to_ascii_lowercase();
    tag.strip_prefix("<br")
        .and_then(|rest| rest.strip_suffix('>'))
        .is_some_and(|inside| matches!(inside.trim(), "" | "/"))
}

fn no_cell(what: &str) -> EditError {
    EditError::Markdown(format!("{what} has no cell to go to"))
}

/// The headings and blocks of `body`, in the order they are written.
fn pieces(body: &MarkdownBlock) -> Vec<Piece<'_>> {
    fn gather<'tree>(sections: &'tree [Section], found: &mut Vec<Piece<'tree>>) {
        for section in sections {
            found.extend(section.heading.as_ref().map(Piece::Heading));
            found.extend(section.blocks.iter().map(Piece::Block));
            gather(&section.subsections, found);
        }
    }
    let mut found = Vec::new();
    gather(&body.sections, &mut found);
    found
}
