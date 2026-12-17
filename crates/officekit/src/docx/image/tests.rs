#![cfg(feature = "transitional")]

use crate::parts::kinds::WordprocessingKind;
use officekit_markup::Read as _;
use officekit_markup::Spelling;
use officekit_markup::drawing::{AnyElementContent, Blip, Extension, ExtensionList};
use officekit_markup::wordprocessing::{
    BlockContent, Document, DocumentBody, DrawingMLObject, DrawingObjectContent, Paragraph,
    ParagraphContent, TextRun, TextRunContent, write,
};
use officekit_markup::wordprocessing_drawing::InlineDrawingMLObject;
use officekit_xml::conformance::ConformanceClass;
use officekit_xml::element::Element;
use officekit_xml::name::{Namespace, OfficeVersion};
use officekit_xml::packaging::error::PackageError;
use officekit_xml::packaging::image::{Image, ImageFormat};
use officekit_xml::packaging::package::{OpenOptions, Package};
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelationshipType, Target};
use officekit_xml::write::Scope;

use super::{PictureFit, PictureSource, inline_picture};
use crate::docx::Docx;
use crate::validation::validator::Validator;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const WP: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const PIC: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";

const PNG_PREFIX: [u8; 16] = *b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
const PNG_SUFFIX: [u8; 5] = [8, 6, 0, 0, 0];
const WIDE: [u8; 8] = [0, 0, 1, 0x2C, 0, 0, 0, 100];

const EXTENSION_LIST: &str = "<a:extLst><a:ext uri=\"{28A0092B-C50C-407E-A947-70E740481C1C}\"><a14:useLocalDpi xmlns:a14=\"http://schemas.microsoft.com/office/drawing/2010/main\" val=\"0\"/></a:ext></a:extLst>";

fn name(text: &str) -> PartName {
    PartName::new(text).unwrap()
}

fn wide_png() -> Image {
    Image::from_bytes([&PNG_PREFIX[..], &WIDE, &PNG_SUFFIX].concat()).unwrap()
}

/// A picture 3135822 by 2000000 EMU whose blip names `rId7` through `embed`, an attribute spelling.
fn drawing(embed: &str) -> String {
    format!(
        "<w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"3135822\" cy=\"2000000\"/><wp:docPr id=\"1\" name=\"Picture 1\"/><a:graphic><a:graphicData uri=\"{PIC}\"><pic:pic><pic:nvPicPr><pic:cNvPr id=\"0\" name=\"p.png\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip{embed}>{EXTENSION_LIST}</a:blip><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"3135822\" cy=\"2000000\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing>"
    )
}

fn named(prefix: &str) -> String {
    format!(" {prefix}:embed=\"rId7\"")
}

/// A package whose main part holds `run` inside a cell-level content control, with an image part
/// named by `rId7`; the root declares the relationships namespace as `prefix` when it is given.
fn docx_with(run: &str, prefix: Option<&str>) -> Docx {
    let mut package = Package::new();
    let main = name("/word/document.xml");
    let declaration = prefix.map_or_else(String::new, |bound| format!(" xmlns:{bound}=\"{R}\""));
    let document = format!(
        "<w:document xmlns:w=\"{W}\"{declaration} xmlns:wp=\"{WP}\" xmlns:a=\"{A}\" xmlns:pic=\"{PIC}\" xmlns:mc=\"{MC}\"><w:body><w:tbl><w:tr><w:sdt><w:sdtContent><w:tc><w:p>{run}</w:p></w:tc></w:sdtContent></w:sdt></w:tr></w:tbl></w:body></w:document>"
    );
    package
        .set_part_bytes(
            &main,
            WordprocessingKind::Document.main_content_type(),
            document.as_bytes(),
        )
        .unwrap();
    package
        .relate(None, &main, RelationshipType::OFFICE_DOCUMENT.transitional)
        .unwrap();
    let old = name("/word/media/image1.png");
    package.set_part_bytes(&old, "image/png", b"old").unwrap();
    package
        .add_relationship(
            Some(&main),
            "rId7",
            &Target::Part(old),
            RelationshipType::IMAGE.transitional,
        )
        .unwrap();
    Docx::from_package(package, OpenOptions::default()).unwrap()
}

fn picture_run(element: &Element) -> Option<&Element> {
    if &*element.name.local == "r" && has_blip(element) {
        return Some(element);
    }
    element.child_elements().find_map(picture_run)
}

fn has_blip(element: &Element) -> bool {
    &*element.name.local == "blip" || element.child_elements().any(has_blip)
}

fn run_of(docx: &Docx) -> TextRun {
    let tree = docx
        .package()
        .load_tree(docx.main_document_part(), OpenOptions::default())
        .unwrap();
    TextRun::read(picture_run(&tree.root).unwrap())
}

fn written(docx: &Docx, run: &TextRun) -> Element {
    let tree = docx
        .package()
        .load_tree(docx.main_document_part(), OpenOptions::default())
        .unwrap();
    let mut scope = Scope::default();
    scope.start(&tree.root.namespace_declarations);
    write::text_run(run, &mut scope)
}

fn values(root: &Element, element: &str, attribute: &str) -> Vec<String> {
    let mut found = Vec::new();
    collect(root, element, attribute, &mut found);
    found
}

fn collect(root: &Element, element: &str, attribute: &str, found: &mut Vec<String>) {
    if &*root.name.local == element {
        found.extend(
            root.attributes
                .iter()
                .filter(|a| &*a.name.local == attribute)
                .map(|a| a.value.clone()),
        );
    }
    for child in root.child_elements() {
        collect(child, element, attribute, found);
    }
}

fn first_named<'element>(element: &'element Element, local: &str) -> Option<&'element Element> {
    if &*element.name.local == local {
        return Some(element);
    }
    element
        .child_elements()
        .find_map(|child| first_named(child, local))
}

fn related_ids(docx: &Docx) -> Vec<String> {
    docx.package()
        .related(Some(docx.main_document_part()))
        .unwrap()
        .into_iter()
        .map(|related| related.id)
        .collect()
}

/// A Word document whose main part names the image part `/word/media/image1.png` by `rId7`.
fn with_old_image() -> Docx {
    let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
    let main = docx.main_document_part().clone();
    let old = name("/word/media/image1.png");
    let package = docx.package_mut();
    package.set_part_bytes(&old, "image/png", b"old").unwrap();
    package
        .add_relationship(
            Some(&main),
            "rId7",
            &Target::Part(old),
            RelationshipType::IMAGE.transitional,
        )
        .unwrap();
    docx
}

/// A picture 3135822 by 2000000 EMU of `rId7`, whose blip keeps an extension list of one entry.
fn old_picture() -> DrawingMLObject {
    let mut drawing = inline_picture(
        PictureSource::Embedded("rId7"),
        1,
        "Picture 1",
        None,
        (3_135_822, 2_000_000),
    );
    let mut extension = Extension::default();
    extension.uri = Some(Box::from("{28A0092B-C50C-407E-A947-70E740481C1C}"));
    let mut extensions = ExtensionList::default();
    extensions.extension = alloc::vec![extension];
    for item in &mut drawing.content {
        if let DrawingObjectContent::InlineDrawingMLObject(inline) = item {
            for content in &mut inline.graphic_object.data.content {
                if let AnyElementContent::Picture(picture) = content
                    && let Some(blip) = picture.fill.blip.as_deref_mut()
                {
                    blip.extension_list = Some(Box::new(extensions.clone()));
                }
            }
        }
    }
    drawing
}

/// The inline drawings of `run`, in order.
fn inlines(run: &TextRun) -> Vec<&InlineDrawingMLObject> {
    run.content
        .iter()
        .filter_map(|item| {
            if let TextRunContent::DrawingMLObject(found) = item {
                Some(inline_of(found))
            } else {
                None
            }
        })
        .collect()
}

/// The `r:embed` of the first picture of `run`.
fn first_embed(run: &TextRun) -> String {
    inlines(run)
        .first()
        .and_then(|inline| blip_of(inline).embed.clone())
        .unwrap()
        .into()
}

#[test]
fn width_keeps_cx_sets_cy_from_the_pixel_size_and_leaves_the_extension_list_alone() {
    let mut docx = with_old_image();
    let main = docx.main_document_part().clone();
    let mut run = run_holding(old_picture());
    let replaced = docx
        .set_picture(&main, &mut run, &wide_png(), PictureFit::Width)
        .unwrap();
    assert_eq!(replaced.as_deref(), Some("rId7"));
    let inline = *inlines(&run).first().unwrap();
    let size = ("3135822".to_owned(), "1045274".to_owned());
    assert_eq!(sizes(inline), [size.clone(), size]);
    let extensions = blip_of(inline).extension_list.as_deref().unwrap();
    assert_eq!(extensions.extension.len(), 1);
    let offset = inline.graphic_object.data.content.iter().find_map(|item| {
        if let AnyElementContent::Picture(picture) = item {
            picture
                .shape_properties
                .xfrm_transform2d
                .as_ref()?
                .offset
                .as_ref()?
                .x
                .clone()
        } else {
            None
        }
    });
    assert_eq!(offset.map(|x| spelled(&x)).as_deref(), Some("0"));
    assert_eq!(
        inline.drawing_object_non_visual_properties.name.as_deref(),
        Some("Picture 1")
    );
}

#[test]
fn the_image_joins_the_folder_of_the_part_and_the_old_part_stays_until_it_is_removed() {
    let mut docx = with_old_image();
    let main = docx.main_document_part().clone();
    let mut run = run_holding(old_picture());
    docx.set_picture(&main, &mut run, &wide_png(), PictureFit::Width)
        .unwrap();
    let embed = first_embed(&run);
    let related = docx.package().related(Some(&main)).unwrap();
    let new = related.iter().find(|part| part.id == embed).unwrap();
    assert_ne!(new.id, "rId7");
    assert_eq!(new.content_type.as_deref(), Some("image/png"));
    assert_eq!(new.target, Target::Part(name("/word/media/image2.png")));
    assert!(related.iter().any(|part| part.id == "rId7"));
    docx.package_mut()
        .remove_relationship(Some(&main), "rId7")
        .unwrap();
    assert!(!related_ids(&docx).contains(&"rId7".to_owned()));
    assert!(
        !docx
            .package()
            .part_names()
            .unwrap()
            .contains(&name("/word/media/image1.png"))
    );
}

#[test]
fn frame_changes_no_extent() {
    let mut docx = with_old_image();
    let main = docx.main_document_part().clone();
    let mut run = run_holding(old_picture());
    docx.set_picture(&main, &mut run, &wide_png(), PictureFit::Frame)
        .unwrap();
    let size = ("3135822".to_owned(), "2000000".to_owned());
    assert_eq!(sizes(inlines(&run).first().unwrap()), [size.clone(), size]);
    assert_ne!(first_embed(&run), "rId7");
}

#[test]
fn an_image_without_a_pixel_size_leaves_the_frame() {
    let mut docx = with_old_image();
    let main = docx.main_document_part().clone();
    let mut run = run_holding(old_picture());
    let emf = Image::with_format(ImageFormat::Emf, b"emf".to_vec());
    docx.set_picture(&main, &mut run, &emf, PictureFit::Width)
        .unwrap();
    let size = ("3135822".to_owned(), "2000000".to_owned());
    assert_eq!(sizes(inlines(&run).first().unwrap()), [size.clone(), size]);
    let related = docx.package().related(Some(&main)).unwrap();
    let embed = first_embed(&run);
    let new = related.iter().find(|part| part.id == embed).unwrap();
    assert_eq!(new.target, Target::Part(name("/word/media/image1.emf")));
}

#[test]
fn a_run_without_a_drawing_is_a_read_error_and_adds_nothing() {
    let mut docx = with_old_image();
    let main = docx.main_document_part().clone();
    let mut run = TextRun::default();
    let before = related_ids(&docx);
    let error = docx
        .set_picture(&main, &mut run, &wide_png(), PictureFit::Width)
        .unwrap_err();
    assert!(matches!(
        error,
        PackageError::Read { part, reason } if part == main && reason == "the run holds no picture"
    ));
    assert_eq!(related_ids(&docx), before);
}

fn alternate_content(embed: &str) -> String {
    format!(
        "<w:r><mc:AlternateContent><mc:Choice Requires=\"wps\">{}</mc:Choice><mc:Fallback><w:pict/></mc:Fallback></mc:AlternateContent></w:r>",
        drawing(embed)
    )
}

#[test]
fn a_picture_inside_markup_compatibility_is_found_and_fitted() {
    let mut docx = docx_with(&alternate_content(&named("rel")), Some("rel"));
    let main = docx.main_document_part().clone();
    let mut run = run_of(&docx);
    let replaced = docx
        .set_picture(&main, &mut run, &wide_png(), PictureFit::Width)
        .unwrap();
    assert_eq!(replaced.as_deref(), Some("rId7"));
    let element = written(&docx, &run);
    assert_eq!(values(&element, "extent", "cy"), ["1045274"]);
    assert_eq!(values(&element, "ext", "cy"), ["1045274"]);
    assert_eq!(values(&element, "Choice", "Requires"), ["wps"]);
    let blip = first_named(&element, "blip").unwrap();
    let embed = blip
        .attributes
        .iter()
        .find(|attribute| &*attribute.name.local == "embed")
        .unwrap();
    assert_eq!(&*embed.name.prefix, "rel");
    assert_ne!(embed.value, "rId7");
}

#[test]
fn a_blip_naming_nothing_gets_r_declared_where_no_prefix_is_in_scope() {
    let mut docx = docx_with(&alternate_content(""), None);
    let main = docx.main_document_part().clone();
    let mut run = run_of(&docx);
    let replaced = docx
        .set_picture(&main, &mut run, &wide_png(), PictureFit::Frame)
        .unwrap();
    assert_eq!(replaced, None);
    let element = written(&docx, &run);
    let blip = first_named(&element, "blip").unwrap();
    let embed = blip
        .attributes
        .iter()
        .find(|attribute| &*attribute.name.local == "embed")
        .unwrap();
    assert_eq!(&*embed.name.prefix, "r");
    assert_eq!(embed.name.namespace, Namespace::from_uri(R));
    assert!(
        blip.namespace_declarations
            .iter()
            .any(|declaration| declaration.prefix == "r" && declaration.uri == R)
    );
}

#[test]
fn only_the_first_picture_of_the_run_changes() {
    let mut docx = with_old_image();
    let main = docx.main_document_part().clone();
    let mut run = run_holding(old_picture());
    run.content.push(TextRunContent::from(old_picture()));
    docx.set_picture(&main, &mut run, &wide_png(), PictureFit::Width)
        .unwrap();
    let pictures = inlines(&run);
    let embeds: Vec<Option<String>> = pictures
        .iter()
        .map(|inline| blip_of(inline).embed.clone().map(String::from))
        .collect();
    assert_eq!(embeds.len(), 2);
    assert_ne!(embeds[0].as_deref(), Some("rId7"));
    assert_eq!(embeds[1].as_deref(), Some("rId7"));
    let heights: Vec<String> = pictures
        .iter()
        .map(|inline| sizes(inline)[0].1.clone())
        .collect();
    assert_eq!(heights, ["1045274", "2000000"]);
}

/// The inline drawing a picture of [`inline_picture`] holds.
fn inline_of(drawing: &DrawingMLObject) -> &InlineDrawingMLObject {
    drawing
        .content
        .iter()
        .find_map(|item| {
            if let DrawingObjectContent::InlineDrawingMLObject(found) = item {
                Some(found)
            } else {
                None
            }
        })
        .unwrap()
}

/// The blip of the picture an inline drawing shows.
fn blip_of(inline: &InlineDrawingMLObject) -> &Blip {
    inline
        .graphic_object
        .data
        .content
        .iter()
        .find_map(|item| {
            if let AnyElementContent::Picture(picture) = item {
                picture.fill.blip.as_deref()
            } else {
                None
            }
        })
        .unwrap()
}

/// The width and height of an inline drawing's frame and of its picture's transform.
fn sizes(inline: &InlineDrawingMLObject) -> [(String, String); 2] {
    let frame = &inline.drawing_object_size;
    let transform = inline
        .graphic_object
        .data
        .content
        .iter()
        .find_map(|item| {
            let AnyElementContent::Picture(picture) = item else {
                return None;
            };
            picture
                .shape_properties
                .xfrm_transform2d
                .as_ref()?
                .extents
                .as_deref()
        })
        .unwrap();
    let text = |value: Option<&str>| value.map_or_default(String::from);
    [
        (
            text(frame.cx.as_ref().map(|found| &*found.0)),
            text(frame.cy.as_ref().map(|found| &*found.0)),
        ),
        (
            text(transform.cx.as_ref().map(|found| &*found.0)),
            text(transform.cy.as_ref().map(|found| &*found.0)),
        ),
    ]
}

/// A run holding `drawing`.
fn run_holding(drawing: DrawingMLObject) -> TextRun {
    let mut run = TextRun::default();
    run.content = alloc::vec![TextRunContent::from(drawing)];
    run
}

/// A document of one paragraph per run.
fn document_of(runs: Vec<TextRun>) -> Document {
    let mut body = DocumentBody::default();
    body.content = runs
        .into_iter()
        .map(|run| {
            let mut paragraph = Paragraph::default();
            paragraph.content = alloc::vec![ParagraphContent::from(run)];
            BlockContent::from(paragraph)
        })
        .collect();
    let mut document = Document::default();
    document.body = Some(Box::new(body));
    document
}

#[test]
fn an_embedded_inline_picture_holds_what_it_was_given() {
    let drawing = inline_picture(
        PictureSource::Embedded("rId1"),
        7,
        "Picture 7",
        Some("Logo"),
        (914_400, 457_200),
    );
    let inline = inline_of(&drawing);
    let properties = &inline.drawing_object_non_visual_properties;
    assert_eq!(properties.descr.as_deref(), Some("Logo"));
    assert_eq!(properties.name.as_deref(), Some("Picture 7"));
    assert_eq!(properties.id.as_ref().map(|id| &*id.0), Some("7"));
    let blip = blip_of(inline);
    assert_eq!(blip.embed.as_deref(), Some("rId1"));
    assert_eq!(blip.link, None);
    let size = ("914400".to_owned(), "457200".to_owned());
    assert_eq!(sizes(inline), [size.clone(), size]);
}

#[test]
fn a_linked_inline_picture_names_its_image_by_link() {
    let drawing = inline_picture(PictureSource::Linked("rId2"), 1, "Picture 1", None, (1, 1));
    let inline = inline_of(&drawing);
    let blip = blip_of(inline);
    assert_eq!(blip.link.as_deref(), Some("rId2"));
    assert_eq!(blip.embed, None);
    assert_eq!(inline.drawing_object_non_visual_properties.descr, None);
}

#[test]
fn a_document_holding_inline_pictures_validates_clean_and_reads_them_back() {
    let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
    let main = docx.main_document_part().clone();
    let (_, id) = docx.package_mut().add_image(&main, &wide_png()).unwrap();
    let pictures = [(1, Some("Logo")), (2, None)].map(|(number, description)| {
        run_holding(inline_picture(
            PictureSource::Embedded(&id),
            number,
            &format!("Picture {number}"),
            description,
            (914_400, 914_400),
        ))
    });
    docx.set_main_document(&document_of(pictures.to_vec()))
        .unwrap();
    let errors = Validator::new(OfficeVersion::Microsoft365)
        .validate(docx.package(), false)
        .errors;
    assert_eq!(errors, Vec::new());
    let read_back: Vec<(Option<String>, Option<String>, Option<String>)> = docx
        .main_document()
        .unwrap()
        .body
        .unwrap()
        .content
        .iter()
        .filter_map(|block| {
            let BlockContent::Paragraph(paragraph) = block else {
                return None;
            };
            let Some(ParagraphContent::TextRun(run)) = paragraph.content.first() else {
                return None;
            };
            let Some(TextRunContent::DrawingMLObject(drawing)) = run.content.first() else {
                return None;
            };
            let inline = inline_of(drawing);
            let properties = &inline.drawing_object_non_visual_properties;
            Some((
                properties.id.as_ref().map(|found| found.0.clone().into()),
                properties.descr.clone().map(String::from),
                blip_of(inline).embed.clone().map(String::from),
            ))
        })
        .collect();
    assert_eq!(
        read_back,
        [
            (
                Some("1".to_owned()),
                Some("Logo".to_owned()),
                Some(id.clone())
            ),
            (Some("2".to_owned()), None, Some(id)),
        ]
    );
}

#[test]
fn set_picture_fits_an_inline_picture_in_either_mode() {
    for (fit, height) in [(PictureFit::Width, "304800"), (PictureFit::Frame, "914400")] {
        let mut docx = Docx::new(WordprocessingKind::Document).unwrap();
        let main = docx.main_document_part().clone();
        let mut run = run_holding(inline_picture(
            PictureSource::Embedded("rId99"),
            1,
            "Picture 1",
            None,
            (914_400, 914_400),
        ));
        let replaced = docx.set_picture(&main, &mut run, &wide_png(), fit).unwrap();
        assert_eq!(replaced.as_deref(), Some("rId99"));
        let drawing = run
            .content
            .iter()
            .find_map(|item| {
                if let TextRunContent::DrawingMLObject(found) = item {
                    Some(found)
                } else {
                    None
                }
            })
            .unwrap();
        let inline = inline_of(drawing);
        let size = ("914400".to_owned(), height.to_owned());
        assert_eq!(sizes(inline), [size.clone(), size], "{fit:?}");
        assert_ne!(blip_of(inline).embed.as_deref(), Some("rId99"));
    }
}

/// The text of a simple-type value.
fn spelled<T>(value: &T) -> String
where
    T: Spelling,
{
    value.spelling(ConformanceClass::Transitional).into_owned()
}
