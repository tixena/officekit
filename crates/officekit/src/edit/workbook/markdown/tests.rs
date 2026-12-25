#![cfg(feature = "transitional")]

#[cfg(feature = "strict")]
use officekit_xml::packaging::package::OpenOptions;
use officekit_xml::packaging::relationship::{RelationshipType, Target};
use officekit_xml::ready::ready_now;
use os_shim::mock::MemorySystem;
use serde_json::{Value, json};

use super::{MarkdownCell, MarkdownRow, MarkdownRun, WorkbookMarkdown, number};
use crate::edit::workbook::tests::{
    DATA, STRINGS, TABLE, editor, formula, held, part, run, sales, value, workbook, workbook_of,
    xml,
};
use crate::edit::{
    Applied, CellRange, EditError, Form, NoMarkdown, Page, Refused, WorkbookEditor,
    WorkbookOperation,
};
use crate::parts::kinds::SpreadsheetKind;
#[cfg(feature = "strict")]
use crate::xlsx::Xlsx;

/// `Hello`, 2 and `B1*2` in row 1, and `World` in `A2`.
const ROWS: &str = concat!(
    r#"<row r="1"><c r="A1" t="inlineStr"><is><t>Hello</t></is></c><c r="B1"><v>2</v></c><c r="C1"><f>B1*2</f><v>4</v></c></row>"#,
    r#"<row r="2"><c r="A2" t="inlineStr"><is><t>World</t></is></c></row>"#,
);

/// A converter of one line to a row: a line that starts with `|` is a table's, its cells parted by
/// `|`; any other is one cell. `b:x` is bold, `l:target:x` is a link, and `\n` is a line break.
struct Lines;

impl WorkbookMarkdown for Lines {
    fn cells(&self, markdown: &str) -> Result<Vec<MarkdownRow>, EditError> {
        let mut rows: Vec<MarkdownRow> = Vec::new();
        let mut tables = 0_usize;
        for line in markdown.lines().filter(|line| !line.starts_with("|-")) {
            let mut row = MarkdownRow::default();
            if let Some(inner) = line.strip_prefix('|') {
                row.header = rows.last().is_none_or(|before| before.table.is_none());
                tables += usize::from(row.header);
                row.table = Some(tables - 1);
                row.cells = inner
                    .trim_end_matches('|')
                    .split('|')
                    .map(cell_of)
                    .collect();
            } else {
                row.cells.push(cell_of(line));
            }
            rows.push(row);
        }
        Ok(rows)
    }
}

fn cell_of(written: &str) -> MarkdownCell {
    let mut cell = MarkdownCell::default();
    let mut shown = written.trim();
    if let Some((target, text)) = shown
        .strip_prefix("l:")
        .and_then(|rest| rest.rsplit_once(':'))
    {
        cell.link = Some(target.to_owned());
        shown = text;
    }
    let bold = shown.strip_prefix("b:");
    let text = bold.unwrap_or(shown).replace("\\n", "\n");
    if !text.is_empty() {
        cell.runs.push(MarkdownRun {
            bold: bold.is_some(),
            italic: false,
            text,
        });
    }
    cell
}

fn markdown(at: &str, text: &str) -> Value {
    json!({"op": "set_markdown", "at": at, "markdown": text})
}

/// `batch` applied through [`Lines`], and the editor after it.
fn apply(before: WorkbookEditor, batch: &Value) -> (WorkbookEditor, Result<Applied, Box<Refused>>) {
    let operations = WorkbookOperation::batch_from_json(batch).unwrap();
    let mut with = before.with_markdown(Lines);
    let applied = ready_now(with.apply(&MemorySystem::new(), &operations, false));
    (with.with_markdown(NoMarkdown), applied)
}

/// The editor after `text` is written at `at`, and the last step of each address changed.
fn write(before: WorkbookEditor, at: &str, text: &str) -> (WorkbookEditor, Vec<String>) {
    let (after, applied) = apply(before, &json!([markdown(at, text)]));
    let changed = applied
        .unwrap()
        .changed
        .iter()
        .filter_map(|address| {
            Some(
                address
                    .to_string()
                    .split_once("sheetData[1]/")?
                    .1
                    .to_owned(),
            )
        })
        .collect();
    assert_eq!(after.findings(), []);
    (after, changed)
}

fn refusal(before: WorkbookEditor, at: &str, text: &str) -> String {
    let (after, applied) = apply(before, &json!([markdown(at, text)]));
    let (index, error) = applied.unwrap_err().operation.unwrap();
    assert_eq!(index, 0);
    assert!(!xml(&after, DATA).contains("okmark"));
    error.to_string()
}

/// The addresses of the hyperlinks of the sheet `Data`, by relationship id.
fn addresses(editor: &WorkbookEditor) -> Vec<(String, String)> {
    editor
        .xlsx()
        .package()
        .related_by_type(Some(&part(DATA)), &RelationshipType::HYPERLINK)
        .unwrap()
        .into_iter()
        .filter_map(|related| match related.target {
            Target::External(address) => Some((related.id, address)),
            Target::Part(_) | _ => None,
        })
        .collect()
}

/// The children of the worksheet `Data` from `hyperlinks` to its end.
fn links(editor: &WorkbookEditor) -> String {
    let sheet = xml(editor, DATA);
    sheet[sheet.find("<hyperlinks").unwrap()..].to_owned()
}

#[test]
fn an_editor_with_no_converter_refuses_markdown_alone() {
    let mut without = editor(workbook(ROWS));
    let refused = run(&mut without, &json!([markdown("Data!A1", "x")]), false).unwrap_err();
    assert!(matches!(
        refused.operation,
        Some((0, EditError::NoMarkdown))
    ));
    let batch = json!([{"op": "set_cells", "at": "Data!B1", "values": [[5_i32]]}]);
    run(&mut without, &batch, false).unwrap();
    let range = CellRange::parse("Data!A1:C2").unwrap();
    let read = without.read(&range, Form::Markdown, Page::new(0, 9));
    assert!(read.unwrap().page.to_json().to_string().contains("10"));
}

#[test]
fn a_text_is_typed_as_an_entry_is() {
    for (written, read) in [
        ("42", Some(42.0_f64)),
        ("-3.5", Some(-3.5_f64)),
        ("1e3", Some(1_000.0_f64)),
        ("1.5E-1", Some(0.15_f64)),
        ("007", Some(7.0_f64)),
        ("1e999", None),
        ("1.", None),
        (".5", None),
        ("+1", None),
        ("1e", None),
        ("-", None),
        ("inf", None),
        ("NaN", None),
        ("1,000", None),
        ("2026-12-17", None),
    ] {
        assert_eq!(number(written), read, "{written}");
    }
    let table = "| a | b | c | d | e | f | g | h |\n| 42 | -3.5 | 1e3 | true | =SUM(A1:A3) | 2026-12-17 | | b:42 |";
    let rows = r#"<row r="2"><c r="G2"><v>9</v></c></row>"#;
    let (after, _) = write(editor(workbook(rows)), "Data!A1", table);
    let kinds = ["A2", "B2", "C2", "D2", "E2", "F2", "G2", "H2"].map(|reference| {
        let [kind, _, stored_formula, stored] = held(&after, DATA, reference);
        assert_eq!(stored_formula, None);
        (kind, stored)
    });
    assert_eq!(
        kinds[..3],
        [
            (None, Some("42".to_owned())),
            (None, Some("-3.5".to_owned())),
            (None, Some("1000".to_owned()))
        ]
    );
    assert_eq!(kinds[3], (Some("b".to_owned()), Some("1".to_owned())));
    assert!(
        [4, 5, 7]
            .iter()
            .all(|index: &usize| kinds[*index].0 == Some("s".to_owned()))
    );
    assert_eq!(kinds[6], (None, Some("9".to_owned())));
    let strings = xml(&after, STRINGS);
    assert!(strings.contains("<t>=SUM(A1:A3)</t>") && strings.contains("<t>2026-12-17</t>"));
}

#[test]
fn a_reads_own_table_changes_only_the_cells_whose_text_changed() {
    let page = "|  | A | B | C |\n|-|\n| 1 | Hello | 2 | 4 |\n| 2 | World | | |";
    let (same, untouched) = write(editor(workbook(ROWS)), "Data!Z9", page);
    assert_eq!(untouched, [""; 0]);
    assert_eq!(formula(&same, DATA, "C1"), Some("B1*2".to_owned()));

    let (after, changed) = write(same, "Data!Z9", &page.replace("| 2 | 4", "| 5 | 4"));
    assert_eq!(changed, ["row[1]/c[2]"]);
    assert_eq!(value(&after, "C1"), Some("10".to_owned()));

    let (one, single) = write(after, "Data!A1", "| | B |\n| 1 | 6 |");
    assert_eq!(single, ["row[1]/c[2]"]);
    assert_eq!(value(&one, "C1"), Some("12".to_owned()));
}

#[test]
fn a_reads_own_table_is_compared_with_what_the_batch_wrote_before() {
    let batch = json!([
        {"op": "set_cells", "at": "Data!B1", "values": [[{"formula": "1+1"}]]},
        {"op": "set_cells", "at": "Data!A2", "values": [["Moon"]]},
        markdown("Data!A1", "| | A |\n| 2 | Moon |"),
    ]);
    let (after, applied) = apply(editor(workbook(ROWS)), &batch);
    assert_eq!(applied.unwrap().changed.len(), 2);
    assert!(xml(&after, STRINGS).contains(r#"count="1" uniqueCount="1""#));
}

#[test]
fn a_table_that_names_no_run_of_columns_is_an_ordinary_one() {
    for (table, reference) in [
        ("| | A | C |\n| 1 | x | y |", "E2"),
        ("| | A |\n| 0 | x |", "E2"),
        ("| | A |\n| 01 | x |", "E2"),
        ("| | a |\n| 1 | x |", "E2"),
        ("| n | A |\n| 1 | x |", "E2"),
        ("| | XFD | |\n| 1 | x | y |", "E2"),
    ] {
        let (after, _) = write(editor(workbook("")), "Data!D1", table);
        assert_eq!(
            held(&after, DATA, reference)[0],
            Some("s".to_owned()),
            "{table}"
        );
    }
}

#[test]
fn the_blocks_around_a_reads_own_table_follow_each_other() {
    let blocks = "one\n| | A |\n| 1 | x |\n| 2 | y |\ntwo\n| h |\n| 3 |\n42";
    let (after, changed) = write(editor(workbook("")), "Data!C10", blocks);
    assert_eq!(changed.len(), 7);
    for (reference, kind) in [
        ("C10", Some("s".to_owned())),
        ("C11", Some("s".to_owned())),
        ("C12", Some("s".to_owned())),
    ] {
        assert_eq!(held(&after, DATA, reference)[0], kind);
    }
    assert_eq!(value(&after, "C13"), Some("3".to_owned()));
    assert_eq!(value(&after, "C14"), Some("42".to_owned()));
    assert_eq!(held(&after, DATA, "A2")[0], Some("s".to_owned()));
}

#[test]
fn formatting_is_kept_as_the_runs_of_a_shared_string() {
    let blocks = "b:North\nNorth\nb:North";
    let (after, _) = write(editor(workbook("")), "Data!A1", blocks);
    let expected = concat!(
        r#"count="3" uniqueCount="2"><si><r><rPr><b/></rPr><t>North</t></r></si>"#,
        "<si><t>North</t></si></sst>",
    );
    assert!(xml(&after, STRINGS).contains(expected));
    let indexes = ["A1", "A2", "A3"].map(|reference| value(&after, reference));
    assert_eq!(
        indexes,
        [
            Some("0".to_owned()),
            Some("1".to_owned()),
            Some("0".to_owned())
        ]
    );
}

#[test]
fn a_block_with_a_line_break_wraps_its_cell() {
    let blocks = "One\\nTwo\nb:One\\nTwo\n| h |\n| x |";
    let (after, _) = write(editor(workbook("")), "Data!A1", blocks);
    let formats = ["A1", "A2", "A3", "A4"].map(|reference| {
        let [_, format, _, _] = held(&after, DATA, reference);
        format
    });
    assert_eq!(
        formats,
        [Some("1".to_owned()), Some("1".to_owned()), None, None]
    );
    let styles = xml(&after, "/xl/styles.xml");
    assert!(
        styles.contains(r#"<alignment wrapText="1"/></xf></cellXfs>"#),
        "{styles}"
    );
}

#[test]
fn a_link_is_a_hyperlink_in_its_schema_place() {
    let data = concat!(
        r#"<sheetData/><mergeCells count="1"><mergeCell ref="F1:G2"/></mergeCells>"#,
        r#"<pageMargins left="1" right="1" top="1" bottom="1" header="1" footer="1"/>"#,
    );
    let kind = SpreadsheetKind::Workbook;
    let before = editor(workbook_of(kind, data, "<sheetData/>", ""));
    let blocks = "l:https://a.example:site\nl:#Data!A1:there";
    let (first, _) = write(before, "Data!A1", blocks);
    let [(id, address)] = <[_; 1]>::try_from(addresses(&first)).unwrap();
    assert_eq!(address, "https://a.example");
    let expected = format!(
        r#"<hyperlinks><hyperlink ref="A1" r:id="{id}"/><hyperlink ref="A2" location="Data!A1"/></hyperlinks><pageMargins"#
    );
    assert!(links(&first).starts_with(&expected));

    let (second, _) = write(first, "Data!A1", "l:https://b.example:site");
    let [(new, other)] = <[_; 1]>::try_from(addresses(&second)).unwrap();
    assert_eq!(other, "https://b.example");
    let replaced = format!(
        r#"<hyperlinks><hyperlink ref="A2" location="Data!A1"/><hyperlink ref="A1" r:id="{new}"/></hyperlinks>"#
    );
    assert!(links(&second).starts_with(&replaced));
}

#[test]
fn a_replaced_hyperlink_leaves_a_relationship_another_names() {
    let shared = concat!(
        r#"<sheetData/><hyperlinks><hyperlink ref="A1" r:id="rId1"/>"#,
        r#"<hyperlink ref="A2" r:id="rId1"/></hyperlinks>"#,
    );
    let mut xlsx = workbook_of(SpreadsheetKind::Workbook, shared, "<sheetData/>", "");
    let kind = RelationshipType::HYPERLINK.transitional;
    xlsx.package_mut()
        .relate_external(Some(&part(DATA)), "https://a.example", kind)
        .unwrap();
    let (after, _) = write(editor(xlsx), "Data!A1", "l:https://b.example:site");
    assert_eq!(addresses(&after).len(), 2);
    let (last, _) = write(after, "Data!A2", "l:https://b.example:site");
    let left: Vec<String> = addresses(&last).into_iter().map(|(_, to)| to).collect();
    assert_eq!(left, ["https://b.example", "https://b.example"]);
}

#[test]
fn the_refusals_of_a_cell_write_hold() {
    let data = concat!(
        r#"<sheetData><row r="1"><c r="B1"><f t="array" ref="B1:B3">{1;2;3}</f><v>1</v></c></row>"#,
        r#"<row r="2"><c r="B2"><v>2</v></c></row><row r="3"><c r="B3"><v>3</v></c></row></sheetData>"#,
        r#"<mergeCells count="1"><mergeCell ref="F1:G2"/></mergeCells>"#,
    );
    let build = || {
        let kind = SpreadsheetKind::Workbook;
        editor(workbook_of(kind, data, "<sheetData/>", ""))
    };
    let merged = "Data!F1:G2 is a merged range, and only its first cell takes a value";
    let array = "Data!B1:B3 is the range of an array formula, which changes only as a whole";
    let near = "Data!XFD1048576 is too near the sheet's last row or column for the values";
    for (at, written, reason) in [
        ("Data!F1", "| a | b |", merged),
        ("Data!B1", "| | B |\n| 1 | 7 |\n| 2 | 2 |\n| 3 | 9 |", array),
        ("Data!XFD1048576", "one\ntwo", near),
        ("Data!XFD1048576", "| a | b |", near),
        ("Data!A1:B2", "one", "Data!A1:B2 is not one cell"),
    ] {
        assert_eq!(refusal(build(), at, written), reason);
    }
    let whole = "| | B |\n| 1 | 7 |\n| 2 | 8 |\n| 3 | 9 |";
    let (after, _) = write(build(), "Data!A1", whole);
    assert_eq!(formula(&after, DATA, "B1"), None);
    assert!(refusal(after, "None!A1", "x").starts_with("no worksheet is called `None`"));
}

#[test]
fn a_text_in_a_tables_header_names_its_column() {
    let (after, _) = write(editor(sales()), "Data!B1", "Net");
    assert!(xml(&after, TABLE).contains(r#"name="Net""#));
    assert_eq!(
        formula(&after, DATA, "C2"),
        Some("Sales[[#This Row],[Net]]*2".to_owned())
    );
}

#[cfg(feature = "strict")]
#[test]
fn a_strict_workbook_takes_a_link_in_its_class() {
    let bytes = workbook(ROWS).to_bytes_strict().unwrap();
    let options = OpenOptions::default();
    let xlsx = Xlsx::from_bytes(bytes, options).unwrap();
    let (after, _) = write(editor(xlsx), "Data!A4", "l:https://a.example:site");
    let package = after.xlsx().package();
    let related = package.related(Some(&part(DATA))).unwrap();
    assert_eq!(related[0].type_uri, RelationshipType::HYPERLINK.strict);
    assert!(links(&after).contains(r#"ref="A4""#));
}
