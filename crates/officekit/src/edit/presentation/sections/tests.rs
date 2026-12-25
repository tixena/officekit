#![cfg(feature = "transitional")]

use officekit_xml::conformance::ConformanceClass;
use officekit_xml::element::Element;
use officekit_xml::name::Namespace;
use officekit_xml::parse::parse;
use officekit_xml::ready::ready_now;
use os_shim::mock::MemorySystem;
use serde_json::{Value, json};

use super::{P14, Section, SectionEntry, plain, qname, read, settle, write};
use crate::edit::presentation::tests::{PRESENTATION, deck, open, rewrite, slide_of, valid, xml};
use crate::edit::{Applied, EditError, PresentationEditor, PresentationOperation, Refused};
use crate::pptx::Pptx;

const LIST: &str = "/p:presentation[1]/p:extLst[1]/p:ext[1]/p14:sectionLst[1]";
const OTHER: &str = r#"<p:ext uri="{EFAFB233-063F-42B5-8137-9DF3F51BA10A}"><p15:sldGuideLst xmlns:p15="http://schemas.microsoft.com/office/powerpoint/2012/main"/></p:ext>"#;

/// Each section's name with its slides' ids.
type Named<'name> = [(&'name str, &'name [u32])];

/// A presentation of `count` slides, their ids from 256 up.
fn slides(count: usize) -> Pptx {
    deck(&vec![slide_of(""); count])
}

/// The id of the section numbered `number` in the files the tests write.
fn guid(number: usize) -> String {
    format!("{{00000000-0000-4000-8000-{number:012}}}")
}

/// The `p:ext` that holds the list of `sections`, each with the id its place gives in `ids`.
fn extension(sections: &Named<'_>, ids: &[String]) -> String {
    let written: Vec<String> = sections
        .iter()
        .zip(ids)
        .map(|((name, held), id)| {
            let entries: Vec<String> = held
                .iter()
                .map(|slide| format!(r#"<p14:sldId id="{slide}"/>"#))
                .collect();
            let list = if entries.is_empty() {
                "<p14:sldIdLst/>".to_owned()
            } else {
                format!("<p14:sldIdLst>{}</p14:sldIdLst>", entries.concat())
            };
            format!(r#"<p14:section name="{name}" id="{id}">{list}</p14:section>"#)
        })
        .collect();
    format!(
        r#"<p:ext uri="{{521415D9-36F7-43E2-AB2F-B90AF26B5E84}}"><p14:sectionLst xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main">{}</p14:sectionLst></p:ext>"#,
        written.concat()
    )
}

/// The [`extension`] of `sections` with the ids [`guid`] gives.
fn numbered(sections: &Named<'_>) -> String {
    let ids: Vec<String> = (1..=sections.len()).map(guid).collect();
    extension(sections, &ids)
}

/// End `pptx` with a `p:extLst` of `extensions`.
fn extend(pptx: &mut Pptx, extensions: &str) {
    rewrite(pptx, PRESENTATION, |text| {
        text.replace(
            "</p:presentation>",
            &format!("<p:extLst>{extensions}</p:extLst></p:presentation>"),
        )
    });
}

/// The editor over a valid presentation of `count` slides in `sections`.
fn sectioned(count: usize, sections: &Named<'_>) -> PresentationEditor {
    let mut pptx = slides(count);
    extend(&mut pptx, &numbered(sections));
    valid(pptx)
}

/// The editor over four slides, 256 and 257 in `Default Section`, 258 and 259 in `Second`.
fn halves() -> PresentationEditor {
    sectioned(
        4,
        &[("Default Section", &[256, 257]), ("Second", &[258, 259])],
    )
}

fn operations(batch: &Value) -> Vec<PresentationOperation> {
    PresentationOperation::batch_from_json(batch).unwrap()
}

fn apply(editor: &mut PresentationEditor, batch: &Value) -> Result<Applied, Box<Refused>> {
    ready_now(editor.apply(&MemorySystem::new(), &operations(batch), false))
}

/// Apply `batch`, which leaves a presentation with no finding; the addresses it changed.
fn commit(editor: &mut PresentationEditor, batch: &Value) -> Vec<String> {
    let applied = apply(editor, batch).unwrap();
    assert_eq!(editor.findings(), []);
    assert!(!presentation(editor).contains("okmark"));
    applied.changed.iter().map(ToString::to_string).collect()
}

/// The reason the one operation `operation` is refused, no part changed.
fn refusal(editor: &mut PresentationEditor, operation: Value) -> EditError {
    let before = editor.pptx().package().to_bytes().unwrap();
    let refused = apply(editor, &Value::Array(vec![operation])).unwrap_err();
    assert_eq!(editor.pptx().package().to_bytes().unwrap(), before);
    refused.operation.unwrap().1
}

fn presentation(editor: &PresentationEditor) -> String {
    xml(editor.pptx(), PRESENTATION)
}

fn held(editor: &PresentationEditor) -> Vec<Section> {
    let root = parse(presentation(editor).as_bytes()).unwrap().root;
    read(&root).unwrap_or_default()
}

/// The ids of the sections, in order.
fn section_ids(editor: &PresentationEditor) -> Vec<String> {
    held(editor)
        .iter()
        .map(|section| {
            let id = section.element.attribute(&Namespace::None, "id");
            id.unwrap().to_owned()
        })
        .collect()
}

/// Check the name and the slides' ids of every section.
fn assert_sections(editor: &PresentationEditor, expected: &Named<'_>) {
    let sections = held(editor);
    let found: Vec<(&str, &[u32])> = sections
        .iter()
        .map(|section| (section.name.as_str(), section.slides.as_slice()))
        .collect();
    assert_eq!(found, expected);
}

/// The ids of `p:sldIdLst`, in order.
fn order(editor: &PresentationEditor) -> Vec<u32> {
    let root = parse(presentation(editor).as_bytes()).unwrap().root;
    super::order_of(&root)
}

/// The slides of each section once [`settle`] ran on sections of the slides `sections`.
fn settled(sections: &[&[u32]], order: &[u32], moved: &[u32]) -> Vec<Vec<u32>> {
    let made = sections
        .iter()
        .map(|ids| Section {
            element: Element::new(qname("p14", "section", P14)),
            name: String::new(),
            slides: ids.to_vec(),
        })
        .collect();
    settle(made, order, moved)
        .into_iter()
        .map(|section| section.slides)
        .collect()
}

#[test]
fn settling_gives_every_slide_one_section() {
    let two: [&[u32]; 2] = [&[1, 2], &[3, 4]];
    assert_eq!(settled(&two, &[1, 2, 3, 4], &[]), [[1, 2], [3, 4]]);
    assert_eq!(
        settled(&two, &[1, 2, 5, 3, 4], &[5]),
        [vec![1, 2, 5], vec![3, 4]]
    );
    assert_eq!(settled(&two, &[4, 1, 2, 3], &[4]), [vec![4, 1, 2], vec![3]]);
    assert_eq!(settled(&two, &[1, 2, 4], &[]), [vec![1, 2], vec![4]]);
    assert_eq!(settled(&two, &[3, 4], &[]), [[3, 4]]);
    assert_eq!(settled(&[&[1, 2], &[2]], &[1, 2], &[]), [[1, 2]]);
    assert_eq!(settled(&[&[], &[1]], &[1], &[]), [vec![], vec![1]]);
    assert_eq!(
        settled(&[&[1], &[]], &[], &[]),
        [Vec::<u32>::new()],
        "only the section that had a slide goes"
    );
}

#[test]
fn a_list_read_and_written_is_the_same() {
    let inner = r#"<p14:extLst><p:ext uri="{00000000-0000-4000-8000-0000000000AA}"/></p14:extLst>"#;
    let list = numbered(&[("One", &[256]), ("Two", &[257])]).replacen(
        "</p14:section>",
        &format!("{inner}</p14:section>"),
        1,
    );
    let mut pptx = slides(2);
    extend(&mut pptx, &[OTHER, &list].concat());
    let mut root = parse(xml(&pptx, PRESENTATION).as_bytes()).unwrap().root;
    let before = root.clone();
    let sections = read(&root).unwrap();
    write(&mut root, &sections, ConformanceClass::Transitional);
    assert_eq!(root, before);
    write(&mut root, &[], ConformanceClass::Transitional);
    assert_eq!(read(&root).map(|found| found.len()), None);
}

#[test]
fn a_section_with_no_slide_list_gets_one() {
    let mut element = Element::new(qname("p14", "section", P14));
    element.attributes = vec![plain("name", "One".to_owned())];
    let mut section = Section::from_element(&element);
    assert_eq!(section.slides, [] as [u32; 0]);
    section.slides = vec![256];
    assert_eq!(Section::from_element(&section.to_element()).slides, [256]);
}

#[test]
fn the_first_section_leaves_the_slides_before_it_to_a_default_one() {
    let mut editor = valid(slides(4));
    let batch = json!([{"op": "add_section", "name": "Second", "before": 3_u32}]);
    let changed = commit(&mut editor, &batch);
    assert_eq!(
        changed,
        [1_usize, 2].map(|number| format!("{PRESENTATION} {LIST}/p14:section[{number}]"))
    );
    let ids = section_ids(&editor);
    assert_ne!(ids[0], ids[1]);
    let expected = extension(
        &[("Default Section", &[256, 257]), ("Second", &[258, 259])],
        &ids,
    );
    assert!(
        presentation(&editor)
            .ends_with(&format!("<p:extLst>{expected}</p:extLst></p:presentation>"))
    );
}

#[test]
fn a_first_section_at_the_first_slide_holds_every_slide() {
    let mut editor = valid(slides(3));
    let batch = json!([{"op": "add_section", "name": "Intro", "before": 1_u32}]);
    commit(&mut editor, &batch);
    assert_sections(&editor, &[("Intro", &[256, 257, 258])]);
}

#[test]
fn a_section_goes_with_its_last_slide() {
    let mut editor = valid(slides(4));
    let batch = json!([
        {"op": "add_section", "name": "Second", "before": 3_u32},
        {"op": "add_section", "name": "Third", "before": 4_u32},
    ]);
    commit(&mut editor, &batch);
    assert_sections(
        &editor,
        &[
            ("Default Section", &[256, 257]),
            ("Second", &[258]),
            ("Third", &[259]),
        ],
    );
    commit(
        &mut editor,
        &json!([{"op": "delete_slide", "slide": 4_u32}]),
    );
    let expected = extension(
        &[("Default Section", &[256, 257]), ("Second", &[258])],
        &section_ids(&editor),
    );
    assert!(presentation(&editor).contains(&expected));
}

#[test]
fn deleting_every_slide_deletes_the_section_list() {
    let mut editor = sectioned(1, &[("Only", &[256])]);
    commit(
        &mut editor,
        &json!([{"op": "delete_slide", "slide": 1_u32}]),
    );
    assert_eq!(editor.sections().unwrap(), []);
    assert!(!presentation(&editor).contains("extLst"));
}

#[test]
fn a_section_as_json_has_its_number_its_name_and_its_slides() {
    let sections = halves().sections().unwrap();
    assert_eq!(
        sections[1].to_json(),
        json!({"number": 2_u32, "name": "Second", "slides": sections[1].slides})
    );
}

#[test]
fn a_renamed_section_keeps_its_id_and_its_slides() {
    let mut editor = halves();
    let before = presentation(&editor);
    let batch = json!([{"op": "rename_section", "section": 2_u32, "name": "A & B"}]);
    let changed = commit(&mut editor, &batch);
    assert_eq!(changed, [format!("{PRESENTATION} {LIST}/p14:section[2]")]);
    assert_eq!(
        presentation(&editor),
        before.replace(r#"name="Second""#, r#"name="A &amp; B""#)
    );
}

#[test]
fn a_moved_section_takes_its_slides() {
    let mut editor = halves();
    let batch = json!([{"op": "move_section", "section": 2_u32, "after": 0_u32}]);
    let changed = commit(&mut editor, &batch);
    assert_eq!(
        changed,
        [
            "/p:presentation[1]/p:sldIdLst[1]/p:sldId[1]".to_owned(),
            "/p:presentation[1]/p:sldIdLst[1]/p:sldId[2]".to_owned(),
            format!("{LIST}/p14:section[1]"),
        ]
        .map(|path| format!("{PRESENTATION} {path}"))
    );
    assert_sections(
        &editor,
        &[("Second", &[258, 259]), ("Default Section", &[256, 257])],
    );
    assert_eq!(order(&editor), [258, 259, 256, 257]);
}

#[test]
fn a_section_moves_after_the_one_named_as_they_were_before() {
    let moved = |section: u32, after: u32| {
        let mut editor = sectioned(3, &[("A", &[256]), ("B", &[257]), ("C", &[258])]);
        let batch = json!([{"op": "move_section", "section": section, "after": after}]);
        let changed = commit(&mut editor, &batch);
        (order(&editor), changed.len())
    };
    assert_eq!(moved(1, 2), (vec![257, 256, 258], 2));
    assert_eq!(moved(1, 3), (vec![257, 258, 256], 2));
    assert_eq!(moved(3, 1), (vec![256, 258, 257], 2));
    assert_eq!(moved(2, 1), (vec![256, 257, 258], 0));
    assert_eq!(moved(2, 2), (vec![256, 257, 258], 0));
    assert_eq!(moved(1, 0), (vec![256, 257, 258], 0));
}

#[test]
fn the_slides_of_a_deleted_section_join_a_neighbour() {
    let delete = |section: u32| json!([{"op": "delete_section", "section": section}]);
    let mut second = halves();
    commit(&mut second, &delete(2));
    assert_sections(&second, &[("Default Section", &[256, 257, 258, 259])]);
    let mut first = halves();
    commit(&mut first, &delete(1));
    assert_sections(&first, &[("Second", &[256, 257, 258, 259])]);
    assert_eq!(order(&first), [256, 257, 258, 259]);
    commit(&mut first, &delete(1));
    assert_eq!(presentation(&first), xml(&slides(4), PRESENTATION));
}

#[test]
fn a_new_slide_joins_the_section_of_the_slide_before_it() {
    let after = |operation: Value| {
        let mut editor = halves();
        commit(&mut editor, &Value::Array(vec![operation]));
        held(&editor)
            .into_iter()
            .map(|section| section.slides)
            .collect::<Vec<_>>()
    };
    let add = |place: u32| after(json!({"op": "add_slide", "layout": "blank", "after": place}));
    assert_eq!(add(2), [vec![256, 257, 260], vec![258, 259]]);
    assert_eq!(add(0), [vec![260, 256, 257], vec![258, 259]]);
    assert_eq!(add(4), [vec![256, 257], vec![258, 259, 260]]);
    let copy = json!({"op": "duplicate_slide", "slide": 1_u32, "after": 3_u32});
    assert_eq!(after(copy), [vec![256, 257], vec![258, 260, 259]]);
}

#[test]
fn a_moved_slide_joins_the_section_of_the_slide_before_its_new_place() {
    let moved = |slide: u32, to: u32| {
        let mut editor = halves();
        let batch = json!([{"op": "move_slide", "slide": slide, "to": to}]);
        commit(&mut editor, &batch);
        held(&editor)
            .into_iter()
            .map(|section| section.slides)
            .collect::<Vec<_>>()
    };
    assert_eq!(moved(4, 1), [vec![259, 256, 257], vec![258]]);
    assert_eq!(moved(1, 4), [vec![257], vec![258, 259, 256]]);
    assert_eq!(moved(3, 3), [[256, 257], [258, 259]]);
}

#[test]
fn a_section_that_had_no_slide_stays() {
    let mut editor = sectioned(2, &[("One", &[256]), ("Empty", &[]), ("Two", &[257])]);
    let batch = json!([
        {"op": "add_slide", "layout": "blank", "after": 1_u32},
        {"op": "delete_slide", "slide": 3_u32},
    ]);
    commit(&mut editor, &batch);
    assert_sections(&editor, &[("One", &[256, 258]), ("Empty", &[])]);
}

#[test]
fn a_slide_in_no_section_joins_the_one_of_the_slide_before_it() {
    let mut editor = sectioned(4, &[("One", &[256, 257]), ("Two", &[259])]);
    let batch = json!([{"op": "move_slide", "slide": 1_u32, "to": 2_u32}]);
    commit(&mut editor, &batch);
    assert_sections(&editor, &[("One", &[257, 256, 258]), ("Two", &[259])]);
}

#[test]
fn a_slide_operation_writes_no_section_list() {
    let mut editor = valid(slides(2));
    let batch = json!([
        {"op": "add_slide", "layout": "blank", "after": 1_u32},
        {"op": "duplicate_slide", "slide": 1_u32, "after": 0_u32},
        {"op": "move_slide", "slide": 1_u32, "to": 3_u32},
        {"op": "delete_slide", "slide": 2_u32},
    ]);
    commit(&mut editor, &batch);
    assert!(!presentation(&editor).contains("extLst"));
    assert_eq!(editor.sections().unwrap(), []);
}

#[test]
fn another_extension_stays_as_it_is() {
    let mut pptx = slides(2);
    extend(&mut pptx, OTHER);
    let before = xml(&pptx, PRESENTATION);
    let mut editor = valid(pptx);
    let add = json!([{"op": "add_section", "name": "All", "before": 1_u32}]);
    commit(&mut editor, &add);
    let list = extension(&[("All", &[256, 257])], &section_ids(&editor));
    assert!(presentation(&editor).contains(&format!("<p:extLst>{OTHER}{list}</p:extLst>")));
    let delete = json!([{"op": "delete_section", "section": 1_u32}]);
    commit(&mut editor, &delete);
    assert_eq!(presentation(&editor), before);
}

#[test]
fn a_number_out_of_range_is_refused_with_the_count() {
    let mut editor = halves();
    for (operation, asked) in [
        (
            json!({"op": "rename_section", "section": 3_u32, "name": "New"}),
            3,
        ),
        (json!({"op": "delete_section", "section": 0_u32}), 0),
        (
            json!({"op": "move_section", "section": 3_u32, "after": 0_u32}),
            3,
        ),
        (
            json!({"op": "move_section", "section": 1_u32, "after": 5_u32}),
            5,
        ),
    ] {
        let error = refusal(&mut editor, operation);
        assert_eq!(
            error.to_string(),
            format!("the presentation has 2 sections, and no section {asked}")
        );
        assert!(matches!(error, EditError::Section { count: 2, number } if number == asked));
    }
    for before in [0_u32, 9] {
        let operation = json!({"op": "add_section", "name": "New", "before": before});
        let error = refusal(&mut editor, operation);
        assert!(matches!(error, EditError::Slide { count: 4, number } if number == before));
    }
}

#[test]
fn a_slide_that_starts_a_section_starts_no_other() {
    let mut editor = halves();
    for (before, name) in [(3_u32, "Second"), (1, "Default Section")] {
        let operation = json!({"op": "add_section", "name": "New", "before": before});
        let error = refusal(&mut editor, operation);
        assert!(matches!(&error, EditError::Batch(reason)
        if *reason == format!(
            "slide {before} already starts the section {name}; rename_section renames it"
        )));
    }
}

#[test]
fn a_presentation_out_of_order_takes_no_first_section() {
    let mut pptx = slides(2);
    rewrite(&mut pptx, PRESENTATION, |text| {
        text.replace("</p:sldIdLst>", "</p:sldIdLst><p:notesMasterIdLst/>")
    });
    let mut editor = open(pptx);
    let found = editor.findings().to_vec();
    assert_eq!(found.len(), 1);
    let batch = json!([{"op": "add_section", "name": "Second", "before": 2_u32}]);
    let refused = apply(&mut editor, &batch).unwrap_err();
    assert_eq!(refused.findings, found);
    assert_eq!(editor.sections().unwrap(), []);
}

#[test]
fn sections_are_listed_with_their_slides_numbers() {
    let mut editor = valid(slides(2));
    let batch = json!([
        {"op": "add_section", "name": "Part two", "before": 2_u32},
        {"op": "duplicate_slide", "slide": 2_u32, "after": 2_u32},
    ]);
    commit(&mut editor, &batch);
    assert_eq!(
        editor.sections().unwrap(),
        [
            SectionEntry {
                name: "Default Section".to_owned(),
                number: 1,
                slides: vec![1],
            },
            SectionEntry {
                name: "Part two".to_owned(),
                number: 2,
                slides: vec![2, 3],
            },
        ]
    );
}

#[test]
fn section_operations_need_their_fields() {
    for value in [
        json!({"op": "add_section", "name": "New"}),
        json!({"op": "delete_section"}),
        json!({"op": "move_section", "section": 1_u32}),
        json!({"op": "rename_section", "section": 1_u32}),
    ] {
        let error = PresentationOperation::from_json(&value).unwrap_err();
        assert!(matches!(error, EditError::Batch(_)), "{value}");
    }
}
