use alloc::boxed::Box;
use officekit_markup::common_simple_types::{
    HorizontalAlignmentLocation, MeasurementInTwentiethsOfAPoint, OnOffValue,
    VerticalAlignmentLocation,
};
use officekit_markup::wordprocessing::{
    DecimalNumberValue, HeightRule as StatedHeightRule, HorizontalAnchorLocation,
    SignedMeasurementInTwentiethsOfPoint, TextFrameDropCapLocation, TextFrameProperties,
    TextWrappingAroundTextFrameType, VerticalAnchorLocation,
};

use super::{DropCapKind, FloatingAlignment, FloatingAnchor, FloatingPosition, FrameWrap};
use super::{HeightRule, of, same_frame};

fn spelled<T>(make: fn(Box<str>) -> T, text: &str) -> T {
    make(Box::from(text))
}

fn twips(text: &str) -> MeasurementInTwentiethsOfAPoint {
    spelled(MeasurementInTwentiethsOfAPoint::Spelled, text)
}

fn signed(text: &str) -> SignedMeasurementInTwentiethsOfPoint {
    spelled(SignedMeasurementInTwentiethsOfPoint::Spelled, text)
}

fn example_one() -> TextFrameProperties {
    let mut stated = TextFrameProperties::default();
    stated.w = Some(twips("2191"));
    stated.h = Some(twips("811"));
    stated.h_rule = Some(spelled(StatedHeightRule::Spelled, "exact"));
    stated.h_space = Some(twips("180"));
    stated.wrap = Some(spelled(TextWrappingAroundTextFrameType::Spelled, "around"));
    stated.v_anchor = Some(spelled(VerticalAnchorLocation::Spelled, "text"));
    stated.h_anchor = Some(spelled(HorizontalAnchorLocation::Spelled, "page"));
    stated.x = Some(signed("1921"));
    stated
}

#[test]
fn nothing_stated_gives_every_default() {
    let frame = of(&TextFrameProperties::default());
    assert_eq!(frame.across().anchor(), FloatingAnchor::Page);
    assert_eq!(frame.across().position(), FloatingPosition::Offset(0));
    assert_eq!(frame.down().anchor(), FloatingAnchor::Page);
    assert_eq!(frame.down().position(), FloatingPosition::Offset(0));
    assert_eq!(frame.width(), None);
    assert_eq!(frame.height(), 0);
    assert_eq!(frame.rule(), HeightRule::Auto);
    assert_eq!(frame.spaces(), (0, 0));
    assert_eq!(frame.wrap(), FrameWrap::Around);
    assert_eq!(frame.drop(), None);
}

#[test]
fn the_sections_example_reads_as_stated() {
    let frame = of(&example_one());
    assert_eq!(frame.width(), Some(2191));
    assert_eq!(frame.height(), 811);
    assert_eq!(frame.rule(), HeightRule::Exact);
    assert_eq!(frame.spaces(), (180, 0));
    assert_eq!(frame.wrap(), FrameWrap::Around);
    assert_eq!(frame.down().anchor(), FloatingAnchor::Text);
    assert_eq!(frame.across().anchor(), FloatingAnchor::Page);
    assert_eq!(frame.across().position(), FloatingPosition::Offset(1921));
}

#[test]
fn anchors_read_each_member() {
    let mut stated = TextFrameProperties::default();
    stated.h_anchor = Some(spelled(HorizontalAnchorLocation::Spelled, "margin"));
    stated.v_anchor = Some(spelled(VerticalAnchorLocation::Spelled, "margin"));
    let frame = of(&stated);
    assert_eq!(frame.across().anchor(), FloatingAnchor::Margin);
    assert_eq!(frame.down().anchor(), FloatingAnchor::Margin);
    stated.h_anchor = Some(spelled(HorizontalAnchorLocation::Spelled, "text"));
    assert_eq!(of(&stated).across().anchor(), FloatingAnchor::Text);
}

#[test]
fn a_value_outside_the_list_reads_as_omitted() {
    let mut stated = TextFrameProperties::default();
    stated.h_anchor = Some(spelled(HorizontalAnchorLocation::Spelled, "column"));
    stated.v_anchor = Some(spelled(VerticalAnchorLocation::Spelled, "column"));
    stated.h_rule = Some(spelled(StatedHeightRule::Spelled, "tall"));
    stated.h = Some(twips("500"));
    stated.wrap = Some(spelled(TextWrappingAroundTextFrameType::Spelled, "beside"));
    stated.drop_cap = Some(spelled(TextFrameDropCapLocation::Spelled, "big"));
    stated.x_align = Some(spelled(HorizontalAlignmentLocation::Spelled, "middle"));
    stated.x = Some(signed("70"));
    stated.w = Some(twips("wide"));
    let frame = of(&stated);
    assert_eq!(frame.across().anchor(), FloatingAnchor::Page);
    assert_eq!(frame.down().anchor(), FloatingAnchor::Page);
    assert_eq!(frame.rule(), HeightRule::Auto);
    assert_eq!(frame.height(), 0);
    assert_eq!(frame.wrap(), FrameWrap::Around);
    assert_eq!(frame.drop(), None);
    assert_eq!(frame.across().position(), FloatingPosition::Offset(70));
    assert_eq!(frame.width(), None);
}

#[test]
fn x_align_supersedes_x_and_x_stands_without_it() {
    let mut stated = TextFrameProperties::default();
    stated.x = Some(signed("-300"));
    assert_eq!(
        of(&stated).across().position(),
        FloatingPosition::Offset(-300)
    );
    stated.x_align = Some(spelled(HorizontalAlignmentLocation::Spelled, "right"));
    assert_eq!(
        of(&stated).across().position(),
        FloatingPosition::Alignment(FloatingAlignment::End)
    );
}

#[test]
fn y_align_supersedes_y_and_y_stands_without_it() {
    let mut stated = TextFrameProperties::default();
    stated.y = Some(signed("73"));
    assert_eq!(of(&stated).down().position(), FloatingPosition::Offset(73));
    stated.y_align = Some(spelled(VerticalAlignmentLocation::Spelled, "bottom"));
    assert_eq!(
        of(&stated).down().position(),
        FloatingPosition::Alignment(FloatingAlignment::End)
    );
    stated.v_anchor = Some(spelled(VerticalAnchorLocation::Spelled, "margin"));
    stated.y_align = Some(spelled(VerticalAlignmentLocation::Spelled, "inline"));
    assert_eq!(
        of(&stated).down().position(),
        FloatingPosition::Alignment(FloatingAlignment::Inline)
    );
}

#[test]
fn y_align_is_ignored_when_the_anchor_is_text() {
    let mut stated = TextFrameProperties::default();
    stated.v_anchor = Some(spelled(VerticalAnchorLocation::Spelled, "text"));
    stated.y = Some(signed("400"));
    stated.y_align = Some(spelled(VerticalAlignmentLocation::Spelled, "center"));
    assert_eq!(of(&stated).down().position(), FloatingPosition::Offset(400));
}

fn rule_and_height(rule: Option<&str>, height: Option<&str>) -> (HeightRule, u32) {
    let mut stated = TextFrameProperties::default();
    stated.h = height.map(twips);
    stated.h_rule = rule.map(|text| spelled(StatedHeightRule::Spelled, text));
    let frame = of(&stated);
    (frame.rule(), frame.height())
}

#[test]
fn each_height_rule_reads_and_auto_ignores_the_height() {
    assert_eq!(rule_and_height(None, Some("2189")), (HeightRule::Auto, 0));
    assert_eq!(
        rule_and_height(Some("auto"), Some("2189")),
        (HeightRule::Auto, 0)
    );
    assert_eq!(
        rule_and_height(Some("atLeast"), Some("2189")),
        (HeightRule::AtLeast, 2189)
    );
    assert_eq!(
        rule_and_height(Some("exact"), Some("2189")),
        (HeightRule::Exact, 2189)
    );
    assert_eq!(rule_and_height(Some("exact"), None), (HeightRule::Exact, 0));
}

#[test]
fn each_wrap_reads_and_only_around_counts_the_horizontal_space() {
    let mut stated = TextFrameProperties::default();
    stated.h_space = Some(twips("187"));
    stated.v_space = Some(twips("40"));
    assert_eq!(of(&stated).spaces(), (187, 40));
    let cases = [
        ("around", FrameWrap::Around, 187),
        ("auto", FrameWrap::Auto, 0),
        ("none", FrameWrap::None, 0),
        ("notBeside", FrameWrap::NotBeside, 0),
        ("through", FrameWrap::Through, 0),
        ("tight", FrameWrap::Tight, 0),
    ];
    for (text, wrap, across) in cases {
        stated.wrap = Some(spelled(TextWrappingAroundTextFrameType::Spelled, text));
        let frame = of(&stated);
        assert_eq!(frame.wrap(), wrap, "{text}");
        assert_eq!(frame.spaces(), (across, 40), "{text}");
    }
}

fn drop_cap(kind: &str, lines: Option<&str>) -> Option<(DropCapKind, u32)> {
    let mut stated = TextFrameProperties::default();
    stated.drop_cap = Some(spelled(TextFrameDropCapLocation::Spelled, kind));
    stated.lines = lines.map(|text| DecimalNumberValue::from(text.to_owned()));
    of(&stated).drop().map(|cap| (cap.kind(), cap.lines()))
}

#[test]
fn a_drop_cap_keeps_its_kind_and_lines() {
    assert_eq!(drop_cap("drop", Some("3")), Some((DropCapKind::Drop, 3)));
    assert_eq!(drop_cap("margin", None), Some((DropCapKind::Margin, 1)));
    assert_eq!(
        drop_cap("margin", Some("0")),
        Some((DropCapKind::Margin, 1))
    );
    assert_eq!(drop_cap("none", Some("3")), None);
}

#[test]
fn lines_without_a_drop_cap_are_ignored() {
    let mut stated = TextFrameProperties::default();
    stated.lines = Some(DecimalNumberValue::from("3".to_owned()));
    assert_eq!(of(&stated).drop(), None);
}

#[test]
fn adjacent_paragraphs_with_equal_properties_share_a_frame() {
    assert!(same_frame(&example_one(), &example_one()));
}

#[test]
fn a_differing_height_makes_another_frame() {
    let mut second = example_one();
    second.h = Some(twips("810"));
    assert!(!same_frame(&example_one(), &second));
}

#[test]
fn properties_that_read_equal_share_a_frame() {
    let mut second = TextFrameProperties::default();
    second.h_anchor = Some(spelled(HorizontalAnchorLocation::Spelled, "page"));
    second.x = Some(signed("0"));
    second.h = Some(twips("99"));
    assert!(same_frame(&TextFrameProperties::default(), &second));
}

#[test]
fn anchor_lock_tells_frames_apart() {
    let mut second = TextFrameProperties::default();
    second.anchor_lock = Some(OnOffValue::from("1".to_owned()));
    assert!(!same_frame(&TextFrameProperties::default(), &second));
    let mut off = TextFrameProperties::default();
    off.anchor_lock = Some(OnOffValue::from("0".to_owned()));
    assert!(same_frame(&TextFrameProperties::default(), &off));
}
