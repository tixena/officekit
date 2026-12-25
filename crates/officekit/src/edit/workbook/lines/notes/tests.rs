#![cfg(feature = "transitional")]

#[cfg(feature = "strict")]
use officekit_xml::packaging::package::OpenOptions;
use serde_json::json;

use crate::edit::text::child_text;
use crate::edit::tree::locations;
use crate::edit::workbook::WorkbookEditor;
use crate::edit::workbook::lines::tests::{change, changed, data_of, refused, values, with_part};
#[cfg(feature = "strict")]
use crate::edit::workbook::tests::{
    ABSOLUTE, copies, editor_with_findings, excel_strict, run, workbook,
};
use crate::edit::workbook::tests::{DATA, NAMESPACES, editor, part, root, xml};
#[cfg(feature = "strict")]
use crate::parts::drawings;
use crate::parts::{spreadsheet_comments, vml_drawing, worksheet_threaded_comments};
#[cfg(feature = "strict")]
use crate::validation::error::ErrorCode;
use crate::xlsx::Xlsx;
use crate::xlsx::reference::{LAST_COLUMN, LAST_ROW};

const COMMENTS: &str = "/xl/comments1.xml";
/// The drawing that holds the hidden copies of the boxes.
#[cfg(feature = "strict")]
const COPIES: &str = "/xl/drawings/drawing1.xml";
const THREADS: &str = "/xl/threadedComments/threadedComment1.xml";
const VML: &str = "/xl/drawings/vmlDrawing1.vml";

/// The box of the note on B3, as Excel 365 wrote it.
const BOX: &str = "2, 15, 1, 10, 4, 15, 5, 4";

/// The shape of a form control over rows 8 to 10, zero-based.
const BUTTON: &str = r##"<v:shape id="_x0000_s1099" type="#_x0000_t201" style="position:absolute"><x:ClientData ObjectType="Button"><x:Anchor>1, 5, 8, 6, 3, 7, 10, 8</x:Anchor></x:ClientData></v:shape>"##;

/// The thread on A5 and its reply.
const THREAD: &str = r#"<threadedComment ref="A5" dT="2026-12-22T10:00:00.00" personId="{11111111-1111-4111-8111-111111111111}" id="{22222222-2222-4222-8222-222222222222}"><text>Why?</text></threadedComment><threadedComment ref="A5" dT="2026-12-22T10:01:00.00" personId="{11111111-1111-4111-8111-111111111111}" id="{33333333-3333-4333-8333-333333333333}" parentId="{22222222-2222-4222-8222-222222222222}"><text>So.</text></threadedComment>"#;

/// The shape of the note on the zero-based `row` and `column`, its box at `anchor`.
fn shape(row: u32, column: u32, anchor: &str) -> String {
    format!(
        r##"<v:shape id="_x0000_s{}" type="#_x0000_t202" style="position:absolute;visibility:hidden" fillcolor="#ffffe1" o:insetmode="auto"><v:fill color2="#ffffe1"/><x:ClientData ObjectType="Note"><x:MoveWithCells/><x:SizeWithCells/><x:Anchor>{anchor}</x:Anchor><x:AutoFill>False</x:AutoFill><x:Row>{row}</x:Row><x:Column>{column}</x:Column></x:ClientData></v:shape>"##,
        1025 + row
    )
}

/// A workbook whose sheet `Data` has notes on `cells`, the VML shapes `shapes`, and the threaded
/// comments `threads` when there are any.
fn noted(cells: &[&str], shapes: &str, threads: &str) -> Xlsx {
    let comments: Vec<String> = cells
        .iter()
        .map(|cell| {
            format!(r#"<comment ref="{cell}" authorId="0"><text><t>Check</t></text></comment>"#)
        })
        .collect();
    let mut xlsx = with_part(
        data_of(r#"<sheetData/><legacyDrawing r:id="rId1"/>"#),
        (DATA, VML),
        (vml_drawing::CONTENT_TYPE, &vml_drawing::RELATIONSHIP_TYPE),
        &format!(
            r#"<xml xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" xmlns:x="urn:schemas-microsoft-com:office:excel"><v:shapetype id="_x0000_t202" coordsize="21600,21600" o:spt="202" path="m,l,21600r21600,l21600,xe"><v:stroke joinstyle="miter"/></v:shapetype>{shapes}</xml>"#
        ),
    );
    xlsx = with_part(
        xlsx,
        (DATA, COMMENTS),
        (
            spreadsheet_comments::CONTENT_TYPE,
            &spreadsheet_comments::RELATIONSHIP_TYPE,
        ),
        &format!(
            "<comments {NAMESPACES}><authors><author>Reviewer</author></authors><commentList>{}</commentList></comments>",
            comments.concat()
        ),
    );
    if threads.is_empty() {
        return xlsx;
    }
    with_part(
        xlsx,
        (DATA, THREADS),
        (
            worksheet_threaded_comments::CONTENT_TYPE,
            &worksheet_threaded_comments::RELATIONSHIP_TYPE,
        ),
        &format!(
            r#"<ThreadedComments xmlns="http://schemas.microsoft.com/office/spreadsheetml/2018/threadedcomments">{threads}</ThreadedComments>"#
        ),
    )
}

/// A workbook with a note on B3, and one with a thread and its reply on A5.
fn both() -> Xlsx {
    let shapes = [shape(2, 1, BOX), shape(4, 0, "1, 15, 3, 10, 3, 15, 7, 4")].concat();
    noted(&["B3", "A5"], &shapes, THREAD)
}

fn one() -> Xlsx {
    noted(&["B3"], &shape(2, 1, BOX), "")
}

/// The texts of the elements `local` of the VML part.
fn texts(editor: &WorkbookEditor, local: &str) -> Vec<String> {
    texts_of(editor, VML, local)
}

/// The texts of the elements `local` of the part `of`.
fn texts_of(editor: &WorkbookEditor, of: &str, local: &str) -> Vec<String> {
    locations(&root(editor, of))
        .into_iter()
        .filter(|(_, element)| &*element.name.local == local)
        .map(|(_, element)| child_text(element))
        .collect()
}

fn assert_note(editor: &WorkbookEditor, cell: &str, place: [&str; 2], anchor: &str) {
    assert_eq!(values(editor, COMMENTS, "comment", "ref"), [cell]);
    assert_eq!(
        [texts(editor, "Row"), texts(editor, "Column")].concat(),
        place
    );
    assert_eq!(texts(editor, "Anchor"), [anchor]);
}

fn holds(editor: &WorkbookEditor, name: &str) -> bool {
    editor.xlsx().package().contains(&part(name))
}

#[test]
fn a_note_and_its_shape_move_with_their_cell() {
    let of = |op: &str, line| changed(one(), op, &line, 1);
    let below = of("insert_rows", json!(3_i32));
    assert_note(&below, "B4", ["3", "1"], "2, 15, 2, 10, 4, 15, 6, 4");
    let above = of("delete_rows", json!(1_i32));
    assert_note(&above, "B2", ["1", "1"], "2, 15, 0, 10, 4, 15, 4, 4");
    let right = of("insert_columns", json!("A"));
    assert_note(&right, "C3", ["2", "2"], "3, 15, 1, 10, 5, 15, 5, 4");
    let left = of("delete_columns", json!("A"));
    assert_note(&left, "A3", ["2", "0"], "1, 15, 1, 10, 3, 15, 5, 4");
}

#[test]
fn nothing_else_of_the_parts_changes() {
    let before = editor(one());
    let after = changed(one(), "insert_rows", &json!(3_i32), 1);
    assert_eq!(
        xml(&after, VML),
        xml(&before, VML)
            .replace(BOX, "2, 15, 2, 10, 4, 15, 6, 4")
            .replace("<x:Row>2<", "<x:Row>3<")
    );
    assert_eq!(
        xml(&after, COMMENTS),
        xml(&before, COMMENTS).replace("B3", "B4")
    );
}

#[test]
fn a_change_under_the_box_leaves_the_note() {
    for (op, line) in [
        ("delete_rows", json!(4_i32)),
        ("insert_columns", json!("C")),
        ("delete_columns", json!("D")),
    ] {
        assert_note(&changed(one(), op, &line, 1), "B3", ["2", "1"], BOX);
    }
}

#[test]
fn a_box_stops_at_the_edge_of_the_sheet_with_its_height() {
    let xlsx = noted(&["B9"], &shape(8, 1, "2, 15, 2, 10, 4, 15, 6, 4"), "");
    let editor = changed(xlsx, "delete_rows", &json!(1_i32), 5);
    assert_note(&editor, "B4", ["3", "1"], "2, 15, 0, 10, 4, 15, 4, 4");
}

#[test]
fn a_thread_moves_with_its_reply_and_its_note() {
    let editor = changed(both(), "insert_rows", &json!(2_i32), 1);
    assert_eq!(
        values(&editor, THREADS, "threadedComment", "ref"),
        ["A6", "A6"]
    );
    assert_eq!(values(&editor, COMMENTS, "comment", "ref"), ["B4", "A6"]);
    assert_eq!(texts(&editor, "Row"), ["3", "5"]);
    assert_eq!(
        texts(&editor, "Anchor"),
        ["2, 15, 2, 10, 4, 15, 6, 4", "1, 15, 4, 10, 3, 15, 8, 4"]
    );
}

#[test]
fn a_comment_goes_with_its_cell_and_a_part_with_its_last_one() {
    let mut editor = editor(both());
    change(&mut editor, "delete_rows", &json!(5_i32), 1);
    assert!(!holds(&editor, THREADS));
    assert_note(&editor, "B3", ["2", "1"], BOX);
    assert!(xml(&editor, COMMENTS).contains("<author>Reviewer</author>"));

    change(&mut editor, "delete_rows", &json!(3_i32), 1);
    assert!(!holds(&editor, COMMENTS) && !holds(&editor, VML));
    assert!(!xml(&editor, DATA).contains("legacyDrawing"));
    let package = editor.xlsx().package();
    assert!(package.relationships_of(Some(&part(DATA))).is_empty());
}

#[test]
fn a_control_keeps_the_part_of_the_shapes() {
    let shapes = [&shape(2, 1, BOX), BUTTON].concat();
    let editor = changed(noted(&["B3"], &shapes, ""), "delete_rows", &json!(3_i32), 1);
    assert!(!holds(&editor, COMMENTS));
    assert!(xml(&editor, DATA).contains("legacyDrawing"));
    assert_eq!(values(&editor, VML, "shape", "id"), ["_x0000_s1099"]);
    assert_eq!(texts(&editor, "Anchor"), ["1, 5, 7, 6, 3, 7, 9, 8"]);
}

#[test]
fn a_note_with_no_shape_and_a_shape_with_no_note_move_alone() {
    let bare = changed(noted(&["B3"], "", ""), "insert_rows", &json!(1_i32), 1);
    assert_eq!(values(&bare, COMMENTS, "comment", "ref"), ["B4"]);
    assert!(holds(&bare, VML));
    let lone = changed(
        noted(&[], &shape(2, 1, BOX), ""),
        "insert_rows",
        &json!(1_i32),
        1,
    );
    assert_eq!(texts(&lone, "Row"), ["3"]);
    assert!(holds(&lone, COMMENTS));
}

#[test]
fn an_insert_that_pushes_a_comment_off_the_sheet_is_refused() {
    let thread = |cell: &str| THREAD.replace("A5", cell);
    for (op, line, cell, row, column) in [
        ("insert_rows", json!(9_i32), "A1048576", LAST_ROW - 1, 0),
        ("insert_columns", json!("C"), "XFD2", 1, LAST_COLUMN - 1),
    ] {
        let shape = shape(row, column, BOX);
        for xlsx in [
            noted(&[cell], "", ""),
            noted(&[], &shape, ""),
            noted(&[], "", &thread(cell)),
        ] {
            assert_eq!(
                refused(xlsx, op, &line, 1),
                format!(
                    "Data!{cell} holds a comment that would be pushed past the sheet's last row or column"
                )
            );
        }
    }
    let last = changed(
        noted(&["A1048576"], "", ""),
        "delete_rows",
        &json!(LAST_ROW),
        1,
    );
    assert!(!holds(&last, COMMENTS));
}

#[test]
fn the_anchor_of_a_comment_takes_the_lines_of_its_box() {
    let anchor = r#"<commentPr defaultSize="0"><anchor><from><xdr:col>2</xdr:col><xdr:colOff>3</xdr:colOff><xdr:row>1</xdr:row><xdr:rowOff>4</xdr:rowOff></from><to><xdr:col>4</xdr:col><xdr:colOff>5</xdr:colOff><xdr:row>5</xdr:row><xdr:rowOff>6</xdr:rowOff></to></anchor></commentPr>"#;
    let of = |shapes: &str| {
        let mut xlsx = noted(&["B3"], shapes, "");
        let held = String::from_utf8(xlsx.package().part_bytes(&part(COMMENTS)).unwrap()).unwrap();
        let written = held
            .replace("</text></comment>", &format!("</text>{anchor}</comment>"))
            .replace("<comments ", r#"<comments xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" "#);
        xlsx.package_mut()
            .set_part_bytes(
                &part(COMMENTS),
                spreadsheet_comments::CONTENT_TYPE,
                written.as_bytes(),
            )
            .unwrap();
        xlsx
    };
    let ends = |editor: &WorkbookEditor| {
        ["row", "rowOff", "col", "colOff"].map(|local| texts_of(editor, COMMENTS, local).join(" "))
    };
    for (shapes, inserted, deleted) in [
        (
            &*shape(2, 1, BOX),
            ["2 6", "4 6", "2 4", "3 5"],
            ["1 5", "4 6", "2 4", "3 5"],
        ),
        // With no shape each end moves with its own line.
        (
            "",
            ["1 6", "4 6", "2 4", "3 5"],
            ["1 5", "4 6", "2 4", "3 0"],
        ),
    ] {
        let rows = changed(of(shapes), "insert_rows", &json!(3_i32), 1);
        assert_eq!(ends(&rows), inserted);
        let columns = changed(of(shapes), "delete_columns", &json!("E"), 1);
        assert_eq!(ends(&columns), deleted);
    }
}

#[cfg(feature = "strict")]
#[test]
fn every_copy_excel_wrote_of_a_box_moves_with_its_note() {
    let of = |op: &str, line, count| changed(excel_strict(ABSOLUTE), op, &line, count);
    let ends = |editor: &WorkbookEditor, name: &str| {
        ["row", "rowOff", "col", "colOff"].map(|local| texts_of(editor, name, local).join(" "))
    };
    let below = of("insert_rows", json!(1_i32), 2);
    assert_note(&below, "A3", ["2", "0"], "1, 10, 2, 1, 3, 20, 6, 6");
    assert_eq!(
        ends(&below, COMMENTS),
        ["2 6", "12700 57150", "1 3", "95250 196850"]
    );
    assert_eq!(
        ends(&below, COPIES),
        ["2 6 6 9", "12700 57150 0 0", "1 3 5 7", "95250 196850 0 0"]
    );
    let right = of("insert_columns", json!("A"), 1);
    assert_note(&right, "B1", ["0", "1"], "2, 10, 0, 1, 4, 20, 4, 6");
    assert_eq!(ends(&right, COMMENTS)[2], "2 4");
    assert_eq!(ends(&right, COPIES)[2], "2 4 5 7");

    for (op, line) in [
        ("delete_rows", json!(3_i32)),
        ("delete_columns", json!("C")),
    ] {
        let under = of(op, line, 1);
        let before = editor(excel_strict(ABSOLUTE));
        for name in [COMMENTS, COPIES] {
            assert_eq!(ends(&under, name), ends(&before, name));
        }
    }
}

#[cfg(feature = "strict")]
#[test]
fn every_copy_the_editor_wrote_of_a_box_moves_and_goes_with_its_comment() {
    let bytes = workbook("").to_bytes_strict().unwrap();
    let mut editor = editor(Xlsx::from_bytes(bytes, OpenOptions::default()).unwrap());
    let add = |cell: &str, kind: &str| json!({"op": "add_comment", "cell": cell, "kind": kind, "text": "a", "author": "Reviewer"});
    run(
        &mut editor,
        &json!([add("Data!A3", "note"), add("Data!B9", "threaded")]),
        false,
    )
    .unwrap();
    let lines = |held: &WorkbookEditor, local: &str| {
        assert_eq!(
            copies(held).len(),
            values(held, COMMENTS, "comment", "ref").len()
        );
        texts_of(held, COPIES, local).join(" ")
    };
    assert_eq!(lines(&editor, "row"), "1 5 7 11");

    change(&mut editor, "insert_rows", &json!(1_i32), 2);
    assert_eq!(lines(&editor, "row"), "3 7 9 13");
    change(&mut editor, "insert_columns", &json!("A"), 1);
    assert_eq!(lines(&editor, "col"), "2 4 3 5");
    change(&mut editor, "delete_rows", &json!(5_i32), 1);
    assert_eq!(lines(&editor, "row"), "8 12");
    change(&mut editor, "delete_columns", &json!("C"), 1);
    assert!(!holds(&editor, COPIES) && !holds(&editor, COMMENTS));
    assert!(!xml(&editor, DATA).contains("<drawing"));
}

/// A Strict workbook with a note on `cell`, whose zero-based row is `line`, every copy of its box
/// from the row `first` to the row `last`.
#[cfg(feature = "strict")]
fn boxed((cell, line): (&str, u32), first: u32, last: u32) -> Xlsx {
    let mut xlsx = excel_strict("");
    for (name, content_type) in [
        (COMMENTS, spreadsheet_comments::CONTENT_TYPE),
        (COPIES, drawings::CONTENT_TYPE),
        (VML, vml_drawing::CONTENT_TYPE),
    ] {
        let held = String::from_utf8(xlsx.package().part_bytes(&part(name)).unwrap()).unwrap();
        let written = held
            .replace(r#"ref="A1""#, &format!(r#"ref="{cell}""#))
            .replace("<x:Row>0<", &format!("<x:Row>{line}<"))
            .replace("<xdr:row>0<", &format!("<xdr:row>{first}<"))
            .replace("<xdr:row>4<", &format!("<xdr:row>{last}<"))
            .replace(
                "1, 10, 0, 1, 3, 20, 4, 6",
                &format!("1, 10, {first}, 1, 3, 20, {last}, 6"),
            );
        xlsx.package_mut()
            .set_part_bytes(&part(name), content_type, written.as_bytes())
            .unwrap();
    }
    xlsx
}

/// Every copy of the box is on these zero-based rows and columns, with the offsets it had.
#[cfg(feature = "strict")]
fn assert_copies(editor: &WorkbookEditor, [top, bottom]: [u32; 2], [left, right]: [u32; 2]) {
    assert_eq!(
        texts(editor, "Anchor"),
        [format!("{left}, 10, {top}, 1, {right}, 20, {bottom}, 6")]
    );
    for name in [COMMENTS, COPIES] {
        assert_eq!(
            ["row", "rowOff", "col", "colOff"].map(|local| texts_of(editor, name, local).join(" ")),
            [
                format!("{top} {bottom}"),
                "12700 57150".to_owned(),
                format!("{left} {right}"),
                "95250 196850".to_owned(),
            ],
            "{name}"
        );
    }
}

#[cfg(feature = "strict")]
#[test]
fn every_copy_of_a_box_has_the_lines_of_its_shape() {
    let first = || boxed(("A1", 0), 0, 4);
    let under = changed(first(), "insert_rows", &json!(3_i32), 1);
    assert_copies(&under, [0, 4], [1, 3]);
    let beside = changed(first(), "insert_columns", &json!("C"), 2);
    assert_copies(&beside, [0, 4], [1, 3]);
    let right = changed(first(), "insert_columns", &json!("A"), 2);
    assert_copies(&right, [0, 4], [3, 5]);

    let low = boxed(("A1", 0), LAST_ROW - 6, LAST_ROW - 3);
    let edge = changed(low, "insert_rows", &json!(1_i32), 3);
    assert_copies(&edge, [LAST_ROW - 4, LAST_ROW - 1], [1, 3]);

    let above = changed(boxed(("A9", 8), 7, 11), "delete_rows", &json!(2_i32), 3);
    assert_copies(&above, [4, 8], [1, 3]);
}

#[cfg(feature = "strict")]
#[test]
fn a_comment_that_names_no_shape_takes_the_box_on_its_cell() {
    for id in ["0", "7"] {
        let mut xlsx = excel_strict("");
        let held = String::from_utf8(xlsx.package().part_bytes(&part(COMMENTS)).unwrap()).unwrap();
        let written = held.replace(r#"shapeId="1025""#, &format!(r#"shapeId="{id}""#));
        assert_ne!(written, held);
        xlsx.package_mut()
            .set_part_bytes(
                &part(COMMENTS),
                spreadsheet_comments::CONTENT_TYPE,
                written.as_bytes(),
            )
            .unwrap();
        let mut editor = editor_with_findings(xlsx, &[ErrorCode::CommentWithoutShape]);
        let insert =
            json!([{"op": "insert_rows", "sheet": "Data", "before": 3_i32, "count": 1_i32}]);
        run(&mut editor, &insert, false).unwrap();
        assert_eq!(texts_of(&editor, COMMENTS, "row"), ["0", "4"]);
    }
}

#[cfg(feature = "strict")]
#[test]
fn every_copy_excel_wrote_of_a_box_goes_with_its_deleted_note() {
    for (op, line) in [
        ("delete_rows", json!(1_i32)),
        ("delete_columns", json!("A")),
    ] {
        let alone = changed(excel_strict(""), op, &line, 1);
        for name in [COMMENTS, VML, COPIES] {
            assert!(!holds(&alone, name), "{name}");
        }
        let sheet = xml(&alone, DATA);
        for left in ["AlternateContent", "Choice", "legacyDrawing", "<drawing"] {
            assert!(!sheet.contains(left), "{left} in {sheet}");
        }
        let beside = changed(excel_strict(ABSOLUTE), op, &line, 1);
        assert!(!holds(&beside, VML));
        let copies = xml(&beside, COPIES);
        assert!(copies.contains(ABSOLUTE) && !copies.contains("AlternateContent"));
    }
}
