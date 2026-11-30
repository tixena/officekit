//! The sections of a sheet's header and footer (ECMA-376 Part 1, section 18.3.1.46).
//!
//! ```
//! use officekit::xlsx::header_footer::{Content, HeaderFooter, sections};
//! use officekit_markup::spreadsheet::{HeaderFooterSettings, OddHeader};
//!
//! let found = sections(r#"&L&A&C&"Arial,Bold"&14Orders&R&D"#);
//! assert_eq!(found.left[0].content, Content::SheetName);
//! assert_eq!(found.center[0].content, Content::Text("Orders".to_owned()));
//! let format = &found.center[0].format;
//! assert_eq!((format.font.as_deref(), format.style.bold(), format.size), (Some("Arial"), true, Some(1400)));
//! assert_eq!(found.right[0].content, Content::Date);
//!
//! let mut header = OddHeader::default();
//! header.value = "&CPage &P of &N".into();
//! let mut settings = HeaderFooterSettings::default();
//! settings.odd_header = Some(Box::new(header));
//! let page = HeaderFooter::for_page(&settings, true, false);
//! assert_eq!(page, HeaderFooter::new(Some("&CPage &P of &N"), None));
//! ```

#[cfg(test)]
mod tests;

use alloc::sync::Arc;
use core::mem::take;

use officekit_markup::spreadsheet::HeaderFooterSettings;
use officekit_markup::vml::{ImageData, ShapeDefinition, ShapeDefinitionContent};
use officekit_xml::packaging::error::PackageError;
use officekit_xml::packaging::package::Package;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelationshipType, Target};
use officekit_xml::values::Measure;
use officekit_xml::values::parse::boolean;

use super::Xlsx;
use super::sheets::SheetEntry;
use crate::vml::{header_footer_shapes, style_length};

/// The id of the shape of each place in the VML drawing part of a sheet's `legacyDrawingHF`.
///
/// The standard does not state this: Part 4, section 15.4.1.2 names only the part. The ids were
/// read from a workbook that Aspose.Cells saved with a picture in each place: `LH`, `CH` and `RH`
/// for the left, centre and right of the header, `LF`, `CF` and `RF` for the footer, and `EVEN` or
/// `FIRST` after them for the even pages and the first page.
const SHAPE_IDS: [(&str, Place); 18] = [
    ("LH", Place::header(Section::Left, Pages::Odd)),
    ("CH", Place::header(Section::Center, Pages::Odd)),
    ("RH", Place::header(Section::Right, Pages::Odd)),
    ("LF", Place::footer(Section::Left, Pages::Odd)),
    ("CF", Place::footer(Section::Center, Pages::Odd)),
    ("RF", Place::footer(Section::Right, Pages::Odd)),
    ("LHEVEN", Place::header(Section::Left, Pages::Even)),
    ("CHEVEN", Place::header(Section::Center, Pages::Even)),
    ("RHEVEN", Place::header(Section::Right, Pages::Even)),
    ("LFEVEN", Place::footer(Section::Left, Pages::Even)),
    ("CFEVEN", Place::footer(Section::Center, Pages::Even)),
    ("RFEVEN", Place::footer(Section::Right, Pages::Even)),
    ("LHFIRST", Place::header(Section::Left, Pages::First)),
    ("CHFIRST", Place::header(Section::Center, Pages::First)),
    ("RHFIRST", Place::header(Section::Right, Pages::First)),
    ("LFFIRST", Place::footer(Section::Left, Pages::First)),
    ("CFFIRST", Place::footer(Section::Center, Pages::First)),
    ("RFFIRST", Place::footer(Section::Right, Pages::First)),
];

/// The pages a header or a footer is for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Pages {
    /// The even pages.
    Even,
    /// The first page.
    First,
    /// The odd pages, and every page when no other header is stated.
    Odd,
}

impl Pages {
    /// The pages whose header and footer texts a page takes (section 18.3.1.46): the first page's
    /// when `differentFirst` is on and the page is the first, the even pages' when
    /// `differentOddEven` is on and the page is even, else the odd pages'.
    #[must_use = "this only returns the value"]
    pub fn for_page(settings: &HeaderFooterSettings, first: bool, even: bool) -> Self {
        let on = |value: Option<&str>| value.and_then(boolean).unwrap_or(false);
        if first && on(settings.different_first.as_deref()) {
            Self::First
        } else if even && on(settings.different_odd_even.as_deref()) {
            Self::Even
        } else {
            Self::Odd
        }
    }
}

/// Whether a place is in the header or in the footer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Band {
    /// The footer.
    Footer,
    /// The header.
    Header,
}

/// One of the eighteen places a header or footer picture can be: a section of the header or the
/// footer of the odd pages, the even pages or the first page.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Place {
    /// The header or the footer.
    pub band: Band,
    /// The pages it is for.
    pub pages: Pages,
    /// The section of it.
    pub section: Section,
}

impl Place {
    /// The place `section` of the footer of `pages`.
    #[must_use = "this only builds the value"]
    pub const fn footer(section: Section, pages: Pages) -> Self {
        Self {
            band: Band::Footer,
            pages,
            section,
        }
    }

    /// The place `section` of the header of `pages`.
    #[must_use = "this only builds the value"]
    pub const fn header(section: Section, pages: Pages) -> Self {
        Self {
            band: Band::Header,
            pages,
            section,
        }
    }
}

/// The picture of one section of a header or a footer, as its VML shape states it.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct HeaderPicture {
    /// The image file's bytes.
    pub bytes: Arc<[u8]>,
    /// The image part's content type.
    pub content_type: String,
    /// The height of the shape's style, with its unit; `None` when the style states none.
    pub height: Option<Measure>,
    /// The shape's `v:imagedata`, whose `cropleft` and its siblings, `gain`, `blacklevel`,
    /// `grayscale` and `bilevel` change the picture.
    pub image_data: ImageData,
    /// The width of the shape's style, with its unit; `None` when the style states none.
    pub width: Option<Measure>,
}

/// The pictures of a sheet's headers and footers, as [`pictures`] gives them.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct HeaderPictures {
    found: Vec<(Place, HeaderPicture)>,
    skipped: usize,
}

impl HeaderPictures {
    /// The picture at `place`.
    #[must_use = "this only returns the value"]
    pub fn get(&self, place: Place) -> Option<&HeaderPicture> {
        self.found
            .iter()
            .find_map(|(held, picture)| (*held == place).then_some(picture))
    }

    /// Every picture with its place, in the order of the VML part.
    pub fn iter(&self) -> impl Iterator<Item = (Place, &HeaderPicture)> {
        self.found.iter().map(|(place, picture)| (*place, picture))
    }

    /// How many pictures of a known place were left out because the VML part is not VML, a
    /// relationship names no part or the image part is missing.
    #[must_use = "this only returns the value"]
    pub const fn skipped(&self) -> usize {
        self.skipped
    }
}

/// What a piece of a header or a footer shows.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Content {
    /// The current date, `&D`.
    Date,
    /// The workbook's file name, `&F`.
    FileName,
    /// The workbook's file path, `&Z`.
    FilePath,
    /// The page's number plus this, `&P` with its optional `+n` or `-n`.
    PageNumber(i32),
    /// The count of pages, `&N`.
    Pages,
    /// A drawing object, `&G`.
    Picture,
    /// The sheet's name, `&A`.
    SheetName,
    Text(String),
    /// The current time, `&T`.
    Time,
}

/// The format in force where a piece stands.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct Format {
    pub color: Option<HeaderColor>,
    /// The font's name; `None` when no code names one.
    pub font: Option<String>,
    pub outline: bool,
    pub script: Script,
    pub shadow: bool,
    /// The size in hundredths of a point (section 18.3.1.46's `&font-size`): `&10.5` is 1050.
    pub size: Option<u32>,
    pub strike: bool,
    pub style: FontStyle,
    pub underline: Underline,
}

/// Bold and italic, as a font type of `&"name,type"` writes them and `&B` and `&I` switch them.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum FontStyle {
    Bold,
    BoldItalic,
    Italic,
    #[default]
    Regular,
}

impl FontStyle {
    /// Whether the style is bold.
    #[must_use = "this only returns the value"]
    pub const fn bold(self) -> bool {
        matches!(self, Self::Bold | Self::BoldItalic)
    }

    /// Whether the style is italic.
    #[must_use = "this only returns the value"]
    pub const fn italic(self) -> bool {
        matches!(self, Self::BoldItalic | Self::Italic)
    }

    /// The style that is `bold` and `italic`.
    #[must_use = "this only builds the value"]
    pub const fn new(bold: bool, italic: bool) -> Self {
        match (bold, italic) {
            (false, false) => Self::Regular,
            (false, true) => Self::Italic,
            (true, false) => Self::Bold,
            (true, true) => Self::BoldItalic,
        }
    }
}

/// The colour a `&K` code sets.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum HeaderColor {
    /// Red, green and blue, from `RRGGBB`.
    Rgb([u8; 3]),
    /// A theme colour's index, and its tint: the three digits with their sign, as the file writes
    /// them in `TTSNNN`.
    Theme { index: u8, tint: i16 },
}

/// The header and the footer of one page.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct HeaderFooter<'sheet> {
    pub footer: Option<&'sheet str>,
    pub header: Option<&'sheet str>,
}

impl<'sheet> HeaderFooter<'sheet> {
    /// The texts a page takes (section 18.3.1.46): the first page's when `differentFirst` is on
    /// and `first`, the even ones when `differentOddEven` is on and `even`, else the odd ones.
    #[must_use = "this only returns the value"]
    pub fn for_page(settings: &'sheet HeaderFooterSettings, first: bool, even: bool) -> Self {
        match Pages::for_page(settings, first, even) {
            Pages::First => Self::new(
                settings.first_page_header.as_ref().map(|text| &*text.value),
                settings.first_page_footer.as_ref().map(|text| &*text.value),
            ),
            Pages::Even => Self::new(
                settings.even_page_header.as_ref().map(|text| &*text.value),
                settings.even_page_footer.as_ref().map(|text| &*text.value),
            ),
            Pages::Odd => Self::new(
                settings.odd_header.as_ref().map(|text| &*text.value),
                settings.odd_page_footer.as_ref().map(|text| &*text.value),
            ),
        }
    }

    /// A page's `header` and `footer`.
    #[must_use = "this only builds the value"]
    pub const fn new(header: Option<&'sheet str>, footer: Option<&'sheet str>) -> Self {
        Self { footer, header }
    }
}

/// One piece of a section: what it shows and the format it shows it in.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Piece {
    pub content: Content,
    pub format: Format,
}

impl Piece {
    /// A piece that shows `content` in `format`.
    #[must_use = "this only builds the value"]
    pub const fn new(content: Content, format: Format) -> Self {
        Self { content, format }
    }
}

/// The three sections of a header or of a footer.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct Sections {
    pub center: Vec<Piece>,
    pub left: Vec<Piece>,
    pub right: Vec<Piece>,
}

/// Superscript or subscript, which `&X` and `&Y` switch and which are never both on.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum Script {
    #[default]
    Baseline,
    Subscript,
    Superscript,
}

/// The underline in force.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum Underline {
    Double,
    #[default]
    None,
    Single,
}

/// Which section a piece goes to; text before any section code is in the centre.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum Section {
    /// The centre section, `&C`.
    #[default]
    Center,
    /// The left section, `&L`.
    Left,
    /// The right section, `&R`.
    Right,
}

/// The pieces read so far, the section and the format in force, and the text not yet a piece.
#[derive(Default)]
struct Reader {
    format: Format,
    section: Section,
    sections: Sections,
    text: String,
}

impl Reader {
    /// Apply `change` to the format of what follows.
    fn change(&mut self, change: impl FnOnce(&mut Format)) {
        self.end_text();
        change(&mut self.format);
    }

    /// End the text gathered so far, joined to the piece before it when that is text in the same
    /// format.
    fn end_text(&mut self) {
        if self.text.is_empty() {
            return;
        }
        let text = take(&mut self.text);
        let pieces = self.sections.of(self.section);
        if let Some(Piece {
            content: Content::Text(before),
            format,
        }) = pieces.last_mut()
            && *format == self.format
        {
            before.push_str(&text);
        } else {
            pieces.push(Piece::new(Content::Text(text), self.format.clone()));
        }
    }

    fn field(&mut self, content: Content) {
        self.end_text();
        let piece = Piece::new(content, self.format.clone());
        self.sections.of(self.section).push(piece);
    }

    /// Start a section specifier: the format goes back to its start.
    fn start(&mut self, section: Section) {
        self.end_text();
        self.section = section;
        self.format = Format::default();
    }
}

impl Sections {
    /// The pieces of `section`.
    const fn of(&mut self, section: Section) -> &mut Vec<Piece> {
        match section {
            Section::Center => &mut self.center,
            Section::Left => &mut self.left,
            Section::Right => &mut self.right,
        }
    }
}

/// The pictures of the header and the footer of `sheet`: the shapes of the VML drawing part its
/// `legacyDrawingHF` names (ECMA-376 Part 4, section 15.4.1.2), each by its section.
///
/// A sheet with no `legacyDrawingHF` gives no picture. A shape whose id is in no row of the table
/// of places is left out; a picture whose image cannot be read is left out and counted in
/// [`HeaderPictures::skipped`], as is a VML part that cannot be read.
///
/// # Errors
///
/// [`PackageError::MissingPart`] when the sheet's part is missing; [`PackageError::Xml`] when it
/// is not XML.
pub fn pictures(xlsx: &Xlsx, sheet: &SheetEntry) -> Result<HeaderPictures, PackageError> {
    let package = xlsx.package();
    let drawings = header_footer_shapes(package, &sheet.part, xlsx.options())?;
    let mut found = HeaderPictures {
        found: Vec::new(),
        skipped: drawings.unreadable,
    };
    let mut images: Vec<(PartName, Arc<[u8]>)> = Vec::new();
    for drawing in &drawings.shapes {
        let Some(place) = drawing.shape.id.as_deref().and_then(place_of) else {
            continue;
        };
        let Some(image_data) = image_data_of(&drawing.shape) else {
            continue;
        };
        let Some(relationship) = image_data.relid.as_deref().or(image_data.r_id.as_deref()) else {
            continue;
        };
        if found.get(place).is_some() {
            continue;
        }
        let Some((bytes, content_type)) =
            image_of(package, &drawing.name, relationship, &mut images)
        else {
            found.skipped += 1;
            continue;
        };
        let style = drawing.shape.style.as_deref();
        found.found.push((
            place,
            HeaderPicture {
                bytes,
                content_type,
                height: style_length(style, "height"),
                image_data: image_data.clone(),
                width: style_length(style, "width"),
            },
        ));
    }
    Ok(found)
}

/// The sections of `text`, a header's or a footer's (section 18.3.1.46).
///
/// Text before any of `&L`, `&C` and `&R` is in the centre section, and a section named more than
/// once is joined in order. A code the section does not list is dropped, its text kept.
#[must_use = "this only returns the value"]
pub fn sections(text: &str) -> Sections {
    let mut reader = Reader::default();
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        reader.text.push_str(&rest[..at]);
        let code_on = &rest[at + 1..];
        let mut after = code_on.chars();
        let Some(code) = after.next() else {
            rest = "";
            break;
        };
        rest = after.as_str();
        match code {
            '&' => reader.text.push('&'),
            'L' => reader.start(Section::Left),
            'C' => reader.start(Section::Center),
            'R' => reader.start(Section::Right),
            'P' => {
                let (offset, left) = page_offset(rest);
                reader.field(Content::PageNumber(offset));
                rest = left;
            }
            'N' => reader.field(Content::Pages),
            'A' => reader.field(Content::SheetName),
            'D' => reader.field(Content::Date),
            'T' => reader.field(Content::Time),
            'F' => reader.field(Content::FileName),
            'Z' => reader.field(Content::FilePath),
            'G' => reader.field(Content::Picture),
            'B' => reader.change(|format| {
                format.style = FontStyle::new(!format.style.bold(), format.style.italic());
            }),
            'I' => reader.change(|format| {
                format.style = FontStyle::new(format.style.bold(), !format.style.italic());
            }),
            'S' => reader.change(|format| format.strike = !format.strike),
            'H' => reader.change(|format| format.shadow = !format.shadow),
            'O' => reader.change(|format| format.outline = !format.outline),
            'U' => reader.change(|format| {
                format.underline = match format.underline {
                    Underline::None => Underline::Single,
                    Underline::Double | Underline::Single => Underline::None,
                };
            }),
            'E' => reader.change(|format| {
                format.underline = match format.underline {
                    Underline::Double => Underline::None,
                    Underline::None | Underline::Single => Underline::Double,
                };
            }),
            'X' => reader.change(|format| {
                format.script = match format.script {
                    Script::Superscript => Script::Baseline,
                    Script::Baseline | Script::Subscript => Script::Superscript,
                };
            }),
            'Y' => reader.change(|format| {
                format.script = match format.script {
                    Script::Subscript => Script::Baseline,
                    Script::Baseline | Script::Superscript => Script::Subscript,
                };
            }),
            'K' => {
                if let Some((color, left)) = color(rest) {
                    reader.change(|format| format.color = Some(color));
                    rest = left;
                }
            }
            '"' => {
                if let Some((font, left)) = rest.split_once('"') {
                    reader.change(|format| set_font(format, font));
                    rest = left;
                }
            }
            digit if digit.is_ascii_digit() => {
                let (hundredths, left) = size(code_on);
                rest = left;
                if hundredths.is_some() {
                    reader.change(|format| format.size = hundredths);
                }
            }
            _ => {}
        }
    }
    reader.text.push_str(rest);
    reader.end_text();
    reader.sections
}

/// The colour of `&K` and the text after it: `RRGGBB` in hexadecimal, or `TTSNNN`, a theme
/// colour's two digits, a sign and a tint's three digits.
fn color(text: &str) -> Option<(HeaderColor, &str)> {
    let code = text.get(..6)?;
    let rest = &text[6..];
    let (index, tint) = code.split_at_checked(2)?;
    if tint.starts_with(['+', '-']) {
        let digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
        if !digits(index) || !digits(&tint[1..]) {
            return None;
        }
        let theme = HeaderColor::Theme {
            index: index.parse().ok()?,
            tint: tint.parse().ok()?,
        };
        return Some((theme, rest));
    }
    if !code.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |at: usize| u8::from_str_radix(&code[at..at + 2], 16).ok();
    Some((
        HeaderColor::Rgb([channel(0)?, channel(2)?, channel(4)?]),
        rest,
    ))
}

/// The number `&P` adds, `+n` or `-n` at the start of `text`, and the text after it; 0 and
/// `text` when it starts with neither.
fn page_offset(text: &str) -> (i32, &str) {
    let Some(unsigned) = text.strip_prefix(['+', '-']) else {
        return (0, text);
    };
    let end = unsigned
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(unsigned.len());
    if end == 0 {
        return (0, text);
    }
    let length = text.len() - unsigned.len() + end;
    text[..length]
        .parse()
        .map_or((0, text), |offset| (offset, &text[length..]))
}

/// The size of `&font-size` at the start of `text` in hundredths of a point, rounded half away from
/// zero, and the text after it; `None` when it does not fit a `u32` (section 18.3.1.46).
fn size(text: &str) -> (Option<u32>, &str) {
    let digits = |from: &str| {
        from.find(|character: char| !character.is_ascii_digit())
            .unwrap_or(from.len())
    };
    let (whole, mut rest) = text.split_at(digits(text));
    let mut places = "";
    if let Some(after) = rest.strip_prefix('.') {
        let (fraction, left) = after.split_at(digits(after));
        if !fraction.is_empty() {
            places = fraction;
            rest = left;
        }
    }
    let place = |at: usize| {
        places
            .chars()
            .nth(at)
            .and_then(|digit| digit.to_digit(10))
            .unwrap_or(0)
    };
    let hundredths = whole.parse::<u32>().ok().and_then(|points| {
        points
            .checked_mul(10)?
            .checked_add(place(0))?
            .checked_mul(10)?
            .checked_add(place(1))?
            .checked_add(u32::from(place(2) >= 5))
    });
    (hundredths, rest)
}

/// Set the font of `&"name,type"`: the name unless it is `-`, and bold and italic from a type of
/// `Regular`, `Bold`, `Italic` or `Bold Italic`, read in English.
fn set_font(format: &mut Format, font: &str) {
    let (name, kind) = font.split_once(',').unwrap_or((font, ""));
    if name != "-" {
        format.font = Some(name.to_owned());
    }
    let styles = [
        ("Regular", FontStyle::Regular),
        ("Bold", FontStyle::Bold),
        ("Italic", FontStyle::Italic),
        ("Bold Italic", FontStyle::BoldItalic),
    ];
    if let Some(&(_, style)) = styles
        .iter()
        .find(|(written, _)| written.eq_ignore_ascii_case(kind))
    {
        format.style = style;
    }
}

/// The place whose shape id is `id`.
fn place_of(id: &str) -> Option<Place> {
    SHAPE_IDS
        .iter()
        .find_map(|(named, place)| (*named == id).then_some(*place))
}

/// The first `v:imagedata` of `shape`.
fn image_data_of(shape: &ShapeDefinition) -> Option<&ImageData> {
    shape.content.iter().find_map(|item| {
        if let ShapeDefinitionContent::ImageData(data) = item {
            Some(&**data)
        } else {
            None
        }
    })
}

/// The bytes and the content type of the image that the relationship `relationship` of the VML
/// part `vml` names; the bytes of a part already in `read` are shared, not read again.
fn image_of(
    package: &Package,
    vml: &PartName,
    relationship: &str,
    read: &mut Vec<(PartName, Arc<[u8]>)>,
) -> Option<(Arc<[u8]>, String)> {
    let related = package
        .relationships_of(Some(vml))
        .into_iter()
        .filter_map(Result::ok)
        .find(|candidate| {
            candidate.id == relationship && RelationshipType::IMAGE.matches(&candidate.type_uri)
        })?;
    let Target::Part(name) = &related.target else {
        return None;
    };
    let content_type = related.content_type.clone()?;
    if let Some((_, held)) = read.iter().find(|(held_name, _)| held_name == name) {
        return Some((Arc::clone(held), content_type));
    }
    let held: Arc<[u8]> = package.part_bytes(name).ok()?.into();
    read.push((name.clone(), Arc::clone(&held)));
    Some((held, content_type))
}
