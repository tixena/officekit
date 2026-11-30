use core::slice;
#[cfg(feature = "transitional")]
use std::path::Path;

#[cfg(any(feature = "strict", feature = "transitional"))]
use crate::parts::document_settings;
#[cfg(feature = "transitional")]
use crate::parts::font_table;
#[cfg(feature = "transitional")]
use crate::parts::kinds::SpreadsheetKind;
use crate::parts::kinds::WordprocessingKind;
#[cfg(feature = "transitional")]
use crate::parts::theme;
use officekit_markup::drawing::StSchemeColorValMember;
#[cfg(feature = "transitional")]
use officekit_markup::drawing::{ColorContent, ColorScheme, Font, Theme};
#[cfg(feature = "strict")]
use officekit_markup::wordprocessing;
use officekit_markup::wordprocessing::{
    BlockContent, Document, DocumentBody, Paragraph, ParagraphContent, RunFonts, Text, TextRun,
    TextRunContent, ThemeFontMember,
};
#[cfg(feature = "transitional")]
use officekit_markup::wordprocessing::{DocumentSettings, ThemeColorMappings, ThemeFontLanguages};
use officekit_xml::conformance::ConformanceClass;
#[cfg(all(feature = "strict", feature = "transitional"))]
use officekit_xml::error::WriteError;
#[cfg(feature = "transitional")]
use officekit_xml::mc::MarkupCompatibility;
#[cfg(feature = "transitional")]
use officekit_xml::name::OfficeVersion;
use officekit_xml::packaging::error::PackageError;
use officekit_xml::packaging::package::{OpenOptions, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelationshipType, Target};
#[cfg(all(feature = "strict", feature = "transitional"))]
use officekit_xml::parse::parse;
#[cfg(feature = "transitional")]
use officekit_xml::ready::ready_now;
#[cfg(feature = "strict")]
use officekit_xml::write::{Layout, WriteOptions};
#[cfg(all(feature = "strict", feature = "transitional"))]
use os_shim::System as _;
#[cfg(feature = "transitional")]
use os_shim::mock::MemorySystem;

use super::Docx;
#[cfg(all(feature = "strict", feature = "transitional"))]
use crate::StrictRefusal;
use crate::compact::Comments;

#[cfg(any(feature = "strict", feature = "transitional"))]
const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
#[cfg(feature = "strict")]
const STRICT_W: &str = "http://purl.oclc.org/ooxml/wordprocessingml/main";

/// A Transitional main document whose run holds a block only Office 2015 understands, with a
/// fallback.
#[cfg(feature = "transitional")]
const ALTERNATE: &str = "<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\" xmlns:w16se=\"http://schemas.microsoft.com/office/word/2015/wordml/symex\"><w:body><w:p><w:r><mc:AlternateContent><mc:Choice Requires=\"w16se\"><w16se:symEx/></mc:Choice><mc:Fallback><w:t>x</w:t></mc:Fallback></mc:AlternateContent></w:r></w:p></w:body></w:document>";

/// A bibliography in a custom XML part, whose namespace Strict spells otherwise.
#[cfg(feature = "strict")]
const SOURCES: &str = "<b:Sources xmlns:b=\"http://schemas.openxmlformats.org/officeDocument/2006/bibliography\" SelectedStyle=\"\"/>";

/// A custom XML part no module knows.
#[cfg(any(feature = "strict", feature = "transitional"))]
const FOREIGN: &str = "<DocumentGeneration xmlns=\"http://example.org/generation\"><Field key=\"a\"/></DocumentGeneration>";

fn name(text: &str) -> PartName {
    PartName::new(text).unwrap()
}

#[cfg(any(feature = "strict", feature = "transitional"))]
fn text(package: &Package, part: &PartName) -> String {
    String::from_utf8(package.part_bytes(part).unwrap()).unwrap()
}

/// A package whose `officeDocument` relationship, in `class`'s spelling, names a main part of
/// `content_type`.
fn package_of(class: ConformanceClass, content_type: &str) -> Package {
    let mut package = Package::new();
    let main = name("/word/document.xml");
    package
        .set_part_bytes(&main, content_type, b"<w:document/>")
        .unwrap();
    package
        .relate(
            None,
            &main,
            RelationshipType::OFFICE_DOCUMENT.in_class(class),
        )
        .unwrap();
    package
}

/// A Word template as the demo templates are made: a main document, a font table whose font
/// names a character set by a code Strict has no name for, settings holding a compatibility
/// setting Strict has no form for, a custom XML part no module knows, and an image.
#[cfg(feature = "transitional")]
fn template() -> Package {
    use officekit_markup::wordprocessing::{
        CharacterSetSupportedByFont, CompatibilitySettings, DocumentSettings, FontTableRootElement,
        PropertiesForASingleFont, TwoDigitHexadecimalValue,
    };
    use officekit_xml::write::WriteOptions as PartWriteOptions;

    let mut charset = CharacterSetSupportedByFont::default();
    charset.val = Some(TwoDigitHexadecimalValue::from("FF".to_owned()));
    let mut font = PropertiesForASingleFont::default();
    font.character_set_supported_by_font = Some(Box::new(charset));
    font.name = Some(Box::from("Terminal"));
    let mut fonts = FontTableRootElement::default();
    fonts.properties_for_a_single_font = vec![font];
    let mut compatibility = CompatibilitySettings::default();
    compatibility.ignore_page_break_from_continuous_section_break = Some(Box::default());
    let mut settings = DocumentSettings::default();
    settings.compatibility_settings = Some(Box::new(compatibility));
    let mut package = Docx::new(WordprocessingKind::Document)
        .unwrap()
        .package()
        .duplicate()
        .unwrap();
    let main = name("/word/document.xml");
    let fonts_part = name("/word/fontTable.xml");
    font_table::store_transitional(
        &mut package,
        &fonts_part,
        &fonts,
        PartWriteOptions::default(),
    )
    .unwrap();
    package
        .relate(
            Some(&main),
            &fonts_part,
            RelationshipType::FONT_TABLE.transitional,
        )
        .unwrap();
    let settings_part = name("/word/settings.xml");
    document_settings::store_transitional(
        &mut package,
        &settings_part,
        &settings,
        PartWriteOptions::default(),
    )
    .unwrap();
    package
        .relate(
            Some(&main),
            &settings_part,
            RelationshipType::SETTINGS.transitional,
        )
        .unwrap();
    let image = name("/word/media/image1.png");
    package
        .set_part_bytes(&image, "image/png", "\u{89}PNG not really".as_bytes())
        .unwrap();
    package
        .relate(Some(&main), &image, RelationshipType::IMAGE.transitional)
        .unwrap();
    package
        .add_custom_xml(
            &main,
            FOREIGN.as_bytes(),
            "{6C9D1F4A-0000-4000-8000-000000000001}",
            &[],
        )
        .unwrap();
    package
}

/// A main document whose body holds a paragraph of `content`.
fn document_of(content: Vec<ParagraphContent>) -> Document {
    let mut paragraph = Paragraph::default();
    paragraph.content = content;
    let mut body = DocumentBody::default();
    body.content = vec![BlockContent::from(paragraph)];
    let mut document = Document::default();
    document.body = Some(Box::new(body));
    document
}

/// The paragraphs of the main document of `docx`.
fn paragraphs(docx: &Docx) -> Vec<Paragraph> {
    docx.main_document()
        .unwrap()
        .body
        .map_or_default(|body| body.content)
        .into_iter()
        .filter_map(|block| {
            if let BlockContent::Paragraph(found) = block {
                Some(*found)
            } else {
                None
            }
        })
        .collect()
}

/// A run holding `content`.
fn run_of(content: Vec<TextRunContent>) -> ParagraphContent {
    let mut run = TextRun::default();
    run.content = content;
    ParagraphContent::from(run)
}

/// Text of `value` with no `xml:space`.
fn text_of(value: &str) -> TextRunContent {
    let mut text = Text::default();
    text.value = Box::from(value);
    TextRunContent::from(text)
}

#[test]
fn a_new_document_holds_one_empty_paragraph_in_its_main_part() {
    let docx = Docx::new(WordprocessingKind::Template).unwrap();
    let main = name("/word/document.xml");
    assert_eq!(docx.package().part_names().unwrap(), slice::from_ref(&main));
    assert_eq!(docx.main_document_part(), &main);
    assert_eq!(docx.kind(), WordprocessingKind::Template);
    assert_eq!(docx.conformance_class(), ConformanceClass::Transitional);
    assert_eq!(
        docx.package().content_type(&main),
        Some(WordprocessingKind::Template.main_content_type())
    );
    let blocks = docx.main_document().unwrap().body.unwrap().content;
    assert_eq!(blocks, [BlockContent::from(Paragraph::default())]);
    let related = docx.package().related(None).unwrap();
    assert_eq!(related.len(), 1);
    assert_eq!(related[0].id, "rId1");
    assert_eq!(related[0].target, Target::Part(main));
    assert_eq!(
        related[0].type_uri,
        RelationshipType::OFFICE_DOCUMENT.transitional
    );
}

#[cfg(feature = "transitional")]
#[test]
fn a_main_part_of_another_file_type_is_a_content_type_error() {
    let package = package_of(
        ConformanceClass::Transitional,
        SpreadsheetKind::Workbook.main_content_type(),
    );
    let error = Docx::from_package(package, OpenOptions::default()).unwrap_err();
    assert!(
        matches!(&error, PackageError::ContentType { expected, found: Some(found), part }
            if *expected == "a WordprocessingML main part"
                && found == SpreadsheetKind::Workbook.main_content_type()
                && part.as_str() == "/word/document.xml"),
        "{error:?}"
    );
}

#[test]
fn a_package_without_a_main_part_is_a_missing_part_error() {
    let error = Docx::from_package(Package::new(), OpenOptions::default()).unwrap_err();
    assert!(
        matches!(&error, PackageError::MissingPart(part) if part.as_str() == "/_rels/.rels"),
        "{error:?}"
    );
}

#[cfg(feature = "transitional")]
#[test]
fn the_four_kinds_reopen_with_their_kind() {
    for kind in WordprocessingKind::ALL {
        let bytes = Docx::new(kind).unwrap().package().to_bytes().unwrap();
        let reopened = Docx::from_bytes(bytes, OpenOptions::default()).unwrap();
        assert_eq!(reopened.kind(), kind);
        assert_eq!(reopened.conformance_class(), ConformanceClass::Transitional);
    }
}

#[cfg(feature = "transitional")]
#[test]
fn options_are_those_the_file_was_opened_with() {
    let bytes = Docx::new(WordprocessingKind::Document)
        .unwrap()
        .package()
        .to_bytes()
        .unwrap();
    let mut options = OpenOptions::default();
    options.markup_compatibility = MarkupCompatibility::Process {
        target: OfficeVersion::Office2016,
    };
    assert_eq!(Docx::from_bytes(bytes, options).unwrap().options(), options);
}

#[cfg(feature = "transitional")]
#[test]
fn create_writes_the_new_document_through_the_system() {
    let system = MemorySystem::new().with_dir("/out").unwrap();
    let path = Path::new("/out/new.dotm");
    let created = ready_now(Docx::create(
        &system,
        path,
        WordprocessingKind::MacroEnabledTemplate,
    ))
    .unwrap();
    let opened = ready_now(Docx::open(&system, path, OpenOptions::default())).unwrap();
    assert_eq!(opened.kind(), WordprocessingKind::MacroEnabledTemplate);
    assert_eq!(
        opened.package().part_names().unwrap(),
        created.package().part_names().unwrap()
    );
}

#[cfg(not(feature = "transitional"))]
#[test]
fn a_transitional_file_is_refused_when_its_feature_is_off() {
    let bytes = Docx::new(WordprocessingKind::Document)
        .unwrap()
        .package()
        .to_bytes()
        .unwrap();
    let error = Docx::from_bytes(bytes, OpenOptions::default()).unwrap_err();
    assert!(
        matches!(
            error,
            PackageError::ClassNotEnabled(ConformanceClass::Transitional)
        ),
        "{error:?}"
    );
}

#[cfg(feature = "strict")]
#[test]
fn a_strict_file_opens_strict_when_its_feature_is_on() {
    let package = package_of(
        ConformanceClass::Strict,
        WordprocessingKind::Document.main_content_type(),
    );
    let docx = Docx::from_package(package, OpenOptions::default()).unwrap();
    assert_eq!(docx.conformance_class(), ConformanceClass::Strict);
    assert_eq!(docx.kind(), WordprocessingKind::Document);
}

#[cfg(not(feature = "strict"))]
#[test]
fn a_strict_file_is_refused_when_its_feature_is_off() {
    let package = package_of(
        ConformanceClass::Strict,
        WordprocessingKind::Document.main_content_type(),
    );
    let error = Docx::from_package(package, OpenOptions::default()).unwrap_err();
    assert!(
        matches!(
            error,
            PackageError::ClassNotEnabled(ConformanceClass::Strict)
        ),
        "{error:?}"
    );
}

#[cfg(feature = "transitional")]
#[test]
fn open_options_apply_to_the_parts_the_file_loads() {
    let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
    let main = docx.main_document_part().clone();
    docx.package_mut()
        .set_part_bytes(
            &main,
            WordprocessingKind::Document.main_content_type(),
            ALTERNATE.as_bytes(),
        )
        .unwrap();
    let bytes = docx.package().to_bytes().unwrap();
    let kept = Docx::from_bytes(bytes.clone(), OpenOptions::default())
        .unwrap()
        .main_document()
        .unwrap();
    let mut options = OpenOptions::default();
    options.markup_compatibility = MarkupCompatibility::Process {
        target: OfficeVersion::Office2010,
    };
    let processed = Docx::from_bytes(bytes, options)
        .unwrap()
        .main_document()
        .unwrap();
    assert_ne!(kept, processed);
    let mut written = Docx::new(WordprocessingKind::Document).unwrap();
    written.set_main_document(&processed).unwrap();
    let stored = text(written.package(), &main);
    assert!(stored.contains("<w:r><w:t>x</w:t></w:r>"), "{stored}");
    assert!(!stored.contains("AlternateContent"), "{stored}");
}

#[cfg(feature = "transitional")]
#[test]
fn a_save_in_the_class_read_writes_each_part_as_it_is() {
    let system = MemorySystem::new()
        .with_file("/in/template.docx", &template().to_bytes().unwrap())
        .unwrap()
        .with_dir("/out")
        .unwrap();
    let docx = ready_now(Docx::open(
        &system,
        Path::new("/in/template.docx"),
        OpenOptions::default(),
    ))
    .unwrap();
    let warnings =
        ready_now(docx.save_transitional(&system, Path::new("/out/saved.docx"))).unwrap();
    assert_eq!(warnings, []);
    let before = ready_now(Package::open(&system, Path::new("/in/template.docx"))).unwrap();
    let after = ready_now(Package::open(&system, Path::new("/out/saved.docx"))).unwrap();
    let names = before.part_names().unwrap();
    assert_eq!(after.part_names().unwrap(), names);
    for part in &names {
        assert_eq!(
            after.part_bytes(part).unwrap(),
            before.part_bytes(part).unwrap(),
            "{part}"
        );
    }
    assert_eq!(after.relationship_sets(), before.relationship_sets());
}

#[cfg(all(feature = "strict", feature = "transitional"))]
#[test]
fn a_strict_save_of_content_strict_has_no_form_for_fails_and_writes_nothing() {
    let system = MemorySystem::new()
        .with_file("/in/template.docx", &template().to_bytes().unwrap())
        .unwrap()
        .with_dir("/out")
        .unwrap();
    let docx = ready_now(Docx::open(
        &system,
        Path::new("/in/template.docx"),
        OpenOptions::default(),
    ))
    .unwrap();
    let path = Path::new("/out/strict.docx");
    let error = ready_now(docx.save_strict(&system, path)).unwrap_err();
    assert!(
        matches!(
            &error,
            PackageError::Write {
                error: WriteError::NotInClass {
                    class: ConformanceClass::Strict,
                    tag: "charset/@val",
                },
                part,
            } if part.as_str() == "/word/fontTable.xml"
        ),
        "{error:?}"
    );
    assert!(!ready_now(system.exists(path)).unwrap());
    assert_eq!(docx.conformance_class(), ConformanceClass::Transitional);
}

#[cfg(feature = "strict")]
#[test]
fn a_new_document_saved_strict_takes_strict_names_values_and_relationship_types() {
    use officekit_markup::wordprocessing::{
        HorizontalAlignmentType, HorizontalAlignmentTypeMember, ParagraphAlignment,
        ParagraphProperties,
    };

    let mut alignment = ParagraphAlignment::default();
    alignment.val = Some(HorizontalAlignmentType::from(
        HorizontalAlignmentTypeMember::Left,
    ));
    let mut properties = ParagraphProperties::default();
    properties.paragraph_alignment = Some(Box::new(alignment));
    let mut paragraph = Paragraph::default();
    paragraph.properties = Some(Box::new(properties));
    let mut body = DocumentBody::default();
    body.content = vec![BlockContent::from(paragraph)];
    let mut document = Document::default();
    document.body = Some(Box::new(body));
    let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
    docx.set_main_document(&document).unwrap();
    let strict = Docx::from_bytes(docx.to_bytes_strict().unwrap(), OpenOptions::default()).unwrap();
    assert_eq!(strict.conformance_class(), ConformanceClass::Strict);
    let main = text(strict.package(), strict.main_document_part());
    assert!(main.contains("w:conformance=\"strict\""), "{main}");
    assert!(main.contains(&format!("xmlns:w=\"{STRICT_W}\"")), "{main}");
    assert!(main.contains("<w:jc w:val=\"start\"/>"), "{main}");
    assert!(!main.contains(W), "{main}");
    let related = strict.package().related(None).unwrap();
    assert_eq!(
        related[0].type_uri,
        RelationshipType::OFFICE_DOCUMENT.strict
    );
    assert_eq!(docx.conformance_class(), ConformanceClass::Transitional);
}

#[cfg(feature = "strict")]
#[test]
fn a_strict_save_rewrites_known_custom_xml_and_carries_other_parts_as_they_are() {
    let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
    let main = docx.main_document_part().clone();
    let sources = docx
        .package_mut()
        .add_custom_xml(&main, SOURCES.as_bytes(), "{1}", &[])
        .unwrap();
    let foreign = docx
        .package_mut()
        .add_custom_xml(&main, FOREIGN.as_bytes(), "{2}", &[])
        .unwrap();
    let (image, _) = docx
        .package_mut()
        .add_part(
            Some(&main),
            RelationshipType::IMAGE.transitional,
            "image/png",
            "/word/media/image{}.png",
            b"\x89PNG not really",
        )
        .unwrap();
    let strict = Package::from_bytes(docx.to_bytes_strict().unwrap()).unwrap();
    let bibliography = text(&strict, &sources);
    assert!(
        bibliography.contains("xmlns:b=\"http://purl.oclc.org/ooxml/officeDocument/bibliography\""),
        "{bibliography}"
    );
    let properties = text(&strict, &name("/customXml/itemProps1.xml"));
    assert!(
        properties.contains("http://purl.oclc.org/ooxml/officeDocument/customXml"),
        "{properties}"
    );
    assert_eq!(
        strict.part_bytes(&foreign).unwrap(),
        docx.package().part_bytes(&foreign).unwrap()
    );
    assert_eq!(
        strict.part_bytes(&image).unwrap(),
        docx.package().part_bytes(&image).unwrap()
    );
    for related in strict.related(Some(&main)).unwrap() {
        let known = RelationshipType::find(&related.type_uri).unwrap();
        assert_eq!(related.type_uri, known.strict);
    }
}

#[cfg(feature = "strict")]
#[test]
fn the_write_options_apply_to_every_store_the_save_included() {
    let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
    docx.set_write_options(WriteOptions::new(Layout::Pretty, true));
    let strict = Package::from_bytes(docx.to_bytes_strict().unwrap()).unwrap();
    let main = text(&strict, &name("/word/document.xml"));
    assert!(main.contains("\n  <w:body>"), "{main}");
}

#[cfg(all(feature = "strict", feature = "transitional"))]
#[test]
fn vml_takes_the_wrapper_in_strict_and_keeps_it_through_a_round_trip() {
    use officekit_markup::vml::ShapeDefinition;
    use officekit_markup::wordprocessing::{VMLObject, VmlElementContent};

    let block = "<mc:AlternateContent xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\" xmlns:v=\"urn:schemas-microsoft-com:vml\"><mc:Choice Requires=\"v\"><w:pict>";
    let mut shape = ShapeDefinition::default();
    shape.style = Some(Box::from("width:108.75pt;height:40.5pt"));
    let mut picture = VMLObject::default();
    picture.content = vec![VmlElementContent::from(shape)];
    let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
    docx.set_main_document(&document_of(vec![run_of(vec![TextRunContent::from(
        picture,
    )])]))
    .unwrap();
    let strict = Docx::from_bytes(docx.to_bytes_strict().unwrap(), OpenOptions::default()).unwrap();
    let first = text(strict.package(), strict.main_document_part());
    assert!(first.contains(block), "{first}");
    assert!(!first.contains("Fallback"), "{first}");
    let (bytes, warnings) = strict.to_bytes_transitional().unwrap();
    assert_eq!(warnings, []);
    let transitional = Docx::from_bytes(bytes, OpenOptions::default()).unwrap();
    let main = text(transitional.package(), transitional.main_document_part());
    assert!(main.contains(block), "{main}");
    let again = Docx::from_bytes(
        transitional.to_bytes_strict().unwrap(),
        OpenOptions::default(),
    )
    .unwrap();
    assert_eq!(text(again.package(), again.main_document_part()), first);
}

/// A Word file read in `class`, whose main document in `uri` holds `body`.
#[cfg(feature = "transitional")]
fn docx_with_body(class: ConformanceClass, uri: &str, body: &str) -> Docx {
    let content_type = WordprocessingKind::Document.main_content_type();
    let mut package = package_of(class, content_type);
    package
        .set_part_bytes(
            &name("/word/document.xml"),
            content_type,
            format!("<w:document xmlns:w=\"{uri}\"><w:body>{body}</w:body></w:document>")
                .as_bytes(),
        )
        .unwrap();
    Docx::from_bytes(package.to_bytes().unwrap(), OpenOptions::default()).unwrap()
}

/// The main document of the file `bytes`.
#[cfg(feature = "transitional")]
fn main_part_text(bytes: Vec<u8>) -> String {
    text(
        &Package::from_bytes(bytes).unwrap(),
        &name("/word/document.xml"),
    )
}

#[cfg(all(feature = "strict", feature = "transitional"))]
#[test]
fn a_transitional_save_of_a_strict_file_writes_transitional_s_spelling() {
    let strict = docx_with_body(
        ConformanceClass::Strict,
        STRICT_W,
        concat!(
            "<w:tbl><w:tblPr><w:tblW w:w=\"234pt\" w:type=\"dxa\"/><w:jc w:val=\"end\"/></w:tblPr></w:tbl>",
            "<w:p><w:pPr><w:jc w:val=\"start\"/></w:pPr><w:r><w:rPr><w:w w:val=\"89%\"/></w:rPr></w:r></w:p>",
        ),
    );
    let (bytes, _) = strict.to_bytes_transitional().unwrap();
    let body = main_part_text(bytes);
    assert!(body.contains("w:w=\"4680\""), "{body}");
    assert!(body.contains("<w:jc w:val=\"left\"/>"), "{body}");
    assert!(body.contains("<w:jc w:val=\"right\"/>"), "{body}");
    assert!(body.contains("<w:w w:val=\"89\"/>"), "{body}");
}

#[cfg(feature = "transitional")]
#[test]
fn a_transitional_save_of_a_transitional_file_keeps_what_it_read() {
    let original = docx_with_body(
        ConformanceClass::Transitional,
        W,
        "<w:p><w:pPr><w:jc w:val=\"start\"/></w:pPr></w:p>",
    );
    let (bytes, _) = original.to_bytes_transitional().unwrap();
    assert!(main_part_text(bytes).contains("<w:jc w:val=\"start\"/>"));
}

#[cfg(all(feature = "strict", feature = "transitional"))]
#[test]
fn a_strict_file_saved_transitional_takes_transitional_names_back() {
    let strict_bytes = Docx::new(WordprocessingKind::Document)
        .unwrap()
        .to_bytes_strict()
        .unwrap();
    let strict = Docx::from_bytes(strict_bytes, OpenOptions::default()).unwrap();
    let (bytes, warnings) = strict.to_bytes_transitional().unwrap();
    assert_eq!(warnings, []);
    let transitional = Docx::from_bytes(bytes, OpenOptions::default()).unwrap();
    assert_eq!(
        transitional.conformance_class(),
        ConformanceClass::Transitional
    );
    let main = text(transitional.package(), transitional.main_document_part());
    assert!(main.contains(&format!("xmlns:w=\"{W}\"")), "{main}");
    assert!(!main.contains("conformance"), "{main}");
}

#[test]
fn compact_runs_merges_neighbouring_runs_of_the_main_part_and_keeps_the_text() {
    let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
    docx.set_main_document(&document_of(vec![
        run_of(vec![text_of("The ")]),
        run_of(vec![text_of("fox")]),
    ]))
    .unwrap();
    docx.compact_runs(Comments::Keep).unwrap();
    let runs: Vec<Vec<String>> = paragraphs(&docx)
        .iter()
        .flat_map(|paragraph| &paragraph.content)
        .filter_map(|item| {
            if let ParagraphContent::TextRun(found) = item {
                Some(
                    found
                        .content
                        .iter()
                        .filter_map(|content| {
                            if let TextRunContent::Text(characters) = content {
                                Some(characters.value.clone().into())
                            } else {
                                None
                            }
                        })
                        .collect(),
                )
            } else {
                None
            }
        })
        .collect();
    assert_eq!(runs, [["The ".to_owned(), "fox".to_owned()]]);
}

#[cfg(all(feature = "strict", feature = "transitional"))]
#[test]
fn a_save_writes_the_addresses_of_graphics_and_schema_references_in_its_class() {
    use officekit_markup::drawing::{DrawingElementID, PositiveCoordinate};
    use officekit_markup::wordprocessing::{DrawingMLObject, DrawingObjectContent};
    use officekit_markup::wordprocessing_drawing::InlineDrawingMLObject;

    let picture = "http://schemas.openxmlformats.org/drawingml/2006/picture";
    let bibliography = "http://schemas.openxmlformats.org/officeDocument/2006/bibliography";
    let mut frame = InlineDrawingMLObject::default();
    frame.drawing_object_size.cx = Some(PositiveCoordinate::from("1".to_owned()));
    frame.drawing_object_size.cy = Some(PositiveCoordinate::from("1".to_owned()));
    frame.drawing_object_non_visual_properties.id = Some(DrawingElementID::from("1".to_owned()));
    frame.drawing_object_non_visual_properties.name = Some(Box::from("Picture 1"));
    frame.graphic_object.data.uri = Some(Box::from(picture));
    let mut drawing = DrawingMLObject::default();
    drawing.content = vec![DrawingObjectContent::from(frame)];
    let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
    docx.set_main_document(&document_of(vec![run_of(vec![TextRunContent::from(
        drawing,
    )])]))
    .unwrap();
    let main = docx.main_document_part().clone();
    docx.package_mut()
        .add_custom_xml(&main, SOURCES.as_bytes(), "{1}", &[bibliography])
        .unwrap();

    let strict = Docx::from_bytes(docx.to_bytes_strict().unwrap(), OpenOptions::default()).unwrap();
    let strict_main = text(strict.package(), strict.main_document_part());
    assert!(
        strict_main.contains("uri=\"http://purl.oclc.org/ooxml/drawingml/picture\""),
        "{strict_main}"
    );
    let strict_properties = text(strict.package(), &name("/customXml/itemProps1.xml"));
    assert!(
        strict_properties
            .contains("ds:uri=\"http://purl.oclc.org/ooxml/officeDocument/bibliography\""),
        "{strict_properties}"
    );

    let (bytes, _) = strict.to_bytes_transitional().unwrap();
    let back = Docx::from_bytes(bytes, OpenOptions::default()).unwrap();
    let back_main = text(back.package(), back.main_document_part());
    assert!(
        back_main.contains(&format!("uri=\"{picture}\"")),
        "{back_main}"
    );
    let back_properties = text(back.package(), &name("/customXml/itemProps1.xml"));
    assert!(
        back_properties.contains(&format!("ds:uri=\"{bibliography}\"")),
        "{back_properties}"
    );
}

#[cfg(all(feature = "strict", feature = "transitional"))]
#[test]
fn strict_refusals_names_everything_a_strict_save_refuses_in_one_call() {
    let docx = Docx::from_bytes(template().to_bytes().unwrap(), OpenOptions::default()).unwrap();
    assert_eq!(
        docx.strict_refusals().unwrap(),
        [
            StrictRefusal {
                count: 1,
                part: name("/word/fontTable.xml"),
                prefix: "w",
                tag: "charset/@val",
            },
            StrictRefusal {
                count: 1,
                part: name("/word/settings.xml"),
                prefix: "w",
                tag: "footnoteLayoutLikeWW8",
            },
        ]
    );
}

#[cfg(feature = "strict")]
#[test]
fn a_strict_save_removes_the_settings_word_leaves_out_and_goes_on() {
    use officekit_markup::vml::VMLExtensionHandlingBehaviors;
    use officekit_markup::vml_office_drawing::NewShapeDefaults;
    use officekit_markup::wordprocessing::{
        CompatibilitySettings, DefaultPropertiesForVMLObjectsInMainDocument, DocumentSettings,
        VmlOfficeDrawingElementContent,
    };
    use officekit_xml::element::Document as XmlDocument;
    use officekit_xml::packaging::package::DECLARATION;
    use officekit_xml::write::Scope;

    let mut compatibility = CompatibilitySettings::default();
    compatibility.do_not_bypass_east_asian_complex_script_layout_code = Some(Box::default());
    let mut shape_defaults = NewShapeDefaults::default();
    shape_defaults.ext = Some(VMLExtensionHandlingBehaviors::from("edit".to_owned()));
    shape_defaults.spidmax = Some(Box::from("1026"));
    let mut defaults = DefaultPropertiesForVMLObjectsInMainDocument::default();
    defaults.content = vec![VmlOfficeDrawingElementContent::from(shape_defaults)];
    let mut settings = DocumentSettings::default();
    settings.compatibility_settings = Some(Box::new(compatibility));
    settings.default_properties_for_vml_objects_in_main_document = Some(Box::new(defaults));
    let bytes = XmlDocument::new(
        DECLARATION,
        wordprocessing::write::document_settings(&settings, &mut Scope::default()),
    )
    .to_xml(WriteOptions::default());
    let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
    let main = docx.main_document_part().clone();
    let (part, _) = docx
        .package_mut()
        .add_part(
            Some(&main),
            RelationshipType::SETTINGS.transitional,
            document_settings::CONTENT_TYPE,
            "/word/settings{}.xml",
            &bytes,
        )
        .unwrap();
    assert_eq!(docx.strict_refusals().unwrap(), []);
    let strict = Package::from_bytes(docx.to_bytes_strict().unwrap()).unwrap();
    let written = document_settings::load(&strict, &part, OpenOptions::default()).unwrap();
    assert_eq!(
        written.default_properties_for_vml_objects_in_main_document,
        None
    );
    let kept = written.compatibility_settings.unwrap_or_default();
    assert_eq!(
        kept.do_not_bypass_east_asian_complex_script_layout_code,
        None
    );
}

#[cfg(feature = "strict")]
#[test]
fn a_strict_save_removes_the_legacy_layout_of_a_list_level_and_goes_on() {
    use crate::parts::numbering_definitions;

    let legacy = "<w:legacy w:legacy=\"1\" w:legacySpace=\"0\" w:legacyIndent=\"283\"/>";
    let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
    let main = docx.main_document_part().clone();
    let (part, _) = docx
        .package_mut()
        .add_part(
            Some(&main),
            numbering_definitions::RELATIONSHIP_TYPE.transitional,
            numbering_definitions::CONTENT_TYPE,
            "/word/numbering{}.xml",
            format!(
                "<w:numbering xmlns:w=\"{W}\"><w:abstractNum w:abstractNumId=\"0\"><w:lvl w:ilvl=\"0\"><w:numFmt w:val=\"bullet\"/>{legacy}</w:lvl></w:abstractNum><w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/><w:lvlOverride w:ilvl=\"0\"><w:lvl w:ilvl=\"0\"><w:numFmt w:val=\"bullet\"/>{legacy}</w:lvl></w:lvlOverride></w:num></w:numbering>"
            )
            .as_bytes(),
        )
        .unwrap();
    assert_eq!(docx.strict_refusals().unwrap(), []);
    let strict = Package::from_bytes(docx.to_bytes_strict().unwrap()).unwrap();
    let written = numbering_definitions::load(&strict, &part, OpenOptions::default()).unwrap();
    let overrides = written
        .numbering_definition_instance
        .iter()
        .flat_map(|instance| &instance.numbering_level_definition_override)
        .filter_map(|level_override| {
            level_override
                .numbering_level_override_definition
                .as_deref()
        });
    let legacies = written
        .abstract_numbering_definition
        .iter()
        .flat_map(|definition| &definition.numbering_level_override_definition)
        .chain(overrides)
        .map(|level| level.legacy_numbering_level_properties.clone())
        .collect::<Vec<_>>();
    assert_eq!(legacies, [None, None]);
}

#[cfg(feature = "strict")]
#[test]
fn strict_refusals_is_empty_for_a_file_a_strict_save_takes() {
    let docx = Docx::new(WordprocessingKind::Document).unwrap();
    assert_eq!(docx.strict_refusals().unwrap(), []);
    docx.to_bytes_strict().unwrap();
}

/// Whether the main document's binding maps its prefix to the namespace the bibliography's root
/// is in.
#[cfg(all(feature = "strict", feature = "transitional"))]
fn binding_names_the_root(docx: &Docx, item: &PartName) -> bool {
    let root = parse(&docx.package().part_bytes(item).unwrap())
        .unwrap()
        .root;
    let address = &root
        .namespace_declarations
        .iter()
        .find(|declaration| declaration.prefix == *root.name.prefix)
        .unwrap()
        .uri;
    let mappings = paragraphs(docx)
        .first()
        .and_then(|paragraph| paragraph.content.first())
        .and_then(|node| {
            if let ParagraphContent::InlineLevelStructuredDocumentTag(control) = node {
                control
                    .properties
                    .as_ref()?
                    .xml_mapping
                    .as_ref()?
                    .prefix_mappings
                    .clone()
            } else {
                None
            }
        });
    mappings.is_some_and(|text| text.contains(&format!("xmlns:ns0='{address}'")))
}

#[cfg(all(feature = "strict", feature = "transitional"))]
#[test]
fn a_binding_to_a_bibliography_follows_the_bibliography_into_each_class() {
    use officekit_markup::wordprocessing::{
        InlineLevelStructuredDocumentTag, InlineLevelStructuredDocumentTagContent,
        PlainTextStructuredDocumentTag, StructuredDocumentTagProperties,
        StructuredDocumentTagPropertiesContent, XMLMapping,
    };

    let mut mapping = XMLMapping::default();
    mapping.prefix_mappings = Some(Box::from(
        "xmlns:ns0='http://schemas.openxmlformats.org/officeDocument/2006/bibliography' ",
    ));
    mapping.store_item_id = Some(Box::from("{1}"));
    mapping.xpath = Some(Box::from("/ns0:Sources[1]/ns0:Source[1]/ns0:Title[1]"));
    let mut properties = StructuredDocumentTagProperties::default();
    properties.content = Some(Box::new(StructuredDocumentTagPropertiesContent::from(
        PlainTextStructuredDocumentTag::default(),
    )));
    properties.xml_mapping = Some(Box::new(mapping));
    let mut content = InlineLevelStructuredDocumentTagContent::default();
    content.content = vec![run_of(vec![text_of("x")])];
    let mut control = InlineLevelStructuredDocumentTag::default();
    control.content = Some(Box::new(content));
    control.properties = Some(Box::new(properties));
    let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
    docx.set_main_document(&document_of(vec![ParagraphContent::from(control)]))
        .unwrap();
    let main = docx.main_document_part().clone();
    let item = docx
        .package_mut()
        .add_custom_xml(&main, SOURCES.as_bytes(), "{1}", &[])
        .unwrap();

    let strict_bytes = docx.to_bytes_strict().unwrap();
    let strict = Docx::from_bytes(strict_bytes.clone(), OpenOptions::default()).unwrap();
    assert!(
        binding_names_the_root(&strict, &item),
        "{}",
        text(strict.package(), &main)
    );

    let (back, _) = Docx::from_bytes(strict_bytes, OpenOptions::default())
        .unwrap()
        .to_bytes_transitional()
        .unwrap();
    let transitional = Docx::from_bytes(back, OpenOptions::default()).unwrap();
    assert!(
        binding_names_the_root(&transitional, &item),
        "{}",
        text(transitional.package(), &main)
    );
}

/// ASCII `text` as UTF-16 with its byte order mark.
#[cfg(feature = "strict")]
fn in_utf16(text: &str) -> Vec<u8> {
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(text.bytes().flat_map(|byte| [byte, 0]));
    bytes
}

#[cfg(feature = "strict")]
#[test]
fn a_strict_save_moves_a_bibliography_in_utf16_and_carries_foreign_data_in_utf16() {
    let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
    let main = docx.main_document_part().clone();
    let declared = format!("<?xml version=\"1.0\" encoding=\"UTF-16\"?>{SOURCES}");
    let sources = docx
        .package_mut()
        .add_custom_xml(&main, &in_utf16(&declared), "{1}", &[])
        .unwrap();
    let foreign_bytes = in_utf16(FOREIGN);
    let foreign = docx
        .package_mut()
        .add_custom_xml(&main, &foreign_bytes, "{2}", &[])
        .unwrap();
    let strict = Package::from_bytes(docx.to_bytes_strict().unwrap()).unwrap();
    let bibliography = text(&strict, &sources);
    assert!(
        bibliography.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"),
        "{bibliography}"
    );
    assert!(
        bibliography.contains("xmlns:b=\"http://purl.oclc.org/ooxml/officeDocument/bibliography\""),
        "{bibliography}"
    );
    assert_eq!(strict.part_bytes(&foreign).unwrap(), foreign_bytes);
}

#[cfg(feature = "strict")]
#[test]
fn a_strict_save_carries_custom_xml_no_module_takes_whatever_its_bytes() {
    let held: [&[u8]; 6] = [
        b"<root xmlns=\"urn:x\"><x:v>1</x:v></root>",
        b"<root><unclosed></root>",
        b"",
        b"<?xml version=\"1.0\"?><!DOCTYPE root [<!ENTITY e \"x\">]><root>&e;</root>",
        b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><root><v>\xE9</v></root>",
        b"<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body/></w:document>",
    ];
    for bytes in held {
        let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
        let main = docx.main_document_part().clone();
        let item = docx
            .package_mut()
            .add_custom_xml(&main, bytes, "{1}", &[])
            .unwrap();
        let strict = Package::from_bytes(docx.to_bytes_strict().unwrap()).unwrap();
        assert_eq!(strict.part_bytes(&item).unwrap(), bytes);
    }
}

#[cfg(feature = "strict")]
#[test]
fn a_strict_save_refuses_a_bibliography_it_cannot_read_naming_the_part() {
    let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
    let main = docx.main_document_part().clone();
    let held = "<b:Sources xmlns:b=\"http://schemas.openxmlformats.org/officeDocument/2006/bibliography\"><b:Source></b:Sources>";
    let item = docx
        .package_mut()
        .add_custom_xml(&main, held.as_bytes(), "{1}", &[])
        .unwrap();
    let failure = docx.to_bytes_strict().unwrap_err().to_string();
    assert!(failure.contains(item.as_str()), "{failure}");
}

/// An `a:srgbClr` of `text`.
#[cfg(feature = "transitional")]
fn hex(text: &str) -> ColorContent {
    use officekit_markup::common_simple_types::HexadecimalColorValue;
    use officekit_markup::drawing::RGBColorModelHexVariant;

    let mut color = RGBColorModelHexVariant::default();
    color.val = Some(HexadecimalColorValue::from(text.to_owned()));
    ColorContent::from(color)
}

/// A colour scheme whose first dark and first light colours differ.
#[cfg(feature = "transitional")]
fn dark_and_light() -> ColorScheme {
    let mut scheme = ColorScheme::default();
    scheme.dark_1.content = Box::new(hex("000000"));
    scheme.light_1.content = Box::new(hex("FFFFFF"));
    scheme
}

/// A new Word file whose main part relates to a theme part holding `root`, and to a settings
/// part holding `settings` when there is one.
#[cfg(feature = "transitional")]
fn docx_with_parts(root: &Theme, settings: Option<&DocumentSettings>) -> Docx {
    use officekit_xml::write::WriteOptions as PartWriteOptions;

    let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
    let main = docx.main_document_part().clone();
    let theme_part = name("/word/theme/theme1.xml");
    theme::store_transitional(
        docx.package_mut(),
        &theme_part,
        root,
        PartWriteOptions::default(),
    )
    .unwrap();
    docx.package_mut()
        .relate(
            Some(&main),
            &theme_part,
            theme::RELATIONSHIP_TYPE.transitional,
        )
        .unwrap();
    if let Some(stated) = settings {
        let settings_part = name("/word/settings.xml");
        document_settings::store_transitional(
            docx.package_mut(),
            &settings_part,
            stated,
            PartWriteOptions::default(),
        )
        .unwrap();
        docx.package_mut()
            .relate(
                Some(&main),
                &settings_part,
                document_settings::RELATIONSHIP_TYPE.transitional,
            )
            .unwrap();
    }
    docx
}

/// A new Word file whose main part relates to a theme part holding `scheme`, and to a settings
/// part holding `mapping` when there is one.
#[cfg(feature = "transitional")]
fn docx_with_theme(scheme: &ColorScheme, mapping: Option<ThemeColorMappings>) -> Docx {
    let mut root = Theme::default();
    *root.elements.color_scheme = scheme.clone();
    let settings = mapping.map(|stated| {
        let mut settings = DocumentSettings::default();
        settings.theme_color_mappings = Some(Box::new(stated));
        settings
    });
    docx_with_parts(&root, settings.as_ref())
}

#[cfg(feature = "transitional")]
#[test]
fn theme_colors_maps_tx1_as_the_settings_part_s_mapping_says() {
    use officekit_markup::wordprocessing::{ThemeColorReference, ThemeColorReferenceMember};

    let scheme = dark_and_light();
    let mut mapping = ThemeColorMappings::default();
    mapping.t1 = Some(ThemeColorReference::from(ThemeColorReferenceMember::Light1));
    let docx = docx_with_theme(&scheme, Some(mapping.clone()));
    assert_eq!(
        docx.theme()
            .unwrap()
            .map(|root| *root.elements.color_scheme),
        Some(scheme.clone())
    );
    assert_eq!(
        docx.settings()
            .unwrap()
            .and_then(|settings| settings.theme_color_mappings),
        Some(Box::new(mapping))
    );
    assert_eq!(
        docx.theme_colors()
            .unwrap()
            .color(StSchemeColorValMember::Tx1),
        Some(&*scheme.light_1.content)
    );
}

#[cfg(feature = "transitional")]
#[test]
fn theme_colors_of_a_file_with_no_settings_part_maps_tx1_to_the_first_dark_colour() {
    let scheme = dark_and_light();
    let docx = docx_with_theme(&scheme, None);
    assert_eq!(docx.settings().unwrap(), None);
    assert_eq!(
        docx.theme_colors()
            .unwrap()
            .color(StSchemeColorValMember::Tx1),
        Some(&*scheme.dark_1.content)
    );
}

#[test]
fn a_word_file_with_no_theme_part_has_no_theme_no_settings_and_no_colour() {
    let docx = Docx::new(WordprocessingKind::Document).unwrap();
    assert_eq!(docx.theme().unwrap(), None);
    assert_eq!(docx.settings().unwrap(), None);
    let colors = docx.theme_colors().unwrap();
    for member in [
        StSchemeColorValMember::Accent1,
        StSchemeColorValMember::Accent2,
        StSchemeColorValMember::Accent3,
        StSchemeColorValMember::Accent4,
        StSchemeColorValMember::Accent5,
        StSchemeColorValMember::Accent6,
        StSchemeColorValMember::Bg1,
        StSchemeColorValMember::Bg2,
        StSchemeColorValMember::Dk1,
        StSchemeColorValMember::Dk2,
        StSchemeColorValMember::FolHlink,
        StSchemeColorValMember::Hlink,
        StSchemeColorValMember::Lt1,
        StSchemeColorValMember::Lt2,
        StSchemeColorValMember::PhClr,
        StSchemeColorValMember::Tx1,
        StSchemeColorValMember::Tx2,
    ] {
        assert_eq!(colors.color(member), None, "{member:?}");
    }
}

#[cfg(feature = "transitional")]
#[test]
fn theme_fonts_reads_the_theme_part_with_the_settings_part_s_languages() {
    let mut root = Theme::default();
    let minor = &mut root.elements.font_scheme.minor_fonts;
    minor.latin_font.typeface = Some(Box::from("Calibri"));
    let mut traditional = Font::default();
    traditional.script = Some(Box::from("Hant"));
    traditional.typeface = Some(Box::from("PMingLiU"));
    minor.font.push(traditional);
    let mut languages = ThemeFontLanguages::default();
    languages.east_asia = Some(Box::from("zh-Hant-TW"));
    let mut settings = DocumentSettings::default();
    settings.theme_font_languages = Some(Box::new(languages));

    let fonts = docx_with_parts(&root, Some(&settings))
        .theme_fonts()
        .unwrap();
    assert_eq!(fonts.family(ThemeFontMember::MinorAscii), Some("Calibri"));
    assert_eq!(
        fonts.family(ThemeFontMember::MinorEastAsia),
        Some("PMingLiU")
    );

    let without = docx_with_parts(&root, None).theme_fonts().unwrap();
    assert_eq!(without.family(ThemeFontMember::MinorAscii), Some("Calibri"));
    assert_eq!(without.family(ThemeFontMember::MinorEastAsia), None);
}

#[test]
fn a_word_file_with_no_theme_part_gives_no_theme_family_and_a_run_s_plain_fonts() {
    let fonts = Docx::new(WordprocessingKind::Document)
        .unwrap()
        .theme_fonts()
        .unwrap();
    for member in [
        ThemeFontMember::MajorAscii,
        ThemeFontMember::MajorBidi,
        ThemeFontMember::MajorEastAsia,
        ThemeFontMember::MajorHAnsi,
        ThemeFontMember::MinorAscii,
        ThemeFontMember::MinorBidi,
        ThemeFontMember::MinorEastAsia,
        ThemeFontMember::MinorHAnsi,
    ] {
        assert_eq!(fonts.family(member), None, "{member:?}");
    }
    let mut run = RunFonts::default();
    run.ascii = Some(Box::from("Arial"));
    run.cs = Some(Box::from("Times New Roman"));
    run.east_asia = Some(Box::from("MS Mincho"));
    run.h_ansi = Some(Box::from("Verdana"));
    let families = fonts.families(Some(&run));
    assert_eq!(families.ascii.as_deref(), Some("Arial"));
    assert_eq!(families.cs.as_deref(), Some("Times New Roman"));
    assert_eq!(families.east_asia.as_deref(), Some("MS Mincho"));
    assert_eq!(families.h_ansi.as_deref(), Some("Verdana"));
}

#[cfg(feature = "transitional")]
#[test]
fn numbering_reads_the_numbering_part_the_main_part_relates_to() {
    use crate::parts::numbering_definitions;
    use officekit_markup::wordprocessing::{
        AbstractNumberingDefinition, DecimalNumberValue, NumberingDefinitionInstance,
        NumberingDefinitions, NumberingLevelOverrideDefinition,
    };
    use officekit_xml::write::WriteOptions as PartWriteOptions;

    let mut level = NumberingLevelOverrideDefinition::default();
    level.ilvl = Some(DecimalNumberValue::from("0".to_owned()));
    let mut definition = AbstractNumberingDefinition::default();
    definition.abstract_num_id = Some(DecimalNumberValue::from("4".to_owned()));
    definition
        .numbering_level_override_definition
        .push(level.clone());
    let mut instance = NumberingDefinitionInstance::default();
    instance.num_id = Some(DecimalNumberValue::from("5".to_owned()));
    instance.abstract_numbering_definition_reference.val =
        Some(DecimalNumberValue::from("4".to_owned()));
    let mut root = NumberingDefinitions::default();
    root.abstract_numbering_definition.push(definition);
    root.numbering_definition_instance.push(instance);

    let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
    let main = docx.main_document_part().clone();
    let part = name("/word/numbering.xml");
    numbering_definitions::store_transitional(
        docx.package_mut(),
        &part,
        &root,
        PartWriteOptions::default(),
    )
    .unwrap();
    docx.package_mut()
        .relate(
            Some(&main),
            &part,
            numbering_definitions::RELATIONSHIP_TYPE.transitional,
        )
        .unwrap();

    let found = docx.numbering().unwrap().level(5, 0).unwrap();
    assert_eq!(found.abstract_id, 4);
    assert_eq!(found.definition, level);
}

#[cfg(feature = "transitional")]
#[test]
fn numbering_part_names_the_part_numbering_loads() {
    use crate::parts::numbering_definitions;
    use officekit_markup::wordprocessing::NumberingDefinitions;
    use officekit_xml::write::WriteOptions as PartWriteOptions;

    let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
    assert_eq!(docx.numbering_part().unwrap(), None);
    let main = docx.main_document_part().clone();
    let part = name("/word/numbering.xml");
    numbering_definitions::store_transitional(
        docx.package_mut(),
        &part,
        &NumberingDefinitions::default(),
        PartWriteOptions::default(),
    )
    .unwrap();
    docx.package_mut()
        .relate(
            Some(&main),
            &part,
            numbering_definitions::RELATIONSHIP_TYPE.transitional,
        )
        .unwrap();
    assert_eq!(docx.numbering_part().unwrap(), Some(part));
}

#[test]
fn a_word_file_with_no_numbering_part_has_no_level() {
    let docx = Docx::new(WordprocessingKind::Document).unwrap();
    assert_eq!(docx.numbering().unwrap().level(1, 0), None);
}
