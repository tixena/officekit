//! Command handlers: one `cmd_*` function per subcommand.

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

use officekit::docx::Docx;
use officekit::edit::{
    Address, CommentEntry, Editor, Form as BlockRead, Match, Operation, OutlineEntry, OutlineKind,
    Page, Query,
};
use officekit::validation::error::ValidationError;
use officekit_markdown::EditorMarkdown;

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

/// The editor over the Word document at `path`; a document that does not validate does not
/// open, and the findings say why.
fn open_editor<S>(system: &S, path: &Path, fail_on_warnings: bool) -> Result<Editor>
where
    S: System + ?Sized,
{
    let docx = ready_now(Docx::open(system, path, OpenOptions::default()))
        .with_context(|| format!("opening {}", path.display()))?;
    Editor::open(
        docx,
        Validator::new(OfficeVersion::Microsoft365),
        fail_on_warnings,
    )
    .map_err(|validation| {
        let lines: Vec<String> = validation
            .errors
            .iter()
            .map(ValidationError::line)
            .collect();
        anyhow::anyhow!(
            "{} does not validate, so it does not open for editing:\n{}",
            path.display(),
            lines.join("\n")
        )
    })
}

/// `officekit comments <FILE>`: each comment, its replies indented under it.
pub fn cmd_comments<S>(system: &S, args: &EditorArgs, stdout: &mut dyn Write) -> Result<()>
where
    S: System + ?Sized,
{
    let comments = open_editor(system, &args.file, false)?.comments()?;
    if args.json {
        let records: Vec<Value> = comments.iter().map(CommentEntry::to_json).collect();
        writeln!(stdout, "{}", serde_json::to_string_pretty(&records)?)?;
        return Ok(());
    }
    for comment in &comments {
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

/// `officekit edit <FILE> <BATCH.json>`: the batch applied, the document written when it is
/// committed. The status is 0 when committed, 1 when refused, 2 when the command could not run.
pub fn cmd_edit<S>(system: &S, args: &EditArgs, stdout: &mut dyn Write) -> Result<u8>
where
    S: System + ?Sized,
{
    let text = ready_now(system.read_to_string(&args.batch))
        .with_context(|| format!("reading {}", args.batch.display()))?;
    let value: Value = serde_json::from_str(&text)
        .with_context(|| format!("{} is not JSON", args.batch.display()))?;
    let batch = Operation::batch_from_json(&value)?;
    let renderer = Mermaid::new().map_err(anyhow::Error::msg)?;
    let folder = args.batch.parent().unwrap_or_else(|| Path::new(""));
    let markdown = EditorMarkdown::new()
        .with_renderer(renderer)
        .with_folder(folder);
    let mut editor =
        open_editor(system, &args.file, args.fail_on_warnings)?.with_markdown(markdown);
    match ready_now(editor.apply(system, &batch, args.dry_run)) {
        Ok(applied) => {
            writeln!(
                stdout,
                "{}",
                serde_json::to_string_pretty(&applied.to_json())?
            )?;
            if !args.dry_run {
                let output = args.output.as_deref().unwrap_or(&args.file);
                let bytes = editor.into_docx().package().to_bytes()?;
                ready_now(system.write(output, &bytes, Condition::None))
                    .with_context(|| format!("writing {}", output.display()))?;
            }
            Ok(EXIT_OK)
        }
        Err(refused) => {
            writeln!(
                stdout,
                "{}",
                serde_json::to_string_pretty(&refused.to_json())?
            )?;
            Ok(EXIT_REFUSED)
        }
    }
}

/// `officekit outline <FILE>`: one line per heading, table, picture and section break.
pub fn cmd_outline<S>(system: &S, args: &EditorArgs, stdout: &mut dyn Write) -> Result<()>
where
    S: System + ?Sized,
{
    let outline = open_editor(system, &args.file, false)?.outline()?;
    if args.json {
        let records: Vec<Value> = outline.iter().map(OutlineEntry::to_json).collect();
        writeln!(stdout, "{}", serde_json::to_string_pretty(&records)?)?;
        return Ok(());
    }
    for entry in &outline {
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

/// `officekit read <FILE> <ADDRESS>`: the blocks read, as one JSON object.
pub fn cmd_read<S>(system: &S, args: &ReadArgs, stdout: &mut dyn Write) -> Result<()>
where
    S: System + ?Sized,
{
    let address = Address::parse(&args.address)?;
    let editor = open_editor(system, &args.file, false)?.with_markdown(EditorMarkdown::new());
    let form = match args.format {
        BlockForm::Json => BlockRead::Json,
        BlockForm::Markdown => BlockRead::Markdown,
    };
    let read = editor.read(&address, form, Page::new(args.offset, args.limit))?;
    writeln!(stdout, "{}", serde_json::to_string_pretty(&read.to_json())?)?;
    Ok(())
}

/// `officekit search <FILE> <TEXT>`: one line per match, its start, its end and its text.
pub fn cmd_search<S>(system: &S, args: &SearchArgs, stdout: &mut dyn Write) -> Result<()>
where
    S: System + ?Sized,
{
    let query = Query::new(&args.text).with(args.case_sensitive, args.regex);
    let found = open_editor(system, &args.file, false)?.search(&query)?;
    if args.json {
        let records: Vec<Value> = found.iter().map(Match::to_json).collect();
        writeln!(stdout, "{}", serde_json::to_string_pretty(&records)?)?;
        return Ok(());
    }
    for each in &found {
        let hidden = if each.hidden { "\thidden" } else { "" };
        writeln!(
            stdout,
            "{} @{}\t{} @{}\t{}{hidden}",
            each.start.run, each.start.offset, each.end.run, each.end.offset, each.text
        )?;
    }
    Ok(())
}
