#![cfg(feature = "transitional")]

use officekit_xml::name::OfficeVersion;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelationshipType, Target};
use officekit_xml::ready::ready_now;
use os_shim::mock::MemorySystem;
use serde_json::{Value, json};

use super::{PresentationEditor, PresentationOperation, SlideEntry, SlideMatch, SlideRef, slides};
use crate::edit::{Address, Applied, EditError, Form, Page, Position, Query, Refused};
use crate::parts::kinds::PresentationKind;
use crate::parts::{
    chart, comment_authors, notes_master, notes_slide, power_point_authors, power_point_comment,
    presentation_comments, slide, slide_layout, theme, view_properties,
};
use crate::pptx::Pptx;
use crate::validation::validator::Validator;

pub const AUTHORS: &str = "/ppt/authors.xml";
const BOLD: &str = r#"<a:rPr lang="en-US" b="1"/>"#;
const CHART: &str = "/ppt/charts/chart1.xml";
pub const COMMENT_AUTHORS: &str = "/ppt/commentAuthors.xml";
pub const FIRST: &str = "/ppt/slides/slide1.xml";
const IMAGE: &str = "/ppt/media/image1.png";
const LAYOUT: &str = "/ppt/slideLayouts/slideLayout1.xml";
pub const LEGACY: &str = "/ppt/comments/comment1.xml";
const MASTER: &str = "/ppt/slideMasters/slideMaster1.xml";
pub const MODERN: &str = "/ppt/comments/modernComment_100_0.xml";
const MOVIE: &str = "/ppt/media/media1.mp4";
const NAMESPACES: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;
const NOTES: &str = "/ppt/notesSlides/notesSlide1.xml";
const NOTES_MASTER: &str = "/ppt/notesMasters/notesMaster1.xml";
pub const PRESENTATION: &str = "/ppt/presentation.xml";
pub const SECOND: &str = "/ppt/slides/slide2.xml";
const THIRD: &str = "/ppt/slides/slide3.xml";
const TREE: &str = "/p:sld[1]/p:cSld[1]/p:spTree[1]";
const TREE_PROPERTIES: &str =
    r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#;
const WORKBOOK: &str = "/ppt/embeddings/Microsoft_Excel_Sheet.xlsx";

pub fn part(name: &str) -> PartName {
    PartName::new(name).unwrap()
}

fn address(text: &str) -> Address {
    Address::parse(text).unwrap()
}

/// The address `path` names under the shape tree of slide part `number`.
pub fn on_slide(number: usize, path: &str) -> Address {
    address(&format!("/ppt/slides/slide{number}.xml {TREE}{path}"))
}

pub fn xml(pptx: &Pptx, name: &str) -> String {
    String::from_utf8(pptx.package().part_bytes(&part(name)).unwrap()).unwrap()
}

/// Change the text of the part `name` with `change`.
pub fn rewrite(pptx: &mut Pptx, name: &str, change: impl Fn(&str) -> String) {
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

pub fn slide_of(shapes: &str) -> String {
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
pub fn text_box(id: u32, y: u32, text: &str) -> String {
    shape(id, "", Some(y), &paragraph(&run(text)))
}

fn frame(id: u32, uri: &str, content: &str) -> String {
    format!(
        r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{id}" name="Frame {id}"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="0"/><a:ext cx="100" cy="100"/></p:xfrm><a:graphic><a:graphicData uri="{uri}">{content}</a:graphicData></a:graphic></p:graphicFrame>"#
    )
}

pub fn table(id: u32, text: &str) -> String {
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

pub fn group(id: u32, y: u32, shapes: &str) -> String {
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

pub fn deck(contents: &[String]) -> Pptx {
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

pub fn open(pptx: Pptx) -> PresentationEditor {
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
    assert_eq!(
        outline[0].to_json(),
        json!({
            "number": 1_u32,
            "title": "Heading",
            "layout": "blank",
            "hidden": false,
            "part": FIRST,
            "shapes": 2_u32,
            "pictures": 1_u32,
            "tables": 1_u32,
            "charts": 2_u32,
            "notes": true,
        })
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

/// Store `content` as the part `name` and relate it from `source`; the relationship's id.
pub fn put(
    pptx: &mut Pptx,
    source: &str,
    (name, content_type, kind): (&str, &str, RelationshipType),
    content: &str,
) -> String {
    let package = pptx.package_mut();
    package
        .set_part_bytes(&part(name), content_type, content.as_bytes())
        .unwrap();
    package
        .relate(Some(&part(source)), &part(name), kind.transitional)
        .unwrap()
}

/// Relate the part `source` to the part `target`, which the package may not hold yet.
fn relate(pptx: &mut Pptx, source: &str, target: &str, kind: RelationshipType) {
    pptx.package_mut()
        .relate(Some(&part(source)), &part(target), kind.transitional)
        .unwrap();
}

/// The id, the type and the target of each relationship of the part `name`.
pub fn relationships(pptx: &Pptx, name: &str) -> Vec<(String, String, String)> {
    pptx.package()
        .related(Some(&part(name)))
        .unwrap()
        .into_iter()
        .map(|held| {
            let target = match held.target {
                Target::Part(target) => target.to_string(),
                Target::External(address) => address,
                other => format!("{other:?}"),
            };
            let kind = held.type_uri.rsplit('/').next().unwrap().to_owned();
            (held.id, kind, target)
        })
        .collect()
}

/// The targets of the relationships of the part `name` whose type ends with `kind`.
pub fn targets(pptx: &Pptx, name: &str, kind: &str) -> Vec<String> {
    relationships(pptx, name)
        .into_iter()
        .filter(|(_, held, _)| held == kind)
        .map(|(_, _, target)| target)
        .collect()
}

pub fn has(pptx: &Pptx, name: &str) -> bool {
    pptx.package().contains(&part(name))
}

/// The id and the part of each slide, in order.
fn slide_list(pptx: &Pptx) -> Vec<(String, String)> {
    let written = xml(pptx, PRESENTATION);
    let ids = written.split("<p:sldId ").skip(1).map(|rest| {
        let (_, value) = rest.split_once("id=\"").unwrap();
        value.split_once('"').unwrap().0.to_owned()
    });
    let parts = slides::all(pptx).unwrap().into_iter().map(|held| held.part);
    ids.zip(parts)
        .map(|(id, name)| (id, name.unwrap().to_string()))
        .collect()
}

fn listed(entries: &[(&str, &str)]) -> Vec<(String, String)> {
    entries
        .iter()
        .map(|&(id, name)| (id.to_owned(), name.to_owned()))
        .collect()
}

/// A layout called `name` with a title, a body, a date, a footer, a slide number and a text box.
fn layout(name: &str) -> String {
    let placeholders = [
        r#"<p:ph type="title"/>"#,
        r#"<p:ph idx="1"/>"#,
        r#"<p:ph type="dt" sz="half" idx="10"/>"#,
        r#"<p:ph type="ftr" sz="quarter" idx="11"/>"#,
        r#"<p:ph type="sldNum" sz="quarter" idx="12"/>"#,
        "",
    ];
    let shapes: Vec<String> = (2..)
        .zip(placeholders)
        .map(|(id, placeholder)| shape(id, placeholder, Some(7), &paragraph(&run("Prompt"))))
        .collect();
    let locks = r#"<p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr>"#;
    sheet("sldLayout", "", &shapes.concat())
        .replace("<p:cNvSpPr/>", locks)
        .replace("<p:cSld>", &format!(r#"<p:cSld name="{name}">"#))
}

/// A presentation of `contents` whose one layout is `Title and Content`.
fn with_layout(contents: &[String]) -> Pptx {
    let mut pptx = deck(contents);
    rewrite(&mut pptx, LAYOUT, |_| layout("Title and Content"));
    pptx
}

/// The editor over `pptx`, which validates.
pub fn valid(pptx: Pptx) -> PresentationEditor {
    let editor = open(pptx);
    assert_eq!(editor.findings(), []);
    editor
}

fn new_slide(layout: &str, after: u32) -> PresentationOperation {
    PresentationOperation::AddSlide {
        after,
        layout: layout.to_owned(),
    }
}

const fn delete(slide: u32) -> PresentationOperation {
    PresentationOperation::DeleteSlide { slide }
}

const fn duplicate(slide: u32, after: u32) -> PresentationOperation {
    PresentationOperation::DuplicateSlide { after, slide }
}

const fn move_slide(slide: u32, to: u32) -> PresentationOperation {
    PresentationOperation::MoveSlide { slide, to }
}

/// Apply `batch`, which leaves a presentation with no finding.
fn commit(editor: &mut PresentationEditor, batch: &[PresentationOperation]) -> Vec<String> {
    let applied = apply(editor, batch).unwrap();
    assert_eq!(editor.findings(), []);
    for name in editor.pptx().package().part_names().unwrap() {
        let bytes = editor.pptx().package().part_bytes(&name).unwrap();
        assert!(
            !String::from_utf8_lossy(&bytes).contains("okmark"),
            "{name}"
        );
    }
    applied.changed.iter().map(ToString::to_string).collect()
}

#[test]
fn a_new_slide_holds_the_empty_placeholders_of_its_layout() {
    let mut editor = valid(with_layout(&[slide_of(""), slide_of("")]));
    let changed = commit(&mut editor, &[new_slide("title and content", 1)]);
    assert_eq!(
        changed,
        [
            format!("{PRESENTATION} /p:presentation[1]/p:sldIdLst[1]/p:sldId[2]"),
            format!("{THIRD} /p:sld[1]"),
        ]
    );
    let pptx = editor.pptx();
    assert_eq!(
        slide_list(pptx),
        listed(&[("256", FIRST), ("258", THIRD), ("257", SECOND)])
    );
    let empty = |id: u32, placeholder: &str| {
        format!(
            r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Shape {id}"/><p:cNvSpPr><a:spLocks noGrp="1"/></p:cNvSpPr><p:nvPr>{placeholder}</p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/><a:p/></p:txBody></p:sp>"#
        )
    };
    let shapes = [
        empty(2, r#"<p:ph type="title"/>"#),
        empty(3, r#"<p:ph idx="1"/>"#),
    ]
    .concat();
    let written = xml(pptx, THIRD);
    let expected = format!(
        "<p:sld {NAMESPACES}><p:cSld><p:spTree>{TREE_PROPERTIES}{shapes}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"
    );
    assert!(written.ends_with(&expected), "{written}");
    assert_eq!(targets(pptx, THIRD, "slideLayout"), [LAYOUT]);
}

#[test]
fn the_first_slide_makes_the_slide_list() {
    let mut editor = valid(Pptx::new(PresentationKind::Presentation).unwrap());
    commit(&mut editor, &[new_slide("BLANK", 0)]);
    let pptx = editor.pptx();
    assert_eq!(slide_list(pptx), listed(&[("256", FIRST)]));
    let written = xml(pptx, PRESENTATION);
    assert!(written.contains("</p:sldMasterIdLst><p:sldIdLst>"));
    assert!(written.contains("</p:sldIdLst><p:sldSz"));
    assert!(xml(pptx, FIRST).contains("<p:grpSpPr/></p:spTree>"));
    assert_eq!(targets(pptx, FIRST, "slideLayout"), [LAYOUT]);
}

#[test]
fn a_new_slide_takes_the_first_free_part_name() {
    let mut pptx = Pptx::new(PresentationKind::Presentation).unwrap();
    let ids = [1, 3].map(|number| add_slide(&mut pptx, number, &slide_of(""), true));
    list(&mut pptx, &ids);
    let mut editor = valid(pptx);
    commit(&mut editor, &[new_slide("blank", 2)]);
    assert_eq!(
        slide_list(editor.pptx()),
        listed(&[("256", FIRST), ("257", THIRD), ("258", SECOND)])
    );
}

#[test]
fn a_layout_is_found_in_the_order_of_its_masters_list() {
    let mut pptx = with_layout(&[slide_of("")]);
    let second = "/ppt/slideLayouts/slideLayout2.xml";
    let kind = (
        second,
        slide_layout::CONTENT_TYPE,
        slide_layout::RELATIONSHIP_TYPE,
    );
    let id = put(&mut pptx, MASTER, kind, &layout("TITLE and content"));
    relate(&mut pptx, second, MASTER, RelationshipType::SLIDE_MASTER);
    rewrite(&mut pptx, MASTER, |text| {
        text.replace(
            "<p:sldLayoutIdLst>",
            &format!(r#"<p:sldLayoutIdLst><p:sldLayoutId id="2147483650" r:id="{id}"/>"#),
        )
    });
    let mut editor = valid(pptx);
    commit(&mut editor, &[new_slide("Title and Content", 1)]);
    assert_eq!(targets(editor.pptx(), SECOND, "slideLayout"), [second]);
}

#[test]
fn a_layout_nothing_is_called_is_refused_with_the_names() {
    let mut editor = valid(with_layout(&[slide_of("")]));
    let error = refusal(&mut editor, new_slide("Nope", 1));
    assert_eq!(
        error.to_string(),
        "no layout is called `Nope`; the layouts are Title and Content"
    );
    assert!(!has(editor.pptx(), SECOND));
}

#[test]
fn a_moved_slide_takes_its_new_number_and_keeps_its_id() {
    let order = |slide: u32, to: u32| {
        let mut editor = editor(&[slide_of(""), slide_of(""), slide_of("")]);
        let changed = commit(&mut editor, &[move_slide(slide, to)]);
        let entry = format!("{PRESENTATION} /p:presentation[1]/p:sldIdLst[1]/p:sldId[{to}]");
        assert_eq!(changed, [entry]);
        slide_list(editor.pptx())
    };
    let [first, second, third] = [("256", FIRST), ("257", SECOND), ("258", THIRD)];
    assert_eq!(order(3, 1), listed(&[third, first, second]));
    assert_eq!(order(1, 3), listed(&[second, third, first]));
    assert_eq!(order(1, 2), listed(&[second, first, third]));
    assert_eq!(order(2, 2), listed(&[first, second, third]));
}

#[test]
fn a_number_out_of_range_is_refused_by_every_slide_operation() {
    let mut editor = valid(with_layout(&[slide_of(""), slide_of(""), slide_of("")]));
    for (operation, asked) in [
        (move_slide(4, 1), 4),
        (move_slide(1, 4), 4),
        (move_slide(1, 0), 0),
        (new_slide("Title and Content", 4), 4),
        (duplicate(1, 4), 4),
        (duplicate(0, 1), 0),
        (delete(4), 4),
    ] {
        let error = refusal(&mut editor, operation);
        assert!(
            matches!(error, EditError::Slide { count: 3, number } if number == asked),
            "{error}"
        );
    }
    let mut broken = open(dangling());
    for operation in [move_slide(2, 1), duplicate(2, 1), delete(2)] {
        assert_eq!(
            refusal(&mut broken, operation).to_string(),
            "slide 2 has no part: its relationship `rId99` names none"
        );
    }
}

/// Give the first slide a notes slide under a notes master with its own theme.
fn add_spoken(pptx: &mut Pptx) {
    add_notes(pptx, "Say this");
    let color_map = r#"<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>"#;
    let master =
        sheet("notesMaster", "", "").replace("</p:cSld>", &format!("</p:cSld>{color_map}"));
    let of_master = (
        NOTES_MASTER,
        notes_master::CONTENT_TYPE,
        notes_master::RELATIONSHIP_TYPE,
    );
    let id = put(pptx, PRESENTATION, of_master, &master);
    rewrite(pptx, PRESENTATION, |text| {
        text.replace(
            "<p:sldIdLst>",
            &format!(
                r#"<p:notesMasterIdLst><p:notesMasterId r:id="{id}"/></p:notesMasterIdLst><p:sldIdLst>"#
            ),
        )
    });
    relate(pptx, NOTES, NOTES_MASTER, RelationshipType::NOTES_MASTER);
    relate(pptx, NOTES, FIRST, RelationshipType::SLIDE);
    let colors = xml(pptx, "/ppt/theme/theme1.xml");
    let of_theme = (
        "/ppt/theme/theme2.xml",
        theme::CONTENT_TYPE,
        theme::RELATIONSHIP_TYPE,
    );
    put(pptx, NOTES_MASTER, of_theme, &colors);
}

/// Give the first slide a comment part of each kind.
fn add_comments(pptx: &mut Pptx) {
    let modern = r#"xmlns:p188="http://schemas.microsoft.com/office/powerpoint/2018/8/main""#;
    let legacy_authors = (
        COMMENT_AUTHORS,
        comment_authors::CONTENT_TYPE,
        comment_authors::RELATIONSHIP_TYPE,
    );
    let author = r#"<p:cmAuthor id="0" name="Ann" initials="A" lastIdx="1" clrIdx="0"/>"#;
    let content = format!("<p:cmAuthorLst {NAMESPACES}>{author}</p:cmAuthorLst>");
    put(pptx, PRESENTATION, legacy_authors, &content);
    let modern_authors = (
        AUTHORS,
        power_point_authors::CONTENT_TYPE,
        power_point_authors::RELATIONSHIP_TYPE,
    );
    let empty = format!("<p188:authorLst {modern}/>");
    put(pptx, PRESENTATION, modern_authors, &empty);
    let legacy_comments = (
        LEGACY,
        presentation_comments::CONTENT_TYPE,
        presentation_comments::RELATIONSHIP_TYPE,
    );
    let comment = r#"<p:cm authorId="0" idx="1"><p:pos x="0" y="0"/><p:text>Old</p:text></p:cm>"#;
    let comments = format!("<p:cmLst {NAMESPACES}>{comment}</p:cmLst>");
    put(pptx, FIRST, legacy_comments, &comments);
    let modern_comments = (
        MODERN,
        power_point_comment::CONTENT_TYPE,
        power_point_comment::RELATIONSHIP_TYPE,
    );
    let none = format!("<p188:cmLst {modern}/>");
    let id = put(pptx, FIRST, modern_comments, &none);
    rewrite(pptx, FIRST, |text| {
        text.replace(
            "</p:sld>",
            &format!(
                r#"<p:extLst><p:ext uri="{{6950BFC3-D8DA-4A85-94F7-54DA5524770B}}"><p188:commentRel {modern} r:id="{id}"/></p:ext></p:extLst></p:sld>"#
            ),
        )
    });
}

#[test]
fn a_deleted_slide_takes_its_notes_and_its_comments() {
    let mut source = deck(&[slide_of(""), slide_of("")]);
    add_spoken(&mut source);
    add_comments(&mut source);
    let mut editor = valid(source);
    assert_eq!(commit(&mut editor, &[delete(1)]), Vec::<String>::new());
    let pptx = editor.pptx();
    for gone in [FIRST, NOTES, LEGACY, MODERN] {
        assert!(!has(pptx, gone), "{gone}");
    }
    for kept in [NOTES_MASTER, AUTHORS, COMMENT_AUTHORS, LAYOUT, SECOND] {
        assert!(has(pptx, kept), "{kept}");
    }
    assert_eq!(slide_list(pptx), listed(&[("257", SECOND)]));
}

pub fn picture(id: u32, relationship: &str) -> String {
    format!(
        r#"<p:pic><p:nvPicPr><p:cNvPr id="{id}" name="Picture"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="{relationship}"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr/></p:pic>"#
    )
}

#[test]
fn a_shared_picture_goes_with_the_last_slide_that_shows_it() {
    let shows = slide_of(&picture(2, "rId2"));
    let mut pptx = deck(&[shows.clone(), shows]);
    for source in [FIRST, SECOND] {
        put(
            &mut pptx,
            source,
            (IMAGE, "image/png", RelationshipType::IMAGE),
            "png",
        );
    }
    let mut editor = valid(pptx);
    commit(&mut editor, &[delete(1)]);
    assert!(has(editor.pptx(), IMAGE));
    commit(&mut editor, &[delete(1)]);
    assert!(!has(editor.pptx(), IMAGE));
    assert!(!xml(editor.pptx(), PRESENTATION).contains("<p:sldId "));
    assert_eq!(editor.outline().unwrap(), []);
}

#[test]
fn a_deleted_slide_leaves_every_custom_show() {
    let mut pptx = deck(&[slide_of(""), slide_of("")]);
    let shown: Vec<String> = slides::all(&pptx)
        .unwrap()
        .iter()
        .map(|held| format!(r#"<p:sld r:id="{}"/>"#, held.relationship))
        .collect();
    rewrite(&mut pptx, PRESENTATION, |text| {
        text.replace(
            "</p:presentation>",
            &format!(
                r#"<p:custShowLst><p:custShow name="Short" id="0"><p:sldLst>{}</p:sldLst></p:custShow></p:custShowLst></p:presentation>"#,
                shown.concat()
            ),
        )
    });
    let mut editor = valid(pptx);
    commit(&mut editor, &[delete(2)]);
    let first = format!("<p:sldLst>{}</p:sldLst>", shown[0]);
    assert!(xml(editor.pptx(), PRESENTATION).contains(&first));
    commit(&mut editor, &[delete(1)]);
    assert!(xml(editor.pptx(), PRESENTATION).contains("<p:sldLst/>"));
}

/// The text `word` that jumps to the slide the relationship `id` names.
fn linked(id: &str) -> String {
    format!(
        r#"<a:r><a:rPr lang="en-US"><a:hlinkClick r:id="{id}" action="ppaction://hlinksldjump"/></a:rPr><a:t>word</a:t></a:r>"#
    )
}

#[test]
fn a_deleted_slide_takes_the_links_to_it_and_its_outline_entry() {
    let linked_shape = text_box(3, 9, "box").replace(
        r#"name="Shape 3"/>"#,
        r#"name="Shape 3"><a:hlinkClick r:id="rId2" action="ppaction://hlinksldjump"/></p:cNvPr>"#,
    );
    let text = shape(2, "", Some(0), &paragraph(&linked("rId2")));
    let mut pptx = deck(&[slide_of(&[text, linked_shape].concat()), slide_of("")]);
    relate(&mut pptx, FIRST, SECOND, RelationshipType::SLIDE);
    let view = "/ppt/viewProps.xml";
    let kind = (
        view,
        view_properties::CONTENT_TYPE,
        view_properties::RELATIONSHIP_TYPE,
    );
    let scale = r#"<p:cViewPr><p:scale><a:sx n="1" d="1"/><a:sy n="1" d="1"/></p:scale><p:origin x="0" y="0"/></p:cViewPr>"#;
    put(
        &mut pptx,
        PRESENTATION,
        kind,
        &format!(
            r#"<p:viewPr {NAMESPACES}><p:outlineViewPr>{scale}<p:sldLst><p:sld r:id="rId1"/></p:sldLst></p:outlineViewPr></p:viewPr>"#
        ),
    );
    relate(&mut pptx, view, SECOND, RelationshipType::SLIDE);
    let mut editor = valid(pptx);
    commit(&mut editor, &[delete(2)]);
    let written = xml(editor.pptx(), FIRST);
    assert!(!written.contains("hlinkClick"), "{written}");
    assert!(written.contains(r#"<a:r><a:rPr lang="en-US"/><a:t>word</a:t></a:r>"#));
    assert!(written.contains("<a:t>box</a:t>"));
    assert!(xml(editor.pptx(), view).contains("<p:sldLst/>"));
}

#[test]
fn a_slide_changed_and_then_deleted_is_not_among_the_changed() {
    let word = slide_of(&shape(2, "", Some(0), &paragraph(&run("word"))));
    let mut editor = editor(&[word.clone(), word]);
    let in_second =
        |offset| Position::new(on_slide(2, "/p:sp[1]/p:txBody[1]/a:p[1]/a:r[1]"), offset);
    let batch = [
        PresentationOperation::ReplaceText {
            end: in_second(4),
            start: in_second(0),
            text: "new".to_owned(),
        },
        delete(2),
    ];
    assert_eq!(commit(&mut editor, &batch), Vec::<String>::new());
    assert_eq!(titles(&editor), ["word"]);
}

/// A first slide with a picture, a video, a link to the second slide, a chart with its workbook,
/// notes, and comments.
fn furnished() -> Pptx {
    let chart_uri = "http://schemas.openxmlformats.org/drawingml/2006/chart";
    let chart_frame = frame(
        5,
        chart_uri,
        &format!(r#"<c:chart xmlns:c="{chart_uri}" r:id="rId6"/>"#),
    );
    let movie = picture(4, "rId2").replace(
        "<p:nvPr/>",
        r#"<p:nvPr><a:videoFile r:link="rId3"/><p:extLst><p:ext uri="{DAA4B4D4-6D71-4841-9C94-3DE7FCFB9230}"><p14:media xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" r:embed="rId4"/></p:ext></p:extLst></p:nvPr>"#,
    );
    let shapes = [
        shape(2, "", Some(0), &paragraph(&linked("rId5"))),
        picture(3, "rId2"),
        movie,
        chart_frame,
    ];
    let mut pptx = deck(&[slide_of(&shapes.concat()), slide_of("")]);
    let image = (IMAGE, "image/png", RelationshipType::IMAGE);
    put(&mut pptx, FIRST, image, "png");
    put(
        &mut pptx,
        FIRST,
        (MOVIE, "video/mp4", RelationshipType::VIDEO),
        "mp4",
    );
    let package = pptx.package_mut();
    package
        .relate(
            Some(&part(FIRST)),
            &part(MOVIE),
            "http://schemas.microsoft.com/office/2007/relationships/media",
        )
        .unwrap();
    relate(&mut pptx, FIRST, SECOND, RelationshipType::SLIDE);
    let plot = format!(
        r#"<c:chartSpace xmlns:c="{chart_uri}" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><c:chart><c:plotArea><c:layout/><c:pieChart><c:varyColors val="1"/></c:pieChart></c:plotArea></c:chart><c:externalData r:id="rId1"/></c:chartSpace>"#
    );
    put(
        &mut pptx,
        FIRST,
        (CHART, chart::CONTENT_TYPE, chart::RELATIONSHIP_TYPE),
        &plot,
    );
    put(
        &mut pptx,
        CHART,
        (
            WORKBOOK,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
            RelationshipType::PACKAGE,
        ),
        "workbook",
    );
    add_spoken(&mut pptx);
    add_comments(&mut pptx);
    pptx
}

#[test]
fn a_duplicate_has_its_own_copy_of_what_belongs_to_one_slide() {
    let mut editor = valid(furnished());
    let layout_of_plot = address(&format!(
        "{CHART} /c:chartSpace[1]/c:chart[1]/c:plotArea[1]/c:layout[1]"
    ));
    let word = |offset| Position::new(on_slide(1, "/p:sp[1]/p:txBody[1]/a:p[1]/a:r[1]"), offset);
    let batch = [
        PresentationOperation::from_json(&json!({
            "op": "replace",
            "target": layout_of_plot.to_string(),
            "json": {
                "name": "c:layout",
                "namespaces": {"c": "http://schemas.openxmlformats.org/drawingml/2006/chart"},
            },
        }))
        .unwrap(),
        PresentationOperation::ReplaceText {
            end: word(4),
            start: word(0),
            text: "new".to_owned(),
        },
        duplicate(1, 1),
    ];
    let changed = commit(&mut editor, &batch);
    assert_eq!(
        changed,
        [
            layout_of_plot.to_string(),
            format!("{PRESENTATION} /p:presentation[1]/p:sldIdLst[1]/p:sldId[2]"),
            word(0).run.to_string(),
            format!("{THIRD} /p:sld[1]"),
        ]
    );
    let pptx = editor.pptx();
    assert_eq!(
        slide_list(pptx),
        listed(&[("256", FIRST), ("258", THIRD), ("257", SECOND)])
    );
    let own_chart = "/ppt/charts/chart2.xml";
    let own_notes = "/ppt/notesSlides/notesSlide2.xml";
    let own_workbook = "/ppt/embeddings/Microsoft_Excel_Sheet1.xlsx";
    let expected: Vec<(String, String, String)> = relationships(pptx, FIRST)
        .into_iter()
        .filter(|(_, kind, _)| kind != "comments")
        .map(|(id, kind, target)| {
            let carried = match target.as_str() {
                CHART => own_chart.to_owned(),
                NOTES => own_notes.to_owned(),
                _ => target,
            };
            (id, kind, carried)
        })
        .collect();
    assert_eq!(expected.len(), 7);
    assert_eq!(relationships(pptx, THIRD), expected);
    assert_eq!(targets(pptx, own_chart, "package"), [own_workbook]);
    assert_eq!(
        pptx.package().part_bytes(&part(own_workbook)).unwrap(),
        b"workbook"
    );
    assert_eq!(xml(pptx, own_chart), xml(pptx, CHART));
    assert_eq!(targets(pptx, own_notes, "slide"), [THIRD]);
    assert_eq!(targets(pptx, own_notes, "notesMaster"), [NOTES_MASTER]);
    assert_eq!(targets(pptx, NOTES, "slide"), [FIRST]);
    let written = xml(pptx, THIRD);
    assert!(written.contains("<a:t>new</a:t>"));
    assert!(!written.contains("commentRel"));
    assert!(!written.contains("</p:cSld><p:extLst>"));
}

#[test]
fn a_copied_part_keeps_the_encoded_character_its_name_ends_with() {
    let mut pptx = deck(&[slide_of("")]);
    let kind = RelationshipType::PACKAGE;
    let content_type = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
    for name in ["/ppt/embeddings/%C3%A1.xlsx", "/ppt/embeddings/Book7.xlsx"] {
        put(&mut pptx, FIRST, (name, content_type, kind), "workbook");
    }
    let mut editor = valid(pptx);
    commit(&mut editor, &[duplicate(1, 1)]);
    assert_eq!(
        targets(editor.pptx(), SECOND, "package"),
        ["/ppt/embeddings/%C3%A11.xlsx", "/ppt/embeddings/Book1.xlsx"]
    );
}

#[test]
fn deleting_a_duplicate_leaves_its_source_as_it_was() {
    let mut editor = valid(furnished());
    let before = editor.pptx().package().part_names().unwrap();
    commit(&mut editor, &[duplicate(1, 0), delete(1)]);
    assert_eq!(editor.pptx().package().part_names().unwrap(), before);
    assert_eq!(
        slide_list(editor.pptx()),
        listed(&[("256", FIRST), ("257", SECOND)])
    );
}

#[test]
fn slide_operations_follow_the_numbers_the_ones_before_left() {
    let texts = ["one", "two", "three"].map(|text| slide_of(&text_box(2, 0, text)));
    let mut editor = valid(with_layout(&texts));
    let batch = [
        new_slide("Title and Content", 3),
        duplicate(2, 2),
        move_slide(5, 1),
        delete(2),
    ];
    commit(&mut editor, &batch);
    assert_eq!(titles(&editor), ["", "two", "two", "three"]);
}

#[test]
fn an_editor_with_no_converter_refuses_a_picture() {
    let mut editor = one_paragraph(&run("word"));
    let picture = |size| PresentationOperation::AddPicture {
        at: None,
        picture: "chart.png".to_owned(),
        size,
        slide: 1,
    };
    assert!(matches!(
        refusal(&mut editor, picture(None)),
        EditError::NoMarkdown
    ));
    for size in [(0, 5), (5, -1)] {
        let error = refusal(&mut editor, picture(Some(size)));
        assert!(matches!(error, EditError::Batch(_)));
    }
}

#[test]
fn slide_operations_read_from_json() {
    let value = json!([
        {"op": "add_slide", "layout": "Blank", "after": 0_u32},
        {"op": "duplicate_slide", "slide": 2_u32, "after": 1_u32},
        {"op": "move_slide", "slide": 3_u32, "to": 1_u32},
        {"op": "delete_slide", "slide": 2_u32},
        {"op": "add_picture", "slide": 1_u32, "picture": "a.png"},
        {"op": "add_picture", "slide": 1_u32, "picture": "a.png", "at": [-1_i32, 2_i32], "size": [3_i32, 4_i32]},
    ]);
    let picture = |at, size| PresentationOperation::AddPicture {
        at,
        picture: "a.png".to_owned(),
        size,
        slide: 1,
    };
    assert_eq!(
        PresentationOperation::batch_from_json(&value).unwrap(),
        [
            new_slide("Blank", 0),
            duplicate(2, 1),
            move_slide(3, 1),
            delete(2),
            picture(None, None),
            picture(Some((-1, 2)), Some((3, 4))),
        ]
    );
    for refused in [
        json!({"op": "add_slide", "layout": "Blank"}),
        json!({"op": "move_slide", "slide": 1_u32}),
        json!({"op": "add_picture", "slide": 1_u32, "picture": "a.png", "at": [1_i32]}),
        json!({"op": "add_picture", "slide": 1_u32, "picture": "a.png", "size": "large"}),
    ] {
        let error = PresentationOperation::from_json(&refused).unwrap_err();
        assert!(matches!(error, EditError::Batch(_)), "{refused}");
    }
}
