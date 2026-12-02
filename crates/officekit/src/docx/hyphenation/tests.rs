use officekit_markup::common_simple_types::{MeasurementInTwentiethsOfAPoint, OnOffValue};
use officekit_markup::wordprocessing::{
    AutomaticallyHyphenateDocumentContentsWhenDisplayed, DecimalNumberValue,
    DoNotHyphenateCapitalLetters, DocumentSettings, HyphenationZone,
    MaximumNumberOfConsecutivelyHyphenatedLines, ParagraphPropertiesPPrGeneral,
    SuppressHyphenationForParagraph,
};

use super::{Hyphenation, of, suppressed};

fn on_off(text: &str) -> OnOffValue {
    OnOffValue::from(text.to_owned())
}

/// Settings with `w:autoHyphenation` stating `value`.
fn automatic(value: Option<&str>) -> DocumentSettings {
    let mut flag = AutomaticallyHyphenateDocumentContentsWhenDisplayed::default();
    flag.val = value.map(on_off);
    let mut settings = DocumentSettings::default();
    settings.automatically_hyphenate_document_contents_when_displayed = Some(Box::new(flag));
    settings
}

fn with_zone(mut settings: DocumentSettings, text: &str) -> DocumentSettings {
    let mut zone = HyphenationZone::default();
    zone.val = Some(MeasurementInTwentiethsOfAPoint::from(text.to_owned()));
    settings.hyphenation_zone = Some(Box::new(zone));
    settings
}

fn with_limit(mut settings: DocumentSettings, text: &str) -> DocumentSettings {
    let mut limit = MaximumNumberOfConsecutivelyHyphenatedLines::default();
    limit.val = Some(DecimalNumberValue::from(text.to_owned()));
    settings.maximum_number_of_consecutively_hyphenated_lines = Some(Box::new(limit));
    settings
}

fn with_caps(mut settings: DocumentSettings, value: Option<&str>) -> DocumentSettings {
    let mut caps = DoNotHyphenateCapitalLetters::default();
    caps.val = value.map(on_off);
    settings.do_not_hyphenate_capital_letters = Some(Box::new(caps));
    settings
}

fn paragraph(value: Option<&str>) -> ParagraphPropertiesPPrGeneral {
    let mut flag = SuppressHyphenationForParagraph::default();
    flag.val = value.map(on_off);
    let mut properties = ParagraphPropertiesPPrGeneral::default();
    properties.suppress_hyphenation_for_paragraph = Some(Box::new(flag));
    properties
}

#[test]
fn no_settings_is_not_hyphenated() {
    assert_eq!(of(None), None);
    assert_eq!(of(Some(&DocumentSettings::default())), None);
}

#[test]
fn an_auto_hyphenation_stated_off_is_not_hyphenated() {
    for text in ["0", "false", "off"] {
        assert_eq!(of(Some(&automatic(Some(text)))), None);
    }
}

#[test]
fn an_auto_hyphenation_without_a_value_is_on_with_the_defaults() {
    let found = of(Some(&automatic(None))).unwrap();
    assert_eq!(found.zone, 360);
    assert_eq!(found.limit, None);
    assert!(found.capitals);
}

#[test]
fn every_setting_stated_is_read() {
    let settings = with_caps(
        with_limit(with_zone(automatic(Some("true")), "720"), "2"),
        Some("true"),
    );
    let found = of(Some(&settings)).unwrap();
    assert_eq!(found.zone, 720);
    assert_eq!(found.limit, Some(2));
    assert!(!found.capitals);
}

#[test]
fn a_limit_of_zero_is_no_limit() {
    let settings = with_limit(automatic(Some("1")), "0");
    assert_eq!(of(Some(&settings)).unwrap().limit, None);
}

#[test]
fn a_negative_or_unreadable_limit_is_no_limit() {
    for text in ["-3", "many"] {
        let settings = with_limit(automatic(Some("1")), text);
        assert_eq!(of(Some(&settings)).unwrap().limit, None);
    }
}

#[test]
fn an_unreadable_zone_is_the_default() {
    let settings = with_zone(automatic(Some("1")), "wide");
    assert_eq!(of(Some(&settings)).unwrap().zone, 360);
}

#[test]
fn do_not_hyphenate_caps_is_read_as_an_on_off() {
    let off = with_caps(automatic(Some("1")), Some("0"));
    assert!(of(Some(&off)).unwrap().capitals);
    let bare = with_caps(automatic(Some("1")), None);
    assert!(!of(Some(&bare)).unwrap().capitals);
}

#[test]
fn settings_without_auto_hyphenation_state_nothing_in_force() {
    let settings = with_limit(with_zone(DocumentSettings::default(), "720"), "2");
    assert_eq!(of(Some(&settings)), None);
}

#[test]
fn the_standard_example_zone_is_720_twentieths() {
    let settings = with_zone(automatic(Some("true")), "720");
    assert_eq!(
        of(Some(&settings)),
        Some(Hyphenation {
            capitals: true,
            limit: None,
            zone: 720
        })
    );
}

#[test]
fn a_paragraph_suppresses_hyphenation_when_the_flag_is_on() {
    assert!(suppressed(&paragraph(None)));
    assert!(suppressed(&paragraph(Some("1"))));
    assert!(suppressed(&paragraph(Some("true"))));
}

#[test]
fn a_paragraph_stated_off_or_silent_does_not_suppress() {
    assert!(!suppressed(&paragraph(Some("0"))));
    assert!(!suppressed(&ParagraphPropertiesPPrGeneral::default()));
}
