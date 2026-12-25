#![cfg(feature = "transitional")]

use std::time::UNIX_EPOCH;

use officekit_xml::name::OfficeVersion;
use officekit_xml::packaging::package::Package;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::RelationshipType;
use os_shim::System as _;
use os_shim::mock::MemorySystem;
use serde_json::{Value, json};

use super::Gate;
use crate::edit::file::EditedFile;
use crate::edit::json::element_to_json;
use crate::edit::operation::{ElementOperation, remove};
use crate::edit::session::{Session, resolve};
use crate::edit::tree::at;
use crate::edit::{Address, EditError, scope_at};
use crate::parts::kinds::{PresentationKind, SpreadsheetKind};
use crate::parts::slide_layout;
use crate::pptx::Pptx;
use crate::validation::error::ErrorCode;
use crate::validation::validator::Validator;
use crate::xlsx::Xlsx;

const LAYOUT: &str = "/ppt/slideLayouts/slideLayout1.xml";
const LAYOUTS: &str = "/ppt/slideLayouts/slideLayout{}.xml";
const MASTER: &str = "/ppt/slideMasters/slideMaster1.xml";
const PRESENTATION: &str = "/ppt/presentation.xml";
const SIZE: &str = "/ppt/presentation.xml /p:presentation[1]/p:sldSz[1]";
const THEME: &str = "/ppt/theme/theme1.xml";

fn gate<F>(file: F) -> Gate<F>
where
    F: EditedFile,
{
    Gate {
        fail_on_warnings: false,
        file,
        given: F::Given::default(),
        validator: Validator::new(OfficeVersion::Microsoft365),
    }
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
