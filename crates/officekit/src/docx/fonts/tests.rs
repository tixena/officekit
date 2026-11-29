use alloc::vec::Vec;

use officekit_markup::drawing::{Font, Theme};
use officekit_markup::wordprocessing::{
    CharacterSetSupportedByFont, RunFonts, ThemeFont, ThemeFontLanguages, ThemeFontMember,
    TwoDigitHexadecimalValue,
};

use super::FontSlot::{Ascii, ComplexScript, EastAsian, HighAnsi};
use super::{
    EastAsianLanguage, FontSlot, RunFontFamilies, SlotContext, TABLE, ThemeFonts, chinese,
    classification, likely_subtags, slot,
};

/// "English العربية", the run of the standard's examples with English and Arabic text.
const ENGLISH_ARABIC: &str = "English \u{627}\u{644}\u{639}\u{631}\u{628}\u{64a}\u{629}";

/// HY중고딕, the typeface of `a:font script="Hang"` in the example `a:majorFont` of section
/// 20.1.4.1.24.
const HANG_TYPEFACE: &str = "HY\u{c911}\u{ace0}\u{b515}";

/// The code points the table of section 17.3.2.26 has no row for, first and last included.
const NO_ROW: [(u16, u16); 15] = [
    (0x0080, 0x009F),
    (0x03D0, 0x03FF),
    (0x0500, 0x058F),
    (0x07C0, 0x10FF),
    (0x1200, 0x1DFF),
    (0x27C0, 0x2E7F),
    (0x2FE0, 0x2FEF),
    (0x31A0, 0x31FF),
    (0x4DC0, 0x4DFF),
    (0x9FB0, 0x9FFF),
    (0xA4D0, 0xABFF),
    (0xD7B0, 0xD7FF),
    (0xFE00, 0xFE2F),
    (0xFEFF, 0xFEFF),
    (0xFFF0, 0xFFFF),
];

const ALWAYS_ASCII: [FontSlot; 3] = [Ascii, Ascii, Ascii];

const ALWAYS_EAST_ASIAN: [FontSlot; 3] = [EastAsian, EastAsian, EastAsian];

const ALWAYS_HIGH_ANSI: [FontSlot; 3] = [HighAnsi, HighAnsi, HighAnsi];

/// High ANSI font, East Asian font under the hint in a run of a Chinese language.
const EAST_ASIAN_IF_CHINESE: [FontSlot; 3] = [HighAnsi, HighAnsi, EastAsian];

/// High ANSI font, East Asian font under the hint.
const EAST_ASIAN_UNDER_HINT: [FontSlot; 3] = [HighAnsi, EastAsian, EastAsian];

/// Each row of the table of section 17.3.2.26 in its order, Alphabetic Presentation Forms in its
/// two ranges: its first and last code points, and the slot of step 1 with no hint, under the
/// hint, and under the hint in a run of a Chinese language.
const ROWS: [(u16, u16, [FontSlot; 3]); 62] = [
    (0x0000, 0x007F, ALWAYS_ASCII),
    (0x00A0, 0x00FF, ALWAYS_HIGH_ANSI),
    (0x0100, 0x017F, EAST_ASIAN_IF_CHINESE),
    (0x0180, 0x024F, EAST_ASIAN_IF_CHINESE),
    (0x0250, 0x02AF, EAST_ASIAN_IF_CHINESE),
    (0x02B0, 0x02FF, EAST_ASIAN_UNDER_HINT),
    (0x0300, 0x036F, EAST_ASIAN_UNDER_HINT),
    (0x0370, 0x03CF, EAST_ASIAN_UNDER_HINT),
    (0x0400, 0x04FF, EAST_ASIAN_UNDER_HINT),
    (0x0590, 0x05FF, ALWAYS_ASCII),
    (0x0600, 0x06FF, ALWAYS_ASCII),
    (0x0700, 0x074F, ALWAYS_ASCII),
    (0x0750, 0x077F, ALWAYS_ASCII),
    (0x0780, 0x07BF, ALWAYS_ASCII),
    (0x1100, 0x11FF, ALWAYS_EAST_ASIAN),
    (0x1E00, 0x1EFF, EAST_ASIAN_IF_CHINESE),
    (0x1F00, 0x1FFF, ALWAYS_HIGH_ANSI),
    (0x2000, 0x206F, EAST_ASIAN_UNDER_HINT),
    (0x2070, 0x209F, EAST_ASIAN_UNDER_HINT),
    (0x20A0, 0x20CF, EAST_ASIAN_UNDER_HINT),
    (0x20D0, 0x20FF, EAST_ASIAN_UNDER_HINT),
    (0x2100, 0x214F, EAST_ASIAN_UNDER_HINT),
    (0x2150, 0x218F, EAST_ASIAN_UNDER_HINT),
    (0x2190, 0x21FF, EAST_ASIAN_UNDER_HINT),
    (0x2200, 0x22FF, EAST_ASIAN_UNDER_HINT),
    (0x2300, 0x23FF, EAST_ASIAN_UNDER_HINT),
    (0x2400, 0x243F, EAST_ASIAN_UNDER_HINT),
    (0x2440, 0x245F, EAST_ASIAN_UNDER_HINT),
    (0x2460, 0x24FF, EAST_ASIAN_UNDER_HINT),
    (0x2500, 0x257F, EAST_ASIAN_UNDER_HINT),
    (0x2580, 0x259F, EAST_ASIAN_UNDER_HINT),
    (0x25A0, 0x25FF, EAST_ASIAN_UNDER_HINT),
    (0x2600, 0x26FF, EAST_ASIAN_UNDER_HINT),
    (0x2700, 0x27BF, EAST_ASIAN_UNDER_HINT),
    (0x2E80, 0x2EFF, ALWAYS_EAST_ASIAN),
    (0x2F00, 0x2FDF, ALWAYS_EAST_ASIAN),
    (0x2FF0, 0x2FFF, ALWAYS_EAST_ASIAN),
    (0x3000, 0x303F, ALWAYS_EAST_ASIAN),
    (0x3040, 0x309F, ALWAYS_EAST_ASIAN),
    (0x30A0, 0x30FF, ALWAYS_EAST_ASIAN),
    (0x3100, 0x312F, ALWAYS_EAST_ASIAN),
    (0x3130, 0x318F, ALWAYS_EAST_ASIAN),
    (0x3190, 0x319F, ALWAYS_EAST_ASIAN),
    (0x3200, 0x32FF, ALWAYS_EAST_ASIAN),
    (0x3300, 0x33FF, ALWAYS_EAST_ASIAN),
    (0x3400, 0x4DBF, ALWAYS_EAST_ASIAN),
    (0x4E00, 0x9FAF, ALWAYS_EAST_ASIAN),
    (0xA000, 0xA48F, ALWAYS_EAST_ASIAN),
    (0xA490, 0xA4CF, ALWAYS_EAST_ASIAN),
    (0xAC00, 0xD7AF, ALWAYS_EAST_ASIAN),
    (0xD800, 0xDB7F, ALWAYS_EAST_ASIAN),
    (0xDB80, 0xDBFF, ALWAYS_EAST_ASIAN),
    (0xDC00, 0xDFFF, ALWAYS_EAST_ASIAN),
    (0xE000, 0xF8FF, EAST_ASIAN_UNDER_HINT),
    (0xF900, 0xFAFF, ALWAYS_EAST_ASIAN),
    (0xFB00, 0xFB1C, EAST_ASIAN_UNDER_HINT),
    (0xFB1D, 0xFB4F, ALWAYS_ASCII),
    (0xFB50, 0xFDFF, ALWAYS_ASCII),
    (0xFE30, 0xFE4F, ALWAYS_EAST_ASIAN),
    (0xFE50, 0xFE6F, ALWAYS_EAST_ASIAN),
    (0xFE70, 0xFEFE, ALWAYS_ASCII),
    (0xFF00, 0xFFEF, ALWAYS_EAST_ASIAN),
];

/// Every member of `ST_Theme`.
const MEMBERS: [ThemeFontMember; 8] = [
    ThemeFontMember::MajorAscii,
    ThemeFontMember::MajorBidi,
    ThemeFontMember::MajorEastAsia,
    ThemeFontMember::MajorHAnsi,
    ThemeFontMember::MinorAscii,
    ThemeFontMember::MinorBidi,
    ThemeFontMember::MinorEastAsia,
    ThemeFontMember::MinorHAnsi,
];

/// A theme whose minor `a:latin` is Calibri and major `a:latin` Calibri Light.
fn office() -> Theme {
    let mut theme = Theme::default();
    theme.elements.font_scheme.minor_fonts.latin_font.typeface = Some(Box::from("Calibri"));
    theme.elements.font_scheme.major_font.latin_font.typeface = Some(Box::from("Calibri Light"));
    theme
}

fn font(script: &str, typeface: &str) -> Font {
    let mut found = Font::default();
    found.script = Some(Box::from(script));
    found.typeface = Some(Box::from(typeface));
    found
}

fn east_asian_language(tag: &str) -> ThemeFontLanguages {
    let mut languages = ThemeFontLanguages::default();
    languages.east_asia = Some(Box::from(tag));
    languages
}

#[test]
fn a_theme_attribute_alone_gives_the_theme_s_family() {
    let fonts = ThemeFonts::new(Some(&office()), None);
    let mut run = RunFonts::default();
    run.ascii_theme = Some(ThemeFont::from(ThemeFontMember::MinorHAnsi));
    assert_eq!(fonts.families(Some(&run)).ascii.as_deref(), Some("Calibri"));
}

#[test]
fn the_theme_attribute_wins_over_the_plain_one_of_its_kind() {
    let fonts = ThemeFonts::new(Some(&office()), None);
    assert_eq!(fonts.family(ThemeFontMember::MinorHAnsi), Some("Calibri"));
    assert_eq!(
        fonts.family(ThemeFontMember::MajorAscii),
        Some("Calibri Light")
    );

    let mut run = RunFonts::default();
    run.ascii = Some(Box::from("Arial"));
    run.ascii_theme = Some(ThemeFont::from(ThemeFontMember::MinorHAnsi));
    run.h_ansi = Some(Box::from("Arial"));
    let families = fonts.families(Some(&run));
    assert_eq!(families.ascii.as_deref(), Some("Calibri"));
    assert_eq!(families.h_ansi.as_deref(), Some("Arial"));
    assert_eq!(families.east_asia, None);
    assert_eq!(families.cs, None);
}

#[test]
fn each_value_takes_its_region_of_its_collection() {
    let mut theme = Theme::default();
    let scheme = &mut theme.elements.font_scheme;
    scheme.major_font.latin_font.typeface = Some(Box::from("Major Latin"));
    scheme.major_font.east_asian_font.typeface = Some(Box::from("Major East Asian"));
    scheme.major_font.complex_script_font.typeface = Some(Box::from("Major Complex"));
    scheme.minor_fonts.latin_font.typeface = Some(Box::from("Minor Latin"));
    scheme.minor_fonts.east_asian_font.typeface = Some(Box::from("Minor East Asian"));
    scheme.minor_fonts.complex_script_font.typeface = Some(Box::from("Minor Complex"));
    let fonts = ThemeFonts::new(Some(&theme), None);

    let families: Vec<Option<&str>> = MEMBERS.iter().map(|member| fonts.family(*member)).collect();
    assert_eq!(
        families,
        [
            Some("Major Latin"),
            Some("Major Complex"),
            Some("Major East Asian"),
            Some("Major Latin"),
            Some("Minor Latin"),
            Some("Minor Complex"),
            Some("Minor East Asian"),
            Some("Minor Latin"),
        ]
    );
}

#[test]
fn a_language_with_a_script_subtag_takes_the_font_of_that_script() {
    let mut theme = Theme::default();
    let minor = &mut theme.elements.font_scheme.minor_fonts;
    minor.east_asian_font.typeface = Some(Box::default());
    minor
        .font
        .extend([font("Hans", "SimSun"), font("Hant", "PMingLiU")]);
    let languages = east_asian_language("zh-Hant-TW");
    let fonts = ThemeFonts::new(Some(&theme), Some(&languages));
    assert_eq!(
        fonts.family(ThemeFontMember::MinorEastAsia),
        Some("PMingLiU")
    );
    assert_eq!(fonts.family(ThemeFontMember::MajorEastAsia), None);

    let lower = east_asian_language("zh-hant-TW");
    let lower_fonts = ThemeFonts::new(Some(&theme), Some(&lower));
    assert_eq!(
        lower_fonts.family(ThemeFontMember::MinorEastAsia),
        Some("PMingLiU")
    );
}

/// A theme whose major and minor collections have an empty `a:ea` and an `a:font` for each script
/// of `fonts`.
fn by_script(fonts: &[(&str, &str)]) -> Theme {
    let listed: Vec<Font> = fonts
        .iter()
        .map(|(script, typeface)| font(script, typeface))
        .collect();
    let mut theme = Theme::default();
    let scheme = &mut theme.elements.font_scheme;
    scheme.major_font.east_asian_font.typeface = Some(Box::default());
    scheme.major_font.font.clone_from(&listed);
    scheme.minor_fonts.east_asian_font.typeface = Some(Box::default());
    scheme.minor_fonts.font = listed;
    theme
}

#[test]
fn the_standard_s_example_maps_ja_jp_to_the_font_of_jpan() {
    let theme = by_script(&[("Jpan", "MS Mincho")]);
    let mut languages = ThemeFontLanguages::default();
    languages.val = Some(Box::from("ja-JP"));
    let fonts = ThemeFonts::new(Some(&theme), Some(&languages));
    assert_eq!(fonts.family(ThemeFontMember::MajorAscii), Some("MS Mincho"));
    assert_eq!(fonts.family(ThemeFontMember::MajorHAnsi), Some("MS Mincho"));
}

#[test]
fn an_east_asian_language_with_no_script_subtag_takes_the_font_of_its_likely_script() {
    let theme = by_script(&[("Jpan", "MS Mincho")]);
    let languages = east_asian_language("ja-JP");
    let fonts = ThemeFonts::new(Some(&theme), Some(&languages));
    assert_eq!(
        fonts.family(ThemeFontMember::MajorEastAsia),
        Some("MS Mincho")
    );
    assert_eq!(
        fonts.family(ThemeFontMember::MinorEastAsia),
        Some("MS Mincho")
    );
}

#[test]
fn the_region_decides_the_likely_script() {
    let theme = by_script(&[("Hans", "SimSun"), ("Hant", "PMingLiU")]);
    let family = |tag: &str| {
        let languages = east_asian_language(tag);
        ThemeFonts::new(Some(&theme), Some(&languages))
            .family(ThemeFontMember::MinorEastAsia)
            .map(str::to_owned)
    };
    assert_eq!(family("zh-TW").as_deref(), Some("PMingLiU"));
    assert_eq!(family("zh-CN").as_deref(), Some("SimSun"));
    assert_eq!(family("zh-HK").as_deref(), Some("PMingLiU"));
    assert_eq!(family("zh").as_deref(), Some("SimSun"));
    assert_eq!(family("ZH-tw").as_deref(), Some("PMingLiU"));
}

#[test]
fn a_script_subtag_wins_over_the_likely_script() {
    let theme = by_script(&[("Hans", "SimSun"), ("Hant", "PMingLiU")]);
    let languages = east_asian_language("zh-Hant-CN");
    let fonts = ThemeFonts::new(Some(&theme), Some(&languages));
    assert_eq!(
        fonts.family(ThemeFontMember::MinorEastAsia),
        Some("PMingLiU")
    );

    let private = east_asian_language("zh-CN-x-hant");
    let private_fonts = ThemeFonts::new(Some(&theme), Some(&private));
    assert_eq!(
        private_fonts.family(ThemeFontMember::MinorEastAsia),
        Some("SimSun")
    );
}

#[test]
fn a_language_with_no_likely_script_falls_back_to_the_region_s_typeface() {
    let mut theme = by_script(&[("Jpan", "MS Mincho"), ("Arab", "Arabic Font")]);
    let mut languages = ThemeFontLanguages::default();
    languages.val = Some(Box::from("xx-XX"));
    languages.east_asia = Some(Box::from("xx-XX"));
    languages.bidi = Some(Box::from("xx-XX"));
    let fonts = ThemeFonts::new(Some(&theme), Some(&languages));
    assert_eq!(fonts.family(ThemeFontMember::MinorEastAsia), None);

    let minor = &mut theme.elements.font_scheme.minor_fonts;
    minor.east_asian_font.typeface = Some(Box::from("Yu Mincho"));
    minor.latin_font.typeface = Some(Box::from("Calibri"));
    minor.complex_script_font.typeface = Some(Box::from("Arial"));
    let named = ThemeFonts::new(Some(&theme), Some(&languages));
    assert_eq!(
        named.family(ThemeFontMember::MinorEastAsia),
        Some("Yu Mincho")
    );
    assert_eq!(named.family(ThemeFontMember::MinorAscii), Some("Calibri"));
    assert_eq!(named.family(ThemeFontMember::MinorBidi), Some("Arial"));
}

#[test]
fn a_likely_script_the_theme_lacks_falls_back_to_the_region_s_typeface() {
    let mut theme = by_script(&[("Hant", "PMingLiU")]);
    theme
        .elements
        .font_scheme
        .minor_fonts
        .east_asian_font
        .typeface = Some(Box::from("Yu Mincho"));
    let languages = east_asian_language("ja-JP");
    let fonts = ThemeFonts::new(Some(&theme), Some(&languages));
    assert_eq!(
        fonts.family(ThemeFontMember::MinorEastAsia),
        Some("Yu Mincho")
    );
}

/// The example `a:majorFont` of section 20.1.4.1.24.
fn standard_major_font() -> Theme {
    let mut theme = Theme::default();
    let major = &mut theme.elements.font_scheme.major_font;
    major.latin_font.typeface = Some(Box::from("Calibri"));
    major.east_asian_font.typeface = Some(Box::from("Arial"));
    major.complex_script_font.typeface = Some(Box::from("Arial"));
    major.font.extend(
        [
            (
                "Jpan",
                "\u{ff2d}\u{ff33} \u{ff30}\u{30b4}\u{30b7}\u{30c3}\u{30af}",
            ),
            ("Hang", HANG_TYPEFACE),
            ("Hans", "\u{96b6}\u{4e66}"),
            ("Hant", "\u{5fae}\u{8edf}\u{6b63}\u{9ed1}\u{9ad4}"),
            ("Arab", "Traditional Arabic"),
            ("Hebr", "Arial"),
            ("Thai", "Cordia New"),
            ("Ethi", "Nyala"),
            ("Beng", "Vrinda"),
            ("Gujr", "Shruti"),
            ("Khmr", "DaunPenh"),
            ("Knda", "Tunga"),
        ]
        .map(|(script, typeface)| font(script, typeface)),
    );
    theme
}

#[test]
fn the_standard_s_example_gives_korean_the_font_of_hang() {
    let languages = east_asian_language("ko-KR");
    let fonts = ThemeFonts::new(Some(&standard_major_font()), Some(&languages));
    assert_eq!(
        fonts.family(ThemeFontMember::MajorEastAsia),
        Some(HANG_TYPEFACE)
    );
}

#[test]
fn a_theme_that_lists_kore_gives_korean_the_font_of_kore() {
    let theme = by_script(&[("Hang", "Hangul Font"), ("Kore", "Korean Font")]);
    let languages = east_asian_language("ko-KR");
    let fonts = ThemeFonts::new(Some(&theme), Some(&languages));
    assert_eq!(
        fonts.family(ThemeFontMember::MinorEastAsia),
        Some("Korean Font")
    );
}

#[test]
fn a_korean_script_subtag_takes_its_script_then_its_fallback() {
    let both = by_script(&[("Hang", "Hangul Font"), ("Kore", "Korean Font")]);
    let hang = by_script(&[("Hang", "Hangul Font")]);
    let kore = by_script(&[("Kore", "Korean Font")]);
    let family = |theme: &Theme, tag: &str| {
        let languages = east_asian_language(tag);
        ThemeFonts::new(Some(theme), Some(&languages))
            .family(ThemeFontMember::MinorEastAsia)
            .map(str::to_owned)
    };
    assert_eq!(family(&both, "ko-Kore-KR").as_deref(), Some("Korean Font"));
    assert_eq!(family(&both, "ko-Hang-KR").as_deref(), Some("Hangul Font"));
    assert_eq!(family(&hang, "ko-Kore-KR").as_deref(), Some("Hangul Font"));
    assert_eq!(family(&hang, "ko-kore-KR").as_deref(), Some("Hangul Font"));
    assert_eq!(family(&kore, "ko-Hang-KR"), None);
}

#[test]
fn hang_is_no_fallback_for_other_languages() {
    let mut theme = standard_major_font();
    theme
        .elements
        .font_scheme
        .major_font
        .font
        .retain(|listed| listed.script.as_deref() == Some("Hang"));
    let family = |tag: &str| {
        let languages = east_asian_language(tag);
        ThemeFonts::new(Some(&theme), Some(&languages))
            .family(ThemeFontMember::MajorEastAsia)
            .map(str::to_owned)
    };
    assert_eq!(family("ja-JP").as_deref(), Some("Arial"));
    assert_eq!(family("zh-CN").as_deref(), Some("Arial"));
    assert_eq!(family("zh-TW").as_deref(), Some("Arial"));
    assert_eq!(family("ko-KR").as_deref(), Some(HANG_TYPEFACE));
}

#[test]
fn likely_subtags_gives_cldr_s_full_id() {
    assert_eq!(likely_subtags("zh_TW"), Some("zh_Hant_TW"));
    assert_eq!(likely_subtags("ja"), Some("ja_Jpan_JP"));
    assert_eq!(likely_subtags("und_TW"), Some("zh_Hant_TW"));
    assert_eq!(likely_subtags("xx"), None);
}

#[test]
fn a_font_whose_script_is_the_language_itself_is_the_language_s() {
    let mut theme = Theme::default();
    theme
        .elements
        .font_scheme
        .major_font
        .font
        .push(font("ja-JP", "MS Mincho"));
    let languages = east_asian_language("ja-JP");
    let fonts = ThemeFonts::new(Some(&theme), Some(&languages));
    assert_eq!(
        fonts.family(ThemeFontMember::MajorEastAsia),
        Some("MS Mincho")
    );
}

#[test]
fn each_language_attribute_picks_for_its_own_values() {
    let mut theme = office();
    let major = &mut theme.elements.font_scheme.major_font;
    major.east_asian_font.typeface = Some(Box::from("Major East Asian"));
    major.complex_script_font.typeface = Some(Box::from("Major Complex"));
    major
        .font
        .extend([font("Cyrl", "Cyrillic Font"), font("Arab", "Arabic Font")]);
    let mut languages = ThemeFontLanguages::default();
    languages.val = Some(Box::from("sr-Cyrl-RS"));
    languages.bidi = Some(Box::from("ar-Arab-SA"));
    let fonts = ThemeFonts::new(Some(&theme), Some(&languages));
    assert_eq!(
        fonts.family(ThemeFontMember::MajorAscii),
        Some("Cyrillic Font")
    );
    assert_eq!(
        fonts.family(ThemeFontMember::MajorHAnsi),
        Some("Cyrillic Font")
    );
    assert_eq!(
        fonts.family(ThemeFontMember::MajorBidi),
        Some("Arabic Font")
    );
    assert_eq!(
        fonts.family(ThemeFontMember::MajorEastAsia),
        Some("Major East Asian")
    );
    assert_eq!(fonts.family(ThemeFontMember::MinorAscii), Some("Calibri"));
}

#[test]
fn an_empty_typeface_is_no_family() {
    let mut theme = Theme::default();
    theme
        .elements
        .font_scheme
        .major_font
        .east_asian_font
        .typeface = Some(Box::default());
    let fonts = ThemeFonts::new(Some(&theme), None);
    assert_eq!(fonts.family(ThemeFontMember::MajorEastAsia), None);
}

#[test]
fn with_no_theme_a_theme_attribute_names_no_family() {
    let fonts = ThemeFonts::new(None, None);
    for member in MEMBERS {
        assert_eq!(fonts.family(member), None);
    }
    let mut run = RunFonts::default();
    run.ascii = Some(Box::from("Arial"));
    run.h_ansi_theme = Some(ThemeFont::from(ThemeFontMember::MinorHAnsi));
    let families = fonts.families(Some(&run));
    assert_eq!(families.ascii.as_deref(), Some("Arial"));
    assert_eq!(families.h_ansi, None);
}

#[test]
fn a_theme_attribute_that_is_no_value_leaves_the_plain_one() {
    let fonts = ThemeFonts::new(Some(&office()), None);
    let mut run = RunFonts::default();
    run.ascii = Some(Box::from("Arial"));
    run.ascii_theme = Some(ThemeFont::from("nonsense".to_owned()));
    assert_eq!(fonts.families(Some(&run)).ascii.as_deref(), Some("Arial"));
}

#[test]
fn no_fonts_give_no_family() {
    let fonts = ThemeFonts::new(Some(&office()), None);
    assert_eq!(fonts.families(None), RunFontFamilies::default());
}

/// A `w:charset` with `w:characterSet` `name` and `w:val` `code`.
fn charset(name: Option<&str>, code: Option<&str>) -> CharacterSetSupportedByFont {
    let mut found = CharacterSetSupportedByFont::default();
    found.character_set = name.map(Box::from);
    found.val = code.map(|text| TwoDigitHexadecimalValue::from(text.to_owned()));
    found
}

/// A run under `w:hint="eastAsia"` whose `w:lang` states a Chinese `w:eastAsia`.
fn chinese_run() -> SlotContext {
    SlotContext::new()
        .with_hint_east_asia(true)
        .with_chinese(true)
        .with_east_asian_language(EastAsianLanguage::Chinese)
}

#[test]
fn the_first_row_is_ascii_and_the_last_east_asian() {
    let plain = SlotContext::new();
    assert_eq!(slot('A', &plain), Some(Ascii));
    assert_eq!(slot('\u{ff21}', &plain), Some(EastAsian));
}

#[test]
fn hebrew_and_arabic_take_the_ascii_slot_unless_the_run_is_complex_script() {
    let plain = SlotContext::new();
    for character in ['\u{627}', '\u{5d0}'] {
        assert_eq!(slot(character, &plain), Some(Ascii));
        assert_eq!(
            slot(character, &plain.with_complex(true)),
            Some(ComplexScript)
        );
    }
}

#[test]
fn the_hint_takes_only_the_listed_characters_of_latin_1_supplement() {
    let hint = SlotContext::new().with_hint_east_asia(true);
    assert_eq!(slot('\u{a1}', &hint), Some(EastAsian));
    assert_eq!(slot('\u{a2}', &hint), Some(HighAnsi));
    assert_eq!(slot('\u{a1}', &SlotContext::new()), Some(HighAnsi));
}

#[test]
fn the_second_list_of_latin_1_supplement_needs_a_chinese_language() {
    let hint = SlotContext::new().with_hint_east_asia(true);
    assert_eq!(slot('\u{e0}', &chinese_run()), Some(EastAsian));
    assert_eq!(slot('\u{e0}', &hint), Some(HighAnsi));
    assert_eq!(slot('\u{e0}', &hint.with_chinese(true)), Some(HighAnsi));
}

#[test]
fn the_east_asian_font_s_character_set_counts_only_where_its_row_names_it() {
    let hint = SlotContext::new().with_hint_east_asia(true);
    let chinese_font = hint.with_chinese(true);
    assert_eq!(slot('\u{101}', &chinese_font), Some(EastAsian));
    assert_eq!(slot('\u{101}', &hint), Some(HighAnsi));
    assert_eq!(
        slot('\u{101}', &SlotContext::new().with_chinese(true)),
        Some(HighAnsi)
    );
    assert_eq!(slot('\u{1ea0}', &chinese_font), Some(HighAnsi));
    assert_eq!(slot('\u{1ea0}', &chinese_run()), Some(EastAsian));
}

#[test]
fn alphabetic_presentation_forms_split_at_fb1d() {
    let plain = SlotContext::new();
    let hint = plain.with_hint_east_asia(true);
    assert_eq!(slot('\u{fb00}', &hint), Some(EastAsian));
    assert_eq!(slot('\u{fb00}', &plain), Some(HighAnsi));
    assert_eq!(slot('\u{fb1d}', &plain), Some(Ascii));
    assert_eq!(slot('\u{fb1d}', &hint), Some(Ascii));
}

#[test]
fn a_character_above_u_ffff_takes_the_slot_of_the_surrogate_rows() {
    let plain = SlotContext::new();
    let complex = plain.with_complex(true);
    for character in [
        '\u{10000}',
        '\u{20000}',
        '\u{effff}',
        '\u{f0000}',
        '\u{10ffff}',
    ] {
        assert_eq!(slot(character, &plain), Some(EastAsian));
        assert_eq!(slot(character, &complex), Some(ComplexScript));
        assert_eq!(
            slot(character, &complex.with_hint_east_asia(true)),
            Some(EastAsian)
        );
    }
}

#[test]
fn a_code_point_with_no_row_takes_a_slot_only_in_a_complex_script_run() {
    let plain = SlotContext::new();
    let complex = plain.with_complex(true);
    assert_eq!(slot('\u{80}', &plain), None);
    assert_eq!(slot('\u{80}', &plain.with_hint_east_asia(true)), None);
    assert_eq!(slot('\u{80}', &complex), Some(ComplexScript));
    assert_eq!(
        slot('\u{80}', &complex.with_hint_east_asia(true)),
        Some(ComplexScript)
    );
}

#[test]
fn the_code_points_with_no_row_are_those_slot_lists() {
    for unit in 0..=u16::MAX {
        let listed = NO_ROW
            .iter()
            .any(|(first, last)| (*first..=*last).contains(&unit));
        assert_eq!(
            classification(unit, SlotContext::new()).is_none(),
            listed,
            "U+{unit:04X}"
        );
    }
}

#[test]
fn the_table_is_sorted_and_its_rows_do_not_overlap() {
    for (first, last, _) in &TABLE {
        assert!(first <= last, "U+{first:04X}");
    }
    for ((_, last, _), (first, _, _)) in TABLE.iter().zip(TABLE.iter().skip(1)) {
        assert!(last < first, "U+{first:04X}");
    }
}

#[test]
fn the_standard_s_run_of_english_and_arabic_is_all_in_the_ascii_slot() {
    let plain = SlotContext::new();
    for character in ENGLISH_ARABIC.chars() {
        assert_eq!(
            slot(character, &plain),
            Some(Ascii),
            "U+{:04X}",
            u32::from(character)
        );
    }
}

#[test]
fn the_standard_s_run_of_english_and_arabic_with_rtl_is_all_complex_script() {
    let rtl = SlotContext::new().with_complex(true);
    for character in ENGLISH_ARABIC.chars() {
        assert_eq!(
            slot(character, &rtl),
            Some(ComplexScript),
            "U+{:04X}",
            u32::from(character)
        );
    }
}

#[test]
fn the_standard_s_example_bolds_english_and_leaves_chinese_regular() {
    let run = SlotContext::new()
        .with_hint_east_asia(true)
        .with_complex(true);
    let (w_b, w_b_cs) = (false, true);
    let bold = |character: char| {
        slot(character, &run).map(|found| {
            let bold = if found.complex_formatting() {
                w_b_cs
            } else {
                w_b
            };
            (found, bold)
        })
    };
    for character in "English".chars() {
        assert_eq!(bold(character), Some((ComplexScript, true)));
    }
    for character in "\u{4e2d}\u{6587}".chars() {
        assert_eq!(bold(character), Some((EastAsian, false)));
    }
}

#[test]
fn every_row_gives_its_slot_at_its_first_its_middle_and_its_last_code_point() {
    let hint = SlotContext::new().with_hint_east_asia(true);
    let contexts = [SlotContext::new(), hint, chinese_run()];
    for (first, last, slots) in ROWS {
        for unit in [first, first + (last - first) / 2, last] {
            for (context, expected) in contexts.iter().zip(slots) {
                assert_eq!(
                    classification(unit, *context),
                    Some(expected),
                    "U+{unit:04X}"
                );
                if let Some(character) = char::from_u32(u32::from(unit)) {
                    assert_eq!(slot(character, context), Some(expected), "U+{unit:04X}");
                    let complex = if context.hint_east_asia && expected == EastAsian {
                        EastAsian
                    } else {
                        ComplexScript
                    };
                    assert_eq!(
                        slot(character, &context.with_complex(true)),
                        Some(complex),
                        "U+{unit:04X}"
                    );
                }
            }
        }
    }
}

#[test]
fn only_the_complex_script_slot_takes_the_complex_script_formatting() {
    assert!(ComplexScript.complex_formatting());
    for other in [Ascii, EastAsian, HighAnsi] {
        assert!(!other.complex_formatting());
    }
}

#[test]
fn chinese_is_a_language_of_zh_or_an_east_asian_font_in_big5_or_gb2312() {
    assert!(chinese(Some("zh-CN"), None));
    assert!(chinese(Some("ZH-tw"), None));
    assert!(chinese(Some("zh"), None));
    assert!(!chinese(Some("zha"), None));
    assert!(!chinese(Some("ja-JP"), None));
    assert!(!chinese(None, None));
    for name in ["Big5", "GB2312", "gbk", "windows-936", "csBig5"] {
        assert!(
            chinese(Some("ja-JP"), Some(&charset(Some(name), None))),
            "{name}"
        );
    }
    assert!(!chinese(None, Some(&charset(Some("Shift_JIS"), None))));
    assert!(chinese(None, Some(&charset(None, Some("86")))));
    assert!(chinese(None, Some(&charset(None, Some("88")))));
    assert!(!chinese(None, Some(&charset(None, Some("80")))));
    assert!(!chinese(None, Some(&charset(None, Some("nonsense")))));
    assert!(!chinese(
        None,
        Some(&charset(Some("iso-8859-1"), Some("86")))
    ));
}

#[test]
fn the_language_component_is_the_first_subtag() {
    assert_eq!(
        EastAsianLanguage::of(Some("zh-Hant-TW")),
        EastAsianLanguage::Chinese
    );
    assert_eq!(
        EastAsianLanguage::of(Some("ko-KR")),
        EastAsianLanguage::Other
    );
    assert_eq!(EastAsianLanguage::of(None), EastAsianLanguage::Other);
}

#[test]
fn a_new_context_holds_no_condition_until_a_with_function_sets_one() {
    let plain = SlotContext::new();
    assert_eq!(plain, SlotContext::default());
    assert!(!plain.chinese && !plain.complex && !plain.hint_east_asia);
    let set = plain
        .with_chinese(true)
        .with_complex(true)
        .with_east_asian_language(EastAsianLanguage::Chinese)
        .with_hint_east_asia(true);
    assert!(set.chinese && set.complex && set.hint_east_asia);
    assert_eq!(set.east_asian_language, EastAsianLanguage::Chinese);
}

#[test]
fn of_gives_the_family_a_slot_reads() {
    let mut run = RunFonts::default();
    run.ascii = Some(Box::from("Courier New"));
    run.cs = Some(Box::from("Times New Roman"));
    run.east_asia = Some(Box::from("SimSun"));
    run.h_ansi = Some(Box::from("Arial"));
    let families = ThemeFonts::new(None, None).families(Some(&run));
    assert_eq!(families.of(Ascii), Some("Courier New"));
    assert_eq!(families.of(ComplexScript), Some("Times New Roman"));
    assert_eq!(families.of(EastAsian), Some("SimSun"));
    assert_eq!(families.of(HighAnsi), Some("Arial"));
    assert_eq!(RunFontFamilies::default().of(Ascii), None);
}
