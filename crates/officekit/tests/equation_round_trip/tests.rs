use officekit::drawing::math::{Equation, equations};
use officekit_markup::Read as _;
use officekit_markup::drawing::{TextParagraphs, write};
use officekit_xml::element::Document;
use officekit_xml::mc::MarkupCompatibility;
use officekit_xml::packaging::package::DECLARATION;
use officekit_xml::parse::parse;
use officekit_xml::write::{Scope, WriteOptions};

const MC: &str = r#" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006""#;
const EQUATION: &str =
    "<a14:m><m:oMathPara><m:oMath><m:r><m:t>x</m:t></m:r></m:oMath></m:oMathPara></a14:m>";

/// Asserts that a paragraph holding `children`, with `declared` among its namespace declarations,
/// holds one math paragraph and is written as read.
fn assert_round_trip(declared: &str, children: &str) {
    let xml = format!(
        r#"<a:p xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"{declared} xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">{children}</a:p>"#
    );
    let mut document = parse(xml.as_bytes()).unwrap();
    document
        .process_markup_compatibility(MarkupCompatibility::Keep)
        .unwrap();
    let paragraph = TextParagraphs::read(&document.root);
    assert!(matches!(
        equations(&paragraph).as_slice(),
        [Equation::Paragraph(_)]
    ));

    let root = write::text_paragraphs(&paragraph, &mut Scope::default());
    let written = Document::new(DECLARATION, root).to_xml(WriteOptions::default());
    let text = String::from_utf8(written).unwrap();
    assert_eq!(text.split_once("?>").unwrap().1.trim_start(), xml);
}

#[test]
fn an_equation_in_an_alternate_content_block_is_written_as_it_was_read() {
    assert_round_trip(
        MC,
        &format!(
            r#"<a:r><a:t>q</a:t></a:r><mc:AlternateContent><mc:Choice Requires="a14">{EQUATION}</mc:Choice><mc:Fallback><a:r><a:t>x</a:t></a:r></mc:Fallback></mc:AlternateContent>"#
        ),
    );
}

#[test]
fn an_equation_directly_in_the_paragraph_is_written_as_it_was_read() {
    assert_round_trip("", &format!("<a:r><a:t>q</a:t></a:r>{EQUATION}"));
}
