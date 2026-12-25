use alloc::borrow::ToOwned as _;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use officekit::edit::{
    CellPage, CellRange, EditError, Form, MarkdownCell, Page, WorkbookEditor,
    WorkbookMarkdown as _, WorkbookOperation,
};
use officekit::parts::kinds::SpreadsheetKind;
use officekit::parts::styles;
use officekit::validation::validator::Validator;
use officekit::xlsx::Xlsx;
use officekit_xml::name::OfficeVersion;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::ready::ready_now;
use os_shim::mock::MemorySystem;

use super::WorkbookCells;

const SHEET: &str = "/xl/worksheets/sheet1.xml";

/// Cell formats: 0 plain, 1 number format 14, 2 `$#,##0.00`.
const STYLES: &str = concat!(
    r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#,
    r#"<numFmts count="1"><numFmt numFmtId="164" formatCode="&quot;$&quot;#,##0.00"/></numFmts>"#,
    r#"<fonts count="1"><font><sz val="11"/></font></fonts>"#,
    r#"<fills count="1"><fill><patternFill patternType="none"/></fill></fills>"#,
    r#"<borders count="1"><border/></borders>"#,
    r#"<cellXfs count="3"><xf numFmtId="0"/><xf numFmtId="14"/><xf numFmtId="164"/></cellXfs>"#,
    "</styleSheet>",
);

fn part(name: &str) -> PartName {
    PartName::new(name).unwrap()
}

/// The editor over a workbook whose first sheet has the rows `rows`, with the formats of
/// [`STYLES`].
fn over(rows: &str) -> WorkbookEditor<WorkbookCells> {
    let mut xlsx = Xlsx::new(SpreadsheetKind::Workbook).unwrap();
    let main = xlsx.workbook_part().clone();
    let package = xlsx.package_mut();
    let sheet = format!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{rows}</sheetData></worksheet>"#
    );
    let kind = package.content_type(&part(SHEET)).unwrap().to_owned();
    package
        .set_part_bytes(&part(SHEET), &kind, sheet.as_bytes())
        .unwrap();
    let formats = part("/xl/styles.xml");
    package
        .set_part_bytes(&formats, styles::CONTENT_TYPE, STYLES.as_bytes())
        .unwrap();
    package
        .relate(
            Some(&main),
            &formats,
            styles::RELATIONSHIP_TYPE.transitional,
        )
        .unwrap();
    let editor = WorkbookEditor::open(xlsx, Validator::new(OfficeVersion::Microsoft365), false);
    assert_eq!(editor.findings(), []);
    editor.with_markdown(WorkbookCells::new())
}

fn text_cell(reference: &str, text: &str) -> String {
    format!(r#"<c r="{reference}" t="inlineStr"><is><t xml:space="preserve">{text}</t></is></c>"#)
}

/// `Hello`, 2 and `B1*2` in row 1, and `World` in `A2`.
fn page() -> String {
    format!(
        r#"<row r="1">{}<c r="B1"><v>2</v></c><c r="C1"><f>B1*2</f><v>4</v></c></row><row r="2">{}</row>"#,
        text_cell("A1", "Hello"),
        text_cell("A2", "World")
    )
}

/// The addresses `markdown` changes, written at `at`.
fn write(editor: &mut WorkbookEditor<WorkbookCells>, at: &str, markdown: &str) -> Vec<String> {
    let operations = [WorkbookOperation::SetMarkdown {
        at: CellRange::parse(at).unwrap(),
        markdown: markdown.to_owned(),
    }];
    let applied = ready_now(editor.apply(&MemorySystem::new(), &operations, false)).unwrap();
    assert_eq!(editor.findings(), []);
    applied.changed.iter().map(ToString::to_string).collect()
}

fn table(editor: &WorkbookEditor<WorkbookCells>, range: &str) -> String {
    let asked = CellRange::parse(range).unwrap();
    let read = editor.read(&asked, Form::Markdown, Page::new(0, 99));
    let CellPage::Markdown(text) = read.unwrap().page else {
        return String::new();
    };
    text
}

/// The `type` and `shown` of each cell of `range`, row by row, a space between them.
fn typed(editor: &WorkbookEditor<WorkbookCells>, range: &str) -> Vec<String> {
    let asked = CellRange::parse(range).unwrap();
    let read = editor.read(&asked, Form::Json, Page::new(0, 99)).unwrap();
    let CellPage::Json(rows) = read.page else {
        return Vec::new();
    };
    rows.iter()
        .flatten()
        .map(|cell| {
            let text = |key: &str| cell[key].as_str().unwrap().to_owned();
            format!("{} {}", text("type"), text("shown"))
        })
        .collect()
}

/// The runs of `cell`: `b` for bold, `i` for italic, `-` for neither, before the text.
fn shown(cell: &MarkdownCell) -> Vec<String> {
    cell.runs
        .iter()
        .map(|run| {
            let bold = if run.bold { "b" } else { "" };
            let italic = if run.italic { "i" } else { "" };
            let plain = if run.bold || run.italic { "" } else { "-" };
            format!("{bold}{italic}{plain}{}", run.text)
        })
        .collect()
}

/// The one cell `markdown` gives.
fn cell(markdown: &str) -> MarkdownCell {
    let rows = WorkbookCells::new().cells(markdown).unwrap();
    assert_eq!((rows.len(), rows[0].cells.len()), (1, 1), "{markdown}");
    rows[0].cells[0].clone()
}

/// The text of each cell of each row `markdown` gives.
fn texts(markdown: &str) -> Vec<Vec<String>> {
    WorkbookCells::new()
        .cells(markdown)
        .unwrap()
        .iter()
        .map(|row| {
            row.cells
                .iter()
                .map(|held| held.runs.iter().map(|run| run.text.as_str()).collect())
                .collect()
        })
        .collect()
}

fn refusal(markdown: &str) -> String {
    match WorkbookCells::new().cells(markdown) {
        Err(EditError::Markdown(reason)) => reason,
        other => format!("{other:?}"),
    }
}

#[test]
fn inline_formatting_is_runs() {
    assert_eq!(
        shown(&cell("**bold** and *it*")),
        ["bbold", "- and ", "iit"]
    );
    assert_eq!(shown(&cell("***both***")), ["biboth"]);
    assert_eq!(shown(&cell("~~x~~")), ["-~~x~~"]);
    assert_eq!(shown(&cell("a `*c*` <span>d</span>")), ["-a *c* d"]);
}

#[test]
fn lines_and_breaks_of_a_paragraph() {
    for (markdown, text) in [
        ("one\ntwo", "-one two"),
        ("one  \ntwo", "-one\ntwo"),
        ("one\\\ntwo", "-one\ntwo"),
        ("one<br>two<BR/>three<br />four", "-one\ntwo\nthree\nfour"),
        ("one<br>\ntwo", "-one\ntwo"),
        ("<br>", "-\n"),
        ("```rust\na  *b*\n\nc\n```", "-a  *b*\n\nc"),
        ("> one\r\n> *two*", "-one\n*two*"),
    ] {
        assert_eq!(shown(&cell(markdown)), [text], "{markdown}");
    }
}

#[test]
fn a_table_gives_its_rows_with_the_number_of_the_table() {
    let markdown = "| a | b |\n|---|---|\n| x<br>y | a\\|b |\n| 1 |\n\ntext\n\n| c |\n|---|\n";
    let rows = WorkbookCells::new().cells(markdown).unwrap();
    let kinds: Vec<(bool, Option<usize>)> =
        rows.iter().map(|row| (row.header, row.table)).collect();
    assert_eq!(
        kinds,
        [
            (true, Some(0)),
            (false, Some(0)),
            (false, Some(0)),
            (false, None),
            (true, Some(1))
        ]
    );
    let expected: [&[&str]; 5] = [&["a", "b"], &["x\ny", "a|b"], &["1", ""], &["text"], &["c"]];
    assert_eq!(texts(markdown), expected);
}

#[test]
fn a_list_gives_a_row_for_each_item() {
    let markdown = "- one\n\n  more\n  - in\n- two\n";
    assert_eq!(texts(markdown), [["one\nmore"], ["in"], ["two"]]);
    assert_eq!(
        texts("# Title\n\n## Under\n\n1. a\n"),
        [["Title"], ["Under"], ["a"]]
    );
}

#[test]
fn a_cell_holds_one_link() {
    let one = cell("see [**si**te](https://example.com)");
    assert_eq!(one.link.as_deref(), Some("https://example.com"));
    assert_eq!(shown(&one), ["-see ", "bsi", "-te"]);
    assert_eq!(
        shown(&cell("[](https://a.example)")),
        ["-https://a.example"]
    );
    assert_eq!(cell("[a](#Data!A1)").link.as_deref(), Some("#Data!A1"));
    assert_eq!(shown(&cell("[a](u) [b](u)")), ["-a b"]);
    assert_eq!(shown(&cell("[a\nb](u)")), ["-a b"]);
    let two = refusal("[a](https://a.example) [b](https://b.example)");
    assert!(two.contains("https://a.example and https://b.example"));
    assert_eq!(refusal("[a](#)"), "a link has no target");
}

#[test]
fn what_no_cell_holds_is_refused_by_name() {
    for (markdown, name) in [
        ("<div>x</div>", "an HTML block"),
        ("***", "a thematic break"),
        ("![a](b.png)", "a picture"),
        ("[![a](b.png)](u)", "a picture"),
        ("| a |\n|---|\n| ![a](b.png) |", "a picture"),
    ] {
        assert_eq!(refusal(markdown), format!("{name} has no cell to go to"));
    }
}

#[test]
fn a_table_and_other_blocks_go_down_from_the_cell() {
    let mut editor = over("");
    let markdown = "# Head\n\none\n\n42\n\n| Region | Total |\n|---|---|\n| **North** | 42 |\n| South | TRUE |\n";
    write(&mut editor, "Sheet1!A10", markdown);
    assert_eq!(
        typed(&editor, "Sheet1!A10:B15"),
        [
            "text Head",
            "blank ",
            "text one",
            "blank ",
            "number 42",
            "blank ",
            "text Region",
            "text Total",
            "text North",
            "number 42",
            "text South",
            "boolean TRUE",
        ]
    );
}

#[test]
fn a_page_with_one_change_writes_one_cell() {
    let rows = format!(
        r#"{}<row r="3"><c r="A3" s="1"><v>46373</v></c><c r="B3" s="2"><v>1234.5</v></c></row>"#,
        page()
    );
    let mut editor = over(&rows);
    let read = table(&editor, "Sheet1!A1:C3");
    assert!(read.contains("$1,234.50"));
    assert_eq!(write(&mut editor, "Sheet1!A1", &read), [""; 0]);
    let changed = write(&mut editor, "Sheet1!A1", &read.replace("Hello", "Hi"));
    assert_eq!(
        changed,
        [format!("{SHEET} /worksheet[1]/sheetData[1]/row[1]/c[1]")]
    );
    assert_eq!(
        table(&editor, "Sheet1!A1:C3").replace("Hi   ", "Hello"),
        read
    );
}

#[test]
fn shown_text_that_is_markdown_goes_back_unchanged() {
    for text in [
        "a*b*c",
        "# 3",
        "1. Scope",
        "12) x",
        "\n",
        "\n\n",
        "a\nb",
        "\na\n",
        "- x",
        "+ x",
        "-",
        "--",
        "---",
        "- - -",
        "-----",
        " --- ",
        "-- -",
        "--- x",
        "___",
        "***",
        "=",
        "===",
        "```",
        "~~~",
        "    code",
        " a ",
        "&lt;br&gt;",
        "&lt;div&gt;",
        "&amp;amp;",
        "[a](b)",
        "![a](b)",
        "[^1]: x",
        "a|b",
        r"a\b",
        "|",
        "https://example.com",
        "a@b.example",
        ":--",
        "+++",
        "$x$",
        ": x",
        "TRUE",
        "%%x%%",
        "{x}",
        "a\n# b",
        "a\n- b",
        "a\n---",
        "---\na",
        "a\n1. b",
        "==x==",
        "^x^",
        "http://a.example/_b_",
    ] {
        let mut editor = over(&format!(
            r#"<row r="1">{}<c r="B1"><v>1</v></c></row>"#,
            text_cell("A1", text)
        ));
        let read = table(&editor, "Sheet1!A1:B1");
        let given = WorkbookCells::new().cells(&read);
        assert!(given.is_ok(), "{text:?}: {given:?}");
        assert_eq!(write(&mut editor, "Sheet1!A1", &read), [""; 0], "{text:?}");
    }
}

#[test]
fn a_block_marker_in_a_cell_reads_back_as_text() {
    for text in [
        " - x",
        " 1. x",
        " 2) x",
        "  # x",
        " -",
        " +",
        " 1.",
        "##",
        "### x",
        "## ",
        "######",
        "####### x",
        "-\tx",
        "#3",
        "-item",
        "-5",
        "1234.5",
        " ---",
    ] {
        let editor = over(&format!(r#"<row r="1">{}</row>"#, text_cell("A1", text)));
        let rows = texts(&table(&editor, "Sheet1!A1"));
        // A table's cell holds no space around its text.
        assert_eq!(rows[1], ["1", text.trim()], "{text:?}");
    }
}
