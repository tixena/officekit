#![cfg(feature = "transitional")]

use std::time::UNIX_EPOCH;

use officekit_xml::name::OfficeVersion;
use officekit_xml::packaging::package::Package;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::RelationshipType;
use os_shim::System as _;
use os_shim::mock::MemorySystem;
use serde_json::{Value, json};

use super::{ChildNames, Gate, Trees, child_names, unaccounted};
use crate::docx::Docx;
use crate::edit::file::EditedFile;
use crate::edit::json::element_to_json;
use crate::edit::operation::{ElementOperation, remove};
use crate::edit::session::{Session, resolve};
use crate::edit::tree::{at, find};
use crate::edit::{Address, EditError, scope_at};
use crate::parts::kinds::{PresentationKind, SpreadsheetKind, WordprocessingKind};
use crate::parts::{header, slide_layout};
use crate::pptx::Pptx;
use crate::validation::error::{ErrorCode, ValidationError};
use crate::validation::validator::Validator;
use crate::xlsx::Xlsx;

const BROKEN_LIST: &str = "/ppt/presentation.xml /p:presentation[1]: schema UnexpectedChild: the element holds p:photoAlbum where it does not expect it";
const BROKEN_PARAGRAPH: &str = "<w:p><w:bogus/></w:p>";
const HEADER: &str = "/word/header1.xml";
const KINSOKU: &str = "/ppt/presentation.xml /p:presentation[1]/p:kinsoku[1]";
const LAYOUT: &str = "/ppt/slideLayouts/slideLayout1.xml";
const LAYOUTS: &str = "/ppt/slideLayouts/slideLayout{}.xml";
const MASTER: &str = "/ppt/slideMasters/slideMaster1.xml";
const MAIN: &str = "/word/document.xml";
const PHOTO_ALBUM: &str = "/ppt/presentation.xml /p:presentation[1]/p:photoAlbum[1]";
const PRESENTATION: &str = "/ppt/presentation.xml";
const RELATIONSHIPS: &str = "/ppt/_rels/presentation.xml.rels";
const SIZE: &str = "/ppt/presentation.xml /p:presentation[1]/p:sldSz[1]";
const THEME: &str = "/ppt/theme/theme1.xml";
const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

fn gate<F>(file: F) -> Gate<F>
where
    F: EditedFile,
{
    Gate::open(file, Validator::new(OfficeVersion::Microsoft365), false)
}

fn presentation() -> Gate<Pptx> {
    gate(Pptx::new(PresentationKind::Presentation).unwrap())
}

fn address(text: &str) -> Address {
    Address::parse(text).unwrap()
}

fn part(name: &str) -> PartName {
    PartName::new(name).unwrap()
}

fn xml<F>(file: &F, name: &str) -> String
where
    F: EditedFile,
{
    String::from_utf8(file.file_package().part_bytes(&part(name)).unwrap()).unwrap()
}

fn operation(value: &Value) -> ElementOperation {
    ElementOperation::from_json(value).unwrap().unwrap()
}

/// The JSON of the element at `target`.
fn json_at<F>(session: &mut Session<F>, target: &Address) -> Value
where
    F: EditedFile,
{
    let document = session.read(&target.part).unwrap();
    let loc = resolve(document, target).unwrap();
    element_to_json(
        at(&document.root, &loc).unwrap(),
        &scope_at(&document.root, &loc),
    )
}

fn smaller_size() -> ElementOperation {
    operation(&json!({
        "op": "replace",
        "target": SIZE,
        "json": {
            "name": "p:sldSz",
            "namespaces": {"p": "http://schemas.openxmlformats.org/presentationml/2006/main"},
            "attributes": {"cx": "9144000", "cy": "6858000"},
        },
    }))
}

/// Add a copy of the first slide layout, related from the master.
fn add_layout(session: &mut Session<Pptx>) -> (PartName, String) {
    let root = session.read(&part(LAYOUT)).unwrap().root.clone();
    session
        .add_numbered_part(
            &part(MASTER),
            &RelationshipType::SLIDE_LAYOUT,
            slide_layout::CONTENT_TYPE,
            LAYOUTS,
            root,
        )
        .unwrap()
}

#[test]
fn an_element_of_a_presentation_is_replaced() {
    let mut gate = presentation();
    let mut session = gate.begin().unwrap();
    smaller_size().apply(&mut session).unwrap();
    let applied = gate.finish(session, false).unwrap();
    assert_eq!(applied.changed, [address(SIZE)]);
    assert!(xml(&gate.file, PRESENTATION).contains(r#"cx="9144000""#));
}

#[test]
fn an_element_of_a_workbook_is_replaced() {
    let mut gate = gate(Xlsx::new(SpreadsheetKind::Workbook).unwrap());
    let sheets = address("/xl/workbook.xml /workbook[1]/sheets[1]");
    let mut session = gate.begin().unwrap();
    let json = json_at(&mut session, &sheets);
    operation(&json!({"op": "replace", "target": sheets.to_string(), "json": json}))
        .apply(&mut session)
        .unwrap();
    let applied = gate.finish(session, false).unwrap();
    assert_eq!(applied.changed, [sheets]);
}

#[test]
fn a_dry_run_keeps_the_file() {
    let mut gate = presentation();
    let mut session = gate.begin().unwrap();
    smaller_size().apply(&mut session).unwrap();
    let applied = gate.finish(session, true).unwrap();
    assert_eq!(applied.changed, [address(SIZE)]);
    assert!(xml(&gate.file, PRESENTATION).contains(r#"cx="12192000""#));
}

#[test]
fn elements_are_inserted_moved_and_deleted() {
    let mut gate = presentation();
    let mut session = gate.begin().unwrap();
    let size = json_at(&mut session, &address(SIZE));
    let second = "/ppt/presentation.xml /p:presentation[1]/p:sldSz[2]";
    let third = "/ppt/presentation.xml /p:presentation[1]/p:sldSz[3]";
    for value in [
        json!({"op": "insert_after", "target": SIZE, "json": [size]}),
        json!({"op": "insert_before", "target": SIZE, "json": size}),
        json!({"op": "delete", "target": third}),
        json!({"op": "move", "target": second, "before": SIZE}),
        json!({"op": "delete", "target": second}),
    ] {
        operation(&value).apply(&mut session).unwrap();
    }
    let applied = gate.finish(session, false).unwrap();
    assert_eq!(applied.changed, [address(SIZE)]);
    assert_eq!(xml(&gate.file, PRESENTATION).matches("<p:sldSz").count(), 1);
}

#[test]
fn a_removed_element_is_not_among_the_changed() {
    let mut gate = presentation();
    let mut session = gate.begin().unwrap();
    let masters = address("/ppt/presentation.xml /p:presentation[1]/p:sldMasterIdLst[1]");
    remove(&mut session, &masters).unwrap();
    let applied = gate.finish(session, false).unwrap();
    assert_eq!(applied.changed, []);
    assert!(!xml(&gate.file, PRESENTATION).contains("p:sldMasterIdLst"));
}

#[test]
fn a_result_that_does_not_pass_is_refused() {
    let mut gate = presentation();
    let mut session = gate.begin().unwrap();
    let notes = address("/ppt/presentation.xml /p:presentation[1]/p:notesSz[1]");
    remove(&mut session, &notes).unwrap();
    let refused = gate.finish(session, false).unwrap_err();
    assert_eq!(refused.findings.len(), 1);
    assert_eq!(refused.findings[0].code, ErrorCode::MissingChild);
    assert!(
        refused.findings[0]
            .line()
            .contains("the element ends before a child it requires, expected p:notesSz")
    );
    assert!(xml(&gate.file, PRESENTATION).contains("p:notesSz"));
}

#[test]
fn removing_an_absent_element_or_the_root_fails() {
    let mut session = presentation().begin().unwrap();
    let absent = address("/ppt/presentation.xml /p:presentation[1]/p:sldIdLst[1]");
    let not_found = remove(&mut session, &absent).unwrap_err();
    assert!(matches!(not_found, EditError::NotFound(found) if found == absent));
    let root = address("/ppt/presentation.xml /p:presentation[1]");
    let position = remove(&mut session, &root).unwrap_err();
    assert!(
        matches!(position, EditError::Position(reason) if reason.ends_with("is the part's root"))
    );
}

#[test]
fn an_element_operation_reads_json_only() {
    let markdown = ElementOperation::from_json(&json!({
        "op": "replace",
        "target": SIZE,
        "markdown": "text",
    }))
    .unwrap_err();
    assert!(
        matches!(markdown, EditError::Batch(reason) if reason.starts_with("`json` is missing"))
    );
    let other = ElementOperation::from_json(&json!({"op": "set_cells"})).unwrap();
    assert_eq!(other, None);
}

#[test]
fn a_numbered_part_takes_the_first_free_number() {
    let mut session = presentation().begin().unwrap();
    let (name, id) = add_layout(&mut session);
    let master = part(MASTER);
    assert_eq!(name.as_str(), "/ppt/slideLayouts/slideLayout2.xml");
    assert_eq!(session.target_of(&master, &id).unwrap(), Some(name));
    assert_eq!(session.target_of(&master, "absent").unwrap(), None);
    assert_eq!(
        session
            .related_from(&master, &RelationshipType::THEME)
            .unwrap(),
        Some(part(THEME))
    );
    assert_eq!(
        session
            .related_from(&master, &RelationshipType::COMMENTS)
            .unwrap(),
        None
    );
    let absent = part("/ppt/slides/slide9.xml");
    let error = session.target_of(&absent, &id).unwrap_err();
    assert!(matches!(error, EditError::Part(source) if source == absent));
}

#[test]
fn a_removed_part_takes_the_parts_only_it_related() {
    let mut session = presentation().begin().unwrap();
    session.remove_part(&part(MASTER)).unwrap();
    let package = session.file().file_package();
    assert!(!package.contains(&part(MASTER)));
    assert!(!package.contains(&part(LAYOUT)));
    assert!(package.contains(&part(THEME)));
    assert_eq!(
        session.related(&RelationshipType::SLIDE_MASTER).unwrap(),
        None
    );
    let again = session.remove_part(&part(MASTER)).unwrap_err();
    assert!(matches!(again, EditError::Part(name) if name == part(MASTER)));
}

#[test]
fn a_part_changed_and_then_removed_is_not_among_the_changed() {
    let mut gate = presentation();
    let mut session = gate.begin().unwrap();
    let (name, _) = add_layout(&mut session);
    let target = address(&format!("{name} /p:sldLayout[1]/p:cSld[1]"));
    let json = json_at(&mut session, &target);
    operation(&json!({"op": "replace", "target": target.to_string(), "json": json}))
        .apply(&mut session)
        .unwrap();
    smaller_size().apply(&mut session).unwrap();
    session.remove_part(&name).unwrap();
    let applied = gate.finish(session, false).unwrap();
    assert_eq!(applied.changed, [address(SIZE)]);
    assert!(!gate.file.package().contains(&name));
}

#[test]
fn a_part_with_a_target_that_is_no_part_name_is_removed() {
    let mut source = presentation().begin().unwrap();
    let (name, _) = add_layout(&mut source);
    let file = source.into_file().unwrap();
    let package = file.package();
    let mut relationships = package.relationship_sets();
    let mut bad = relationships[0].1[0].clone();
    "rId1".clone_into(&mut bad.id);
    "../media/bad.".clone_into(&mut bad.target);
    relationships.push((Some(name.clone()), vec![bad]));
    let parts = package
        .part_names()
        .unwrap()
        .into_iter()
        .map(|held| {
            let bytes = package.part_bytes(&held).unwrap();
            (held, bytes)
        })
        .collect();
    let broken =
        Package::from_parts(package.content_types().clone(), relationships, parts).unwrap();
    broken.related(Some(&name)).unwrap_err();
    let mut session = Session::new(Pptx::from_package(broken, file.options()).unwrap());
    session.remove_part(&name).unwrap();
    assert!(!session.file().package().contains(&name));
    assert!(session.file().package().contains(&part(LAYOUT)));
}

#[test]
fn a_guid_is_new_to_the_batch_and_to_the_file() {
    let now = MemorySystem::new().with_now(UNIX_EPOCH).unwrap().now();
    let purpose = "comment Data!A1 officekit First thread";
    let first = "{8E7D22C7-6299-5286-B249-6E222418E541}";
    let second = "{E8788E86-7006-50FF-97B1-C5A881F051B8}";
    let mut session = presentation().begin().unwrap();
    assert_eq!(session.new_guid(now, purpose).unwrap(), first);
    assert_eq!(session.new_guid(now, purpose).unwrap(), second);

    let mut holder = presentation().begin().unwrap();
    let main = part(PRESENTATION);
    let bytes = xml(holder.file(), PRESENTATION).replace(
        "</p:presentation>",
        &format!("<!--{first}--></p:presentation>"),
    );
    let content_type = holder
        .file()
        .package()
        .content_type(&main)
        .unwrap()
        .to_owned();
    holder
        .file_mut()
        .package_mut()
        .set_part_bytes(&main, &content_type, bytes.as_bytes())
        .unwrap();
    let mut later = Session::new(holder.into_file().unwrap());
    assert_eq!(later.new_guid(now, purpose).unwrap(), second);
}

/// A presentation with `p:photoAlbum` after `p:kinsoku`, which comes later in the schema, and
/// `last` at the end.
fn broken_presentation(last: &str) -> Gate<Pptx> {
    let mut file = Pptx::new(PresentationKind::Presentation).unwrap();
    let main = part(PRESENTATION);
    let written = xml(&file, PRESENTATION);
    let notes = written.find("<p:notesSz").unwrap();
    let place = notes + written[notes..].find("/>").unwrap() + 2;
    let edited = format!(
        r#"{}<p:kinsoku invalStChars="a" invalEndChars="b"/><p:photoAlbum/>{}"#,
        &written[..place],
        &written[place..]
    )
    .replace("</p:presentation>", &format!("{last}</p:presentation>"));
    let content_type = file.package().content_type(&main).unwrap().to_owned();
    file.package_mut()
        .set_part_bytes(&main, &content_type, edited.as_bytes())
        .unwrap();
    gate(file)
}

fn lines(findings: &[ValidationError]) -> Vec<String> {
    findings.iter().map(ValidationError::line).collect()
}

fn is_broken_list(findings: &[ValidationError]) -> bool {
    matches!(lines(findings).as_slice(), [line] if line.starts_with(BROKEN_LIST))
}

/// The address of the relationship `id` in the relationship part `name` of `source`.
fn relationship(gate: &Gate<Pptx>, name: &str, source: Option<&PartName>, id: &str) -> Address {
    let related = gate.file.package().related(source).unwrap();
    let index = related.iter().position(|found| found.id == id).unwrap() + 1;
    address(&format!("{name} /Relationships[1]/Relationship[{index}]"))
}

#[test]
fn a_file_that_does_not_validate_opens_and_keeps_its_finding_through_an_unrelated_edit() {
    let mut gate = broken_presentation("");
    assert!(is_broken_list(&gate.findings));
    let mut session = gate.begin().unwrap();
    smaller_size().apply(&mut session).unwrap();
    let applied = gate.finish(session, false).unwrap();
    assert_eq!(applied.changed, [address(SIZE)]);
    assert!(is_broken_list(&gate.findings));
}

#[test]
fn only_the_added_findings_refuse_a_batch_and_the_file_stays_as_it_was() {
    let mut gate = broken_presentation("");
    let held = gate.findings.clone();
    let before = xml(&gate.file, PRESENTATION);
    let master = relationship(&gate, RELATIONSHIPS, Some(&part(PRESENTATION)), "rId1");
    for dry_run in [true, false] {
        let mut session = gate.begin().unwrap();
        smaller_size().apply(&mut session).unwrap();
        remove(&mut session, &master).unwrap();
        let refused = gate.finish(session, dry_run).unwrap_err();
        let codes: Vec<ErrorCode> = refused.findings.iter().map(|found| found.code).collect();
        assert_eq!(
            codes,
            [
                ErrorCode::MissingRequiredPart,
                ErrorCode::RelationshipNotFound
            ]
        );
        assert!(refused.findings[0].message.contains("SlideMasterPart"));
        assert!(refused.findings[1].message.contains("rId1"));
        assert_eq!(gate.findings, held);
        assert_eq!(xml(&gate.file, PRESENTATION), before);
    }
}

#[test]
fn a_second_defect_in_a_broken_list_is_refused() {
    let mut gate = broken_presentation("");
    let mut session = gate.begin().unwrap();
    let notes = address("/ppt/presentation.xml /p:presentation[1]/p:notesSz[1]");
    remove(&mut session, &notes).unwrap();
    let refused = gate.finish(session, false).unwrap_err();
    assert_eq!(refused.findings.len(), 1);
    assert_eq!(refused.findings[0].code, ErrorCode::UnexpectedChild);
}

#[test]
fn a_repaired_list_is_kept_and_breaking_it_again_is_refused() {
    let mut gate = broken_presentation("");
    let mut repair = gate.begin().unwrap();
    operation(&json!({"op": "move", "target": PHOTO_ALBUM, "before": KINSOKU}))
        .apply(&mut repair)
        .unwrap();
    gate.finish(repair, false).unwrap();
    assert_eq!(gate.findings, []);
    let mut again = gate.begin().unwrap();
    operation(&json!({"op": "move", "target": KINSOKU, "before": PHOTO_ALBUM}))
        .apply(&mut again)
        .unwrap();
    let refused = gate.finish(again, false).unwrap_err();
    assert!(is_broken_list(&refused.findings));
    assert_eq!(gate.findings, []);
}

#[test]
fn repairing_one_of_two_problems_of_a_list_is_refused() {
    let mut gate = broken_presentation("<p:bogus/>");
    assert_eq!(gate.findings.len(), 1);
    let mut session = gate.begin().unwrap();
    operation(&json!({"op": "move", "target": PHOTO_ALBUM, "before": KINSOKU}))
        .apply(&mut session)
        .unwrap();
    let refused = gate.finish(session, false).unwrap_err();
    assert_eq!(refused.findings.len(), 1);
    assert!(refused.findings[0].code.is_on_children());
    assert!(refused.findings[0].message.contains("p:bogus"));
}

#[test]
fn a_batch_that_leaves_no_main_part_is_refused_with_the_error() {
    let mut gate = presentation();
    let before = xml(&gate.file, "/_rels/.rels");
    let main = gate
        .file
        .package()
        .related(None)
        .unwrap()
        .into_iter()
        .find(|found| RelationshipType::OFFICE_DOCUMENT.matches(&found.type_uri))
        .unwrap();
    let target = relationship(&gate, "/_rels/.rels", None, &main.id);
    let mut session = gate.begin().unwrap();
    remove(&mut session, &target).unwrap();
    let refused = gate.finish(session, false).unwrap_err();
    assert!(matches!(refused.error, Some(EditError::Package(_))));
    assert_eq!(refused.findings, []);
    assert_eq!(xml(&gate.file, "/_rels/.rels"), before);
}

#[test]
fn an_operation_on_a_relationship_part_changes_what_the_package_relates() {
    let gate = presentation();
    let main = part(PRESENTATION);
    let master = relationship(&gate, RELATIONSHIPS, Some(&main), "rId1");
    let mut session = gate.begin().unwrap();
    operation(&json!({
        "op": "insert_after",
        "target": master.to_string(),
        "json": {
            "name": "Relationship",
            "namespaces": {"": "http://schemas.openxmlformats.org/package/2006/relationships"},
            "attributes": {"Id": "rId70", "Type": RelationshipType::THEME.transitional, "Target": "theme/theme1.xml"},
        },
    }))
    .apply(&mut session)
    .unwrap();
    assert_eq!(
        session.target_of(&main, "rId70").unwrap(),
        Some(part(THEME))
    );
    let next = session
        .file_mut()
        .package_mut()
        .relate(Some(&main), &part(LAYOUT), "urn:example")
        .unwrap();
    assert_eq!(next, "rId71");
    let file = session.into_file().unwrap();
    let ids: Vec<String> = file
        .package()
        .related(Some(&main))
        .unwrap()
        .into_iter()
        .map(|found| found.id)
        .collect();
    assert!(ids.contains(&"rId70".to_owned()));
    assert!(ids.contains(&next));
}

#[test]
fn a_relationship_part_the_package_deleted_is_not_among_the_changed() {
    let mut session = presentation().begin().unwrap();
    let layout = part(LAYOUT);
    let target =
        address("/ppt/slideLayouts/_rels/slideLayout1.xml.rels /Relationships[1]/Relationship[1]");
    let json = json_at(&mut session, &target);
    operation(&json!({"op": "replace", "target": target.to_string(), "json": json}))
        .apply(&mut session)
        .unwrap();
    let ids: Vec<String> = session
        .file()
        .package()
        .related(Some(&layout))
        .unwrap()
        .into_iter()
        .map(|found| found.id)
        .collect();
    for id in ids {
        session
            .file_mut()
            .package_mut()
            .remove_relationship(Some(&layout), &id)
            .unwrap();
    }
    assert!(!session.file().package().contains(&target.part));
    assert_eq!(session.changed_addresses().unwrap(), []);
}

/// A document whose body holds `body`, and whose header, when given, holds `header_body`.
fn document(body: &str, header_body: Option<&str>) -> Gate<Docx> {
    let mut file = Docx::new(WordprocessingKind::Document).unwrap();
    let main = file.main_document_part().clone();
    let content_type = file.package().content_type(&main).unwrap().to_owned();
    let package = file.package_mut();
    let written =
        format!(r#"<w:document xmlns:w="{WORD}"><w:body>{body}<w:sectPr/></w:body></w:document>"#);
    package
        .set_part_bytes(&main, &content_type, written.as_bytes())
        .unwrap();
    if let Some(inner) = header_body {
        let head = part(HEADER);
        let xml = format!(r#"<w:hdr xmlns:w="{WORD}">{inner}</w:hdr>"#);
        package
            .set_part_bytes(&head, header::CONTENT_TYPE, xml.as_bytes())
            .unwrap();
        package
            .relate(Some(&main), &head, RelationshipType::HEADER.transitional)
            .unwrap();
    }
    gate(file)
}

/// The findings of `after` that `before` does not account for, and the parts read for each.
fn compare(
    before: &Gate<Docx>,
    after: &Gate<Docx>,
    changed: &[Address],
) -> (Vec<ValidationError>, Vec<String>, Vec<String>) {
    let mut held = Vec::new();
    let mut result = Vec::new();
    let left = unaccounted(
        (
            |name: &PartName| {
                held.push(name.to_string());
                before.file.package().tree_at(name).ok()
            },
            &before.findings,
        ),
        (
            |name: &PartName| {
                result.push(name.to_string());
                after.file.package().tree_at(name).ok()
            },
            &after.findings,
        ),
        changed,
        false,
    );
    (left, held, result)
}

#[test]
fn a_part_with_many_broken_lists_is_read_once_for_each_file() {
    let gate = document(&BROKEN_PARAGRAPH.repeat(3), None);
    assert_eq!(gate.findings.len(), 3);
    let (left, held, result) = compare(&gate, &gate, &[]);
    assert_eq!(left, []);
    assert_eq!(held, [MAIN]);
    assert_eq!(result, [MAIN]);
}

#[test]
fn two_parts_with_broken_lists_are_each_read_once() {
    let broken = BROKEN_PARAGRAPH.repeat(2);
    let gate = document(&broken, Some(&broken));
    assert_eq!(gate.findings.len(), 4);
    let (left, mut held, mut result) = compare(&gate, &gate, &[]);
    held.sort();
    result.sort();
    assert_eq!(left, []);
    assert_eq!(held, [MAIN, HEADER]);
    assert_eq!(result, [MAIN, HEADER]);
}

#[test]
fn only_the_broken_list_the_batch_adds_is_left() {
    let before = document(&BROKEN_PARAGRAPH.repeat(3), None);
    let after = document(&BROKEN_PARAGRAPH.repeat(4), None);
    let (last, _, _) = compare(&before, &after, &[]);
    assert_eq!(last, after.findings[3..]);
    let second = address(&format!("{MAIN} /w:document[1]/w:body[1]/w:p[2]"));
    let (named, _, _) = compare(&before, &after, &[second]);
    assert_eq!(named, after.findings[1..2]);
}

#[test]
fn a_broken_list_the_batch_changes_is_left() {
    let before = document(&BROKEN_PARAGRAPH.repeat(3), None);
    let after = document(
        &format!("{BROKEN_PARAGRAPH}<w:p><w:bogus/><w:r/></w:p>{BROKEN_PARAGRAPH}"),
        None,
    );
    let (left, _, _) = compare(&before, &after, &[]);
    assert_eq!(left, after.findings[1..2]);
}

#[test]
fn a_finding_whose_element_cannot_be_read_is_left() {
    let mut gate = document(&BROKEN_PARAGRAPH.repeat(3), None);
    gate.findings[0].part = None;
    gate.findings[1].path = None;
    let (left, _, _) = compare(&gate, &gate, &[]);
    assert_eq!(left, gate.findings[..2]);
}

/// How many elements `trees` looked through the children of.
fn indexed<R>(trees: &Trees<R>) -> usize {
    trees
        .seen
        .values()
        .flatten()
        .map(|tree| tree.children.len())
        .sum()
}

/// The child names of the element `finding` is on, by a scan from the root of its part.
fn scanned(gate: &Gate<Docx>, finding: &ValidationError) -> Option<ChildNames> {
    let document = gate.file.package().tree_at(finding.part.as_ref()?).unwrap();
    let loc = find(&document.root, finding.path.as_ref()?)?;
    let mut names = ChildNames::new();
    child_names(at(&document.root, &loc)?, &mut names);
    Some(names)
}

#[test]
fn many_broken_lists_under_one_element_look_through_its_children_once() {
    let paragraphs: Vec<String> = (1..=50)
        .map(|runs| format!("<w:p><w:bogus/>{}</w:p>", "<w:r/>".repeat(runs)))
        .collect();
    let gate = document(&paragraphs.concat(), None);
    assert_eq!(gate.findings.len(), 50);
    let mut trees = Trees::new(|name: &PartName| gate.file.package().tree_at(name).ok());
    for (finding, runs) in gate.findings.iter().zip(1..) {
        let names = trees.children_of(finding);
        assert_eq!(names.as_ref().map(Vec::len), Some(runs + 1));
        assert_eq!(names, scanned(&gate, finding));
    }
    assert_eq!(indexed(&trees), 2);
}

#[test]
fn broken_lists_at_several_depths_have_the_child_names_a_scan_gives() {
    let cell = format!("<w:tc>{BROKEN_PARAGRAPH}<w:p><w:r/><w:bogus/></w:p></w:tc>");
    let table = format!("<w:tbl><w:tblPr/><w:tblGrid/><w:tr>{cell}{cell}</w:tr></w:tbl>");
    let body = format!("<w:p/>{table}<w:p><w:r><w:bogus/></w:r></w:p>{BROKEN_PARAGRAPH}<w:bogus/>");
    let gate = document(&body, Some(&format!("<w:p/>{BROKEN_PARAGRAPH}")));
    let depths: Vec<usize> = gate
        .findings
        .iter()
        .filter(|finding| finding.code.is_on_children())
        .filter_map(|finding| Some(finding.path.as_ref()?.len()))
        .collect();
    for depth in [2, 3, 4, 6] {
        assert!(depths.contains(&depth), "{depth} is not in {depths:?}");
    }
    let mut trees = Trees::new(|name: &PartName| gate.file.package().tree_at(name).ok());
    for finding in &gate.findings {
        let names = trees.children_of(finding);
        assert!(names.is_some());
        assert_eq!(names, scanned(&gate, finding));
    }
}

#[test]
fn a_finding_on_a_place_the_tree_has_not_has_no_child_names() {
    let gate = document(&BROKEN_PARAGRAPH.repeat(3), None);
    let mut trees = Trees::new(|name: &PartName| gate.file.package().tree_at(name).ok());
    for index in [0, 4, 99] {
        let mut finding = gate.findings[0].clone();
        finding.path.as_mut().unwrap()[2].index = index;
        assert_eq!(trees.children_of(&finding), None);
    }
}

#[test]
fn a_step_with_no_namespace_is_found_by_its_prefix() {
    let gate = document(
        "<w:p/><w:p><w:r/><w:bogus/></w:p><w:p><w:bogus/></w:p>",
        None,
    );
    assert_eq!(gate.findings.len(), 2);
    let mut trees = Trees::new(|name: &PartName| gate.file.package().tree_at(name).ok());
    for held in &gate.findings {
        let wanted = trees.children_of(held);
        assert!(wanted.is_some());
        for step in 0..3 {
            let mut finding = held.clone();
            finding.path.as_mut().unwrap()[step].namespace.clear();
            assert_eq!(trees.children_of(&finding), wanted);
            assert_eq!(scanned(&gate, &finding), wanted);
            "other".clone_into(&mut finding.path.as_mut().unwrap()[step].prefix);
            assert_eq!(trees.children_of(&finding), None);
            assert_eq!(scanned(&gate, &finding), None);
        }
    }
}
