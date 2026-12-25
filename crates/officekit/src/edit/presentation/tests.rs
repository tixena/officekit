#![cfg(feature = "transitional")]

use officekit_xml::name::OfficeVersion;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::RelationshipType;
use officekit_xml::ready::ready_now;
use os_shim::mock::MemorySystem;
use serde_json::{Value, json};

use super::{PresentationEditor, PresentationOperation, SlideEntry, SlideMatch, SlideRef, slides};
use crate::edit::{Address, Applied, EditError, Form, Page, Position, Query, Refused};
use crate::parts::kinds::PresentationKind;
use crate::parts::{notes_slide, slide, slide_layout};
use crate::pptx::Pptx;
use crate::validation::validator::Validator;

const BOLD: &str = r#"<a:rPr lang="en-US" b="1"/>"#;
const LAYOUT: &str = "/ppt/slideLayouts/slideLayout1.xml";
const MASTER: &str = "/ppt/slideMasters/slideMaster1.xml";
const NAMESPACES: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const PRESENTATION: &str = "/ppt/presentation.xml";
const TREE: &str = "/p:sld[1]/p:cSld[1]/p:spTree[1]";
const TREE_PROPERTIES: &str =
    r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#;

fn part(name: &str) -> PartName {
    PartName::new(name).unwrap()
}

fn address(text: &str) -> Address {
    Address::parse(text).unwrap()
}

/// The address `path` names under the shape tree of slide part `number`.
fn on_slide(number: usize, path: &str) -> Address {
    address(&format!("/ppt/slides/slide{number}.xml {TREE}{path}"))
}

fn xml(pptx: &Pptx, name: &str) -> String {
    String::from_utf8(pptx.package().part_bytes(&part(name)).unwrap()).unwrap()
}

/// Change the text of the part `name` with `change`.
fn rewrite(pptx: &mut Pptx, name: &str, change: impl Fn(&str) -> String) {
    let changed = change(&xml(pptx, name));
    let content_type = pptx.package().content_type(&part(name)).unwrap().to_owned();
    pptx.package_mut()
        .set_part_bytes(&part(name), &content_type, changed.as_bytes())
        .unwrap();
}

/// A `root` element of the slide family whose shape tree holds `shapes`.
fn sheet(root: &str, attributes: &str, shapes: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><p:{root} {NAMESPACES}{attributes}><p:cSld><p:spTree>{TREE_PROPERTIES}{shapes}</p:spTree></p:cSld></p:{root}>"#
    )
}

fn slide_of(shapes: &str) -> String {
    sheet("sld", "", shapes)
}

fn paragraph(content: &str) -> String {
    format!("<a:p>{content}</a:p>")
}

fn run(text: &str) -> String {
    format!("<a:r><a:t>{text}</a:t></a:r>")
}

fn transform(y: u32) -> String {
    format!(r#"<a:xfrm><a:off x="0" y="{y}"/><a:ext cx="100" cy="100"/></a:xfrm>"#)
}

/// A `p:sp` with the `p:ph` `placeholder`, at `y` when it has one, holding `paragraphs`.
fn shape(id: u32, placeholder: &str, y: Option<u32>, paragraphs: &str) -> String {
    let place = y.map_or_default(transform);
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Shape {id}"/><p:cNvSpPr/><p:nvPr>{placeholder}</p:nvPr></p:nvSpPr><p:spPr>{place}</p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>{paragraphs}</p:txBody></p:sp>"#
    )
}

/// A text box at `y` with one paragraph of one run.
fn text_box(id: u32, y: u32, text: &str) -> String {
    shape(id, "", Some(y), &paragraph(&run(text)))
}

fn frame(id: u32, uri: &str, content: &str) -> String {
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="Frame {id}"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="100" cy="100"/></p:xfrm><a:graphic><a:graphicData uri="{uri}">{content}</a:graphicData></a:graphic></p:graphicFrame>"#
    )
}

fn table(id: u32, text: &str) -> String {
    let content = format!(
        r#"<a:tbl><a:tblGrid><a:gridCol w="100"/></a:tblGrid><a:tr h="100"><a:tc><a:txBody><a:bodyPr/>{}</a:txBody></a:tc></a:tr></a:tbl>"#,
        paragraph(&run(text))
    );
    frame(
        id,
        "http://schemas.openxmlformats.org/drawingml/2006/table",
        &content,
    )
}

fn group(id: u32, y: u32, shapes: &str) -> String {
    format!(
        r#"<p:grpSp><p:nvGrpSpPr><p:cNvPr id="{id}" name="Group {id}"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="{y}"/><a:ext cx="100" cy="100"/><a:chOff x="0" y="0"/><a:chExt cx="100" cy="100"/></a:xfrm></p:grpSpPr>{shapes}</p:grpSp>"#
    )
}

/// Store `content` as slide part `number`, related from the presentation and, when `with_layout`,
/// to the first layout; the id of the presentation's relationship.
fn add_slide(pptx: &mut Pptx, number: usize, content: &str, with_layout: bool) -> String {
    let name = part(&format!("/ppt/slides/slide{number}.xml"));
    let package = pptx.package_mut();
    package
        .set_part_bytes(&name, slide::CONTENT_TYPE, content.as_bytes())
        .unwrap();
    if with_layout {
        package
            .relate(
                Some(&name),
                &part(LAYOUT),
                slide_layout::RELATIONSHIP_TYPE.transitional,
            )
            .unwrap();
    }
    package
        .relate(
            Some(&part(PRESENTATION)),
            &name,
            slide::RELATIONSHIP_TYPE.transitional,
        )
        .unwrap()
}

/// List the slides the relationships `ids` name.
fn list(pptx: &mut Pptx, ids: &[String]) {
    let entries: Vec<String> = (256_u32..)
        .zip(ids)
        .map(|(id, relationship)| format!(r#"<p:sldId id="{id}" r:id="{relationship}"/>"#))
        .collect();
    rewrite(pptx, PRESENTATION, |text| {
        text.replace(
            "<p:sldSz",
            &format!("<p:sldIdLst>{}</p:sldIdLst><p:sldSz", entries.concat()),
        )
    });
}

/// A presentation of `kind` with one slide for each of `contents`.
fn deck_of(kind: PresentationKind, contents: &[String]) -> Pptx {
    let mut pptx = Pptx::new(kind).unwrap();
    let ids: Vec<String> = (1..)
        .zip(contents)
        .map(|(number, content)| add_slide(&mut pptx, number, content, true))
        .collect();
    list(&mut pptx, &ids);
    pptx
}

fn deck(contents: &[String]) -> Pptx {
    deck_of(PresentationKind::Presentation, contents)
}

/// Give the first slide a notes slide whose body placeholder says `text`.
fn add_notes(pptx: &mut Pptx, text: &str) {
    let name = part("/ppt/notesSlides/notesSlide1.xml");
    let number = r#"<p:ph type="sldNum" idx="5"/>"#;
    let body = r#"<p:ph type="body" idx="1"/>"#;
    let shapes = [
        shape(2, number, None, &paragraph(&run("page"))),
        shape(3, body, None, &paragraph(&run(text))),
    ]
    .concat();
    let package = pptx.package_mut();
    package
        .set_part_bytes(
            &name,
            notes_slide::CONTENT_TYPE,
            sheet("notes", "", &shapes).as_bytes(),
        )
        .unwrap();
    package
        .relate(
            Some(&part("/ppt/slides/slide1.xml")),
            &name,
            notes_slide::RELATIONSHIP_TYPE.transitional,
        )
        .unwrap();
}

fn open(pptx: Pptx) -> PresentationEditor {
    PresentationEditor::open(pptx, Validator::new(OfficeVersion::Microsoft365), false)
}

/// The editor over a presentation that validates, with one slide for each of `contents`.
fn editor(contents: &[String]) -> PresentationEditor {
    let editor = open(deck(contents));
    assert_eq!(editor.findings(), []);
    editor
}

/// The editor over one slide whose one shape holds one paragraph of `content`.
fn one_paragraph(content: &str) -> PresentationEditor {
    editor(&[slide_of(&shape(2, "", Some(0), &paragraph(content)))])
}

fn apply(
    editor: &mut PresentationEditor,
    batch: &[PresentationOperation],
) -> Result<Applied, Box<Refused>> {
    ready_now(editor.apply(&MemorySystem::new(), batch, false))
}

/// The element `path` names in the paragraph of [`one_paragraph`].
fn in_paragraph(path: &str) -> Address {
    on_slide(1, &format!("/p:sp[1]/p:txBody[1]/a:p[1]{path}"))
}

fn replace_text(start: (&str, usize), end: (&str, usize), text: &str) -> PresentationOperation {
    PresentationOperation::ReplaceText {
        end: Position::new(in_paragraph(end.0), end.1),
        start: Position::new(in_paragraph(start.0), start.1),
        text: text.to_owned(),
    }
}

/// The content of the first slide's one `a:p`, as written.
fn paragraph_xml(editor: &PresentationEditor) -> String {
    let written = xml(editor.pptx(), "/ppt/slides/slide1.xml");
    let (_, rest) = written.split_once("<a:p>").unwrap();
    rest.split_once("</a:p>").unwrap().0.to_owned()
}

/// The content of the paragraph once the text from `start` to `end` is `text`.
fn replaced(content: &str, start: (&str, usize), end: (&str, usize), text: &str) -> String {
    let mut editor = one_paragraph(content);
    let applied = apply(&mut editor, &[replace_text(start, end, text)]).unwrap();
    assert_eq!(applied.changed.len(), 1);
    assert_eq!(editor.findings(), []);
    paragraph_xml(&editor)
}

/// The reason the one operation of `batch` is refused, the presentation left as it was.
fn refusal(editor: &mut PresentationEditor, operation: PresentationOperation) -> EditError {
    let before = xml(editor.pptx(), "/ppt/slides/slide1.xml");
    let refused = apply(editor, &[operation]).unwrap_err();
    assert_eq!(xml(editor.pptx(), "/ppt/slides/slide1.xml"), before);
    let (index, error) = refused.operation.unwrap();
    assert_eq!(index, 0);
    error
}

fn titles(editor: &PresentationEditor) -> Vec<String> {
    editor
        .outline()
        .unwrap()
        .into_iter()
        .map(|entry| entry.title)
        .collect()
}

fn search(editor: &PresentationEditor, text: &str) -> Vec<SlideMatch> {
    editor.search(&Query::new(text)).unwrap()
}

fn addresses(editor: &PresentationEditor, slide: SlideRef, page: Page) -> Vec<Address> {
    let read = editor.read(slide, Form::Json, page).unwrap();
    read.blocks
        .into_iter()
        .map(|(address, _)| address)
        .collect()
}

#[test]
fn the_title_is_the_top_most_text_when_no_placeholder_holds_one() {
    let footer = text_box(2, 6_446_520, "Footer");
    let heading = text_box(3, 411_480, "Esta noche");
    let empty = shape(4, "", Some(0), "<a:p/>");
    let editor = editor(&[slide_of(&[footer, heading, empty].concat())]);
    assert_eq!(titles(&editor), ["Esta noche"]);
}

#[test]
fn a_title_placeholder_gives_the_title_wherever_it_stands() {
    let paragraphs = [paragraph(&run("One")), paragraph(&run("two"))].concat();
    let slides = ["title", "ctrTitle"].map(|kind| {
        let placeholder = format!(r#"<p:ph type="{kind}"/>"#);
        let title = shape(3, &placeholder, Some(500), &paragraphs);
        slide_of(&[text_box(2, 10, "Above"), title].concat())
    });
    assert_eq!(titles(&editor(&slides)), ["One two", "One two"]);
}

#[test]
fn an_empty_title_placeholder_leaves_the_title_to_the_top_most_text() {
    let title = shape(2, r#"<p:ph type="title"/>"#, Some(0), "<a:p/>");
    let editor = editor(&[slide_of(&[title, text_box(3, 10, "Text")].concat())]);
    assert_eq!(titles(&editor), ["Text"]);
}

#[test]
fn a_group_stands_at_its_own_place_and_a_shape_with_no_place_comes_last() {
    let unplaced = shape(2, "", None, &paragraph(&run("Unplaced")));
    let inner = [
        shape(4, "", Some(900), "<a:p/>"),
        text_box(5, 900, "Grouped"),
    ]
    .concat();
    let slides = [
        [
            unplaced.clone(),
            text_box(6, 300, "Lower"),
            group(3, 200, &inner),
        ]
        .concat(),
        unplaced,
    ];
    let editor = editor(&slides.map(|shapes| slide_of(&shapes)));
    assert_eq!(titles(&editor), ["Grouped", "Unplaced"]);
}

#[test]
fn a_placeholder_with_no_place_takes_its_layouts_else_its_masters() {
    let shapes = [
        text_box(2, 500, "Box"),
        shape(
            3,
            r#"<p:ph type="body" idx="7"/>"#,
            None,
            &paragraph(&run("Inherited")),
        ),
    ]
    .concat();
    let inherit = |layout_place: Option<u32>, master_place: u32| {
        let mut pptx = deck(&[slide_of(&shapes)]);
        let decoy = shape(2, r#"<p:ph type="body" idx="8"/>"#, Some(900), "<a:p/>");
        let of_layout = shape(3, r#"<p:ph type="body" idx="7"/>"#, layout_place, "<a:p/>");
        let of_master = shape(
            2,
            r#"<p:ph type="body" idx="1"/>"#,
            Some(master_place),
            "<a:p/>",
        );
        for (name, placeholders) in [(LAYOUT, [decoy, of_layout].concat()), (MASTER, of_master)] {
            rewrite(&mut pptx, name, |text| {
                text.replace("<p:spTree>", &format!("<p:spTree {NAMESPACES}>"))
                    .replace("</p:spTree>", &format!("{placeholders}</p:spTree>"))
            });
        }
        titles(&open(pptx))
    };
    assert_eq!(inherit(Some(100), 900), ["Inherited"]);
    assert_eq!(inherit(Some(900), 100), ["Box"]);
    assert_eq!(inherit(None, 100), ["Inherited"]);
    assert_eq!(inherit(None, 900), ["Box"]);
}

#[test]
fn the_outline_counts_what_a_slide_holds_at_any_depth() {
    let picture = r#"<p:pic><p:nvPicPr><p:cNvPr id="9" name="Picture"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill/><p:spPr/></p:pic>"#;
    let chart = |id, uri| frame(id, uri, "");
    let grouped = [
        text_box(4, 0, "Grouped"),
        picture.to_owned(),
        table(5, "Cell"),
    ]
    .concat();
    let shapes = [
        text_box(2, 5, "Heading"),
        group(3, 10, &grouped),
        chart(6, "http://schemas.openxmlformats.org/drawingml/2006/chart"),
        chart(
            7,
            "http://schemas.microsoft.com/office/drawing/2014/chartex",
        ),
    ]
    .concat();
    let mut pptx = deck(&[slide_of(&shapes), slide_of("")]);
    add_notes(&mut pptx, "Say this");
    let outline = open(pptx).outline().unwrap();
    assert_eq!(
        outline,
        [
            SlideEntry {
                charts: 2,
                hidden: false,
                layout: Some("blank".to_owned()),
                notes: true,
                number: 1,
                part: Some(part("/ppt/slides/slide1.xml")),
                pictures: 1,
                shapes: 2,
                tables: 1,
                title: "Heading".to_owned(),
            },
            SlideEntry {
                charts: 0,
                hidden: false,
                layout: Some("blank".to_owned()),
                notes: false,
                number: 2,
                part: Some(part("/ppt/slides/slide2.xml")),
                pictures: 0,
                shapes: 0,
                tables: 0,
                title: String::new(),
            },
        ]
    );
}

#[test]
fn a_layout_goes_by_its_name_when_it_has_one() {
    let mut pptx = deck(&[slide_of("")]);
    rewrite(&mut pptx, LAYOUT, |text| {
        text.replace("<p:cSld>", r#"<p:cSld name="Blank">"#)
    });
    let outline = open(pptx).outline().unwrap();
    assert_eq!(outline[0].layout.as_deref(), Some("Blank"));
}

#[test]
fn a_match_crosses_the_runs_of_a_paragraph() {
    let content = [run("Esta"), run(" noche")].concat();
    let editor = one_paragraph(&content);
    let found = search(&editor, "esta NOCHE");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].slide, 1);
    assert_eq!(found[0].shape, on_slide(1, "/p:sp[1]"));
    assert_eq!(found[0].found.paragraph, in_paragraph(""));
    assert_eq!(
        found[0].found.start,
        Position::new(in_paragraph("/a:r[1]"), 0)
    );
    assert_eq!(
        found[0].found.end,
        Position::new(in_paragraph("/a:r[2]"), 6)
    );
    let written = found[0].to_json();
    assert_eq!(written["slide"], json!(1_u32));
    assert_eq!(written["shape"], json!(on_slide(1, "/p:sp[1]").to_string()));
    assert_eq!(written["text"], json!("Esta noche"));
}

#[test]
fn search_reads_groups_tables_and_the_body_of_the_notes() {
    let shapes = [group(2, 0, &text_box(3, 0, "a word")), table(4, "word")].concat();
    let mut pptx = deck(&[slide_of(&shapes), slide_of(&text_box(2, 0, "word"))]);
    add_notes(&mut pptx, "the word");
    let editor = open(pptx);
    let found: Vec<(u32, Address)> = search(&editor, "word")
        .into_iter()
        .map(|matched| (matched.slide, matched.shape))
        .collect();
    let notes = "/ppt/notesSlides/notesSlide1.xml /p:notes[1]/p:cSld[1]/p:spTree[1]/p:sp[2]";
    assert_eq!(
        found,
        [
            (1, on_slide(1, "/p:grpSp[1]/p:sp[1]")),
            (1, on_slide(1, "/p:graphicFrame[1]")),
            (1, address(notes)),
            (2, on_slide(2, "/p:sp[1]")),
        ]
    );
    assert_eq!(search(&editor, "page"), []);
}

#[test]
fn a_hidden_slide_is_marked_in_the_outline_and_in_its_matches() {
    let shapes = text_box(2, 0, "word");
    let slides = [" show=\"0\"", " show=\"false\"", " show=\"1\"", ""]
        .map(|show| sheet("sld", show, &shapes));
    let editor = editor(&slides);
    let expected = [true, true, false, false];
    let outline: Vec<bool> = editor
        .outline()
        .unwrap()
        .iter()
        .map(|entry| entry.hidden)
        .collect();
    let found: Vec<bool> = search(&editor, "word")
        .iter()
        .map(|matched| matched.found.hidden)
        .collect();
    assert_eq!(outline, expected);
    assert_eq!(found, expected);
}

#[test]
fn new_text_takes_the_formatting_of_the_run_it_starts_in() {
    let content = format!("<a:r>{BOLD}<a:t>Hello big</a:t></a:r>{}", run(" world"));
    assert_eq!(
        replaced(&content, ("/a:r[1]", 6), ("/a:r[1]", 9), " \tsmall"),
        format!(
            "<a:r>{BOLD}<a:t>Hello  \tsmall</a:t></a:r>{}",
            run(" world")
        )
    );
    assert_eq!(
        replaced(&content, ("/a:r[1]", 6), ("/a:r[2]", 3), "small w"),
        format!("<a:r>{BOLD}<a:t>Hello small w</a:t></a:r>{}", run("rld"))
    );
    assert_eq!(
        replaced(&content, ("/a:r[1]", 0), ("/a:r[2]", 6), ""),
        format!("<a:r>{BOLD}<a:t/></a:r>")
    );
}

#[test]
fn a_line_break_in_the_new_text_stands_between_two_runs() {
    let content = format!("<a:r>{BOLD}<a:t>word</a:t></a:r>");
    assert_eq!(
        replaced(&content, ("/a:r[1]", 0), ("/a:r[1]", 4), "a\r\nb"),
        format!("<a:r>{BOLD}<a:t>a</a:t></a:r><a:br>{BOLD}</a:br><a:r>{BOLD}<a:t>b</a:t></a:r>")
    );
}

#[test]
fn a_line_break_in_the_range_is_removed() {
    let content = format!("{}<a:br>{BOLD}</a:br>{}", run("one"), run("two"));
    assert_eq!(
        replaced(&content, ("/a:r[1]", 2), ("/a:r[2]", 1), "-"),
        [run("on-"), run("wo")].concat()
    );
    assert_eq!(
        replaced(&content, ("/a:br[1]", 0), ("/a:br[1]", 1), " "),
        format!("{}<a:r>{BOLD}<a:t> </a:t></a:r>{}", run("one"), run("two"))
    );
    assert_eq!(
        replaced(&content, ("/a:br[1]", 1), ("/a:r[2]", 3), "new"),
        format!(
            "{}<a:br>{BOLD}</a:br><a:r>{BOLD}<a:t>new</a:t></a:r>",
            run("one")
        )
    );
}

#[test]
fn a_field_is_found_and_replaced_whole_or_refused() {
    let content = format!(
        r#"{}<a:fld id="{{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}}" type="slidenum">{BOLD}<a:t>99</a:t></a:fld>"#,
        run("Page ")
    );
    let field = "/a:fld[1]";
    let mut editor = one_paragraph(&content);
    let found = search(&editor, "99");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].found.start, Position::new(in_paragraph(field), 0));
    assert_eq!(
        replaced(&content, (field, 0), (field, 2), "two"),
        format!("{}<a:r>{BOLD}<a:t>two</a:t></a:r>", run("Page "))
    );
    assert_eq!(
        replaced(&content, ("/a:r[1]", 4), (field, 2), "s"),
        run("Pages")
    );
    for (start, end) in [
        ((field, 0), (field, 1)),
        ((field, 1), (field, 1)),
        (("/a:r[1]", 2), (field, 1)),
    ] {
        let error = refusal(&mut editor, replace_text(start, end, "two"));
        let named = in_paragraph(field).to_string();
        assert!(matches!(error, EditError::Position(reason) if reason.starts_with(&named)));
    }
}

#[test]
fn a_range_across_paragraphs_or_past_a_run_is_refused() {
    let paragraphs = [paragraph(&run("one")), paragraph(&run("two"))].concat();
    let mut editor = editor(&[slide_of(&shape(2, "", Some(0), &paragraphs))]);
    let second = on_slide(1, "/p:sp[1]/p:txBody[1]/a:p[2]/a:r[1]");
    let across = PresentationOperation::ReplaceText {
        end: Position::new(second, 1),
        start: Position::new(in_paragraph("/a:r[1]"), 0),
        text: "new".to_owned(),
    };
    let past = replace_text(("/a:r[1]", 0), ("/a:r[1]", 4), "new");
    for operation in [across, past] {
        let error = refusal(&mut editor, operation);
        assert!(matches!(error, EditError::Position(_)));
    }
}

#[test]
fn a_batch_of_json_edits_elements_and_text_in_order() {
    let mut editor = editor(&[slide_of(
        &[text_box(2, 0, "one"), text_box(3, 9, "two")].concat(),
    )]);
    let run_of = |shape: u32| {
        format!(
            "{}/p:txBody[1]/a:p[1]/a:r[1]",
            on_slide(1, &format!("/p:sp[{shape}]"))
        )
    };
    let batch = PresentationOperation::batch_from_json(&json!([
        {
            "op": "move",
            "target": on_slide(1, "/p:sp[2]").to_string(),
            "before": on_slide(1, "/p:sp[1]").to_string(),
        },
        {
            "op": "replace_text",
            "start": {"run": run_of(2), "offset": 0_u32},
            "end": {"run": run_of(2), "offset": 3_u32},
            "text": "three",
        },
    ]))
    .unwrap();
    let applied = apply(&mut editor, &batch).unwrap();
    assert_eq!(
        applied.changed,
        [on_slide(1, "/p:sp[1]"), address(&run_of(2))]
    );
    assert_eq!(search(&editor, "three")[0].shape, on_slide(1, "/p:sp[2]"));
    assert_eq!(search(&editor, "one"), []);
    let written = xml(editor.pptx(), "/ppt/slides/slide1.xml");
    assert!(!written.contains("okmark"));
}

#[test]
fn a_dry_run_keeps_the_presentation() {
    let mut editor = one_paragraph(&run("word"));
    let batch = [replace_text(("/a:r[1]", 0), ("/a:r[1]", 4), "new")];
    let applied = ready_now(editor.apply(&MemorySystem::new(), &batch, true)).unwrap();
    assert_eq!(applied.changed, [in_paragraph("/a:r[1]")]);
    assert_eq!(paragraph_xml(&editor), run("word"));
}

#[test]
fn an_operation_of_another_shape_is_refused() {
    let target = on_slide(1, "/p:sp[1]").to_string();
    for value in [
        json!({"op": "replace", "target": target, "markdown": "text"}),
        json!({"op": "add_comment", "target": target}),
        json!({"op": "replace_text", "text": "new"}),
        json!({"op": "set_text", "shape": target}),
        json!({"op": "set_notes", "slide": -1_i32, "markdown": "text"}),
        json!({"target": target}),
        json!([]),
    ] {
        let error = PresentationOperation::from_json(&value).unwrap_err();
        assert!(matches!(error, EditError::Batch(_)), "{value}");
    }
    let error = PresentationOperation::batch_from_json(&Value::Null).unwrap_err();
    assert!(matches!(error, EditError::Batch(_)));
}

/// Three listed slides, the second by a relationship nothing has.
fn dangling() -> Pptx {
    let mut pptx = Pptx::new(PresentationKind::Presentation).unwrap();
    let first = add_slide(&mut pptx, 1, &slide_of(&text_box(2, 0, "first")), true);
    let third = add_slide(&mut pptx, 2, &slide_of(&text_box(2, 0, "third")), true);
    list(&mut pptx, &[first, "rId99".to_owned(), third]);
    pptx
}

#[test]
fn an_entry_that_names_no_part_keeps_its_number() {
    let editor = open(dangling());
    let outline = editor.outline().unwrap();
    let parts: Vec<(u32, Option<PartName>)> = outline
        .into_iter()
        .map(|entry| (entry.number, entry.part))
        .collect();
    assert_eq!(
        parts,
        [
            (1, Some(part("/ppt/slides/slide1.xml"))),
            (2, None),
            (3, Some(part("/ppt/slides/slide2.xml"))),
        ]
    );
    assert_eq!(search(&editor, "third")[0].slide, 3);
    let page = Page::new(0, 1);
    assert_eq!(
        addresses(&editor, SlideRef::Number(3), page),
        [on_slide(2, "/p:sp[1]")]
    );
    let error = editor
        .read(SlideRef::Number(2), Form::Json, page)
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "slide 2 has no part: its relationship `rId99` names none"
    );
    assert_eq!(
        addresses(&editor, SlideRef::All, Page::new(1, 2)),
        [on_slide(2, "/p:sp[1]")]
    );
}

#[test]
fn a_relationship_to_an_absent_part_names_no_slide() {
    let mut pptx = deck(&[slide_of("")]);
    let main = part(PRESENTATION);
    let absent = pptx
        .package_mut()
        .relate(
            Some(&main),
            &part("/ppt/slides/slide9.xml"),
            RelationshipType::SLIDE.transitional,
        )
        .unwrap();
    rewrite(&mut pptx, PRESENTATION, |text| {
        text.replace(
            "</p:sldIdLst>",
            &format!(r#"<p:sldId id="300" r:id="{absent}"/></p:sldIdLst>"#),
        )
    });
    let listed = slides::all(&pptx).unwrap();
    assert_eq!(listed[1].part, None);
    assert_eq!(listed[1].relationship, absent);
}

#[test]
fn a_slide_with_no_layout_is_listed_searched_and_read() {
    let mut pptx = Pptx::new(PresentationKind::Presentation).unwrap();
    let id = add_slide(&mut pptx, 1, &slide_of(&text_box(2, 0, "word")), false);
    list(&mut pptx, &[id]);
    let editor = open(pptx);
    assert_eq!(editor.findings().len(), 1);
    let outline = editor.outline().unwrap();
    assert_eq!(outline[0].layout, None);
    assert_eq!(outline[0].title, "word");
    assert_eq!(search(&editor, "word").len(), 1);
    assert_eq!(
        addresses(&editor, SlideRef::All, Page::new(0, 9)),
        [on_slide(1, "/p:sp[1]")]
    );
}

#[test]
fn a_number_no_slide_has_is_refused_with_the_count() {
    let editor = editor(&[slide_of(""), slide_of(""), slide_of(""), slide_of("")]);
    for number in [0, 5, 99] {
        let error = editor
            .read(SlideRef::Number(number), Form::Json, Page::new(0, 1))
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("the presentation has 4 slides, and no slide {number}")
        );
    }
}

#[test]
fn a_read_gives_the_top_level_shapes_of_the_slides_in_the_page() {
    let shapes = [text_box(2, 0, "one"), group(3, 0, &text_box(4, 0, "two"))].concat();
    let slides = [slide_of(""), slide_of(&shapes), slide_of(&table(2, "cell"))];
    let editor = editor(&slides);
    let second = [on_slide(2, "/p:sp[1]"), on_slide(2, "/p:grpSp[1]")];
    let page = Page::new(1, 1);
    assert_eq!(addresses(&editor, SlideRef::All, page), second);
    assert_eq!(
        addresses(&editor, SlideRef::Number(2), Page::new(9, 0)),
        second
    );
    let read = editor.read(SlideRef::All, Form::Json, page).unwrap();
    assert_eq!(read.total, 3);
    let block: Value = serde_json::from_str(&read.blocks[0].1).unwrap();
    assert_eq!(block["name"], json!("p:sp"));
    let markdown = editor.read(SlideRef::All, Form::Markdown, page);
    assert!(matches!(markdown, Err(EditError::NoMarkdown)));
}

#[test]
fn a_read_by_address_gives_the_children_of_any_element() {
    let editor = editor(&[slide_of(&text_box(2, 0, "one"))]);
    let tree = on_slide(1, "");
    let read = editor.read_element(&tree, Page::new(1, 1)).unwrap();
    assert_eq!(read.total, 3);
    assert_eq!(read.blocks.len(), 1);
    assert_eq!(read.blocks[0].0, on_slide(1, "/p:grpSpPr[1]"));
    let all = Page::new(0, 9);
    let leaf = editor
        .read_element(&on_slide(1, "/p:grpSpPr[1]"), all)
        .unwrap();
    assert_eq!((leaf.total, leaf.blocks), (0, Vec::new()));
    let relationships = address("/ppt/slides/_rels/slide1.xml.rels /Relationships[1]");
    let related = editor.read_element(&relationships, all).unwrap();
    assert_eq!(related.total, 1);
    assert!(related.blocks[0].1.contains("slideLayout1.xml"));
    for absent in [
        on_slide(1, "/p:sp[2]"),
        address(&format!("/ppt/slides/slide9.xml {TREE}")),
    ] {
        let error = editor.read_element(&absent, all).unwrap_err();
        assert!(matches!(error, EditError::NotFound(found) if found == absent));
    }
}

#[test]
fn a_batch_keeps_the_kind_and_the_macros() {
    let macros = part("/ppt/vbaProject.bin");
    for kind in PresentationKind::ALL {
        if kind == PresentationKind::AddIn {
            continue;
        }
        let mut pptx = deck_of(kind, &[slide_of(&text_box(2, 0, "word"))]);
        pptx.package_mut()
            .set_part_bytes(&macros, "application/vnd.ms-office.vbaProject", b"macros")
            .unwrap();
        pptx.package_mut()
            .relate(
                Some(&part(PRESENTATION)),
                &macros,
                RelationshipType::VBA_PROJECT.transitional,
            )
            .unwrap();
        let mut editor = open(pptx);
        apply(
            &mut editor,
            &[replace_text(("/a:r[1]", 0), ("/a:r[1]", 4), "new")],
        )
        .unwrap();
        assert_eq!(titles(&editor), ["new"]);
        let kept = editor.into_pptx();
        assert_eq!(kept.kind(), kind);
        assert_eq!(kept.package().part_bytes(&macros).unwrap(), b"macros");
    }
}

#[test]
fn an_invalid_presentation_opens_and_keeps_its_finding_through_a_batch() {
    let mut pptx = deck(&[slide_of(&text_box(2, 0, "word"))]);
    rewrite(&mut pptx, PRESENTATION, |text| {
        text.replace("</p:presentation>", "<p:bogus/></p:presentation>")
    });
    let mut editor = open(pptx);
    let held = editor.findings().to_vec();
    assert_eq!(held.len(), 1);
    apply(
        &mut editor,
        &[replace_text(("/a:r[1]", 0), ("/a:r[1]", 4), "new")],
    )
    .unwrap();
    assert_eq!(editor.findings(), held);
}

#[test]
fn an_editor_with_no_converter_refuses_markdown_and_applies_the_rest() {
    let mut editor = one_paragraph(&run("word"));
    let markdown = "new".to_owned();
    for operation in [
        PresentationOperation::SetNotes {
            markdown: markdown.clone(),
            slide: 1,
        },
        PresentationOperation::SetText {
            markdown,
            shape: on_slide(1, "/p:sp[1]"),
        },
    ] {
        let error = refusal(&mut editor, operation);
        assert!(matches!(error, EditError::NoMarkdown));
    }
    let batch = [replace_text(("/a:r[1]", 0), ("/a:r[1]", 4), "new")];
    apply(&mut editor, &batch).unwrap();
    assert_eq!(paragraph_xml(&editor), run("new"));
}

#[test]
fn text_is_set_on_a_shape_only() {
    let picture = r#"<p:pic><p:nvPicPr><p:cNvPr id="9" name="Picture"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill/><p:spPr/></p:pic>"#;
    let mut editor = open(deck(&[slide_of(picture)]));
    let shape = on_slide(1, "/p:pic[1]");
    let error = refusal(
        &mut editor,
        PresentationOperation::SetText {
            markdown: "new".to_owned(),
            shape: shape.clone(),
        },
    );
    assert!(matches!(error, EditError::NotAContainer(found) if found == shape));
}

#[test]
fn notes_are_set_on_a_listed_slide_only() {
    let mut editor = open(dangling());
    for (slide, message) in [
        (
            2,
            "slide 2 has no part: its relationship `rId99` names none",
        ),
        (4, "the presentation has 3 slides, and no slide 4"),
    ] {
        let operation = PresentationOperation::SetNotes {
            markdown: "new".to_owned(),
            slide,
        };
        assert_eq!(refusal(&mut editor, operation).to_string(), message);
    }
}

#[test]
fn set_text_and_set_notes_read_from_json() {
    let shape = on_slide(1, "/p:sp[1]");
    let value = json!([
        {"op": "set_text", "shape": shape.to_string(), "markdown": "a"},
        {"op": "set_notes", "slide": 2_u32, "markdown": "b"},
    ]);
    assert_eq!(
        PresentationOperation::batch_from_json(&value).unwrap(),
        [
            PresentationOperation::SetText {
                markdown: "a".to_owned(),
                shape,
            },
            PresentationOperation::SetNotes {
                markdown: "b".to_owned(),
                slide: 2,
            },
        ]
    );
}
