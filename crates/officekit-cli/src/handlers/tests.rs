mod editors;

use std::path::{Path, PathBuf};

#[cfg(feature = "binary-format")]
use officekit::binary::{MAGIC, VERSION};
use officekit::docx::Docx;
use officekit::parts::kinds::{SpreadsheetKind, WordprocessingKind};
use officekit::validation::error::{ErrorCode, Step, ValidationError};
use officekit::validation::fix::Validation;
use officekit::xlsx::Xlsx;
use officekit_xml::name::OfficeVersion;
use officekit_xml::packaging::package::Package;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::ready::ready_now;
use os_shim::System as _;
use os_shim::bucket::Condition;
use os_shim::mock::MemorySystem;
use serde_json::{Value, json};

#[cfg(not(feature = "binary-format"))]
use super::NO_BINARY_FORMAT;
use super::{
    PackageValidator, Validate, cmd_cat, cmd_comments, cmd_edit, cmd_get, cmd_outline, cmd_read,
    cmd_save, cmd_search, cmd_validate,
};
use crate::cli::{
    BlockForm, CatArgs, EditArgs, EditorArgs, Form, GetArgs, MatchArgs, ReadArgs, SaveArgs,
    SearchArgs, ValidateArgs,
};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

const DOT: &str = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGNgYGD4DwABBAEAwS2OUAAAAABJRU5ErkJggg==";

const REPORT: &str = "# Report\n\n1. one\n2. two\n";

struct Fixed(Result<Vec<ValidationError>, String>);

impl Validate for Fixed {
    fn validate(
        &self,
        _file: &Path,
        _target: OfficeVersion,
        _max_errors: usize,
        fail_on_warnings: bool,
    ) -> Result<Validation, String> {
        self.0
            .clone()
            .map(|errors| Validation::of(errors, Vec::new(), fail_on_warnings))
    }
}

fn left_margin() -> ValidationError {
    let path = ["styles", "style", "tblPr", "tblCellMar", "left"]
        .iter()
        .map(|local| Step::new("w", W, local, 1))
        .collect();
    ValidationError::new(
        ErrorCode::InvalidAttributeValue,
        PartName::new("/word/styles.xml").ok(),
        Some(path),
        &[
            ("attribute", "w:w"),
            ("value", "100.0"),
            ("detail", "not a whole number from 0 to 32767"),
        ],
    )
}

fn args(json: bool) -> ValidateArgs {
    ValidateArgs {
        fail_on_warnings: false,
        file: PathBuf::from("samples/canvas.instructure.docx"),
        json,
        max_errors: 1000,
        target: OfficeVersion::Microsoft365,
    }
}

fn run(result: Result<Vec<ValidationError>, String>, json: bool) -> (u8, String, String) {
    run_with(result, &args(json))
}

fn run_with(
    result: Result<Vec<ValidationError>, String>,
    arguments: &ValidateArgs,
) -> (u8, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let status = cmd_validate(&Fixed(result), arguments, &mut out, &mut err).unwrap();
    (
        status,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

fn sample(system: &MemorySystem) -> PathBuf {
    let path = PathBuf::from("/sample.docx");
    let docx = Docx::new(WordprocessingKind::Document).unwrap();
    ready_now(docx.save_transitional(system, &path)).unwrap();
    path
}

#[test]
fn validate_prints_one_line_per_error_and_exits_1() {
    let (status, out, err) = run(Ok(vec![left_margin()]), false);
    assert_eq!(status, 1);
    assert_eq!(err, "");
    assert_eq!(
        out,
        "/word/styles.xml /w:styles[1]/w:style[1]/w:tblPr[1]/w:tblCellMar[1]/w:left[1]: schema InvalidAttributeValue: the attribute w:w has the value \"100.0\": not a whole number from 0 to 32767\n"
    );
}

#[test]
fn validate_prints_the_json_records_and_exits_1_with_errors() {
    let (status, out, _) = run(Ok(vec![left_margin()]), true);
    assert_eq!(status, 1);
    let records: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(records[0]["code"], "InvalidAttributeValue");
    assert_eq!(records[0]["file"], "canvas.instructure.docx");
    assert_eq!(records[0]["target"], "Microsoft365");
    assert_eq!(
        records[0]["path"][4],
        json!({ "namespace": W, "local": "left", "index": 1_u32 })
    );
}

#[test]
fn validate_prints_an_empty_array_or_nothing_and_exits_0_with_no_errors() {
    assert_eq!(run(Ok(vec![]), true), (0, "[]\n".to_owned(), String::new()));
    assert_eq!(run(Ok(vec![]), false), (0, String::new(), String::new()));
}

#[test]
fn validate_exits_2_with_the_reason_on_standard_error_when_the_check_cannot_run() {
    let (status, out, err) = run(Err("not a zip archive".to_owned()), false);
    assert_eq!((status, out.as_str()), (2, ""));
    assert_eq!(
        err,
        "officekit validate: samples/canvas.instructure.docx: not a zip archive\n"
    );
}

fn missing_style() -> ValidationError {
    let path = ["document", "body", "p", "pPr", "pStyle"]
        .iter()
        .map(|local| Step::new("w", W, local, 1))
        .collect();
    ValidationError::new(
        ErrorCode::ReferencedStyleNotFound,
        PartName::new("/word/document.xml").ok(),
        Some(path),
        &[
            ("attribute", "w:val"),
            ("part", "/word/styles.xml"),
            ("value", "Missing"),
        ],
    )
}

#[test]
fn validate_prints_a_warning_and_exits_0_unless_warnings_fail() {
    let (status, out, _) = run(Ok(vec![missing_style()]), false);
    assert_eq!(status, 0);
    assert_eq!(
        out,
        "/word/document.xml /w:document[1]/w:body[1]/w:p[1]/w:pPr[1]/w:pStyle[1]: semantic warning ReferencedStyleNotFound: w:val refers to the style \"Missing\" in the part /word/styles.xml, which does not exist, so the reference is ignored\n"
    );
    let failing = ValidateArgs {
        fail_on_warnings: true,
        ..args(false)
    };
    assert_eq!(run_with(Ok(vec![missing_style()]), &failing).0, 1);
}

#[test]
fn validate_records_each_finding_s_severity() {
    let (_, out, _) = run(Ok(vec![left_margin(), missing_style()]), true);
    let records: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(records[0]["severity"], "error");
    assert_eq!(records[1]["severity"], "warning");
}

#[test]
fn a_package_validator_reports_no_error_for_a_package_that_opens() {
    let system = MemorySystem::new();
    let path = sample(&system);
    let validator = PackageValidator::new(&system);
    let errors = validator
        .validate(&path, OfficeVersion::Microsoft365, 1000, false)
        .unwrap()
        .errors;
    assert_eq!(errors.len(), 0);
}

#[test]
fn a_package_validator_gives_the_reason_when_the_file_does_not_open() {
    let system = MemorySystem::new();
    let validator = PackageValidator::new(&system);
    let reason = validator
        .validate(
            Path::new("/absent.docx"),
            OfficeVersion::Microsoft365,
            1000,
            false,
        )
        .unwrap_err();
    assert_eq!(reason, "nothing is at the path");
}

#[test]
fn cat_writes_the_bytes_of_the_part() {
    let system = MemorySystem::new();
    let path = sample(&system);
    let args = CatArgs {
        file: path,
        part: "/word/document.xml".to_owned(),
    };
    let mut out = Vec::new();
    cmd_cat(&system, &args, &mut out).unwrap();
    let package = ready_now(Package::open(&system, &args.file)).unwrap();
    assert_eq!(
        out,
        package
            .part_bytes(&PartName::new("/word/document.xml").unwrap())
            .unwrap()
    );
}

#[test]
fn cat_of_a_missing_part_fails() {
    let system = MemorySystem::new();
    let path = sample(&system);
    let args = CatArgs {
        file: path,
        part: "/word/absent.xml".to_owned(),
    };
    let mut out = Vec::new();
    let err = cmd_cat(&system, &args, &mut out).unwrap_err();
    assert_eq!(err.to_string(), "the package has no part /word/absent.xml");
    assert_eq!(out, b"");
}

fn get_args(file: &str, format: Form, output: Option<&str>) -> GetArgs {
    GetArgs {
        file: PathBuf::from(file),
        format,
        output: output.map(PathBuf::from),
        frontmatter: false,
    }
}

fn get(
    system: &MemorySystem,
    args: &GetArgs,
    stdin: &[u8],
) -> (anyhow::Result<()>, Vec<u8>, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut input = stdin;
    let result = cmd_get(system, args, &mut input, &mut out, &mut err);
    (result, out, String::from_utf8(err).unwrap())
}

fn workbook(system: &MemorySystem) {
    let (bytes, _) = Xlsx::new(SpreadsheetKind::Workbook)
        .unwrap()
        .to_bytes_transitional()
        .unwrap();
    ready_now(system.write(Path::new("/book.xlsx"), &bytes, Condition::None)).unwrap();
}

fn report_docx(system: &MemorySystem) -> Vec<u8> {
    ready_now(system.write(Path::new("/it.md"), REPORT.as_bytes(), Condition::None)).unwrap();
    let args = get_args("/it.md", Form::Docx, None);
    let (result, bytes, _) = get(system, &args, b"");
    result.unwrap();
    bytes
}

#[test]
fn get_writes_a_markdown_file_as_a_word_file_that_reads_back_as_the_same_markdown() {
    let system = MemorySystem::new();
    ready_now(system.write(Path::new("/it.md"), REPORT.as_bytes(), Condition::None)).unwrap();
    let args = get_args("/it.md", Form::Docx, Some("/it.docx"));
    let (result, out, err) = get(&system, &args, b"");
    result.unwrap();
    assert_eq!((out.as_slice(), err.as_str()), (b"".as_slice(), ""));

    let reread = get_args("/it.docx", Form::Markdown, None);
    let (reread_result, reread_out, _) = get(&system, &reread, b"");
    reread_result.unwrap();
    assert_eq!(String::from_utf8(reread_out).unwrap(), REPORT);
}

#[test]
fn get_reads_standard_input_for_the_file_dash() {
    let system = MemorySystem::new();
    let docx = report_docx(&system);
    let args = get_args("-", Form::Markdown, Some("-"));
    let (result, out, _) = get(&system, &args, &docx);
    result.unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), REPORT);
}

#[test]
fn get_reads_markdown_from_standard_input() {
    let system = MemorySystem::new();
    let args = get_args("-", Form::Markdown, None);
    let (result, out, _) = get(&system, &args, REPORT.as_bytes());
    result.unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), REPORT);
}

#[test]
fn get_fails_naming_a_relative_picture_of_standard_input() {
    let system = MemorySystem::new();
    let args = get_args("-", Form::Docx, None);
    let (result, out, _) = get(&system, &args, b"![Logo](logo.png)\n");
    let message = format!("{:#}", result.unwrap_err());
    assert!(message.contains("logo.png"), "got {message}");
    assert_eq!(out.len(), 0);
}

#[test]
fn get_refuses_markdown_for_an_excel_workbook() {
    let system = MemorySystem::new();
    workbook(&system);
    let args = get_args("/book.xlsx", Form::Markdown, None);
    let (result, out, _) = get(&system, &args, b"");
    assert_eq!(
        result.unwrap_err().to_string(),
        "markdown is not available for an Excel workbook yet"
    );
    assert_eq!(out.len(), 0);
}

#[test]
fn get_refuses_a_form_that_is_not_the_kind_of_a_workbook() {
    let system = MemorySystem::new();
    workbook(&system);
    let args = get_args("/book.xlsx", Form::Docx, None);
    let (result, _, _) = get(&system, &args, b"");
    assert_eq!(
        result.unwrap_err().to_string(),
        "the input is an Excel workbook; it cannot be written as docx"
    );
}

#[test]
fn get_refuses_a_form_that_is_not_the_kind_of_a_word_file() {
    let system = MemorySystem::new();
    let docx = report_docx(&system);
    let args = get_args("-", Form::Pptx, None);
    let (result, _, _) = get(&system, &args, &docx);
    assert_eq!(
        result.unwrap_err().to_string(),
        "the input is a Word document; it cannot be written as pptx"
    );
}

#[test]
fn get_writes_a_workbook_as_a_workbook() {
    let system = MemorySystem::new();
    workbook(&system);
    let args = get_args("/book.xlsx", Form::Xlsx, Some("/copy.xlsx"));
    let (result, _, err) = get(&system, &args, b"");
    result.unwrap();
    assert_eq!(err, "");
    ready_now(Package::open(&system, Path::new("/copy.xlsx"))).unwrap();
}

#[test]
fn get_fails_for_a_file_that_is_absent() {
    let system = MemorySystem::new();
    let args = get_args("/absent.docx", Form::Markdown, None);
    let (result, _, _) = get(&system, &args, b"");
    assert!(format!("{:#}", result.unwrap_err()).starts_with("reading /absent.docx"));
}

#[test]
fn get_writes_a_picture_into_the_markdown_as_a_data_uri() {
    let system = MemorySystem::new();
    let source = format!("![Dot]({DOT})\n");
    let docx_args = get_args("-", Form::Docx, None);
    let (docx_result, docx, _) = get(&system, &docx_args, source.as_bytes());
    docx_result.unwrap();

    let args = get_args("-", Form::Markdown, None);
    let (result, out, _) = get(&system, &args, &docx);
    result.unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(
        text.starts_with("![Dot](data:image/png;base64,"),
        "got {text}"
    );
    assert_eq!(ready_now(system.read_dir(Path::new("/"))).unwrap().len(), 0);
}

fn save_args(input: Option<&str>, format: Form, output: Option<&str>) -> SaveArgs {
    SaveArgs {
        input: input.map(PathBuf::from),
        format,
        output: output.map(PathBuf::from),
        frontmatter: false,
    }
}

fn save(
    system: &MemorySystem,
    args: &SaveArgs,
    stdin: &[u8],
) -> (anyhow::Result<()>, Vec<u8>, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut input = stdin;
    let result = cmd_save(system, args, &mut input, &mut out, &mut err);
    (result, out, String::from_utf8(err).unwrap())
}

#[cfg(feature = "binary-format")]
fn binary_of(system: &MemorySystem, docx: &[u8]) -> Vec<u8> {
    let args = get_args("-", Form::Binary, None);
    let (result, bytes, _) = get(system, &args, docx);
    result.unwrap();
    bytes
}

#[cfg(feature = "binary-format")]
#[test]
fn save_writes_the_markdown_of_the_binary_form_from_standard_input() {
    let system = MemorySystem::new();
    let docx = report_docx(&system);
    let binary = binary_of(&system, &docx);

    let args = save_args(None, Form::Markdown, None);
    let (result, out, _) = save(&system, &args, &binary);
    result.unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), REPORT);
}

#[cfg(feature = "binary-format")]
#[test]
fn save_reads_the_binary_form_from_a_file() {
    let system = MemorySystem::new();
    let docx = report_docx(&system);
    let binary = binary_of(&system, &docx);
    ready_now(system.write(Path::new("/it.bin"), &binary, Condition::None)).unwrap();

    let args = save_args(Some("/it.bin"), Form::Docx, Some("/copy.docx"));
    let (result, out, _) = save(&system, &args, b"");
    result.unwrap();
    assert_eq!(out, b"");
    ready_now(Package::open(&system, Path::new("/copy.docx"))).unwrap();
}

#[cfg(feature = "binary-format")]
#[test]
fn save_writes_the_same_word_file_as_get() {
    let system = MemorySystem::new();
    let docx = report_docx(&system);
    let binary = binary_of(&system, &docx);

    let args = save_args(Some("-"), Form::Docx, None);
    let (result, saved, _) = save(&system, &args, &binary);
    result.unwrap();
    assert_eq!(saved, docx);
}

#[cfg(feature = "binary-format")]
#[test]
fn save_fails_for_bytes_that_are_not_the_binary_form() {
    let system = MemorySystem::new();
    let docx = report_docx(&system);

    let args = save_args(None, Form::Markdown, None);
    let (result, out, _) = save(&system, &args, &docx);
    assert_eq!(out, b"");
    assert_eq!(
        format!("{:#}", result.unwrap_err()),
        "not officekit's binary form: the bytes do not open with `officekit` and a zero byte"
    );
}

#[cfg(feature = "binary-format")]
#[test]
fn save_fails_for_another_version() {
    let system = MemorySystem::new();
    let mut bytes = MAGIC.to_vec();
    bytes.push(VERSION + 1);

    let args = save_args(None, Form::Markdown, None);
    let (result, _, _) = save(&system, &args, &bytes);
    assert!(
        format!("{:#}", result.unwrap_err())
            .starts_with(&format!("officekit's binary form version {}", VERSION + 1))
    );
}

#[cfg(feature = "binary-format")]
#[test]
fn save_does_not_write_the_binary_form() {
    let system = MemorySystem::new();
    let args = save_args(None, Form::Binary, None);
    let (result, _, _) = save(&system, &args, b"");
    assert_eq!(
        format!("{:#}", result.unwrap_err()),
        "save writes markdown, docx, xlsx or pptx; binary is what it reads"
    );
}

#[cfg(feature = "binary-format")]
#[test]
fn save_fails_for_a_file_that_is_absent() {
    let system = MemorySystem::new();
    let args = save_args(Some("/absent.bin"), Form::Markdown, None);
    let (result, _, _) = save(&system, &args, b"");
    assert!(format!("{:#}", result.unwrap_err()).starts_with("reading /absent.bin"));
}

#[cfg(not(feature = "binary-format"))]
#[test]
fn get_refuses_the_binary_form_in_a_build_without_it() {
    let system = MemorySystem::new();
    let docx = report_docx(&system);
    let args = get_args("-", Form::Binary, None);
    let (result, out, _) = get(&system, &args, &docx);
    assert_eq!(out, b"");
    assert_eq!(result.unwrap_err().to_string(), NO_BINARY_FORMAT);
}

#[cfg(not(feature = "binary-format"))]
#[test]
fn save_refuses_every_form_in_a_build_without_the_binary_form() {
    let system = MemorySystem::new();
    for format in [Form::Markdown, Form::Docx, Form::Binary] {
        let args = save_args(Some("/absent.bin"), format, None);
        let (result, out, _) = save(&system, &args, b"");
        assert_eq!(out, b"");
        assert_eq!(result.unwrap_err().to_string(), NO_BINARY_FORMAT);
    }
}

/// The report written to `/report.docx`.
fn report_file(system: &MemorySystem) {
    let bytes = report_docx(system);
    ready_now(system.write(Path::new("/report.docx"), &bytes, Condition::None)).unwrap();
}

fn editor_args(json: bool) -> EditorArgs {
    EditorArgs {
        file: PathBuf::from("/report.docx"),
        json,
    }
}

fn edit_args(dry_run: bool) -> EditArgs {
    EditArgs {
        batch: PathBuf::from("/batch.json"),
        dry_run,
        fail_on_warnings: false,
        file: PathBuf::from("/report.docx"),
        output: Some(PathBuf::from("/edited.docx")),
    }
}

fn batch(system: &MemorySystem, operations: &Value) {
    ready_now(system.write(
        Path::new("/batch.json"),
        operations.to_string().as_bytes(),
        Condition::None,
    ))
    .unwrap();
}

#[test]
fn outline_lists_each_heading_with_its_address() {
    let system = MemorySystem::new();
    report_file(&system);
    let mut out = Vec::new();
    cmd_outline(&system, &editor_args(false), &mut out).unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "/word/document.xml /w:document[1]/w:body[1]/w:p[1]\theading 1\tReport\n"
    );
    let mut json_out = Vec::new();
    cmd_outline(&system, &editor_args(true), &mut json_out).unwrap();
    let records: Value = serde_json::from_slice(&json_out).unwrap();
    assert_eq!(records[0]["level"], 1_u8);
}

#[test]
fn search_prints_where_each_match_starts_and_ends() {
    let system = MemorySystem::new();
    report_file(&system);
    let args = SearchArgs {
        file: PathBuf::from("/report.docx"),
        formulas: false,
        how: MatchArgs {
            case_sensitive: false,
            regex: false,
        },
        json: false,
        text: "TWO".to_owned(),
    };
    let mut out = Vec::new();
    cmd_search(&system, &args, &mut out).unwrap();
    let run = "/word/document.xml /w:document[1]/w:body[1]/w:p[3]/w:r[1]";
    assert_eq!(
        String::from_utf8(out).unwrap(),
        format!("{run} @0\t{run} @3\ttwo\n")
    );
}

#[test]
fn read_prints_the_blocks_as_markdown_with_their_addresses() {
    let system = MemorySystem::new();
    report_file(&system);
    let args = ReadArgs {
        file: PathBuf::from("/report.docx"),
        format: BlockForm::Markdown,
        limit: 1,
        offset: 0,
        target: Some("/word/document.xml /w:document[1]/w:body[1]".to_owned()),
    };
    let mut out = Vec::new();
    cmd_read(&system, &args, &mut out).unwrap();
    let read: Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(read["total"], 3_u8);
    assert_eq!(read["blocks"][0]["content"], "# Report");
}

#[test]
fn edit_writes_the_committed_document_and_exits_0() {
    let system = MemorySystem::new();
    report_file(&system);
    batch(
        &system,
        &json!([
            {"op": "replace", "target": "/word/document.xml /w:document[1]/w:body[1]/w:p[2]", "markdown": "Plain"},
            {"op": "add_comment", "author": "Ana", "text": "Why?",
             "start": {"run": "/word/document.xml /w:document[1]/w:body[1]/w:p[3]/w:r[1]", "offset": 0_u8},
             "end": {"run": "/word/document.xml /w:document[1]/w:body[1]/w:p[3]/w:r[1]", "offset": 3_u8}},
        ]),
    );
    let mut out = Vec::new();
    assert_eq!(cmd_edit(&system, &edit_args(false), &mut out).unwrap(), 0);
    let applied: Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(applied["committed"], true);
    let mut comments = Vec::new();
    let args = EditorArgs {
        file: PathBuf::from("/edited.docx"),
        json: false,
    };
    cmd_comments(&system, &args, &mut comments).unwrap();
    assert_eq!(String::from_utf8(comments).unwrap(), "0 Ana: Why?\n");
}

#[test]
fn edit_prints_a_refused_batch_and_exits_1_writing_nothing() {
    let system = MemorySystem::new();
    report_file(&system);
    batch(
        &system,
        &json!([{"op": "delete", "target": "/word/document.xml /w:document[1]/w:body[1]/w:p[9]"}]),
    );
    let mut out = Vec::new();
    assert_eq!(cmd_edit(&system, &edit_args(false), &mut out).unwrap(), 1);
    let refused: Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(refused["operation"]["index"], 0_u8);
    assert!(!ready_now(system.exists(Path::new("/edited.docx"))).unwrap());
}

#[test]
fn edit_draws_a_mermaid_block_as_a_picture() {
    let system = MemorySystem::new();
    report_file(&system);
    batch(
        &system,
        &json!([{"op": "insert_after", "target": "/word/document.xml /w:document[1]/w:body[1]/w:p[1]", "markdown": "```mermaid\nflowchart LR\n  A --> B\n```"}]),
    );
    let mut out = Vec::new();
    assert_eq!(cmd_edit(&system, &edit_args(false), &mut out).unwrap(), 0);
    let edited = ready_now(Package::open(&system, Path::new("/edited.docx"))).unwrap();
    let parts = edited.part_names().unwrap();
    assert!(
        parts.iter().any(|part| part.extension() == "svg"),
        "{parts:?}"
    );
}

#[test]
fn edit_with_dry_run_writes_nothing() {
    let system = MemorySystem::new();
    report_file(&system);
    batch(
        &system,
        &json!([{"op": "delete", "target": "/word/document.xml /w:document[1]/w:body[1]/w:p[2]"}]),
    );
    let mut out = Vec::new();
    assert_eq!(cmd_edit(&system, &edit_args(true), &mut out).unwrap(), 0);
    assert!(!ready_now(system.exists(Path::new("/edited.docx"))).unwrap());
}
