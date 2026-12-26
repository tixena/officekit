#![cfg(feature = "transitional")]

use core::time::Duration;
use std::time::SystemTime;

#[cfg(feature = "strict")]
use officekit_xml::name::OfficeVersion;
#[cfg(feature = "strict")]
use officekit_xml::packaging::package::OpenOptions;
use officekit_xml::packaging::relationship::{RelationshipType, Target};
use officekit_xml::ready::ready_now;
use os_shim::mock::MemorySystem;
use serde_json::{Value, json};

use super::thread_note;
#[cfg(feature = "strict")]
use crate::edit::workbook::tests::{ABSOLUTE, copies, editor_with_findings, excel_strict};
use crate::edit::workbook::tests::{
    DATA, MAIN, OTHER, editor, part, refusal, relate, run, workbook, workbook_of, xml,
};
use crate::edit::{EditError, WorkbookComment, WorkbookEditor, WorkbookOperation};
#[cfg(feature = "strict")]
use crate::parts::drawings;
use crate::parts::kinds::SpreadsheetKind;
use crate::parts::{spreadsheet_comments, vml_drawing, worksheet};
#[cfg(feature = "strict")]
use crate::validation::error::ErrorCode;
#[cfg(feature = "strict")]
use crate::validation::validator::Validator;
use crate::xlsx::Xlsx;

/// The drawing that holds the hidden copies of the boxes.
#[cfg(feature = "strict")]
const COPIES: &str = "/xl/drawings/drawing1.xml";
const DRAWING: &str = "/xl/drawings/vmlDrawing1.vml";
const NOTES: &str = "/xl/comments1.xml";
const PERSONS: &str = "/xl/persons/person.xml";
const THREADS: &str = "/xl/threadedComments/threadedComment1.xml";

/// The text of the thread most tests start.
const FIRST: &str = "First thread";

/// A button, as the drawing of a sheet with a form control holds it.
const BUTTON: &str = concat!(
    r##"<v:shape id="_x0000_s1025" type="#_x0000_t201" style="position:absolute;z-index:1">"##,
    r#"<x:ClientData ObjectType="Button"><x:Anchor>1, 0, 1, 0, 2, 0, 2, 0</x:Anchor>"#,
    "</x:ClientData></v:shape>",
);

/// The block that gives a reader with no VML the box of a note on A1.
#[cfg(feature = "strict")]
const FALLBACK: &str = concat!(
    r#"<mc:Choice xmlns:v="urn:schemas-microsoft-com:vml" Requires="v"/><mc:Fallback>"#,
    r#"<commentPr defaultSize="0" autoFill="0" autoLine="0"><anchor><from><xdr:col>1</xdr:col>"#,
    "<xdr:colOff>95250</xdr:colOff><xdr:row>0</xdr:row><xdr:rowOff>9525</xdr:rowOff></from>",
    "<to><xdr:col>3</xdr:col><xdr:colOff>190500</xdr:colOff><xdr:row>4</xdr:row>",
    "<xdr:rowOff>57150</xdr:rowOff></to></anchor></commentPr></mc:Fallback></mc:AlternateContent>",
    "</comment>",
);

fn add(cell: &str, kind: &str, text: &str) -> Value {
    json!({"op": "add_comment", "cell": cell, "kind": kind, "text": text, "author": "Reviewer"})
}

fn answer(thread: &str, text: &str) -> Value {
    json!({"op": "reply_comment", "comment": thread, "text": text, "author": "Reviewer"})
}

/// The editor over a workbook with a thread on `Data!A1` that starts with `first` and has the
/// replies `answers`.
fn answered(first: &str, answers: &[&str]) -> WorkbookEditor {
    let mut opened = after(&json!([add("Data!A1", "threaded", first)]));
    let id = first_id(&opened);
    let batch: Vec<Value> = answers.iter().map(|text| answer(&id, text)).collect();
    commit(&mut opened, &Value::from(batch));
    opened
}

fn delete(name: &str) -> Value {
    json!({"op": "delete_comment", "comment": name})
}

/// The editor over an empty workbook, once `operations` have run.
fn after(operations: &Value) -> WorkbookEditor {
    let mut opened = editor(workbook(""));
    commit(&mut opened, operations);
    opened
}

/// Run `operations`, which leave no finding and no mark.
fn commit(editor: &mut WorkbookEditor, operations: &Value) {
    run(editor, operations, false).unwrap();
    assert_eq!(editor.findings(), []);
    for name in editor.xlsx().package().part_names().unwrap() {
        assert!(!xml(editor, name.as_str()).contains("okmark"), "{name}");
    }
}

/// The id of the first comment listed.
fn first_id(editor: &WorkbookEditor) -> String {
    editor.comments().unwrap()[0].id.clone()
}

fn holds(editor: &WorkbookEditor, name: &str) -> bool {
    editor.xlsx().package().contains(&part(name))
}

/// The parts `source` relates with `kind`.
fn related(editor: &WorkbookEditor, source: &str, kind: &RelationshipType) -> Vec<String> {
    let package = editor.xlsx().package();
    package
        .related_by_type(Some(&part(source)), kind)
        .unwrap()
        .into_iter()
        .filter_map(|related| match related.target {
            Target::Part(name) => Some(name.to_string()),
            Target::External(_) | _ => None,
        })
        .collect()
}

/// The text of the note of a thread.
fn note(first: &str, answers: &[&str]) -> String {
    let given: Vec<String> = answers.iter().map(|&answer| answer.to_owned()).collect();
    thread_note(first, &given)
}

/// A workbook whose sheet `Data` names a drawing with [`BUTTON`].
fn with_button() -> Xlsx {
    with_drawing(r#"<o:idmap v:ext="edit" data="1"/>"#, BUTTON)
}

/// A workbook whose sheet `Data` names a drawing with the blocks `blocks` and the shape `shape`.
fn with_drawing(blocks: &str, shape: &str) -> Xlsx {
    let data = r#"<sheetData/><legacyDrawing r:id="rId1"/><tableParts count="0"/>"#;
    let mut xlsx = workbook_of(SpreadsheetKind::Workbook, data, "<sheetData/>", "");
    let drawing = [
        r#"<xml xmlns:v="urn:schemas-microsoft-com:vml" "#,
        r#"xmlns:o="urn:schemas-microsoft-com:office:office" "#,
        r#"xmlns:x="urn:schemas-microsoft-com:office:excel"><o:shapelayout v:ext="edit">"#,
        blocks,
        "</o:shapelayout>",
        shape,
        "</xml>",
    ]
    .concat();
    xlsx.package_mut()
        .set_part_bytes(
            &part(DRAWING),
            vml_drawing::CONTENT_TYPE,
            drawing.as_bytes(),
        )
        .unwrap();
    relate(&mut xlsx, DATA, DRAWING, &vml_drawing::RELATIONSHIP_TYPE);
    xlsx
}

#[test]
fn a_thread_is_written_with_its_person_its_note_and_its_box() {
    let editor = after(&json!([add("Data!A1", "threaded", FIRST)]));
    let id = first_id(&editor);
    let one = |source: &str, kind: &RelationshipType, target: &str| {
        assert_eq!(related(&editor, source, kind), [target]);
    };
    one(DATA, &RelationshipType::THREADED_COMMENT, THREADS);
    one(DATA, &RelationshipType::COMMENTS, NOTES);
    one(DATA, &RelationshipType::VML_DRAWING, DRAWING);
    one(MAIN, &RelationshipType::PERSON, PERSONS);

    let persons = xml(&editor, PERSONS);
    let person = persons
        .split_once(r#"<person displayName="Reviewer" id=""#)
        .and_then(|(_, rest)| rest.split_once(r#"" providerId="None"/>"#))
        .unwrap()
        .0;
    let thread = [
        r#"<threadedComment ref="A1" dT="1970-01-01T00:00:00.00" "#,
        &format!(r#"personId="{person}" id="{id}">"#),
        "<text>First thread</text></threadedComment>",
    ]
    .concat();
    assert!(xml(&editor, THREADS).contains(&thread));

    let notes = xml(&editor, NOTES);
    let text = note(FIRST, &[]);
    let beside = [
        &format!("<authors><author>tc={id}</author></authors><commentList>"),
        &format!(r#"<comment ref="A1" authorId="0" shapeId="0" xr:uid="{id}"><text>"#),
        &format!("<t>{text}</t></text></comment></commentList>"),
    ]
    .map(String::as_str)
    .concat();
    assert!(notes.contains(&beside), "{notes}");
    assert!(notes.contains(r#"mc:Ignorable="xr""#));

    let drawing = xml(&editor, DRAWING);
    for written in [
        r#"<o:idmap v:ext="edit" data="1"/>"#,
        r#"<v:shapetype id="_x0000_t202" coordsize="21600,21600" o:spt="202" "#,
        concat!(
            r##"<v:shape id="_x0000_s1025" type="#_x0000_t202" style="position:absolute;"##,
            "margin-left:55.5pt;margin-top:1pt;width:104pt;height:61.5pt;z-index:1;",
            r#"visibility:hidden" "#,
        ),
        "<x:Anchor>1, 10, 0, 1, 3, 20, 4, 6</x:Anchor>",
        "<x:Row>0</x:Row><x:Column>0</x:Column>",
    ] {
        assert!(drawing.contains(written), "{written} in {drawing}");
    }
    assert!(xml(&editor, DATA).contains(r#"<sheetData/><legacyDrawing r:id=""#));
}

#[test]
fn a_reply_follows_its_thread_and_joins_its_note() {
    let mut editor = after(&json!([add("Data!A1", "threaded", FIRST)]));
    let id = first_id(&editor);
    commit(
        &mut editor,
        &json!([{"op": "reply_comment", "comment": id, "text": "A reply", "author": "Second"}]),
    );
    let threads = xml(&editor, THREADS);
    assert!(threads.contains(&format!(r#"parentId="{id}"><text>A reply</text>"#)));
    let notes = xml(&editor, NOTES);
    assert!(notes.contains(&note(FIRST, &["A reply"])), "{notes}");
    assert!(notes.contains("Reply:\n    A reply</t>"));
    assert_eq!(notes.matches("<comment ").count(), 1);
    assert_eq!(xml(&editor, DRAWING).matches("<v:shape ").count(), 1);
}

#[test]
fn a_thread_is_resolved_and_opened_again() {
    let mut editor = after(&json!([add("Data!A1", "threaded", FIRST)]));
    let id = first_id(&editor);
    for resolved in [true, false] {
        commit(
            &mut editor,
            &json!([{"op": "resolve_comment", "comment": id, "resolved": resolved}]),
        );
        assert_eq!(xml(&editor, THREADS).contains(r#" done="1""#), resolved);
        assert_eq!(xml(&editor, THREADS).contains("done="), resolved);
        assert_eq!(editor.comments().unwrap()[0].resolved, resolved);
    }
}

#[test]
fn a_note_is_written_as_two_runs_and_a_box() {
    let editor = after(&json!([
        add("Data!A1", "threaded", FIRST),
        add("Data!B1", "note", "A note")
    ]));
    let notes = xml(&editor, NOTES);
    let id = notes
        .split_once(r#"<comment ref="B1" authorId="1" shapeId="0" xr:uid=""#)
        .unwrap()
        .1;
    let (_, content) = id.split_once(r#"">"#).unwrap();
    assert!(
        content.starts_with(concat!(
            r#"<text><r><rPr><b/><sz val="9"/><color indexed="81"/><rFont val="Tahoma"/>"#,
            r#"<charset val="1"/></rPr><t>Reviewer:</t></r><r><rPr><sz val="9"/>"#,
            r#"<color indexed="81"/><rFont val="Tahoma"/><charset val="1"/></rPr>"#,
            r#"<t xml:space="preserve">"#,
            "\nA note</t></r></text></comment>",
        )),
        "{content}"
    );
    let drawing = xml(&editor, DRAWING);
    assert!(drawing.contains(r#"id="_x0000_s1026""#));
    assert!(drawing.contains("<x:Anchor>2, 10, 0, 1, 4, 20, 4, 6</x:Anchor>"));
    assert_eq!(drawing.matches("<v:shapetype ").count(), 1);
}

#[test]
fn a_box_stands_beside_its_cell_and_inside_the_sheet() {
    let editor = after(&json!([
        add("Data!A1", "note", "a"),
        add("Data!C5", "note", "b"),
        add("Data!XFD1", "note", "c"),
        add("Data!A1048576", "note", "d"),
    ]));
    let drawing = xml(&editor, DRAWING);
    let shapes: Vec<&str> = drawing.split("<v:shape ").skip(1).collect();
    for (shape, written) in [
        (1, r#"id="_x0000_s1026""#),
        (1, "margin-left:151.5pt;margin-top:46pt;"),
        (1, "z-index:2;"),
        (1, "<x:Anchor>3, 10, 3, 1, 5, 20, 7, 6</x:Anchor>"),
        (1, "<x:Row>4</x:Row><x:Column>2</x:Column>"),
        (2, "<x:Anchor>16381, 10, 0, 1, 16383, 20, 4, 6</x:Anchor>"),
        (
            3,
            "<x:Anchor>1, 10, 1048571, 1, 3, 20, 1048575, 6</x:Anchor>",
        ),
    ] {
        assert!(shapes[shape].contains(written), "{written}");
    }
}

#[test]
fn a_deleted_thread_takes_its_replies_its_note_and_its_box() {
    let mut editor = after(&json!([
        add("Data!A1", "threaded", FIRST),
        add("Data!B1", "note", "A note")
    ]));
    let id = first_id(&editor);
    commit(
        &mut editor,
        &json!([
            {"op": "reply_comment", "comment": id, "text": "A reply", "author": "Reviewer"},
            {"op": "delete_comment", "comment": id},
        ]),
    );
    assert!(!holds(&editor, THREADS));
    assert_eq!(
        related(&editor, DATA, &RelationshipType::THREADED_COMMENT),
        Vec::<String>::new()
    );
    assert!(holds(&editor, PERSONS));
    let notes = xml(&editor, NOTES);
    assert!(notes.contains(&format!(
        "<author>tc={id}</author><author>Reviewer</author>"
    )));
    assert!(!notes.contains(r#"ref="A1""#) && notes.contains(r#"ref="B1" authorId="1""#));
    let drawing = xml(&editor, DRAWING);
    assert_eq!(drawing.matches("<v:shape ").count(), 1);
    assert!(drawing.contains("<x:Column>1</x:Column>"));
    let left = editor.comments().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].id, "note:Data!B1");
}

#[test]
fn the_last_comment_takes_its_parts() {
    for kind in ["threaded", "note"] {
        let mut editor = after(&json!([add("Data!A1", kind, "a")]));
        let id = first_id(&editor);
        commit(
            &mut editor,
            &json!([{"op": "delete_comment", "comment": id}]),
        );
        for name in [THREADS, NOTES, DRAWING] {
            assert!(!holds(&editor, name), "{name}");
        }
        assert!(!xml(&editor, DATA).contains("legacyDrawing"));
        assert_eq!(editor.comments().unwrap(), []);
    }
}

#[test]
fn a_form_control_keeps_its_shape() {
    let mut editor = editor(with_button());
    commit(&mut editor, &json!([add("Data!B2", "note", "a")]));
    let drawing = xml(&editor, DRAWING);
    assert!(drawing.contains(BUTTON), "{drawing}");
    assert!(drawing.contains(r#"<v:shapetype id="_x0000_t202""#));
    assert!(drawing.contains(r#"<v:shape id="_x0000_s1026""#) && drawing.contains("z-index:2;"));
    commit(
        &mut editor,
        &json!([{"op": "delete_comment", "comment": "note:Data!B2"}]),
    );
    assert!(!holds(&editor, NOTES));
    let left = xml(&editor, DRAWING);
    assert!(left.contains(BUTTON) && !left.contains("_x0000_s1026"));
    assert!(xml(&editor, DATA).contains(r#"<legacyDrawing r:id="rId1"/>"#));
}

#[test]
fn the_drawing_is_named_in_its_place_in_the_sheet() {
    for (data, expected) in [
        (
            concat!(
                r#"<sheetData/><pageMargins left="1" right="1" top="1" bottom="1" header="0" "#,
                r#"footer="0"/><tableParts count="0"/>"#,
            ),
            r#"footer="0"/><legacyDrawing r:id="rId"#,
        ),
        (
            concat!(
                "<sheetData/><mc:AlternateContent ",
                r#"xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006">"#,
                "<mc:Choice ",
                r#"xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" "#,
                r#"Requires="x14"><tableParts count="0"/></mc:Choice></mc:AlternateContent>"#,
            ),
            r#"<sheetData/><legacyDrawing r:id="rId"#,
        ),
    ] {
        let xlsx = workbook_of(SpreadsheetKind::Workbook, data, "<sheetData/>", "");
        let mut editor = editor(xlsx);
        commit(&mut editor, &json!([add("Data!A1", "note", "a")]));
        let sheet = xml(&editor, DATA);
        assert!(sheet.contains(expected), "{sheet}");
    }
}

#[test]
fn a_second_sheet_has_the_next_block_of_shape_ids() {
    let editor = after(&json!([
        add("Data!B1", "note", "a"),
        add("Other!A1", "note", "b")
    ]));
    let drawings = related(&editor, OTHER, &RelationshipType::VML_DRAWING);
    assert_eq!(drawings.len(), 1);
    let drawing = xml(&editor, &drawings[0]);
    assert!(drawing.contains(r#"<o:idmap v:ext="edit" data="2"/>"#));
    assert!(drawing.contains(r#"<v:shape id="_x0000_s2049""#));
}

#[test]
fn a_shape_id_stays_inside_the_block_of_its_sheet() {
    let one_block = r#"<o:idmap v:ext="edit" data="1"/>"#;
    let two_blocks = r#"<o:idmap v:ext="edit" data="1,3"/>"#;
    for (blocks, held, given) in [
        (one_block, "2045", Some("2046")),
        (one_block, "2046", Some("2047")),
        (one_block, "2047", None),
        (one_block, "5000", Some("1025")),
        (two_blocks, "2047", Some("3073")),
        (two_blocks, "4095", None),
        ("", "3000", Some("3001")),
        ("", "3071", None),
    ] {
        let shape = BUTTON.replace("1025", held);
        let mut editor = editor(with_drawing(blocks, &shape));
        for kind in ["threaded", "note"] {
            let added = add("Data!B2", kind, "a");
            if let Some(number) = given {
                run(&mut editor, &json!([added]), true).unwrap();
                if kind == "note" {
                    commit(&mut editor, &json!([added]));
                    let written = format!(r#"<v:shape id="_x0000_s{number}""#);
                    let drawing = xml(&editor, DRAWING);
                    assert!(drawing.contains(&written), "{written} in {drawing}");
                }
            } else {
                assert_eq!(
                    refusal(&mut editor, &added),
                    "Data!B2 is on a sheet whose drawing has no free shape id left"
                );
            }
        }
    }
}

#[test]
fn an_author_is_written_once() {
    let editor = after(&json!([
        add("Data!A1", "threaded", "a"),
        add("Data!A2", "threaded", "b"),
        add("Data!A3", "note", "c"),
        add("Data!A4", "note", "d"),
    ]));
    assert_eq!(xml(&editor, PERSONS).matches("<person ").count(), 1);
    let notes = xml(&editor, NOTES);
    assert_eq!(notes.matches("<author>Reviewer</author>").count(), 1);
    assert_eq!(notes.matches(r#"authorId="2""#).count(), 2);
}

#[test]
fn a_cell_with_a_comment_takes_no_other() {
    let mut editor = after(&json!([
        add("Data!A1", "threaded", FIRST),
        add("Data!B1", "note", "A note")
    ]));
    let id = first_id(&editor);
    for kind in ["threaded", "note"] {
        assert_eq!(
            refusal(&mut editor, &add("Data!A1", kind, "a")),
            format!("Data!A1 already has the thread {id}")
        );
        assert_eq!(
            refusal(&mut editor, &add("Data!B1", kind, "a")),
            "Data!B1 already has the note note:Data!B1"
        );
    }
    assert_eq!(
        refusal(&mut editor, &add("Data!C1:C2", "note", "a")),
        "not an operation: a comment goes on one cell, and Data!C1:C2 is not one"
    );
}

#[test]
fn a_name_that_cannot_take_the_operation_is_refused() {
    let mut editor = after(&json!([
        add("Data!A1", "threaded", FIRST),
        add("Data!B1", "note", "A note")
    ]));
    let id = first_id(&editor);
    commit(
        &mut editor,
        &json!([{"op": "reply_comment", "comment": id, "text": "A reply", "author": "Reviewer"}]),
    );
    let answer = editor.comments().unwrap()[0].replies[0].id.clone();
    let on = |name: &str| {
        [
            json!({"op": "reply_comment", "comment": name, "text": "a", "author": "Reviewer"}),
            json!({"op": "resolve_comment", "comment": name, "resolved": true}),
            json!({"op": "delete_comment", "comment": name}),
        ]
    };
    for operation in on("note:Data!B1").iter().take(2) {
        assert_eq!(
            refusal(&mut editor, operation),
            "note:Data!B1 is a note, and only a thread is answered or resolved"
        );
    }
    for operation in on(&answer).iter().take(2) {
        assert_eq!(
            refusal(&mut editor, operation),
            format!("{answer} is a reply, and only its thread {id} can be named")
        );
    }
    for name in [
        "{00000000-0000-0000-0000-000000000000}",
        "note:Data!A1",
        "note:Data!Z9",
        "note:None!B1",
        "note:B1",
        "",
    ] {
        for operation in on(name) {
            assert_eq!(
                refusal(&mut editor, &operation),
                format!("no comment is called `{name}`")
            );
        }
    }
}

#[test]
fn the_listing_has_each_thread_with_its_replies_and_each_note() {
    let mut editor = after(&json!([
        add("Data!A1", "threaded", FIRST),
        add("Data!B1", "note", "A note\nof two lines _x0041_"),
        add("Other!C3", "threaded", " third "),
    ]));
    let id = first_id(&editor);
    commit(
        &mut editor,
        &json!([{"op": "reply_comment", "comment": id, "text": "A reply", "author": "Second"}]),
    );
    let listed = editor.comments().unwrap();
    let answer = &listed[0].replies[0].id;
    let shown: Vec<Value> = listed.iter().map(WorkbookComment::to_json).collect();
    let date = "1970-01-01T00:00:00.00";
    assert_eq!(
        Value::from(shown),
        json!([
            {
                "id": id, "kind": "threaded", "cell": "Data!A1", "author": "Reviewer",
                "date": date, "resolved": false, "text": FIRST,
                "replies": [{
                    "id": answer, "kind": "threaded", "cell": "Data!A1", "author": "Second",
                    "date": date, "resolved": false, "text": "A reply", "replies": [],
                }],
            },
            {
                "id": "note:Data!B1", "kind": "note", "cell": "Data!B1", "author": "Reviewer",
                "date": null, "resolved": false, "text": "A note\nof two lines _x0041_",
                "replies": [],
            },
            {
                "id": listed[2].id, "kind": "threaded", "cell": "Other!C3", "author": "Reviewer",
                "date": date, "resolved": false, "text": " third ", "replies": [],
            },
        ])
    );
}

#[test]
fn a_thread_with_no_note_is_given_one_in_the_parts_own_prefix() {
    let mut xlsx = after(&json!([add("Data!A1", "threaded", FIRST)])).into_xlsx();
    let notes = concat!(
        r#"<x:comments xmlns:x="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#,
        "<x:authors><x:author>Reviewer</x:author></x:authors><x:commentList/></x:comments>",
    );
    xlsx.package_mut()
        .set_part_bytes(
            &part(NOTES),
            spreadsheet_comments::CONTENT_TYPE,
            notes.as_bytes(),
        )
        .unwrap();
    let mut editor = editor(xlsx);
    let id = first_id(&editor);
    commit(
        &mut editor,
        &json!([{"op": "reply_comment", "comment": id, "text": "A reply", "author": "Reviewer"}]),
    );
    let written = xml(&editor, NOTES);
    let comment = format!(r#"<x:comment ref="A1" authorId="1" shapeId="0" xr:uid="{id}">"#);
    assert!(written.contains(&comment), "{written}");
    assert!(written.contains(r#"mc:Ignorable="xr""#));
    assert!(written.contains(&note(FIRST, &["A reply"])));
    assert_eq!(xml(&editor, DRAWING).matches("<v:shape ").count(), 1);
}

#[test]
fn a_write_keeps_the_comments_of_its_cell() {
    let mut editor = after(&json!([add("Data!A1", "threaded", FIRST)]));
    let before = [THREADS, NOTES, DRAWING].map(|name| xml(&editor, name));
    commit(
        &mut editor,
        &json!([{"op": "set_cells", "at": "Data!A1", "values": [["a"]]}]),
    );
    assert_eq!(
        [THREADS, NOTES, DRAWING].map(|name| xml(&editor, name)),
        before
    );
}

#[test]
fn the_time_is_the_systems_cut_to_hundredths() {
    let at = SystemTime::UNIX_EPOCH + Duration::from_millis(1_797_812_653_847);
    let system = MemorySystem::new().with_now(at).unwrap();
    let batch =
        WorkbookOperation::batch_from_json(&json!([add("Data!A1", "threaded", FIRST)])).unwrap();
    let mut editor = editor(workbook(""));
    ready_now(editor.apply(&system, &batch, false)).unwrap();
    assert!(xml(&editor, THREADS).contains(r#"dT="2026-12-21T00:24:13.84""#));
}

#[test]
fn only_the_first_line_of_a_text_is_indented_in_the_note_of_its_thread() {
    let mut editor = after(&json!([add("Data!A1", "threaded", "one\ntwo")]));
    assert!(xml(&editor, NOTES).contains("Comment:\n    one\ntwo</t>"));
    let id = first_id(&editor);
    commit(
        &mut editor,
        &json!([{"op": "resolve_comment", "comment": id, "resolved": true}]),
    );
    assert!(xml(&editor, NOTES).contains("Comment:\n    one\ntwo</t>"));
    commit(&mut editor, &json!([answer(&id, "three\nfour")]));
    assert!(xml(&editor, NOTES).contains("one\ntwo\nReply:\n    three\nfour</t>"));
}

#[test]
fn a_deleted_reply_leaves_the_rest_of_its_thread() {
    let mut editor = answered(
        "First line\nSecond line",
        &["A reply\nof two lines", "Second reply", "Third reply"],
    );
    let id = first_id(&editor);
    commit(
        &mut editor,
        &json!([{"op": "resolve_comment", "comment": id, "resolved": true}]),
    );
    let before = [THREADS, PERSONS, DRAWING, DATA].map(|name| xml(&editor, name));
    let mut listed = editor.comments().unwrap();
    let deleted = listed[0].replies.remove(1);
    assert_eq!(deleted.text, "Second reply");
    commit(&mut editor, &json!([delete(&deleted.id)]));

    let (head, rest) = before[0].split_at(before[0].find("<text>Second reply").unwrap());
    let start = &head[..head.rfind("<threadedComment ").unwrap()];
    let (_, end) = rest.split_once("</threadedComment>").unwrap();
    assert!(start.contains(r#" done="1""#));
    assert_eq!(xml(&editor, THREADS), format!("{start}{end}"));
    assert_eq!(
        [PERSONS, DRAWING, DATA].map(|name| xml(&editor, name)),
        before[1..]
    );
    assert_eq!(editor.comments().unwrap(), listed);

    let notes = xml(&editor, NOTES);
    let text = concat!(
        "<text><t>[Threaded comment]\n\n",
        "Your version of Excel allows you to read this threaded comment; however, any edits to ",
        "it will get removed if the file is opened in a newer version of Excel. ",
        "Learn more: https://go.microsoft.com/fwlink/?linkid=870924\n\n",
        "Comment:\n    First line\nSecond line\n",
        "Reply:\n    A reply\nof two lines\n",
        "Reply:\n    Third reply</t></text></comment>",
    );
    assert!(notes.contains(text), "{notes}");
    assert_eq!(notes.matches("<comment ").count(), 1);
}

#[test]
fn a_reply_is_deleted_by_its_id_in_any_case_and_the_last_leaves_its_thread() {
    let mut editor = answered(FIRST, &["A reply"]);
    let name = editor.comments().unwrap()[0].replies[0].id.to_lowercase();
    commit(&mut editor, &json!([delete(&name)]));
    assert_eq!(
        xml(&editor, THREADS).matches("<threadedComment ").count(),
        1
    );
    assert!(xml(&editor, NOTES).contains("Comment:\n    First thread</t></text></comment>"));
    let left = editor.comments().unwrap();
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].replies, []);
}

#[test]
fn the_note_of_a_thread_keeps_its_white_space_only_when_it_ends_with_some() {
    let mut editor = answered(FIRST, &["x "]);
    let notes = xml(&editor, NOTES);
    assert!(notes.contains(r#"<t xml:space="preserve">[Threaded"#));
    assert!(notes.contains("Reply:\n    x </t>"));
    let deleted = editor.comments().unwrap()[0].replies[0].id.clone();
    commit(&mut editor, &json!([delete(&deleted)]));
    assert!(xml(&editor, NOTES).contains("<t>[Threaded"));
}

#[test]
fn a_deleted_reply_adds_no_note_to_a_thread_that_has_none() {
    let mut xlsx = answered(FIRST, &["A reply"]).into_xlsx();
    let empty = concat!(
        r#"<comments xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">"#,
        "<authors><author>Reviewer</author></authors><commentList/></comments>",
    );
    xlsx.package_mut()
        .set_part_bytes(
            &part(NOTES),
            spreadsheet_comments::CONTENT_TYPE,
            empty.as_bytes(),
        )
        .unwrap();
    let mut editor = editor(xlsx);
    let before = [NOTES, DRAWING].map(|name| xml(&editor, name));
    let deleted = editor.comments().unwrap()[0].replies[0].id.clone();
    commit(&mut editor, &json!([delete(&deleted)]));
    assert_eq!([NOTES, DRAWING].map(|name| xml(&editor, name)), before);
    assert_eq!(editor.comments().unwrap()[0].replies, []);
}

#[test]
fn an_id_is_made_from_the_time_the_cell_the_author_and_the_text() {
    let mut editor = after(&json!([{
        "op": "add_comment", "cell": "Data!A1", "kind": "threaded", "text": FIRST,
        "author": "officekit",
    }]));
    let id = first_id(&editor);
    assert_eq!(id, "{8E7D22C7-6299-5286-B249-6E222418E541}");
    let answer = json!({"op": "reply_comment", "comment": id, "text": "a", "author": "officekit"});
    commit(&mut editor, &json!([answer, answer]));
    let replies = &editor.comments().unwrap()[0].replies;
    assert_eq!(replies.len(), 2);
    assert_ne!(replies[0].id, replies[1].id);
}

#[test]
fn the_elements_written_are_the_ones_changed() {
    let mut editor = editor(workbook(""));
    let applied = run(
        &mut editor,
        &json!([add("Data!A1", "threaded", FIRST)]),
        false,
    )
    .unwrap();
    let changed: Vec<String> = applied.changed.iter().map(ToString::to_string).collect();
    assert_eq!(
        changed,
        [
            "/xl/comments1.xml /comments[1]/commentList[1]/comment[1]",
            "/xl/drawings/vmlDrawing1.vml /xml[1]/v:shape[1]",
            "/xl/persons/person.xml /personList[1]/person[1]",
            "/xl/threadedComments/threadedComment1.xml /ThreadedComments[1]/threadedComment[1]",
            "/xl/worksheets/sheet1.xml /worksheet[1]/legacyDrawing[1]",
        ]
    );
}

#[test]
fn a_drawing_that_is_not_xml_refuses_the_comment() {
    let mut xlsx = with_button();
    xlsx.package_mut()
        .set_part_bytes(
            &part(DRAWING),
            vml_drawing::CONTENT_TYPE,
            b"<xml><br></xml>",
        )
        .unwrap();
    let mut editor = editor(xlsx);
    let refused = run(&mut editor, &json!([add("Data!A1", "note", "a")]), false).unwrap_err();
    assert!(matches!(
        refused.operation,
        Some((0, EditError::Package(_)))
    ));
}

#[test]
fn a_comment_operation_of_another_shape_is_refused() {
    for (operation, reason) in [
        (
            add("Data!A1", "other", "a"),
            "no kind of comment is called `other`",
        ),
        (
            json!({"op": "resolve_comment", "comment": "x", "resolved": "yes"}),
            "`resolved` is missing",
        ),
        (json!({"op": "delete_comment"}), "`comment` is missing"),
    ] {
        let error = WorkbookOperation::from_json(&operation).unwrap_err();
        assert!(error.to_string().contains(reason), "{error}");
    }
}

#[test]
fn a_drawing_named_inside_a_block_takes_the_new_shape_and_goes_with_its_block() {
    let mut xlsx = with_drawing(r#"<o:idmap v:ext="edit" data="1"/>"#, "");
    let sheet = String::from_utf8(xlsx.package().part_bytes(&part(DATA)).unwrap()).unwrap();
    let named = r#"<legacyDrawing r:id="rId1"/>"#;
    let block = [
        r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" "#,
        r#"xmlns:v="urn:schemas-microsoft-com:vml"><mc:Choice Requires="v">"#,
        named,
        "</mc:Choice></mc:AlternateContent>",
    ]
    .concat();
    xlsx.package_mut()
        .set_part_bytes(
            &part(DATA),
            worksheet::CONTENT_TYPE,
            sheet.replace(named, &block).as_bytes(),
        )
        .unwrap();
    let mut editor = editor(xlsx);
    commit(&mut editor, &json!([add("Data!A1", "note", "a")]));
    assert_eq!(
        related(&editor, DATA, &RelationshipType::VML_DRAWING),
        [DRAWING]
    );
    assert!(xml(&editor, DRAWING).contains(r#"<v:shape id="_x0000_s1025""#));
    assert!(xml(&editor, DATA).contains(&block));
    let notes = xml(&editor, NOTES);
    assert!(notes.contains(r#"shapeId="0""#) && !notes.contains("commentPr"));

    commit(
        &mut editor,
        &json!([{"op": "delete_comment", "comment": "note:Data!A1"}]),
    );
    assert!(!holds(&editor, DRAWING));
    let left = xml(&editor, DATA);
    assert!(!left.contains("AlternateContent"), "{left}");
    assert!(left.contains(r#"<sheetData/><tableParts count="0"/>"#));
}

/// What [`copies`] gives for the copy of the box of the shape `id`, the `number`th of its block,
/// with the paragraphs `lines`.
#[cfg(feature = "strict")]
fn copied(id: u32, number: u32, lines: Option<&[&str]>) -> (String, String, Option<Vec<String>>) {
    let shown = lines.map(|held| held.iter().map(|&line| line.to_owned()).collect());
    (id.to_string(), format!("Comment {number}"), shown)
}

/// The editor over an empty Strict workbook, once `operations` have run.
#[cfg(feature = "strict")]
fn after_in_strict(operations: &Value) -> WorkbookEditor {
    let mut opened = editor(reopened(&editor(workbook(""))));
    commit(&mut opened, operations);
    opened
}

/// The workbook of `editor` saved in the Strict class and opened again.
#[cfg(feature = "strict")]
fn reopened(editor: &WorkbookEditor) -> Xlsx {
    let bytes = editor.xlsx().to_bytes_strict().unwrap();
    Xlsx::from_bytes(bytes, OpenOptions::default()).unwrap()
}

#[cfg(feature = "strict")]
#[test]
fn a_comment_of_a_strict_workbook_is_written_as_excel_writes_it() {
    for kind in ["threaded", "note"] {
        let editor = after_in_strict(&json!([add("Data!A1", kind, "a")]));
        let sheet = xml(&editor, DATA);
        let (_, block) = sheet.split_once("<sheetData/>").unwrap();
        let (drawing, wrapped) = block.split_once("/>").unwrap();
        assert!(drawing.starts_with(r#"<drawing r:id="rId"#), "{sheet}");
        assert!(
            wrapped.starts_with(
                r#"<mc:AlternateContent><mc:Choice Requires="v"><legacyDrawing r:id="rId"#
            ),
            "{sheet}"
        );
        assert!(block.ends_with(r#""/></mc:Choice></mc:AlternateContent></worksheet>"#));
        assert_eq!(sheet.matches("legacyDrawing").count(), 1);

        let notes = xml(&editor, NOTES);
        assert!(notes.contains(r#"<comment ref="A1" authorId="0" shapeId="1025" "#));
        let (_, after_text) = notes.split_once("</text>").unwrap();
        assert!(
            after_text.starts_with("<mc:AlternateContent") && after_text.contains(FALLBACK),
            "{notes}"
        );
        assert!(notes.contains("http://purl.oclc.org/ooxml/drawingml/spreadsheetDrawing"));
        let shapes = xml(&editor, DRAWING);
        assert!(shapes.contains(r#"<v:shape id="_x0000_s1025""#));
        assert!(shapes.contains("<x:Anchor>1, 10, 0, 1, 3, 20, 4, 6</x:Anchor>"));
        assert_eq!(related(&editor, DATA, &RelationshipType::DRAWING), [COPIES]);
        let lines: Option<&[&str]> = (kind == "note").then_some(&["Reviewer:", "a"]);
        assert_eq!(copies(&editor), [copied(1025, 1, lines)]);
    }
}

#[cfg(feature = "strict")]
#[test]
fn the_hidden_copy_of_a_box_is_written_as_excel_writes_it() {
    let editor = after_in_strict(&json!([
        add("Data!A1", "threaded", FIRST),
        add("Data!A3", "note", "One & <two>\n\nthree")
    ]));
    assert_eq!(
        copies(&editor),
        [
            copied(1025, 1, None),
            copied(1026, 2, Some(&["Reviewer:", "One & <two>", "", "three"])),
        ]
    );
    let written = xml(&editor, COPIES);
    let (_, content) = written.split_once("<xdr:wsDr ").unwrap();
    let (declared, blocks) = content.split_once('>').unwrap();
    for uri in [
        r#"xmlns:xdr="http://purl.oclc.org/ooxml/drawingml/spreadsheetDrawing""#,
        r#"xmlns:a="http://purl.oclc.org/ooxml/drawingml/main""#,
    ] {
        assert!(declared.contains(uri), "{written}");
        assert!(!blocks.contains(uri), "{written}");
    }
    for held in [
        r#"<mc:Choice xmlns:v="urn:schemas-microsoft-com:vml" Requires="v"/><mc:Fallback><xdr:twoCellAnchor editAs="absolute"><xdr:from>"#,
        r#"<xdr:cNvPr id="1026" name="Comment 2" hidden="1"><a:extLst>"#,
        r#"<a:xfrm><a:off x="704850" y="193675"/><a:ext cx="1314450" cy="784225"/></a:xfrm>"#,
        r#"<a:miter lim="800%"/>"#,
        "</xdr:sp><xdr:clientData/></xdr:twoCellAnchor></mc:Fallback></mc:AlternateContent>",
    ] {
        assert!(blocks.contains(held), "{held} in {written}");
    }
    let ids: Vec<&str> = blocks
        .split("<a16:creationId ")
        .skip(1)
        .map(|rest| rest.split_once("/>").unwrap().0)
        .collect();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
    assert_eq!(blocks.matches(r#" b="1" "#).count(), 1);
}

#[cfg(feature = "strict")]
#[test]
fn the_drawing_of_the_copies_goes_with_the_last_one() {
    let mut editor = after_in_strict(&json!([
        add("Data!A1", "note", "a"),
        add("Data!B2", "note", "b")
    ]));
    let delete = |cell: &str| json!([{"op": "delete_comment", "comment": format!("note:{cell}")}]);
    commit(&mut editor, &delete("Data!A1"));
    assert_eq!(
        copies(&editor),
        [copied(1026, 2, Some(&["Reviewer:", "b"]))]
    );
    commit(&mut editor, &delete("Data!B2"));
    assert!(!holds(&editor, COPIES));
    assert!(!xml(&editor, DATA).contains("<drawing"));
    let package = editor.xlsx().package();
    assert!(package.relationships_of(Some(&part(DATA))).is_empty());
}

#[cfg(feature = "strict")]
#[test]
fn a_thread_of_a_strict_workbook_is_answered_resolved_saved_and_deleted() {
    let mut editor = after_in_strict(&json!([
        add("Data!A1", "threaded", FIRST),
        add("Data!B1", "note", "A note")
    ]));
    let id = first_id(&editor);
    for operation in [
        json!({"op": "reply_comment", "comment": id, "text": "A reply", "author": "Second"}),
        json!({"op": "resolve_comment", "comment": id, "resolved": true}),
    ] {
        commit(&mut editor, &json!([operation]));
        let notes = xml(&editor, NOTES);
        assert_eq!(notes.matches("<commentPr ").count(), 2);
        assert!(notes.contains(FALLBACK), "{notes}");
        assert!(notes.contains(&note(FIRST, &["A reply"])));
        assert_eq!(
            copies(&editor),
            [
                copied(1025, 1, None),
                copied(1026, 2, Some(&["Reviewer:", "A note"])),
            ]
        );
    }
    let listed = editor.comments().unwrap();
    assert_eq!(listed.len(), 2);
    assert!(listed[0].resolved);
    assert_eq!(listed[0].replies[0].text, "A reply");

    let mut saved = self::editor(reopened(&editor));
    assert_eq!(saved.comments().unwrap(), listed);
    for name in [&*id, "note:Data!B1"] {
        commit(
            &mut saved,
            &json!([{"op": "delete_comment", "comment": name}]),
        );
    }
    for name in [THREADS, NOTES, DRAWING, COPIES] {
        assert!(!holds(&saved, name), "{name}");
    }
    assert!(!xml(&saved, DATA).contains("<mc:AlternateContent"));
    assert_eq!(saved.comments().unwrap(), []);
}

#[cfg(feature = "strict")]
#[test]
fn a_deleted_reply_of_a_strict_workbook_leaves_the_box_and_its_copy() {
    let mut editor = after_in_strict(&json!([add("Data!A1", "threaded", FIRST)]));
    let id = first_id(&editor);
    commit(
        &mut editor,
        &json!([answer(&id, "A reply"), answer(&id, "Another")]),
    );
    let before = [NOTES, COPIES, DRAWING].map(|name| xml(&editor, name));
    let deleted = editor.comments().unwrap()[0].replies[0].id.clone();
    commit(&mut editor, &json!([delete(&deleted)]));
    let [notes, copies, drawing] = before;
    assert!(notes.contains(FALLBACK), "{notes}");
    assert_eq!(
        xml(&editor, NOTES),
        notes.replace("\nReply:\n    A reply", "")
    );
    assert_eq!(xml(&editor, COPIES), copies);
    assert_eq!(xml(&editor, DRAWING), drawing);
}

#[cfg(feature = "strict")]
#[test]
fn a_thread_of_a_strict_workbook_with_no_note_is_given_one_in_the_parts_own_prefix() {
    let mut xlsx = after_in_strict(&json!([add("Data!A1", "threaded", FIRST)])).into_xlsx();
    let notes = concat!(
        r#"<x:comments xmlns:x="http://purl.oclc.org/ooxml/spreadsheetml/main">"#,
        "<x:authors><x:author>Reviewer</x:author></x:authors><x:commentList/></x:comments>",
    );
    xlsx.package_mut()
        .set_part_bytes(
            &part(NOTES),
            spreadsheet_comments::CONTENT_TYPE,
            notes.as_bytes(),
        )
        .unwrap();
    let mut editor = editor(xlsx);
    let id = first_id(&editor);
    commit(
        &mut editor,
        &json!([{"op": "reply_comment", "comment": id, "text": "A reply", "author": "Reviewer"}]),
    );
    let written = xml(&editor, NOTES);
    assert!(
        written.contains(r#"<x:comment ref="A1" authorId="1" shapeId="1025" "#),
        "{written}"
    );
    assert!(written.contains(
        r#"<x:commentPr defaultSize="0" autoFill="0" autoLine="0"><x:anchor><x:from><xdr:col>1<"#
    ));
    assert_eq!(xml(&editor, DRAWING).matches("<v:shape ").count(), 1);
    assert_eq!(copies(&editor), [copied(1025, 1, None)]);
}

#[cfg(feature = "strict")]
#[test]
fn an_answer_or_a_resolve_gives_a_strict_thread_with_no_note_its_copy() {
    for operation in ["reply_comment", "resolve_comment"] {
        let mut xlsx = after_in_strict(&json!([add("Data!A1", "threaded", FIRST)])).into_xlsx();
        for name in [NOTES, DRAWING, COPIES] {
            xlsx.package_mut().remove_part(&part(name)).unwrap();
        }
        let sheet = r#"<worksheet xmlns="http://purl.oclc.org/ooxml/spreadsheetml/main"><sheetData/></worksheet>"#;
        xlsx.package_mut()
            .set_part_bytes(&part(DATA), worksheet::CONTENT_TYPE, sheet.as_bytes())
            .unwrap();
        let mut editor = editor(xlsx);
        let id = first_id(&editor);
        commit(
            &mut editor,
            &json!([{"op": operation, "comment": id, "resolved": true, "text": "A reply", "author": "Second"}]),
        );
        assert_eq!(copies(&editor), [copied(1025, 1, None)]);
    }
}

#[cfg(feature = "strict")]
#[test]
fn a_comment_joins_the_drawing_excel_wrote_in_a_strict_workbook() {
    let mut editor = editor(excel_strict(""));
    let before = xml(&editor, COPIES);
    commit(&mut editor, &json!([add("Data!C5", "note", "a")]));
    assert_eq!(
        related(&editor, DATA, &RelationshipType::VML_DRAWING),
        [DRAWING]
    );
    assert!(xml(&editor, DRAWING).contains(r#"<v:shape id="_x0000_s1026""#));
    assert!(xml(&editor, NOTES).contains(r#"<comment ref="C5" authorId="1" shapeId="1026" "#));
    assert_eq!(xml(&editor, DATA).matches("legacyDrawing").count(), 1);
    assert_eq!(related(&editor, DATA, &RelationshipType::DRAWING), [COPIES]);
    let (start, end) = before.split_at(before.rfind("</xdr:wsDr>").unwrap());
    let joined = xml(&editor, COPIES);
    assert!(joined.starts_with(start) && joined.ends_with(end));
    assert_eq!(
        copies(&editor).last(),
        Some(&copied(1026, 2, Some(&["Reviewer:", "a"])))
    );

    commit(
        &mut editor,
        &json!([{"op": "delete_comment", "comment": "note:Data!C5"}]),
    );
    assert_eq!(xml(&editor, COPIES), before);
}

#[cfg(feature = "strict")]
#[test]
fn a_deleted_comment_takes_every_copy_excel_wrote_of_its_box() {
    let delete = json!([{"op": "delete_comment", "comment": "note:Data!A1"}]);
    let mut alone = editor(excel_strict(""));
    commit(&mut alone, &delete);
    for name in [NOTES, DRAWING, COPIES] {
        assert!(!holds(&alone, name), "{name}");
    }
    let sheet = xml(&alone, DATA);
    for left in ["AlternateContent", "legacyDrawing", "<drawing"] {
        assert!(!sheet.contains(left), "{left} in {sheet}");
    }
    let package = alone.xlsx().package();
    assert!(package.relationships_of(Some(&part(DATA))).is_empty());

    let mut beside = editor(excel_strict(ABSOLUTE));
    commit(&mut beside, &delete);
    let copies = xml(&beside, COPIES);
    assert!(copies.contains(ABSOLUTE) && !copies.contains("AlternateContent"));
    assert!(xml(&beside, DATA).contains(r#"<drawing r:id="rId1"/>"#));
}

#[cfg(feature = "strict")]
#[test]
fn a_comment_that_names_no_shape_deletes_no_drawn_one() {
    let mut xlsx = excel_strict("");
    let notes = String::from_utf8(xlsx.package().part_bytes(&part(NOTES)).unwrap()).unwrap();
    let copies = String::from_utf8(xlsx.package().part_bytes(&part(COPIES)).unwrap()).unwrap();
    let package = xlsx.package_mut();
    package
        .set_part_bytes(
            &part(NOTES),
            spreadsheet_comments::CONTENT_TYPE,
            notes
                .replace(r#"shapeId="1025""#, r#"shapeId="0""#)
                .as_bytes(),
        )
        .unwrap();
    package
        .set_part_bytes(
            &part(COPIES),
            drawings::CONTENT_TYPE,
            copies.replace(r#"id="1025""#, r#"id="0""#).as_bytes(),
        )
        .unwrap();
    let mut editor = editor_with_findings(xlsx, &[ErrorCode::CommentWithoutShape]);
    commit(
        &mut editor,
        &json!([{"op": "delete_comment", "comment": "note:Data!A1"}]),
    );
    assert!(!holds(&editor, DRAWING));
    assert!(xml(&editor, COPIES).contains(r#"<xdr:cNvPr id="0""#));
}

#[cfg(feature = "strict")]
#[test]
fn a_bare_legacy_drawing_is_reported_in_a_strict_workbook() {
    let mut xlsx = excel_strict("");
    let sheet = String::from_utf8(xlsx.package().part_bytes(&part(DATA)).unwrap()).unwrap();
    let (before, block) = sheet.split_once("<mc:AlternateContent").unwrap();
    assert!(block.contains("legacyDrawing"));
    let bare = format!(r#"{before}<legacyDrawing r:id="rId2"/></worksheet>"#);
    xlsx.package_mut()
        .set_part_bytes(&part(DATA), worksheet::CONTENT_TYPE, bare.as_bytes())
        .unwrap();
    let opened = WorkbookEditor::open(xlsx, Validator::new(OfficeVersion::Microsoft365), false);
    let codes: Vec<ErrorCode> = opened.findings().iter().map(|found| found.code).collect();
    assert_eq!(codes, [ErrorCode::TransitionalOnlyElement]);
}
