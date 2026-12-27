#![cfg(feature = "transitional")]

use officekit_xml::conformance::ConformanceClass;
use officekit_xml::name::OfficeVersion;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::RelationshipType;
use officekit_xml::ready::ready_now;
use os_shim::mock::MemorySystem;
use serde_json::json;

use super::{
    Address, Content, EditError, Editor, Form, Operation, OutlineKind, Page, Position, Query,
};
use crate::docx::Docx;
use crate::parts::document_settings;
use crate::parts::kinds::WordprocessingKind;
use crate::validation::error::{ErrorCode, ValidationError};
use crate::validation::validator::Validator;

const MAIN: &str = "/word/document.xml";
const MAIN_RELATIONSHIPS: &str = "/word/_rels/document.xml.rels";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const NAMESPACES: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const VML: &str = "urn:schemas-microsoft-com:vml";
const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const WPS: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingShape";

/// A document whose body holds `body` and a final `w:sectPr`.
fn docx_with(body: &str) -> Docx {
    let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document {NAMESPACES}><w:body>{body}<w:sectPr/></w:body></w:document>"#
    );
    let main = docx.main_document_part().clone();
    let content_type = docx.package().content_type(&main).unwrap().to_owned();
    docx.package_mut()
        .set_part_bytes(&main, &content_type, xml.as_bytes())
        .unwrap();
    docx
}

fn editor(body: &str) -> Editor {
    Editor::open(
        docx_with(body),
        Validator::new(OfficeVersion::Microsoft365),
        false,
    )
}

fn address(path: &str) -> Address {
    Address::parse(&format!("{MAIN} {path}")).unwrap()
}

fn paragraph(index: usize) -> Address {
    address(&format!("/w:document[1]/w:body[1]/w:p[{index}]"))
}

fn run(paragraph_index: usize, run_index: usize) -> Address {
    address(&format!(
        "/w:document[1]/w:body[1]/w:p[{paragraph_index}]/w:r[{run_index}]"
    ))
}

fn apply(editor: &mut Editor, batch: &[Operation]) -> Result<super::Applied, Box<super::Refused>> {
    ready_now(editor.apply(&MemorySystem::new(), batch, false))
}

fn operation(value: &serde_json::Value) -> Operation {
    Operation::from_json(value).unwrap()
}

fn main_xml(editor: &Editor) -> String {
    let part = editor.docx().main_document_part().clone();
    String::from_utf8(editor.docx().package().part_bytes(&part).unwrap()).unwrap()
}

fn texts(editor: &Editor) -> Vec<String> {
    editor
        .search(&Query::new(".+").with(false, true))
        .unwrap()
        .into_iter()
        .map(|found| found.text)
        .collect()
}

fn codes(findings: &[ValidationError]) -> Vec<ErrorCode> {
    findings.iter().map(|finding| finding.code).collect()
}

fn plain(text: &str) -> String {
    format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>")
}

#[test]
fn an_address_reads_back_as_it_was_written() {
    let text = "/word/document.xml /w:document[1]/w:body[1]/w:tbl[2]/w:tr[1]";
    let parsed = Address::parse(text).unwrap();
    assert_eq!(parsed.to_string(), text);
    assert!(matches!(
        Address::parse("/word/document.xml"),
        Err(EditError::Address(_))
    ));
    assert!(matches!(
        Address::parse("/word/document.xml /w:body[0]"),
        Err(EditError::Address(_))
    ));
}

#[test]
fn a_document_that_does_not_validate_opens_and_holds_its_findings() {
    let mut editor = editor(&format!("<w:p><w:bogus/></w:p>{}", plain("Hello")));
    assert_eq!(codes(editor.findings()), [ErrorCode::InvalidChild]);
    let applied = apply(
        &mut editor,
        &[Operation::ReplaceText {
            end: Position::new(run(2, 1), 5),
            start: Position::new(run(2, 1), 0),
            text: "Bye".to_owned(),
        }],
    )
    .unwrap();
    assert_eq!(applied.changed.len(), 1);
    assert_eq!(codes(editor.findings()), [ErrorCode::InvalidChild]);
}

#[test]
fn search_crosses_runs_and_reads_only_the_text_word_shows() {
    let body = concat!(
        r#"<w:p><w:r><w:t>Hel</w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>lo world</w:t></w:r></w:p>"#,
        r#"<w:p><w:del w:id="1" w:author="A"><w:r><w:delText>hello gone</w:delText></w:r></w:del></w:p>"#,
        r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText>HELLO</w:instrText></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#,
        r#"<w:p><w:r><w:rPr><w:vanish/></w:rPr><w:t>hello hidden</w:t></w:r></w:p>"#,
    );
    let editor = editor(body);
    let found = editor.search(&Query::new("HELLO")).unwrap();
    assert_eq!(found.len(), 2);
    let first = &found[0];
    assert_eq!(first.text, "Hello");
    assert_eq!(first.paragraph, paragraph(1));
    assert_eq!(first.start, Position::new(run(1, 1), 0));
    assert_eq!(first.end, Position::new(run(1, 2), 2));
    assert!(!first.hidden);
    assert!(found[1].hidden);
    assert_eq!(
        editor
            .search(&Query::new("HELLO").with(true, false))
            .unwrap(),
        []
    );
    let regex = editor
        .search(&Query::new(r"w\w+d").with(false, true))
        .unwrap();
    assert_eq!(regex[0].text, "world");
    assert!(matches!(
        editor.search(&Query::new("(").with(false, true)),
        Err(EditError::Query(_))
    ));
}

#[test]
fn the_outline_lists_headings_tables_pictures_and_section_breaks() {
    let body = concat!(
        r#"<w:p><w:pPr><w:outlineLvl w:val="0"/></w:pPr><w:r><w:t>Title</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t>Body</w:t></w:r></w:p>"#,
        r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="100"/><w:gridCol w:w="100"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>A</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>B</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
        r#"<w:p><w:pPr><w:sectPr/></w:pPr></w:p>"#,
        r#"<w:p><w:pPr><w:outlineLvl w:val="1"/></w:pPr><w:r><w:t>Part</w:t></w:r></w:p>"#,
    );
    let outline = editor(body).outline().unwrap();
    let kinds: Vec<(OutlineKind, &str)> = outline
        .iter()
        .map(|entry| (entry.kind, entry.text.as_str()))
        .collect();
    assert_eq!(
        kinds,
        [
            (OutlineKind::Heading { level: 1 }, "Title"),
            (OutlineKind::Table, "A | B"),
            (OutlineKind::SectionBreak, ""),
            (OutlineKind::Heading { level: 2 }, "Part"),
        ]
    );
    assert_eq!(
        outline[1].address,
        address("/w:document[1]/w:body[1]/w:tbl[1]")
    );
}

#[test]
fn a_read_pages_the_blocks_of_a_container_as_json() {
    let body = format!("{}{}{}", plain("one"), plain("two"), plain("three"));
    let editor = editor(&body);
    let body_address = address("/w:document[1]/w:body[1]");
    let read = editor
        .read(&body_address, Form::Json, Page::new(1, 1))
        .unwrap();
    assert_eq!(read.total, 3);
    assert_eq!(read.blocks.len(), 1);
    assert_eq!(read.blocks[0].0, paragraph(2));
    let value: serde_json::Value = serde_json::from_str(&read.blocks[0].1).unwrap();
    assert_eq!(value["name"], "w:p");
    assert_eq!(
        value["namespaces"]["w"],
        "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
    );
    assert_eq!(value["children"][0]["children"][0]["children"][0], "two");
    assert!(matches!(
        editor.read(&body_address, Form::Markdown, Page::new(0, 1)),
        Err(EditError::NoMarkdown)
    ));
    assert!(matches!(
        editor.read(&run(1, 1), Form::Json, Page::new(0, 1)),
        Err(EditError::NotAContainer(_))
    ));
}

#[test]
fn a_committed_batch_names_what_it_changed_and_asks_word_to_refresh_fields() {
    let mut editor = editor(&plain("one"));
    let batch = [operation(&json!({
        "op": "insert_after",
        "target": paragraph(1).to_string(),
        "json": {"name": "w:p", "namespaces": {"w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main"}, "children": [{"name": "w:r", "children": [{"name": "w:t", "children": ["two"]}]}]},
    }))];
    let applied = apply(&mut editor, &batch).unwrap();
    assert_eq!(applied.changed, [paragraph(2)]);
    assert_eq!(texts(&editor), ["one", "two"]);
    let xml = main_xml(&editor);
    assert!(!xml.contains("okmark"), "{xml}");
    assert!(!xml.contains("<w:p xmlns:w="), "{xml}");
    let settings = editor
        .docx()
        .package()
        .part_bytes(&PartName::new("/word/settings.xml").unwrap())
        .unwrap();
    assert!(
        String::from_utf8(settings)
            .unwrap()
            .contains(r#"<w:updateFields w:val="true"/>"#)
    );
}

#[test]
fn a_batch_whose_result_does_not_validate_changes_nothing() {
    let mut editor = editor(&plain("one"));
    let before = main_xml(&editor);
    let batch = [operation(&json!({
        "op": "insert_before",
        "target": paragraph(1).to_string(),
        "json": {"name": "w:p", "namespaces": {"w": "http://schemas.openxmlformats.org/wordprocessingml/2006/main"}, "children": [{"name": "w:bogus"}]},
    }))];
    let refused = apply(&mut editor, &batch).unwrap_err();
    assert_ne!(refused.findings.len(), 0);
    assert!(refused.operation.is_none());
    assert_eq!(main_xml(&editor), before);
}

#[test]
fn an_operation_that_cannot_be_applied_names_its_index() {
    let mut editor = editor(&plain("one"));
    let batch = [
        operation(&json!({"op": "delete", "target": paragraph(1).to_string()})),
        operation(&json!({"op": "delete", "target": paragraph(5).to_string()})),
    ];
    let refused = apply(&mut editor, &batch).unwrap_err();
    assert!(matches!(
        refused.operation,
        Some((1, EditError::NotFound(_)))
    ));
    assert_eq!(texts(&editor), ["one"]);
    let markdown = [Operation::Replace {
        content: Content::Markdown("# Title".to_owned()),
        target: paragraph(1),
    }];
    let markdown_refused = apply(&mut editor, &markdown).unwrap_err();
    assert!(matches!(
        markdown_refused.operation,
        Some((0, EditError::NoMarkdown))
    ));
}

#[test]
fn a_payload_with_an_undeclared_prefix_is_refused() {
    let mut editor = editor(&plain("one"));
    let batch = [operation(&json!({
        "op": "replace",
        "target": paragraph(1).to_string(),
        "json": {"name": "w:p"},
    }))];
    let refused = apply(&mut editor, &batch).unwrap_err();
    assert!(
        matches!(&refused.operation, Some((0, EditError::UndeclaredPrefix(prefix))) if prefix == "w")
    );
}

#[test]
fn a_dry_run_validates_and_commits_nothing() {
    let mut editor = editor(&format!("{}{}", plain("one"), plain("two")));
    let batch = [operation(
        &json!({"op": "delete", "target": paragraph(1).to_string()}),
    )];
    let applied = ready_now(editor.apply(&MemorySystem::new(), &batch, true)).unwrap();
    assert_eq!(applied.changed.len(), 0);
    assert_eq!(texts(&editor), ["one", "two"]);
}

#[test]
fn a_move_puts_the_element_before_the_other() {
    let mut editor = editor(&format!(
        "{}{}{}",
        plain("one"),
        plain("two"),
        plain("three")
    ));
    let batch = [operation(
        &json!({"op": "move", "target": paragraph(3).to_string(), "before": paragraph(1).to_string()}),
    )];
    let applied = apply(&mut editor, &batch).unwrap();
    assert_eq!(applied.changed, [paragraph(1)]);
    assert_eq!(texts(&editor), ["three", "one", "two"]);
    let inside = [operation(
        &json!({"op": "move", "target": paragraph(1).to_string(), "before": run(1, 1).to_string()}),
    )];
    assert!(matches!(
        apply(&mut editor, &inside).unwrap_err().operation,
        Some((0, EditError::Position(_)))
    ));
}

#[test]
fn replacing_text_keeps_the_formatting_of_the_run_it_starts_in() {
    let body = "<w:p><w:r><w:rPr><w:b/></w:rPr><w:t>Hello </w:t></w:r><w:r><w:t>big</w:t></w:r><w:r><w:t> world</w:t></w:r></w:p>";
    let mut editor = editor(body);
    let batch = [Operation::ReplaceText {
        end: Position::new(run(1, 3), 0),
        start: Position::new(run(1, 1), 4),
        text: "p\tthe".to_owned(),
    }];
    let applied = apply(&mut editor, &batch).unwrap();
    assert_eq!(applied.changed, [run(1, 1)]);
    assert_eq!(texts(&editor), ["Hellp\tthe world"]);
    let xml = main_xml(&editor);
    assert!(xml.contains(r#"<w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">Hell</w:t><w:t xml:space="preserve">p</w:t><w:tab/><w:t xml:space="preserve">the</w:t></w:r>"#), "{xml}");
    assert!(!xml.contains("big"), "{xml}");
}

#[test]
fn deleting_a_paragraph_moves_a_range_end_it_does_not_hold_both_ends_of() {
    let body = concat!(
        r#"<w:p><w:bookmarkStart w:id="0" w:name="mark"/><w:r><w:t>one</w:t></w:r></w:p>"#,
        r#"<w:p><w:r><w:t>two</w:t></w:r><w:bookmarkEnd w:id="0"/></w:p>"#,
        r#"<w:p><w:bookmarkStart w:id="1" w:name="inside"/><w:r><w:t>three</w:t></w:r><w:bookmarkEnd w:id="1"/></w:p>"#,
    );
    let mut editor = editor(body);
    let batch = [
        operation(&json!({"op": "delete", "target": paragraph(3).to_string()})),
        operation(&json!({"op": "delete", "target": paragraph(1).to_string()})),
    ];
    apply(&mut editor, &batch).unwrap();
    let xml = main_xml(&editor);
    assert!(xml.contains(r#"<w:p><w:bookmarkStart w:id="0" w:name="mark"/><w:r><w:t>two</w:t></w:r><w:bookmarkEnd w:id="0"/></w:p>"#), "{xml}");
    assert!(!xml.contains("inside"), "{xml}");
}

#[test]
fn deleting_the_end_of_a_section_is_refused() {
    let mut editor = editor(&format!(
        "{}<w:p><w:pPr><w:sectPr/></w:pPr></w:p>{}",
        plain("one"),
        plain("two")
    ));
    let batch = [operation(
        &json!({"op": "delete", "target": paragraph(2).to_string()}),
    )];
    let refused = apply(&mut editor, &batch).unwrap_err();
    let (addresses, reason) =
        if let Some((0, EditError::Carries { addresses, reason })) = &refused.operation {
            (addresses.clone(), reason.clone())
        } else {
            (Vec::new(), String::new())
        };
    assert!(reason.contains("section"), "{reason}");
    assert_eq!(
        addresses,
        [address(
            "/w:document[1]/w:body[1]/w:p[2]/w:pPr[1]/w:sectPr[1]"
        )]
    );
}

#[test]
fn a_comment_is_added_answered_resolved_and_listed_as_a_thread() {
    let mut editor = editor(&plain("Hello world"));
    let add = [Operation::AddComment {
        author: "Ana".to_owned(),
        end: Position::new(run(1, 1), 5),
        initials: "A".to_owned(),
        start: Position::new(run(1, 1), 0),
        text: "Check this".to_owned(),
    }];
    apply(&mut editor, &add).unwrap();
    let reply = [
        operation(
            &json!({"op": "reply_to_comment", "parent": 0_u32, "author": "Luis", "initials": "L", "text": "Done"}),
        ),
        operation(&json!({"op": "resolve_comment", "id": 0_u32})),
    ];
    apply(&mut editor, &reply).unwrap();
    let comments = editor.comments().unwrap();
    assert_eq!(comments.len(), 1);
    let first = &comments[0];
    assert_eq!(
        (first.id, first.author.as_str(), first.text.as_str()),
        (0_u32, "Ana", "Check this")
    );
    assert!(first.resolved);
    let (start, end) = first.anchor.clone().unwrap();
    assert_eq!(start.offset, 0);
    assert_eq!(end.offset, 5);
    assert_eq!(first.replies.len(), 1);
    assert_eq!(
        (first.replies[0].id, first.replies[0].text.as_str()),
        (1_u32, "Done")
    );
    assert_eq!(texts(&editor)[0], "Hello world");
    let xml = main_xml(&editor);
    assert!(
        xml.contains(r#"<w:commentRangeStart w:id="0"/><w:commentRangeStart w:id="1"/>"#),
        "{xml}"
    );
}

#[test]
fn a_mark_left_in_a_part_stored_mid_batch_is_taken_out() {
    let mut editor = editor(&format!("{}{}", plain("Hello world"), plain("Second")));
    let batch = [
        Operation::AddComment {
            author: "Ana".to_owned(),
            end: Position::new(run(1, 1), 5),
            initials: "A".to_owned(),
            start: Position::new(run(1, 1), 0),
            text: "One".to_owned(),
        },
        operation(
            &json!({"op": "reply_to_comment", "parent": 0_u32, "author": "Luis", "text": "Two"}),
        ),
        operation(&json!({"op": "resolve_comment", "id": 0_u32})),
        Operation::AddComment {
            author: "Ana".to_owned(),
            end: Position::new(run(2, 1), 6),
            initials: "A".to_owned(),
            start: Position::new(run(2, 1), 0),
            text: "Three".to_owned(),
        },
    ];
    let applied = apply(&mut editor, &batch).unwrap();
    assert!(
        applied
            .changed
            .iter()
            .any(|address| address.part.as_str() == "/word/commentsExtended.xml")
    );
    for part in editor.docx().package().part_names().unwrap() {
        let bytes = String::from_utf8(editor.docx().package().part_bytes(&part).unwrap())
            .unwrap_or_default();
        assert!(!bytes.contains("urn:officekit:edit"), "{part}");
    }
}

#[test]
fn deleting_the_paragraph_of_a_comment_deletes_the_comment_and_its_replies() {
    let mut editor = editor(&format!("{}{}", plain("Hello world"), plain("Kept")));
    let batch = [
        Operation::AddComment {
            author: "Ana".to_owned(),
            end: Position::new(run(1, 1), 11),
            initials: "A".to_owned(),
            start: Position::new(run(1, 1), 6),
            text: "On world".to_owned(),
        },
        operation(
            &json!({"op": "reply_to_comment", "parent": 0_u32, "author": "Luis", "text": "Yes"}),
        ),
    ];
    apply(&mut editor, &batch).unwrap();
    assert_eq!(editor.comments().unwrap().len(), 1);
    let delete = [operation(
        &json!({"op": "delete", "target": paragraph(1).to_string()}),
    )];
    apply(&mut editor, &delete).unwrap();
    assert_eq!(editor.comments().unwrap(), []);
    assert_eq!(texts(&editor), ["Kept"]);
}

#[test]
fn a_batch_reads_from_json_and_names_what_is_wrong() {
    let batch = json!([
        {"op": "replace_text", "start": {"run": run(1, 1).to_string(), "offset": 0_u32}, "end": {"run": run(1, 1).to_string(), "offset": 2_u32}, "text": "x"},
        {"op": "resolve_comment", "id": 3_u32, "resolved": false},
    ]);
    let operations = Operation::batch_from_json(&batch).unwrap();
    assert!(matches!(
        operations[1],
        Operation::ResolveComment {
            id: 3,
            resolved: false
        }
    ));
    assert!(matches!(
        Operation::from_json(&json!({"op": "fly"})),
        Err(EditError::Batch(_))
    ));
    assert!(matches!(
        Operation::from_json(&json!({"op": "delete"})),
        Err(EditError::Batch(_))
    ));
    assert!(matches!(
        Operation::batch_from_json(&json!({})),
        Err(EditError::Batch(_))
    ));
}

/// The operation `op` on `target` with a `w:p` that has an undeclared attribute when `undeclared`.
fn paragraph_operation(op: &str, target: &Address, undeclared: bool) -> Operation {
    let attributes = if undeclared {
        json!({"w:bogus": "1"})
    } else {
        json!({})
    };
    operation(&json!({
        "op": op,
        "target": target.to_string(),
        "json": {"name": "w:p", "namespaces": {"w": WORD}, "attributes": attributes},
    }))
}

/// A paragraph for each of `ids`, holding a `v:fill` with that id, which is unique without case.
fn fills(ids: &[&str]) -> String {
    ids.iter()
        .map(|id| {
            format!(r#"<w:p><w:r><w:pict><v:rect xmlns:v="{VML}"><v:fill id="{id}"/></v:rect></w:pict></w:r></w:p>"#)
        })
        .collect::<Vec<_>>()
        .concat()
}

/// The third paragraph's `v:fill` replaced by one with the id `id`.
fn third_fill(id: &str) -> Operation {
    operation(&json!({
        "op": "replace",
        "target": format!("{}/w:pict[1]/v:rect[1]/v:fill[1]", run(3, 1)),
        "json": {"name": "v:fill", "namespaces": {"v": VML}, "attributes": {"id": id}},
    }))
}

#[test]
fn a_held_finding_moves_with_its_element() {
    let mut editor = editor(&format!(r#"{}<w:p w:bogus="1"/>"#, plain("One")));
    assert_eq!(codes(editor.findings()), [ErrorCode::UndeclaredAttribute]);
    apply(
        &mut editor,
        &[paragraph_operation("insert_before", &paragraph(1), false)],
    )
    .unwrap();
    assert_eq!(editor.findings().len(), 1);
    assert_eq!(
        editor.findings()[0].path_text(),
        "/w:document[1]/w:body[1]/w:p[3]"
    );
}

#[test]
fn one_more_holder_of_a_duplicated_value_is_refused() {
    let mut editor = editor(&fills(&["R", "R", "Z"]));
    assert_eq!(
        codes(editor.findings()),
        [ErrorCode::DuplicateAttributeValue]
    );
    assert_eq!(editor.findings()[0].holders, 2);
    let refused = apply(&mut editor, &[third_fill("r")]).unwrap_err();
    assert_eq!(
        codes(&refused.findings),
        [ErrorCode::DuplicateAttributeValue]
    );
    assert_eq!(refused.findings[0].holders, 3);
}

#[test]
fn one_holder_fewer_of_a_duplicated_value_is_kept() {
    let mut editor = editor(&fills(&["R", "R", "R"]));
    apply(&mut editor, &[third_fill("Z")]).unwrap();
    assert_eq!(
        codes(editor.findings()),
        [ErrorCode::DuplicateAttributeValue]
    );
    assert_eq!(editor.findings()[0].holders, 2);
}

#[test]
fn every_finding_is_held_whatever_the_validators_limit_and_the_new_one_is_named() {
    let mut editor = editor(&r#"<w:p w:bogus="1"/>"#.repeat(1001));
    assert_eq!(editor.findings().len(), 1001);
    let refused = apply(
        &mut editor,
        &[paragraph_operation("insert_after", &paragraph(500), true)],
    )
    .unwrap_err();
    assert_eq!(refused.findings.len(), 1);
    assert_eq!(
        refused.findings[0].path_text(),
        "/w:document[1]/w:body[1]/w:p[501]"
    );
    assert_eq!(editor.findings().len(), 1001);
}

#[test]
fn a_markup_compatibility_finding_counts_once_for_its_element() {
    let compatibility = "http://schemas.openxmlformats.org/markup-compatibility/2006";
    let shapes = "http://schemas.microsoft.com/office/word/2010/wordprocessingShape";
    let mut editor = editor(&format!(
        r#"<w:p><w:r><mc:AlternateContent xmlns:mc="{compatibility}" xmlns:wps="{shapes}" mc:Ignorable="zz"><mc:Choice Requires="wps"><w:t>a</w:t></mc:Choice></mc:AlternateContent></w:r></w:p>"#
    ));
    let repeated = ErrorCode::UndeclaredPrefixInIgnorable;
    assert_eq!(codes(editor.findings()), [repeated; 2]);
    apply(
        &mut editor,
        &[operation(&json!({
            "op": "insert_after",
            "target": format!("{}/mc:AlternateContent[1]/mc:Choice[1]", run(1, 1)),
            "json": {
                "name": "mc:Choice",
                "namespaces": {"mc": compatibility, "w": WORD, "wps": shapes},
                "attributes": {"Requires": "wps"},
                "children": [{"name": "w:t", "children": ["b"]}],
            },
        }))],
    )
    .unwrap();
    assert_eq!(codes(editor.findings()), [repeated; 3]);
}

#[test]
fn children_of_one_name_in_a_broken_list_change_places() {
    let mut editor = editor(&format!("{}{}<w:bogus/>", plain("One"), plain("Two")));
    assert_eq!(codes(editor.findings()), [ErrorCode::InvalidChild]);
    apply(
        &mut editor,
        &[Operation::Move {
            before: paragraph(1),
            target: paragraph(2),
        }],
    )
    .unwrap();
    assert_eq!(texts(&editor), ["Two", "One"]);
    assert_eq!(codes(editor.findings()), [ErrorCode::InvalidChild]);
}

#[test]
fn a_warning_the_batch_adds_refuses_it_only_when_warnings_fail() {
    let batch = [operation(&json!({
        "op": "replace",
        "target": paragraph(1).to_string(),
        "json": {
            "name": "w:p",
            "namespaces": {"w": WORD},
            "children": [{
                "name": "w:pPr",
                "children": [{"name": "w:pStyle", "attributes": {"w:val": "Missing"}}],
            }],
        },
    }))];
    let body = plain("One");
    let mut lenient = editor(&body);
    let applied = apply(&mut lenient, &batch).unwrap();
    assert_eq!(
        codes(&applied.warnings),
        [ErrorCode::ReferencedStyleNotFound]
    );
    let mut strict = Editor::open(
        docx_with(&body),
        Validator::new(OfficeVersion::Microsoft365),
        true,
    );
    let refused = apply(&mut strict, &batch).unwrap_err();
    assert_eq!(
        codes(&refused.findings),
        [ErrorCode::ReferencedStyleNotFound]
    );
}

#[test]
fn settings_whose_list_of_children_is_broken_stay_as_they_are() {
    let mut docx = docx_with(&plain("Hello"));
    let settings = PartName::new("/word/settings.xml").unwrap();
    let written = format!(
        r#"<w:settings xmlns:w="{WORD}"><w:compat/><w:zoom w:percent="100"/></w:settings>"#
    );
    let main = docx.main_document_part().clone();
    let package = docx.package_mut();
    package
        .set_part_bytes(
            &settings,
            document_settings::CONTENT_TYPE,
            written.as_bytes(),
        )
        .unwrap();
    package
        .relate(
            Some(&main),
            &settings,
            RelationshipType::SETTINGS.transitional,
        )
        .unwrap();
    let mut editor = Editor::open(docx, Validator::new(OfficeVersion::Microsoft365), false);
    assert_eq!(codes(editor.findings()), [ErrorCode::UnexpectedChild]);
    apply(
        &mut editor,
        &[Operation::ReplaceText {
            end: Position::new(run(1, 1), 5),
            start: Position::new(run(1, 1), 0),
            text: "Bye".to_owned(),
        }],
    )
    .unwrap();
    assert_eq!(codes(editor.findings()), [ErrorCode::UnexpectedChild]);
    let kept = editor.docx().package().part_bytes(&settings).unwrap();
    assert!(!String::from_utf8(kept).unwrap().contains("updateFields"));
}

#[test]
fn a_deleted_relationship_goes_and_the_one_the_refresh_adds_stays() {
    let mut docx = docx_with(&plain("Hello"));
    let main = docx.main_document_part().clone();
    docx.package_mut()
        .relate_external(Some(&main), "https://example.com/", "urn:example")
        .unwrap();
    let index = docx.package().related(Some(&main)).unwrap().len();
    let mut editor = Editor::open(docx, Validator::new(OfficeVersion::Microsoft365), false);
    apply(
        &mut editor,
        &[operation(&json!({
            "op": "delete",
            "target": format!("/word/_rels/document.xml.rels /Relationships[1]/Relationship[{index}]"),
        }))],
    )
    .unwrap();
    let related = editor.docx().package().related(Some(&main)).unwrap();
    assert!(related.iter().all(|found| found.type_uri != "urn:example"));
    assert!(
        related
            .iter()
            .any(|found| RelationshipType::SETTINGS.matches(&found.type_uri)),
        "{related:?}"
    );
}

/// An editor over a document with two external relationships, and with a settings part when
/// `settings`.
fn related_editor(settings: bool) -> Editor {
    let mut docx = docx_with(&plain("Hello"));
    let main = docx.main_document_part().clone();
    let package = docx.package_mut();
    for target in ["https://example.com/one", "https://example.com/two"] {
        package
            .relate_external(Some(&main), target, "urn:example")
            .unwrap();
    }
    if settings {
        let part = PartName::new("/word/settings.xml").unwrap();
        let written = format!(r#"<w:settings xmlns:w="{WORD}"/>"#);
        package
            .set_part_bytes(&part, document_settings::CONTENT_TYPE, written.as_bytes())
            .unwrap();
        package
            .relate(Some(&main), &part, RelationshipType::SETTINGS.transitional)
            .unwrap();
    }
    Editor::open(docx, Validator::new(OfficeVersion::Microsoft365), false)
}

fn main_relationship(index: usize) -> String {
    format!("{MAIN_RELATIONSHIPS} /Relationships[1]/Relationship[{index}]")
}

fn main_relationship_ids(editor: &Editor) -> Vec<String> {
    let main = editor.docx().main_document_part();
    let related = editor.docx().package().related(Some(main)).unwrap();
    related.into_iter().map(|found| found.id).collect()
}

/// The JSON of a hyperlink relationship for each of `ids`.
fn hyperlinks(ids: &[&str]) -> serde_json::Value {
    ids.iter()
        .map(|id| {
            json!({
                "name": "Relationship",
                "namespaces": {"": "http://schemas.openxmlformats.org/package/2006/relationships"},
                "attributes": {
                    "Id": id,
                    "Type": RelationshipType::HYPERLINK.transitional,
                    "Target": "https://example.com/",
                    "TargetMode": "External",
                },
            })
        })
        .collect()
}

fn insert_hyperlinks(index: usize, ids: &[&str]) -> Operation {
    operation(&json!({
        "op": "insert_after",
        "target": main_relationship(index),
        "json": hyperlinks(ids),
    }))
}

/// The addresses of the relationships `ids`, in the part's order.
fn relationship_addresses(editor: &Editor, ids: &[&str]) -> Vec<Address> {
    main_relationship_ids(editor)
        .iter()
        .enumerate()
        .filter(|(_, id)| ids.contains(&id.as_str()))
        .map(|(index, _)| Address::parse(&main_relationship(index + 1)).unwrap())
        .collect()
}

#[test]
fn inserted_relationships_are_among_the_changed_whatever_the_refresh_adds() {
    for settings in [false, true] {
        for ids in [&["rIdNew"][..], &["rIdNew", "rIdOther"]] {
            let mut editor = related_editor(settings);
            let last = main_relationship_ids(&editor).len();
            let applied = apply(&mut editor, &[insert_hyperlinks(last, ids)]).unwrap();
            assert_eq!(applied.changed.len(), ids.len());
            assert_eq!(applied.changed, relationship_addresses(&editor, ids));
            let part = PartName::new(MAIN_RELATIONSHIPS).unwrap();
            let stored = editor.docx().package().part_bytes(&part).unwrap();
            assert!(
                !String::from_utf8(stored)
                    .unwrap()
                    .contains("urn:officekit:edit")
            );
        }
    }
}

#[test]
fn a_replaced_and_a_moved_relationship_are_among_the_changed() {
    let first = main_relationship(1);
    for value in [
        json!({"op": "replace", "target": first, "json": hyperlinks(&["rIdNew"])}),
        json!({"op": "move", "target": main_relationship(2), "before": first}),
    ] {
        let mut editor = related_editor(false);
        let applied = apply(&mut editor, &[operation(&value)]).unwrap();
        assert_eq!(applied.changed, [Address::parse(&first).unwrap()]);
    }
}

#[test]
fn a_relationship_inserted_and_then_deleted_is_not_among_the_changed() {
    let probe = related_editor(false);
    let last = main_relationship_ids(&probe).len();
    let next = probe
        .docx()
        .package()
        .duplicate()
        .unwrap()
        .relate_external(
            Some(probe.docx().main_document_part()),
            "https://example.com/",
            "urn:example",
        )
        .unwrap();
    for id in ["rIdNew", &next] {
        let mut editor = related_editor(false);
        let batch = [
            insert_hyperlinks(last, &[id]),
            operation(&json!({"op": "delete", "target": main_relationship(last + 1)})),
        ];
        let applied = apply(&mut editor, &batch).unwrap();
        assert_eq!(applied.changed, []);
    }
}

/// That a paragraph whose one run holds `content` is refused in a footnote and kept in the body.
fn refused_in_a_footnote(content: &serde_json::Value) {
    let mut docx = docx_with(&plain("one"));
    let main = docx.main_document_part().clone();
    let notes = PartName::new("/word/footnotes.xml").unwrap();
    let xml = format!(
        r#"<w:footnotes {NAMESPACES}><w:footnote w:id="2">{}</w:footnote></w:footnotes>"#,
        plain("note")
    );
    docx.package_mut()
        .set_part_bytes(
            &notes,
            "application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml",
            xml.as_bytes(),
        )
        .unwrap();
    docx.package_mut()
        .relate(
            Some(&main),
            &notes,
            RelationshipType::FOOTNOTES.in_class(ConformanceClass::Transitional),
        )
        .unwrap();
    let mut editor = Editor::open(docx, Validator::new(OfficeVersion::Microsoft365), false);
    assert_eq!(codes(editor.findings()), []);
    let insert = |target: &str| {
        operation(&json!({
            "op": "insert_after",
            "target": target,
            "json": {
                "name": "w:p",
                "namespaces": {"w": WORD, "v": VML, "mc": MC, "wps": WPS},
                "children": [{"name": "w:r", "children": [content]}],
            },
        }))
    };
    let footnote = "/word/footnotes.xml /w:footnotes[1]/w:footnote[1]/w:p[1]";
    let before = editor.docx().package().part_bytes(&notes).unwrap();
    let refused = apply(&mut editor, &[insert(footnote)]).unwrap_err();
    assert_eq!(
        codes(&refused.findings),
        [ErrorCode::ElementNotAllowedWithin]
    );
    assert_eq!(editor.docx().package().part_bytes(&notes).unwrap(), before);
    apply(&mut editor, &[insert(&paragraph(1).to_string())]).unwrap();
}

/// The JSON of a `w:pict` of a text box.
fn vml_box() -> serde_json::Value {
    json!({"name": "w:pict", "children": [
        {"name": "v:rect", "children": [{"name": "v:textbox", "children": [
            {"name": "w:txbxContent", "children": [{"name": "w:p"}]},
        ]}]},
    ]})
}

#[test]
fn a_batch_that_puts_a_text_box_into_a_footnote_is_refused() {
    refused_in_a_footnote(&vml_box());
}

#[test]
fn a_batch_that_puts_a_text_box_only_in_a_choice_into_a_footnote_is_refused() {
    refused_in_a_footnote(&json!({"name": "mc:AlternateContent", "children": [
        {"name": "mc:Choice", "attributes": {"Requires": "wps"}, "children": [vml_box()]},
    ]}));
}
