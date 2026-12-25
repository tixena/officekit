//! Command handlers: one `cmd_*` function per subcommand.

use core::iter;
use core::result;
use std::io::{self, Read, Write};
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use arky::parser::ast::RawDocument;
use arky::writer::{self, WriteOptions};
use officekit_xml::ready::ready_now;
use os_shim::System;
use os_shim::bucket::Condition;
use serde_json::{Value, json};

#[cfg(feature = "binary-format")]
use officekit::binary;
use officekit::folder::{self, DownOptions, UpOptions};
use officekit::office_file::OfficeFile;
use officekit::validation::fix::Validation;
use officekit::validation::validator::Validator;
use officekit_markdown::{DocxMarkdown as _, MarkdownOptions, OfficeFileMarkdown as _};
use officekit_xml::name::OfficeVersion;
use officekit_xml::packaging::package::OpenOptions;
use officekit_xml::packaging::package::Package;
use officekit_xml::packaging::part_name::PartName;

use officekit::edit::{
    Address, Applied, CellMatch, CellRange, CommentEntry, DrawnKind, Editor, Form as BlockRead,
    Match, Operation, OutlineEntry, OutlineKind, Page, PresentationEditor, PresentationOperation,
    Query, Refused, SectionEntry, SlideComment, SlideCommentKind, SlideEntry, SlideMatch, SlideRef,
    WorkbookComment, WorkbookCommentKind, WorkbookEditor, WorkbookOperation, WorkbookOutline,
};
use officekit_markdown::{EditorMarkdown, PresentationText, WorkbookCells};

use crate::cli::{
    BlockForm, CatArgs, DownArgs, EditArgs, EditorArgs, Form, FormatArgs, GetArgs, PartsArgs,
    ReadArgs, SaveArgs, SearchArgs, UpArgs, ValidateArgs,
};
use crate::diagram::Mermaid;
use crate::dispatch::{EXIT_ERROR, EXIT_OK};

#[cfg(test)]
mod tests;

/// What `edit` answers when the batch is refused.
const EXIT_REFUSED: u8 = 1;

/// The forms the second argument of `read` takes.
const FORMS: &str = concat!(
    "an address (`/word/document.xml /w:document[1]`), ",
    "a cell reference of a workbook (`Data!A1:C20`, `'Q1 sales'!B2`) ",
    "or a slide number of a presentation (`3`)",
);

/// What `get -f binary` and `save` answer in a build without the binary form.
#[cfg(not(feature = "binary-format"))]
const NO_BINARY_FORMAT: &str = "officekit was built without the `binary-format` feature; build it with that feature to read or write the binary form";

/// What the `validate` handler needs from the validator; the handler's tests
/// give it one that returns fixed errors.
pub trait Validate {
    /// # Errors
    ///
    /// A description of why the check could not run.
    fn validate(
        &self,
        file: &Path,
        target: OfficeVersion,
        max_errors: usize,
        fail_on_warnings: bool,
    ) -> Result<Validation, String>;
}

/// Runs officekit's [`Validator`] on the package at a path, opened through a
/// [`System`].
pub struct PackageValidator<'system, S>
where
    S: System + ?Sized,
{
    system: &'system S,
}

impl<'system, S> PackageValidator<'system, S>
where
    S: System + ?Sized,
{
    pub const fn new(system: &'system S) -> Self {
        Self { system }
    }
}

impl<S> Validate for PackageValidator<'_, S>
where
    S: System + ?Sized,
{
    fn validate(
        &self,
        file: &Path,
        target: OfficeVersion,
        max_errors: usize,
        fail_on_warnings: bool,
    ) -> Result<Validation, String> {
        let package = ready_now(Package::open(self.system, file)).map_err(|err| err.to_string())?;
        Ok(Validator::new(target)
            .with_max_errors(max_errors)
            .validate(&package, fail_on_warnings))
    }
}

/// The editor over a file, by the kind its main part names.
enum Opened {
    Document(Editor),
    Presentation(PresentationEditor),
    Workbook(WorkbookEditor),
}

/// What `read` is asked for.
enum Target {
    Address(Address),
    Cells(CellRange),
    Slide(SlideRef),
}

impl Opened {
    const fn kind(&self) -> &'static str {
        match self {
            Self::Document(_) => "a Word document",
            Self::Presentation(_) => "a PowerPoint presentation",
            Self::Workbook(_) => "an Excel workbook",
        }
    }
}

impl Target {
    const fn form(&self) -> &'static str {
        match self {
            Self::Address(_) => "an address",
            Self::Cells(_) => "a cell reference",
            Self::Slide(_) => "a slide number",
        }
    }

    /// The target `written` names; every slide when there is none.
    fn parse(written: Option<&str>) -> Result<Self> {
        let Some(text) = written else {
            return Ok(Self::Slide(SlideRef::All));
        };
        let space_outside_quotes = || text.split('\'').step_by(2).any(|piece| piece.contains(' '));
        if text.starts_with('/') {
            Ok(Self::Address(Address::parse(text)?))
        } else if !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()) {
            let number = text
                .parse()
                .with_context(|| format!("`{text}` is no slide number"))?;
            Ok(Self::Slide(SlideRef::Number(number)))
        } else if text.contains('!') && !space_outside_quotes() {
            Ok(Self::Cells(CellRange::parse(text)?))
        } else {
            bail!("`{text}` is not {FORMS}")
        }
    }
}

/// `officekit cat <FILE> <PART>`: write the part's bytes to standard output.
pub fn cmd_cat<S>(system: &S, args: &CatArgs, stdout: &mut dyn Write) -> Result<()>
where
    S: System + ?Sized,
{
    let path = args.file.as_path();
    let package = ready_now(Package::open(system, path))
        .with_context(|| format!("opening {}", path.display()))?;
    let name = PartName::new(&args.part)?;
    stdout.write_all(&package.part_bytes(&name)?)?;
    Ok(())
}

/// `officekit down --src DIR --tgt DIR`: one `expanded:` line per folder written.
pub fn cmd_down<S>(system: &S, args: &DownArgs, stdout: &mut dyn Write) -> Result<()>
where
    S: System + ?Sized,
{
    let mut options = DownOptions::default();
    options.pretty = args.pretty;
    options.suffix = &args.suffix;
    for folder in ready_now(folder::down(system, &args.src, &args.tgt, options))? {
        writeln!(stdout, "expanded: {}", folder.display())?;
    }
    Ok(())
}

/// `officekit up --src DIR --tgt DIR`: one `created:` line per file written.
pub fn cmd_up<S>(system: &S, args: &UpArgs, stdout: &mut dyn Write) -> Result<()>
where
    S: System + ?Sized,
{
    let mut options = UpOptions::default();
    options.minify = args.minify;
    options.suffix = &args.suffix;
    for file in ready_now(folder::up(system, &args.src, &args.tgt, options))? {
        writeln!(stdout, "created: {}", file.display())?;
    }
    Ok(())
}

/// `officekit format --dir DIR`: how many XML parts were inspected and rewritten.
pub fn cmd_format<S>(system: &S, args: &FormatArgs, stdout: &mut dyn Write) -> Result<()>
where
    S: System + ?Sized,
{
    let summary = ready_now(folder::format(system, &args.dir))?;
    writeln!(
        stdout,
        "inspected {} XML parts, rewrote {}",
        summary.inspected, summary.rewritten
    )?;
    Ok(())
}

/// `officekit get <FILE> -f <FORM>`: the file, or standard input, loaded and written in `FORM`.
pub fn cmd_get<S>(
    system: &S,
    args: &GetArgs,
    stdin: &mut dyn Read,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<()>
where
    S: System + ?Sized,
{
    let (bytes, folder) = if args.file == Path::new("-") {
        let mut bytes = Vec::new();
        stdin.read_to_end(&mut bytes)?;
        (bytes, None)
    } else {
        let path = args.file.as_path();
        let (bytes, _revision) =
            ready_now(system.read(path)).with_context(|| format!("reading {}", path.display()))?;
        (bytes, path.parent())
    };
    let mut markdown = MarkdownOptions::default();
    markdown.embed_images = true;
    markdown.frontmatter = args.frontmatter;
    let file = ready_now(OfficeFile::from_input(
        system,
        bytes,
        folder,
        OpenOptions::default(),
        markdown,
    ))?;
    let output = write_form(&file, args.format, markdown, stderr)?;
    emit(system, args.output.as_deref(), &output, stdout)
}

/// `officekit save -f <FORM>`: the binary form, from `-i` or standard input, written in `FORM`.
#[cfg(feature = "binary-format")]
pub fn cmd_save<S>(
    system: &S,
    args: &SaveArgs,
    stdin: &mut dyn Read,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> Result<()>
where
    S: System + ?Sized,
{
    if args.format == Form::Binary {
        bail!("save writes markdown, docx, xlsx or pptx; binary is what it reads");
    }
    let bytes = match args.input.as_deref() {
        Some(path) if path != Path::new("-") => {
            let (bytes, _revision) = ready_now(system.read(path))
                .with_context(|| format!("reading {}", path.display()))?;
            bytes
        }
        _ => {
            let mut bytes = Vec::new();
            stdin.read_to_end(&mut bytes)?;
            bytes
        }
    };
    let file = binary::decode(&bytes)?;
    let mut markdown = MarkdownOptions::default();
    markdown.embed_images = true;
    markdown.frontmatter = args.frontmatter;
    let output = write_form(&file, args.format, markdown, stderr)?;
    emit(system, args.output.as_deref(), &output, stdout)
}

/// `officekit save` in a build without the binary form, the only form it reads.
#[cfg(not(feature = "binary-format"))]
pub fn cmd_save<S>(
    _system: &S,
    _args: &SaveArgs,
    _stdin: &mut dyn Read,
    _stdout: &mut dyn Write,
    _stderr: &mut dyn Write,
) -> Result<()>
where
    S: System + ?Sized,
{
    bail!(NO_BINARY_FORMAT)
}

fn write_form(
    file: &OfficeFile,
    form: Form,
    markdown: MarkdownOptions,
    stderr: &mut dyn Write,
) -> Result<Vec<u8>> {
    Ok(match (form, file) {
        #[cfg(feature = "binary-format")]
        (Form::Binary, _) => binary::encode(file)?,
        #[cfg(not(feature = "binary-format"))]
        (Form::Binary, _) => bail!(NO_BINARY_FORMAT),
        (Form::Markdown, OfficeFile::Word(docx)) => {
            let exported = docx.to_arky("media", markdown)?;
            writer::write(
                &RawDocument::Valid(exported.document),
                &WriteOptions::default(),
            )?
            .into_bytes()
        }
        (Form::Markdown, other) => bail!("markdown is not available for {} yet", kind_of(other)),
        (Form::Docx, OfficeFile::Word(_))
        | (Form::Xlsx, OfficeFile::Excel(_))
        | (Form::Pptx, OfficeFile::PowerPoint(_)) => {
            let (saved, warnings) = file.to_bytes_transitional()?;
            for warning in warnings {
                writeln!(stderr, "warning: {warning}")?;
            }
            saved
        }
        (Form::Docx | Form::Xlsx | Form::Pptx, _) => {
            bail!(
                "the input is {}; it cannot be written as {}",
                kind_of(file),
                form_name(form)
            )
        }
    })
}

fn emit<S>(system: &S, output: Option<&Path>, bytes: &[u8], stdout: &mut dyn Write) -> Result<()>
where
    S: System + ?Sized,
{
    match output {
        Some(path) if path != Path::new("-") => {
            ready_now(system.write(path, bytes, Condition::None))
                .with_context(|| format!("writing {}", path.display()))?;
        }
        _ => stdout.write_all(bytes)?,
    }
    Ok(())
}

const fn kind_of(file: &OfficeFile) -> &'static str {
    match file {
        OfficeFile::Excel(_) => "an Excel workbook",
        OfficeFile::PowerPoint(_) => "a PowerPoint presentation",
        OfficeFile::Word(_) => "a Word document",
        _ => "an Office file",
    }
}

const fn form_name(form: Form) -> &'static str {
    match form {
        Form::Binary => "binary",
        Form::Markdown => "markdown",
        Form::Docx => "docx",
        Form::Xlsx => "xlsx",
        Form::Pptx => "pptx",
    }
}

/// `officekit parts <FILE>`: list every part in the package, one per line
/// or as a JSON object with `--json`.
pub fn cmd_parts<S>(system: &S, args: &PartsArgs, stdout: &mut dyn Write) -> Result<()>
where
    S: System + ?Sized,
{
    let path = args.file();
    let package = ready_now(Package::open(system, path))
        .with_context(|| format!("opening {}", path.display()))?;
    let parts = archive_entries(&package)?;
    if args.json() {
        let payload = json!({ "file": path.display().to_string(), "parts": parts });
        writeln!(stdout, "{}", serde_json::to_string_pretty(&payload)?)?;
    } else {
        for name in &parts {
            writeln!(stdout, "{name}")?;
        }
    }
    Ok(())
}

/// What the archive holds: `[Content_Types].xml`, every relationship part,
/// and every other part, sorted by case-folded name.
fn archive_entries(package: &Package) -> Result<Vec<String>> {
    let mut entries = vec!["/[Content_Types].xml".to_owned()];
    entries.extend(package.relationship_sets().into_iter().map(|(source, _)| {
        source.map_or_else(
            || "/_rels/.rels".to_owned(),
            |part| part.relationships_part(),
        )
    }));
    entries.extend(
        package
            .part_names()?
            .iter()
            .map(|name| name.as_str().to_owned()),
    );
    entries.sort_by_cached_key(|entry| entry.to_ascii_lowercase());
    Ok(entries)
}

/// `officekit validate <FILE>`: one line per error, or with `--json` one array
/// of records. The status is 0 with no errors, 1 with errors (on `stdout`), and
/// 2 when the check could not run (the reason on `stderr`).
///
/// # Errors
///
/// The streams'.
pub fn cmd_validate(
    validator: &dyn Validate,
    args: &ValidateArgs,
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> io::Result<u8> {
    let found = validator.validate(
        &args.file,
        args.target,
        args.max_errors,
        args.fail_on_warnings,
    );
    let validation = match found {
        Ok(validation) => validation,
        Err(reason) => {
            writeln!(
                stderr,
                "officekit validate: {}: {reason}",
                args.file.display()
            )?;
            return Ok(EXIT_ERROR);
        }
    };
    if args.json {
        let file = args
            .file
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let records: Vec<Value> = validation
            .errors
            .iter()
            .map(|error| error.record(&file, args.target))
            .collect();
        writeln!(stdout, "{}", Value::Array(records))?;
    } else {
        for error in &validation.errors {
            writeln!(stdout, "{}", error.line())?;
        }
    }
    Ok(u8::from(!validation.passed))
}

/// The editor over the file at `path`, picked by its main part's content type.
fn open_editor<S>(system: &S, path: &Path, fail_on_warnings: bool) -> Result<Opened>
where
    S: System + ?Sized,
{
    let (bytes, _revision) =
        ready_now(system.read(path)).with_context(|| format!("opening {}", path.display()))?;
    let file = OfficeFile::from_bytes(bytes, OpenOptions::default())
        .with_context(|| format!("opening {}", path.display()))?;
    let validator = Validator::new(OfficeVersion::Microsoft365);
    Ok(match file {
        OfficeFile::Excel(xlsx) => {
            Opened::Workbook(WorkbookEditor::open(xlsx, validator, fail_on_warnings))
        }
        OfficeFile::PowerPoint(pptx) => {
            Opened::Presentation(PresentationEditor::open(pptx, validator, fail_on_warnings))
        }
        OfficeFile::Word(docx) => Opened::Document(Editor::open(docx, validator, fail_on_warnings)),
        other => bail!(
            "{} is {}, which has no editor",
            path.display(),
            kind_of(&other)
        ),
    })
}

/// Print `columns` as one line, a tab between them, with no line break or tab inside one.
fn line(stdout: &mut dyn Write, columns: &[&str]) -> io::Result<()> {
    let clean: Vec<String> = columns
        .iter()
        .map(|column| column.replace("\r\n", " ").replace(['\t', '\r', '\n'], " "))
        .collect();
    writeln!(stdout, "{}", clean.join("\t"))
}

fn print_json(stdout: &mut dyn Write, value: &Value) -> Result<()> {
    writeln!(stdout, "{}", serde_json::to_string_pretty(value)?)?;
    Ok(())
}

/// `officekit comments <FILE>`: each comment, then its replies.
pub fn cmd_comments<S>(system: &S, args: &EditorArgs, stdout: &mut dyn Write) -> Result<()>
where
    S: System + ?Sized,
{
    match open_editor(system, &args.file, false)? {
        Opened::Document(editor) => {
            let comments = editor.comments()?;
            if args.json {
                return print_json(
                    stdout,
                    &comments.iter().map(CommentEntry::to_json).collect(),
                );
            }
            print_document_comments(&comments, stdout)?;
        }
        Opened::Presentation(editor) => {
            let comments = editor.comments()?;
            if args.json {
                return print_json(
                    stdout,
                    &comments.iter().map(SlideComment::to_json).collect(),
                );
            }
            for comment in &comments {
                let kind = match comment.kind {
                    SlideCommentKind::Legacy => "legacy",
                    SlideCommentKind::Modern => "modern",
                    _ => "comment",
                };
                let said = iter::once(comment)
                    .chain(&comment.replies)
                    .map(|each| [&*each.id, &*each.author, &*each.text]);
                let place = comment.slide.to_string();
                print_thread(stdout, &place, kind, comment.resolved, said)?;
            }
        }
        Opened::Workbook(editor) => {
            let comments = editor.comments()?;
            if args.json {
                let records = comments.iter().map(WorkbookComment::to_json).collect();
                return print_json(stdout, &records);
            }
            for comment in &comments {
                let kind = match comment.kind {
                    WorkbookCommentKind::Note => "note",
                    WorkbookCommentKind::Threaded => "threaded",
                    _ => "comment",
                };
                let said = iter::once(comment)
                    .chain(&comment.replies)
                    .map(|each| [&*each.id, &*each.author, &*each.text]);
                print_thread(stdout, &comment.cell, kind, comment.resolved, said)?;
            }
        }
    }
    Ok(())
}

/// One line per comment of a Word document, its replies indented under it.
fn print_document_comments(comments: &[CommentEntry], stdout: &mut dyn Write) -> io::Result<()> {
    for comment in comments {
        let resolved = if comment.resolved { " (resolved)" } else { "" };
        writeln!(
            stdout,
            "{} {}{resolved}: {}",
            comment.id, comment.author, comment.text
        )?;
        for reply in &comment.replies {
            writeln!(stdout, "  {} {}: {}", reply.id, reply.author, reply.text)?;
        }
    }
    Ok(())
}

/// Print one line for each of `said`, the id, author and text of a comment and then of its
/// replies, every line with the comment's place and resolved state.
fn print_thread<'text, I>(
    stdout: &mut dyn Write,
    place: &str,
    kind: &str,
    resolved: bool,
    said: I,
) -> io::Result<()>
where
    I: Iterator<Item = [&'text str; 3]>,
{
    let state = if resolved { "resolved" } else { "open" };
    let kinds = iter::once(kind).chain(iter::repeat("reply"));
    for ([id, author, text], each) in said.zip(kinds) {
        line(stdout, &[place, each, id, author, state, text])?;
    }
    Ok(())
}

/// `officekit edit <FILE> <BATCH.json>`: the batch applied, the file written when it is
/// committed. The status is 0 when committed, 1 when refused, 2 when the command could not run.
pub fn cmd_edit<S>(system: &S, args: &EditArgs, stdout: &mut dyn Write) -> Result<u8>
where
    S: System + ?Sized,
{
    let text = ready_now(system.read_to_string(&args.batch))
        .with_context(|| format!("reading {}", args.batch.display()))?;
    let value: Value = serde_json::from_str(&text)
        .with_context(|| format!("{} is not JSON", args.batch.display()))?;
    let folder = args.batch.parent().unwrap_or_else(|| Path::new(""));
    match open_editor(system, &args.file, args.fail_on_warnings)? {
        Opened::Document(editor) => {
            let batch = Operation::batch_from_json(&value)?;
            let markdown = EditorMarkdown::new()
                .with_renderer(Mermaid::new().map_err(anyhow::Error::msg)?)
                .with_folder(folder);
            let mut open = editor.with_markdown(markdown);
            let outcome = ready_now(open.apply(system, &batch, args.dry_run));
            finish_edit(system, args, outcome, open.into_docx().package(), stdout)
        }
        Opened::Presentation(editor) => {
            let batch = PresentationOperation::batch_from_json(&value)?;
            let markdown = PresentationText::new()
                .with_renderer(Mermaid::new().map_err(anyhow::Error::msg)?)
                .with_folder(folder);
            let mut open = editor.with_markdown(markdown);
            let outcome = ready_now(open.apply(system, &batch, args.dry_run));
            finish_edit(system, args, outcome, open.into_pptx().package(), stdout)
        }
        Opened::Workbook(editor) => {
            let batch = WorkbookOperation::batch_from_json(&value)?;
            let mut open = editor.with_markdown(WorkbookCells::new());
            let outcome = ready_now(open.apply(system, &batch, args.dry_run));
            finish_edit(system, args, outcome, open.into_xlsx().package(), stdout)
        }
    }
}

/// Print what became of a batch, and write `package` when it was committed: the status.
fn finish_edit<S>(
    system: &S,
    args: &EditArgs,
    outcome: result::Result<Applied, Box<Refused>>,
    package: &Package,
    stdout: &mut dyn Write,
) -> Result<u8>
where
    S: System + ?Sized,
{
    let applied = match outcome {
        Ok(applied) => applied,
        Err(refused) => {
            print_json(stdout, &refused.to_json())?;
            return Ok(EXIT_REFUSED);
        }
    };
    print_json(stdout, &applied.to_json())?;
    if !args.dry_run {
        let output = args.output.as_deref().unwrap_or(&args.file);
        ready_now(system.write(output, &package.to_bytes()?, Condition::None))
            .with_context(|| format!("writing {}", output.display()))?;
    }
    Ok(EXIT_OK)
}

/// `officekit outline <FILE>`: one line per heading, table, picture and section break of a Word
/// document; per sheet, table, defined name, chart and pivot table of a workbook; per slide and
/// section of a presentation.
pub fn cmd_outline<S>(system: &S, args: &EditorArgs, stdout: &mut dyn Write) -> Result<()>
where
    S: System + ?Sized,
{
    match open_editor(system, &args.file, false)? {
        Opened::Document(editor) => {
            let outline = editor.outline()?;
            if args.json {
                return print_json(stdout, &outline.iter().map(OutlineEntry::to_json).collect());
            }
            print_document_outline(&outline, stdout)?;
        }
        Opened::Presentation(editor) => {
            let slides = editor.outline()?;
            let sections = editor.sections()?;
            if args.json {
                let outline = json!({
                    "slides": slides.iter().map(SlideEntry::to_json).collect::<Vec<_>>(),
                    "sections": sections.iter().map(SectionEntry::to_json).collect::<Vec<_>>(),
                });
                return print_json(stdout, &outline);
            }
            print_presentation_outline(&slides, &sections, stdout)?;
        }
        Opened::Workbook(editor) => {
            let outline = editor.outline()?;
            if args.json {
                return print_json(stdout, &outline.to_json());
            }
            print_workbook_outline(&outline, stdout)?;
        }
    }
    Ok(())
}

fn print_document_outline(outline: &[OutlineEntry], stdout: &mut dyn Write) -> io::Result<()> {
    for entry in outline {
        let kind = match entry.kind {
            OutlineKind::Heading { level } => format!("heading {level}"),
            OutlineKind::Picture => "picture".to_owned(),
            OutlineKind::SectionBreak => "section break".to_owned(),
            OutlineKind::Table => "table".to_owned(),
            _ => "block".to_owned(),
        };
        writeln!(stdout, "{}\t{kind}\t{}", entry.address, entry.text)?;
    }
    Ok(())
}

fn print_presentation_outline(
    slides: &[SlideEntry],
    sections: &[SectionEntry],
    stdout: &mut dyn Write,
) -> io::Result<()> {
    for slide in slides {
        let number = slide.number.to_string();
        let layout = slide.layout.as_deref().unwrap_or_default();
        let mut columns = vec![&*number, "slide", &*slide.title, layout];
        if slide.hidden {
            columns.push("hidden");
        }
        line(stdout, &columns)?;
    }
    for section in sections {
        let first = section
            .slides
            .first()
            .map_or_else(|| "-".to_owned(), ToString::to_string);
        let count = section.slides.len().to_string();
        line(stdout, &[&first, "section", &section.name, &count])?;
    }
    Ok(())
}

fn print_workbook_outline(outline: &WorkbookOutline, stdout: &mut dyn Write) -> io::Result<()> {
    for sheet in &outline.sheets {
        let is_visible = sheet.state.as_str() == "visible";
        let state = if is_visible { "visible" } else { "hidden" };
        line(stdout, &[&sheet.reference(), "sheet", &sheet.name, state])?;
    }
    for table in &outline.tables {
        let range = table.range.as_deref().unwrap_or("-");
        line(
            stdout,
            &[range, "table", &table.name, &table.columns.join(", ")],
        )?;
    }
    for name in &outline.names {
        let sheet = name.sheet.as_deref().unwrap_or_default();
        line(stdout, &[&name.refers_to, "name", &name.name, sheet])?;
    }
    for drawn in &outline.drawn {
        let range = drawn.range.as_deref().unwrap_or("-");
        let kind = match drawn.kind {
            DrawnKind::Chart => "chart",
            DrawnKind::PivotTable => "pivot table",
            _ => "drawing",
        };
        line(stdout, &[range, kind, drawn.part.as_str()])?;
    }
    Ok(())
}

/// `officekit read <FILE> [TARGET]`: what is read, as one JSON object.
pub fn cmd_read<S>(system: &S, args: &ReadArgs, stdout: &mut dyn Write) -> Result<()>
where
    S: System + ?Sized,
{
    let target = Target::parse(args.target.as_deref())?;
    let form = match args.format {
        BlockForm::Json => BlockRead::Json,
        BlockForm::Markdown => BlockRead::Markdown,
    };
    let page = Page::new(args.offset, args.limit);
    let read = match (open_editor(system, &args.file, false)?, target) {
        (Opened::Document(editor), Target::Address(address)) => editor
            .with_markdown(EditorMarkdown::new())
            .read(&address, form, page)?
            .to_json(),
        (Opened::Presentation(editor), Target::Slide(slide)) => editor
            .with_markdown(PresentationText::new())
            .read(slide, form, page)?
            .to_json(),
        (Opened::Presentation(_) | Opened::Workbook(_), Target::Address(_))
            if args.format == BlockForm::Markdown =>
        {
            bail!("an address on a workbook or a presentation reads as JSON; use `-f json`")
        }
        (Opened::Presentation(editor), Target::Address(address)) => {
            editor.read_element(&address, page)?.to_json()
        }
        (Opened::Workbook(editor), Target::Address(address)) => {
            editor.read_element(&address, page)?.to_json()
        }
        (Opened::Workbook(editor), Target::Cells(range)) => editor
            .with_markdown(WorkbookCells::new())
            .read(&range, form, page)?
            .to_json(),
        (opened, Target::Slide(SlideRef::All)) => bail!(
            "{} is {}, so `read` needs a second argument: {FORMS}",
            args.file.display(),
            opened.kind()
        ),
        (opened, other) => bail!(
            "{} is {}, which {} does not name",
            args.file.display(),
            opened.kind(),
            other.form()
        ),
    };
    print_json(stdout, &read)
}

/// `officekit search <FILE> <TEXT>`: one line per match, its place, its start, its end and its
/// text.
pub fn cmd_search<S>(system: &S, args: &SearchArgs, stdout: &mut dyn Write) -> Result<()>
where
    S: System + ?Sized,
{
    let opened = open_editor(system, &args.file, false)?;
    if args.formulas && !matches!(opened, Opened::Workbook(_)) {
        bail!(
            "{} is {}, which has no formulas to search",
            args.file.display(),
            opened.kind()
        );
    }
    let query = Query::new(&args.text)
        .with(args.how.case_sensitive, args.how.regex)
        .with_formulas(args.formulas);
    match opened {
        Opened::Document(editor) => {
            let found = editor.search(&query)?;
            if args.json {
                return print_json(stdout, &found.iter().map(Match::to_json).collect());
            }
            print_document_matches(&found, stdout)?;
        }
        Opened::Presentation(editor) => {
            let found = editor.search(&query)?;
            if args.json {
                return print_json(stdout, &found.iter().map(SlideMatch::to_json).collect());
            }
            print_slide_matches(&found, stdout)?;
        }
        Opened::Workbook(editor) => {
            let found = editor.search(&query)?;
            if args.json {
                return print_json(stdout, &found.iter().map(CellMatch::to_json).collect());
            }
            print_cell_matches(&found, stdout)?;
        }
    }
    Ok(())
}

fn print_cell_matches(found: &[CellMatch], stdout: &mut dyn Write) -> io::Result<()> {
    for each in found {
        let start = format!("@{}", each.start);
        let end = format!("@{}", each.end);
        let text: String = each.text.chars().take(each.end).skip(each.start).collect();
        let mut columns = vec![&*each.cell, &*start, &*end, &*text];
        if each.hidden {
            columns.push("hidden");
        }
        if each.formula {
            columns.push("formula");
        }
        line(stdout, &columns)?;
    }
    Ok(())
}

fn print_document_matches(found: &[Match], stdout: &mut dyn Write) -> io::Result<()> {
    for each in found {
        let hidden = if each.hidden { "\thidden" } else { "" };
        writeln!(
            stdout,
            "{} @{}\t{} @{}\t{}{hidden}",
            each.start.run, each.start.offset, each.end.run, each.end.offset, each.text
        )?;
    }
    Ok(())
}

fn print_slide_matches(found: &[SlideMatch], stdout: &mut dyn Write) -> io::Result<()> {
    for each in found {
        let slide = each.slide.to_string();
        let start = format!("{} @{}", each.found.start.run, each.found.start.offset);
        let end = format!("{} @{}", each.found.end.run, each.found.end.offset);
        let mut columns = vec![&*slide, &*start, &*end, &*each.found.text];
        if each.found.hidden {
            columns.push("hidden");
        }
        line(stdout, &columns)?;
    }
    Ok(())
}
