//! Tests of the five editing commands on workbooks and presentations.

use std::path::{Path, PathBuf};

use anyhow::Result;
use officekit::parts::kinds::{PresentationKind, SpreadsheetKind};
use officekit::parts::{slide, slide_layout, vba_project};
use officekit::pptx::Pptx;
use officekit::xlsx::Xlsx;
use officekit_xml::packaging::package::Package;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::ready::ready_now;
use os_shim::System as _;
use os_shim::bucket::Condition;
use os_shim::mock::MemorySystem;
use serde_json::{Value, json};

use super::{batch, report_file};
use crate::cli::{BlockForm, EditArgs, EditorArgs, MatchArgs, ReadArgs, SearchArgs};
use crate::handlers::{FORMS, cmd_comments, cmd_edit, cmd_outline, cmd_read, cmd_search};

const BOOK: &str = "/book.xlsx";
const DECK: &str = "/deck.pptx";
const LAYOUT: &str = "/ppt/slideLayouts/slideLayout1.xml";
const PRESENTATION: &str = "/ppt/presentation.xml";
const REPORT: &str = "/report.docx";
const WORKBOOK: &str = "/xl/workbook.xml";

fn part(name: &str) -> PartName {
    PartName::new(name).unwrap()
}

fn write(system: &MemorySystem, path: &str, package: &Package) {
    let bytes = package.to_bytes().unwrap();
    ready_now(system.write(Path::new(path), &bytes, Condition::None)).unwrap();
}

fn open(system: &MemorySystem, path: &str) -> Package {
    ready_now(Package::open(system, Path::new(path))).unwrap()
}

fn text_of(package: &Package, name: &str) -> String {
    String::from_utf8(package.part_bytes(&part(name)).unwrap()).unwrap()
}

/// A new workbook of `kind` at `path`.
fn workbook(system: &MemorySystem, path: &str, kind: SpreadsheetKind) {
    write(system, path, Xlsx::new(kind).unwrap().package());
}

/// A presentation of `kind` at [`DECK`] with one slide, holding one text box, for each of `texts`.
fn deck(system: &MemorySystem, kind: PresentationKind, texts: &[&str]) {
    let mut pptx = Pptx::new(kind).unwrap();
    let mut listed = Vec::new();
    for ((number, id), text) in (1_u32..).zip(256_u32..).zip(texts) {
        let name = part(&format!("/ppt/slides/slide{number}.xml"));
        let content = [
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:sld "#,
            r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" "#,
            r#"xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">"#,
            r#"<p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/>"#,
            r#"</p:nvGrpSpPr><p:grpSpPr/><p:sp><p:nvSpPr><p:cNvPr id="2" name="Text"/>"#,
            "<p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:p><a:r><a:t>",
            text,
            "</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>",
        ]
        .concat();
        let package = pptx.package_mut();
        package
            .set_part_bytes(&name, slide::CONTENT_TYPE, content.as_bytes())
            .unwrap();
        let layout = slide_layout::RELATIONSHIP_TYPE.transitional;
        package.relate(Some(&name), &part(LAYOUT), layout).unwrap();
        let relationship = package
            .relate(
                Some(&part(PRESENTATION)),
                &name,
                slide::RELATIONSHIP_TYPE.transitional,
            )
            .unwrap();
        listed.push(format!(r#"<p:sldId id="{id}" r:id="{relationship}"/>"#));
    }
    let main = text_of(pptx.package(), PRESENTATION).replace(
        "<p:sldSz",
        &format!("<p:sldIdLst>{}</p:sldIdLst><p:sldSz", listed.concat()),
    );
    pptx.package_mut()
        .set_part_bytes(
            &part(PRESENTATION),
            kind.main_content_type(),
            main.as_bytes(),
        )
        .unwrap();
    write(system, DECK, pptx.package());
}

fn text_box(number: u32) -> String {
    format!("/ppt/slides/slide{number}.xml /p:sld[1]/p:cSld[1]/p:spTree[1]/p:sp[1]")
}

fn error(result: Result<()>) -> String {
    format!("{:#}", result.unwrap_err())
}

fn edit_args(path: &str, dry_run: bool) -> EditArgs {
    EditArgs {
        batch: PathBuf::from("/batch.json"),
        dry_run,
        fail_on_warnings: false,
        file: PathBuf::from(path),
        output: Some(PathBuf::from("/out")),
    }
}

/// The status of the batch `operations` on the file at `path`, written to `/out`, and what the
/// command prints.
fn edit(system: &MemorySystem, path: &str, operations: &Value) -> (u8, Value) {
    batch(system, operations);
    let mut out = Vec::new();
    let status = cmd_edit(system, &edit_args(path, false), &mut out).unwrap();
    (status, serde_json::from_slice(&out).unwrap())
}

/// Apply the batch `operations` to the file at `path`, in place.
fn commit(system: &MemorySystem, path: &str, operations: &Value) {
    batch(system, operations);
    let args = EditArgs {
        output: None,
        ..edit_args(path, false)
    };
    let mut out = Vec::new();
    let status = cmd_edit(system, &args, &mut out).unwrap();
    assert_eq!(status, 0, "{}", String::from_utf8_lossy(&out));
}

fn is_written(system: &MemorySystem) -> bool {
    ready_now(system.exists(Path::new("/out"))).unwrap()
}

fn outline(system: &MemorySystem, path: &str, json: bool) -> String {
    let file = PathBuf::from(path);
    let mut out = Vec::new();
    cmd_outline(system, &EditorArgs { file, json }, &mut out).unwrap();
    String::from_utf8(out).unwrap()
}

fn comments(system: &MemorySystem, path: &str, json: bool) -> String {
    let file = PathBuf::from(path);
    let mut out = Vec::new();
    cmd_comments(system, &EditorArgs { file, json }, &mut out).unwrap();
    String::from_utf8(out).unwrap()
}

fn search_args(path: &str, text: &str, formulas: bool) -> SearchArgs {
    SearchArgs {
        file: PathBuf::from(path),
        formulas,
        how: MatchArgs {
            case_sensitive: false,
            regex: false,
        },
        json: false,
        text: text.to_owned(),
    }
}

fn search(system: &MemorySystem, args: &SearchArgs) -> String {
    let mut out = Vec::new();
    cmd_search(system, args, &mut out).unwrap();
    String::from_utf8(out).unwrap()
}

fn read_args(path: &str, target: Option<&str>, format: BlockForm) -> ReadArgs {
    ReadArgs {
        file: PathBuf::from(path),
        format,
        limit: 50,
        offset: 0,
        target: target.map(str::to_owned),
    }
}

fn read(system: &MemorySystem, args: &ReadArgs) -> Value {
    let mut out = Vec::new();
    cmd_read(system, args, &mut out).unwrap();
    serde_json::from_slice(&out).unwrap()
}

fn unread(system: &MemorySystem, path: &str, target: Option<&str>, format: BlockForm) -> String {
    let mut out = Vec::new();
    let result = cmd_read(system, &read_args(path, target, format), &mut out);
    assert_eq!(out, b"");
    error(result)
}

#[test]
fn each_command_works_on_a_workbook() {
    let system = MemorySystem::new();
    workbook(&system, BOOK, SpreadsheetKind::Workbook);
    let values = json!([
        ["Hello", 2_u32, {"formula": "B1*2"}],
        ["World"],
    ]);
    let (status, applied) = edit(
        &system,
        BOOK,
        &json!([{"op": "set_cells", "at": "Sheet1!A1", "values": values}]),
    );
    assert_eq!(status, 0);
    assert_eq!(applied["committed"], true);
    assert_eq!(
        outline(&system, "/out", false),
        "Sheet1!\tsheet\tSheet1\tvisible\n"
    );
    let sheets: Value = serde_json::from_str(&outline(&system, "/out", true)).unwrap();
    assert_eq!(sheets["sheets"][0]["name"], "Sheet1");
    assert_eq!(
        search(&system, &search_args("/out", "LL", false)),
        "Sheet1!A1\t@2\t@4\tll\n"
    );
    let cells = read(
        &system,
        &read_args("/out", Some("Sheet1!A1:C2"), BlockForm::Json),
    );
    assert_eq!(cells["total"], 2_u32);
    assert_eq!(cells["page"][0][0]["value"], "Hello");
    assert_eq!(cells["page"][0][2]["value"], 4_u32);
    let table = read(
        &system,
        &ReadArgs {
            offset: 1,
            ..read_args("/out", Some("Sheet1!"), BlockForm::Markdown)
        },
    );
    assert_eq!(
        table["page"],
        "|   | A     | B | C |\n|---|-------|---|---|\n| 2 | World |   |   |\n"
    );
    assert_eq!(comments(&system, "/out", false), "");
    assert_eq!(comments(&system, "/out", true), "[]\n");
}

#[test]
fn each_command_works_on_a_presentation() {
    let system = MemorySystem::new();
    deck(&system, PresentationKind::Presentation, &["Before"]);
    let (status, applied) = edit(
        &system,
        DECK,
        &json!([{"op": "set_text", "shape": text_box(1), "markdown": "Good **night**"}]),
    );
    assert_eq!(status, 0);
    assert_eq!(applied["committed"], true);
    assert_eq!(
        outline(&system, "/out", false),
        "1\tslide\tGood night\tblank\n"
    );
    let run = format!("{}/p:txBody[1]/a:p[1]/a:r[2]", text_box(1));
    assert_eq!(
        search(&system, &search_args("/out", "NIGHT", false)),
        format!("1\t{run} @0\t{run} @5\tnight\n")
    );
    let slides = read(&system, &read_args("/out", Some("1"), BlockForm::Markdown));
    assert_eq!(slides["blocks"][0]["address"], text_box(1));
    assert_eq!(slides["blocks"][0]["content"], "# Good night");
    assert_eq!(comments(&system, "/out", false), "");
}

#[test]
fn the_content_type_decides_the_editor_and_not_the_name() {
    let system = MemorySystem::new();
    workbook(&system, "/book.docx", SpreadsheetKind::Workbook);
    assert!(outline(&system, "/book.docx", false).ends_with("\tsheet\tSheet1\tvisible\n"));
}

#[test]
fn a_batch_keeps_every_kind_of_workbook_and_presentation() {
    for kind in SpreadsheetKind::ALL {
        let system = MemorySystem::new();
        workbook(&system, BOOK, kind);
        let set = json!([{"op": "set_cells", "at": "Sheet1!A1", "values": [["x"]]}]);
        let (status, printed) = edit(&system, BOOK, &set);
        assert_eq!(status, 0, "{kind:?}: {printed}");
        assert_eq!(
            open(&system, "/out").content_type(&part(WORKBOOK)),
            Some(kind.main_content_type())
        );
    }
    for kind in PresentationKind::ALL {
        let system = MemorySystem::new();
        deck(&system, kind, &["Before"]);
        let set = json!([{"op": "set_text", "shape": text_box(1), "markdown": "After"}]);
        let (status, printed) = edit(&system, DECK, &set);
        assert_eq!(status, 0, "{kind:?}: {printed}");
        assert_eq!(
            open(&system, "/out").content_type(&part(PRESENTATION)),
            Some(kind.main_content_type())
        );
    }
}

#[test]
fn a_batch_keeps_the_macro_part_byte_for_byte() {
    const MACROS: &str = "/xl/vbaProject.bin";
    let system = MemorySystem::new();
    let mut xlsx = Xlsx::new(SpreadsheetKind::MacroEnabledWorkbook).unwrap();
    let macros: Vec<u8> = (0..=u8::MAX).collect();
    let package = xlsx.package_mut();
    package
        .set_part_bytes(&part(MACROS), vba_project::CONTENT_TYPE, &macros)
        .unwrap();
    package
        .relate(
            Some(&part(WORKBOOK)),
            &part(MACROS),
            vba_project::RELATIONSHIP_TYPE.transitional,
        )
        .unwrap();
    write(&system, BOOK, xlsx.package());
    let set = json!([{"op": "set_cells", "at": "Sheet1!A1", "values": [["x"]]}]);
    assert_eq!(edit(&system, BOOK, &set).0, 0);
    let saved = open(&system, "/out");
    assert_eq!(
        saved.content_type(&part(WORKBOOK)),
        Some("application/vnd.ms-excel.sheet.macroEnabled.main+xml")
    );
    assert_eq!(saved.part_bytes(&part(MACROS)).unwrap(), macros);
}

#[test]
fn a_dry_run_on_a_workbook_writes_nothing() {
    let system = MemorySystem::new();
    workbook(&system, BOOK, SpreadsheetKind::Workbook);
    batch(
        &system,
        &json!([{"op": "set_cells", "at": "Sheet1!A1", "values": [["x"]]}]),
    );
    let mut out = Vec::new();
    assert_eq!(
        cmd_edit(&system, &edit_args(BOOK, true), &mut out).unwrap(),
        0
    );
    assert!(!is_written(&system));
}

#[test]
fn read_refuses_a_target_of_another_kind() {
    let system = MemorySystem::new();
    workbook(&system, BOOK, SpreadsheetKind::Workbook);
    deck(&system, PresentationKind::Presentation, &["One"]);
    report_file(&system);
    for (path, target, expected) in [
        (
            DECK,
            "Data!A1",
            "/deck.pptx is a PowerPoint presentation, which a cell reference does not name",
        ),
        (
            BOOK,
            "3",
            "/book.xlsx is an Excel workbook, which a slide number does not name",
        ),
        (
            REPORT,
            "Data!A1",
            "/report.docx is a Word document, which a cell reference does not name",
        ),
        (
            REPORT,
            "3",
            "/report.docx is a Word document, which a slide number does not name",
        ),
    ] {
        assert_eq!(
            unread(&system, path, Some(target), BlockForm::Json),
            expected
        );
    }
}

#[test]
fn read_refuses_a_target_of_no_form() {
    let system = MemorySystem::new();
    workbook(&system, BOOK, SpreadsheetKind::Workbook);
    for target in ["Data", "", "Q1 sales!B2", "'Q1 sales'!A1 B2", "-1"] {
        assert_eq!(
            unread(&system, BOOK, Some(target), BlockForm::Json),
            format!("`{target}` is not {FORMS}")
        );
    }
    let huge = "99999999999";
    assert!(
        unread(&system, BOOK, Some(huge), BlockForm::Json)
            .starts_with("`99999999999` is no slide number")
    );
}

#[test]
fn read_takes_a_quoted_sheet_name() {
    let system = MemorySystem::new();
    workbook(&system, BOOK, SpreadsheetKind::Workbook);
    commit(
        &system,
        BOOK,
        &json!([
            {"op": "rename_sheet", "sheet": "Sheet1", "name": "Ann's Q1 sales"},
            {"op": "set_cells", "at": "'Ann''s Q1 sales'!B2", "values": [["x"]]},
        ]),
    );
    let target = "'Ann''s Q1 sales'!B2";
    let cells = read(&system, &read_args(BOOK, Some(target), BlockForm::Json));
    assert_eq!(cells["page"][0][0]["value"], "x");
    assert!(outline(&system, BOOK, false).starts_with("'Ann''s Q1 sales'!"));
}

#[test]
fn edit_refuses_an_operation_of_another_kind() {
    let system = MemorySystem::new();
    workbook(&system, BOOK, SpreadsheetKind::Workbook);
    batch(
        &system,
        &json!([{"op": "add_slide", "layout": "blank", "after": 0_u32}]),
    );
    let mut out = Vec::new();
    let refused = cmd_edit(&system, &edit_args(BOOK, false), &mut out).unwrap_err();
    assert!(
        refused
            .to_string()
            .contains("no operation is called `add_slide`"),
        "{refused}"
    );
    assert!(!is_written(&system));
}

#[test]
fn edit_prints_the_findings_that_refuse_a_workbook_batch() {
    let system = MemorySystem::new();
    workbook(&system, BOOK, SpreadsheetKind::Workbook);
    let delete = json!([{"op": "delete", "target": "/xl/workbook.xml /workbook[1]/sheets[1]"}]);
    let (status, refused) = edit(&system, BOOK, &delete);
    assert_eq!(status, 1);
    assert_eq!(refused["committed"], false);
    assert!(
        refused["findings"].to_string().contains("x:sheets"),
        "{refused}"
    );
    assert!(!is_written(&system));
}

#[test]
fn read_with_no_target_pages_the_slides() {
    let system = MemorySystem::new();
    deck(
        &system,
        PresentationKind::Presentation,
        &["One", "Two", "Three"],
    );
    let args = ReadArgs {
        limit: 1,
        offset: 1,
        ..read_args(DECK, None, BlockForm::Json)
    };
    let slides = read(&system, &args);
    assert_eq!(slides["total"], 3_u32);
    assert_eq!(slides["blocks"].as_array().unwrap().len(), 1);
    assert_eq!(slides["blocks"][0]["address"], text_box(2));
    workbook(&system, BOOK, SpreadsheetKind::Workbook);
    report_file(&system);
    for (path, kind) in [(BOOK, "an Excel workbook"), (REPORT, "a Word document")] {
        assert_eq!(
            unread(&system, path, None, BlockForm::Json),
            format!("{path} is {kind}, so `read` needs a second argument: {FORMS}")
        );
    }
}

#[test]
fn read_with_an_address_gives_the_child_elements_as_json() {
    let system = MemorySystem::new();
    workbook(&system, BOOK, SpreadsheetKind::Workbook);
    deck(&system, PresentationKind::Presentation, &["One"]);
    let sheets = "/xl/workbook.xml /workbook[1]/sheets[1]";
    let slides = "/ppt/presentation.xml /p:presentation[1]/p:sldIdLst[1]";
    for (path, target, child) in [(BOOK, sheets, "/sheet[1]"), (DECK, slides, "/p:sldId[1]")] {
        let held = read(&system, &read_args(path, Some(target), BlockForm::Json));
        assert_eq!(held["total"], 1_u32);
        assert_eq!(held["blocks"][0]["address"], format!("{target}{child}"));
        assert_eq!(
            unread(&system, path, Some(target), BlockForm::Markdown),
            "an address on a workbook or a presentation reads as JSON; use `-f json`"
        );
    }
}

#[test]
fn search_reads_formulas_only_when_asked() {
    let system = MemorySystem::new();
    workbook(&system, BOOK, SpreadsheetKind::Workbook);
    let values = json!([[null, 2_u32, {"formula": "B1*2"}]]);
    commit(
        &system,
        BOOK,
        &json!([{"op": "set_cells", "at": "Sheet1!A1", "values": values}]),
    );
    assert_eq!(search(&system, &search_args(BOOK, "B1*2", false)), "");
    assert_eq!(
        search(&system, &search_args(BOOK, "B1*2", true)),
        "Sheet1!C1\t@0\t@4\tB1*2\tformula\n"
    );
    report_file(&system);
    let mut out = Vec::new();
    let refused = cmd_search(&system, &search_args(REPORT, "one", true), &mut out);
    assert_eq!(
        error(refused),
        "/report.docx is a Word document, which has no formulas to search"
    );
}

#[test]
fn a_hidden_sheet_marks_its_line_and_its_matches() {
    let system = MemorySystem::new();
    workbook(&system, BOOK, SpreadsheetKind::Workbook);
    commit(
        &system,
        BOOK,
        &json!([
            {"op": "add_sheet", "name": "Kept", "after": "Sheet1"},
            {"op": "set_cells", "at": "Kept!A1", "values": [["x"]]},
        ]),
    );
    let mut package = open(&system, BOOK);
    let main =
        text_of(&package, WORKBOOK).replace(r#"name="Kept""#, r#"name="Kept" state="veryHidden""#);
    let kind = SpreadsheetKind::Workbook.main_content_type();
    package
        .set_part_bytes(&part(WORKBOOK), kind, main.as_bytes())
        .unwrap();
    write(&system, BOOK, &package);
    let lines = outline(&system, BOOK, false);
    assert!(lines.ends_with("\tsheet\tKept\thidden\n"), "{lines}");
    assert_eq!(
        search(&system, &search_args(BOOK, "x", false)),
        "Kept!A1\t@0\t@1\tx\thidden\n"
    );
}

#[test]
fn comments_prints_threads_replies_and_notes_of_a_workbook() {
    let system = MemorySystem::new();
    workbook(&system, BOOK, SpreadsheetKind::Workbook);
    commit(
        &system,
        BOOK,
        &json!([
            {"op": "add_comment", "cell": "Sheet1!A1", "kind": "threaded", "author": "Ana",
             "text": "Why?"},
            {"op": "add_comment", "cell": "Sheet1!B2", "kind": "note", "author": "Bo",
             "text": "Two\nlines"},
        ]),
    );
    let listed: Value = serde_json::from_str(&comments(&system, BOOK, true)).unwrap();
    assert_eq!(listed[0]["kind"], "threaded");
    assert_eq!(listed[1]["kind"], "note");
    let thread = listed[0]["id"].as_str().unwrap();
    commit(
        &system,
        BOOK,
        &json!([
            {"op": "reply_comment", "comment": thread, "author": "Bo", "text": "Because"},
            {"op": "resolve_comment", "comment": thread, "resolved": true},
        ]),
    );
    let after: Value = serde_json::from_str(&comments(&system, BOOK, true)).unwrap();
    let reply = after[0]["replies"][0]["id"].as_str().unwrap();
    assert_eq!(
        comments(&system, BOOK, false),
        [
            format!("Sheet1!A1\tthreaded\t{thread}\tAna\tresolved\tWhy?\n"),
            format!("Sheet1!A1\treply\t{reply}\tBo\tresolved\tBecause\n"),
            "Sheet1!B2\tnote\tnote:Sheet1!B2\tBo\topen\tTwo lines\n".to_owned(),
        ]
        .concat()
    );
}

#[test]
fn comments_prints_both_kinds_of_a_presentation() {
    let system = MemorySystem::new();
    deck(&system, PresentationKind::Presentation, &["One", "Two"]);
    commit(
        &system,
        DECK,
        &json!([
            {"op": "add_comment", "slide": 2_u32, "kind": "modern", "author": "Ana",
             "text": "Why?"},
            {"op": "add_comment", "slide": 2_u32, "kind": "legacy", "author": "Bo",
             "text": "Old"},
        ]),
    );
    let listed: Value = serde_json::from_str(&comments(&system, DECK, true)).unwrap();
    assert_eq!(listed[0]["kind"], "modern");
    assert_eq!(listed[1]["kind"], "legacy");
    let thread = listed[0]["id"].as_str().unwrap();
    commit(
        &system,
        DECK,
        &json!([{"op": "reply_comment", "comment": thread, "author": "Bo", "text": "So"}]),
    );
    let after: Value = serde_json::from_str(&comments(&system, DECK, true)).unwrap();
    let reply = after[0]["replies"][0]["id"].as_str().unwrap();
    assert_eq!(
        comments(&system, DECK, false),
        [
            format!("2\tmodern\t{thread}\tAna\topen\tWhy?\n"),
            format!("2\treply\t{reply}\tBo\topen\tSo\n"),
            "2\tlegacy\tlegacy:0:1\tBo\topen\tOld\n".to_owned(),
        ]
        .concat()
    );
}

#[test]
fn outline_lists_the_slides_and_then_the_sections() {
    let system = MemorySystem::new();
    deck(
        &system,
        PresentationKind::Presentation,
        &["One", "Two", "Three"],
    );
    commit(
        &system,
        DECK,
        &json!([{"op": "add_section", "name": "Rest", "before": 2_u32}]),
    );
    assert_eq!(
        outline(&system, DECK, false),
        concat!(
            "1\tslide\tOne\tblank\n",
            "2\tslide\tTwo\tblank\n",
            "3\tslide\tThree\tblank\n",
            "1\tsection\tDefault Section\t1\n",
            "2\tsection\tRest\t2\n",
        )
    );
    let listed: Value = serde_json::from_str(&outline(&system, DECK, true)).unwrap();
    assert_eq!(listed["slides"].as_array().unwrap().len(), 3);
    assert_eq!(listed["slides"][2]["title"], "Three");
    assert_eq!(
        listed["sections"][1],
        json!({"number": 2_u32, "name": "Rest", "slides": [2_u32, 3_u32]})
    );
}

#[test]
fn edit_leaves_the_moment_to_excel() {
    let system = MemorySystem::new();
    workbook(&system, BOOK, SpreadsheetKind::Workbook);
    let today = json!([[{"formula": "TODAY()"}]]);
    let set = json!([{"op": "set_cells", "at": "Sheet1!A1", "values": today}]);
    assert_eq!(edit(&system, BOOK, &set).0, 0);
    let main = text_of(&open(&system, "/out"), WORKBOOK);
    let calculation = main
        .split_once("<calcPr")
        .and_then(|(_, rest)| rest.split_once('>'));
    assert!(
        calculation.is_some_and(|(written, _)| written.contains(r#"fullCalcOnLoad="1""#)),
        "{main}"
    );
}

#[test]
fn edit_converts_markdown_for_a_workbook_and_draws_mermaid_in_a_presentation() {
    let system = MemorySystem::new();
    workbook(&system, BOOK, SpreadsheetKind::Workbook);
    let markdown = "| A | B |\n|---|---|\n| 1 | two |\n";
    commit(
        &system,
        BOOK,
        &json!([{"op": "set_markdown", "at": "Sheet1!B2", "markdown": markdown}]),
    );
    let args = search_args(BOOK, "two", false);
    assert_eq!(search(&system, &args), "Sheet1!C3\t@0\t@3\ttwo\n");
    deck(&system, PresentationKind::Presentation, &["One"]);
    let diagram = "```mermaid\nflowchart LR\n  A --> B\n```";
    commit(
        &system,
        DECK,
        &json!([{"op": "add_picture", "slide": 1_u32, "picture": diagram}]),
    );
    let parts = open(&system, DECK).part_names().unwrap();
    assert!(
        parts.iter().any(|name| name.extension() == "svg"),
        "{parts:?}"
    );
}
