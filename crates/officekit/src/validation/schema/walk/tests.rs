use officekit_markup::common_simple_types::OnOffValue;
use officekit_markup::wordprocessing::{
    LeftParagraphBorderTblWidth, MeasurementOrPercentageValue,
    ParagraphBorderAboveIdenticalParagraphsTblWidth,
    ParagraphBorderBelowIdenticalParagraphsTblWidth, PreviousTableProperties, PrimaryStyleName,
    RightParagraphBorderTblWidth, StyleDefinition, StyleDefinitions, StyleTypes,
    TableCellMarginExceptions, TableWidthUnits, write,
};
use officekit_xml::element::Document as XmlDocument;
use officekit_xml::name::OfficeVersion;
use officekit_xml::packaging::package::{DECLARATION, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::write::{Scope, WriteOptions};

use crate::validation::error::{ErrorCode, ValidationError};
use crate::validation::validator::Validator;

const A14: &str = "http://schemas.microsoft.com/office/drawing/2010/main";
const CHARTEX: &str = "http://schemas.microsoft.com/office/drawing/2014/chartex";
const EXTENDED_CHART: &str = "application/vnd.ms-office.chartex+xml";
const EXTENDED_CHART_RELATIONSHIP: &str =
    "http://schemas.microsoft.com/office/2014/relationships/chartEx";
const MAIN: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
const MATH: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const OFFICE_DOCUMENT: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
const STRICT_MATH: &str = "http://purl.oclc.org/ooxml/officeDocument/math";
const STRICT_OFFICE_DOCUMENT: &str =
    "http://purl.oclc.org/ooxml/officeDocument/relationships/officeDocument";
const STRICT_W: &str = "http://purl.oclc.org/ooxml/wordprocessingml/main";
const STYLES: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml";
const STYLES_RELATIONSHIP: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";
const TARGETS: [OfficeVersion; 6] = [
    OfficeVersion::Office2010,
    OfficeVersion::Office2013,
    OfficeVersion::Office2016,
    OfficeVersion::Office2019,
    OfficeVersion::Office2021,
    OfficeVersion::Microsoft365,
];
const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const W14: &str = "http://schemas.microsoft.com/office/word/2010/wordml";
const WNE: &str = "http://schemas.microsoft.com/office/word/2006/wordml";
const WPS: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingShape";
const WP14: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingDrawing";
const BLOCK_PATH: &str =
    "/word/document.xml /w:document[1]/w:body[1]/w:p[1]/w:r[1]/mc:AlternateContent[1]";

/// A Word document whose main part holds `body`, with the `w` prefix bound
/// to `namespace`, related by `relationship`, and a styles part when given.
fn document(namespace: &str, relationship: &str, body: &str, styles: Option<&str>) -> Package {
    let mut package = Package::new();
    let main = PartName::new("/word/document.xml").unwrap();
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n\
         <w:document xmlns:w=\"{namespace}\" xmlns:mc=\"{MC}\" xmlns:w14=\"{W14}\" xmlns:wps=\"{WPS}\">\
         {body}</w:document>"
    );
    package.set_part_bytes(&main, MAIN, xml.as_bytes()).unwrap();
    package.relate(None, &main, relationship).unwrap();
    if let Some(content) = styles {
        let part = PartName::new("/word/styles.xml").unwrap();
        package
            .set_part_bytes(&part, STYLES, content.as_bytes())
            .unwrap();
        package
            .relate(Some(&main), &part, STYLES_RELATIONSHIP)
            .unwrap();
    }
    package
}

fn errors(package: &Package, target: OfficeVersion) -> Vec<ValidationError> {
    Validator::new(target)
        .with_max_errors(0)
        .validate(package, false)
        .errors
}

/// Each error's code and where it is.
fn found(package: &Package, target: OfficeVersion) -> Vec<(ErrorCode, String)> {
    errors(package, target)
        .into_iter()
        .map(|error| {
            let part = error
                .part
                .as_ref()
                .map_or_else(String::new, |name| name.as_str().to_owned());
            (error.code, format!("{part} {}", error.path_text()))
        })
        .collect()
}

/// The default table style's four cell margins, each `width` wide in twentieths of a point.
fn margins(width: &str) -> Package {
    let value = || Some(MeasurementOrPercentageValue::from(width.to_owned()));
    let unit = || Some(TableWidthUnits::from("dxa".to_owned()));
    let mut top = ParagraphBorderAboveIdenticalParagraphsTblWidth::default();
    (top.w, top.r#type) = (value(), unit());
    let mut left = LeftParagraphBorderTblWidth::default();
    (left.w, left.r#type) = (value(), unit());
    let mut bottom = ParagraphBorderBelowIdenticalParagraphsTblWidth::default();
    (bottom.w, bottom.r#type) = (value(), unit());
    let mut right = RightParagraphBorderTblWidth::default();
    (right.w, right.r#type) = (value(), unit());
    let mut cell_margins = TableCellMarginExceptions::default();
    cell_margins.left_paragraph_border_tbl_width = Some(Box::new(left));
    cell_margins.paragraph_border_above_identical_paragraphs_tbl_width = Some(Box::new(top));
    cell_margins.paragraph_border_below_identical_paragraphs_tbl_width = Some(Box::new(bottom));
    cell_margins.right_paragraph_border_tbl_width = Some(Box::new(right));
    let mut properties = PreviousTableProperties::default();
    properties.table_cell_margin_exceptions = Some(Box::new(cell_margins));
    let mut name = PrimaryStyleName::default();
    name.val = Some(Box::from("Normal Table"));
    let mut style = StyleDefinition::default();
    style.default = Some(OnOffValue::from("1".to_owned()));
    style.previous_table_properties = Some(Box::new(properties));
    style.primary_style_name = Some(Box::new(name));
    style.style_id = Some(Box::from("TableNormal"));
    style.r#type = Some(StyleTypes::from("table".to_owned()));
    let mut styles = StyleDefinitions::default();
    styles.style_definition = vec![style];
    let xml = XmlDocument::new(
        DECLARATION,
        write::style_definitions(&styles, &mut Scope::default()),
    )
    .to_xml(WriteOptions::default());
    document(
        W,
        OFFICE_DOCUMENT,
        "<w:body/>",
        Some(&String::from_utf8(xml).unwrap()),
    )
}

#[test]
fn the_table_cell_margins_of_the_third_party_sample_give_four_errors_at_every_target() {
    let package = margins("100.0");
    let at = |local: &str| {
        format!("/word/styles.xml /w:styles[1]/w:style[1]/w:tblPr[1]/w:tblCellMar[1]/w:{local}[1]")
    };
    for target in TARGETS {
        assert_eq!(
            found(&package, target),
            [
                (ErrorCode::ValueNotInUnion, at("top")),
                (ErrorCode::InvalidAttributeValue, at("left")),
                (ErrorCode::ValueNotInUnion, at("bottom")),
                (ErrorCode::InvalidAttributeValue, at("right")),
            ],
            "{target:?}"
        );
    }
    assert_eq!(found(&margins("5000"), OfficeVersion::Office2013).len(), 0);
}

#[test]
fn the_cap_keeps_the_error_that_reaches_it() {
    let package = margins("100.0");
    let validator = Validator::new(OfficeVersion::Microsoft365);
    assert_eq!(
        validator
            .with_max_errors(1)
            .validate(&package, false)
            .errors
            .len(),
        1
    );
    assert_eq!(
        validator
            .with_max_errors(3)
            .validate(&package, false)
            .errors
            .len(),
        3
    );
    assert_eq!(
        validator
            .with_max_errors(0)
            .validate(&package, false)
            .errors
            .len(),
        4
    );
    assert_eq!(validator.validate(&package, false).errors.len(), 4);
}

#[test]
fn a_step_counts_the_siblings_before_it_of_the_same_name() {
    let package = document(
        W,
        OFFICE_DOCUMENT,
        "<w:body><w:p/><w:bookmarkStart w:id=\"0\" w:name=\"a\"/><w:p w:bogus=\"1\"/><w:bookmarkEnd w:id=\"0\"/></w:body>",
        None,
    );
    assert_eq!(
        found(&package, OfficeVersion::Office2016),
        [(
            ErrorCode::UndeclaredAttribute,
            "/word/document.xml /w:document[1]/w:body[1]/w:p[2]".to_owned()
        )]
    );
}

#[test]
fn a_child_out_of_order_is_reported_on_its_parent() {
    let package = document(
        W,
        OFFICE_DOCUMENT,
        "<w:body><w:p><w:r/><w:pPr/></w:p></w:body>",
        None,
    );
    assert_eq!(
        found(&package, OfficeVersion::Microsoft365),
        [(
            ErrorCode::UnexpectedChild,
            "/word/document.xml /w:document[1]/w:body[1]/w:p[1]".to_owned()
        )]
    );
}

#[test]
fn an_undeclared_prefix_in_mc_ignorable_is_a_markup_compatibility_error() {
    let mut package = document(W, OFFICE_DOCUMENT, "<w:body/>", None);
    let main = PartName::new("/word/document.xml").unwrap();
    let xml = format!(
        "<w:document xmlns:w=\"{W}\" xmlns:mc=\"{MC}\" xmlns:w14=\"{W14}\" mc:Ignorable=\"w14 w15\"><w:body/></w:document>"
    );
    package.set_part_bytes(&main, MAIN, xml.as_bytes()).unwrap();
    assert_eq!(
        found(&package, OfficeVersion::Office2013),
        [(
            ErrorCode::UndeclaredPrefixInIgnorable,
            "/word/document.xml /w:document[1]".to_owned()
        )]
    );
}

#[test]
fn an_element_of_an_ignorable_namespace_the_parent_does_not_declare_is_left_out() {
    let ignorable = document(
        W,
        OFFICE_DOCUMENT,
        "<w:body mc:Ignorable=\"w14\"><w14:unknown/><w:p/></w:body>",
        None,
    );
    assert_eq!(found(&ignorable, OfficeVersion::Microsoft365).len(), 0);
    let not_ignorable = document(
        W,
        OFFICE_DOCUMENT,
        "<w:body><w14:unknown/><w:p/></w:body>",
        None,
    );
    assert_eq!(
        found(&not_ignorable, OfficeVersion::Microsoft365),
        [(
            ErrorCode::InvalidChild,
            "/word/document.xml /w:document[1]/w:body[1]".to_owned()
        )]
    );
}

#[test]
fn the_fallback_is_checked_at_a_target_after_the_choices_namespace() {
    let package = document(
        W,
        OFFICE_DOCUMENT,
        "<w:body><w:p><w:r><mc:AlternateContent><mc:Choice Requires=\"wps\"><w:t>a</w:t></mc:Choice>\
         <mc:Fallback><w:t w:bogus=\"1\">a</w:t></mc:Fallback></mc:AlternateContent></w:r></w:p></w:body>",
        None,
    );
    assert_eq!(found(&package, OfficeVersion::Office2010).len(), 0);
    assert_eq!(
        found(&package, OfficeVersion::Office2013),
        [(
            ErrorCode::UndeclaredAttribute,
            "/word/document.xml /w:document[1]/w:body[1]/w:p[1]/w:r[1]/mc:AlternateContent[1]/mc:Fallback[1]/w:t[1]"
                .to_owned()
        )]
    );
}

#[test]
fn an_alternate_content_needs_a_choice_with_requires() {
    let package = document(
        W,
        OFFICE_DOCUMENT,
        "<w:body><w:p><w:r><mc:AlternateContent><mc:Choice><w:t>a</w:t></mc:Choice>\
         </mc:AlternateContent><mc:AlternateContent/></w:r></w:p></w:body>",
        None,
    );
    let codes: Vec<ErrorCode> = found(&package, OfficeVersion::Office2016)
        .into_iter()
        .map(|(code, _)| code)
        .collect();
    assert_eq!(
        codes,
        [
            ErrorCode::ChoiceWithoutRequires,
            ErrorCode::AlternateContentWithoutChoice
        ]
    );
}

/// The codes a block gives, with the places they are at.
fn block_findings(block: &str) -> Vec<(ErrorCode, String)> {
    let body = format!("<w:body><w:p><w:r>{block}</w:r></w:p></w:body>");
    let package = document(W, OFFICE_DOCUMENT, &body, None);
    found(&package, OfficeVersion::Office2016)
        .into_iter()
        .filter(|(code, _)| {
            matches!(
                code,
                ErrorCode::AlternateContentWithoutChoice
                    | ErrorCode::UnexpectedChildInAlternateContent
                    | ErrorCode::NestedAlternateContent
            )
        })
        .collect()
}

#[test]
fn an_empty_alternate_content_is_one_block_without_a_choice() {
    assert_eq!(
        block_findings("<mc:AlternateContent/>"),
        [(
            ErrorCode::AlternateContentWithoutChoice,
            BLOCK_PATH.to_owned()
        )]
    );
}

#[test]
fn an_alternate_content_starting_with_a_fallback_is_one_block_without_a_choice() {
    assert_eq!(
        block_findings(
            "<mc:AlternateContent><mc:Fallback><w:t/></mc:Fallback></mc:AlternateContent>"
        ),
        [(
            ErrorCode::AlternateContentWithoutChoice,
            BLOCK_PATH.to_owned()
        )]
    );
}

#[test]
fn an_alternate_content_starting_with_a_text_is_one_block_without_a_choice() {
    assert_eq!(
        block_findings("<mc:AlternateContent><w:t/></mc:AlternateContent>"),
        [(
            ErrorCode::AlternateContentWithoutChoice,
            BLOCK_PATH.to_owned()
        )]
    );
}

#[test]
fn a_child_after_the_fallback_is_an_unexpected_child() {
    assert_eq!(
        block_findings(
            "<mc:AlternateContent><mc:Choice Requires=\"wps\"><w:t/></mc:Choice>\
             <mc:Fallback><w:t/></mc:Fallback><mc:Fallback><w:t/></mc:Fallback>\
             <mc:Choice Requires=\"wps\"><w:t/></mc:Choice></mc:AlternateContent>"
        ),
        [
            (
                ErrorCode::UnexpectedChildInAlternateContent,
                BLOCK_PATH.to_owned()
            ),
            (
                ErrorCode::UnexpectedChildInAlternateContent,
                BLOCK_PATH.to_owned()
            )
        ]
    );
}

#[test]
fn a_child_that_is_neither_choice_nor_fallback_is_an_unexpected_child() {
    assert_eq!(
        block_findings(
            "<mc:AlternateContent><mc:Choice Requires=\"wps\"><w:t/></mc:Choice><w:t/></mc:AlternateContent>"
        ),
        [(
            ErrorCode::UnexpectedChildInAlternateContent,
            BLOCK_PATH.to_owned()
        )]
    );
}

#[test]
fn a_nested_alternate_content_is_reported_once_at_the_outer_block() {
    assert_eq!(
        block_findings(
            "<mc:AlternateContent><mc:AlternateContent><mc:Choice Requires=\"wps\"><w:t/></mc:Choice>\
             </mc:AlternateContent><mc:Choice Requires=\"wps\"><w:t/></mc:Choice></mc:AlternateContent>"
        ),
        [(ErrorCode::NestedAlternateContent, BLOCK_PATH.to_owned())]
    );
}

#[test]
fn a_strict_file_with_a_transitional_only_justification_gets_transitional_only_value() {
    let body = "<w:body><w:p><w:pPr><w:jc w:val=\"left\"/></w:pPr></w:p></w:body>";
    let strict = document(STRICT_W, STRICT_OFFICE_DOCUMENT, body, None);
    let found_errors = errors(&strict, OfficeVersion::Microsoft365);
    assert_eq!(found_errors.len(), 1);
    assert_eq!(found_errors[0].code, ErrorCode::TransitionalOnlyValue);
    assert_eq!(
        found_errors[0].path_text(),
        "/w:document[1]/w:body[1]/w:p[1]/w:pPr[1]/w:jc[1]"
    );
    assert_eq!(
        found_errors[0].message,
        "the value \"left\" of w:val exists only in Transitional, and the file declares Strict"
    );
    let path = found_errors[0].path.as_ref().unwrap();
    assert!(path.iter().all(|step| step.namespace == W));
    let transitional = document(W, OFFICE_DOCUMENT, body, None);
    assert_eq!(errors(&transitional, OfficeVersion::Microsoft365).len(), 0);
}

#[test]
fn an_empty_xml_part_has_no_root_element() {
    let package = document(W, OFFICE_DOCUMENT, "<w:body/>", Some(""));
    let found_errors = errors(&package, OfficeVersion::Office2019);
    assert_eq!(found_errors.len(), 1);
    assert_eq!(found_errors[0].code, ErrorCode::MissingRootElement);
    assert_eq!(found_errors[0].path, None);
    assert_eq!(
        found_errors[0].part.as_ref().map(PartName::as_str),
        Some("/word/styles.xml")
    );
}

#[test]
fn a_part_whose_root_is_another_element_is_not_checked() {
    let styles = format!("<w:document xmlns:w=\"{W}\" w:bogus=\"1\"/>");
    let package = document(W, OFFICE_DOCUMENT, "<w:body/>", Some(&styles));
    assert_eq!(errors(&package, OfficeVersion::Office2019).len(), 0);
}

/// A Word document of the class `strict` declares whose body holds a run
/// property `w:b` of each value, a VML shape in `w:pict`, an opacity of each
/// form, and a text box of a `wps` shape, the `a`, `wp`, and `pic` prefixes
/// bound to the class's URIs.
fn transitional_content(strict: bool) -> Package {
    let (relationship, w, a, wp, pic) = if strict {
        (
            STRICT_OFFICE_DOCUMENT,
            STRICT_W,
            "http://purl.oclc.org/ooxml/drawingml/main",
            "http://purl.oclc.org/ooxml/drawingml/wordprocessingDrawing",
            "http://purl.oclc.org/ooxml/drawingml/picture",
        )
    } else {
        (
            OFFICE_DOCUMENT,
            W,
            "http://schemas.openxmlformats.org/drawingml/2006/main",
            "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
            "http://schemas.openxmlformats.org/drawingml/2006/picture",
        )
    };
    let opacity = |value: &str| {
        format!(
            "<w:p><w:r><w:drawing><wp:inline><a:graphic><a:graphicData uri=\"{pic}\"><pic:pic>\
             <pic:spPr><a:solidFill><a:srgbClr val=\"FF0000\"><a:alpha val=\"{value}\"/></a:srgbClr>\
             </a:solidFill></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"
        )
    };
    let body = format!(
        "<w:body xmlns:a=\"{a}\" xmlns:wp=\"{wp}\" xmlns:pic=\"{pic}\" \
         xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:o=\"urn:schemas-microsoft-com:office:office\">\
         <w:p><w:r><w:rPr><w:b w:val=\"on\"/></w:rPr></w:r></w:p>\
         <w:p><w:r><w:rPr><w:b w:val=\"true\"/></w:rPr></w:r></w:p>\
         <w:p><w:r><w:pict><v:shape o:spid=\"_x0000_s1025\"><v:textbox/></v:shape></w:pict></w:r></w:p>\
         {}{}\
         <w:p><w:r><w:drawing><wp:anchor><a:graphic><a:graphicData uri=\"{WPS}\"><wps:wsp><wps:txbx>\
         <w:txbxContent><w:p/></w:txbxContent></wps:txbx></wps:wsp></a:graphicData></a:graphic></wp:anchor>\
         </w:drawing></w:r></w:p></w:body>",
        opacity("50000"),
        opacity("50%"),
    );
    document(w, relationship, &body, None)
}

/// The errors a file gets of the three codes of what only Transitional allows.
fn transitional_only(package: &Package) -> Vec<(ErrorCode, String)> {
    found(package, OfficeVersion::Microsoft365)
        .into_iter()
        .filter(|(code, _)| {
            matches!(
                code,
                ErrorCode::TransitionalOnlyAttribute
                    | ErrorCode::TransitionalOnlyElement
                    | ErrorCode::TransitionalOnlyValue
            )
        })
        .collect()
}

#[test]
fn a_strict_file_gets_an_error_for_each_thing_only_transitional_allows() {
    let at = |path: &str| format!("/word/document.xml /w:document[1]/w:body[1]/{path}");
    let drawing = "w:r[1]/w:drawing[1]";
    let shape = "w:p[3]/w:r[1]/w:pict[1]/v:shape[1]";
    assert_eq!(
        transitional_only(&transitional_content(true)),
        [
            (
                ErrorCode::TransitionalOnlyValue,
                at("w:p[1]/w:r[1]/w:rPr[1]/w:b[1]")
            ),
            (
                ErrorCode::TransitionalOnlyElement,
                at("w:p[3]/w:r[1]/w:pict[1]")
            ),
            (ErrorCode::TransitionalOnlyElement, at(shape)),
            (ErrorCode::TransitionalOnlyAttribute, at(shape)),
            (
                ErrorCode::TransitionalOnlyValue,
                at(&format!(
                    "w:p[4]/{drawing}/wp:inline[1]/a:graphic[1]/a:graphicData[1]/pic:pic[1]/\
                     pic:spPr[1]/a:solidFill[1]/a:srgbClr[1]/a:alpha[1]"
                ))
            ),
            (
                ErrorCode::TransitionalOnlyElement,
                at(&format!(
                    "w:p[6]/{drawing}/wp:anchor[1]/a:graphic[1]/a:graphicData[1]/wps:wsp[1]/\
                     wps:txbx[1]/w:txbxContent[1]"
                ))
            ),
        ],
        "v:textbox, in v:shape's namespace, is not reported again"
    );
    let opacity_of_strict_form = at(&format!(
        "w:p[5]/{drawing}/wp:inline[1]/a:graphic[1]/a:graphicData[1]/pic:pic[1]/pic:spPr[1]/\
         a:solidFill[1]/a:srgbClr[1]/a:alpha[1]"
    ));
    assert!(
        !found(&transitional_content(true), OfficeVersion::Microsoft365)
            .iter()
            .any(|(_, path)| *path == opacity_of_strict_form),
        "50%, Strict's form, gives no error in a Strict file"
    );
}

#[test]
fn a_transitional_file_gets_none_of_the_strict_errors() {
    assert_eq!(transitional_only(&transitional_content(false)), []);
}

/// The codes of the errors on a relative width of `width` in a file of the class `strict` declares.
fn relative_width(strict: bool, width: &str) -> Vec<ErrorCode> {
    let (relationship, w, wp) = if strict {
        (
            STRICT_OFFICE_DOCUMENT,
            STRICT_W,
            "http://purl.oclc.org/ooxml/drawingml/wordprocessingDrawing",
        )
    } else {
        (
            OFFICE_DOCUMENT,
            W,
            "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
        )
    };
    let body = format!(
        "<w:body xmlns:wp=\"{wp}\" xmlns:wp14=\"{WP14}\"><w:p><w:r><w:drawing><wp:anchor>\
         <wp14:sizeRelH relativeFrom=\"margin\"><wp14:pctWidth>{width}</wp14:pctWidth>\
         </wp14:sizeRelH></wp:anchor></w:drawing></w:r></w:p></w:body>"
    );
    found(
        &document(w, relationship, &body, None),
        OfficeVersion::Microsoft365,
    )
    .into_iter()
    .filter(|(_, path)| path.ends_with("wp14:pctWidth[1]"))
    .map(|(code, _)| code)
    .collect()
}

#[test]
fn a_relative_width_is_a_percentage_in_a_strict_file() {
    assert_eq!(relative_width(true, "36%"), []);
    assert_eq!(
        relative_width(true, "36000"),
        [ErrorCode::TransitionalOnlyValue]
    );
    assert_eq!(relative_width(false, "36000"), []);
    assert_eq!(
        relative_width(false, "36%"),
        [ErrorCode::InvalidElementValue]
    );
}

/// The errors at `target` in the text of a locked canvas's shape whose one paragraph holds
/// `content`, in a file of the class `strict` declares, each path from the paragraph.
fn math_findings(strict: bool, target: OfficeVersion, content: &str) -> Vec<(ErrorCode, String)> {
    let (relationship, w, base) = if strict {
        (
            STRICT_OFFICE_DOCUMENT,
            STRICT_W,
            "http://purl.oclc.org/ooxml",
        )
    } else {
        (OFFICE_DOCUMENT, W, "http://schemas.openxmlformats.org")
    };
    let year = if strict { "" } else { "2006/" };
    let canvas = format!("{base}/drawingml/{year}lockedCanvas");
    let body = format!(
        "<w:body xmlns:wp=\"{base}/drawingml/{year}wordprocessingDrawing\" \
         xmlns:a=\"{base}/drawingml/{year}main\" xmlns:lc=\"{canvas}\" \
         xmlns:m=\"{base}/officeDocument/{year}math\" xmlns:a14=\"{A14}\">\
         <w:p><w:r><w:drawing><wp:inline><a:graphic><a:graphicData uri=\"{canvas}\">\
         <lc:lockedCanvas><a:sp><a:txSp><a:txBody><a:bodyPr/><a:p>{content}</a:p>\
         </a:txBody></a:txSp></a:sp></lc:lockedCanvas></a:graphicData></a:graphic></wp:inline>\
         </w:drawing></w:r></w:p></w:body>"
    );
    found(&document(w, relationship, &body, None), target)
        .into_iter()
        .filter_map(|(code, path)| {
            path.split_once("/a:p[1]/")
                .map(|(_, inside)| (code, inside.to_owned()))
        })
        .collect()
}

#[test]
fn an_equation_in_a_drawing_text_gets_no_error_in_either_class_at_any_target() {
    let inline = "<a14:m><m:oMath><m:r><m:t>x</m:t></m:r></m:oMath></a14:m>";
    let paragraph =
        "<a14:m><m:oMathPara><m:oMath><m:r><m:t>x</m:t></m:r></m:oMath></m:oMathPara></a14:m>";
    let block = format!(
        "<mc:AlternateContent><mc:Choice Requires=\"a14\">{paragraph}</mc:Choice>\
         <mc:Fallback><a:r><a:t>x</a:t></a:r></mc:Fallback></mc:AlternateContent>"
    );
    for strict in [false, true] {
        for target in TARGETS {
            for content in [inline, paragraph, &block] {
                assert_eq!(
                    math_findings(strict, target, content),
                    [],
                    "{strict} {target:?} {content}"
                );
            }
        }
    }
}

#[test]
fn another_element_in_the_place_of_an_equation_is_reported() {
    for strict in [false, true] {
        for target in TARGETS {
            assert_eq!(
                math_findings(strict, target, "<a14:m><a:r><a:t>x</a:t></a:r></a14:m>"),
                [(ErrorCode::InvalidChild, "a14:m[1]".to_owned())],
                "{strict} {target:?}"
            );
        }
    }
}

#[test]
fn an_equation_in_a_drawing_text_is_checked_against_the_math_schema() {
    for strict in [false, true] {
        for target in TARGETS {
            assert_eq!(
                math_findings(
                    strict,
                    target,
                    "<a14:m><m:oMath><m:t>x</m:t></m:oMath></a14:m>"
                ),
                [(ErrorCode::InvalidChild, "a14:m[1]/m:oMath[1]".to_owned())],
                "{strict} {target:?}"
            );
        }
    }
}

/// The errors of a document of the class `strict` declares whose body holds `content`.
fn body_findings(strict: bool, target: OfficeVersion, content: &str) -> Vec<(ErrorCode, String)> {
    let (relationship, w, math) = if strict {
        (STRICT_OFFICE_DOCUMENT, STRICT_W, STRICT_MATH)
    } else {
        (OFFICE_DOCUMENT, W, MATH)
    };
    let body = format!("<w:body xmlns:m=\"{math}\">{content}</w:body>");
    found(&document(w, relationship, &body, None), target)
}

/// The errors of a document of the class `strict` declares whose body holds a table with
/// `grid` in its grid and `content` after it.
fn table_findings(
    strict: bool,
    target: OfficeVersion,
    grid: &str,
    content: &str,
) -> Vec<(ErrorCode, String)> {
    let table = format!("<w:tbl><w:tblPr/><w:tblGrid>{grid}</w:tblGrid>{content}</w:tbl><w:p/>");
    body_findings(strict, target, &table)
}

#[test]
fn math_among_a_tables_rows_and_a_rows_cells_gets_no_error_in_either_class_at_any_target() {
    let cell = "<w:tc><w:p/></w:tc>";
    let row = format!("<w:tr>{cell}</w:tr>");
    let inline = "<m:oMath><m:r><m:t>x</m:t></m:r></m:oMath>";
    let paragraph = format!("<m:oMathPara>{inline}</m:oMathPara>");
    for math in [inline, &paragraph] {
        let rows = format!("{row}{math}{row}{math}");
        let cells = format!("{cell}{math}{cell}{math}");
        for content in [
            rows.clone(),
            format!("<w:sdt><w:sdtContent>{rows}</w:sdtContent></w:sdt>"),
            format!("<w:customXml w:element=\"y\">{rows}</w:customXml>"),
            format!("<w:tr>{cells}</w:tr>"),
            format!("<w:tr><w:sdt><w:sdtContent>{cells}</w:sdtContent></w:sdt></w:tr>"),
            format!("<w:tr><w:customXml w:element=\"y\">{cells}</w:customXml></w:tr>"),
        ] {
            for strict in [false, true] {
                for target in TARGETS {
                    assert_eq!(
                        table_findings(strict, target, "", &content),
                        [],
                        "{strict} {target:?} {content}"
                    );
                }
            }
        }
    }
}

#[test]
fn math_in_a_tables_grid_or_a_rows_properties_is_reported() {
    let table = "/word/document.xml /w:document[1]/w:body[1]/w:tbl[1]";
    for math in ["<m:oMath/>", "<m:oMathPara><m:oMath/></m:oMathPara>"] {
        let row = format!("<w:tr><w:trPr>{math}</w:trPr><w:tc><w:p/></w:tc></w:tr>");
        for strict in [false, true] {
            for target in TARGETS {
                assert_eq!(
                    table_findings(strict, target, math, &row),
                    [
                        (ErrorCode::InvalidChild, format!("{table}/w:tblGrid[1]")),
                        (
                            ErrorCode::InvalidChild,
                            format!("{table}/w:tr[1]/w:trPr[1]")
                        ),
                    ],
                    "{strict} {target:?} {math}"
                );
            }
        }
    }
}

/// The errors of a document of the class `strict` declares that holds `math` between two
/// paragraphs in every parent of blocks: the body, a cell, a content control, a custom XML
/// element, a text box, a header, a footer, a footnote, an endnote and a comment. A Strict
/// file's text box holds `wne:txbxContent` in place of `w:txbxContent`.
fn blocks_findings(strict: bool, target: OfficeVersion, math: &str) -> Vec<(ErrorCode, String)> {
    let (w, base, year, math_namespace) = if strict {
        (STRICT_W, "http://purl.oclc.org/ooxml", "", STRICT_MATH)
    } else {
        (W, "http://schemas.openxmlformats.org", "2006/", MATH)
    };
    let text_box = if strict { "wne" } else { "w" };
    let relationships = format!("{base}/officeDocument/{year}relationships");
    let blocks = format!("<w:p/>{math}<w:p/>");
    let body = format!(
        "<w:body xmlns:m=\"{math_namespace}\" xmlns:wne=\"{WNE}\" xmlns:a=\"{base}/drawingml/{year}main\" \
         xmlns:wp=\"{base}/drawingml/{year}wordprocessingDrawing\">{blocks}\
         <w:tbl><w:tblPr/><w:tblGrid/><w:tr><w:tc>{blocks}</w:tc></w:tr></w:tbl>\
         <w:sdt><w:sdtContent>{blocks}</w:sdtContent></w:sdt>\
         <w:customXml w:element=\"y\">{blocks}</w:customXml>\
         <w:p><w:r><w:drawing><wp:inline><wp:extent cx=\"1\" cy=\"1\"/>\
         <wp:docPr id=\"1\" name=\"x\"/><a:graphic><a:graphicData uri=\"{WPS}\"><wps:wsp>\
         <wps:cNvSpPr/><wps:spPr/><wps:txbx><{text_box}:txbxContent>{blocks}\
         </{text_box}:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>\
         </w:body>"
    );
    let mut package = document(w, &format!("{relationships}/officeDocument"), &body, None);
    let main = PartName::new("/word/document.xml").unwrap();
    for (kind, root, content) in [
        ("header", "hdr", blocks.clone()),
        ("footer", "ftr", blocks.clone()),
        (
            "footnotes",
            "footnotes",
            format!("<w:footnote w:id=\"1\">{blocks}</w:footnote>"),
        ),
        (
            "endnotes",
            "endnotes",
            format!("<w:endnote w:id=\"1\">{blocks}</w:endnote>"),
        ),
        (
            "comments",
            "comments",
            format!("<w:comment w:id=\"1\" w:author=\"x\">{blocks}</w:comment>"),
        ),
    ] {
        let part = PartName::new(&format!("/word/{kind}.xml")).unwrap();
        let xml =
            format!("<w:{root} xmlns:w=\"{w}\" xmlns:m=\"{math_namespace}\">{content}</w:{root}>");
        let content_type =
            format!("application/vnd.openxmlformats-officedocument.wordprocessingml.{kind}+xml");
        package
            .set_part_bytes(&part, &content_type, xml.as_bytes())
            .unwrap();
        package
            .relate(Some(&main), &part, &format!("{relationships}/{kind}"))
            .unwrap();
    }
    found(&package, target)
}

#[test]
fn math_among_the_blocks_of_a_body_a_cell_and_the_other_containers_gets_no_error() {
    let inline = "<m:oMath><m:r><m:t>x</m:t></m:r></m:oMath>";
    let paragraph = format!("<m:oMathPara>{inline}</m:oMathPara>");
    for math in [inline, &paragraph] {
        for strict in [false, true] {
            for target in TARGETS {
                assert_eq!(
                    blocks_findings(strict, target, math),
                    [],
                    "{strict} {target:?} {math}"
                );
            }
        }
    }
}

#[test]
fn math_among_blocks_is_checked_against_the_math_schema_in_each_container() {
    let body = "/word/document.xml /w:document[1]/w:body[1]";
    for (strict, text_box) in [(false, "w"), (true, "wne")] {
        let mut expected = [
            body.to_owned(),
            format!("{body}/w:tbl[1]/w:tr[1]/w:tc[1]"),
            format!("{body}/w:sdt[1]/w:sdtContent[1]"),
            format!("{body}/w:customXml[1]"),
            format!(
                "{body}/w:p[3]/w:r[1]/w:drawing[1]/wp:inline[1]/a:graphic[1]/a:graphicData[1]\
                 /wps:wsp[1]/wps:txbx[1]/{text_box}:txbxContent[1]"
            ),
            "/word/header.xml /w:hdr[1]".to_owned(),
            "/word/footer.xml /w:ftr[1]".to_owned(),
            "/word/footnotes.xml /w:footnotes[1]/w:footnote[1]".to_owned(),
            "/word/endnotes.xml /w:endnotes[1]/w:endnote[1]".to_owned(),
            "/word/comments.xml /w:comments[1]/w:comment[1]".to_owned(),
        ]
        .map(|parent| (ErrorCode::InvalidChild, format!("{parent}/m:oMath[1]")));
        expected.sort_by(|left, right| left.1.cmp(&right.1));
        for target in TARGETS {
            let mut findings = blocks_findings(strict, target, "<m:oMath><m:t>x</m:t></m:oMath>");
            findings.sort_by(|left, right| left.1.cmp(&right.1));
            assert_eq!(findings, expected, "{strict} {target:?}");
        }
    }
}

#[test]
fn math_in_a_sections_or_a_tables_properties_is_still_reported() {
    let body = "/word/document.xml /w:document[1]/w:body[1]";
    for math in ["<m:oMath/>", "<m:oMathPara><m:oMath/></m:oMathPara>"] {
        let content = format!(
            "<w:tbl><w:tblPr>{math}</w:tblPr><w:tblGrid/></w:tbl><w:p/><w:sectPr>{math}</w:sectPr>"
        );
        for strict in [false, true] {
            for target in TARGETS {
                assert_eq!(
                    body_findings(strict, target, &content),
                    [
                        (
                            ErrorCode::InvalidChild,
                            format!("{body}/w:tbl[1]/w:tblPr[1]")
                        ),
                        (ErrorCode::InvalidChild, format!("{body}/w:sectPr[1]")),
                    ],
                    "{strict} {target:?} {math}"
                );
            }
        }
    }
}

/// The errors of a document of the class `strict` declares with a comments part whose one
/// comment holds `content` between two paragraphs.
fn comment_findings(
    strict: bool,
    target: OfficeVersion,
    content: &str,
) -> Vec<(ErrorCode, String)> {
    let (relationship, relationships, w) = if strict {
        (
            STRICT_OFFICE_DOCUMENT,
            "http://purl.oclc.org/ooxml/officeDocument/relationships",
            STRICT_W,
        )
    } else {
        (
            OFFICE_DOCUMENT,
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
            W,
        )
    };
    let mut package = document(w, relationship, "<w:body><w:p/></w:body>", None);
    let main = PartName::new("/word/document.xml").unwrap();
    let part = PartName::new("/word/comments.xml").unwrap();
    let xml = format!(
        "<w:comments xmlns:w=\"{w}\"><w:comment w:id=\"1\" w:author=\"x\"><w:p/>{content}<w:p/>\
         </w:comment></w:comments>"
    );
    package
        .set_part_bytes(
            &part,
            "application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml",
            xml.as_bytes(),
        )
        .unwrap();
    package
        .relate(Some(&main), &part, &format!("{relationships}/comments"))
        .unwrap();
    found(&package, target)
}

#[test]
fn tracked_changes_and_range_marks_among_a_comments_blocks_get_no_error() {
    let custom = "<w:customXml w:element=\"y\"><w:p/></w:customXml>";
    let ranged = |kind: &str, id: u8, content: &str| {
        format!(
            "<w:move{kind}RangeStart w:id=\"{id}\" w:author=\"x\" \
             w:date=\"2026-01-01T00:00:00Z\" w:name=\"m\"/>{content}\
             <w:move{kind}RangeEnd w:id=\"{id}\"/>"
        )
    };
    let moved =
        |from: &str, to: &str| format!("{}{}", ranged("From", 2, from), ranged("To", 3, to));
    let marked = |kind: &str| {
        format!(
            "<w:customXml{kind}RangeStart w:id=\"4\" w:author=\"x\"/>{custom}\
             <w:customXml{kind}RangeEnd w:id=\"4\"/>"
        )
    };
    let mut contents = ["ins", "del", "moveFrom", "moveTo"]
        .map(|kind| {
            format!("<w:{kind} w:id=\"2\" w:author=\"x\"><w:r><w:t>x</w:t></w:r></w:{kind}>")
        })
        .to_vec();
    contents.extend([
        moved("<w:p/>", "<w:p/>"),
        marked("Ins"),
        marked("Del"),
        moved(&marked("MoveFrom"), "<w:p/>"),
        moved("<w:p/>", &marked("MoveTo")),
    ]);
    for content in &contents {
        for strict in [false, true] {
            for target in TARGETS {
                assert_eq!(
                    comment_findings(strict, target, content),
                    [],
                    "{strict} {target:?} {content}"
                );
            }
        }
    }
}

#[test]
fn a_tracked_change_among_a_comments_blocks_is_checked_against_its_type() {
    for kind in ["ins", "del", "moveFrom", "moveTo"] {
        let content = format!("<w:{kind} w:id=\"2\" w:author=\"x\"><w:p/></w:{kind}>");
        for strict in [false, true] {
            for target in TARGETS {
                assert_eq!(
                    comment_findings(strict, target, &content),
                    [(
                        ErrorCode::InvalidChild,
                        format!("/word/comments.xml /w:comments[1]/w:comment[1]/w:{kind}[1]")
                    )],
                    "{strict} {target:?} {kind}"
                );
            }
        }
    }
}

#[test]
fn a_move_range_start_alone_in_a_comment_gets_only_the_semantic_findings() {
    let start = "<w:moveFromRangeStart w:id=\"2\" w:author=\"x\" \
                 w:date=\"2026-01-01T00:00:00Z\" w:name=\"m\"/>";
    let path = "/word/comments.xml /w:comments[1]/w:comment[1]/w:moveFromRangeStart[1]";
    for strict in [false, true] {
        for target in TARGETS {
            assert_eq!(
                comment_findings(strict, target, start),
                [
                    (ErrorCode::RangeStartWithoutEnd, path.to_owned()),
                    (ErrorCode::CounterpartNotFound, path.to_owned()),
                ],
                "{strict} {target:?}"
            );
        }
    }
}

#[test]
fn an_element_no_block_container_takes_is_still_reported_in_a_comment() {
    for strict in [false, true] {
        for target in TARGETS {
            assert_eq!(
                comment_findings(strict, target, "<w:sectPr/>"),
                [(
                    ErrorCode::InvalidChild,
                    "/word/comments.xml /w:comments[1]/w:comment[1]".to_owned()
                )],
                "{strict} {target:?}"
            );
        }
    }
}

/// A custom XML element with `attributes` in each place it stands, among a body's blocks, a
/// paragraph's runs, a table's rows, a row's cells and a ruby's text: the body's content and
/// the element's path.
fn custom_xml_places(attributes: &str) -> [(String, String); 5] {
    let custom = |content: &str| format!("<w:customXml{attributes}>{content}</w:customXml>");
    let run = custom("<w:r><w:t>x</w:t></w:r>");
    let cell = "<w:tc><w:p/></w:tc>";
    let table = |rows: &str| format!("<w:tbl><w:tblPr/><w:tblGrid/>{rows}</w:tbl><w:p/>");
    [
        (custom("<w:p/>"), ""),
        (format!("<w:p>{run}</w:p>"), "/w:p[1]"),
        (table(&custom(&format!("<w:tr>{cell}</w:tr>"))), "/w:tbl[1]"),
        (
            table(&format!("<w:tr>{}</w:tr>", custom(cell))),
            "/w:tbl[1]/w:tr[1]",
        ),
        (
            format!(
                "<w:p><w:r><w:ruby><w:rubyPr><w:rubyAlign w:val=\"center\"/><w:hps w:val=\"10\"/>\
                 <w:hpsRaise w:val=\"10\"/><w:hpsBaseText w:val=\"10\"/><w:lid w:val=\"ja-JP\"/>\
                 </w:rubyPr><w:rt>{run}</w:rt><w:rubyBase><w:r><w:t>x</w:t></w:r></w:rubyBase>\
                 </w:ruby></w:r></w:p>"
            ),
            "/w:p[1]/w:r[1]/w:ruby[1]/w:rt[1]",
        ),
    ]
    .map(|(content, parent)| {
        (
            content,
            format!("/word/document.xml /w:document[1]/w:body[1]{parent}/w:customXml[1]"),
        )
    })
}

#[test]
fn a_custom_xml_element_with_its_name_and_namespace_gets_no_error() {
    for attributes in [" w:element=\"y\"", " w:uri=\"urn:x\" w:element=\"y\""] {
        for (content, path) in custom_xml_places(attributes) {
            for strict in [false, true] {
                for target in TARGETS {
                    assert_eq!(
                        body_findings(strict, target, &content),
                        [],
                        "{strict} {target:?} {path} {attributes}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_custom_xml_element_with_no_name_a_wrong_one_or_another_attribute_gets_one_error() {
    for (attributes, code) in [
        ("", ErrorCode::MissingRequiredAttribute),
        (" w:uri=\"urn:x\"", ErrorCode::MissingRequiredAttribute),
        (" w:element=\"1 x\"", ErrorCode::InvalidAttributeValue),
        (
            " w:element=\"y\" w:bogus=\"z\"",
            ErrorCode::UndeclaredAttribute,
        ),
    ] {
        for (content, path) in custom_xml_places(attributes) {
            for strict in [false, true] {
                for target in TARGETS {
                    assert_eq!(
                        body_findings(strict, target, &content),
                        [(code, path.clone())],
                        "{strict} {target:?} {attributes}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_custom_xml_element_and_its_attribute_refuse_the_same_name() {
    let properties = "<w:customXmlPr><w:attr w:name=\"1 x\" w:val=\"z\"/></w:customXmlPr>";
    let content = format!("<w:customXml w:element=\"1 x\">{properties}<w:p/></w:customXml>");
    let path = "/word/document.xml /w:document[1]/w:body[1]/w:customXml[1]";
    for strict in [false, true] {
        for target in TARGETS {
            assert_eq!(
                body_findings(strict, target, &content),
                [
                    (ErrorCode::InvalidAttributeValue, path.to_owned()),
                    (
                        ErrorCode::InvalidAttributeValue,
                        format!("{path}/w:customXmlPr[1]/w:attr[1]")
                    ),
                ],
                "{strict} {target:?}"
            );
        }
    }
}

#[test]
fn a_smart_tag_with_a_wrong_name_or_none_gets_one_error_and_with_a_right_one_none() {
    let path = "/word/document.xml /w:document[1]/w:body[1]/w:p[1]/w:smartTag[1]";
    for (attributes, code) in [
        (
            " w:uri=\"urn:x\" w:element=\"1 x\"",
            Some(ErrorCode::InvalidAttributeValue),
        ),
        (" w:uri=\"urn:x\" w:element=\"y\"", None),
        (" w:uri=\"1 x\" w:element=\"y\"", None),
        (
            " w:uri=\"urn:x\"",
            Some(ErrorCode::MissingRequiredAttribute),
        ),
    ] {
        let content = format!("<w:p><w:smartTag{attributes}><w:r/></w:smartTag></w:p>");
        let expected: Vec<_> = code
            .map(|error| (error, path.to_owned()))
            .into_iter()
            .collect();
        for strict in [false, true] {
            for target in TARGETS {
                assert_eq!(
                    body_findings(strict, target, &content),
                    expected,
                    "{strict} {target:?} {attributes}"
                );
            }
        }
    }
}

/// The errors in a newer chart whose histogram series holds `bin` in its `cx:binning` and whose
/// Pareto line holds `axis`, each with the last step of its path.
fn extended_chart_findings(
    target: OfficeVersion,
    bin: &str,
    axis: &str,
) -> Vec<(ErrorCode, String)> {
    let mut package = document(W, OFFICE_DOCUMENT, "<w:body/>", None);
    let main = PartName::new("/word/document.xml").unwrap();
    let chart = PartName::new("/word/charts/chartEx1.xml").unwrap();
    let xml = format!(
        "<cx:chartSpace xmlns:cx=\"{CHARTEX}\"><cx:chartData><cx:data id=\"0\"><cx:numDim type=\"val\">\
         <cx:f>A1:A2</cx:f></cx:numDim></cx:data></cx:chartData><cx:chart><cx:plotArea>\
         <cx:plotAreaRegion><cx:series layoutId=\"clusteredColumn\"><cx:layoutPr>\
         <cx:binning intervalClosed=\"r\">{bin}</cx:binning></cx:layoutPr></cx:series>\
         <cx:series layoutId=\"paretoLine\">{axis}</cx:series></cx:plotAreaRegion>\
         </cx:plotArea></cx:chart></cx:chartSpace>"
    );
    package
        .set_part_bytes(&chart, EXTENDED_CHART, xml.as_bytes())
        .unwrap();
    package
        .relate(Some(&main), &chart, EXTENDED_CHART_RELATIONSHIP)
        .unwrap();
    found(&package, target)
        .into_iter()
        .filter(|(_, path)| path.starts_with(chart.as_str()))
        .map(|(code, path)| {
            let step = path.rsplit('/').next().unwrap_or_default().to_owned();
            (code, step)
        })
        .collect()
}

#[test]
fn a_bin_size_a_bin_count_and_an_axis_id_with_their_number_in_val_get_no_error() {
    for target in [OfficeVersion::Office2016, OfficeVersion::Microsoft365] {
        for bin in ["<cx:binSize val=\"2.5\"/>", "<cx:binCount val=\"2\"/>"] {
            assert_eq!(
                extended_chart_findings(target, bin, "<cx:axisId val=\"2\"/>"),
                [],
                "{target:?} {bin}"
            );
        }
    }
}

#[test]
fn a_bin_size_a_bin_count_and_an_axis_id_with_their_number_as_text_are_reported() {
    for target in [OfficeVersion::Office2016, OfficeVersion::Microsoft365] {
        for (bin, step) in [
            ("<cx:binSize>2</cx:binSize>", "cx:binSize[1]"),
            ("<cx:binCount>2</cx:binCount>", "cx:binCount[1]"),
        ] {
            let expected: Vec<_> = [step, "cx:axisId[1]"]
                .into_iter()
                .map(|at| (ErrorCode::MissingRequiredAttribute, at.to_owned()))
                .collect();
            assert_eq!(
                extended_chart_findings(target, bin, "<cx:axisId>2</cx:axisId>"),
                expected,
                "{target:?} {bin}"
            );
        }
    }
}

#[test]
fn a_val_that_is_no_number_of_its_type_is_reported() {
    let found = extended_chart_findings(
        OfficeVersion::Microsoft365,
        "<cx:binCount val=\"2.5\"/>",
        "<cx:axisId val=\"-1\"/>",
    );
    let steps: Vec<&str> = found.iter().map(|(_, step)| step.as_str()).collect();
    assert_eq!(steps, ["cx:binCount[1]", "cx:axisId[1]"], "{found:?}");
}
