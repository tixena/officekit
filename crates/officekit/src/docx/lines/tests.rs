use alloc::borrow::ToOwned as _;

use officekit_markup::common_simple_types::{HexadecimalColorValue, OnOffValue};
use officekit_markup::drawing::{ColorContent, ColorScheme, RGBColorModelHexVariant};
use officekit_markup::wordprocessing::{
    BorderStyles, BorderStylesMember, BottomBorder, ColorValue, ColorValueMember,
    HexColorAutoMember, LeftBorder, LeftParagraphBorder, LeftParagraphBorderTblWidth,
    MeasurementInEighthsOfAPoint, MeasurementInPoints, MeasurementOrPercentageValue,
    ParagraphBorderAboveIdenticalParagraphs, ParagraphBorderAboveIdenticalParagraphsTblWidth,
    ParagraphBorderBelowIdenticalParagraphs, ParagraphBorderBelowIdenticalParagraphsTblWidth,
    ParagraphBorderBetweenFacingPages, ParagraphBorderBetweenIdenticalParagraphs, ParagraphShading,
    PreferredTableCellWidth, PreferredTableWidth, PreferredWidthAfterTableRow,
    PreferredWidthBeforeTableRow, RightBorder, RightParagraphBorder, RightParagraphBorderTblWidth,
    RunContentColor, ShadingPatterns, ShadingPatternsMember, TableCellLeadingEdgeBorder,
    TableCellLeadingEdgeBorderTblWidth, TableCellTrailingMarginException,
    TableCellTrailingMarginExceptionTblWidth, TableIndentFromLeadingMargin,
    TableInsideHorizontalEdgesBorder, TableInsideVerticalEdgesBorder, TableRowCellSpacing,
    TableWidthUnits, TextBorder, ThemeColor, ThemeColorMember, TopBorder,
    TopLeftBottomRightDiagonalBorder, TopRightBottomLeftDiagonalBorder, TwoDigitHexadecimalValue,
    Underline,
};

use super::{
    BorderLine, BorderStyle, Conflicting, HexColor, Rgb, ShadingFill, Stated, TableLength,
    ThemeChange, ThemeReference, Winner, WordColor, conflict, shading_mask, shading_share,
};
use crate::drawing::scheme::{SchemeMap, ThemeColors};

/// A border of `kind` with the attributes each `Some` states, each from its text.
macro_rules! border {
    ($kind:ident, $val:expr, $sz:expr, $color:expr) => {{
        let mut border = $kind::default();
        border.val = $val.map(|text: &str| BorderStyles::from(text.to_owned()));
        border.sz = $sz.map(|text: &str| MeasurementInEighthsOfAPoint::from(text.to_owned()));
        border.color = $color.map(|text: &str| ColorValue::from(text.to_owned()));
        border
    }};
}

/// A table measurement of `kind` with the attributes each `Some` states, each from its text.
macro_rules! measurement {
    ($kind:ident, $w:expr, $type:expr) => {{
        let mut measurement = $kind::default();
        measurement.w = $w.map(|text: &str| MeasurementOrPercentageValue::from(text.to_owned()));
        measurement.r#type = $type.map(|text: &str| TableWidthUnits::from(text.to_owned()));
        measurement
    }};
}

/// The 38 values of `ST_Shd`, in the order of section 17.18.78.
const EVERY_SHADING: [ShadingPatternsMember; 38] = [
    ShadingPatternsMember::Clear,
    ShadingPatternsMember::DiagCross,
    ShadingPatternsMember::DiagStripe,
    ShadingPatternsMember::HorzCross,
    ShadingPatternsMember::HorzStripe,
    ShadingPatternsMember::Nil,
    ShadingPatternsMember::Pct10,
    ShadingPatternsMember::Pct12,
    ShadingPatternsMember::Pct15,
    ShadingPatternsMember::Pct20,
    ShadingPatternsMember::Pct25,
    ShadingPatternsMember::Pct30,
    ShadingPatternsMember::Pct35,
    ShadingPatternsMember::Pct37,
    ShadingPatternsMember::Pct40,
    ShadingPatternsMember::Pct45,
    ShadingPatternsMember::Pct5,
    ShadingPatternsMember::Pct50,
    ShadingPatternsMember::Pct55,
    ShadingPatternsMember::Pct60,
    ShadingPatternsMember::Pct62,
    ShadingPatternsMember::Pct65,
    ShadingPatternsMember::Pct70,
    ShadingPatternsMember::Pct75,
    ShadingPatternsMember::Pct80,
    ShadingPatternsMember::Pct85,
    ShadingPatternsMember::Pct87,
    ShadingPatternsMember::Pct90,
    ShadingPatternsMember::Pct95,
    ShadingPatternsMember::ReverseDiagStripe,
    ShadingPatternsMember::Solid,
    ShadingPatternsMember::ThinDiagCross,
    ShadingPatternsMember::ThinDiagStripe,
    ShadingPatternsMember::ThinHorzCross,
    ShadingPatternsMember::ThinHorzStripe,
    ShadingPatternsMember::ThinReverseDiagStripe,
    ShadingPatternsMember::ThinVertStripe,
    ShadingPatternsMember::VertStripe,
];

/// The 23 `pct` values of `ST_Shd`, each with the percent its title names, in tenths.
const PERCENTS: [(ShadingPatternsMember, u16); 23] = [
    (ShadingPatternsMember::Pct10, 100),
    (ShadingPatternsMember::Pct12, 125),
    (ShadingPatternsMember::Pct15, 150),
    (ShadingPatternsMember::Pct20, 200),
    (ShadingPatternsMember::Pct25, 250),
    (ShadingPatternsMember::Pct30, 300),
    (ShadingPatternsMember::Pct35, 350),
    (ShadingPatternsMember::Pct37, 375),
    (ShadingPatternsMember::Pct40, 400),
    (ShadingPatternsMember::Pct45, 450),
    (ShadingPatternsMember::Pct5, 50),
    (ShadingPatternsMember::Pct50, 500),
    (ShadingPatternsMember::Pct55, 550),
    (ShadingPatternsMember::Pct60, 600),
    (ShadingPatternsMember::Pct62, 625),
    (ShadingPatternsMember::Pct65, 650),
    (ShadingPatternsMember::Pct70, 700),
    (ShadingPatternsMember::Pct75, 750),
    (ShadingPatternsMember::Pct80, 800),
    (ShadingPatternsMember::Pct85, 850),
    (ShadingPatternsMember::Pct87, 875),
    (ShadingPatternsMember::Pct90, 900),
    (ShadingPatternsMember::Pct95, 950),
];

fn line(val: Option<&str>, sz: Option<&str>, color: Option<&str>) -> BorderLine {
    BorderLine::from(&border!(TopLeftBottomRightDiagonalBorder, val, sz, color))
}

fn width(w: Option<&str>, kind: Option<&str>) -> TableLength {
    TableLength::from(&measurement!(PreferredTableWidth, w, kind))
}

fn plain(value: HexColor) -> WordColor {
    WordColor {
        theme: Stated::Value(None),
        value: Stated::Value(value),
    }
}

fn shading(val: Option<&str>, color: Option<&str>, fill: Option<&str>) -> ParagraphShading {
    let mut shading = ParagraphShading::default();
    shading.val = val.map(|text| ShadingPatterns::from(text.to_owned()));
    shading.color = color.map(|text| ColorValue::from(text.to_owned()));
    shading.fill = fill.map(|text| ColorValue::from(text.to_owned()));
    shading
}

fn hex(text: &str) -> HexColor {
    let value = u32::from_str_radix(text, 16).unwrap();
    let byte = |shift: u32| u8::try_from((value >> shift) & 0xFF).unwrap();
    HexColor::Rgb(Rgb::new(byte(16), byte(8), byte(0)))
}

fn two_digits(text: &str) -> TwoDigitHexadecimalValue {
    TwoDigitHexadecimalValue::from(text.to_owned())
}

fn srgb(text: &str) -> ColorContent {
    let mut color = RGBColorModelHexVariant::default();
    color.val = Some(HexadecimalColorValue::from(text.to_owned()));
    ColorContent::from(color)
}

/// A theme whose `accent2` is `accent2`, under the default mapping.
fn theme_with_accent2(accent2: &str) -> ThemeColors {
    let mut scheme = ColorScheme::default();
    *scheme.accent_2.content = srgb(accent2);
    ThemeColors::new(Some(&scheme), SchemeMap::default())
}

/// A right border of `style` at `sz` eighths of a point in `color`, read from the typed tree.
fn edge(style: Option<BorderStylesMember>, sz: &str, color: ColorValueMember) -> BorderLine {
    let mut border = RightBorder::default();
    border.val = style.map(BorderStyles::from);
    border.sz = Some(MeasurementInEighthsOfAPoint::from(sz.to_owned()));
    border.color = Some(ColorValue::from(color));
    BorderLine::from(&border)
}

/// A single border, four eighths of a point wide, in `color`.
fn single(color: ColorValueMember) -> BorderLine {
    edge(Some(BorderStylesMember::Single), "4", color)
}

fn rgb(value: u32) -> ColorValueMember {
    ColorValueMember::HexadecimalColorValue(value)
}

fn auto() -> ColorValueMember {
    ColorValueMember::HexColorAuto(HexColorAutoMember::Auto)
}

/// `border` as a cell's own when `of_cell`, with its colour resolved against no theme.
fn side(border: &BorderLine, of_cell: bool) -> Conflicting<'_> {
    let color = match border.color.resolve(&ThemeColors::default()) {
        Stated::Value(HexColor::Rgb(found)) => Some((found.red, found.green, found.blue)),
        Stated::Value(HexColor::Automatic) | Stated::Unstated => None,
    };
    Conflicting::new(border, color, of_cell)
}

/// `shown` is displayed over `hidden` whichever of the two comes first.
#[track_caller]
fn wins(shown: &Conflicting<'_>, hidden: &Conflicting<'_>) {
    assert_eq!(conflict(shown, hidden), Winner::First);
    assert_eq!(conflict(hidden, shown), Winner::Second);
}

/// The border number and the count of lines of `member`, read from the typed tree.
fn counted(member: BorderStylesMember) -> (Option<u8>, Option<u8>) {
    match edge(Some(member), "4", auto()).style {
        Stated::Value(style) => (style.number(), style.lines()),
        Stated::Unstated => (None, None),
    }
}

/// Section 17.4.66's weight of `member`: its count of lines times its border number.
fn weight(member: BorderStylesMember) -> Option<u8> {
    match counted(member) {
        (Some(number), Some(lines)) => Some(lines * number),
        _ => None,
    }
}

#[test]
fn a_single_border_draws_a_line_of_its_size_and_colour() {
    let found = line(Some("single"), Some("8"), Some("FF0000"));
    assert_eq!(
        found,
        BorderLine {
            color: plain(hex("FF0000")),
            frame: Stated::Value(false),
            shadow: Stated::Value(false),
            size: Stated::Value(8),
            space: Stated::Value(0),
            style: Stated::Value(BorderStyle::Line(BorderStylesMember::Single)),
        }
    );
    assert_eq!(found.draws(), Some(true));
}

#[test]
fn a_border_with_no_style_or_no_border_style_leaves_the_style_unstated() {
    for val in [None, Some("bogus")] {
        let found = line(val, Some("8"), None);
        assert_eq!(found.style, Stated::Unstated);
        assert_eq!(found.draws(), None);
        assert_eq!(found.size, Stated::Value(8));
        assert_eq!(found.color, plain(HexColor::Automatic));
    }
}

#[test]
fn nil_and_none_draw_no_border() {
    for val in ["nil", "none"] {
        let found = line(Some(val), Some("8"), Some("000000"));
        assert_eq!(found.style, Stated::Value(BorderStyle::NoBorder));
        assert_eq!(found.draws(), Some(false));
    }
}

#[test]
fn every_line_style_is_a_line_border_and_an_art_style_an_art_border() {
    let lines = [
        "dashDotStroked",
        "dashed",
        "dashSmallGap",
        "dotDash",
        "dotDotDash",
        "dotted",
        "double",
        "doubleWave",
        "inset",
        "outset",
        "single",
        "thick",
        "thickThinLargeGap",
        "thickThinMediumGap",
        "thickThinSmallGap",
        "thinThickLargeGap",
        "thinThickMediumGap",
        "thinThickSmallGap",
        "thinThickThinLargeGap",
        "thinThickThinMediumGap",
        "thinThickThinSmallGap",
        "threeDEmboss",
        "threeDEngrave",
        "triple",
        "wave",
    ];
    let member = |name: &str| BorderStyles::from(name.to_owned()).value().unwrap();
    for name in lines {
        let found = line(Some(name), None, None).style;
        assert_eq!(
            found,
            Stated::Value(BorderStyle::Line(member(name))),
            "{name}"
        );
    }
    for name in ["apples", "basicBlackDots", "custom", "zigZagStitch"] {
        let found = line(Some(name), None, None).style;
        assert_eq!(
            found,
            Stated::Value(BorderStyle::Art(member(name))),
            "{name}"
        );
    }
}

#[test]
fn an_absent_size_is_unstated_and_an_absent_space_colour_shadow_and_frame_take_their_defaults() {
    let found = line(Some("single"), None, None);
    assert_eq!(found.size, Stated::Unstated);
    assert_eq!(found.space, Stated::Value(0));
    assert_eq!(found.color, plain(HexColor::Automatic));
    assert_eq!(found.shadow, Stated::Value(false));
    assert_eq!(found.frame, Stated::Value(false));
}

#[test]
fn an_attribute_whose_text_is_no_value_is_unstated() {
    let mut border = border!(
        ParagraphBorderAboveIdenticalParagraphs,
        Some("single"),
        Some("eight"),
        Some("red")
    );
    border.space = Some(MeasurementInPoints::from("-1".to_owned()));
    border.shadow = Some(OnOffValue::from("maybe".to_owned()));
    border.frame = Some(OnOffValue::from(true));
    let found = BorderLine::from(&border);
    assert_eq!(found.size, Stated::Unstated);
    assert_eq!(found.space, Stated::Unstated);
    assert_eq!(found.color.value, Stated::Unstated);
    assert_eq!(found.shadow, Stated::Unstated);
    assert_eq!(found.frame, Stated::Value(true));
}

#[test]
fn auto_is_the_automatic_colour() {
    let found = line(Some("single"), Some("4"), Some("auto"));
    assert_eq!(found.color, plain(HexColor::Automatic));
}

#[test]
fn every_border_element_type_reads_the_same() {
    let expected = line(Some("double"), Some("12"), Some("00FF00"));
    let stated = (Some("double"), Some("12"), Some("00FF00"));
    macro_rules! each {
        ($($kind:ident),+) => {$(
            let element = border!($kind, stated.0, stated.1, stated.2);
            assert_eq!(BorderLine::from(&element), expected, stringify!($kind));
        )+};
    }
    each!(
        BottomBorder,
        LeftBorder,
        LeftParagraphBorder,
        ParagraphBorderAboveIdenticalParagraphs,
        ParagraphBorderBelowIdenticalParagraphs,
        ParagraphBorderBetweenFacingPages,
        ParagraphBorderBetweenIdenticalParagraphs,
        RightBorder,
        RightParagraphBorder,
        TableCellLeadingEdgeBorder,
        TableCellTrailingMarginException,
        TableInsideHorizontalEdgesBorder,
        TableInsideVerticalEdgesBorder,
        TextBorder,
        TopBorder,
        TopLeftBottomRightDiagonalBorder,
        TopRightBottomLeftDiagonalBorder
    );
}

#[test]
fn clear_fills_with_the_fill_and_solid_with_the_pattern_colour() {
    let clear = ShadingFill::from(&shading(Some("clear"), Some("FF0000"), Some("C3D69B")));
    assert_eq!(clear, ShadingFill::Clear(plain(hex("C3D69B"))));
    let solid = ShadingFill::from(&shading(Some("solid"), Some("FF0000"), Some("C3D69B")));
    assert_eq!(solid, ShadingFill::Solid(plain(hex("FF0000"))));
    let automatic = ShadingFill::from(&shading(Some("solid"), None, None));
    assert_eq!(automatic, ShadingFill::Solid(plain(HexColor::Automatic)));
    let auto_fill = ShadingFill::from(&shading(Some("clear"), None, Some("auto")));
    assert_eq!(auto_fill, ShadingFill::Clear(plain(HexColor::Automatic)));
}

#[test]
fn solid_with_an_automatic_pattern_colour_is_the_automatic_pattern_colour_not_the_fill() {
    let found = ShadingFill::from(&shading(Some("solid"), Some("auto"), Some("FFFFFF")));
    assert_eq!(found, ShadingFill::Solid(plain(HexColor::Automatic)));
}

#[test]
fn clear_with_an_automatic_fill_is_the_automatic_fill_not_the_pattern_colour() {
    let found = ShadingFill::from(&shading(Some("clear"), Some("FF0000"), Some("auto")));
    assert_eq!(found, ShadingFill::Clear(plain(HexColor::Automatic)));
}

#[test]
fn clear_takes_the_fill_theme_and_solid_the_pattern_theme() {
    let mut element = shading(Some("clear"), Some("FF0000"), Some("C3D69B"));
    element.theme_color = Some(ThemeColor::from("accent6".to_owned()));
    element.theme_fill = Some(ThemeColor::from("accent3".to_owned()));
    let themed = |name: ThemeColorMember, value: &str| WordColor {
        theme: Stated::Value(Some(ThemeReference {
            change: Stated::Value(ThemeChange::Plain),
            name,
        })),
        value: Stated::Value(hex(value)),
    };
    assert_eq!(
        ShadingFill::from(&element),
        ShadingFill::Clear(themed(ThemeColorMember::Accent3, "C3D69B"))
    );
    element.val = Some(ShadingPatterns::from("solid".to_owned()));
    assert_eq!(
        ShadingFill::from(&element),
        ShadingFill::Solid(themed(ThemeColorMember::Accent6, "FF0000"))
    );
}

#[test]
fn a_percent_pattern_lays_its_colour_over_its_fill() {
    let found = ShadingFill::from(&shading(Some("pct20"), Some("000000"), Some("FFFFFF")));
    assert_eq!(
        found,
        ShadingFill::Pattern {
            color: plain(hex("000000")),
            fill: plain(hex("FFFFFF")),
            pattern: ShadingPatternsMember::Pct20,
        }
    );
}

#[test]
fn nil_is_its_own_case_and_a_missing_or_unknown_pattern_is_unstated() {
    let nil = ShadingFill::from(&shading(Some("nil"), None, Some("FFFF00")));
    assert_eq!(
        nil,
        ShadingFill::Nil {
            color: plain(HexColor::Automatic),
            fill: plain(hex("FFFF00")),
        }
    );
    for val in [None, Some("pct21")] {
        let found = ShadingFill::from(&shading(val, None, Some("FFFF00")));
        assert_eq!(found, ShadingFill::Unstated);
    }
}

/// The mask of `pattern`.
fn mask_of(pattern: ShadingPatternsMember) -> [u8; 8] {
    shading_mask(pattern).unwrap()
}

/// The count of the cells of `pattern`'s mask in the pattern colour.
fn set_cells(pattern: ShadingPatternsMember) -> u32 {
    mask_of(pattern).iter().map(|row| row.count_ones()).sum()
}

#[test]
fn every_shading_pattern_has_a_mask() {
    for pattern in EVERY_SHADING {
        assert!(shading_mask(pattern).is_some(), "{pattern}");
    }
}

#[test]
fn a_value_that_is_no_shading_pattern_has_no_mask_and_no_share() {
    let value = ShadingPatterns::from("pct21".to_owned());
    assert_eq!(value.value().ok().and_then(shading_mask), None);
    assert_eq!(value.value().ok().and_then(shading_share), None);
}

#[test]
fn clear_is_all_background_and_nil_and_solid_are_all_pattern_colour() {
    assert_eq!(shading_mask(ShadingPatternsMember::Clear), Some([0; 8]));
    assert_eq!(shading_mask(ShadingPatternsMember::Nil), Some([0xFF; 8]));
    assert_eq!(shading_mask(ShadingPatternsMember::Solid), Some([0xFF; 8]));
}

#[test]
fn pct50_sets_half_its_cells_in_a_checker() {
    assert_eq!(
        shading_mask(ShadingPatternsMember::Pct50),
        Some([0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA])
    );
}

#[test]
fn each_pct_pattern_has_the_share_its_title_names_and_no_other_pattern_has_one() {
    for pattern in EVERY_SHADING {
        let named = PERCENTS
            .iter()
            .find(|&&(pct, _)| pct == pattern)
            .map(|&(_, share)| share);
        assert_eq!(shading_share(pattern), named, "{pattern}");
    }
    assert_eq!(shading_share(ShadingPatternsMember::Pct12), Some(125));
    assert_eq!(shading_share(ShadingPatternsMember::HorzStripe), None);
}

#[test]
fn horz_stripe_sets_whole_rows_and_vert_stripe_whole_columns() {
    let rows = mask_of(ShadingPatternsMember::HorzStripe);
    assert!(rows.iter().all(|&row| row == 0 || row == 0xFF), "{rows:?}");
    assert!(rows.contains(&0) && rows.contains(&0xFF), "{rows:?}");
    let columns = mask_of(ShadingPatternsMember::VertStripe);
    assert!(columns.iter().all(|&row| row == columns[0]), "{columns:?}");
    assert!(columns[0] != 0 && columns[0] != 0xFF, "{columns:?}");
}

#[test]
fn the_thin_reverse_diagonal_stripe_is_the_thin_diagonal_stripe_mirrored() {
    // The thick pair is left out: the standard draws diagStripe three cells of pattern colour to one
    // of background, and reverseDiagStripe two to two.
    assert_eq!(
        mask_of(ShadingPatternsMember::ThinReverseDiagStripe),
        mask_of(ShadingPatternsMember::ThinDiagStripe).map(u8::reverse_bits)
    );
}

#[test]
fn each_thin_pattern_sets_fewer_cells_than_its_thick_one() {
    for (thin, thick) in [
        (
            ShadingPatternsMember::ThinDiagCross,
            ShadingPatternsMember::DiagCross,
        ),
        (
            ShadingPatternsMember::ThinDiagStripe,
            ShadingPatternsMember::DiagStripe,
        ),
        (
            ShadingPatternsMember::ThinHorzCross,
            ShadingPatternsMember::HorzCross,
        ),
        (
            ShadingPatternsMember::ThinHorzStripe,
            ShadingPatternsMember::HorzStripe,
        ),
        (
            ShadingPatternsMember::ThinReverseDiagStripe,
            ShadingPatternsMember::ReverseDiagStripe,
        ),
        (
            ShadingPatternsMember::ThinVertStripe,
            ShadingPatternsMember::VertStripe,
        ),
    ] {
        assert!(set_cells(thin) < set_cells(thick), "{thin}");
    }
}

#[test]
fn the_set_cells_of_a_pct_mask_never_fall_as_its_share_rises() {
    let mut shares: Vec<(u16, u32)> = EVERY_SHADING
        .iter()
        .filter_map(|&pattern| Some((shading_share(pattern)?, set_cells(pattern))))
        .collect();
    shares.sort_unstable();
    assert_eq!(shares.len(), 23);
    assert!(shares.is_sorted_by_key(|&(_, cells)| cells), "{shares:?}");
}

#[test]
fn the_pct_masks_more_than_a_cell_off_their_share_are_all_but_pct25_pct50_and_pct62() {
    // A cell is 1000 / 64 tenths of a percent: a mask is within a cell of its share when its set
    // cells times 1000 are within 1000 of its share times 64.
    let off: Vec<ShadingPatternsMember> = EVERY_SHADING
        .into_iter()
        .filter(|&pattern| {
            shading_share(pattern).is_some_and(|share| {
                (set_cells(pattern) * 1000).abs_diff(u32::from(share) * 64) > 1000
            })
        })
        .collect();
    let within = [
        ShadingPatternsMember::Pct25,
        ShadingPatternsMember::Pct50,
        ShadingPatternsMember::Pct62,
    ];
    let expected: Vec<ShadingPatternsMember> = PERCENTS
        .iter()
        .map(|&(pattern, _)| pattern)
        .filter(|pattern| !within.contains(pattern))
        .collect();
    assert_eq!(off, expected);
}

#[test]
fn a_width_takes_the_unit_its_type_gives() {
    assert_eq!(
        width(Some("1440"), Some("dxa")),
        TableLength::Twentieths(1440)
    );
    assert_eq!(width(Some("1440"), None), TableLength::Twentieths(1440));
    assert_eq!(
        width(Some("5000"), Some("pct")),
        TableLength::Fiftieths(5000)
    );
    assert_eq!(width(Some("0"), Some("auto")), TableLength::Automatic);
    assert_eq!(width(Some("500"), Some("nil")), TableLength::Zero);
    assert_eq!(width(Some("50%"), Some("nil")), TableLength::Zero);
}

#[test]
fn an_absent_width_is_zero_in_its_unit() {
    assert_eq!(width(None, Some("dxa")), TableLength::Twentieths(0));
    assert_eq!(width(None, Some("pct")), TableLength::Fiftieths(0));
    assert_eq!(width(None, None), TableLength::Twentieths(0));
    assert_eq!(width(None, Some("auto")), TableLength::Automatic);
}

#[test]
fn a_percent_sign_or_a_unit_overrides_a_contradictory_type() {
    assert_eq!(
        width(Some("100%"), Some("pct")),
        TableLength::Fiftieths(5000)
    );
    assert_eq!(
        width(Some("33.3%"), Some("pct")),
        TableLength::Fiftieths(1665)
    );
    assert_eq!(
        width(Some("50%"), Some("dxa")),
        TableLength::Fiftieths(2500)
    );
    assert_eq!(
        width(Some("50%"), Some("auto")),
        TableLength::Fiftieths(2500)
    );
    assert_eq!(
        width(Some("1in"), Some("pct")),
        TableLength::Twentieths(1440)
    );
    assert_eq!(
        width(Some("2.54cm"), Some("dxa")),
        TableLength::Twentieths(1440)
    );
    assert_eq!(width(Some("1mm"), None), TableLength::Twentieths(57));
    assert_eq!(width(Some("-0.5pt"), None), TableLength::Twentieths(-10));
    assert_eq!(width(Some("1pc"), None), TableLength::Twentieths(240));
    assert_eq!(width(Some("1pi"), None), TableLength::Twentieths(240));
}

#[test]
fn a_width_or_type_that_is_no_value_is_unstated() {
    assert_eq!(width(Some("wide"), Some("dxa")), TableLength::Unstated);
    assert_eq!(width(Some("100"), Some("twips")), TableLength::Unstated);
}

#[test]
fn every_table_measurement_type_reads_the_same() {
    macro_rules! each {
        ($($kind:ident),+) => {$(
            let element = measurement!($kind, Some("720"), Some("pct"));
            assert_eq!(TableLength::from(&element), TableLength::Fiftieths(720), stringify!($kind));
        )+};
    }
    each!(
        LeftParagraphBorderTblWidth,
        ParagraphBorderAboveIdenticalParagraphsTblWidth,
        ParagraphBorderBelowIdenticalParagraphsTblWidth,
        PreferredTableCellWidth,
        PreferredTableWidth,
        PreferredWidthAfterTableRow,
        PreferredWidthBeforeTableRow,
        RightParagraphBorderTblWidth,
        TableCellLeadingEdgeBorderTblWidth,
        TableCellTrailingMarginExceptionTblWidth,
        TableIndentFromLeadingMargin,
        TableRowCellSpacing
    );
}

#[test]
fn a_theme_colour_is_given_as_written_and_resolved_with_its_tint() {
    let mut border = border!(
        ParagraphBorderAboveIdenticalParagraphs,
        Some("single"),
        Some("24"),
        Some("F2DCDB")
    );
    border.theme_color = Some(ThemeColor::from("accent2".to_owned()));
    border.theme_tint = Some(two_digits("99"));
    let found = BorderLine::from(&border);
    assert_eq!(
        found.color,
        WordColor {
            theme: Stated::Value(Some(ThemeReference {
                change: Stated::Value(ThemeChange::Tint(0x99)),
                name: ThemeColorMember::Accent2,
            })),
            value: Stated::Value(hex("F2DCDB")),
        }
    );
    // Section 17.3.4: 4F81BD under a tint of 99 is 95B3D7.
    let theme = theme_with_accent2("4F81BD");
    assert_eq!(found.color.resolve(&theme), Stated::Value(hex("95B3D7")));
}

#[test]
fn a_theme_shade_darkens_the_luminance() {
    let mut border = border!(
        LeftParagraphBorder,
        Some("single"),
        Some("4"),
        Some("943634")
    );
    border.theme_color = Some(ThemeColor::from("accent2".to_owned()));
    border.theme_shade = Some(two_digits("BF"));
    let found = BorderLine::from(&border);
    assert_eq!(
        found.color.theme,
        Stated::Value(Some(ThemeReference {
            change: Stated::Value(ThemeChange::Shade(0xBF)),
            name: ThemeColorMember::Accent2,
        }))
    );
    // Section 17.3.4's example rounds the shade to 75% and the luminance to 0.53 and writes
    // 943634; its formula with BF / 255 gives 953735.
    let theme = theme_with_accent2("C0504D");
    assert_eq!(found.color.resolve(&theme), Stated::Value(hex("953735")));
}

#[test]
fn a_border_tint_overrides_its_shade() {
    let mut border = border!(RightParagraphBorder, Some("single"), None, None);
    border.theme_color = Some(ThemeColor::from("accent2".to_owned()));
    border.theme_tint = Some(two_digits("99"));
    border.theme_shade = Some(two_digits("BF"));
    let found = BorderLine::from(&border);
    let expected = Stated::Value(Some(ThemeReference {
        change: Stated::Value(ThemeChange::Tint(0x99)),
        name: ThemeColorMember::Accent2,
    }));
    assert_eq!(found.color.theme, expected);
}

#[test]
fn a_fill_with_both_a_tint_and_a_shade_has_no_stated_change() {
    let mut found = shading(Some("clear"), None, Some("FFFFFF"));
    found.theme_fill = Some(ThemeColor::from("accent2".to_owned()));
    found.theme_fill_tint = Some(two_digits("99"));
    found.theme_fill_shade = Some(two_digits("BF"));
    let fill = WordColor {
        theme: Stated::Value(Some(ThemeReference {
            change: Stated::Unstated,
            name: ThemeColorMember::Accent2,
        })),
        value: Stated::Value(hex("FFFFFF")),
    };
    assert_eq!(ShadingFill::from(&found), ShadingFill::Clear(fill));
    assert_eq!(
        fill.resolve(&theme_with_accent2("4F81BD")),
        Stated::Unstated
    );
}

#[test]
fn a_theme_colour_supersedes_the_value_and_none_or_no_theme_does_not() {
    let mut border = border!(TopBorder, Some("single"), None, Some("FF0000"));
    border.theme_color = Some(ThemeColor::from("accent2".to_owned()));
    let themed = BorderLine::from(&border).color;
    let theme = theme_with_accent2("4F81BD");
    assert_eq!(themed.resolve(&theme), Stated::Value(hex("4F81BD")));
    assert_eq!(themed.resolve(&ThemeColors::default()), Stated::Unstated);

    border.theme_color = Some(ThemeColor::from("none".to_owned()));
    let none = BorderLine::from(&border).color;
    assert_eq!(none.theme, Stated::Value(None));
    assert_eq!(none.resolve(&theme), Stated::Value(hex("FF0000")));

    border.theme_color = Some(ThemeColor::from("accent9".to_owned()));
    let unknown = BorderLine::from(&border).color;
    assert_eq!(unknown.theme, Stated::Unstated);
    assert_eq!(unknown.resolve(&theme), Stated::Unstated);
}

#[test]
fn a_tint_with_no_theme_colour_is_not_used() {
    let mut border = border!(TextBorder, Some("single"), None, Some("FF0000"));
    border.theme_tint = Some(two_digits("99"));
    let found = BorderLine::from(&border).color;
    assert_eq!(found, plain(hex("FF0000")));
    assert_eq!(
        found.resolve(&theme_with_accent2("4F81BD")),
        Stated::Value(hex("FF0000"))
    );
}

#[test]
fn each_theme_name_goes_through_the_mapping_section_17_18_97_gives_it() {
    let mut scheme = ColorScheme::default();
    *scheme.dark_1.content = srgb("000001");
    *scheme.light_1.content = srgb("FFFFF1");
    *scheme.dark_2.content = srgb("000002");
    *scheme.light_2.content = srgb("FFFFF2");
    *scheme.hyperlink.content = srgb("0000FF");
    *scheme.followed_hyperlink.content = srgb("FF00FF");
    let theme = ThemeColors::new(Some(&scheme), SchemeMap::default());
    let cases = [
        ("dark1", "000001"),
        ("text1", "000001"),
        ("light1", "FFFFF1"),
        ("background1", "FFFFF1"),
        ("dark2", "000002"),
        ("text2", "000002"),
        ("light2", "FFFFF2"),
        ("background2", "FFFFF2"),
        ("hyperlink", "0000FF"),
        ("followedHyperlink", "FF00FF"),
    ];
    for (name, expected) in cases {
        let mut border = border!(TopBorder, Some("single"), None, None);
        border.theme_color = Some(ThemeColor::from(name.to_owned()));
        let found = BorderLine::from(&border).color.resolve(&theme);
        assert_eq!(found, Stated::Value(hex(expected)), "{name}");
    }
}

#[test]
fn a_border_that_draws_is_displayed_over_no_border() {
    let drawn = single(rgb(0xFF_00_00));
    let double = edge(Some(BorderStylesMember::Double), "4", rgb(0));
    let nil = edge(Some(BorderStylesMember::Nil), "24", rgb(0));
    let none = edge(Some(BorderStylesMember::None), "24", rgb(0));
    let absent = edge(None, "24", rgb(0));
    let mut misspelled = RightBorder::default();
    misspelled.val = Some(BorderStyles::from("thickest".to_owned()));
    let unknown = BorderLine::from(&misspelled);
    for hidden in [&nil, &none, &absent, &unknown] {
        wins(&side(&drawn, true), &side(hidden, true));
        wins(&side(&double, true), &side(hidden, true));
        // Step 1 comes before step 2.
        wins(&side(&drawn, false), &side(hidden, true));
    }
}

#[test]
fn a_cell_border_is_displayed_over_a_table_border() {
    let cell = single(rgb(0xFF_00_00));
    let table = edge(Some(BorderStylesMember::Double), "4", rgb(0));
    wins(&side(&cell, true), &side(&table, false));
    let heaviest = edge(Some(BorderStylesMember::ThreeDEngrave), "48", rgb(0));
    wins(&side(&cell, true), &side(&heaviest, false));
}

#[test]
fn the_greater_weight_is_displayed() {
    use BorderStylesMember as Member;
    // The heavier border is red and the lighter black, so step 5 alone would choose the lighter.
    let pairs = [
        (Member::Double, Member::Single),
        (Member::Thick, Member::Single),
        (Member::ThreeDEmboss, Member::Triple),
        (Member::ThinThickThinLargeGap, Member::Inset),
        (Member::DoubleWave, Member::DashDotStroked),
    ];
    for (shown, hidden) in pairs {
        assert!(weight(shown) > weight(hidden), "{shown:?} {hidden:?}");
        let heavier = edge(Some(shown), "4", rgb(0xFF_00_00));
        let lighter = edge(Some(hidden), "4", rgb(0));
        wins(&side(&heavier, true), &side(&lighter, true));
        wins(&side(&heavier, false), &side(&lighter, false));
    }
}

#[test]
fn the_standards_example_displays_the_double_border_over_the_dotted_one() {
    let left = edge(Some(BorderStylesMember::Dotted), "4", rgb(0));
    let right = edge(Some(BorderStylesMember::Double), "4", rgb(0xFF_00_00));
    assert_eq!(weight(BorderStylesMember::Dotted), Some(4));
    assert_eq!(weight(BorderStylesMember::Double), Some(6));
    assert_eq!(
        conflict(&side(&left, true), &side(&right, true)),
        Winner::Second
    );
}

#[test]
fn of_two_equal_weights_the_style_nearer_the_top_of_the_list_is_displayed() {
    use BorderStylesMember as Member;
    let pairs = [
        (Member::Double, Member::DotDash),
        (Member::Triple, Member::ThinThickMediumGap),
        (Member::ThinThickSmallGap, Member::Wave),
        (Member::ThickThinSmallGap, Member::DashSmallGap),
    ];
    for (shown, hidden) in pairs {
        assert_eq!(weight(shown), weight(hidden), "{shown:?} {hidden:?}");
        assert!(counted(shown).0 < counted(hidden).0, "{shown:?} {hidden:?}");
        let higher = edge(Some(shown), "4", rgb(0xFF_00_00));
        let lower = edge(Some(hidden), "4", rgb(0));
        wins(&side(&higher, true), &side(&lower, true));
    }
}

#[test]
fn of_one_style_the_colour_of_smaller_brightness_is_displayed() {
    // R + B + 2 * G: 0 for black, 255 for red.
    let black = single(rgb(0));
    let red = single(rgb(0xFF_00_00));
    wins(&side(&black, true), &side(&red, true));
    // auto, and a theme colour with no theme to resolve it, are black.
    let automatic = single(auto());
    wins(&side(&automatic, true), &side(&red, true));
    let mut themed = RightBorder::default();
    themed.val = Some(BorderStyles::from(BorderStylesMember::Single));
    themed.color = Some(ColorValue::from(rgb(0xFF_FF_FF)));
    themed.theme_color = Some(ThemeColor::from(ThemeColorMember::Accent2));
    let unresolved = BorderLine::from(&themed);
    assert_eq!(side(&unresolved, true).color, None);
    wins(&side(&unresolved, true), &side(&red, true));
}

#[test]
fn of_equal_first_brightness_the_smaller_blue_and_green_is_displayed() {
    // R + B + 2 * G is 200 for both; B + 2 * G is 0 against 200.
    let red = single(rgb(0xC8_00_00));
    let blue = single(rgb(0x00_00_C8));
    wins(&side(&red, true), &side(&blue, true));
}

#[test]
fn of_equal_first_and_second_brightness_the_smaller_green_is_displayed() {
    // R + B + 2 * G and B + 2 * G are 200 for both; G is 0 against 100.
    let blue = single(rgb(0x00_00_C8));
    let green = single(rgb(0x00_64_00));
    wins(&side(&blue, true), &side(&green, true));
}

#[test]
fn of_two_identical_borders_the_first_is_displayed() {
    let first = edge(Some(BorderStylesMember::Triple), "12", rgb(0x12_34_56));
    let second = edge(Some(BorderStylesMember::Triple), "12", rgb(0x12_34_56));
    assert_eq!(
        conflict(&side(&first, true), &side(&second, true)),
        Winner::First
    );
    assert_eq!(
        conflict(&side(&second, false), &side(&first, false)),
        Winner::First
    );
    let automatic = single(auto());
    let black = single(rgb(0));
    assert_eq!(
        conflict(&side(&automatic, true), &side(&black, true)),
        Winner::First
    );
    assert_eq!(
        conflict(&side(&black, true), &side(&automatic, true)),
        Winner::First
    );
}

#[test]
fn the_width_takes_no_part() {
    let narrow = edge(Some(BorderStylesMember::Single), "4", rgb(0));
    let wide = edge(Some(BorderStylesMember::Single), "24", rgb(0));
    assert_eq!(
        conflict(&side(&narrow, true), &side(&wide, true)),
        Winner::First
    );
    assert_eq!(
        conflict(&side(&wide, true), &side(&narrow, true)),
        Winner::First
    );
}

#[test]
fn every_line_style_has_the_standards_border_number_and_its_count_of_lines() {
    use BorderStylesMember as Member;
    let styles = [
        (Member::Single, 1, 1),
        (Member::Thick, 2, 1),
        (Member::Double, 3, 2),
        (Member::Dotted, 4, 1),
        (Member::Dashed, 5, 1),
        (Member::DotDash, 6, 1),
        (Member::DotDotDash, 7, 1),
        (Member::Triple, 8, 3),
        (Member::ThinThickSmallGap, 9, 2),
        (Member::ThickThinSmallGap, 10, 2),
        (Member::ThinThickThinSmallGap, 11, 3),
        (Member::ThinThickMediumGap, 12, 2),
        (Member::ThickThinMediumGap, 13, 2),
        (Member::ThinThickThinMediumGap, 14, 3),
        (Member::ThinThickLargeGap, 15, 2),
        (Member::ThickThinLargeGap, 16, 2),
        (Member::ThinThickThinLargeGap, 17, 3),
        (Member::Wave, 18, 1),
        (Member::DoubleWave, 19, 2),
        (Member::DashSmallGap, 20, 1),
        (Member::DashDotStroked, 21, 1),
        (Member::ThreeDEmboss, 22, 3),
        (Member::ThreeDEngrave, 23, 3),
        (Member::Outset, 24, 2),
        (Member::Inset, 25, 2),
    ];
    for (member, number, lines) in styles {
        assert_eq!(counted(member), (Some(number), Some(lines)), "{member:?}");
    }
    for member in [Member::Nil, Member::None, Member::Apples, Member::Custom] {
        assert_eq!(counted(member), (None, None), "{member:?}");
    }
}

/// A run colour and an underline colour that state the same attributes.
fn run_and_underline(
    color_text: Option<&str>,
    theme: Option<&str>,
    tint_text: Option<&str>,
    shade_text: Option<&str>,
) -> [WordColor; 2] {
    let value = color_text.map(|text| ColorValue::from(text.to_owned()));
    let name = theme.map(|text| ThemeColor::from(text.to_owned()));
    let tint = tint_text.map(two_digits);
    let shade = shade_text.map(two_digits);
    let mut run = RunContentColor::default();
    run.val.clone_from(&value);
    run.theme_color.clone_from(&name);
    run.theme_tint.clone_from(&tint);
    run.theme_shade.clone_from(&shade);
    let mut underline = Underline::default();
    underline.color = value;
    underline.theme_color = name;
    underline.theme_tint = tint;
    underline.theme_shade = shade;
    [WordColor::from(&run), WordColor::from(&underline)]
}

#[test]
fn a_run_and_an_underline_colour_resolve_a_hexadecimal_value_and_auto() {
    let theme = theme_with_accent2("4F81BD");
    for found in run_and_underline(Some("FF0000"), None, None, None) {
        assert_eq!(found.resolve(&theme), Stated::Value(hex("FF0000")));
        assert_eq!(
            found.resolve(&theme),
            Stated::Value(HexColor::Rgb(Rgb::new(255, 0, 0)))
        );
    }
    for found in run_and_underline(Some("auto"), None, None, None) {
        assert_eq!(found.resolve(&theme), Stated::Value(HexColor::Automatic));
    }
}

#[test]
fn a_run_and_an_underline_tint_overrides_the_shade_beside_it() {
    let theme = theme_with_accent2("4F81BD");
    let both = run_and_underline(None, Some("accent2"), Some("99"), Some("BF"));
    let tint_only = run_and_underline(None, Some("accent2"), Some("99"), None);
    for (found, alone) in both.into_iter().zip(tint_only) {
        assert_eq!(
            found.theme,
            Stated::Value(Some(ThemeReference {
                change: Stated::Value(ThemeChange::Tint(0x99)),
                name: ThemeColorMember::Accent2,
            }))
        );
        // Section 17.3.4: 4F81BD under a tint of 99 is 95B3D7.
        assert_eq!(found.resolve(&theme), Stated::Value(hex("95B3D7")));
        assert_eq!(found.resolve(&theme), alone.resolve(&theme));
    }
}

#[test]
fn a_run_and_an_underline_shade_alone_shades_the_theme_colour() {
    let theme = theme_with_accent2("C0504D");
    for found in run_and_underline(Some("943634"), Some("accent2"), None, Some("BF")) {
        assert_eq!(
            found.theme,
            Stated::Value(Some(ThemeReference {
                change: Stated::Value(ThemeChange::Shade(0xBF)),
                name: ThemeColorMember::Accent2,
            }))
        );
        assert_eq!(found.resolve(&theme), Stated::Value(hex("953735")));
    }
}
