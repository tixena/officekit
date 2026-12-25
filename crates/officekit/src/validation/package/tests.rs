use std::path::Path;

use officekit_markup::wordprocessing::{StyleDefinitions, write};
use officekit_xml::element::Document as XmlDocument;
use officekit_xml::name::OfficeVersion;
use officekit_xml::packaging::package::{DECLARATION, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::ready::ready_now;
use officekit_xml::write::{Scope, WriteOptions};
use os_shim::mock::MemorySystem;

use super::check;
use crate::docx::Docx;
use crate::parts::kinds::{PresentationKind, WordprocessingKind};
use crate::pptx::Pptx;
use crate::validation::error::{ErrorCode, Errors, Finding, ValidationError};
use crate::validation::validator::Validator;

const DOCUMENT: &str = r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body/></w:document>"#;
const IMAGE_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";
const LAYOUT: &str = "application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml";
const LAYOUT_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout";
const LAYOUT_XML: &str =
    r#"<p:sldLayout xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"/>"#;
const MAIN: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
const OFFICE_DOCUMENT: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
const SLIDE: &str = "application/vnd.openxmlformats-officedocument.presentationml.slide+xml";
const SLIDE_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide";
const SLIDE_XML: &str =
    r#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"/>"#;
const STYLES: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml";
const STYLES_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles";
const STYLES_XML: &str =
    r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"/>"#;

/// One part the main part relates to: its name, content type, relationship
/// type, and XML.
type Related<'part> = (&'part str, &'part str, &'part str, &'part str);

fn codes(errors: &[ValidationError]) -> Vec<ErrorCode> {
    errors.iter().map(|error| error.code).collect()
}

fn names(error: &ValidationError) -> (Option<&str>, Option<&str>) {
    (
        error.part.as_ref().map(PartName::as_str),
        error.related_part.as_ref().map(PartName::as_str),
    )
}

/// The package pass's errors on `package`, saved to and read back from a
/// memory filesystem.
fn package_errors(package: &Package) -> Vec<ValidationError> {
    let mut errors = Errors::new(0);
    check(&reopened(package), OfficeVersion::Microsoft365, &mut errors);
    errors.into_vec()
}

fn reopened(package: &Package) -> Package {
    let system = MemorySystem::new().with_dir("/out").unwrap();
    ready_now(package.save(&system, Path::new("/out/test.docx"))).unwrap();
    ready_now(Package::open(&system, Path::new("/out/test.docx"))).unwrap()
}

/// `package` saved and read back with the relationship part of `source`
/// replaced by `entries`, so they parse as a file gives them.
fn with_relationship_entries(package: &Package, source: &PartName, entries: &str) -> Package {
    let mut written = package.duplicate().unwrap();
    written
        .set_part_bytes(
            &PartName::new(&source.relationships_part()).unwrap(),
            "application/vnd.openxmlformats-package.relationships+xml",
            format!("<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{entries}</Relationships>").as_bytes(),
        )
        .unwrap();
    Package::from_bytes(written.to_bytes().unwrap()).unwrap()
}

/// A Word document whose main part, `/word/document.xml`, relates to each of
/// `related`.
fn word(related: &[Related<'_>]) -> Package {
    let mut package = Package::new();
    let main = PartName::new("/word/document.xml").unwrap();
    package
        .set_part_bytes(&main, MAIN, DOCUMENT.as_bytes())
        .unwrap();
    package.relate(None, &main, OFFICE_DOCUMENT).unwrap();
    for (name, content_type, relationship_type, xml) in related {
        let part = PartName::new(name).unwrap();
        package
            .set_part_bytes(&part, content_type, xml.as_bytes())
            .unwrap();
        package
            .relate(Some(&main), &part, relationship_type)
            .unwrap();
    }
    package
}

#[test]
fn a_docx_without_its_main_part_lacks_its_required_part() {
    let mut package = Package::new();
    // The extension's Default keeps the main part's content type after the
    // part is gone, so the relationship still names a word-processing document.
    let main = PartName::new("/word/document.main").unwrap();
    package
        .set_part_bytes(&main, MAIN, DOCUMENT.as_bytes())
        .unwrap();
    package.remove_part(&main).unwrap();
    package.relate(None, &main, OFFICE_DOCUMENT).unwrap();
    let errors = package_errors(&package);
    assert_eq!(codes(&errors), [ErrorCode::MissingRequiredPart]);
    assert_eq!(names(&errors[0]), (None, None));
    assert_eq!(
        errors[0].line(),
        "package MissingRequiredPart: the required part MainDocumentPart is missing"
    );
}

#[test]
fn a_second_styles_relationship_is_a_duplicate() {
    for second in ["/word/styles.xml", "/word/styles2.xml"] {
        let package = word(&[
            ("/word/styles.xml", STYLES, STYLES_TYPE, STYLES_XML),
            (second, STYLES, STYLES_TYPE, STYLES_XML),
        ]);
        let errors = package_errors(&package);
        assert_eq!(codes(&errors), [ErrorCode::DuplicatePart], "{second}");
        assert_eq!(names(&errors[0]), (Some("/word/document.xml"), None));
        assert_eq!(
            errors[0].message,
            "the part /word/document.xml can relate to only one StyleDefinitionsPart"
        );
    }
}

/// The package pass's errors on a new presentation of one slide related to `layouts` layouts.
fn slide_errors(layouts: usize) -> Vec<ValidationError> {
    let pptx = Pptx::new(PresentationKind::Presentation).unwrap();
    let mut package = pptx.package().duplicate().unwrap();
    let slide = PartName::new("/ppt/slides/slide1.xml").unwrap();
    package
        .set_part_bytes(&slide, SLIDE, SLIDE_XML.as_bytes())
        .unwrap();
    package
        .relate(Some(pptx.presentation_part()), &slide, SLIDE_TYPE)
        .unwrap();
    for number in 0..layouts {
        let layout = PartName::new(&format!("/ppt/slideLayouts/added{number}.xml")).unwrap();
        package
            .set_part_bytes(&layout, LAYOUT, LAYOUT_XML.as_bytes())
            .unwrap();
        package.relate(Some(&slide), &layout, LAYOUT_TYPE).unwrap();
    }
    package_errors(&package)
}

#[test]
fn a_slide_relates_to_exactly_one_layout() {
    let lines = |layouts| {
        slide_errors(layouts)
            .iter()
            .map(ValidationError::line)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        lines(0),
        [
            "/ppt/slides/slide1.xml: package MissingRequiredPart: the required part SlideLayoutPart is missing"
        ]
    );
    assert_eq!(lines(1), [""; 0]);
    assert_eq!(
        lines(2),
        [
            "/ppt/slides/slide1.xml: package DuplicatePart: the part /ppt/slides/slide1.xml can relate to only one SlideLayoutPart"
        ]
    );
}

#[test]
fn the_main_document_cannot_relate_to_a_slide() {
    let mut package = word(&[("/ppt/slides/slide1.xml", SLIDE, SLIDE_TYPE, SLIDE_XML)]);
    let layout = PartName::new("/ppt/slideLayouts/slideLayout1.xml").unwrap();
    package
        .set_part_bytes(&layout, LAYOUT, LAYOUT_XML.as_bytes())
        .unwrap();
    let slide = PartName::new("/ppt/slides/slide1.xml").unwrap();
    package.relate(Some(&slide), &layout, LAYOUT_TYPE).unwrap();
    let errors = package_errors(&package);
    assert_eq!(codes(&errors), [ErrorCode::PartNotAllowed]);
    assert_eq!(
        names(&errors[0]),
        (Some("/word/document.xml"), Some("/ppt/slides/slide1.xml"))
    );
    assert_eq!(
        errors[0].line(),
        "/word/document.xml: package PartNotAllowed: the part /word/document.xml cannot relate to the part /ppt/slides/slide1.xml"
    );
    // The empty slide fails the schema pass, which comes second, under the same cap.
    let validator = Validator::new(OfficeVersion::Microsoft365);
    let all = validator.validate(&reopened(&package), false).errors;
    assert_eq!(all.first(), errors.first());
    assert!(all.len() > 1, "{all:?}");
    assert!(
        all.iter()
            .skip(1)
            .all(|error| error.code.kind() == Finding::Schema),
        "{all:?}"
    );
    assert_eq!(
        validator
            .with_max_errors(1)
            .validate(&reopened(&package), false)
            .errors,
        errors
    );
}

/// A new presentation whose part `source` relates to an image, and the relationship's id.
fn presentation_with_image(source: &PartName) -> (Package, String) {
    let pptx = Pptx::new(PresentationKind::Presentation).unwrap();
    let mut package = pptx.package().duplicate().unwrap();
    let image = PartName::new("/ppt/media/bullet.png").unwrap();
    package
        .set_part_bytes(&image, "image/png", b"\x89PNG\r\n\x1a\n")
        .unwrap();
    let id = package.relate(Some(source), &image, IMAGE_TYPE).unwrap();
    (package, id)
}

// PowerPoint 365 does not open such a file as it is: it asks to repair it, and the repaired
// presentation shows the mark of a missing picture for each bullet (checked 25 December 2026).
#[test]
fn the_presentation_part_cannot_relate_to_the_image_of_a_picture_bullet() {
    let main = PartName::new("/ppt/presentation.xml").unwrap();
    let (mut package, id) = presentation_with_image(&main);
    let xml = format!(
        r#"<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"><p:notesSz cx="6858000" cy="9144000"/><p:defaultTextStyle><a:lvl1pPr><a:buBlip><a:blip r:embed="{id}"/></a:buBlip></a:lvl1pPr></p:defaultTextStyle></p:presentation>"#
    );
    package
        .set_part_bytes(
            &main,
            PresentationKind::Presentation.main_content_type(),
            xml.as_bytes(),
        )
        .unwrap();
    let errors = package_errors(&package);
    assert_eq!(codes(&errors), [ErrorCode::PartNotAllowed]);
    assert_eq!(
        names(&errors[0]),
        (Some("/ppt/presentation.xml"), Some("/ppt/media/bullet.png"))
    );
    assert_eq!(
        Validator::new(OfficeVersion::Microsoft365)
            .validate(&reopened(&package), false)
            .errors,
        errors
    );
}

#[test]
fn the_presentation_part_cannot_relate_to_a_slide_layout() {
    let pptx = Pptx::new(PresentationKind::Presentation).unwrap();
    let mut package = pptx.package().duplicate().unwrap();
    let layout = PartName::new("/ppt/slideLayouts/added.xml").unwrap();
    package
        .set_part_bytes(&layout, LAYOUT, LAYOUT_XML.as_bytes())
        .unwrap();
    package
        .relate(Some(pptx.presentation_part()), &layout, LAYOUT_TYPE)
        .unwrap();
    let errors = package_errors(&package);
    assert_eq!(codes(&errors), [ErrorCode::PartNotAllowed]);
    assert_eq!(
        names(&errors[0]),
        (
            Some("/ppt/presentation.xml"),
            Some("/ppt/slideLayouts/added.xml")
        )
    );
}

#[test]
fn a_slide_master_can_relate_to_an_image() {
    let master = PartName::new("/ppt/slideMasters/slideMaster1.xml").unwrap();
    let (package, _id) = presentation_with_image(&master);
    assert_eq!(package_errors(&package), []);
}

#[test]
fn a_standard_relationship_type_with_no_rule_is_an_unknown_part() {
    let package = word(&[
        (
            "/word/unknown.xml",
            "application/xml",
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/unknown",
            "<a/>",
        ),
        (
            "/word/custom.xml",
            "application/xml",
            "http://example.com/relationships/custom",
            "<a/>",
        ),
    ]);
    let errors = package_errors(&package);
    assert_eq!(codes(&errors), [ErrorCode::UnknownPartOfStandardType]);
    assert_eq!(
        names(&errors[0]),
        (Some("/word/document.xml"), Some("/word/unknown.xml"))
    );
}

#[test]
fn a_part_whose_content_type_contradicts_its_part_type_gets_no_schema_error() {
    let package = word(&[(
        "/word/styles.xml",
        "application/xml",
        STYLES_TYPE,
        r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:bogus/></w:styles>"#,
    )]);
    let reopened = reopened(&package);
    let errors = Validator::new(OfficeVersion::Microsoft365)
        .validate(&reopened, false)
        .errors;
    assert_eq!(codes(&errors), [ErrorCode::UnknownPartOfStandardType]);
    assert_eq!(
        names(&errors[0]),
        (Some("/word/document.xml"), Some("/word/styles.xml"))
    );
}

#[test]
fn a_clean_docx_has_no_error() {
    let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
    let main = docx.main_document_part().clone();
    let styles = PartName::new("/word/styles.xml").unwrap();
    let xml = XmlDocument::new(
        DECLARATION,
        write::style_definitions(&StyleDefinitions::default(), &mut Scope::default()),
    )
    .to_xml(WriteOptions::default());
    let package = docx.package_mut();
    package.set_part_bytes(&styles, STYLES, &xml).unwrap();
    package.relate(Some(&main), &styles, STYLES_TYPE).unwrap();
    assert_eq!(package_errors(docx.package()), []);
    assert_eq!(
        Validator::new(OfficeVersion::Microsoft365)
            .validate(&reopened(docx.package()), false)
            .errors,
        []
    );
}

#[test]
fn a_relationship_target_that_names_no_part_does_not_hide_the_others() {
    let master = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster";
    let deck = PartName::new("/ppt/presentation.xml").unwrap();
    let mut package = Package::new();
    package
        .set_part_bytes(
            &deck,
            "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml",
            b"<p:presentation xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"/>",
        )
        .unwrap();
    package.relate(None, &deck, OFFICE_DOCUMENT).unwrap();
    package
        .set_part_bytes(
            &PartName::new("/ppt/slideMasters/slideMaster1.xml").unwrap(),
            "application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml",
            b"<p:sldMaster xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"/>",
        )
        .unwrap();
    let entries = format!(
        r#"<Relationship Id="rId1" Type="{master}" Target="slideMasters/slideMaster1.xml"/><Relationship Id="rId2" Type="http://example.com/relationships/media" Target="media/"/>"#
    );
    let reread = with_relationship_entries(&package, &deck, &entries);
    let errors = package_errors(&reread);
    assert!(
        !codes(&errors).contains(&ErrorCode::MissingRequiredPart),
        "{errors:?}"
    );
}
