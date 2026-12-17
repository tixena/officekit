use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use core::future;

use officekit::docx::Docx;
use officekit::edit::{
    Address, Content, EditError, Editor, Form, Markdown, Operation, Page, Position,
};
use officekit::parts::kinds::WordprocessingKind;
use officekit::validation::validator::Validator;
use officekit_xml::name::OfficeVersion;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::RelationshipType;
use officekit_xml::ready::ready_now;
use os_shim::mock::MemorySystem;

use super::{DiagramRenderer, EditorMarkdown, FetchError, PictureFetcher, RenderError};

const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:style w:type="paragraph" w:default="1" w:styleId="Standaard"><w:name w:val="Normal"/></w:style><w:style w:type="paragraph" w:styleId="Kop1"><w:name w:val="heading 1"/><w:basedOn w:val="Standaard"/><w:pPr><w:outlineLvl w:val="0"/></w:pPr></w:style></w:styles>"#;

const SVG: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20"/></svg>"#;

struct Drawn;

struct Fetched;

impl DiagramRenderer for Drawn {
    fn render(
        &self,
        _: &str,
        source: &str,
    ) -> impl Future<Output = Result<Vec<u8>, RenderError>> + Send {
        future::ready(if source.contains("broken") {
            Err(RenderError("unexpected end of input".to_owned()))
        } else {
            Ok(SVG.as_bytes().to_vec())
        })
    }
}

impl PictureFetcher for Fetched {
    fn fetch(&self, _: &str) -> impl Future<Output = Result<Vec<u8>, FetchError>> + Send {
        future::ready(Ok(png()))
    }
}

/// A PNG of one white pixel.
fn png() -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 1, 1);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[255, 255, 255]).unwrap();
    writer.finish().unwrap();
    bytes
}

/// A document of one paragraph, `Hello`, whose styles part names its heading style `Kop1` and
/// its default paragraph style `Standaard`.
fn target() -> Docx {
    let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
    let main = docx.main_document_part().clone();
    let styles = PartName::new("/word/styles.xml").unwrap();
    let package = docx.package_mut();
    package
        .set_part_bytes(
            &styles,
            "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml",
            STYLES.as_bytes(),
        )
        .unwrap();
    package
        .relate(Some(&main), &styles, RelationshipType::STYLES.transitional)
        .unwrap();
    let content_type = package.content_type(&main).unwrap().to_owned();
    package
        .set_part_bytes(
            &main,
            &content_type,
            br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Hello</w:t></w:r></w:p><w:sectPr/></w:body></w:document>"#,
        )
        .unwrap();
    docx
}

fn open<R, F>(markdown: EditorMarkdown<R, F>) -> Editor<EditorMarkdown<R, F>>
where
    R: DiagramRenderer,
    F: PictureFetcher,
{
    Editor::open(target(), Validator::new(OfficeVersion::Microsoft365), true)
        .unwrap()
        .with_markdown(markdown)
}

fn first() -> Address {
    Address::parse("/word/document.xml /w:document[1]/w:body[1]/w:p[1]").unwrap()
}

fn replace(markdown: &str) -> [Operation; 1] {
    [Operation::Replace {
        content: Content::Markdown(markdown.to_owned()),
        target: first(),
    }]
}

fn main_xml<M>(editor: &Editor<M>) -> String
where
    M: Markdown,
{
    let part = editor.docx().main_document_part().clone();
    String::from_utf8(editor.docx().package().part_bytes(&part).unwrap()).unwrap()
}

fn read_all<M>(editor: &Editor<M>) -> Vec<String>
where
    M: Markdown,
{
    let body = Address::parse("/word/document.xml /w:document[1]/w:body[1]").unwrap();
    editor
        .read(&body, Form::Markdown, Page::new(0, 100))
        .unwrap()
        .blocks
        .into_iter()
        .map(|(_, text)| text)
        .collect()
}

#[test]
fn markdown_takes_the_documents_own_heading_style_and_drops_the_converters_default() {
    let mut editor = open(EditorMarkdown::new());
    let applied = ready_now(editor.apply(
        &MemorySystem::new(),
        &replace("# Scope\n\nThe **first** part.\n\n1. one\n2. two"),
        false,
    ))
    .unwrap();
    assert_eq!(applied.changed.len(), 4);
    let xml = main_xml(&editor);
    assert!(xml.contains(r#"<w:pStyle w:val="Kop1"/>"#), "{xml}");
    assert!(!xml.contains("Heading1"), "{xml}");
    assert!(!xml.contains(r#"w:val="Normal""#), "{xml}");
    let styles = String::from_utf8(
        editor
            .docx()
            .package()
            .part_bytes(&PartName::new("/word/styles.xml").unwrap())
            .unwrap(),
    )
    .unwrap();
    assert_eq!(styles.matches(r#"w:default="1""#).count(), 1, "{styles}");
    assert_eq!(
        read_all(&editor),
        ["# Scope", "The **first** part.", "1. one", "2. two"]
    );
    assert_eq!(editor.outline().unwrap()[0].text, "Scope");
}

#[test]
fn a_bullet_list_reads_each_item_as_a_bullet() {
    let mut editor = open(EditorMarkdown::new());
    ready_now(editor.apply(&MemorySystem::new(), &replace("- one\n- two"), false)).unwrap();
    assert_eq!(read_all(&editor), ["- one", "- two"]);
}

#[test]
fn a_page_of_a_numbered_list_keeps_the_number_word_shows() {
    let mut editor = open(EditorMarkdown::new());
    ready_now(editor.apply(
        &MemorySystem::new(),
        &replace("# Scope\n\nThe **first** part.\n\n1. one\n2. two"),
        false,
    ))
    .unwrap();
    let body = Address::parse("/word/document.xml /w:document[1]/w:body[1]").unwrap();
    let read = editor.read(&body, Form::Markdown, Page::new(3, 1)).unwrap();
    let texts: Vec<&str> = read.blocks.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(texts, ["2. two"]);
}

#[test]
fn a_mermaid_block_is_drawn_by_the_renderer_or_refuses_the_batch() {
    let diagram = "```mermaid\nflowchart LR\n  A --> B\n```";
    let mut refused = open(EditorMarkdown::new());
    let error =
        ready_now(refused.apply(&MemorySystem::new(), &replace(diagram), false)).unwrap_err();
    let message = if let Some((0, EditError::Markdown(message))) = &error.operation {
        message.clone()
    } else {
        format!("{error:?}")
    };
    assert!(
        message.contains("the mermaid block starting `flowchart LR`"),
        "{message}"
    );
    let mut drawn = open(EditorMarkdown::new().with_renderer(Drawn));
    ready_now(drawn.apply(&MemorySystem::new(), &replace(diagram), false)).unwrap();
    let xml = main_xml(&drawn);
    assert!(xml.contains("<w:drawing>"), "{xml}");
    let parts = drawn.docx().package().part_names().unwrap();
    let extensions: Vec<String> = parts.iter().map(PartName::extension).collect();
    assert!(extensions.iter().any(|found| found == "svg"), "{parts:?}");
    assert!(extensions.iter().any(|found| found == "png"), "{parts:?}");
    let broken = "```mermaid\nbroken\n```";
    let broken_error =
        ready_now(drawn.apply(&MemorySystem::new(), &replace(broken), false)).unwrap_err();
    assert!(matches!(
        &broken_error.operation,
        Some((0, EditError::Markdown(_)))
    ));
}

#[test]
fn a_web_picture_is_fetched_or_refuses_the_batch() {
    let picture = "![chart](https://example.com/chart.png)";
    let mut refused = open(EditorMarkdown::new());
    let error =
        ready_now(refused.apply(&MemorySystem::new(), &replace(picture), false)).unwrap_err();
    assert!(
        matches!(&error.operation, Some((0, EditError::Markdown(message))) if message.contains("https://example.com/chart.png"))
    );
    let mut fetched = open(EditorMarkdown::new().with_fetcher(Fetched));
    ready_now(fetched.apply(&MemorySystem::new(), &replace(picture), false)).unwrap();
    let xml = main_xml(&fetched);
    assert!(xml.contains("r:embed"), "{xml}");
    assert!(!xml.contains("r:link"), "{xml}");
}

#[test]
fn a_comment_written_in_markdown_keeps_its_formatting() {
    let mut editor = open(EditorMarkdown::new());
    let run = Address::parse("/word/document.xml /w:document[1]/w:body[1]/w:p[1]/w:r[1]").unwrap();
    let batch = [Operation::AddComment {
        author: "Ana".to_owned(),
        end: Position::new(run.clone(), 5),
        initials: "A".to_owned(),
        start: Position::new(run, 0),
        text: "Is **this** right?".to_owned(),
    }];
    ready_now(editor.apply(&MemorySystem::new(), &batch, false)).unwrap();
    let comments = editor.comments().unwrap();
    assert_eq!(comments[0].text, "Is this right?");
    let comment = Address::parse("/word/comments.xml /w:comments[1]/w:comment[1]").unwrap();
    let read = editor
        .read(&comment, Form::Markdown, Page::new(0, 1))
        .unwrap();
    assert_eq!(read.blocks[0].1, "Is **this** right?");
    assert_eq!(comments[0].id.to_string(), "0");
}
