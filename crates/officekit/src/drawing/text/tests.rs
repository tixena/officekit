use officekit_markup::common_simple_types::{HexadecimalColorValue, Panose1Number};
use officekit_markup::drawing::{
    CharacterBullet, ClickHyperlink, ColorContent, ColorSpecified, DefaultParagraphStyle,
    DefaultTextRunProperties, EndParagraphRunProperties, FillPropertiesContent, LatinFont,
    ListLevel1TextStyle, ListLevel2TextStyle, ListLevel3TextStyle, ListLevel4TextStyle,
    ListLevel5TextStyle, ListLevel6TextStyle, ListLevel7TextStyle, ListLevel8TextStyle,
    ListLevel9TextStyle, NoBullet, RGBColorModelHexVariant, SolidFill, TextAlignmentTypes,
    TextAlignmentTypesMember, TextAutoNumberSchemes, TextAutoNumberSchemesMember as S,
    TextBulletColorContent, TextBulletContent, TextFontSize, TextIndentLevelType, TextIndentation,
    TextListStyles, TextMargin, TextParagraphProperties, TextRunProperties, write,
};
use officekit_markup::presentation::{
    NotesTextStyle, PresentationDefaultTextStyle, SlideMasterBodyTextStyle,
    SlideMasterOtherTextStyle, SlideMasterTitleTextStyle,
};
use officekit_xml::write::Scope;

use super::{
    FieldKind, ParagraphLevel as _, RunLevel, StyleList as _, TextLevels, auto_number_font,
    auto_number_label, auto_number_label_font, field_kind, paragraph_over, run_over,
};

/// A node of `$node`'s type stating `marL="457200"`, `algn="ctr"` and an `a:buChar`.
macro_rules! paragraph_node {
    ($node:ty) => {{
        let mut node = <$node>::default();
        node.mar_l = Some(margin("457200"));
        node.algn = Some(alignment(TextAlignmentTypesMember::Ctr));
        node.text_bullet_content = Some(Box::new(character_bullet()));
        node
    }};
}

/// A node of `$node`'s type stating `sz="1800"`, `b="1"` and an `a:solidFill`.
macro_rules! run_node {
    ($node:ty) => {{
        let mut node = <$node>::default();
        node.sz = Some(TextFontSize::from("1800".to_owned()));
        node.b = Some(Box::from("1"));
        node.fill_properties_content = Some(Box::new(solid_fill("FF0000")));
        node
    }};
}

/// A list of `$list`'s type whose `a:lvl3pPr` states `marL="300"`.
macro_rules! list_with_level_3 {
    ($list:ty) => {{
        let mut level = ListLevel3TextStyle::default();
        level.mar_l = Some(margin("300"));
        let mut list = <$list>::default();
        list.list_level_3_text_style = Some(Box::new(level));
        list
    }};
}

/// Each scheme the standard gives by example, with the example's first three labels (ECMA-376
/// Part 1, section 20.1.10.61).
const EXAMPLES: [(S, &str); 16] = [
    (S::AlphaLcParenBoth, "(a), (b), (c)"),
    (S::AlphaLcParenR, "a), b), c)"),
    (S::AlphaLcPeriod, "a., b., c."),
    (S::AlphaUcParenBoth, "(A), (B), (C)"),
    (S::AlphaUcParenR, "A), B), C)"),
    (S::AlphaUcPeriod, "A., B., C."),
    (S::ArabicParenBoth, "(1), (2), (3)"),
    (S::ArabicParenR, "1), 2), 3)"),
    (S::ArabicPeriod, "1., 2., 3."),
    (S::ArabicPlain, "1, 2, 3"),
    (S::RomanLcParenBoth, "(i), (ii), (iii)"),
    (S::RomanLcParenR, "i), ii), iii)"),
    (S::RomanLcPeriod, "i., ii., iii."),
    (S::RomanUcParenBoth, "(I), (II), (III)"),
    (S::RomanUcParenR, "I), II), III)"),
    (S::RomanUcPeriod, "I., II., III."),
];

/// Every value of `ST_TextAutonumberScheme`, as the schema lists them (section 20.1.10.61).
const SCHEMES: [&str; 41] = [
    "alphaLcParenBoth",
    "alphaUcParenBoth",
    "alphaLcParenR",
    "alphaUcParenR",
    "alphaLcPeriod",
    "alphaUcPeriod",
    "arabicParenBoth",
    "arabicParenR",
    "arabicPeriod",
    "arabicPlain",
    "romanLcParenBoth",
    "romanUcParenBoth",
    "romanLcParenR",
    "romanUcParenR",
    "romanLcPeriod",
    "romanUcPeriod",
    "circleNumDbPlain",
    "circleNumWdBlackPlain",
    "circleNumWdWhitePlain",
    "arabicDbPeriod",
    "arabicDbPlain",
    "ea1ChsPeriod",
    "ea1ChsPlain",
    "ea1ChtPeriod",
    "ea1ChtPlain",
    "ea1JpnChsDbPeriod",
    "ea1JpnKorPlain",
    "ea1JpnKorPeriod",
    "arabic1Minus",
    "arabic2Minus",
    "hebrew2Minus",
    "thaiAlphaPeriod",
    "thaiAlphaParenR",
    "thaiAlphaParenBoth",
    "thaiNumPeriod",
    "thaiNumParenR",
    "thaiNumParenBoth",
    "hindiAlphaPeriod",
    "hindiNumPeriod",
    "hindiNumParenR",
    "hindiAlpha1Period",
];

fn alignment(member: TextAlignmentTypesMember) -> TextAlignmentTypes {
    TextAlignmentTypes::from(member)
}

fn character_bullet() -> TextBulletContent {
    let mut bullet = CharacterBullet::default();
    bullet.char = Some(Box::from("*"));
    TextBulletContent::from(bullet)
}

/// The labels 1, 2 and 3 of `scheme`, separated as the standard separates its examples.
fn first_three(scheme: S) -> String {
    [1, 2, 3]
        .map(|number| auto_number_label(scheme, number).unwrap())
        .join(", ")
}

fn hex(text: &str) -> ColorContent {
    let mut color = RGBColorModelHexVariant::default();
    color.val = Some(HexadecimalColorValue::from(text.to_owned()));
    ColorContent::from(color)
}

fn latin(typeface: &str) -> LatinFont {
    let mut font = LatinFont::default();
    font.typeface = Some(Box::from(typeface));
    font
}

/// The member each value of [`SCHEMES`] spells.
fn members() -> Vec<S> {
    SCHEMES
        .iter()
        .map(|text| TextAutoNumberSchemes::parse(text).unwrap())
        .collect()
}

fn margin(text: &str) -> TextMargin {
    TextMargin::from(text.to_owned())
}

fn solid_fill(text: &str) -> FillPropertiesContent {
    let mut fill = SolidFill::default();
    fill.content = Some(Box::new(hex(text)));
    FillPropertiesContent::from(fill)
}

/// Asserts that `levels` holds the `a:lvl3pPr` of [`list_with_level_3`] at index 2, and nothing at
/// index 1.
fn holds_level_3_at_index_2(levels: &TextLevels) {
    assert_eq!(levels.levels[2].mar_l, Some(margin("300")));
    assert_eq!(levels.levels[1], TextParagraphProperties::default());
}

/// An `a:pPr` holding only `run` as its `a:defRPr`.
fn with_run(run: DefaultTextRunProperties) -> TextParagraphProperties {
    let mut properties = TextParagraphProperties::default();
    properties.default_text_run_properties = Some(Box::new(run));
    properties
}

#[test]
fn a_body_style_level_over_a_default_text_style_level_holds_both() {
    let mut body_level = ListLevel1TextStyle::default();
    body_level.mar_l = Some(margin("342900"));
    let mut body = SlideMasterBodyTextStyle::default();
    body.list_level_1_text_style = Some(Box::new(body_level));

    let mut run = DefaultTextRunProperties::default();
    run.sz = Some(TextFontSize::from("1800".to_owned()));
    let mut default_level = ListLevel1TextStyle::default();
    default_level.default_text_run_properties = Some(Box::new(run));
    let mut defaults = PresentationDefaultTextStyle::default();
    defaults.list_level_1_text_style = Some(Box::new(default_level));

    let levels = TextLevels::of(&body).over(&TextLevels::of(&defaults));
    let first = &levels.levels[0];
    assert_eq!(first.mar_l.as_ref().map(|value| &*value.0), Some("342900"));
    let size = first
        .default_text_run_properties
        .as_deref()
        .map(RunLevel::run_properties);
    assert_eq!(
        size.and_then(|found| found.sz).map(|value| value.0),
        Some(Box::from("1800"))
    );
}

#[test]
fn a_level_takes_its_lists_default_and_nothing_of_another_level() {
    let mut default = DefaultParagraphStyle::default();
    default.algn = Some(alignment(TextAlignmentTypesMember::Ctr));
    let mut first = ListLevel1TextStyle::default();
    first.mar_l = Some(margin("100"));
    let mut second = ListLevel2TextStyle::default();
    second.indent = Some(TextIndentation::from("50".to_owned()));
    let mut list = TextListStyles::default();
    list.default_paragraph_style = Some(Box::new(default));
    list.list_level_1_text_style = Some(Box::new(first));
    list.list_level_2_text_style = Some(Box::new(second));

    let levels = TextLevels::of(&list);
    let mut expected = TextParagraphProperties::default();
    expected.algn = Some(alignment(TextAlignmentTypesMember::Ctr));
    expected.indent = Some(TextIndentation::from("50".to_owned()));
    assert_eq!(levels.levels[1], expected);
    assert_eq!(levels.levels[1].mar_l, None);
    assert_eq!(levels.levels[0].mar_l, Some(margin("100")));
}

#[test]
fn a_level_a_list_does_not_state_is_its_default() {
    let mut default = DefaultParagraphStyle::default();
    default.algn = Some(alignment(TextAlignmentTypesMember::R));
    let mut list = TextListStyles::default();
    list.default_paragraph_style = Some(Box::new(default));

    let levels = TextLevels::of(&list);
    for level in &levels.levels {
        assert_eq!(level.algn, Some(alignment(TextAlignmentTypesMember::R)));
    }
}

#[test]
fn the_nearer_level_wins_value_by_value() {
    let mut near = ListLevel1TextStyle::default();
    near.mar_l = Some(margin("100"));
    let mut nearer = TextListStyles::default();
    nearer.list_level_1_text_style = Some(Box::new(near));
    let mut far = ListLevel1TextStyle::default();
    far.mar_l = Some(margin("200"));
    far.indent = Some(TextIndentation::from("50".to_owned()));
    let mut farther = TextListStyles::default();
    farther.list_level_1_text_style = Some(Box::new(far));

    let levels = TextLevels::of(&nearer).over(&TextLevels::of(&farther));
    assert_eq!(levels.levels[0].mar_l, Some(margin("100")));
    assert_eq!(
        levels.levels[0].indent,
        Some(TextIndentation::from("50".to_owned()))
    );
}

#[test]
fn a_bullet_choice_replaces_another_and_the_colour_stays() {
    let mut near = TextParagraphProperties::default();
    near.text_bullet_content = Some(Box::new(TextBulletContent::from(NoBullet::default())));
    let mut far = TextParagraphProperties::default();
    far.text_bullet_content = Some(Box::new(character_bullet()));
    let mut color = ColorSpecified::default();
    color.content = Box::new(hex("00FF00"));
    far.text_bullet_color_content = Some(Box::new(TextBulletColorContent::from(color.clone())));

    let laid = paragraph_over(&near, &far);
    assert_eq!(
        laid.text_bullet_content.as_deref(),
        Some(&TextBulletContent::from(NoBullet::default()))
    );
    assert_eq!(
        laid.text_bullet_color_content.as_deref(),
        Some(&TextBulletColorContent::from(color))
    );
}

#[test]
fn the_run_properties_of_two_levels_are_laid_value_by_value() {
    let mut near = DefaultTextRunProperties::default();
    near.b = Some(Box::from("1"));
    let mut far = DefaultTextRunProperties::default();
    far.sz = Some(TextFontSize::from("1800".to_owned()));
    far.fill_properties_content = Some(Box::new(solid_fill("0000FF")));

    let laid = paragraph_over(&with_run(near), &with_run(far));
    let mut expected = DefaultTextRunProperties::default();
    expected.b = Some(Box::from("1"));
    expected.sz = Some(TextFontSize::from("1800".to_owned()));
    expected.fill_properties_content = Some(Box::new(solid_fill("0000FF")));
    assert_eq!(laid, with_run(expected));
}

#[test]
fn a_child_is_replaced_whole() {
    let mut near = DefaultTextRunProperties::default();
    near.latin_font = Some(Box::new(latin("Arial")));
    let mut calibri = latin("Calibri");
    calibri.panose = Some(Panose1Number::from("020F0502020204030204".to_owned()));
    let mut far = DefaultTextRunProperties::default();
    far.latin_font = Some(Box::new(calibri));

    let laid = paragraph_over(&with_run(near), &with_run(far));
    let font = laid
        .default_text_run_properties
        .and_then(|run| run.latin_font)
        .map(|font| *font);
    assert_eq!(font, Some(latin("Arial")));
}

#[test]
fn a_run_child_is_replaced_whole() {
    let mut near = TextRunProperties::default();
    near.latin_font = Some(Box::new(latin("Arial")));
    let mut calibri = latin("Calibri");
    calibri.panose = Some(Panose1Number::from("020F0502020204030204".to_owned()));
    let mut far = TextRunProperties::default();
    far.latin_font = Some(Box::new(calibri));
    far.b = Some(Box::from("1"));

    let laid = run_over(&near, &far);
    assert_eq!(laid.latin_font.as_deref(), Some(&latin("Arial")));
    assert_eq!(laid.b.as_deref(), Some("1"));
}

#[test]
fn every_paragraph_type_gives_its_properties_as_an_a_ppr() {
    let expected = paragraph_node!(TextParagraphProperties);
    let found = [
        paragraph_node!(TextParagraphProperties).paragraph_properties(),
        paragraph_node!(DefaultParagraphStyle).paragraph_properties(),
        paragraph_node!(ListLevel1TextStyle).paragraph_properties(),
        paragraph_node!(ListLevel2TextStyle).paragraph_properties(),
        paragraph_node!(ListLevel3TextStyle).paragraph_properties(),
        paragraph_node!(ListLevel4TextStyle).paragraph_properties(),
        paragraph_node!(ListLevel5TextStyle).paragraph_properties(),
        paragraph_node!(ListLevel6TextStyle).paragraph_properties(),
        paragraph_node!(ListLevel7TextStyle).paragraph_properties(),
        paragraph_node!(ListLevel8TextStyle).paragraph_properties(),
        paragraph_node!(ListLevel9TextStyle).paragraph_properties(),
    ];
    for (index, properties) in found.iter().enumerate() {
        assert_eq!(properties, &expected, "type {index}");
    }
}

#[test]
fn an_a_ppr_from_an_a_lvl1ppr_writes_as_an_a_ppr() {
    let properties = paragraph_node!(ListLevel1TextStyle).paragraph_properties();
    assert!(
        properties
            .unknown()
            .is_none_or(|unknown| unknown.name.is_none())
    );
    let element = write::text_paragraph_properties(&properties, &mut Scope::default());
    assert_eq!(&*element.name.local, "pPr");
    assert_eq!(&*element.name.prefix, "a");
}

#[test]
fn every_run_type_gives_its_properties_as_an_a_rpr() {
    let expected = run_node!(TextRunProperties);
    let found = [
        run_node!(TextRunProperties).run_properties(),
        run_node!(DefaultTextRunProperties).run_properties(),
        run_node!(EndParagraphRunProperties).run_properties(),
    ];
    for (index, properties) in found.iter().enumerate() {
        assert_eq!(properties, &expected, "type {index}");
    }
}

#[test]
fn an_a_rpr_from_an_a_endpararpr_writes_as_an_a_rpr() {
    let properties = run_node!(EndParagraphRunProperties).run_properties();
    assert!(
        properties
            .unknown()
            .is_none_or(|unknown| unknown.name.is_none())
    );
    let element = write::text_run_properties(&properties, &mut Scope::default());
    assert_eq!(&*element.name.local, "rPr");
}

#[test]
fn every_list_type_holds_its_level_3_at_index_2() {
    holds_level_3_at_index_2(&TextLevels::of(&list_with_level_3!(TextListStyles)));
    holds_level_3_at_index_2(&TextLevels::of(&list_with_level_3!(
        SlideMasterTitleTextStyle
    )));
    holds_level_3_at_index_2(&TextLevels::of(&list_with_level_3!(
        SlideMasterBodyTextStyle
    )));
    holds_level_3_at_index_2(&TextLevels::of(&list_with_level_3!(
        SlideMasterOtherTextStyle
    )));
    holds_level_3_at_index_2(&TextLevels::of(&list_with_level_3!(
        PresentationDefaultTextStyle
    )));
    holds_level_3_at_index_2(&TextLevels::of(&list_with_level_3!(NotesTextStyle)));
}

#[test]
fn a_list_has_no_level_above_8() {
    let list = list_with_level_3!(TextListStyles);
    assert!(list.level(2).is_some());
    assert_eq!(list.level(9), None);
    assert_eq!(list.default_paragraph(), None);
}

#[test]
fn a_paragraph_takes_the_level_its_lvl_names_under_its_own_properties() {
    let mut second = ListLevel2TextStyle::default();
    second.mar_l = Some(margin("200"));
    second.algn = Some(alignment(TextAlignmentTypesMember::Ctr));
    let mut list = TextListStyles::default();
    list.list_level_2_text_style = Some(Box::new(second));
    let levels = TextLevels::of(&list);

    let mut own = TextParagraphProperties::default();
    own.lvl = Some(TextIndentLevelType::from("1".to_owned()));
    own.algn = Some(alignment(TextAlignmentTypesMember::R));
    let paragraph = levels.paragraph(Some(&own));
    assert_eq!(paragraph.algn, Some(alignment(TextAlignmentTypesMember::R)));
    assert_eq!(paragraph.mar_l, Some(margin("200")));
}

#[test]
fn a_paragraph_with_no_properties_of_its_own_takes_level_0() {
    let mut first = ListLevel1TextStyle::default();
    first.mar_l = Some(margin("100"));
    let mut list = TextListStyles::default();
    list.list_level_1_text_style = Some(Box::new(first));
    let levels = TextLevels::of(&list);

    assert_eq!(levels.paragraph(None), levels.levels[0]);
}

#[test]
fn a_level_out_of_range_or_no_number_takes_level_0() {
    let mut first = ListLevel1TextStyle::default();
    first.mar_l = Some(margin("100"));
    let mut list = TextListStyles::default();
    list.list_level_1_text_style = Some(Box::new(first));
    let levels = TextLevels::of(&list);

    for text in ["12", "two", "-1"] {
        let mut own = TextParagraphProperties::default();
        own.lvl = Some(TextIndentLevelType::from(text.to_owned()));
        let paragraph = levels.paragraph(Some(&own));
        assert_eq!(paragraph.mar_l, Some(margin("100")), "lvl {text}");
    }
}

#[test]
fn nothing_over_nothing_is_nothing() {
    let levels = TextLevels::default().over(&TextLevels::default());
    assert_eq!(levels, TextLevels::default());
    for level in &levels.levels {
        assert_eq!(level, &TextParagraphProperties::default());
    }
}

#[test]
fn a_value_over_the_default_and_the_default_over_a_value_are_the_value() {
    let mut hyperlink = ClickHyperlink::default();
    hyperlink.id = Some(Box::from("rId3"));
    let mut run = DefaultTextRunProperties::default();
    run.latin_font = Some(Box::new(latin("Arial")));
    run.click_hyperlink = Some(Box::new(hyperlink));
    let mut value = with_run(run);
    value.mar_l = Some(margin("342900"));
    value.lvl = Some(TextIndentLevelType::from("2".to_owned()));
    value.text_bullet_content = Some(Box::new(character_bullet()));
    let default = TextParagraphProperties::default();

    assert_eq!(paragraph_over(&value, &default), value);
    assert_eq!(paragraph_over(&default, &value), value);
}

#[test]
fn a_run_over_the_default_is_the_run() {
    let mut hyperlink = ClickHyperlink::default();
    hyperlink.id = Some(Box::from("rId7"));
    let mut run = run_node!(TextRunProperties);
    run.click_hyperlink = Some(Box::new(hyperlink));

    assert_eq!(run_over(&run, &TextRunProperties::default()), run);
    assert_eq!(run_over(&TextRunProperties::default(), &run), run);
}

#[test]
fn every_example_of_the_standard_is_written_character_for_character() {
    for (scheme, example) in EXAMPLES {
        assert_eq!(first_three(scheme), example, "{}", scheme.as_str());
    }
}

#[test]
fn the_labels_of_the_design_are_written_as_it_shows() {
    assert_eq!(auto_number_label(S::ArabicPeriod, 3).as_deref(), Some("3."));
    assert_eq!(
        auto_number_label(S::AlphaLcParenR, 2).as_deref(),
        Some("b)")
    );
    assert_eq!(
        auto_number_label(S::AlphaLcParenR, 27).as_deref(),
        Some("aa)")
    );
    assert_eq!(
        auto_number_label(S::AlphaUcPeriod, 53).as_deref(),
        Some("AAA.")
    );
    assert_eq!(
        auto_number_label(S::RomanUcParenBoth, 4).as_deref(),
        Some("(IV)")
    );
    assert_eq!(
        auto_number_label(S::CircleNumDbPlain, 1).as_deref(),
        Some("\u{2460}")
    );
    assert_eq!(
        auto_number_label(S::CircleNumDbPlain, 11).as_deref(),
        Some("11")
    );
}

#[test]
fn letters_past_26_repeat_the_letter() {
    let labels = [26, 27, 52, 53].map(|number| auto_number_label(S::AlphaLcPeriod, number));
    assert_eq!(
        labels,
        ["z.", "aa.", "zz.", "aaa."].map(|text| Some(text.to_owned()))
    );
}

#[test]
fn roman_numerals_take_the_punctuation_of_each_scheme() {
    let numerals = [
        (4, "iv"),
        (9, "ix"),
        (14, "xiv"),
        (40, "xl"),
        (1994, "mcmxciv"),
    ];
    for (scheme, before, after, upper) in [
        (S::RomanLcParenBoth, "(", ")", false),
        (S::RomanLcParenR, "", ")", false),
        (S::RomanLcPeriod, "", ".", false),
        (S::RomanUcParenBoth, "(", ")", true),
        (S::RomanUcParenR, "", ")", true),
        (S::RomanUcPeriod, "", ".", true),
    ] {
        for (number, numeral) in numerals {
            let written = if upper {
                numeral.to_uppercase()
            } else {
                numeral.to_owned()
            };
            assert_eq!(
                auto_number_label(scheme, number),
                Some(format!("{before}{written}{after}")),
                "{} {number}",
                scheme.as_str()
            );
        }
    }
}

#[test]
fn double_byte_circles_end_at_10() {
    let labels = [1, 10, 11].map(|number| auto_number_label(S::CircleNumDbPlain, number));
    assert_eq!(
        labels,
        ["\u{2460}", "\u{2469}", "11"].map(|text| Some(text.to_owned()))
    );
}

#[test]
fn wingdings_circles_are_the_characters_past_the_fonts_circled_zero() {
    // Black: 0x8B is the font's black circled zero, which the standard does not name.
    let white = [1, 10, 11].map(|number| auto_number_label(S::CircleNumWdWhitePlain, number));
    assert_eq!(
        white,
        ["\u{81}", "\u{8A}", "11"].map(|text| Some(text.to_owned()))
    );
    let black = [1, 10, 11].map(|number| auto_number_label(S::CircleNumWdBlackPlain, number));
    assert_eq!(
        black,
        ["\u{8C}", "\u{95}", "11"].map(|text| Some(text.to_owned()))
    );
}

#[test]
fn only_the_two_wingdings_schemes_name_a_font() {
    for scheme in members() {
        let wingdings = matches!(scheme, S::CircleNumWdBlackPlain | S::CircleNumWdWhitePlain);
        assert_eq!(
            auto_number_font(scheme),
            wingdings.then_some("Wingdings"),
            "{}",
            scheme.as_str()
        );
    }
}

#[test]
fn double_byte_arabic_numbers_are_full_width_with_a_full_width_period() {
    assert_eq!(
        auto_number_label(S::ArabicDbPeriod, 12).as_deref(),
        Some("\u{FF11}\u{FF12}\u{FF0E}")
    );
    assert_eq!(
        auto_number_label(S::ArabicDbPlain, 12).as_deref(),
        Some("\u{FF11}\u{FF12}")
    );
}

#[test]
fn chinese_type_a_counts_with_ten_and_type_c_writes_each_digit() {
    for (number, label) in [
        (10, "\u{5341}"),
        (20, "\u{4E8C}\u{5341}"),
        (99, "\u{4E5D}\u{5341}\u{4E5D}"),
        (100, "\u{4E00}\u{3007}\u{3007}"),
        (102, "\u{4E00}\u{3007}\u{4E8C}"),
    ] {
        assert_eq!(
            auto_number_label(S::Ea1ChsPlain, number).as_deref(),
            Some(label)
        );
    }
    assert_eq!(
        auto_number_label(S::Ea1ChsPeriod, 3).as_deref(),
        Some("\u{4E09}.")
    );
    for (number, label) in [
        (19, "\u{5341}\u{4E5D}"),
        (20, "\u{4E8C}\u{3007}"),
        (99, "\u{4E5D}\u{4E5D}"),
    ] {
        assert_eq!(
            auto_number_label(S::Ea1ChtPlain, number).as_deref(),
            Some(label)
        );
    }
    assert_eq!(
        auto_number_label(S::Ea1ChtPeriod, 20).as_deref(),
        Some("\u{4E8C}\u{3007}.")
    );
}

#[test]
fn japanese_and_korean_write_each_digit() {
    assert_eq!(
        auto_number_label(S::Ea1JpnKorPlain, 10).as_deref(),
        Some("\u{4E00}\u{3007}")
    );
    assert_eq!(
        auto_number_label(S::Ea1JpnKorPeriod, 3).as_deref(),
        Some("\u{4E09}.")
    );
    assert_eq!(
        auto_number_label(S::Ea1JpnChsDbPeriod, 3).as_deref(),
        Some("\u{4E09}\u{FF0E}")
    );
}

#[test]
fn bidi_schemes_put_an_ansi_minus_after_the_letter() {
    assert_eq!(
        auto_number_label(S::Arabic1Minus, 3).as_deref(),
        Some("\u{62A}-")
    );
    assert_eq!(
        auto_number_label(S::Arabic2Minus, 3).as_deref(),
        Some("\u{62C}-")
    );
    assert_eq!(
        auto_number_label(S::Hebrew2Minus, 2).as_deref(),
        Some("\u{5D1}-")
    );
}

#[test]
fn hindi_schemes_take_the_word_formats_of_their_names() {
    assert_eq!(
        auto_number_label(S::HindiAlphaPeriod, 1).as_deref(),
        Some("\u{915}.")
    );
    assert_eq!(
        auto_number_label(S::HindiAlpha1Period, 1).as_deref(),
        Some("\u{905}.")
    );
    assert_eq!(
        auto_number_label(S::HindiNumPeriod, 10).as_deref(),
        Some("\u{967}\u{966}.")
    );
    assert_eq!(
        auto_number_label(S::HindiNumParenR, 2).as_deref(),
        Some("\u{968})")
    );
}

#[test]
fn thai_schemes_take_thai_letters_and_numbers() {
    for (scheme, number, label) in [
        (S::ThaiAlphaParenBoth, 1, "(\u{E01})"),
        (S::ThaiAlphaParenR, 3, "\u{E04})"),
        (S::ThaiAlphaPeriod, 2, "\u{E02}."),
        (S::ThaiNumParenBoth, 12, "(\u{E51}\u{E52})"),
        (S::ThaiNumParenR, 1, "\u{E51})"),
        (S::ThaiNumPeriod, 10, "\u{E51}\u{E50}."),
    ] {
        assert_eq!(auto_number_label(scheme, number).as_deref(), Some(label));
    }
}

#[test]
fn every_scheme_labels_1() {
    let schemes = members();
    assert_eq!(schemes.len(), 41);
    for scheme in schemes {
        assert!(
            auto_number_label(scheme, 1).is_some(),
            "{}",
            scheme.as_str()
        );
    }
}

#[test]
fn no_scheme_labels_0() {
    for scheme in members() {
        assert_eq!(auto_number_label(scheme, 0), None, "{}", scheme.as_str());
    }
}

#[test]
fn a_number_past_the_largest_start_is_written_as_any_other() {
    assert_eq!(
        auto_number_label(S::ArabicPeriod, 40_000).as_deref(),
        Some("40000.")
    );
    assert_eq!(
        auto_number_label(S::RomanUcPeriod, 40_001),
        Some(format!("{}I.", "M".repeat(40)))
    );
}

#[test]
fn a_value_outside_the_type_has_no_label() {
    let outside = TextAutoNumberSchemes::Spelled(Box::from("arabicDash"));
    let label = outside
        .value()
        .ok()
        .and_then(|scheme| auto_number_label(scheme, 1));
    assert_eq!(label, None);
}

#[test]
fn a_wingdings_label_names_its_font_only_to_the_last_circled_number() {
    for scheme in [S::CircleNumWdBlackPlain, S::CircleNumWdWhitePlain] {
        assert_eq!(auto_number_label_font(scheme, 1), Some("Wingdings"));
        assert_eq!(auto_number_label_font(scheme, 10), Some("Wingdings"));
        assert_eq!(auto_number_label_font(scheme, 11), None);
        assert_eq!(auto_number_label_font(scheme, 0), None);
    }
    assert_eq!(auto_number_label_font(S::ArabicPeriod, 1), None);
}

#[test]
fn a_reserved_field_type_has_its_kind() {
    let cases = [
        ("slidenum", FieldKind::SlideNumber),
        ("datetime", FieldKind::Date),
        ("datetime1", FieldKind::Date),
        ("datetime2", FieldKind::Date),
        ("datetime3", FieldKind::Date),
        ("datetime4", FieldKind::Date),
        ("datetime5", FieldKind::Date),
        ("datetime6", FieldKind::Date),
        ("datetime7", FieldKind::Date),
        ("datetime8", FieldKind::DateAndTime),
        ("datetime9", FieldKind::DateAndTime),
        ("datetime10", FieldKind::Time),
        ("datetime11", FieldKind::Time),
        ("datetime12", FieldKind::Time),
        ("datetime13", FieldKind::Time),
    ];
    for (kind, expected) in cases {
        assert_eq!(field_kind(kind), Some(expected), "{kind}");
    }
}

#[test]
fn a_field_type_the_section_does_not_reserve_has_no_kind() {
    for kind in ["datetime14", "Datetime1", "", "foo"] {
        assert_eq!(field_kind(kind), None);
    }
}
