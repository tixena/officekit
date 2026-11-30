use officekit_markup::drawing::{
    TextParagraphs, TextParagraphsContent, TextRun as DrawingRun, TextRunProperties, TextString,
    write as drawing_write,
};
use officekit_markup::math::{
    ControlProperties, OfficeMath, OfficeMathContent, OfficeMathParagraph, Run, Text,
    write as math_write,
};
use officekit_markup::office_drawing_2010_main;
use officekit_markup::{Extra, Read as _, Unknown};
use officekit_xml::element::{Attribute, Document, Element, NamespaceDeclaration, Node};
use officekit_xml::mc::MarkupCompatibility;
use officekit_xml::name::{OfficeVersion, QName};
use officekit_xml::parse::parse;
use officekit_xml::write::Scope;

use super::{Equation, control_properties, equation, equations, run_properties};

const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const A14: &str = "http://schemas.microsoft.com/office/drawing/2010/main";
const M: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const P14: &str = "http://schemas.microsoft.com/office/powerpoint/2010/main";

const OPEN: &str = r#"<a:p xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math">"#;
const PARAGRAPH_XML: &str = r#"<a:p xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006" xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main" xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><a:r><a:t>q</a:t></a:r><mc:AlternateContent><mc:Choice Requires="a14"><a14:m><m:oMathPara><m:oMath><m:r><m:t>x</m:t></m:r></m:oMath></m:oMathPara></a14:m></mc:Choice><mc:Fallback><a:r><a:t>x</a:t></a:r></mc:Fallback></mc:AlternateContent></a:p>"#;

fn math_text(value: &str) -> Run {
    let mut text = Text::default();
    text.value = Box::from(value);
    let mut run = Run::default();
    run.content = vec![text.into()];
    run
}

fn inline(value: &str) -> OfficeMath {
    let mut math = OfficeMath::default();
    math.content = vec![OfficeMathContent::Run(Box::new(math_text(value)))];
    math
}

fn paragraph(value: &str) -> OfficeMathParagraph {
    let mut math = OfficeMathParagraph::default();
    math.office_math = vec![inline(value)];
    math
}

fn undeclared(mut held: Element) -> Element {
    held.namespace_declarations.clear();
    held
}

fn written_paragraph(value: &str) -> Element {
    undeclared(math_write::office_math_paragraph(
        &paragraph(value),
        &mut Scope::default(),
    ))
}

fn written_inline(value: &str) -> Element {
    undeclared(math_write::office_math(
        &inline(value),
        &mut Scope::default(),
    ))
}

fn element(prefix: &str, local: &str, uri: &str) -> Element {
    Element::new(QName::prefixed(prefix, local, uri))
}

fn declaring(mut held: Element, prefix: &str, uri: &str) -> Element {
    held.namespace_declarations
        .push(NamespaceDeclaration::new(prefix.to_owned(), uri.to_owned()));
    held
}

fn unknown_with(nodes: Vec<Node>) -> Unknown {
    let mut unknown = Unknown::default();
    unknown.children = nodes
        .into_iter()
        .enumerate()
        .map(|(at, node)| Extra::new(at, node))
        .collect();
    unknown
}

fn typed_m(children: Vec<Node>) -> TextParagraphsContent {
    let mut held = office_drawing_2010_main::M::default();
    held.unknown = Some(Box::new(unknown_with(children)));
    TextParagraphsContent::M(held)
}

fn untyped_m(prefix: &str, children: Vec<Node>) -> Element {
    let mut held = element(prefix, "m", A14);
    held.children = children;
    held
}

fn choice(requires: &str, children: Vec<Node>) -> Element {
    let mut held = element("mc", "Choice", MC);
    held.attributes.push(Attribute::new(
        QName::unprefixed("Requires", ""),
        requires.to_owned(),
    ));
    held.children = children;
    held
}

fn fallback() -> Element {
    let mut held = element("mc", "Fallback", MC);
    held.children = vec![Node::Element(element("a", "r", A))];
    held
}

fn block(branches: Vec<Element>) -> TextParagraphsContent {
    let mut held = declaring(element("mc", "AlternateContent", MC), "mc", MC);
    held.children = branches.into_iter().map(Node::Element).collect();
    TextParagraphsContent::Other(Box::new(Node::Element(held)))
}

fn kept(value: &str) -> TextParagraphsContent {
    let held = untyped_m("a14", vec![Node::Element(written_paragraph(value))]);
    block(vec![
        declaring(choice("a14", vec![Node::Element(held)]), "a14", A14),
        fallback(),
    ])
}

fn drawing_run_properties() -> Element {
    let mut held = element("a", "rPr", A);
    held.attributes = vec![
        Attribute::new(QName::unprefixed("lang", ""), "en-US".to_owned()),
        Attribute::new(QName::unprefixed("i", ""), "1".to_owned()),
    ];
    held
}

fn expected_run_properties() -> TextRunProperties {
    let mut properties = TextRunProperties::default();
    properties.lang = Some(Box::from("en-US"));
    properties.i = Some(Box::from("1"));
    properties
}

#[test]
fn a_typed_a14_m_gives_its_math_paragraph() {
    let item = typed_m(vec![
        Node::Text(String::from(" ")),
        Node::Element(element("a14", "other", A14)),
        Node::Element(written_paragraph("x")),
    ]);
    assert_eq!(equation(&item), Some(Equation::Paragraph(paragraph("x"))));
}

#[test]
fn an_inline_equation_in_a14_m_is_inline() {
    let item = typed_m(vec![Node::Element(written_inline("y"))]);
    assert_eq!(equation(&item), Some(Equation::Inline(inline("y"))));
}

#[test]
fn the_kept_alternate_content_block_gives_the_same_typed_tree() {
    let typed = typed_m(vec![Node::Element(written_paragraph("x"))]);
    assert_eq!(equation(&kept("x")), equation(&typed));
    assert_eq!(
        equation(&kept("x")),
        Some(Equation::Paragraph(paragraph("x")))
    );
}

#[test]
fn the_choice_of_the_kept_block_is_found_by_the_prefix_the_block_declares() {
    let held = untyped_m("e", vec![Node::Element(written_inline("z"))]);
    let mut declared = declaring(element("mc", "AlternateContent", MC), "e", A14);
    declared.children = vec![
        Node::Element(choice("p14", vec![Node::Element(element("p14", "x", P14))])),
        Node::Element(choice("e", vec![Node::Element(held)])),
    ];
    let item = TextParagraphsContent::Other(Box::new(Node::Element(declared)));
    assert_eq!(equation(&item), Some(Equation::Inline(inline("z"))));
}

fn read_paragraph(xml: &str, mode: MarkupCompatibility) -> TextParagraphs {
    let mut document: Document = parse(xml.as_bytes()).unwrap();
    document.process_markup_compatibility(mode).unwrap();
    TextParagraphs::read(&document.root)
}

#[test]
fn a_paragraph_read_with_and_without_markup_compatibility_gives_equal_results() {
    let processed = read_paragraph(
        PARAGRAPH_XML,
        MarkupCompatibility::Process {
            target: OfficeVersion::Office2010,
        },
    );
    let held = read_paragraph(PARAGRAPH_XML, MarkupCompatibility::Keep);
    assert!(matches!(processed.content[1], TextParagraphsContent::M(_)));
    assert!(matches!(held.content[1], TextParagraphsContent::Other(_)));
    assert_eq!(equation(&processed.content[0]), None);
    assert_eq!(equation(&held.content[0]), None);
    let from_processed = equation(&processed.content[1]);
    assert_eq!(from_processed, equation(&held.content[1]));
    assert_eq!(from_processed, Some(Equation::Paragraph(paragraph("x"))));
}

#[test]
fn a_block_with_no_choice_that_requires_the_extension_gives_none() {
    let other = Node::Element(written_paragraph("x"));
    let by_another_namespace = block(vec![
        declaring(
            choice(
                "p14",
                vec![Node::Element(untyped_m("a14", vec![other.clone()]))],
            ),
            "p14",
            P14,
        ),
        fallback(),
    ]);
    assert_eq!(equation(&by_another_namespace), None);
    assert_eq!(equation(&block(vec![fallback()])), None);
    let mut bare = declaring(
        choice("a14", vec![Node::Element(untyped_m("a14", vec![other]))]),
        "a14",
        A14,
    );
    bare.attributes.clear();
    assert_eq!(equation(&block(vec![bare])), None);
}

#[test]
fn a_math_run_gives_its_drawing_properties() {
    let mut held = element("m", "r", M);
    held.children = vec![
        Node::Element(drawing_run_properties()),
        Node::Element(element("m", "t", M)),
    ];
    assert_eq!(
        run_properties(&Run::read(&held)),
        Some(expected_run_properties())
    );
    assert_eq!(run_properties(&math_text("x")), None);
}

#[test]
fn the_control_properties_of_a_math_object_give_their_drawing_properties() {
    let mut held = element("m", "ctrlPr", M);
    held.children = vec![Node::Element(drawing_run_properties())];
    assert_eq!(
        control_properties(&ControlProperties::read(&held)),
        Some(expected_run_properties())
    );
    assert_eq!(control_properties(&ControlProperties::default()), None);
}

#[test]
fn an_item_that_is_no_equation_gives_none() {
    let mut text = TextString::default();
    text.value = Box::from("x");
    let mut run = DrawingRun::default();
    run.text_string = Box::new(text);
    assert_eq!(equation(&TextParagraphsContent::from(run)), None);
    assert_eq!(equation(&typed_m(Vec::new())), None);
    assert_eq!(
        equation(&typed_m(vec![Node::Text(String::from("x"))])),
        None
    );
    let other = Node::Element(element("a", "r", A));
    assert_eq!(
        equation(&TextParagraphsContent::Other(Box::new(other))),
        None
    );
}

#[test]
fn a_paragraph_with_an_equation_is_written_back_as_it_was_read() {
    let mut held = TextParagraphs::default();
    held.content = vec![typed_m(vec![Node::Element(written_paragraph("x"))])];
    let written = drawing_write::text_paragraphs(&held, &mut Scope::default());
    let read = TextParagraphs::read(&written);
    assert_eq!(
        drawing_write::text_paragraphs(&read, &mut Scope::default()),
        written
    );
    assert_eq!(
        equation(&read.content[0]),
        Some(Equation::Paragraph(paragraph("x")))
    );
}

fn block_xml(value: &str) -> String {
    format!(
        r#"<mc:AlternateContent><mc:Choice Requires="a14"><a14:m><m:oMathPara><m:oMath><m:r><m:t>{value}</m:t></m:r></m:oMath></m:oMathPara></a14:m></mc:Choice><mc:Fallback><a:r><a:t>{value}</a:t></a:r></mc:Fallback></mc:AlternateContent>"#
    )
}

fn run_xml(value: &str) -> String {
    format!("<a:r><a:t>{value}</a:t></a:r>")
}

fn paragraph_of(children: &str, mode: MarkupCompatibility) -> TextParagraphs {
    read_paragraph(&format!("{OPEN}{children}</a:p>"), mode)
}

fn keep() -> MarkupCompatibility {
    MarkupCompatibility::Keep
}

fn process() -> MarkupCompatibility {
    MarkupCompatibility::Process {
        target: OfficeVersion::Office2010,
    }
}

#[test]
fn a_paragraph_whose_only_child_is_a_kept_block_gives_one_equation() {
    let read = paragraph_of(&block_xml("x"), keep());
    assert_eq!(read.content.len(), 0);
    assert_eq!(equations(&read), vec![Equation::Paragraph(paragraph("x"))]);
}

#[test]
fn a_block_then_a_run_then_a_block_give_two_equations_in_order() {
    let children = format!("{}{}{}", block_xml("x"), run_xml("q"), block_xml("y"));
    let read = paragraph_of(&children, keep());
    assert_eq!(
        equations(&read),
        vec![
            Equation::Paragraph(paragraph("x")),
            Equation::Paragraph(paragraph("y")),
        ]
    );
}

#[test]
fn a_run_then_a_block_give_the_equation_of_that_item() {
    let children = format!("{}{}", run_xml("q"), block_xml("x"));
    let read = paragraph_of(&children, keep());
    assert_eq!(equations(&read), vec![Equation::Paragraph(paragraph("x"))]);
    assert_eq!(equation(&read.content[1]), equations(&read).pop());
}

#[test]
fn the_equations_come_in_document_order_around_the_properties_and_the_end_run() {
    let children = format!(
        "<a:pPr/>{}{}{}<a:endParaRPr/>",
        block_xml("x"),
        run_xml("q"),
        block_xml("y")
    );
    let read = paragraph_of(&children, keep());
    assert_eq!(
        equations(&read),
        vec![
            Equation::Paragraph(paragraph("x")),
            Equation::Paragraph(paragraph("y")),
        ]
    );
}

#[test]
fn a_paragraph_read_with_markup_compatibility_processed_gives_the_equations_of_the_kept_one() {
    let children = format!("{}{}{}", block_xml("x"), run_xml("q"), block_xml("y"));
    let processed = equations(&paragraph_of(&children, process()));
    assert_eq!(processed, equations(&paragraph_of(&children, keep())));
    assert_eq!(processed.len(), 2);
}

#[test]
fn a_paragraph_with_no_equation_gives_none() {
    let read = paragraph_of(&run_xml("q"), keep());
    assert_eq!(equations(&read), Vec::new());
    assert_eq!(equations(&TextParagraphs::default()), Vec::new());
}
