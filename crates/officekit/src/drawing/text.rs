//! The properties of a level of `DrawingML` text, from any node that holds them, one set of levels
//! laid over another, the label of an auto-numbered bullet, and the kind of a text field.
//!
//! ECMA-376 Part 1, sections 21.1.2.2.2, 21.1.2.2.4, 21.1.2.2.7, 21.1.2.3.9, 21.1.2.4.1,
//! 21.1.2.4.12 to 21.1.2.4.21 and 20.1.10.61.

#[cfg(test)]
mod tests;

use alloc::string::String;
use core::array;

use officekit_markup::drawing::{
    DEFAULT_TEXT_RUN_PROPERTIES_SHAPE, DefaultParagraphStyle, DefaultTextRunProperties,
    EndParagraphRunProperties, ListLevel1TextStyle, ListLevel2TextStyle, ListLevel3TextStyle,
    ListLevel4TextStyle, ListLevel5TextStyle, ListLevel6TextStyle, ListLevel7TextStyle,
    ListLevel8TextStyle, ListLevel9TextStyle, TEXT_PARAGRAPH_PROPERTIES_SHAPE,
    TEXT_RUN_PROPERTIES_SHAPE, TextAutoNumberSchemesMember, TextListStyles,
    TextParagraphProperties, TextRunProperties, write,
};
use officekit_markup::presentation::{
    NotesTextStyle, PresentationDefaultTextStyle, SlideMasterBodyTextStyle,
    SlideMasterOtherTextStyle, SlideMasterTitleTextStyle,
};
use officekit_markup::wordprocessing::StNumberFormatMember;
use officekit_markup::{Read, Shape, Tag, Unknown};
use officekit_xml::element::{Element, NamespaceDeclaration, Node};
use officekit_xml::name::{Namespace, QName};
use officekit_xml::write::Scope;

use crate::docx::numbering::format_number;

/// Implements [`ParagraphLevel`] for each `CT_TextParagraphProperties` node given with the
/// function that writes it: its element read as an `a:pPr`, under `a:pPr`'s own name.
macro_rules! paragraph_level {
    ($($node:ty => $write:ident),+ $(,)?) => {$(
        impl ParagraphLevel for $node {
            fn paragraph_properties(&self) -> TextParagraphProperties {
                let mut properties =
                    TextParagraphProperties::read(&write::$write(self, &mut scope()));
                properties.unknown = with_name(properties.unknown.take(), None);
                properties
            }
        }
    )+};
}

/// Implements [`RunLevel`] for each `CT_TextCharacterProperties` node given with the function
/// that writes it: its element read as an `a:rPr`, under `a:rPr`'s own name.
macro_rules! run_level {
    ($($node:ty => $write:ident),+ $(,)?) => {$(
        impl RunLevel for $node {
            fn run_properties(&self) -> TextRunProperties {
                let mut properties = TextRunProperties::read(&write::$write(self, &mut scope()));
                properties.unknown = with_name(properties.unknown.take(), None);
                properties
            }
        }
    )+};
}

/// Implements [`StyleList`] for each `CT_TextListStyle` node given (section 21.1.2.4.12).
macro_rules! style_list {
    ($($list:ty),+ $(,)?) => {$(
        impl StyleList for $list {
            fn default_paragraph(&self) -> Option<TextParagraphProperties> {
                paragraph_of(self.default_paragraph_style.as_deref())
            }

            fn level(&self, index: usize) -> Option<TextParagraphProperties> {
                match index {
                    0 => paragraph_of(self.list_level_1_text_style.as_deref()),
                    1 => paragraph_of(self.list_level_2_text_style.as_deref()),
                    2 => paragraph_of(self.list_level_3_text_style.as_deref()),
                    3 => paragraph_of(self.list_level_4_text_style.as_deref()),
                    4 => paragraph_of(self.list_level_5_text_style.as_deref()),
                    5 => paragraph_of(self.list_level_6_text_style.as_deref()),
                    6 => paragraph_of(self.list_level_7_text_style.as_deref()),
                    7 => paragraph_of(self.list_level_8_text_style.as_deref()),
                    8 => paragraph_of(self.list_level_9_text_style.as_deref()),
                    _ => None,
                }
            }
        }
    )+};
}

/// The last number a circled scheme writes as a circled character, the numbers past it in decimal.
const CIRCLED: u32 = 10;

/// A double-byte period: the full-width full stop.
const DOUBLE_BYTE_PERIOD: Punctuation = ("", "\u{FF0E}");

/// `ea1JpnKorPlain`, "`TypeC` 1-": each digit written alone, with 〇 for zero.
const JAPANESE: Sequence = Sequence::Format(StNumberFormatMember::IdeographDigital);

const MINUS: Punctuation = ("", "-");

/// The namespaces of the nodes under `a:pPr` and `a:rPr`: `DrawingML`'s, and the relationships' of
/// `r:id`, `r:embed` and `r:link`.
const NAMESPACES: [(&str, &str); 2] = [
    ("a", "http://schemas.openxmlformats.org/drawingml/2006/main"),
    (
        "r",
        "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
    ),
];

const PAREN_BOTH: Punctuation = ("(", ")");

const PAREN_R: Punctuation = ("", ")");

const PERIOD: Punctuation = ("", ".");

const PLAIN: Punctuation = ("", "");

/// `ea1ChsPlain`, "`TypeA` 1-99, `TypeC` 100-".
const SIMPLIFIED_CHINESE: Sequence = Sequence::Until(
    StNumberFormatMember::ChineseCounting,
    99,
    StNumberFormatMember::IdeographDigital,
);

/// `ea1ChtPlain`, "`TypeA` 1-19, `TypeC` 20-".
const TRADITIONAL_CHINESE: Sequence = Sequence::Until(
    StNumberFormatMember::TaiwaneseCounting,
    19,
    StNumberFormatMember::IdeographDigital,
);

const WINGDINGS: &str = "Wingdings";

/// Wingdings' black circled zero, followed by its black circled 1 to 10.
const WINGDINGS_BLACK_ZERO: u32 = 0x8B;

/// Wingdings' white circled zero, "circle[0x0080-]", followed by its white circled 1 to 10.
const WINGDINGS_WHITE_ZERO: u32 = 0x80;

/// A node that holds a paragraph's properties: `a:pPr`, `a:defPPr`, `a:lvl1pPr` to `a:lvl9pPr`
/// (sections 21.1.2.2.7, 21.1.2.2.2 and 21.1.2.4.13 to 21.1.2.4.21).
pub trait ParagraphLevel {
    /// The node's properties as an `a:pPr`.
    #[must_use = "this only builds the value"]
    fn paragraph_properties(&self) -> TextParagraphProperties;
}

/// A node that holds a run's properties: `a:rPr`, `a:defRPr`, `a:endParaRPr` (sections 21.1.2.3.9,
/// 21.1.2.3.2 and 21.1.2.2.3).
pub trait RunLevel {
    /// The node's properties as an `a:rPr`.
    #[must_use = "this only builds the value"]
    fn run_properties(&self) -> TextRunProperties;
}

/// A list of styles: `a:lstStyle`, `p:titleStyle`, `p:bodyStyle`, `p:otherStyle`,
/// `p:defaultTextStyle`, `p:notesStyle` (sections 21.1.2.4.12, 19.3.1.49, 19.3.1.5, 19.3.1.35,
/// 19.2.1.8 and 19.3.1.28).
pub trait StyleList {
    /// The list's `a:defPPr`.
    #[must_use = "this only builds the value"]
    fn default_paragraph(&self) -> Option<TextParagraphProperties>;

    /// The list's `a:lvl1pPr` for `index` 0, to its `a:lvl9pPr` for `index` 8; `None` above 8.
    #[must_use = "this only builds the value"]
    fn level(&self, index: usize) -> Option<TextParagraphProperties>;
}

/// What a text field of the type `kind` shows, by the reserved values of `a:fld`'s `type`
/// (ECMA-376 Part 1, section 21.1.2.2.4).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum FieldKind {
    /// `datetime`, "default date time format for the rendering application", and `datetime1` to
    /// `datetime7`, dates such as "MM/DD/YYYY".
    Date,
    /// `datetime8` and `datetime9`: "MM/DD/YYYY hh:mm AM/PM" and "MM/DD/YYYY hh:mm:ss AM/PM".
    DateAndTime,
    /// `slidenum`: "presentation slide number".
    SlideNumber,
    /// `datetime10` to `datetime13`: "hh:mm", "hh:mm:ss", "hh:mm AM/PM" and "hh:mm:ss: AM/PM".
    Time,
}

/// The nine levels of text, level 0 to level 8 (section 21.1.2.4.13).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct TextLevels {
    /// The properties of the paragraphs of each level, `lvl="0"` first.
    pub levels: [TextParagraphProperties; 9],
}

/// The text before an auto-numbered bullet's number and the text after it.
type Punctuation = (&'static str, &'static str);

/// How an auto-number scheme writes its numbers.
enum Sequence {
    Format(StNumberFormatMember),
    /// The numbers to the given one in the first Word number format, those past it in the second.
    Until(StNumberFormatMember, u32, StNumberFormatMember),
    /// The numbers to [`CIRCLED`] as the Wingdings character that many places past the given
    /// zero, those past it in decimal.
    Wingdings(u32),
}

impl ParagraphLevel for TextParagraphProperties {
    fn paragraph_properties(&self) -> TextParagraphProperties {
        self.clone()
    }
}

impl RunLevel for TextRunProperties {
    fn run_properties(&self) -> TextRunProperties {
        self.clone()
    }
}

impl TextLevels {
    /// The nine levels of `list`, each laid over the list's `a:defPPr` alone (sections 21.1.2.2.2
    /// and 21.1.2.4.13).
    #[must_use = "this only builds the value"]
    pub fn of<L>(list: &L) -> Self
    where
        L: StyleList + ?Sized,
    {
        let default = list.default_paragraph().unwrap_or_default();
        Self {
            levels: array::from_fn(|index| {
                list.level(index)
                    .map_or_else(|| default.clone(), |level| paragraph_over(&level, &default))
            }),
        }
    }

    /// These levels laid over `base`, level by level, these winning value by value.
    #[must_use = "this only returns the value"]
    pub fn over(&self, base: &Self) -> Self {
        Self {
            levels: array::from_fn(|index| {
                paragraph_over(&self.levels[index], &base.levels[index])
            }),
        }
    }

    /// The properties of a paragraph whose own `a:pPr` is `own`: `own` laid over the level its
    /// `lvl` names, level 0 when it names none of the nine or `own` is `None` (section 21.1.2.2.7).
    #[must_use = "this only returns the value"]
    pub fn paragraph(&self, own: Option<&TextParagraphProperties>) -> TextParagraphProperties {
        let level = own
            .and_then(|properties| properties.lvl.as_ref())
            .and_then(|lvl| lvl.value().ok())
            .and_then(|value| usize::try_from(value).ok())
            .and_then(|index| self.levels.get(index))
            .unwrap_or(&self.levels[0]);
        own.map_or_else(
            || level.clone(),
            |properties| paragraph_over(properties, level),
        )
    }
}

paragraph_level!(
    DefaultParagraphStyle => default_paragraph_style,
    ListLevel1TextStyle => list_level1text_style,
    ListLevel2TextStyle => list_level2text_style,
    ListLevel3TextStyle => list_level3text_style,
    ListLevel4TextStyle => list_level4text_style,
    ListLevel5TextStyle => list_level5text_style,
    ListLevel6TextStyle => list_level6text_style,
    ListLevel7TextStyle => list_level7text_style,
    ListLevel8TextStyle => list_level8text_style,
    ListLevel9TextStyle => list_level9text_style,
);

run_level!(
    DefaultTextRunProperties => default_text_run_properties,
    EndParagraphRunProperties => end_paragraph_run_properties,
);

style_list!(
    TextListStyles,
    SlideMasterTitleTextStyle,
    SlideMasterBodyTextStyle,
    SlideMasterOtherTextStyle,
    PresentationDefaultTextStyle,
    NotesTextStyle,
);

/// The font the labels 1 to 10 of `scheme` are characters of: `Wingdings` for
/// `circleNumWdBlackPlain` and `circleNumWdWhitePlain`, `None` for the other schemes (section
/// 20.1.10.61).
///
/// [`auto_number_label_font`] gives the font of one label.
#[must_use = "this only returns the value"]
pub fn auto_number_font(scheme: TextAutoNumberSchemesMember) -> Option<&'static str> {
    matches!(scheme_parts(scheme), Some((Sequence::Wingdings(_), _))).then_some(WINGDINGS)
}

/// The font of the label [`auto_number_label`] writes for `number` in `scheme`: `Wingdings` where
/// the label is a Wingdings character, `None` where it is digits or letters of the text's font.
#[must_use = "this only returns the value"]
pub fn auto_number_label_font(
    scheme: TextAutoNumberSchemesMember,
    number: u32,
) -> Option<&'static str> {
    (1..=CIRCLED)
        .contains(&number)
        .then(|| auto_number_font(scheme))
        .flatten()
}

/// The label of the auto-numbered bullet `number` in `scheme` (ECMA-376 Part 1, sections
/// 21.1.2.4.1 and 20.1.10.61): its digits or letters with the scheme's punctuation.
///
/// `number` is the caller's count. One past 32767, the largest `startAt` (section 20.1.10.63), is
/// written as any other; `None` for a number below 1 and for a member this code does not know.
///
/// The digits and letters are those of the Word number format of the same name (section
/// 17.18.59). `TypeA` and `TypeC`, which the standard does not define, are read as [MS-OI29500]
/// 2.1.1338 gives them: ten written 十, and each digit written alone with 〇 for zero.
///
/// | Scheme | The standard's words | Word number format | Punctuation |
/// | --- | --- | --- | --- |
/// | `alphaLcParenBoth` | (a), (b), (c), … | `lowerLetter` | `(` and `)` |
/// | `alphaLcParenR` | a), b), c), … | `lowerLetter` | `)` |
/// | `alphaLcPeriod` | a., b., c., … | `lowerLetter` | `.` |
/// | `alphaUcParenBoth` | (A), (B), (C), … | `upperLetter` | `(` and `)` |
/// | `alphaUcParenR` | A), B), C), … | `upperLetter` | `)` |
/// | `alphaUcPeriod` | A., B., C., … | `upperLetter` | `.` |
/// | `arabic1Minus` | Bidi Arabic 1 (`AraAlpha`) with ANSI minus symbol | `arabicAlpha` | `-` |
/// | `arabic2Minus` | Bidi Arabic 2 (`AraAbjad`) with ANSI minus symbol | `arabicAbjad` | `-` |
/// | `arabicDbPeriod` | Dbl-byte Arabic numbers w/ double-byte period | `decimalFullWidth` | `．` (U+FF0E) |
/// | `arabicDbPlain` | Dbl-byte Arabic numbers | `decimalFullWidth` | none |
/// | `arabicParenBoth` | (1), (2), (3), … | `decimal` | `(` and `)` |
/// | `arabicParenR` | 1), 2), 3), … | `decimal` | `)` |
/// | `arabicPeriod` | 1., 2., 3., … | `decimal` | `.` |
/// | `arabicPlain` | 1, 2, 3, … | `decimal` | none |
/// | `circleNumDbPlain` | Dbl-byte circle numbers (1-10 circle[0x2460-], 11- arabic numbers) | `decimalEnclosedCircle` to 10, `decimal` past it | none |
/// | `circleNumWdBlackPlain` | Wingdings black circle numbers | none: to 10, U+008B, Wingdings' black circled zero, plus the number; `decimal` past it | none |
/// | `circleNumWdWhitePlain` | Wingdings white circle numbers (0-10 circle[0x0080-], 11- arabic numbers) | none: to 10, U+0080 plus the number; `decimal` past it | none |
/// | `ea1ChsPeriod` | EA: Simplified Chinese w/ single-byte period | `chineseCounting` to 99, `ideographDigital` past it | `.` |
/// | `ea1ChsPlain` | EA: Simplified Chinese (`TypeA` 1-99, `TypeC` 100-) | `chineseCounting` to 99, `ideographDigital` past it | none |
/// | `ea1ChtPeriod` | EA: Traditional Chinese w/ single-byte period | `taiwaneseCounting` to 19, `ideographDigital` past it | `.` |
/// | `ea1ChtPlain` | EA: Traditional Chinese (`TypeA` 1-19, `TypeC` 20-) | `taiwaneseCounting` to 19, `ideographDigital` past it | none |
/// | `ea1JpnChsDbPeriod` | EA: Japanese w/ double-byte period | `ideographDigital`, the Japanese `TypeC 1-` of `ea1JpnKorPlain` | `．` (U+FF0E) |
/// | `ea1JpnKorPeriod` | EA: Japanese/Korean w/ single-byte period | `ideographDigital` | `.` |
/// | `ea1JpnKorPlain` | EA: Japanese/Korean (`TypeC` 1-) | `ideographDigital` | none |
/// | `hebrew2Minus` | Bidi Hebrew 2 with ANSI minus symbol | `hebrew2` | `-` |
/// | `hindiAlpha1Period` | Hindi alphabet period - consonants | `hindiConsonants` | `.` |
/// | `hindiAlphaPeriod` | Hindi alphabet period - vowels | `hindiVowels` | `.` |
/// | `hindiNumParenR` | Hindi numerical parentheses - right | `hindiNumbers` | `)` |
/// | `hindiNumPeriod` | Hindi numerical period | `hindiNumbers` | `.` |
/// | `romanLcParenBoth` | (i), (ii), (iii), … | `lowerRoman` | `(` and `)` |
/// | `romanLcParenR` | i), ii), iii), … | `lowerRoman` | `)` |
/// | `romanLcPeriod` | i., ii., iii., … | `lowerRoman` | `.` |
/// | `romanUcParenBoth` | (I), (II), (III), … | `upperRoman` | `(` and `)` |
/// | `romanUcParenR` | I), II), III), … | `upperRoman` | `)` |
/// | `romanUcPeriod` | I., II., III., … | `upperRoman` | `.` |
/// | `thaiAlphaParenBoth` | Thai alphabet parentheses - both | `thaiLetters` | `(` and `)` |
/// | `thaiAlphaParenR` | Thai alphabet parentheses - right | `thaiLetters` | `)` |
/// | `thaiAlphaPeriod` | Thai alphabet period | `thaiLetters` | `.` |
/// | `thaiNumParenBoth` | Thai numerical parentheses - both | `thaiNumbers` | `(` and `)` |
/// | `thaiNumParenR` | Thai numerical parentheses - right | `thaiNumbers` | `)` |
/// | `thaiNumPeriod` | Thai numerical period | `thaiNumbers` | `.` |
#[must_use = "this only returns the value"]
pub fn auto_number_label(scheme: TextAutoNumberSchemesMember, number: u32) -> Option<String> {
    let (sequence, (before, after)) = scheme_parts(scheme)?;
    if number == 0 {
        return None;
    }
    let value = i64::from(number);
    let digits = match sequence {
        Sequence::Format(format) => format_number(value, format),
        Sequence::Until(first, last, rest) => {
            format_number(value, if number <= last { first } else { rest })
        }
        Sequence::Wingdings(zero) if number <= CIRCLED => {
            char::from_u32(zero + number).map(String::from)
        }
        Sequence::Wingdings(_) => format_number(value, StNumberFormatMember::Decimal),
    }?;
    Some(format!("{before}{digits}{after}"))
}

/// The kind of the field type `kind`; `None` for a value the section does not reserve.
#[must_use = "this only returns the value"]
pub fn field_kind(kind: &str) -> Option<FieldKind> {
    match kind {
        "slidenum" => Some(FieldKind::SlideNumber),
        "datetime" | "datetime1" | "datetime2" | "datetime3" | "datetime4" | "datetime5"
        | "datetime6" | "datetime7" => Some(FieldKind::Date),
        "datetime8" | "datetime9" => Some(FieldKind::DateAndTime),
        "datetime10" | "datetime11" | "datetime12" | "datetime13" => Some(FieldKind::Time),
        _ => None,
    }
}

/// `over` laid on `base`, two elements of `shape`, as [`paragraph_over`] says; a child named as
/// `inner`'s element is laid over the one `base` holds by `inner`, not replaced.
fn lay(base: &mut Element, over: &Element, shape: &Shape, inner: Option<&Shape>) {
    for attribute in &over.attributes {
        let held = base.attributes.iter_mut().find(|held| {
            held.name.local == attribute.name.local
                && held.name.namespace == attribute.name.namespace
        });
        match held {
            Some(found) => found.value.clone_from(&attribute.value),
            None => base.attributes.push(attribute.clone()),
        }
    }
    for declaration in &over.namespace_declarations {
        let held = base
            .namespace_declarations
            .iter_mut()
            .find(|held| held.prefix == declaration.prefix);
        match held {
            Some(found) => found.uri.clone_from(&declaration.uri),
            None => base.namespace_declarations.push(declaration.clone()),
        }
    }
    if over.children.iter().any(|node| slot(shape, node).is_none()) {
        base.children.retain(|node| slot(shape, node).is_some());
    }
    for node in &over.children {
        let Some(position) = slot(shape, node) else {
            base.children.push(node.clone());
            continue;
        };
        if let Some(at) = base
            .children
            .iter()
            .position(|kept| slot(shape, kept) == Some(position))
        {
            match (&mut base.children[at], node, inner) {
                (Node::Element(kept), Node::Element(child), Some(run))
                    if named(child, run.name) =>
                {
                    lay(kept, child, run, None);
                }
                (kept, ..) => kept.clone_from(node),
            }
        } else {
            let at = base
                .children
                .iter()
                .position(|kept| slot(shape, kept).is_some_and(|later| later > position))
                .unwrap_or(base.children.len());
            base.children.insert(at, node.clone());
        }
    }
}

/// `over` laid on `base`: both written as their elements by `written`, laid by [`lay`], and read
/// back.
fn laid<T>(
    over: &T,
    base: &T,
    written: fn(&T, &mut Scope) -> Element,
    shape: &Shape,
    inner: Option<&Shape>,
) -> T
where
    T: Read,
{
    let mut bound = scope();
    let mut element = written(base, &mut bound);
    lay(&mut element, &written(over, &mut bound), shape, inner);
    T::read(&element)
}

/// Whether `element` is named `tag`.
fn named(element: &Element, (namespace, local): Tag) -> bool {
    &*element.name.local == local
        && element.name.namespace == namespace.map_or(Namespace::None, Namespace::Known)
}

/// The properties `node` holds as an `a:pPr`, when there is a node.
fn paragraph_of<N>(node: Option<&N>) -> Option<TextParagraphProperties>
where
    N: ParagraphLevel,
{
    node.map(ParagraphLevel::paragraph_properties)
}

/// `over` laid on `base`, value by value (section 21.1.2.2.7).
///
/// An attribute or a child `over` states replaces `base`'s, a child by its declared position, and
/// `a:defRPr` is laid over `base`'s by [`run_over`]. Undeclared children are `over`'s, if it holds
/// any, else `base`'s.
#[must_use = "this only returns the value"]
pub fn paragraph_over(
    over: &TextParagraphProperties,
    base: &TextParagraphProperties,
) -> TextParagraphProperties {
    let mut properties = laid(
        over,
        base,
        write::text_paragraph_properties,
        &TEXT_PARAGRAPH_PROPERTIES_SHAPE,
        Some(&DEFAULT_TEXT_RUN_PROPERTIES_SHAPE),
    );
    let name = name_of(over.unknown()).or_else(|| name_of(base.unknown()));
    properties.unknown = with_name(properties.unknown.take(), name);
    properties
}

/// `over` laid on `base`, value by value (section 21.1.2.3.2).
///
/// An attribute or a child `over` states replaces `base`'s, a child whole and by its declared
/// position. Undeclared children are `over`'s, if it holds any, else `base`'s.
#[must_use = "this only returns the value"]
pub fn run_over(over: &TextRunProperties, base: &TextRunProperties) -> TextRunProperties {
    let mut properties = laid(
        over,
        base,
        write::text_run_properties,
        &TEXT_RUN_PROPERTIES_SHAPE,
        None,
    );
    let name = name_of(over.unknown()).or_else(|| name_of(base.unknown()));
    properties.unknown = with_name(properties.unknown.take(), name);
    properties
}

/// The name `unknown` keeps the element it was read from under; `None` without a record.
fn name_of(unknown: Option<&Unknown>) -> Option<Box<QName>> {
    unknown?.name.clone()
}

/// `held` named `name`; `None` when that leaves it empty.
fn with_name(held: Option<Box<Unknown>>, name: Option<Box<QName>>) -> Option<Box<Unknown>> {
    let mut unknown = held.unwrap_or_default();
    unknown.name = name;
    (!unknown.is_empty()).then_some(unknown)
}

/// The sequence and the punctuation of `scheme`, as [`auto_number_label`]'s table gives them;
/// `None` for a member this code does not know.
const fn scheme_parts(scheme: TextAutoNumberSchemesMember) -> Option<(Sequence, Punctuation)> {
    use StNumberFormatMember as F;
    use TextAutoNumberSchemesMember as S;

    let parts = match scheme {
        S::AlphaLcParenBoth => (Sequence::Format(F::LowerLetter), PAREN_BOTH),
        S::AlphaLcParenR => (Sequence::Format(F::LowerLetter), PAREN_R),
        S::AlphaLcPeriod => (Sequence::Format(F::LowerLetter), PERIOD),
        S::AlphaUcParenBoth => (Sequence::Format(F::UpperLetter), PAREN_BOTH),
        S::AlphaUcParenR => (Sequence::Format(F::UpperLetter), PAREN_R),
        S::AlphaUcPeriod => (Sequence::Format(F::UpperLetter), PERIOD),
        S::Arabic1Minus => (Sequence::Format(F::ArabicAlpha), MINUS),
        S::Arabic2Minus => (Sequence::Format(F::ArabicAbjad), MINUS),
        S::ArabicDbPeriod => (Sequence::Format(F::DecimalFullWidth), DOUBLE_BYTE_PERIOD),
        S::ArabicDbPlain => (Sequence::Format(F::DecimalFullWidth), PLAIN),
        S::ArabicParenBoth => (Sequence::Format(F::Decimal), PAREN_BOTH),
        S::ArabicParenR => (Sequence::Format(F::Decimal), PAREN_R),
        S::ArabicPeriod => (Sequence::Format(F::Decimal), PERIOD),
        S::ArabicPlain => (Sequence::Format(F::Decimal), PLAIN),
        S::CircleNumDbPlain => (
            Sequence::Until(F::DecimalEnclosedCircle, CIRCLED, F::Decimal),
            PLAIN,
        ),
        S::CircleNumWdBlackPlain => (Sequence::Wingdings(WINGDINGS_BLACK_ZERO), PLAIN),
        S::CircleNumWdWhitePlain => (Sequence::Wingdings(WINGDINGS_WHITE_ZERO), PLAIN),
        S::Ea1ChsPeriod => (SIMPLIFIED_CHINESE, PERIOD),
        S::Ea1ChsPlain => (SIMPLIFIED_CHINESE, PLAIN),
        S::Ea1ChtPeriod => (TRADITIONAL_CHINESE, PERIOD),
        S::Ea1ChtPlain => (TRADITIONAL_CHINESE, PLAIN),
        S::Ea1JpnChsDbPeriod => (JAPANESE, DOUBLE_BYTE_PERIOD),
        S::Ea1JpnKorPeriod => (JAPANESE, PERIOD),
        S::Ea1JpnKorPlain => (JAPANESE, PLAIN),
        S::Hebrew2Minus => (Sequence::Format(F::Hebrew2), MINUS),
        S::HindiAlpha1Period => (Sequence::Format(F::HindiConsonants), PERIOD),
        S::HindiAlphaPeriod => (Sequence::Format(F::HindiVowels), PERIOD),
        S::HindiNumParenR => (Sequence::Format(F::HindiNumbers), PAREN_R),
        S::HindiNumPeriod => (Sequence::Format(F::HindiNumbers), PERIOD),
        S::RomanLcParenBoth => (Sequence::Format(F::LowerRoman), PAREN_BOTH),
        S::RomanLcParenR => (Sequence::Format(F::LowerRoman), PAREN_R),
        S::RomanLcPeriod => (Sequence::Format(F::LowerRoman), PERIOD),
        S::RomanUcParenBoth => (Sequence::Format(F::UpperRoman), PAREN_BOTH),
        S::RomanUcParenR => (Sequence::Format(F::UpperRoman), PAREN_R),
        S::RomanUcPeriod => (Sequence::Format(F::UpperRoman), PERIOD),
        S::ThaiAlphaParenBoth => (Sequence::Format(F::ThaiLetters), PAREN_BOTH),
        S::ThaiAlphaParenR => (Sequence::Format(F::ThaiLetters), PAREN_R),
        S::ThaiAlphaPeriod => (Sequence::Format(F::ThaiLetters), PERIOD),
        S::ThaiNumParenBoth => (Sequence::Format(F::ThaiNumbers), PAREN_BOTH),
        S::ThaiNumParenR => (Sequence::Format(F::ThaiNumbers), PAREN_R),
        S::ThaiNumPeriod => (Sequence::Format(F::ThaiNumbers), PERIOD),
        _ => return None,
    };
    Some(parts)
}

/// A scope that binds [`NAMESPACES`], so that an element written in it carries only its node's own
/// declarations and reads back as the same node.
fn scope() -> Scope {
    let mut bound = Scope::default();
    bound.start(
        &NAMESPACES
            .map(|(prefix, uri)| NamespaceDeclaration::new(prefix.to_owned(), uri.to_owned())),
    );
    bound
}

/// The position of `shape` that takes `node`; `None` for a node no declared position takes.
fn slot(shape: &Shape, node: &Node) -> Option<usize> {
    if let Node::Element(element) = node {
        shape.slot_of(element)
    } else {
        None
    }
}
