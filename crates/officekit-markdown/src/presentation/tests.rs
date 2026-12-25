use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use core::future;
use std::io;
use std::path::Path;

use officekit::edit::{
    AddedPicture, Address, Applied, EditError, Form, Page, PresentationEditor,
    PresentationMarkdown, PresentationOperation, Refused, SlideRef,
};
use officekit::parts::kinds::PresentationKind;
use officekit::parts::{slide, slide_layout};
use officekit::pptx::Pptx;
use officekit::validation::validator::Validator;
use officekit_xml::name::OfficeVersion;
use officekit_xml::packaging::package::OpenOptions;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelationshipType, Target};
use officekit_xml::ready::ready_now;
use os_shim::mock::MemorySystem;

use super::PresentationText;
use crate::{DiagramRenderer, FetchError, PictureFetcher, RenderError};

/// The properties of the first paragraph of the text box the sample markdown goes into.
const BOX_PROPERTIES: &str =
    r#"<a:pPr><a:spcAft><a:spcPts val="1000"/></a:spcAft><a:defRPr sz="2200"/></a:pPr>"#;

const LAYOUT: &str = "/ppt/slideLayouts/slideLayout1.xml";

const MASTER: &str = "/ppt/slideMasters/slideMaster1.xml";

const NAMESPACES: &str = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main""#;

const NOTES: &str = "/ppt/notesSlides/notesSlide1.xml";

const PRESENTATION: &str = "/ppt/presentation.xml";

const SAMPLE: &str = "Tonight\n\n- Plans\n  - Round **one**\n\nThen\n\n3. Third\n4. Fourth";

const SLIDE: &str = "/ppt/slides/slide1.xml";

const STRICT_DRAWING: &str = "http://purl.oclc.org/ooxml/drawingml/main";

const STRICT_PRESENTATION: &str = "http://purl.oclc.org/ooxml/presentationml/main";

/// Markdown with one paragraph of each form the Strict tests write.
const STRICT_SAMPLE: &str =
    "Plan for **2027**\n\n- One\n  - Two\n\n1. Three\n\n[site](https://example.com)";

/// A master's text styles, each with indents of its own.
const STYLES: &str = r#"<p:txStyles><p:titleStyle><a:lvl1pPr marL="11" indent="-11"><a:buNone/></a:lvl1pPr></p:titleStyle><p:bodyStyle><a:lvl1pPr marL="342900" indent="-342900"><a:buChar char="&#8226;"/></a:lvl1pPr><a:lvl2pPr marL="742950" indent="-285750"><a:buChar char="&#8211;"/></a:lvl2pPr></p:bodyStyle><p:otherStyle><a:lvl1pPr marL="22" indent="-22"/><a:lvl2pPr marL="33" indent="-33"/></p:otherStyle></p:txStyles>"#;

const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20"/></svg>"#;

const TREE_PROPERTIES: &str =
    r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>"#;

struct Drawn;

struct Fetched;

impl DiagramRenderer for Drawn {
    fn render(
        &self,
        _: &str,
        source: &str,
    ) -> impl Future<Output = Result<Vec<u8>, RenderError>> + Send {
        assert_eq!(source, "graph TD\nA-->B");
        future::ready(Ok(SVG.as_bytes().to_vec()))
    }
}

impl PictureFetcher for Fetched {
    fn fetch(&self, _: &str) -> impl Future<Output = Result<Vec<u8>, FetchError>> + Send {
        future::ready(Ok(png(3, 2)))
    }
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    let pixels = alloc::vec![255; usize::try_from(width * height).unwrap()];
    writer.write_image_data(&pixels).unwrap();
    writer.finish().unwrap();
    bytes
}

fn part(name: &str) -> PartName {
    PartName::new(name).unwrap()
}

fn xml(pptx: &Pptx, name: &str) -> String {
    String::from_utf8(pptx.package().part_bytes(&part(name)).unwrap()).unwrap()
}

/// Replace `from` with `to` in the part `name`.
fn rewrite(pptx: &mut Pptx, name: &str, from: &str, to: &str) {
    let before = xml(pptx, name);
    assert!(before.contains(from), "{before}");
    let content_type = pptx.package().content_type(&part(name)).unwrap().to_owned();
    pptx.package_mut()
        .set_part_bytes(
            &part(name),
            &content_type,
            before.replace(from, to).as_bytes(),
        )
        .unwrap();
}

/// Declare `DrawingML` in the part `name`, whose root starts with `root`.
fn declare(pptx: &mut Pptx, name: &str, root: &str) {
    if !xml(pptx, name).contains("xmlns:a=") {
        let declared =
            format!(r#"{root} xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main""#);
        rewrite(pptx, name, root, &declared);
    }
}

/// A `p:sp` with the `p:ph` `placeholder` at `y`, holding `paragraphs`.
fn shape(id: u32, placeholder: &str, y: u32, paragraphs: &str) -> String {
    format!(
        r#"<p:sp><p:nvSpPr><p:cNvPr id="{id}" name="Shape {id}"/><p:cNvSpPr/><p:nvPr>{placeholder}</p:nvPr></p:nvSpPr><p:spPr><a:xfrm><a:off x="0" y="{y}"/><a:ext cx="100" cy="100"/></a:xfrm></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/>{paragraphs}</p:txBody></p:sp>"#
    )
}

fn text(content: &str) -> String {
    format!("<a:p><a:r><a:t>{content}</a:t></a:r></a:p>")
}

fn picture(id: u32, y: u32, relationship: &str) -> String {
    format!(
        r#"<p:pic><p:nvPicPr><p:cNvPr id="{id}" name="Picture" descr="A dot"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="{relationship}"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x="0" y="{y}"/><a:ext cx="100" cy="100"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#
    )
}

/// A presentation whose master gives `styles`, with one slide for each of `slides`, its shapes.
fn deck(styles: &str, slides: &[&str]) -> Pptx {
    let mut pptx = Pptx::new(PresentationKind::Presentation).unwrap();
    let mut entries = String::new();
    for ((number, id), shapes) in (1_u32..).zip(256_u32..).zip(slides) {
        let name = part(&format!("/ppt/slides/slide{number}.xml"));
        let content = format!(
            "<p:sld {NAMESPACES}><p:cSld><p:spTree>{TREE_PROPERTIES}{shapes}</p:spTree></p:cSld></p:sld>"
        );
        let package = pptx.package_mut();
        package
            .set_part_bytes(&name, slide::CONTENT_TYPE, content.as_bytes())
            .unwrap();
        package
            .relate(
                Some(&name),
                &part(LAYOUT),
                slide_layout::RELATIONSHIP_TYPE.transitional,
            )
            .unwrap();
        let relationship = package
            .relate(
                Some(&part(PRESENTATION)),
                &name,
                slide::RELATIONSHIP_TYPE.transitional,
            )
            .unwrap();
        entries = format!(r#"{entries}<p:sldId id="{id}" r:id="{relationship}"/>"#);
    }
    let list = format!("<p:sldIdLst>{entries}</p:sldIdLst><p:sldSz");
    rewrite(&mut pptx, PRESENTATION, "<p:sldSz", &list);
    let ending = format!("{styles}</p:sldMaster>");
    rewrite(&mut pptx, MASTER, "</p:sldMaster>", &ending);
    declare(&mut pptx, MASTER, "<p:sldMaster");
    pptx
}

/// `pptx` saved in the Strict class and opened again.
fn strict(pptx: &Pptx) -> Pptx {
    Pptx::from_bytes(pptx.to_bytes_strict().unwrap(), OpenOptions::default()).unwrap()
}

fn open(pptx: Pptx) -> PresentationEditor<PresentationText> {
    let editor = PresentationEditor::open(pptx, Validator::new(OfficeVersion::Microsoft365), false)
        .with_markdown(PresentationText::new());
    assert_eq!(editor.findings(), []);
    editor
}

/// The editor over one slide that holds `shapes`, under a master that gives `styles`.
fn editor(styles: &str, shapes: &str) -> PresentationEditor<PresentationText> {
    open(deck(styles, &[shapes]))
}

fn set_text(markdown: &str) -> PresentationOperation {
    let shape = "/p:sld[1]/p:cSld[1]/p:spTree[1]/p:sp[1]";
    PresentationOperation::SetText {
        markdown: markdown.to_owned(),
        shape: Address::parse(&format!("{SLIDE} {shape}")).unwrap(),
    }
}

fn set_notes(slide: u32, markdown: &str) -> PresentationOperation {
    PresentationOperation::SetNotes {
        markdown: markdown.to_owned(),
        slide,
    }
}

fn apply<M>(
    editor: &mut PresentationEditor<M>,
    operation: PresentationOperation,
) -> Result<Applied, Box<Refused>>
where
    M: PresentationMarkdown,
{
    ready_now(editor.apply(&MemorySystem::new(), &[operation], false))
}

/// The paragraphs of the first text body of the part `name` that holds any, one string each.
fn paragraphs<M>(editor: &PresentationEditor<M>, name: &str) -> Vec<String>
where
    M: PresentationMarkdown,
{
    let written = xml(editor.pptx(), name);
    let (_, rest) = written.split_once("<a:lstStyle/>").unwrap();
    let (body, _) = rest.split_once("</p:txBody>").unwrap();
    body.split_inclusive("</a:p>").map(str::to_owned).collect()
}

/// The paragraphs of the one shape, of `placeholder` and `before`, once its text is `markdown`.
fn written(styles: &str, placeholder: &str, before: &str, markdown: &str) -> Vec<String> {
    let mut editor = editor(styles, &shape(2, placeholder, 0, before));
    let applied = apply(&mut editor, set_text(markdown)).unwrap();
    assert_eq!(
        applied.changed.first().map(ToString::to_string),
        Some(format!("{SLIDE} /p:sld[1]/p:cSld[1]/p:spTree[1]/p:sp[1]"))
    );
    assert_eq!(editor.findings(), []);
    paragraphs(&editor, SLIDE)
}

/// The message `operation` is refused with, the slide left as it was.
fn refusal<M>(editor: &mut PresentationEditor<M>, operation: PresentationOperation) -> String
where
    M: PresentationMarkdown,
{
    let before = editor.pptx().package().to_bytes().unwrap();
    let (_, error) = apply(editor, operation).unwrap_err().operation.unwrap();
    assert_eq!(editor.pptx().package().to_bytes().unwrap(), before);
    error.to_string()
}

fn read<M>(editor: &PresentationEditor<M>) -> Vec<String>
where
    M: PresentationMarkdown,
{
    editor
        .read(SlideRef::Number(1), Form::Markdown, Page::new(0, 1))
        .unwrap()
        .blocks
        .into_iter()
        .map(|(_, content)| content)
        .collect()
}

/// `pPr` of `attributes`, with the bullet `bullet` between the sample text box's own properties.
fn sample(attributes: &str, bullet: &str, runs: &str) -> String {
    format!(
        r#"<a:p><a:pPr{attributes}><a:spcAft><a:spcPts val="1000"/></a:spcAft>{bullet}<a:defRPr sz="2200"/></a:pPr>{runs}</a:p>"#
    )
}

#[test]
fn markdown_in_a_text_box_writes_its_bullets_and_keeps_the_formatting() {
    let before = format!("<a:p>{BOX_PROPERTIES}<a:r><a:t>Old</a:t></a:r></a:p>");
    let run = |content: &str| format!("<a:r><a:t>{content}</a:t></a:r>");
    let top = r#" marL="342900" lvl="0" indent="-342900""#;
    let bullet = "<a:buChar char=\"\u{2022}\"/>";
    let number = r#"<a:buAutoNum type="arabicPeriod" startAt="3"/>"#;
    let round = format!("{}<a:r><a:rPr b=\"1\"/><a:t>one</a:t></a:r>", run("Round "));
    assert_eq!(
        written(STYLES, "", &before, SAMPLE),
        [
            sample("", "<a:buNone/>", &run("Tonight")),
            sample(top, bullet, &run("Plans")),
            sample(r#" marL="742950" lvl="1" indent="-285750""#, bullet, &round),
            sample("", "<a:buNone/>", &run("Then")),
            sample(top, number, &run("Third")),
            sample(top, number, &run("Fourth")),
        ]
    );
}

#[test]
fn a_body_placeholder_gives_its_own_bullets_and_no_numbers() {
    let body = r#"<p:ph idx="1"/>"#;
    assert_eq!(
        written(STYLES, body, &text("Old"), "- a\n  - b"),
        [
            r#"<a:p><a:pPr lvl="0"/><a:r><a:t>a</a:t></a:r></a:p>"#,
            r#"<a:p><a:pPr lvl="1"/><a:r><a:t>b</a:t></a:r></a:p>"#,
        ]
    );
    assert_eq!(
        written(STYLES, body, &text("Old"), "Intro\n\n1. One"),
        [
            r#"<a:p><a:pPr marL="0" indent="0"><a:buNone/></a:pPr><a:r><a:t>Intro</a:t></a:r></a:p>"#,
            r#"<a:p><a:pPr marL="342900" lvl="0" indent="-342900"><a:buAutoNum type="arabicPeriod"/></a:pPr><a:r><a:t>One</a:t></a:r></a:p>"#,
        ]
    );
}

#[test]
fn the_layout_and_the_master_placeholders_say_whether_there_is_a_bullet() {
    let mut pptx = deck(STYLES, &[&shape(2, r#"<p:ph idx="7"/>"#, 0, &text("Old"))]);
    let of_layout = shape(2, r#"<p:ph type="body" idx="7"/>"#, 0, &text("Text")).replace(
        "<a:lstStyle/>",
        "<a:lstStyle><a:lvl1pPr><a:buNone/></a:lvl1pPr></a:lstStyle>",
    );
    let ending = format!("{of_layout}</p:spTree>");
    rewrite(&mut pptx, LAYOUT, "</p:spTree>", &ending);
    declare(&mut pptx, LAYOUT, "<p:sldLayout");
    let mut editor = open(pptx);
    apply(&mut editor, set_text("- a\n  - b")).unwrap();
    let found = paragraphs(&editor, SLIDE);
    assert!(found[0].contains("<a:buChar"), "{found:?}");
    assert!(found[1].contains(r#"<a:pPr lvl="1"/>"#), "{found:?}");
}

#[test]
fn the_indents_come_from_the_body_style_of_the_slide_master() {
    let place = |found: &[String]| -> Vec<String> {
        found
            .iter()
            .map(|paragraph| {
                let (_, rest) = paragraph.split_once("<a:pPr ").unwrap();
                rest.split_once('>').unwrap().0.to_owned()
            })
            .collect()
    };
    let list = "- a\n  - b";
    let of_body = [
        r#"marL="342900" lvl="0" indent="-342900""#,
        r#"marL="742950" lvl="1" indent="-285750""#,
    ];
    let title = written(STYLES, r#"<p:ph type="title"/>"#, &text("Old"), list);
    assert_eq!(place(&title), of_body);
    let mut editor = editor(STYLES, "");
    apply(&mut editor, set_notes(1, list)).unwrap();
    assert_eq!(place(&paragraphs(&editor, NOTES)), of_body);
    let fallback = [
        r#"marL="342900" lvl="0" indent="-342900""#,
        r#"marL="800100" lvl="1" indent="-342900""#,
    ];
    assert_eq!(place(&written("", "", &text("Old"), list)), fallback);
    let partial = r#"<p:txStyles><p:bodyStyle><a:lvl1pPr marL="100" indent="-100"/><a:lvl2pPr marL="200"/></p:bodyStyle></p:txStyles>"#;
    assert_eq!(
        place(&written(partial, "", &text("Old"), list)),
        [r#"marL="100" lvl="0" indent="-100""#, fallback[1]]
    );
}

#[test]
fn what_a_shape_has_no_form_for_is_refused_by_name() {
    let mut editor = editor("", &shape(2, "", 0, &text("Old")));
    for (markdown, name) in [
        ("# Title", "a heading"),
        ("| a |\n|---|\n| b |", "a table"),
        ("```\ncode\n```", "a code block"),
        ("> quoted", "a block quote"),
        ("a\n\n***\n\nb", "a thematic break"),
        ("<div>\nx\n</div>", "an HTML block"),
        ("- a\n\n  > quoted", "a block quote"),
    ] {
        for operation in [set_text(markdown), set_notes(1, markdown)] {
            let error = refusal(&mut editor, operation);
            assert!(error.contains(name), "{markdown}: {error}");
        }
    }
}

#[test]
fn a_later_paragraph_of_an_item_keeps_its_level_and_shows_no_bullet() {
    assert_eq!(
        written(STYLES, "", &text("Old"), "- a\n\n  second `code`")[1],
        r#"<a:p><a:pPr marL="342900" lvl="0" indent="0"><a:buNone/></a:pPr><a:r><a:t>second code</a:t></a:r></a:p>"#
    );
}

#[test]
fn every_run_takes_the_first_runs_formatting_but_not_its_link() {
    let mut pptx = deck(
        "",
        &[&shape(
            2,
            "",
            0,
            r#"<a:p><a:r><a:rPr sz="2400" b="1"><a:hlinkClick r:id="rId9"/><a:rtl/></a:rPr><a:t>Old</a:t></a:r></a:p>"#,
        )],
    );
    pptx.package_mut()
        .add_relationship(
            Some(&part(SLIDE)),
            "rId9",
            &Target::External("https://old.example".to_owned()),
            RelationshipType::HYPERLINK.transitional,
        )
        .unwrap();
    let mut editor = open(pptx);
    apply(
        &mut editor,
        set_text("one *two*\\\nthree [site](https://example.com \"Tip\")"),
    )
    .unwrap();
    let id = editor
        .pptx()
        .package()
        .related(Some(&part(SLIDE)))
        .unwrap()
        .into_iter()
        .find(|related| related.target == Target::External("https://example.com".to_owned()))
        .unwrap()
        .id;
    let own = r#"<a:rPr sz="2400" b="1"><a:rtl/></a:rPr>"#;
    assert_eq!(
        paragraphs(&editor, SLIDE),
        [format!(
            r#"<a:p><a:pPr><a:buNone/></a:pPr><a:r>{own}<a:t>one </a:t></a:r><a:r><a:rPr sz="2400" b="1" i="1"><a:rtl/></a:rPr><a:t>two</a:t></a:r><a:br>{own}</a:br><a:r>{own}<a:t>three </a:t></a:r><a:r><a:rPr sz="2400" b="1"><a:hlinkClick r:id="{id}" tooltip="Tip"/><a:rtl/></a:rPr><a:t>site</a:t></a:r></a:p>"#
        )]
    );
    assert_eq!(editor.findings(), []);
}

#[test]
fn an_old_bullet_is_replaced() {
    let before = r#"<a:p><a:pPr><a:buFont typeface="Arial"/><a:buAutoNum type="arabicPeriod"/></a:pPr><a:r><a:t>Old</a:t></a:r></a:p>"#;
    let properties = r#"<a:pPr><a:buFont typeface="Arial"/><a:buNone/></a:pPr>"#;
    let found = written("", "", before, "a\n\nb");
    assert_eq!(found.len(), 2);
    for paragraph in found {
        assert!(paragraph.contains(properties), "{paragraph}");
    }
}

#[test]
fn empty_markdown_leaves_one_empty_paragraph() {
    assert_eq!(written("", "", &text("Old"), ""), ["<a:p/>"]);
}

#[test]
fn lines_join_with_a_space_and_a_link_across_two_is_one() {
    let found = written("", "", &text("Old"), "a\nb [c\nd](https://example.com) e");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].matches("hlinkClick").count(), 1, "{found:?}");
    assert!(found[0].contains("<a:t>a b </a:t>"), "{found:?}");
    assert!(found[0].contains("<a:t>c d</a:t>"), "{found:?}");
}

#[test]
fn a_shape_with_no_text_body_gets_one() {
    let bare = shape(2, "", 0, "").replace("<p:txBody><a:bodyPr/><a:lstStyle/></p:txBody>", "");
    let mut editor = editor("", &bare);
    apply(&mut editor, set_text("new")).unwrap();
    assert_eq!(
        paragraphs(&editor, SLIDE),
        ["<a:p><a:pPr><a:buNone/></a:pPr><a:r><a:t>new</a:t></a:r></a:p>"]
    );
}

#[test]
fn a_picture_or_a_diagram_in_text_is_refused_and_add_picture_named() {
    let mut editor = editor("", &shape(2, "", 0, &text("Old")));
    for markdown in [
        "![x](a.png)",
        "[![x](a.png)](https://example.com)",
        "```mermaid\ngraph TD\n```",
    ] {
        for operation in [set_text(markdown), set_notes(1, markdown)] {
            let error = refusal(&mut editor, operation);
            assert!(error.contains("`add_picture`"), "{error}");
        }
    }
}

#[test]
fn notes_set_twice_keep_one_notes_slide_and_the_second_text() {
    let mut editor = editor("", "");
    apply(&mut editor, set_notes(1, "First")).unwrap();
    let before = xml(editor.pptx(), NOTES);
    let applied = apply(&mut editor, set_notes(1, "Second")).unwrap();
    assert_eq!(
        applied.changed.first().map(ToString::to_string),
        Some(format!("{NOTES} /p:notes[1]/p:cSld[1]/p:spTree[1]/p:sp[2]"))
    );
    assert_eq!(xml(editor.pptx(), NOTES), before.replace("First", "Second"));
    let second = part("/ppt/notesSlides/notesSlide2.xml");
    assert!(!editor.pptx().package().contains(&second));
}

/// The parts `source` relates with `kind`.
fn targets(pptx: &Pptx, source: &str, kind: &RelationshipType) -> Vec<String> {
    pptx.package()
        .related_by_type(Some(&part(source)), kind)
        .unwrap()
        .into_iter()
        .filter_map(|related| match related.target {
            Target::Part(name) => Some(name.as_str().to_owned()),
            Target::External(_) | _ => None,
        })
        .collect()
}

#[test]
fn notes_on_a_new_presentation_add_the_notes_master_once() {
    let master = "/ppt/notesMasters/notesMaster1.xml";
    let mut pptx = deck("", &["", ""]);
    rewrite(
        &mut pptx,
        PRESENTATION,
        r#"<p:notesSz cx="6858000" cy="9144000"/>"#,
        r#"<p:notesSz cx="13716000" cy="4572000"/>"#,
    );
    pptx.package_mut()
        .add_relationship(
            Some(&part("/ppt/theme/theme1.xml")),
            "rId7",
            &Target::External("https://example.com/a.png".to_owned()),
            RelationshipType::IMAGE.transitional,
        )
        .unwrap();
    let mut editor = open(pptx);
    apply(&mut editor, set_notes(1, "One")).unwrap();
    apply(&mut editor, set_notes(2, "Two")).unwrap();
    assert_eq!(editor.findings(), []);
    let result = editor.pptx();
    let presentation = xml(result, PRESENTATION);
    assert!(
        presentation.contains("</p:sldMasterIdLst><p:notesMasterIdLst><p:notesMasterId r:id="),
        "{presentation}"
    );
    let notes_master = RelationshipType::NOTES_MASTER;
    assert_eq!(targets(result, PRESENTATION, &notes_master), [master]);
    let theme = "/ppt/theme/theme2.xml";
    assert_eq!(targets(result, master, &RelationshipType::THEME), [theme]);
    assert_eq!(xml(result, theme), xml(result, "/ppt/theme/theme1.xml"));
    let copied = result.package().related(Some(&part(theme))).unwrap();
    assert_eq!(copied[0].id, "rId7");
    for number in [1_u32, 2] {
        let slide = format!("/ppt/slides/slide{number}.xml");
        let notes = format!("/ppt/notesSlides/notesSlide{number}.xml");
        let notes_slide = RelationshipType::NOTES_SLIDE;
        assert_eq!(targets(result, &slide, &notes_slide), [notes.as_str()]);
        assert_eq!(targets(result, &notes, &RelationshipType::SLIDE), [slide]);
        assert_eq!(targets(result, &notes, &notes_master), [master]);
        assert!(xml(result, &notes).contains(&format!("<a:t>{number}</a:t></a:fld>")));
    }
    let placed = xml(result, master);
    assert!(
        placed.contains(r#"<a:off x="1371600" y="571500"/><a:ext cx="10972800" cy="1543050"/>"#),
        "{placed}"
    );
}

#[test]
fn notes_with_no_body_placeholder_get_one() {
    let mut editor = editor("", "");
    apply(&mut editor, set_notes(1, "First")).unwrap();
    let mut pptx = editor.into_pptx();
    rewrite(&mut pptx, NOTES, r#"<p:ph type="body" idx="1"/>"#, "");
    let mut again = open(pptx);
    apply(&mut again, set_notes(1, "Second")).unwrap();
    assert_eq!(again.findings(), []);
    assert_eq!(read(&again), ["## Notes\n\nSecond"]);
}

#[test]
fn notes_on_a_presentation_with_a_broken_list_of_children_are_refused() {
    let mut pptx = deck("", &[""]);
    rewrite(
        &mut pptx,
        PRESENTATION,
        "</p:presentation>",
        "<p:bogus/></p:presentation>",
    );
    let mut editor =
        PresentationEditor::open(pptx, Validator::new(OfficeVersion::Microsoft365), false)
            .with_markdown(PresentationText::new());
    let held = editor.findings().to_vec();
    assert_eq!(held.len(), 1);
    let refused = apply(&mut editor, set_notes(1, "Notes")).unwrap_err();
    assert_eq!(refused.findings.len(), 1);
    assert_eq!(refused.findings[0].key, held[0].key);
}

#[test]
fn a_slide_reads_in_reading_order_with_its_title_and_its_notes() {
    let table = r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="4" name="Table"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr><p:xfrm><a:off x="0" y="200"/><a:ext cx="100" cy="100"/></p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/table"><a:tbl><a:tblGrid><a:gridCol w="50"/><a:gridCol w="50"/></a:tblGrid><a:tr h="50"><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>A</a:t></a:r></a:p></a:txBody></a:tc><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>B</a:t></a:r></a:p></a:txBody></a:tc></a:tr><a:tr h="50"><a:tc><a:txBody><a:bodyPr/><a:p><a:r><a:t>1</a:t></a:r></a:p></a:txBody></a:tc><a:tc><a:txBody><a:bodyPr/><a:p/></a:txBody></a:tc></a:tr></a:tbl></a:graphicData></a:graphic></p:graphicFrame>"#;
    let title = r#"<a:p><a:r><a:rPr b="1"/><a:t>The</a:t></a:r><a:br/><a:r><a:t>title</a:t></a:r></a:p><a:p><a:r><a:t>#</a:t></a:r></a:p>"#;
    let shapes = [
        shape(2, "", 900, &text("Footer")),
        shape(3, "", 100, title),
        table.to_owned(),
        picture(5, 300, "rId2"),
        shape(6, "", 0, "<a:p/>"),
    ]
    .concat();
    let mut pptx = deck("", &[&shapes]);
    let (_, id) = pptx
        .package_mut()
        .add_part(
            Some(&part(SLIDE)),
            RelationshipType::IMAGE.transitional,
            "image/png",
            "/ppt/media/image{}.png",
            &png(1, 1),
        )
        .unwrap();
    assert_eq!(id, "rId2");
    let mut editor = open(pptx);
    apply(&mut editor, set_notes(1, "- Say\n- this")).unwrap();
    let found = read(&editor);
    assert_eq!(found.len(), 5, "{found:?}");
    assert_eq!(found[0], "# The title \\#");
    assert_eq!(found[1], "| A   | B   |\n| --- | --- |\n| 1   |     |");
    assert!(
        found[2].starts_with("![A dot](data:image/png;base64,"),
        "{}",
        found[2]
    );
    assert_eq!(found[3], "Footer");
    assert_eq!(found[4], "## Notes\n\n- Say\n- this");
}

#[test]
fn text_that_looks_like_markdown_reads_back_as_text() {
    let looks = ["1.  Encuadre", "- dash", "# hash", "a * b * c", "+ plus"];
    let content: String = looks.iter().map(|line| text(line)).collect();
    let shapes = [shape(2, "", 100, &content), shape(3, "", 0, &text("Title"))].concat();
    let mut editor = editor("", &shapes);
    let markdown = read(&editor).remove(1);
    apply(&mut editor, set_text(&markdown)).unwrap();
    let expected: Vec<String> = looks
        .iter()
        .map(|line| format!("<a:p><a:pPr><a:buNone/></a:pPr><a:r><a:t>{line}</a:t></a:r></a:p>"))
        .collect();
    assert_eq!(paragraphs(&editor, SLIDE), expected, "{markdown}");
}

#[test]
fn lists_read_back_as_they_were_written() {
    let title = shape(3, r#"<p:ph type="title"/>"#, 0, &text("Title"));
    let list =
        "- a\n  - b\n- c\n\nText with **bold** and [a link](https://example.com)\n\n3. d\n4. e";
    for (placeholder, markdown) in [
        ("", list),
        (r#"<p:ph idx="1"/>"#, "- a\n  - b\n- c"),
        ("", "- - deep\n- top"),
    ] {
        let shapes = [shape(2, placeholder, 100, &text("Old")), title.clone()].concat();
        let mut editor = editor(STYLES, &shapes);
        apply(&mut editor, set_text(markdown)).unwrap();
        assert_eq!(read(&editor), ["# Title", markdown]);
    }
}

/// What `converter` adds to one slide for the picture `source`, and the presentation it is in.
fn added<M>(converter: &M, source: &str) -> (Result<AddedPicture, EditError>, Pptx)
where
    M: PresentationMarkdown,
{
    let mut system = MemorySystem::new().with_dir("/deck").unwrap();
    let mut broken = png(4, 4);
    broken.truncate(12);
    for (name, bytes) in [
        ("wide.png", png(400, 200)),
        ("drawing.svg", SVG.as_bytes().to_vec()),
        ("text.png", b"no picture".to_vec()),
        ("cut.png", broken),
    ] {
        system = system
            .with_file(Path::new("/deck").join(name), &bytes)
            .unwrap();
    }
    let mut pptx = deck("", &[""]);
    let name = part(SLIDE);
    let picture = ready_now(async {
        Ok::<_, io::Error>(converter.picture(&system, &mut pptx, &name, source).await)
    })
    .unwrap();
    (picture, pptx)
}

fn images(pptx: &Pptx) -> Vec<String> {
    targets(pptx, SLIDE, &RelationshipType::IMAGE)
}

#[test]
fn a_picture_is_stored_in_the_media_folder_and_related_from_the_slide() {
    let converter = PresentationText::new().with_folder(Path::new("/deck"));
    let (wide_result, pptx) = added(&converter, "wide.png");
    let wide = wide_result.unwrap();
    assert_eq!((wide.width, wide.height, wide.svg), (400, 200, None));
    assert_eq!(images(&pptx), ["/ppt/media/image1.png"]);
    let (drawing_result, with_svg) = added(&converter, "drawing.svg");
    let drawing = drawing_result.unwrap();
    assert_eq!((drawing.width, drawing.height), (40, 20));
    assert!(drawing.svg.is_some_and(|id| id != drawing.relationship));
    let stored = images(&with_svg);
    assert_eq!(stored, ["/ppt/media/image1.png", "/ppt/media/image1.svg"]);
}

#[test]
fn a_picture_that_cannot_be_had_is_refused() {
    let converter = PresentationText::new().with_folder(Path::new("/deck"));
    for source in [
        "https://example.com/a.png",
        "```mermaid\ngraph TD\nA-->B\n```",
        "absent.png",
        "text.png",
        "cut.png",
    ] {
        let error = added(&converter, source).0.unwrap_err();
        assert!(matches!(error, EditError::Markdown(_)), "{source}: {error}");
    }
}

#[test]
fn a_web_picture_is_fetched_and_a_diagram_drawn() {
    let converter = PresentationText::new()
        .with_fetcher(Fetched)
        .with_renderer(Drawn);
    let (web_result, _) = added(&converter, "https://example.com/a.png");
    let web = web_result.unwrap();
    assert_eq!((web.width, web.height), (3, 2));
    let (diagram_result, pptx) = added(&converter, "```mermaid\ngraph TD\nA-->B\n```");
    let diagram = diagram_result.unwrap();
    assert_eq!((diagram.width, diagram.height), (40, 20));
    assert!(diagram.svg.is_some());
    assert_eq!(images(&pptx).len(), 2);
}

fn add_picture(
    source: &str,
    at: Option<(i64, i64)>,
    size: Option<(i64, i64)>,
) -> PresentationOperation {
    PresentationOperation::AddPicture {
        at,
        picture: source.to_owned(),
        size,
        slide: 1,
    }
}

/// The editor over a slide of 12191695 by 6858000 that holds one shape, and an extension list,
/// once `operation` is applied to it.
fn with_picture(operation: PresentationOperation) -> PresentationEditor<PresentationText> {
    let shapes = [&shape(4, "", 0, &text("Under")), "<p:extLst/>"].concat();
    let mut pptx = deck("", &[&shapes]);
    rewrite(
        &mut pptx,
        PRESENTATION,
        r#"cx="12192000""#,
        r#"cx="12191695""#,
    );
    let system = [
        ("/deck/wide.png", png(400, 200)),
        ("/deck/large.png", png(4000, 3000)),
        ("/deck/long.png", png(4000, 100)),
        ("/deck/drawing.svg", SVG.as_bytes().to_vec()),
    ]
    .into_iter()
    .fold(
        MemorySystem::new().with_dir("/deck").unwrap(),
        |system, (name, bytes)| system.with_file(Path::new(name), &bytes).unwrap(),
    );
    let mut editor =
        open(pptx).with_markdown(PresentationText::new().with_folder(Path::new("/deck")));
    let applied = ready_now(editor.apply(&system, &[operation], false)).unwrap();
    assert_eq!(editor.findings(), []);
    let changed: Vec<String> = applied.changed.iter().map(ToString::to_string).collect();
    let added = format!("{SLIDE} /p:sld[1]/p:cSld[1]/p:spTree[1]/p:pic[1]");
    assert_eq!(changed, [added]);
    editor
}

/// The `p:pic` of the first slide.
fn picture_xml<M>(editor: &PresentationEditor<M>) -> String
where
    M: PresentationMarkdown,
{
    let written = xml(editor.pptx(), SLIDE);
    let (_, rest) = written.split_once("</p:sp>").unwrap();
    let (found, _) = rest.split_once("<p:extLst/>").unwrap();
    found.to_owned()
}

/// The `a:xfrm` of the picture `operation` adds.
fn place_of(operation: PresentationOperation) -> String {
    let written = picture_xml(&with_picture(operation));
    let (_, rest) = written.split_once("<a:xfrm>").unwrap();
    rest.split_once("</a:xfrm>").unwrap().0.to_owned()
}

fn place((x, y): (i64, i64), (cx, cy): (i64, i64)) -> String {
    format!(r#"<a:off x="{x}" y="{y}"/><a:ext cx="{cx}" cy="{cy}"/>"#)
}

#[test]
fn an_added_picture_is_the_last_shape_at_its_own_size_and_centred() {
    let editor = with_picture(add_picture("wide.png", None, None));
    let transform = place((4_190_847, 2_476_500), (3_810_000, 1_905_000));
    assert_eq!(
        picture_xml(&editor),
        format!(
            r#"<p:pic><p:nvPicPr><p:cNvPr id="5" name="Picture 4"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed="rId2"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm>{transform}</a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr></p:pic>"#
        )
    );
    assert_eq!(images(editor.pptx()), ["/ppt/media/image1.png"]);
}

#[test]
fn a_picture_larger_than_the_slide_is_scaled_down_to_fit() {
    assert_eq!(
        place_of(add_picture("large.png", None, None)),
        place((1_523_847, 0), (9_144_000, 6_858_000))
    );
    assert_eq!(
        place_of(add_picture("long.png", None, None)),
        place((0, 3_276_604), (12_191_695, 304_792))
    );
}

#[test]
fn a_picture_takes_the_place_and_the_size_it_is_given() {
    let size = (1_000_000, 500_000);
    assert_eq!(
        place_of(add_picture("wide.png", Some((-5, 7)), Some(size))),
        place((-5, 7), size)
    );
    assert_eq!(
        place_of(add_picture("wide.png", None, Some(size))),
        place((5_595_847, 3_179_000), size)
    );
}

#[test]
fn an_added_svg_names_its_png_and_itself() {
    let editor = with_picture(add_picture("drawing.svg", None, None));
    let written = picture_xml(&editor);
    let blip = r#"<a:blip r:embed="rId2"><a:extLst><a:ext uri="{96DAC541-7B7A-43D3-8B79-37D633B846F1}"><asvg:svgBlip xmlns:asvg="http://schemas.microsoft.com/office/drawing/2016/SVG/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:embed="rId3"/></a:ext></a:extLst></a:blip>"#;
    assert!(written.contains(blip), "{written}");
    assert_eq!(
        images(editor.pptx()),
        ["/ppt/media/image1.png", "/ppt/media/image1.svg"]
    );
}

/// The editor over a Strict presentation of one slide that holds one text box, then `others`.
fn strict_editor(others: &str) -> PresentationEditor<PresentationText> {
    let shapes = [&shape(2, "", 100, &text("Old")), others].concat();
    open(strict(&deck("", &[&shapes])))
}

/// Check that the part `name` declares each of `namespaces` and no Transitional namespace.
fn assert_strict(pptx: &Pptx, name: &str, namespaces: &[&str]) {
    let content = xml(pptx, name);
    for namespace in namespaces {
        assert!(content.contains(namespace), "{name}: {content}");
    }
    assert!(
        !content.contains("http://schemas.openxmlformats.org/"),
        "{name}: {content}"
    );
}

/// The types of the relationships of `source` to the part `target`, as the package spells them.
fn types_to(pptx: &Pptx, source: &str, target: &str) -> Vec<String> {
    let held = Target::Part(part(target));
    pptx.package()
        .related(Some(&part(source)))
        .unwrap()
        .into_iter()
        .filter(|related| related.target == held)
        .map(|related| related.type_uri)
        .collect()
}

#[test]
fn markdown_in_a_strict_presentation_is_written_in_its_class() {
    let mut editor = strict_editor("");
    apply(&mut editor, set_text(STRICT_SAMPLE)).unwrap();
    assert_strict(editor.pptx(), SLIDE, &[STRICT_PRESENTATION, STRICT_DRAWING]);
    let site = Target::External("https://example.com".to_owned());
    let related = editor.pptx().package().related(Some(&part(SLIDE))).unwrap();
    let link = related.iter().find(|held| held.target == site).unwrap();
    assert_eq!(link.type_uri, RelationshipType::HYPERLINK.strict);
    let item = |place: &str, bullet: &str, content: &str| {
        let run = format!("<a:r><a:t>{content}</a:t></a:r>");
        format!("<a:p><a:pPr {place}>{bullet}</a:pPr>{run}</a:p>")
    };
    let top = r#"marL="342900" lvl="0" indent="-342900""#;
    let nested = r#"marL="800100" lvl="1" indent="-342900""#;
    let bullet = "<a:buChar char=\"\u{2022}\"/>";
    let plain = "<a:pPr><a:buNone/></a:pPr>";
    let year = r#"<a:r><a:rPr b="1"/><a:t>2027</a:t></a:r>"#;
    let click = format!(r#"<a:rPr><a:hlinkClick r:id="{}"/></a:rPr>"#, link.id);
    let declared = r#"xmlns:r="http://purl.oclc.org/ooxml/officeDocument/relationships""#;
    assert_eq!(
        paragraphs(&editor, SLIDE),
        [
            format!("<a:p>{plain}<a:r><a:t>Plan for </a:t></a:r>{year}</a:p>"),
            item(top, bullet, "One"),
            item(nested, bullet, "Two"),
            item(top, r#"<a:buAutoNum type="arabicPeriod"/>"#, "Three"),
            format!("<a:p {declared}>{plain}<a:r>{click}<a:t>site</a:t></a:r></a:p>"),
        ]
    );
    assert_eq!(editor.findings(), []);
}

#[test]
fn notes_on_a_strict_presentation_add_the_notes_master_in_its_class() {
    let mut editor = strict_editor("");
    apply(&mut editor, set_notes(1, "Speaker text")).unwrap();
    let result = editor.pptx();
    let master = "/ppt/notesMasters/notesMaster1.xml";
    let theme = "/ppt/theme/theme2.xml";
    assert_strict(result, NOTES, &[STRICT_PRESENTATION, STRICT_DRAWING]);
    assert_strict(result, master, &[STRICT_PRESENTATION, STRICT_DRAWING]);
    assert_strict(result, theme, &[STRICT_DRAWING]);
    for (source, target, kind) in [
        (SLIDE, NOTES, RelationshipType::NOTES_SLIDE),
        (NOTES, master, RelationshipType::NOTES_MASTER),
        (NOTES, SLIDE, RelationshipType::SLIDE),
        (PRESENTATION, master, RelationshipType::NOTES_MASTER),
        (master, theme, RelationshipType::THEME),
    ] {
        let types = types_to(result, source, target);
        assert_eq!(types, [kind.strict], "{source} to {target}");
    }
    assert_eq!(editor.findings(), []);
}

#[test]
fn a_slide_of_a_strict_presentation_reads_as_markdown() {
    let mut editor = strict_editor(&shape(3, r#"<p:ph type="title"/>"#, 0, &text("Title")));
    apply(&mut editor, set_text(STRICT_SAMPLE)).unwrap();
    apply(&mut editor, set_notes(1, "Speaker text")).unwrap();
    assert_eq!(
        read(&editor),
        ["# Title", STRICT_SAMPLE, "## Notes\n\nSpeaker text"]
    );
    assert_eq!(editor.findings(), []);
}
