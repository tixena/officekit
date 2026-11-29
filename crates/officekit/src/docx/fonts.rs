//! The font family a run's `w:rFonts` names, with the theme's fonts, and the font slot each
//! character of a run takes (ECMA-376 Part 1, sections 17.3.2.26, 17.18.96 and 17.15.1.88).

mod likely_subtags;
#[cfg(test)]
mod tests;

use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;

use officekit_markup::drawing::{ComplexScriptFont, EastAsianFont, Font, LatinFont, Theme};
use officekit_markup::wordprocessing::{
    CharacterSetSupportedByFont, RunFonts, ThemeFont, ThemeFontLanguages, ThemeFontMember,
};

use self::likely_subtags::LIKELY_SUBTAGS;

/// The script a theme lists a language under when it lacks the language's likely script: ISO
/// 15924's Kore is Hangul with Han, and the example themes of sections 20.1.4.1.24 and
/// 20.1.4.1.25 list Korean under Hang.
const SCRIPT_FALLBACKS: [(&str, &str); 1] = [("Kore", "Hang")];

/// The codes of `w:charset`'s `w:val` for GB2312 and Big5 (Part 4, section 14.5.1.1; Part 1,
/// section 18.4.1).
const CHINESE_CHARSET_CODES: [u8; 2] = [0x86, 0x88];

/// The names and aliases IANA registers for Big5, GB2312 and GBK, the name Part 4 gives the code
/// 0x86 that section 18.4.1 calls `GB2312_CHARSET`.
const CHINESE_CHARSET_NAMES: [&str; 9] = [
    "Big5",
    "CP936",
    "GB2312",
    "GBK",
    "MS936",
    "csBig5",
    "csGB2312",
    "csGBK",
    "windows-936",
];

/// Every character of a row: the row's own range bounds it.
const EVERY: &[(u16, u16)] = &[(0x0000, 0xFFFF)];

/// "ASCII font".
const ASCII: &[Clause] = &[Clause {
    characters: EVERY,
    condition: Condition::Always,
    slot: FontSlot::Ascii,
}];

/// "East Asian font".
const EAST_ASIAN: &[Clause] = &[Clause {
    characters: EVERY,
    condition: Condition::Always,
    slot: FontSlot::EastAsian,
}];

/// "High ANSI font".
const HIGH_ANSI: &[Clause] = &[Clause {
    characters: EVERY,
    condition: Condition::Always,
    slot: FontSlot::HighAnsi,
}];

/// "If the value of the hint attribute is eastAsia then East Asian font is used, otherwise High
/// ANSI font is used."
const HINT: &[Clause] = &[
    Clause {
        characters: EVERY,
        condition: Condition::Hint,
        slot: FontSlot::EastAsian,
    },
    Clause {
        characters: EVERY,
        condition: Condition::Always,
        slot: FontSlot::HighAnsi,
    },
];

/// Latin Extended-A, Latin Extended-B and IPA Extensions: High ANSI font, and East Asian font
/// under the hint with a Chinese language or East Asian font.
const HINT_CHINESE: &[Clause] = &[
    Clause {
        characters: EVERY,
        condition: Condition::HintChinese,
        slot: FontSlot::EastAsian,
    },
    Clause {
        characters: EVERY,
        condition: Condition::Always,
        slot: FontSlot::HighAnsi,
    },
];

/// Latin Extended Additional: High ANSI font, and East Asian font under the hint with a Chinese
/// language.
const HINT_CHINESE_LANGUAGE: &[Clause] = &[
    Clause {
        characters: EVERY,
        condition: Condition::HintChineseLanguage,
        slot: FontSlot::EastAsian,
    },
    Clause {
        characters: EVERY,
        condition: Condition::Always,
        slot: FontSlot::HighAnsi,
    },
];

/// Latin-1 Supplement: High ANSI font, with East Asian font for the first list under the hint and
/// for the second under the hint with a Chinese language.
const LATIN_1_SUPPLEMENT: &[Clause] = &[
    Clause {
        characters: &[
            (0x00A1, 0x00A1),
            (0x00A4, 0x00A4),
            (0x00A7, 0x00A8),
            (0x00AA, 0x00AA),
            (0x00AD, 0x00AD),
            (0x00AF, 0x00AF),
            (0x00B0, 0x00B4),
            (0x00B6, 0x00BA),
            (0x00BC, 0x00BF),
            (0x00D7, 0x00D7),
            (0x00F7, 0x00F7),
        ],
        condition: Condition::Hint,
        slot: FontSlot::EastAsian,
    },
    Clause {
        characters: &[
            (0x00E0, 0x00E1),
            (0x00E8, 0x00EA),
            (0x00EC, 0x00ED),
            (0x00F2, 0x00F3),
            (0x00F9, 0x00FA),
            (0x00FC, 0x00FC),
        ],
        condition: Condition::HintChineseLanguage,
        slot: FontSlot::EastAsian,
    },
    Clause {
        characters: EVERY,
        condition: Condition::Always,
        slot: FontSlot::HighAnsi,
    },
];

/// Alphabetic Presentation Forms: East Asian font for FB00 to FB1C under the hint, otherwise High
/// ANSI font, and ASCII font for FB1D to FB4F.
const ALPHABETIC_PRESENTATION_FORMS: &[Clause] = &[
    Clause {
        characters: &[(0xFB00, 0xFB1C)],
        condition: Condition::Hint,
        slot: FontSlot::EastAsian,
    },
    Clause {
        characters: &[(0xFB1D, 0xFB4F)],
        condition: Condition::Always,
        slot: FontSlot::Ascii,
    },
    Clause {
        characters: EVERY,
        condition: Condition::Always,
        slot: FontSlot::HighAnsi,
    },
];

/// The table of step 1 of section 17.3.2.26, row by row in the standard's order, which is sorted:
/// each Unicode block's first and last code points, and the clauses of its classification, of
/// which the first that holds gives the slot.
static TABLE: [(u16, u16, &[Clause]); 61] = [
    (0x0000, 0x007F, ASCII),
    (0x00A0, 0x00FF, LATIN_1_SUPPLEMENT),
    (0x0100, 0x017F, HINT_CHINESE),
    (0x0180, 0x024F, HINT_CHINESE),
    (0x0250, 0x02AF, HINT_CHINESE),
    (0x02B0, 0x02FF, HINT),
    (0x0300, 0x036F, HINT),
    (0x0370, 0x03CF, HINT),
    (0x0400, 0x04FF, HINT),
    (0x0590, 0x05FF, ASCII),
    (0x0600, 0x06FF, ASCII),
    (0x0700, 0x074F, ASCII),
    (0x0750, 0x077F, ASCII),
    (0x0780, 0x07BF, ASCII),
    (0x1100, 0x11FF, EAST_ASIAN),
    (0x1E00, 0x1EFF, HINT_CHINESE_LANGUAGE),
    (0x1F00, 0x1FFF, HIGH_ANSI),
    (0x2000, 0x206F, HINT),
    (0x2070, 0x209F, HINT),
    (0x20A0, 0x20CF, HINT),
    (0x20D0, 0x20FF, HINT),
    (0x2100, 0x214F, HINT),
    (0x2150, 0x218F, HINT),
    (0x2190, 0x21FF, HINT),
    (0x2200, 0x22FF, HINT),
    (0x2300, 0x23FF, HINT),
    (0x2400, 0x243F, HINT),
    (0x2440, 0x245F, HINT),
    (0x2460, 0x24FF, HINT),
    (0x2500, 0x257F, HINT),
    (0x2580, 0x259F, HINT),
    (0x25A0, 0x25FF, HINT),
    (0x2600, 0x26FF, HINT),
    (0x2700, 0x27BF, HINT),
    (0x2E80, 0x2EFF, EAST_ASIAN),
    (0x2F00, 0x2FDF, EAST_ASIAN),
    (0x2FF0, 0x2FFF, EAST_ASIAN),
    (0x3000, 0x303F, EAST_ASIAN),
    (0x3040, 0x309F, EAST_ASIAN),
    (0x30A0, 0x30FF, EAST_ASIAN),
    (0x3100, 0x312F, EAST_ASIAN),
    (0x3130, 0x318F, EAST_ASIAN),
    (0x3190, 0x319F, EAST_ASIAN),
    (0x3200, 0x32FF, EAST_ASIAN),
    (0x3300, 0x33FF, EAST_ASIAN),
    (0x3400, 0x4DBF, EAST_ASIAN),
    (0x4E00, 0x9FAF, EAST_ASIAN),
    (0xA000, 0xA48F, EAST_ASIAN),
    (0xA490, 0xA4CF, EAST_ASIAN),
    (0xAC00, 0xD7AF, EAST_ASIAN),
    (0xD800, 0xDB7F, EAST_ASIAN),
    (0xDB80, 0xDBFF, EAST_ASIAN),
    (0xDC00, 0xDFFF, EAST_ASIAN),
    (0xE000, 0xF8FF, HINT),
    (0xF900, 0xFAFF, EAST_ASIAN),
    (0xFB00, 0xFB4F, ALPHABETIC_PRESENTATION_FORMS),
    (0xFB50, 0xFDFF, ASCII),
    (0xFE30, 0xFE4F, EAST_ASIAN),
    (0xFE50, 0xFE6F, EAST_ASIAN),
    (0xFE70, 0xFEFE, ASCII),
    (0xFF00, 0xFFEF, EAST_ASIAN),
];

/// A clause of a row of the table: the characters of `characters` take `slot` when `condition`
/// holds.
#[derive(Debug)]
struct Clause {
    /// Ranges of code points, first and last included.
    characters: &'static [(u16, u16)],
    condition: Condition,
    slot: FontSlot,
}

/// One of a theme's two collections of fonts, `a:majorFont` or `a:minorFont` (sections
/// 20.1.4.1.24 and 20.1.4.1.25).
#[derive(Clone, Debug, Default)]
struct Collection {
    complex_script: Option<Box<str>>,
    east_asian: Option<Box<str>>,
    latin: Option<Box<str>>,
    supplemental: Vec<Font>,
}

/// When a clause of the table holds.
#[derive(Clone, Copy, Debug)]
enum Condition {
    Always,
    /// "the value of the hint attribute is eastAsia".
    Hint,
    /// The hint, with [`SlotContext::chinese`].
    HintChinese,
    /// The hint, with [`SlotContext::east_asian_language`] Chinese.
    HintChineseLanguage,
}

/// The language component of the language a run's `w:lang` states in `w:eastAsia`, as far as
/// section 17.3.2.26 reads it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum EastAsianLanguage {
    /// The language component is "zh".
    Chinese,
    /// Any other language component, or no language.
    #[default]
    Other,
}

/// The font slot of a character in a run (section 17.3.2.26): which of the four fonts of
/// `w:rFonts` the character takes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum FontSlot {
    /// The font of `w:ascii`, or of `w:asciiTheme` when the run has it.
    Ascii,
    /// The font of `w:cs`, or of `w:cstheme` when the run has it.
    ComplexScript,
    /// The font of `w:eastAsia`, or of `w:eastAsiaTheme` when the run has it.
    EastAsian,
    /// The font of `w:hAnsi`, or of `w:hAnsiTheme` when the run has it.
    HighAnsi,
}

/// A language tag of `w:themeFontLang` and its script.
#[derive(Clone, Debug)]
struct Language {
    script: Option<String>,
    tag: String,
}

/// The family each of the four kinds of character of a run uses (section 17.3.2.26).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct RunFontFamilies {
    /// The family of the characters U+0000 to U+007F.
    pub ascii: Option<String>,
    /// The family of complex script characters.
    pub cs: Option<String>,
    /// The family of East Asian characters.
    pub east_asia: Option<String>,
    /// The family of the other characters, High ANSI.
    pub h_ansi: Option<String>,
}

/// What [`slot`] reads of a run besides the character (section 17.3.2.26).
///
/// The table reads the run's Chinese condition two ways, so two fields hold it: [`Self::chinese`],
/// the language or the East Asian font, for Latin Extended-A, Latin Extended-B and IPA
/// Extensions; and [`Self::east_asian_language`], the language alone, for Latin-1 Supplement's
/// second list and Latin Extended Additional.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct SlotContext {
    /// The language component of the language of `w:lang`'s `w:eastAsia` is "zh", or the character
    /// set of the East Asian font is Big5 or GB2312: [`chinese`] of the two.
    pub chinese: bool,
    /// There is `<w:cs/>` or `<w:rtl/>` in the run, each on by the rule of an on-off property
    /// (sections 17.3.2.7, 17.3.2.30 and 17.17.4).
    pub complex: bool,
    /// The language component of the language of `w:lang`'s `w:eastAsia`.
    pub east_asian_language: EastAsianLanguage,
    /// The value of `w:rFonts`'s `w:hint` is `eastAsia`.
    pub hint_east_asia: bool,
}

/// The major and the minor fonts of a theme (sections 20.1.4.1.24 and 20.1.4.1.25), for the eight
/// values of `ST_Theme` (section 17.18.96).
#[derive(Clone, Debug, Default)]
pub struct ThemeFonts {
    bidi: Option<Language>,
    east_asia: Option<Language>,
    major: Collection,
    minor: Collection,
    val: Option<Language>,
}

impl Clause {
    fn reaches(&self, unit: u16) -> bool {
        self.characters
            .iter()
            .any(|(first, last)| (*first..=*last).contains(&unit))
    }
}

impl Collection {
    /// The typeface of the `a:font` for `language` (sections 17.15.1.88 and 20.1.4.1.16): the one
    /// whose script is the tag itself, else the one whose script is the tag's script, else the one
    /// whose script is that script's fallback.
    fn for_language(&self, language: &Language) -> Option<&str> {
        if let Some(found) = self.for_script(&language.tag) {
            return Some(found);
        }
        let script = language.script.as_deref()?;
        self.for_script(script).or_else(|| {
            SCRIPT_FALLBACKS
                .iter()
                .filter(|(from, _)| from.eq_ignore_ascii_case(script))
                .find_map(|(_, to)| self.for_script(to))
        })
    }

    /// The typeface of the first `a:font` whose script is `script`, compared without case, and
    /// whose typeface is not empty.
    fn for_script(&self, script: &str) -> Option<&str> {
        self.supplemental.iter().find_map(|font| {
            font.script
                .as_deref()
                .filter(|found| found.eq_ignore_ascii_case(script))?;
            named(font.typeface.as_deref())
        })
    }

    fn new(
        latin: &LatinFont,
        east_asian: &EastAsianFont,
        complex_script: &ComplexScriptFont,
        supplemental: &[Font],
    ) -> Self {
        Self {
            complex_script: complex_script.typeface.clone(),
            east_asian: east_asian.typeface.clone(),
            latin: latin.typeface.clone(),
            supplemental: supplemental.to_vec(),
        }
    }
}

impl Condition {
    const fn holds(self, context: SlotContext) -> bool {
        match self {
            Self::Always => true,
            Self::Hint => context.hint_east_asia,
            Self::HintChinese => context.hint_east_asia && context.chinese,
            Self::HintChineseLanguage => {
                context.hint_east_asia
                    && matches!(context.east_asian_language, EastAsianLanguage::Chinese)
            }
        }
    }
}

impl EastAsianLanguage {
    /// The language component of `language`, a language tag such as `zh-TW`: its first subtag,
    /// compared without case.
    #[must_use = "this only returns the value"]
    pub fn of(language: Option<&str>) -> Self {
        let chinese = language
            .and_then(|tag| tag.split('-').next())
            .is_some_and(|subtag| subtag.eq_ignore_ascii_case("zh"));
        if chinese { Self::Chinese } else { Self::Other }
    }
}

impl FontSlot {
    /// Whether a character of this slot takes the run's complex script formatting, `w:bCs`,
    /// `w:iCs` and `w:szCs`, in place of `w:b`, `w:i` and `w:sz` (sections 17.3.2.2, 17.3.2.17 and
    /// 17.3.2.39): only one of the Complex Script slot does.
    #[must_use = "this only returns the value"]
    pub const fn complex_formatting(self) -> bool {
        matches!(self, Self::ComplexScript)
    }
}

impl RunFontFamilies {
    /// The family of the characters of `slot`.
    #[must_use = "this only returns the value"]
    pub fn of(&self, slot: FontSlot) -> Option<&str> {
        match slot {
            FontSlot::Ascii => self.ascii.as_deref(),
            FontSlot::ComplexScript => self.cs.as_deref(),
            FontSlot::EastAsian => self.east_asia.as_deref(),
            FontSlot::HighAnsi => self.h_ansi.as_deref(),
        }
    }
}

impl SlotContext {
    /// A run with no hint, not complex script, and neither a Chinese language nor a Chinese East
    /// Asian font.
    #[must_use = "this only builds the value"]
    pub const fn new() -> Self {
        Self {
            chinese: false,
            complex: false,
            east_asian_language: EastAsianLanguage::Other,
            hint_east_asia: false,
        }
    }

    /// This context with [`Self::chinese`] set to `chinese`.
    #[must_use = "this only builds the value"]
    pub const fn with_chinese(self, chinese: bool) -> Self {
        Self { chinese, ..self }
    }

    /// This context with [`Self::complex`] set to `complex`.
    #[must_use = "this only builds the value"]
    pub const fn with_complex(self, complex: bool) -> Self {
        Self { complex, ..self }
    }

    /// This context with [`Self::east_asian_language`] set to `language`.
    #[must_use = "this only builds the value"]
    pub const fn with_east_asian_language(self, language: EastAsianLanguage) -> Self {
        Self {
            east_asian_language: language,
            ..self
        }
    }

    /// This context with [`Self::hint_east_asia`] set to `hint_east_asia`.
    #[must_use = "this only builds the value"]
    pub const fn with_hint_east_asia(self, hint_east_asia: bool) -> Self {
        Self {
            hint_east_asia,
            ..self
        }
    }
}

impl ThemeFonts {
    /// The family each kind of character uses under `fonts`, a run's effective `w:rFonts`: the
    /// theme attribute of a kind when it is there, as section 17.3.2.26 says, else the plain one.
    #[must_use = "this only returns the value"]
    pub fn families(&self, fonts: Option<&RunFonts>) -> RunFontFamilies {
        fonts.map_or_else(RunFontFamilies::default, |found| RunFontFamilies {
            ascii: self.kind(found.ascii_theme.as_ref(), found.ascii.as_deref()),
            cs: self.kind(found.cstheme.as_ref(), found.cs.as_deref()),
            east_asia: self.kind(found.east_asia_theme.as_ref(), found.east_asia.as_deref()),
            h_ansi: self.kind(found.h_ansi_theme.as_ref(), found.h_ansi.as_deref()),
        })
    }

    /// The family the theme gives `value` (sections 17.18.96, 17.15.1.88 and 20.1.4.1.16): the
    /// `a:font` for the region's language, else `a:latin`, `a:ea` or `a:cs`; `None` with no theme
    /// and for a typeface that is empty.
    #[must_use = "this only returns the value"]
    pub fn family(&self, value: ThemeFontMember) -> Option<&str> {
        let (collection, language, own) = match value {
            ThemeFontMember::MajorAscii | ThemeFontMember::MajorHAnsi => {
                (&self.major, &self.val, &self.major.latin)
            }
            ThemeFontMember::MajorBidi => (&self.major, &self.bidi, &self.major.complex_script),
            ThemeFontMember::MajorEastAsia => {
                (&self.major, &self.east_asia, &self.major.east_asian)
            }
            ThemeFontMember::MinorAscii | ThemeFontMember::MinorHAnsi => {
                (&self.minor, &self.val, &self.minor.latin)
            }
            ThemeFontMember::MinorBidi => (&self.minor, &self.bidi, &self.minor.complex_script),
            ThemeFontMember::MinorEastAsia => {
                (&self.minor, &self.east_asia, &self.minor.east_asian)
            }
            _ => return None,
        };
        language
            .as_ref()
            .and_then(|found| collection.for_language(found))
            .or_else(|| named(own.as_deref()))
    }

    /// The family of one kind of character: that of its theme attribute when the attribute's text
    /// is a value of `ST_Theme`, else its plain attribute.
    fn kind(&self, theme: Option<&ThemeFont>, plain: Option<&str>) -> Option<String> {
        theme
            .and_then(|value| value.value().ok())
            .map_or(plain, |member| self.family(member))
            .map(str::to_owned)
    }

    /// `theme` is the theme part's root and `languages` the settings part's `w:themeFontLang`
    /// (section 17.15.1.88).
    #[must_use = "this only builds the value"]
    pub fn new(theme: Option<&Theme>, languages: Option<&ThemeFontLanguages>) -> Self {
        let scheme = theme.map(|root| &*root.elements.font_scheme);
        Self {
            bidi: languages.and_then(|found| found.bidi.as_deref().map(Language::new)),
            east_asia: languages.and_then(|found| found.east_asia.as_deref().map(Language::new)),
            major: scheme.map_or_else(Collection::default, |found| {
                let fonts = &found.major_font;
                Collection::new(
                    &fonts.latin_font,
                    &fonts.east_asian_font,
                    &fonts.complex_script_font,
                    &fonts.font,
                )
            }),
            minor: scheme.map_or_else(Collection::default, |found| {
                let fonts = &found.minor_fonts;
                Collection::new(
                    &fonts.latin_font,
                    &fonts.east_asian_font,
                    &fonts.complex_script_font,
                    &fonts.font,
                )
            }),
            val: languages.and_then(|found| found.val.as_deref().map(Language::new)),
        }
    }
}

impl Language {
    fn new(tag: &str) -> Self {
        Self {
            script: script_of(tag).map(str::to_owned),
            tag: tag.to_owned(),
        }
    }
}

/// Whether a run is Chinese as section 17.3.2.26 reads it: the language component of `language`
/// is "zh", or `charset` names Big5 or GB2312.
///
/// `language` is the `w:eastAsia` of the run's `w:lang`, and `charset` the `w:charset` of the font
/// table's `w:font` for the run's East Asian font, `w:eastAsiaTheme`'s when the run has it. It
/// names its set by `w:characterSet` when it has one, compared without case with the names and
/// aliases IANA registers, else by its code `w:val`, 86 or 88. GBK counts as GB2312: Part 4 gives
/// that name to the code 86, which section 18.4.1 calls `GB2312_CHARSET`.
#[must_use = "this only returns the value"]
pub fn chinese(language: Option<&str>, charset: Option<&CharacterSetSupportedByFont>) -> bool {
    matches!(EastAsianLanguage::of(language), EastAsianLanguage::Chinese)
        || charset.is_some_and(chinese_charset)
}

fn chinese_charset(charset: &CharacterSetSupportedByFont) -> bool {
    charset.character_set.as_deref().map_or_else(
        || {
            charset
                .val
                .as_ref()
                .and_then(|code| code.value().ok())
                .is_some_and(|code| CHINESE_CHARSET_CODES.contains(&code))
        },
        |name| {
            CHINESE_CHARSET_NAMES
                .iter()
                .any(|listed| listed.eq_ignore_ascii_case(name))
        },
    )
}

/// Step 1 of section 17.3.2.26: the slot the table's row for the UTF-16 code unit `unit` gives
/// under `context`; `None` where no row has it.
fn classification(unit: u16, context: SlotContext) -> Option<FontSlot> {
    let at = TABLE
        .binary_search_by(|(first, last, _)| {
            if *last < unit {
                Ordering::Less
            } else if *first > unit {
                Ordering::Greater
            } else {
                Ordering::Equal
            }
        })
        .ok()?;
    let (_, _, clauses) = TABLE.get(at)?;
    clauses
        .iter()
        .find(|clause| clause.condition.holds(context) && clause.reaches(unit))
        .map(|clause| clause.slot)
}

/// The most likely full id, `language_Script_REGION`, of the CLDR id `id` (Unicode CLDR's likely
/// subtags), as `zh_Hant_TW` for `zh_TW`.
pub(crate) fn likely_subtags(id: &str) -> Option<&'static str> {
    let at = LIKELY_SUBTAGS
        .binary_search_by(|(from, _)| (*from).cmp(id))
        .ok()?;
    LIKELY_SUBTAGS.get(at).map(|(_, to)| *to)
}

/// `typeface` when it names a font: an empty one names none.
fn named(typeface: Option<&str>) -> Option<&str> {
    typeface.filter(|name| !name.is_empty())
}

/// The region subtag of the language tag `tag`, upper case: two letters or three digits after the
/// first subtag and before any singleton, as `TW` in `zh-TW`.
fn region_subtag(tag: &str) -> Option<String> {
    tag.split('-')
        .skip(1)
        .take_while(|subtag| subtag.len() > 1)
        .find(|subtag| {
            (subtag.len() == 2 && subtag.bytes().all(|byte| byte.is_ascii_alphabetic()))
                || (subtag.len() == 3 && subtag.bytes().all(|byte| byte.is_ascii_digit()))
        })
        .map(str::to_ascii_uppercase)
}

/// The script of the language tag `tag`: its own script subtag, else the likely script of its
/// language and region, else of its language alone.
fn script_of(tag: &str) -> Option<&str> {
    if let Some(own) = script_subtag(tag) {
        return Some(own);
    }
    let language = tag.split('-').next()?.to_ascii_lowercase();
    let full = region_subtag(tag)
        .and_then(|region| likely_subtags(&format!("{language}_{region}")))
        .or_else(|| likely_subtags(&language))?;
    full.split('_').nth(1)
}

/// The script subtag of the language tag `tag`: a subtag of four letters after the first and
/// before any singleton, as `Hant` in `zh-Hant-TW`.
fn script_subtag(tag: &str) -> Option<&str> {
    tag.split('-')
        .skip(1)
        .take_while(|subtag| subtag.len() > 1)
        .find(|subtag| subtag.len() == 4 && subtag.bytes().all(|byte| byte.is_ascii_alphabetic()))
}

/// The font slot of `character` in a run, by the two steps of section 17.3.2.26: the standard's
/// table of Unicode ranges, then the run's hint and its complex script setting.
///
/// The table counts in UTF-16: a character above U+FFFF is written with a high and a low
/// surrogate, and takes the slot of the surrogate rows, East Asian.
///
/// `None` for a code point the table has no row for, in a run that is not complex script: U+0080
/// to U+009F, U+03D0 to U+03FF, U+0500 to U+058F, U+07C0 to U+10FF, U+1200 to U+1DFF, U+27C0 to
/// U+2E7F, U+2FE0 to U+2FEF, U+31A0 to U+31FF, U+4DC0 to U+4DFF, U+9FB0 to U+9FFF, U+A4D0 to
/// U+ABFF, U+D7B0 to U+D7FF, U+FE00 to U+FE2F, U+FEFF, and U+FFF0 to U+FFFF. In a complex script
/// run they take the Complex Script slot, "regardless of its Unicode code point".
#[must_use = "this only returns the value"]
pub fn slot(character: char, context: &SlotContext) -> Option<FontSlot> {
    let mut units = [0_u16; 2];
    let classified = character
        .encode_utf16(&mut units)
        .first()
        .and_then(|unit| classification(*unit, *context));
    let east_asian_by_hint = classified == Some(FontSlot::EastAsian) && context.hint_east_asia;
    if context.complex && !east_asian_by_hint {
        Some(FontSlot::ComplexScript)
    } else {
        classified
    }
}
