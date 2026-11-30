use officekit_markup::spreadsheet::{
    EvenPageFooter, EvenPageHeader, FirstPageFooter, FirstPageHeader, HeaderFooterSettings,
    OddHeader, OddPageFooter,
};

use super::{
    Band, Content, FontStyle, Format, HeaderColor, HeaderFooter, Pages, Piece, Place, SHAPE_IDS,
    Script, Section, Sections, Underline, pictures, sections,
};
use crate::parts::kinds::SpreadsheetKind;
use crate::xlsx::Xlsx;
use crate::xlsx::sheets::{SheetEntry, SheetKind};
use alloc::sync::Arc;
use officekit_markup::spreadsheet::SheetVisibilityTypesMember;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::RelationshipType;
use officekit_xml::values::Measure;
use officekit_xml::values::parse::measure;

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const VML_TYPE: &str = "application/vnd.openxmlformats-officedocument.vmlDrawing";

fn text(content: &str) -> Content {
    Content::Text(content.to_owned())
}

/// The contents of `pieces`, without their format.
fn contents(pieces: &[Piece]) -> Vec<Content> {
    pieces.iter().map(|piece| piece.content.clone()).collect()
}

/// Each text piece of the centre section of `code`, with its format.
fn texts(code: &str) -> Vec<(String, Format)> {
    sections(code)
        .center
        .into_iter()
        .filter_map(|piece| {
            let Content::Text(found) = piece.content else {
                return None;
            };
            Some((found, piece.format))
        })
        .collect()
}

#[test]
fn the_standard_s_sample_header() {
    let found = sections(r#"&L&A&C&"Arial,Bold"&14Orders&R&D"#);
    assert_eq!(contents(&found.left), [Content::SheetName]);
    assert_eq!(contents(&found.center), [text("Orders")]);
    let format = &found.center[0].format;
    assert_eq!(
        (format.font.as_deref(), format.style.bold(), format.size),
        (Some("Arial"), true, Some(1400))
    );
    assert_eq!(contents(&found.right), [Content::Date]);
    let footer = sections("&CPage &P of &N");
    assert_eq!(
        contents(&footer.center),
        [
            text("Page "),
            Content::PageNumber(0),
            text(" of "),
            Content::Pages
        ]
    );
}

#[test]
fn a_section_named_twice_is_joined() {
    let found = sections("&LA&CD&RG&LB&CE&RH");
    assert_eq!(contents(&found.left), [text("AB")]);
    assert_eq!(contents(&found.center), [text("DE")]);
    assert_eq!(contents(&found.right), [text("GH")]);
}

#[test]
fn text_before_a_section_code_is_in_the_centre() {
    let found = sections("Title&RRight");
    assert_eq!(contents(&found.center), [text("Title")]);
    assert_eq!(contents(&found.right), [text("Right")]);
    assert_eq!(found.left, []);
}

#[test]
fn each_field_is_a_piece() {
    assert_eq!(
        contents(&sections("&P&N&A&D&T&F&Z&G").center),
        [
            Content::PageNumber(0),
            Content::Pages,
            Content::SheetName,
            Content::Date,
            Content::Time,
            Content::FileName,
            Content::FilePath,
            Content::Picture,
        ]
    );
}

#[test]
fn a_number_added_to_the_page() {
    assert_eq!(
        contents(&sections("&P+100").center),
        [Content::PageNumber(100)]
    );
    assert_eq!(
        contents(&sections("&P-5").center),
        [Content::PageNumber(-5)]
    );
    assert_eq!(
        contents(&sections("&P+").center),
        [Content::PageNumber(0), text("+")]
    );
    assert_eq!(
        contents(&sections("&P + 1").center),
        [Content::PageNumber(0), text(" + 1")]
    );
    assert_eq!(
        contents(&sections("&P+99999999999").center),
        [Content::PageNumber(0), text("+99999999999")]
    );
}

#[test]
fn an_ampersand_and_a_code_that_is_none() {
    assert_eq!(
        contents(&sections("Smith && Sons").center),
        [text("Smith & Sons")]
    );
    assert_eq!(contents(&sections("A&").center), [text("A")]);
    assert_eq!(contents(&sections("A&?B").center), [text("AB")]);
    assert_eq!(contents(&sections("A&KZZB").center), [text("AZZB")]);
    assert_eq!(contents(&sections("A&\"Arial").center), [text("AArial")]);
    assert_eq!(sections(""), Sections::default());
}

#[test]
fn bold_is_switched_on_and_off() {
    let found = texts("ab&Bcd&Bef");
    let bold: Vec<(&str, bool)> = found
        .iter()
        .map(|(content, format)| (content.as_str(), format.style.bold()))
        .collect();
    assert_eq!(bold, [("ab", false), ("cd", true), ("ef", false)]);
}

#[test]
fn the_other_switches() {
    let found = texts("a&Ib&Sc&Hd&Oe&I&S&H&Of");
    let switched: Vec<(&str, bool, bool, bool, bool)> = found
        .iter()
        .map(|(content, format)| {
            (
                content.as_str(),
                format.style.italic(),
                format.strike,
                format.shadow,
                format.outline,
            )
        })
        .collect();
    assert_eq!(
        switched,
        [
            ("a", false, false, false, false),
            ("b", true, false, false, false),
            ("c", true, true, false, false),
            ("d", true, true, true, false),
            ("e", true, true, true, true),
            ("f", false, false, false, false),
        ]
    );
}

#[test]
fn the_underlines() {
    let found = texts("&Uaa&Ebb&Ucc");
    let lines: Vec<(&str, Underline)> = found
        .iter()
        .map(|(content, format)| (content.as_str(), format.underline))
        .collect();
    assert_eq!(
        lines,
        [
            ("aa", Underline::Single),
            ("bb", Underline::Double),
            ("cc", Underline::None)
        ]
    );
}

#[test]
fn superscript_and_subscript_switch_each_other_off() {
    let found = texts("aa&Xbb&Xcc&Ydd&Yee&Xff&Ygg");
    let scripts: Vec<(&str, Script)> = found
        .iter()
        .map(|(content, format)| (content.as_str(), format.script))
        .collect();
    assert_eq!(
        scripts,
        [
            ("aa", Script::Baseline),
            ("bb", Script::Superscript),
            ("cc", Script::Baseline),
            ("dd", Script::Subscript),
            ("ee", Script::Baseline),
            ("ff", Script::Superscript),
            ("gg", Script::Subscript),
        ]
    );
}

#[test]
fn a_font_and_its_type() {
    let found = texts(
        r#"&"Arial,Bold"a&"-,Regular"b&"Lucida Sans Typewriter,Italic"c&"-,Bold Italic"d&"Courier,Book"e"#,
    );
    let fonts: Vec<(&str, Option<&str>, FontStyle)> = found
        .iter()
        .map(|(content, format)| (content.as_str(), format.font.as_deref(), format.style))
        .collect();
    assert_eq!(
        fonts,
        [
            ("a", Some("Arial"), FontStyle::Bold),
            ("b", Some("Arial"), FontStyle::Regular),
            ("c", Some("Lucida Sans Typewriter"), FontStyle::Italic),
            ("d", Some("Lucida Sans Typewriter"), FontStyle::BoldItalic),
            ("e", Some("Courier"), FontStyle::BoldItalic),
        ]
    );
}

#[test]
fn the_first_comma_separates_the_name_from_the_type() {
    let found = texts(r#"&"A,B,Bold"x"#);
    assert_eq!(found[0].1.font.as_deref(), Some("A"));
    assert_eq!(found[0].1.style, FontStyle::Regular);
}

#[test]
fn a_size() {
    let found = texts("&18A&36B");
    let sizes: Vec<(&str, Option<u32>)> = found
        .iter()
        .map(|(content, format)| (content.as_str(), format.size))
        .collect();
    assert_eq!(sizes, [("A", Some(1800)), ("B", Some(3600))]);
}

#[test]
fn a_size_with_a_fraction() {
    let size = |code: &str| {
        texts(code)
            .into_iter()
            .map(|(content, format)| (content, format.size))
            .collect::<Vec<_>>()
    };
    let one = |content: &str, hundredths: Option<u32>| vec![(content.to_owned(), hundredths)];
    assert_eq!(size("&18A"), one("A", Some(1800)));
    assert_eq!(size("&10.5Text"), one("Text", Some(1050)));
    assert_eq!(size("&10.25Text"), one("Text", Some(1025)));
    assert_eq!(size("&10.125X"), one("X", Some(1013)));
    assert_eq!(size("&10.124X"), one("X", Some(1012)));
    assert_eq!(size("&10.Text"), one(".Text", Some(1000)));
    assert_eq!(size("&99999999999A"), one("A", None));
    assert_eq!(size("&42949673A"), one("A", None));
    assert_eq!(size("&42949672.95A"), one("A", Some(u32::MAX)));
    assert_eq!(size("&42949672.955A"), one("A", None));
}

#[test]
fn a_colour() {
    let found = texts("A&KFF0000B&K01+000C&K07+037D&K03-050E");
    let colors: Vec<(&str, Option<HeaderColor>)> = found
        .iter()
        .map(|(content, format)| (content.as_str(), format.color))
        .collect();
    assert_eq!(
        colors,
        [
            ("A", None),
            ("B", Some(HeaderColor::Rgb([255, 0, 0]))),
            ("C", Some(HeaderColor::Theme { index: 1, tint: 0 })),
            ("D", Some(HeaderColor::Theme { index: 7, tint: 37 })),
            (
                "E",
                Some(HeaderColor::Theme {
                    index: 3,
                    tint: -50
                })
            ),
        ]
    );
}

#[test]
fn a_section_puts_the_format_back() {
    let found = sections("&L&B&I&14&KFF0000&\"Arial,Regular\"&U&Xa&Cb");
    let left = Format {
        color: Some(HeaderColor::Rgb([255, 0, 0])),
        font: Some("Arial".to_owned()),
        script: Script::Superscript,
        size: Some(1400),
        underline: Underline::Single,
        ..Format::default()
    };
    assert_eq!(found.left, [Piece::new(text("a"), left)]);
    assert_eq!(found.center, [Piece::new(text("b"), Format::default())]);
    let bold = sections("&L&Ba&Cb");
    assert_eq!(bold.left[0].format.style, FontStyle::Bold);
    assert_eq!(bold.center[0].format.style, FontStyle::Regular);
}

#[test]
fn a_line_break_stays_in_the_text() {
    assert_eq!(
        contents(&sections("&CCenter\nHeader").center),
        [text("Center\nHeader")]
    );
}

/// A `headerFooter` element with all six texts and the two attributes given.
fn settings(
    different_first: Option<&str>,
    different_odd_even: Option<&str>,
) -> HeaderFooterSettings {
    let mut element = HeaderFooterSettings::default();
    element.different_first = different_first.map(Box::from);
    element.different_odd_even = different_odd_even.map(Box::from);
    let mut odd_header = OddHeader::default();
    odd_header.value = Box::from("odd header");
    element.odd_header = Some(Box::new(odd_header));
    let mut odd_footer = OddPageFooter::default();
    odd_footer.value = Box::from("odd footer");
    element.odd_page_footer = Some(Box::new(odd_footer));
    let mut even_header = EvenPageHeader::default();
    even_header.value = Box::from("even header");
    element.even_page_header = Some(Box::new(even_header));
    let mut even_footer = EvenPageFooter::default();
    even_footer.value = Box::from("even footer");
    element.even_page_footer = Some(Box::new(even_footer));
    let mut first_header = FirstPageHeader::default();
    first_header.value = Box::from("first header");
    element.first_page_header = Some(Box::new(first_header));
    let mut first_footer = FirstPageFooter::default();
    first_footer.value = Box::from("first footer");
    element.first_page_footer = Some(Box::new(first_footer));
    element
}

#[test]
fn which_texts_a_page_takes() {
    let odd = HeaderFooter::new(Some("odd header"), Some("odd footer"));
    let first = HeaderFooter::new(Some("first header"), Some("first footer"));
    let even = HeaderFooter::new(Some("even header"), Some("even footer"));
    let neither = settings(None, None);
    assert_eq!(HeaderFooter::for_page(&neither, true, false), odd);
    assert_eq!(HeaderFooter::for_page(&neither, false, true), odd);
    let first_on = settings(Some("1"), None);
    assert_eq!(HeaderFooter::for_page(&first_on, true, false), first);
    assert_eq!(HeaderFooter::for_page(&first_on, false, true), odd);
    let even_on = settings(Some("false"), Some("true"));
    assert_eq!(HeaderFooter::for_page(&even_on, false, true), even);
    assert_eq!(HeaderFooter::for_page(&even_on, true, false), odd);
    assert_eq!(HeaderFooter::for_page(&even_on, false, false), odd);
}

#[test]
fn which_pages_a_page_takes_its_texts_from() {
    let first_on = settings(Some("1"), None);
    assert_eq!(Pages::for_page(&first_on, true, false), Pages::First);
    assert_eq!(Pages::for_page(&first_on, false, false), Pages::Odd);
    let even_on = settings(None, Some("1"));
    assert_eq!(Pages::for_page(&even_on, false, true), Pages::Even);
    let both = settings(Some("1"), Some("1"));
    assert_eq!(Pages::for_page(&both, true, true), Pages::First);
    assert_eq!(Pages::for_page(&both, false, true), Pages::Even);
    let neither = settings(None, None);
    assert_eq!(Pages::for_page(&neither, true, true), Pages::Odd);
    assert_eq!(Pages::for_page(&neither, false, true), Pages::Odd);
    assert_eq!(Pages::for_page(&neither, false, false), Pages::Odd);
    let stated_off = settings(Some("0"), Some("0"));
    assert_eq!(Pages::for_page(&stated_off, true, true), Pages::Odd);
    let absent = settings(None, None);
    assert_eq!(Pages::for_page(&absent, true, false), Pages::Odd);
}

#[test]
fn a_text_that_is_absent_is_none() {
    let mut element = HeaderFooterSettings::default();
    element.different_first = Some(Box::from("1"));
    assert_eq!(
        HeaderFooter::for_page(&element, true, false),
        HeaderFooter::default()
    );
}

fn part(path: &str) -> PartName {
    PartName::new(path).unwrap()
}

/// A shape with the id `id` and the style `style`, whose picture is named by `relid`.
fn shape(id: &str, style: &str, relid: &str) -> String {
    format!(
        "<v:shape id=\"{id}\" style=\"{style}\"><v:imagedata o:relid=\"{relid}\" \
         cropleft=\"0.1\"/></v:shape>"
    )
}

/// A sheet of `kind` whose `legacyDrawingHF` names a VML part holding `shapes`; the images are
/// related from that part in order as `rId1` and on, each with its bytes.
fn workbook(kind: SheetKind, shapes: &str, images: &[&[u8]]) -> (Xlsx, SheetEntry) {
    let mut xlsx = Xlsx::new(SpreadsheetKind::Workbook).unwrap();
    let package = xlsx.package_mut();
    let sheet = if kind == SheetKind::Chartsheet {
        part("/xl/chartsheets/sheet1.xml")
    } else {
        part("/xl/worksheets/sheet1.xml")
    };
    let vml = part("/xl/drawings/vmlDrawing1.vml");
    let bytes = format!(
        "<xml xmlns:v=\"urn:schemas-microsoft-com:vml\" \
         xmlns:o=\"urn:schemas-microsoft-com:office:office\">{shapes}</xml>"
    );
    package
        .set_part_bytes(&vml, VML_TYPE, bytes.as_bytes())
        .unwrap();
    for (index, image) in images.iter().enumerate() {
        let target = part(&format!("/xl/media/image{}.png", index + 1));
        package.set_part_bytes(&target, "image/png", image).unwrap();
        package
            .relate(Some(&vml), &target, RelationshipType::IMAGE.transitional)
            .unwrap();
    }
    let id = package
        .relate(
            Some(&sheet),
            &vml,
            RelationshipType::VML_DRAWING.transitional,
        )
        .unwrap();
    let root = if kind == SheetKind::Chartsheet {
        "chartsheet"
    } else {
        "worksheet"
    };
    let xml = format!(
        "<{root} xmlns=\"{MAIN}\" xmlns:r=\"{RELATIONSHIPS}\"><legacyDrawingHF r:id=\"{id}\"/>\
         </{root}>"
    );
    package
        .set_part_bytes(&sheet, "application/xml", xml.as_bytes())
        .unwrap();
    let entry = SheetEntry {
        kind,
        name: "Sheet1".to_owned(),
        part: sheet,
        position: 0,
        state: SheetVisibilityTypesMember::Visible,
    };
    (xlsx, entry)
}

fn worksheet(shapes: &str, images: &[&[u8]]) -> (Xlsx, SheetEntry) {
    workbook(SheetKind::Worksheet, shapes, images)
}

fn points(text: &str) -> Option<Measure> {
    measure(text)
}

#[test]
fn a_sheet_with_no_header_picture_part_has_none() {
    let xlsx = Xlsx::new(SpreadsheetKind::Workbook).unwrap();
    let entry = xlsx.sheets().unwrap().remove(0);
    let found = pictures(&xlsx, &entry).unwrap();
    assert_eq!(found.iter().count(), 0);
    assert_eq!(found.skipped(), 0);
    assert_eq!(found.get(Place::header(Section::Left, Pages::Odd)), None);
}

#[test]
fn a_shape_of_a_place_gives_its_picture_there() {
    let (xlsx, entry) = worksheet(
        &shape(
            "LH",
            "position:absolute;margin-left:0px;width:96pt;height:32pt;z-index:1",
            "rId1",
        ),
        &[b"logo"],
    );
    let found = pictures(&xlsx, &entry).unwrap();
    let picture = found.get(Place::header(Section::Left, Pages::Odd)).unwrap();
    assert_eq!(&*picture.bytes, b"logo");
    assert_eq!(picture.content_type, "image/png");
    assert_eq!(picture.width, points("96pt"));
    assert_eq!(picture.height, points("32pt"));
    assert_eq!(
        picture.image_data.cropleft.as_deref(),
        Some("0.1"),
        "the picture's own changes are the typed node's attributes"
    );
    assert_eq!(found.iter().count(), 1);
    assert_eq!(found.get(Place::header(Section::Right, Pages::Odd)), None);
    assert_eq!(found.skipped(), 0);
}

#[test]
fn a_chart_sheet_s_header_pictures_are_followed_the_same_way() {
    let (xlsx, entry) = workbook(
        SheetKind::Chartsheet,
        &shape("CF", "width:1pt", "rId1"),
        &[b"c"],
    );
    let found = pictures(&xlsx, &entry).unwrap();
    assert_eq!(
        found
            .get(Place::footer(Section::Center, Pages::Odd))
            .map(|picture| picture.bytes.to_vec()),
        Some(b"c".to_vec())
    );
}

#[test]
fn every_place_has_its_own_picture() {
    let mut shapes = String::new();
    let mut expected = Vec::new();
    let names = [(Band::Header, 'H'), (Band::Footer, 'F')];
    let pages = [
        (Pages::Odd, ""),
        (Pages::Even, "EVEN"),
        (Pages::First, "FIRST"),
    ];
    let sections = [
        (Section::Left, 'L'),
        (Section::Center, 'C'),
        (Section::Right, 'R'),
    ];
    let mut images: Vec<Vec<u8>> = Vec::new();
    for (band, band_letter) in names {
        for (page, suffix) in pages {
            for (section, section_letter) in sections {
                let id = format!("{section_letter}{band_letter}{suffix}");
                images.push(id.clone().into_bytes());
                shapes.push_str(&shape(&id, "width:1pt", &format!("rId{}", images.len())));
                expected.push((
                    Place {
                        band,
                        pages: page,
                        section,
                    },
                    id,
                ));
            }
        }
    }
    let borrowed: Vec<&[u8]> = images.iter().map(Vec::as_slice).collect();
    let (xlsx, entry) = worksheet(&shapes, &borrowed);
    let found = pictures(&xlsx, &entry).unwrap();
    assert_eq!(found.iter().count(), 18);
    assert_eq!(SHAPE_IDS.len(), 18);
    for (place, id) in expected {
        let picture = found.get(place).unwrap();
        assert_eq!(&*picture.bytes, id.as_bytes(), "{id}");
    }
}

#[test]
fn a_file_two_shapes_name_is_read_once() {
    let shapes = format!(
        "{}{}",
        shape("LH", "width:1pt", "rId1"),
        shape("RH", "width:2pt", "rId1")
    );
    let (xlsx, entry) = worksheet(&shapes, &[b"same"]);
    let found = pictures(&xlsx, &entry).unwrap();
    let left = found.get(Place::header(Section::Left, Pages::Odd)).unwrap();
    let right = found
        .get(Place::header(Section::Right, Pages::Odd))
        .unwrap();
    assert!(Arc::ptr_eq(&left.bytes, &right.bytes));
    assert_eq!(left.width, points("1pt"));
    assert_eq!(right.width, points("2pt"));
}

#[test]
fn a_shape_of_no_section_is_left_out() {
    let (xlsx, entry) = worksheet(&shape("_x0000_s1025", "width:1pt", "rId1"), &[b"x"]);
    let found = pictures(&xlsx, &entry).unwrap();
    assert_eq!(found.iter().count(), 0);
    assert_eq!(found.skipped(), 0);
}

#[test]
fn a_missing_image_is_left_out_and_counted() {
    let shapes = format!(
        "{}{}",
        shape("LH", "width:1pt", "rId9"),
        shape("CH", "width:1pt", "rId1")
    );
    let (xlsx, entry) = worksheet(&shapes, &[b"here"]);
    let found = pictures(&xlsx, &entry).unwrap();
    assert_eq!(found.iter().count(), 1);
    assert_eq!(found.get(Place::header(Section::Left, Pages::Odd)), None);
    assert_eq!(found.skipped(), 1);
}

#[test]
fn a_part_that_is_not_vml_is_counted() {
    let (mut xlsx, entry) = worksheet("", &[]);
    let vml = part("/xl/drawings/vmlDrawing1.vml");
    xlsx.package_mut()
        .set_part_bytes(&vml, VML_TYPE, b"not xml at all")
        .unwrap();
    let found = pictures(&xlsx, &entry).unwrap();
    assert_eq!(found.iter().count(), 0);
    assert_eq!(found.skipped(), 1);
}

/// The width and the height of a shape whose style is `style`.
fn size_of(style: &str) -> (Option<Measure>, Option<Measure>) {
    let (xlsx, entry) = worksheet(&shape("LH", style, "rId1"), &[b"x"]);
    let found = pictures(&xlsx, &entry).unwrap();
    let picture = found.get(Place::header(Section::Left, Pages::Odd)).unwrap();
    (picture.width, picture.height)
}

#[test]
fn a_size_is_given_as_the_style_states_it() {
    assert_eq!(
        size_of("width:1in;height:0.5in"),
        (points("1in"), points("0.5in"))
    );
    assert_eq!(
        size_of("width:96px;height:32.5px"),
        (points("72.00pt"), points("24.375pt"))
    );
    assert_eq!(size_of("height:2em"), (None, None));
}
