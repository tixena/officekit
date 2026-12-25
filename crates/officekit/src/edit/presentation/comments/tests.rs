#![cfg(feature = "transitional")]

use core::time::Duration;
use std::time::UNIX_EPOCH;

use officekit_xml::ready::ready_now;
use os_shim::mock::MemorySystem;
use serde_json::{Value, json};

use super::{SlideAnchor, SlideComment};
use crate::edit::presentation::tests::{
    AUTHORS, COMMENT_AUTHORS, FIRST, LEGACY, MODERN, PRESENTATION, SECOND, deck, group, has,
    on_slide, open, part, picture, put, relationships, rewrite, slide_of, table, targets, text_box,
    valid, xml,
};
use crate::edit::{
    Applied, EditError, PresentationEditor, PresentationOperation, Refused, SlideCommentKind,
};
use crate::parts::{power_point_authors, power_point_comment};
use crate::pptx::Pptx;

const CREATED: &str = "2026-12-22T17:10:43.408";
const MODERN_NAMESPACE: &str =
    r#"xmlns:p188="http://schemas.microsoft.com/office/powerpoint/2018/8/main""#;
const REFERENCE: &str = "<p188:commentRel ";

/// 2026-12-22T17:10:43.408 UTC, in milliseconds since the epoch.
const NOW: u64 = 1_797_959_443_408;

/// A system whose clock shows [`NOW`].
fn system() -> MemorySystem {
    MemorySystem::new()
        .with_now(UNIX_EPOCH + Duration::from_millis(NOW))
        .unwrap()
}

fn operations(batch: &Value) -> Vec<PresentationOperation> {
    PresentationOperation::batch_from_json(batch).unwrap()
}

/// Apply the operations of the JSON array `batch` at [`NOW`].
fn apply(editor: &mut PresentationEditor, batch: &Value) -> Result<Applied, Box<Refused>> {
    ready_now(editor.apply(&system(), &operations(batch), false))
}

/// Apply `batch`, which leaves a presentation with no finding; the addresses it changed.
fn commit(editor: &mut PresentationEditor, batch: &Value) -> Vec<String> {
    let applied = apply(editor, batch).unwrap();
    assert_eq!(editor.findings(), []);
    applied.changed.iter().map(ToString::to_string).collect()
}

/// The reason the one operation `operation` is refused, no part changed.
fn refusal(editor: &mut PresentationEditor, operation: Value) -> EditError {
    let before = editor.pptx().package().to_bytes().unwrap();
    let refused = apply(editor, &Value::Array(vec![operation])).unwrap_err();
    assert_eq!(editor.pptx().package().to_bytes().unwrap(), before);
    refused.operation.unwrap().1
}

/// An `add_comment` of `kind` on slide 1.
fn comment(kind: &str, author: &str, text: &str) -> Value {
    json!({"op": "add_comment", "slide": 1_u32, "kind": kind, "author": author, "text": text})
}

/// A modern comment on the shape `path` names under the shape tree of slide `slide`.
fn on_shape(slide: usize, path: &str) -> Value {
    let mut operation = comment("modern", "officekit", "On the shape");
    operation["shape"] = on_slide(slide, path).to_json();
    operation
}

/// The editor over two slides, the first with a text box.
fn two_slides() -> PresentationEditor {
    valid(deck(&[slide_of(&text_box(2, 0, "Box")), slide_of("")]))
}

fn comments(editor: &PresentationEditor) -> Vec<SlideComment> {
    editor.comments().unwrap()
}

fn ids(editor: &PresentationEditor) -> Vec<String> {
    comments(editor).into_iter().map(|held| held.id).collect()
}

fn count(text: &str, wanted: &str) -> usize {
    text.matches(wanted).count()
}

/// Whether `text` holds each of `wanted`, one after the other.
fn in_order(text: &str, wanted: &[&str]) -> bool {
    let mut rest = text;
    wanted.iter().all(|one| {
        rest.split_once(one).is_some_and(|(_, after)| {
            rest = after;
            true
        })
    })
}

/// Put `extra` at the end of the first slide.
fn end_with(pptx: &mut Pptx, extra: &str) {
    rewrite(pptx, FIRST, |text| {
        text.replace("</p:sld>", &format!("{extra}</p:sld>"))
    });
}

#[test]
fn the_first_modern_comment_makes_its_parts() {
    let mut editor = two_slides();
    let changed = commit(
        &mut editor,
        &json!([comment("modern", "Ann Bell", "One\n\n<two>")]),
    );
    assert_eq!(changed, [format!("{MODERN} /p188:cmLst[1]/p188:cm[1]")]);
    let pptx = editor.pptx();
    assert_eq!(targets(pptx, FIRST, "comments"), [MODERN]);
    assert_eq!(targets(pptx, PRESENTATION, "authors"), [AUTHORS]);
    let (id, ..) = relationships(pptx, FIRST)
        .into_iter()
        .find(|(_, _, target)| target == MODERN)
        .unwrap();
    let slide = xml(pptx, FIRST);
    assert_eq!(count(&slide, REFERENCE), 1);
    let reference = format!(r#"r:id="{id}"/></p:ext></p:extLst></p:sld>"#);
    assert!(slide.ends_with(&reference), "{slide}");
    let authors = xml(pptx, AUTHORS);
    let author = r#"name="Ann Bell" initials="AB" userId="Ann Bell" providerId="None"/>"#;
    assert_eq!(count(&authors, "<p188:author "), 1);
    assert!(authors.contains(author), "{authors}");
    let written = xml(pptx, MODERN);
    assert!(in_order(
        &written,
        &[
            &format!(r#"created="{CREATED}""#),
            "<pc:sldMkLst ",
            r#"<pc:docMk/><pc:sldMk cId="0" sldId="256"/></pc:sldMkLst>"#,
            "<p188:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r>",
            "<a:t>One</a:t></a:r></a:p><a:p/><a:p>",
            "<a:t>&lt;two&gt;</a:t>",
        ]
    ));
    let listed = comments(&editor);
    assert_eq!(
        listed,
        [SlideComment {
            anchor: SlideAnchor::Slide,
            author: "Ann Bell".to_owned(),
            date: Some(CREATED.to_owned()),
            id: listed[0].id.clone(),
            kind: SlideCommentKind::Modern,
            replies: Vec::new(),
            resolved: false,
            slide: 1,
            text: "One\n\n<two>".to_owned(),
        }]
    );
    assert_eq!(listed[0].id.len(), 38);
}

#[test]
fn the_reference_ends_a_slide_with_a_transition_and_a_timing() {
    let ending = "<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr><p:transition/><p:timing/>";
    let kept = r#"<p:ext uri="{00000000-0000-0000-0000-000000000001}"/>"#;
    let cases = [
        (String::new(), String::new()),
        (format!("<p:extLst>{kept}</p:extLst>"), kept.to_owned()),
    ];
    for (list, before) in cases {
        let mut pptx = deck(&[slide_of("")]);
        end_with(&mut pptx, &format!("{ending}{list}"));
        let mut editor = valid(pptx);
        commit(&mut editor, &json!([comment("modern", "officekit", "x")]));
        let slide = xml(editor.pptx(), FIRST);
        let expected = format!(r#"<p:timing/><p:extLst>{before}<p:ext uri="{{6950BFC3"#);
        assert!(slide.contains(&expected), "{slide}");
        assert_eq!(count(&slide, "<p:extLst>"), 1);
        assert!(slide.ends_with("</p:extLst></p:sld>"));
    }
}

#[test]
fn a_comment_marks_its_shape_by_the_shapes_kind() {
    let connector = r#"<p:cxnSp><p:nvCxnSpPr><p:cNvPr id="7" name="Line"/><p:cNvCxnSpPr/><p:nvPr/></p:nvCxnSpPr><p:spPr/></p:cxnSp>"#;
    let shapes = [
        text_box(2, 0, "Box"),
        picture(3, "rId1"),
        table(4, "Cell"),
        group(5, 0, &text_box(6, 0, "Grouped")),
        connector.to_owned(),
    ];
    let mut editor = open(deck(&[slide_of(&shapes.concat())]));
    let cases = [
        ("/p:sp[1]", "spMk", 2_u32),
        ("/p:pic[1]", "picMk", 3),
        ("/p:graphicFrame[1]", "graphicFrameMk", 4),
        ("/p:grpSp[1]", "grpSpMk", 5),
        ("/p:grpSp[1]/p:sp[1]", "spMk", 6),
        ("/p:cxnSp[1]", "cxnSpMk", 7),
    ];
    let batch: Vec<Value> = cases.iter().map(|(path, ..)| on_shape(1, path)).collect();
    apply(&mut editor, &Value::Array(batch)).unwrap();
    let written = xml(editor.pptx(), MODERN);
    let anchors: Vec<SlideAnchor> = comments(&editor)
        .into_iter()
        .map(|held| held.anchor)
        .collect();
    assert_eq!(anchors.len(), cases.len());
    for ((path, mark, id), anchor) in cases.into_iter().zip(anchors) {
        let expected = format!(
            r#"<ac:{mark} id="{id}" creationId="{{00000000-0000-0000-0000-000000000000}}"/></ac:deMkLst>"#
        );
        assert!(written.contains(&expected), "{expected} in {written}");
        assert_eq!(anchor, SlideAnchor::Shape(on_slide(1, path)));
    }
}

#[test]
fn a_comment_on_the_text_of_a_shape_is_listed_on_the_shape() {
    let mut editor = two_slides();
    commit(&mut editor, &json!([on_shape(1, "/p:sp[1]")]));
    let mut pptx = editor.into_pptx();
    rewrite(&mut pptx, MODERN, |text| {
        text.replace("</ac:deMkLst>", r#"<ac:txMk cp="0" len="3"/></ac:deMkLst>"#)
            .replace("ac:deMkLst", "ac:txMkLst")
    });
    assert_eq!(
        comments(&open(pptx))[0].anchor,
        SlideAnchor::Shape(on_slide(1, "/p:sp[1]"))
    );
}

#[test]
fn a_comment_is_answered_resolved_and_opened_again() {
    let mut editor = two_slides();
    commit(&mut editor, &json!([on_shape(1, "/p:sp[1]")]));
    let name = ids(&editor).remove(0);
    let changed = commit(
        &mut editor,
        &json!([
            {"op": "reply_comment", "comment": name, "author": "Reviewer", "text": "Done"},
            {"op": "reply_comment", "comment": name, "author": "officekit", "text": "Thanks"},
            {"op": "resolve_comment", "comment": name.to_lowercase(), "resolved": true},
        ]),
    );
    let place = format!("{MODERN} /p188:cmLst[1]/p188:cm[1]");
    assert_eq!(
        changed,
        [
            place.clone(),
            format!("{place}/p188:replyLst[1]/p188:reply[1]"),
            format!("{place}/p188:replyLst[1]/p188:reply[2]"),
        ]
    );
    let resolved = r#"status="resolved" complete="100000""#;
    let written = xml(editor.pptx(), MODERN);
    assert_eq!(count(&written, "<p188:replyLst>"), 1);
    assert!(in_order(
        &written,
        &[
            resolved,
            "</ac:deMkLst><p188:replyLst><p188:reply ",
            "Done",
            "Thanks",
            "</p188:replyLst><p188:txBody>",
        ]
    ));
    let listed = comments(&editor).remove(0);
    assert!(listed.resolved);
    let replies: Vec<(&str, &str, &SlideAnchor, Option<&str>)> = listed
        .replies
        .iter()
        .map(|held| {
            (
                held.author.as_str(),
                held.text.as_str(),
                &held.anchor,
                held.date.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        replies,
        [
            ("Reviewer", "Done", &listed.anchor, Some(CREATED)),
            ("officekit", "Thanks", &listed.anchor, Some(CREATED)),
        ]
    );
    commit(
        &mut editor,
        &json!([{"op": "resolve_comment", "comment": name, "resolved": false}]),
    );
    let opened = xml(editor.pptx(), MODERN);
    assert!(!opened.contains("status=") && !opened.contains("complete="));
    assert!(!comments(&editor)[0].resolved);
}

#[test]
fn one_author_has_one_entry_and_two_ids_for_the_same_text() {
    let mut editor = two_slides();
    let same = comment("modern", "officekit", "Same");
    commit(&mut editor, &json!([same, same]));
    assert_eq!(count(&xml(editor.pptx(), AUTHORS), "<p188:author "), 1);
    let names = ids(&editor);
    assert_eq!(names.len(), 2);
    assert_ne!(names[0], names[1]);
    assert_eq!(count(&xml(editor.pptx(), FIRST), REFERENCE), 1);
}

#[test]
fn a_signed_in_author_of_the_same_name_is_left_alone() {
    let mut pptx = deck(&[slide_of("")]);
    let signed_in = r#"<p188:author id="{11111111-1111-1111-1111-111111111111}" name="officekit" initials="o" userId="S::1" providerId="AD"/>"#;
    let kinds = (
        AUTHORS,
        power_point_authors::CONTENT_TYPE,
        power_point_authors::RELATIONSHIP_TYPE,
    );
    let list = format!("<p188:authorLst {MODERN_NAMESPACE}>{signed_in}</p188:authorLst>");
    put(&mut pptx, PRESENTATION, kinds, &list);
    let mut editor = valid(pptx);
    commit(&mut editor, &json!([comment("modern", "officekit", "x")]));
    let written = xml(editor.pptx(), AUTHORS);
    assert!(in_order(
        &written,
        &[signed_in, r#"name="officekit""#, r#"providerId="None""#]
    ));
    assert_eq!(count(&written, "<p188:author "), 2);
    assert!(!xml(editor.pptx(), MODERN).contains("{11111111"));
}

#[test]
fn creation_ids_go_into_the_part_name_and_the_marks() {
    let own = "{22222222-2222-2222-2222-222222222222}";
    let creation = format!(
        r#"<a:extLst><a:ext uri="{{FF2B5EF4-FFF2-40B4-BE49-F238E27FC236}}"><a16:creationId xmlns:a16="http://schemas.microsoft.com/office/drawing/2014/main" id="{own}"/></a:ext></a:extLst>"#
    );
    let shape = text_box(2, 0, "Box").replace(
        r#"name="Shape 2"/>"#,
        &format!(r#"name="Shape 2">{creation}</p:cNvPr>"#),
    );
    let slide = slide_of(&shape).replace(
        "</p:cSld>",
        r#"<p:extLst><p:ext uri="{BB962C8B-B14F-4D97-AF65-F5344CB8AC3E}"><p14:creationId xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" val="4096"/></p:ext></p:extLst></p:cSld>"#,
    );
    let mut editor = valid(deck(&[slide]));
    commit(&mut editor, &json!([on_shape(1, "/p:sp[1]")]));
    let written = xml(editor.pptx(), "/ppt/comments/modernComment_100_1000.xml");
    assert!(written.contains(r#"<pc:sldMk cId="4096" sldId="256"/>"#));
    assert!(written.contains(&format!(r#"<ac:spMk id="2" creationId="{own}"/>"#)));
}

#[test]
fn a_taken_part_name_gets_a_number_and_a_comments_part_is_kept() {
    let mut pptx = deck(&[slide_of(""), slide_of("")]);
    let empty = format!("<p188:cmLst {MODERN_NAMESPACE}/>");
    let kinds = (
        MODERN,
        power_point_comment::CONTENT_TYPE,
        power_point_comment::RELATIONSHIP_TYPE,
    );
    put(&mut pptx, SECOND, kinds, &empty);
    let mut editor = valid(pptx);
    let mut second = comment("modern", "officekit", "b");
    second["slide"] = json!(2_u32);
    commit(
        &mut editor,
        &json!([comment("modern", "officekit", "a"), second]),
    );
    let pptx_after = editor.pptx();
    assert_eq!(
        targets(pptx_after, FIRST, "comments"),
        ["/ppt/comments/modernComment_100_01.xml"]
    );
    assert_eq!(targets(pptx_after, SECOND, "comments"), [MODERN]);
    assert_eq!(count(&xml(pptx_after, SECOND), REFERENCE), 1);
}

#[test]
fn legacy_comments_are_numbered_by_author() {
    let mut editor = two_slides();
    let mut placed = comment("legacy", "Ann Bell", "Placed");
    placed["at"] = json!([-5_i32, 7_i32]);
    let changed = commit(
        &mut editor,
        &json!([
            comment("legacy", "officekit", "One\ntwo"),
            comment("legacy", "officekit", "Three"),
            placed,
        ]),
    );
    assert_eq!(changed.len(), 3);
    assert_eq!(changed[0], format!("{LEGACY} /p:cmLst[1]/p:cm[1]"));
    let pptx = editor.pptx();
    assert_eq!(targets(pptx, FIRST, "comments"), [LEGACY]);
    assert_eq!(
        targets(pptx, PRESENTATION, "commentAuthors"),
        [COMMENT_AUTHORS]
    );
    let written = xml(pptx, LEGACY);
    let first = format!(
        r#"<p:cm authorId="0" dt="{CREATED}" idx="1"><p:pos x="0" y="0"/><p:text>One{}two</p:text></p:cm>"#,
        '\n'
    );
    assert!(written.contains(&first), "{written}");
    let authors = xml(pptx, COMMENT_AUTHORS);
    for author in [
        r#"<p:cmAuthor id="0" name="officekit" initials="o" lastIdx="2" clrIdx="0"/>"#,
        r#"<p:cmAuthor id="1" name="Ann Bell" initials="AB" lastIdx="1" clrIdx="1"/>"#,
    ] {
        assert!(authors.contains(author), "{authors}");
    }
    assert_eq!(ids(&editor), ["legacy:0:1", "legacy:0:2", "legacy:1:1"]);
    let listed = comments(&editor);
    assert_eq!(
        listed[2],
        SlideComment {
            anchor: SlideAnchor::Point(-5, 7),
            author: "Ann Bell".to_owned(),
            date: Some(CREATED.to_owned()),
            id: "legacy:1:1".to_owned(),
            kind: SlideCommentKind::Legacy,
            replies: Vec::new(),
            resolved: false,
            slide: 1,
            text: "Placed".to_owned(),
        }
    );
    assert_eq!(listed[0].anchor, SlideAnchor::Point(0, 0));
    assert_eq!(listed[0].text, "One\ntwo");
}

#[test]
fn a_comment_as_json_names_its_place_as_the_operation_takes_it() {
    let mut editor = two_slides();
    let mut pinned = comment("legacy", "Ann Bell", "Old");
    pinned["at"] = json!([3_i64, 4_i64]);
    commit(
        &mut editor,
        &json!([
            pinned,
            on_shape(1, "/p:sp[1]"),
            comment("modern", "Ann Bell", "New")
        ]),
    );
    let name = comments(&editor)[0].id.clone();
    commit(
        &mut editor,
        &json!([{"op": "reply_comment", "comment": name, "author": "Bo", "text": "Yes"}]),
    );
    let records: Vec<Value> = comments(&editor)
        .iter()
        .map(SlideComment::to_json)
        .collect();
    let places: Vec<[&Value; 3]> = records
        .iter()
        .map(|record| [&record["kind"], &record["shape"], &record["at"]])
        .collect();
    let shape = on_slide(1, "/p:sp[1]").to_json();
    assert_eq!(
        places,
        [
            [&json!("modern"), &shape, &Value::Null],
            [&json!("modern"), &Value::Null, &Value::Null],
            [&json!("legacy"), &Value::Null, &json!([3_i64, 4_i64])],
        ]
    );
    assert_eq!(records[0]["replies"][0]["text"], "Yes");
    assert_eq!(
        records[2],
        json!({
            "id": "legacy:0:1", "kind": "legacy", "slide": 1_u32, "shape": null,
            "at": [3_i64, 4_i64], "author": "Ann Bell", "date": CREATED, "resolved": false,
            "text": "Old", "replies": [],
        })
    );
}

#[test]
fn what_a_kind_or_a_reply_has_not_is_refused() {
    let mut editor = two_slides();
    commit(
        &mut editor,
        &json!([
            comment("legacy", "officekit", "Old"),
            comment("modern", "officekit", "New"),
        ]),
    );
    let name = ids(&editor).remove(0);
    commit(
        &mut editor,
        &json!([{"op": "reply_comment", "comment": name, "author": "officekit", "text": "a"}]),
    );
    let reply = comments(&editor)[0].replies[0].id.clone();
    let mut with_shape = on_shape(1, "/p:sp[1]");
    with_shape["kind"] = json!("legacy");
    let mut with_point = comment("modern", "officekit", "x");
    with_point["at"] = json!([0_u32, 0_u32]);
    let mut refused = vec![
        with_shape,
        with_point,
        on_shape(2, "/p:sp[1]"),
        on_shape(1, "/p:sp[1]/p:txBody[1]"),
    ];
    for held in ["legacy:0:1", &reply] {
        refused.push(json!({
            "op": "reply_comment", "comment": held, "author": "officekit", "text": "x",
        }));
        refused.push(json!({"op": "resolve_comment", "comment": held, "resolved": true}));
    }
    for operation in refused {
        let shown = operation.to_string();
        let error = refusal(&mut editor, operation);
        assert!(matches!(error, EditError::Batch(_)), "{shown}: {error}");
    }
}

#[test]
fn a_name_nothing_has_is_refused() {
    let mut editor = two_slides();
    commit(&mut editor, &json!([comment("legacy", "officekit", "Old")]));
    for name in [
        "{33333333-3333-3333-3333-333333333333}",
        "legacy:0:2",
        "legacy:1:1",
        "legacy:x",
        "",
    ] {
        for operation in [
            json!({"op": "delete_comment", "comment": name}),
            json!({"op": "reply_comment", "comment": name, "author": "a", "text": "x"}),
            json!({"op": "resolve_comment", "comment": name, "resolved": true}),
        ] {
            let error = refusal(&mut editor, operation);
            assert!(matches!(error, EditError::CommentName(held) if held == name));
        }
    }
    let error = refusal(&mut editor, on_shape(1, "/p:sp[2]"));
    assert!(matches!(error, EditError::NotFound(_)));
    let mut elsewhere = comment("legacy", "officekit", "x");
    elsewhere["slide"] = json!(3_u32);
    let absent = refusal(&mut editor, elsewhere);
    assert!(matches!(
        absent,
        EditError::Slide {
            count: 2,
            number: 3
        }
    ));
}

#[test]
fn a_deleted_comment_takes_its_replies_and_a_deleted_reply_goes_alone() {
    let mut editor = two_slides();
    commit(
        &mut editor,
        &json!([
            comment("modern", "officekit", "First"),
            comment("modern", "officekit", "Second"),
            comment("legacy", "officekit", "Old"),
            comment("legacy", "officekit", "Older"),
        ]),
    );
    let names = ids(&editor);
    let answer = |text: &str| {
        json!({
            "op": "reply_comment",
            "comment": names[0],
            "author": "Reviewer",
            "text": text,
        })
    };
    commit(&mut editor, &json!([answer("a"), answer("b")]));
    let replies = comments(&editor).remove(0).replies;
    commit(
        &mut editor,
        &json!([{"op": "delete_comment", "comment": replies[0].id}]),
    );
    assert_eq!(comments(&editor)[0].replies, [replies[1].clone()]);
    commit(
        &mut editor,
        &json!([{"op": "delete_comment", "comment": replies[1].id}]),
    );
    assert_eq!(ids(&editor), names);
    assert!(!xml(editor.pptx(), MODERN).contains("replyLst"));
    commit(&mut editor, &json!([answer("c")]));
    commit(
        &mut editor,
        &json!([
            {"op": "delete_comment", "comment": names[0]},
            {"op": "delete_comment", "comment": "legacy:0:2"},
        ]),
    );
    assert_eq!(ids(&editor), [&*names[1], "legacy:0:1"]);
    assert!(!xml(editor.pptx(), MODERN).contains("p188:reply"));
    assert!(xml(editor.pptx(), COMMENT_AUTHORS).contains(r#"lastIdx="2""#));
}

#[test]
fn the_last_comment_takes_its_part_and_the_slides_reference() {
    let mut editor = two_slides();
    let before = xml(editor.pptx(), FIRST).replace("<p:nvPr></p:nvPr>", "<p:nvPr/>");
    commit(
        &mut editor,
        &json!([
            comment("modern", "officekit", "New"),
            comment("legacy", "officekit", "Old"),
        ]),
    );
    let name = ids(&editor).remove(0);
    commit(
        &mut editor,
        &json!([
            {"op": "delete_comment", "comment": name},
            {"op": "delete_comment", "comment": "legacy:0:1"},
        ]),
    );
    let pptx = editor.pptx();
    assert!(!has(pptx, MODERN) && !has(pptx, LEGACY));
    assert!(has(pptx, AUTHORS) && has(pptx, COMMENT_AUTHORS));
    assert_eq!(targets(pptx, FIRST, "comments"), Vec::<String>::new());
    assert_eq!(xml(pptx, FIRST), before);
    assert_eq!(comments(&editor), []);
}

#[test]
fn both_kinds_are_listed_slide_by_slide() {
    let mut editor = two_slides();
    let mut second = comment("modern", "Reviewer", "Second slide");
    second["slide"] = json!(2_u32);
    commit(
        &mut editor,
        &json!([
            second,
            comment("legacy", "officekit", "Old style"),
            comment("modern", "officekit", "On the slide"),
            on_shape(1, "/p:sp[1]"),
        ]),
    );
    let listed: Vec<(u32, String, SlideAnchor)> = comments(&editor)
        .into_iter()
        .map(|held| (held.slide, held.text, held.anchor))
        .collect();
    let shape = SlideAnchor::Shape(on_slide(1, "/p:sp[1]"));
    assert_eq!(
        listed,
        [
            (1, "On the slide".to_owned(), SlideAnchor::Slide),
            (1, "On the shape".to_owned(), shape),
            (1, "Old style".to_owned(), SlideAnchor::Point(0, 0)),
            (2, "Second slide".to_owned(), SlideAnchor::Slide),
        ]
    );
    commit(
        &mut editor,
        &json!([{"op": "delete", "target": on_slide(1, "/p:sp[1]").to_json()}]),
    );
    assert_eq!(comments(&editor)[1].anchor, SlideAnchor::Slide);
}

#[test]
fn a_copied_slide_has_no_comments_and_a_deleted_one_takes_its_own() {
    let mut editor = two_slides();
    commit(
        &mut editor,
        &json!([
            comment("modern", "officekit", "New"),
            comment("legacy", "officekit", "Old"),
            {"op": "duplicate_slide", "slide": 1_u32, "after": 1_u32},
        ]),
    );
    let copy = "/ppt/slides/slide3.xml";
    assert_eq!(
        targets(editor.pptx(), copy, "comments"),
        Vec::<String>::new()
    );
    assert!(!xml(editor.pptx(), copy).contains("commentRel"));
    assert_eq!(comments(&editor).len(), 2);
    commit(
        &mut editor,
        &json!([{"op": "delete_slide", "slide": 1_u32}]),
    );
    let pptx = editor.pptx();
    assert!(!has(pptx, MODERN) && !has(pptx, LEGACY));
    assert!(has(pptx, AUTHORS) && has(pptx, COMMENT_AUTHORS));
    assert!(pptx.package().contains(&part(copy)));
    assert_eq!(comments(&editor), []);
}

#[test]
fn comment_operations_read_from_json() {
    let value = json!([
        comment("legacy", "a", "b"),
        on_shape(1, "/p:sp[1]"),
        {"op": "reply_comment", "comment": "c", "author": "a", "text": "b"},
        {"op": "resolve_comment", "comment": "c", "resolved": false},
        {"op": "delete_comment", "comment": "c"},
    ]);
    let [author, text, name] = ["a", "b", "c"].map(str::to_owned);
    assert_eq!(
        PresentationOperation::batch_from_json(&value).unwrap(),
        [
            PresentationOperation::AddComment {
                at: None,
                author: author.clone(),
                kind: SlideCommentKind::Legacy,
                shape: None,
                slide: 1,
                text: text.clone(),
            },
            PresentationOperation::AddComment {
                at: None,
                author: "officekit".to_owned(),
                kind: SlideCommentKind::Modern,
                shape: Some(on_slide(1, "/p:sp[1]")),
                slide: 1,
                text: "On the shape".to_owned(),
            },
            PresentationOperation::ReplyComment {
                author,
                comment: name.clone(),
                text,
            },
            PresentationOperation::ResolveComment {
                comment: name.clone(),
                resolved: false,
            },
            PresentationOperation::DeleteComment { comment: name },
        ]
    );
    for refused in [
        comment("new", "a", "b"),
        json!({"op": "add_comment", "slide": 1_u32, "author": "a", "text": "b"}),
        json!({"op": "resolve_comment", "comment": "c"}),
        json!({"op": "reply_comment", "comment": "c", "text": "b"}),
        json!({"op": "delete_comment"}),
    ] {
        let error = PresentationOperation::from_json(&refused).unwrap_err();
        assert!(matches!(error, EditError::Batch(_)), "{refused}");
    }
}
