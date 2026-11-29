use officekit_markup::common_simple_types::{
    MeasurementInTwentiethsOfAPoint, MeasurementInTwentiethsOfAPointMember, OnOffValue,
};
use officekit_markup::math::{
    BreakBinaryOperators, BreakBinaryOperatorsMember, BreakOnBinaryOperators,
    BreakOnBinarySubtraction, Character, DefaultJustification, IntegralLimitLocations,
    InterEquationSpacing, IntraEquationSpacing, Justification as JustificationElement, LeftMargin,
    LimLoc, LimitLocation as LimitLocationValue, LimitLocationMember, MathFont, MathProperties,
    MathPropertiesContent, Nary, NaryLim, NaryPr, OfficeMathParagraph,
    OfficeMathParagraphProperties, PostParagraphSpacing, PreParagraphSpacing, RightMargin,
    SmallFraction, StBreakBinSub, StBreakBinSubMember, StChar, StJc, StJcMember,
    UseDisplayMathDefaults, WrapIndent, WrapRight,
};
use officekit_markup::wordprocessing::DocumentSettings;

use super::{
    BreakOnBinary, BreakOnSubtraction, Justification, LimitLocation, MathSettings, Wrap,
    justification, limit_location,
};

const INTEGRAL: &str = "\u{222B}";
const SUMMATION: &str = "\u{2211}";

/// An element a test leaves out, writes without `m:val`, or writes with one.
#[derive(Clone, Copy)]
enum Stated<T> {
    Absent,
    Bare,
    Value(T),
}

fn boxed<T>(edit: impl FnOnce(&mut T)) -> Box<T>
where
    T: Default,
{
    let mut element = T::default();
    edit(&mut element);
    Box::new(element)
}

fn settings_with(edit: impl FnOnce(&mut MathProperties)) -> DocumentSettings {
    let mut properties = MathProperties::default();
    edit(&mut properties);
    let mut settings = DocumentSettings::default();
    settings.math_properties = Some(Box::new(properties));
    settings
}

fn twips(value: i64) -> MeasurementInTwentiethsOfAPoint {
    MeasurementInTwentiethsOfAPoint::from(
        MeasurementInTwentiethsOfAPointMember::UnsignedDecimalNumberValue(value),
    )
}

fn nary(character: Stated<&str>, own: Stated<LimitLocationMember>) -> Nary {
    let mut properties = NaryPr::default();
    match character {
        Stated::Absent => {}
        Stated::Bare => properties.character = Some(boxed::<Character>(|_| {})),
        Stated::Value(text) => {
            properties.character = Some(boxed::<Character>(|element| {
                element.val = Some(StChar::from(text.to_owned()));
            }));
        }
    }
    match own {
        Stated::Absent => {}
        Stated::Bare => properties.lim_loc = Some(boxed::<LimLoc>(|_| {})),
        Stated::Value(member) => {
            properties.lim_loc = Some(boxed::<LimLoc>(|element| {
                element.val = Some(LimitLocationValue::from(member));
            }));
        }
    }
    let mut object = Nary::default();
    object.pr = Some(Box::new(properties));
    object
}

fn paragraph(own: Stated<StJcMember>) -> OfficeMathParagraph {
    let mut object = OfficeMathParagraph::default();
    let mut properties = OfficeMathParagraphProperties::default();
    match own {
        Stated::Absent => return object,
        Stated::Bare => properties.justification = Some(boxed::<JustificationElement>(|_| {})),
        Stated::Value(member) => {
            properties.justification = Some(boxed::<JustificationElement>(|element| {
                element.val = Some(StJc::from(member));
            }));
        }
    }
    object.properties = Some(Box::new(properties));
    object
}

fn defaults() -> MathSettings<'static> {
    MathSettings::of(None)
}

#[test]
fn a_document_with_no_settings_part_gives_every_default() {
    let found = defaults();
    assert_eq!(found.after, 0);
    assert_eq!(found.before, 0);
    assert_eq!(found.break_on_binary, BreakOnBinary::Before);
    assert_eq!(found.break_on_subtraction, BreakOnSubtraction::MinusMinus);
    assert!(found.display_defaults);
    assert_eq!(found.font, None);
    assert_eq!(found.integral_limits, LimitLocation::SubSup);
    assert_eq!(found.inter_equation, 0);
    assert_eq!(found.intra_equation, 0);
    assert_eq!(found.justification, Justification::CenterGroup);
    assert_eq!(found.left_margin, 0);
    assert_eq!(found.nary_limits, LimitLocation::UndOvr);
    assert_eq!(found.right_margin, 0);
    assert!(!found.small_fraction);
    assert_eq!(found.wrap, Wrap::Indent(1440));
}

#[test]
fn a_settings_part_with_no_math_properties_gives_every_default() {
    let settings = DocumentSettings::default();
    assert_eq!(MathSettings::of(Some(&settings)), defaults());
    let empty = settings_with(|_| {});
    assert_eq!(MathSettings::of(Some(&empty)), defaults());
}

#[test]
fn each_property_states_its_value() {
    let settings = settings_with(|properties| {
        properties.break_on_binary_operators = Some(boxed::<BreakOnBinaryOperators>(|element| {
            element.val = Some(BreakBinaryOperators::from(
                BreakBinaryOperatorsMember::Repeat,
            ));
        }));
        properties.break_on_binary_subtraction =
            Some(boxed::<BreakOnBinarySubtraction>(|element| {
                element.val = Some(StBreakBinSub::from(StBreakBinSubMember::PlusMinus));
            }));
        properties.default_justification = Some(boxed::<DefaultJustification>(|element| {
            element.val = Some(StJc::from(StJcMember::Right));
        }));
        properties.use_display_math_defaults = Some(boxed::<UseDisplayMathDefaults>(|element| {
            element.val = Some(OnOffValue::from(false));
        }));
        properties.inter_equation_spacing = Some(boxed::<InterEquationSpacing>(|element| {
            element.val = Some(twips(120));
        }));
        properties.intra_equation_spacing = Some(boxed::<IntraEquationSpacing>(|element| {
            element.val = Some(twips(240));
        }));
        properties.integral_limit_locations = Some(boxed::<IntegralLimitLocations>(|element| {
            element.val = Some(LimitLocationValue::from(LimitLocationMember::UndOvr));
        }));
        properties.nary_lim = Some(boxed::<NaryLim>(|element| {
            element.val = Some(LimitLocationValue::from(LimitLocationMember::SubSup));
        }));
        properties.left_margin = Some(boxed::<LeftMargin>(|element| {
            element.val = Some(twips(300));
        }));
        properties.right_margin = Some(boxed::<RightMargin>(|element| {
            element.val = Some(twips(400));
        }));
        properties.math_font = Some(boxed::<MathFont>(|element| {
            element.val = Some("Cambria Math".into());
        }));
        properties.pre_paragraph_spacing = Some(boxed::<PreParagraphSpacing>(|element| {
            element.val = Some(twips(60));
        }));
        properties.post_paragraph_spacing = Some(boxed::<PostParagraphSpacing>(|element| {
            element.val = Some(twips(80));
        }));
        properties.small_fraction = Some(boxed::<SmallFraction>(|element| {
            element.val = Some(OnOffValue::from(true));
        }));
        properties.content = Some(Box::new(MathPropertiesContent::WrapIndent(Box::new({
            let mut element = WrapIndent::default();
            element.val = Some(twips(720));
            element
        }))));
    });
    let found = MathSettings::of(Some(&settings));
    assert_eq!(found.break_on_binary, BreakOnBinary::Repeat);
    assert_eq!(found.break_on_subtraction, BreakOnSubtraction::PlusMinus);
    assert_eq!(found.justification, Justification::Right);
    assert!(!found.display_defaults);
    assert_eq!(found.inter_equation, 120);
    assert_eq!(found.intra_equation, 240);
    assert_eq!(found.integral_limits, LimitLocation::UndOvr);
    assert_eq!(found.nary_limits, LimitLocation::SubSup);
    assert_eq!(found.left_margin, 300);
    assert_eq!(found.right_margin, 400);
    assert_eq!(found.font, Some("Cambria Math"));
    assert_eq!(found.before, 60);
    assert_eq!(found.after, 80);
    assert!(found.small_fraction);
    assert_eq!(found.wrap, Wrap::Indent(720));
}

#[test]
fn each_other_value_of_an_enumerated_property_is_read() {
    let settings = settings_with(|properties| {
        properties.break_on_binary_operators = Some(boxed::<BreakOnBinaryOperators>(|element| {
            element.val = Some(BreakBinaryOperators::from(
                BreakBinaryOperatorsMember::After,
            ));
        }));
        properties.break_on_binary_subtraction =
            Some(boxed::<BreakOnBinarySubtraction>(|element| {
                element.val = Some(StBreakBinSub::from(StBreakBinSubMember::MinusPlus));
            }));
        properties.default_justification = Some(boxed::<DefaultJustification>(|element| {
            element.val = Some(StJc::from(StJcMember::Left));
        }));
    });
    let found = MathSettings::of(Some(&settings));
    assert_eq!(found.break_on_binary, BreakOnBinary::After);
    assert_eq!(found.break_on_subtraction, BreakOnSubtraction::MinusPlus);
    assert_eq!(found.justification, Justification::Left);
    let centered = settings_with(|properties| {
        properties.default_justification = Some(boxed::<DefaultJustification>(|element| {
            element.val = Some(StJc::from(StJcMember::Center));
        }));
    });
    assert_eq!(
        MathSettings::of(Some(&centered)).justification,
        Justification::Center
    );
}

#[test]
fn a_universal_measure_is_read_in_twentieths_of_a_point() {
    let settings = settings_with(|properties| {
        properties.left_margin = Some(boxed::<LeftMargin>(|element| {
            element.val = Some(MeasurementInTwentiethsOfAPoint::from("1in".to_owned()));
        }));
        properties.right_margin = Some(boxed::<RightMargin>(|element| {
            element.val = Some(MeasurementInTwentiethsOfAPoint::from("10pt".to_owned()));
        }));
    });
    let found = MathSettings::of(Some(&settings));
    assert_eq!(found.left_margin, 1440);
    assert_eq!(found.right_margin, 200);
}

#[test]
fn each_element_present_without_a_value_gives_the_value_its_section_states() {
    let settings = settings_with(|properties| {
        properties.break_on_binary_operators = Some(boxed::<BreakOnBinaryOperators>(|_| {}));
        properties.break_on_binary_subtraction = Some(boxed::<BreakOnBinarySubtraction>(|_| {}));
        properties.default_justification = Some(boxed::<DefaultJustification>(|_| {}));
        properties.use_display_math_defaults = Some(boxed::<UseDisplayMathDefaults>(|_| {}));
        properties.inter_equation_spacing = Some(boxed::<InterEquationSpacing>(|_| {}));
        properties.intra_equation_spacing = Some(boxed::<IntraEquationSpacing>(|_| {}));
        properties.integral_limit_locations = Some(boxed::<IntegralLimitLocations>(|_| {}));
        properties.nary_lim = Some(boxed::<NaryLim>(|_| {}));
        properties.left_margin = Some(boxed::<LeftMargin>(|_| {}));
        properties.right_margin = Some(boxed::<RightMargin>(|_| {}));
        properties.math_font = Some(boxed::<MathFont>(|_| {}));
        properties.pre_paragraph_spacing = Some(boxed::<PreParagraphSpacing>(|_| {}));
        properties.post_paragraph_spacing = Some(boxed::<PostParagraphSpacing>(|_| {}));
        properties.small_fraction = Some(boxed::<SmallFraction>(|_| {}));
    });
    let found = MathSettings::of(Some(&settings));
    assert_eq!(found.break_on_binary, BreakOnBinary::Before);
    assert_eq!(found.break_on_subtraction, BreakOnSubtraction::MinusMinus);
    assert_eq!(found.justification, Justification::CenterGroup);
    assert!(found.display_defaults);
    assert_eq!(found.inter_equation, 0);
    assert_eq!(found.intra_equation, 0);
    assert_eq!(found.integral_limits, LimitLocation::SubSup);
    assert_eq!(found.nary_limits, LimitLocation::UndOvr);
    assert_eq!(found.left_margin, 1440);
    assert_eq!(found.right_margin, 1440);
    assert_eq!(found.font, None);
    assert_eq!(found.before, 0);
    assert_eq!(found.after, 0);
    assert!(found.small_fraction);
    assert_eq!(found.wrap, Wrap::Indent(1440));
}

#[test]
fn a_wrap_indent_without_a_value_is_an_inch() {
    let settings = settings_with(|properties| {
        properties.content = Some(Box::new(MathPropertiesContent::WrapIndent(Box::default())));
    });
    assert_eq!(MathSettings::of(Some(&settings)).wrap, Wrap::Indent(1440));
}

#[test]
fn a_wrap_right_is_right_aligned_with_no_indent() {
    let bare = settings_with(|properties| {
        properties.content = Some(Box::new(MathPropertiesContent::WrapRight(Box::default())));
    });
    assert_eq!(MathSettings::of(Some(&bare)).wrap, Wrap::Right);
    let on = settings_with(|properties| {
        properties.content = Some(Box::new(MathPropertiesContent::WrapRight(Box::new({
            let mut element = WrapRight::default();
            element.val = Some(OnOffValue::from(true));
            element
        }))));
    });
    assert_eq!(MathSettings::of(Some(&on)).wrap, Wrap::Right);
    let off = settings_with(|properties| {
        properties.content = Some(Box::new(MathPropertiesContent::WrapRight(Box::new({
            let mut element = WrapRight::default();
            element.val = Some(OnOffValue::from(false));
            element
        }))));
    });
    assert_eq!(MathSettings::of(Some(&off)).wrap, Wrap::Indent(1440));
}

#[test]
fn a_flag_stated_false_is_off() {
    let settings = settings_with(|properties| {
        properties.small_fraction = Some(boxed::<SmallFraction>(|element| {
            element.val = Some(OnOffValue::from(false));
        }));
        properties.use_display_math_defaults = Some(boxed::<UseDisplayMathDefaults>(|element| {
            element.val = Some(OnOffValue::from(true));
        }));
    });
    let found = MathSettings::of(Some(&settings));
    assert!(!found.small_fraction);
    assert!(found.display_defaults);
}

#[test]
fn a_paragraphs_own_justification_is_over_the_documents() {
    let mut settings = defaults();
    settings.justification = Justification::Right;
    assert_eq!(
        justification(&paragraph(Stated::Value(StJcMember::Left)), &settings),
        Justification::Left
    );
    assert_eq!(
        justification(&paragraph(Stated::Value(StJcMember::Center)), &settings),
        Justification::Center
    );
}

#[test]
fn a_paragraph_that_states_none_takes_the_documents() {
    let mut settings = defaults();
    settings.justification = Justification::Right;
    assert_eq!(
        justification(&paragraph(Stated::Absent), &settings),
        Justification::Right
    );
    let mut empty = OfficeMathParagraph::default();
    empty.properties = Some(Box::default());
    assert_eq!(justification(&empty, &settings), Justification::Right);
}

#[test]
fn a_paragraphs_jc_without_a_value_is_center_group() {
    let mut settings = defaults();
    settings.justification = Justification::Right;
    assert_eq!(
        justification(&paragraph(Stated::Bare), &settings),
        Justification::CenterGroup
    );
}

#[test]
fn an_integral_with_no_limit_location_takes_the_integral_default() {
    let mut settings = defaults();
    settings.integral_limits = LimitLocation::UndOvr;
    settings.nary_limits = LimitLocation::SubSup;
    assert_eq!(
        limit_location(&nary(Stated::Value(INTEGRAL), Stated::Absent), &settings),
        LimitLocation::UndOvr
    );
    assert_eq!(
        limit_location(&Nary::default(), &settings),
        LimitLocation::UndOvr
    );
    assert_eq!(
        limit_location(&nary(Stated::Absent, Stated::Absent), &settings),
        LimitLocation::UndOvr
    );
}

#[test]
fn every_integral_sign_takes_the_integral_default() {
    let mut settings = defaults();
    settings.integral_limits = LimitLocation::UndOvr;
    settings.nary_limits = LimitLocation::SubSup;
    for sign in ('\u{222B}'..='\u{2233}').chain('\u{2A0B}'..='\u{2A1C}') {
        let text = sign.to_string();
        assert_eq!(
            limit_location(&nary(Stated::Value(&text), Stated::Absent), &settings),
            LimitLocation::UndOvr,
            "{sign:?}"
        );
    }
    for other in [
        '\u{222A}', '\u{2234}', '\u{2A0A}', '\u{2A1D}', '\u{2320}', '\u{2211}',
    ] {
        let text = other.to_string();
        assert_eq!(
            limit_location(&nary(Stated::Value(&text), Stated::Absent), &settings),
            LimitLocation::SubSup,
            "{other:?}"
        );
    }
}

#[test]
fn a_sum_takes_the_nary_default() {
    let mut settings = defaults();
    settings.integral_limits = LimitLocation::UndOvr;
    settings.nary_limits = LimitLocation::SubSup;
    assert_eq!(
        limit_location(&nary(Stated::Value(SUMMATION), Stated::Absent), &settings),
        LimitLocation::SubSup
    );
}

#[test]
fn a_character_with_no_value_or_an_empty_one_is_no_integral() {
    let mut settings = defaults();
    settings.integral_limits = LimitLocation::UndOvr;
    settings.nary_limits = LimitLocation::SubSup;
    assert_eq!(
        limit_location(&nary(Stated::Bare, Stated::Absent), &settings),
        LimitLocation::SubSup
    );
    assert_eq!(
        limit_location(&nary(Stated::Value(""), Stated::Absent), &settings),
        LimitLocation::SubSup
    );
}

#[test]
fn an_objects_own_limit_location_is_over_both_defaults() {
    let mut settings = defaults();
    settings.integral_limits = LimitLocation::SubSup;
    settings.nary_limits = LimitLocation::SubSup;
    assert_eq!(
        limit_location(
            &nary(
                Stated::Value(INTEGRAL),
                Stated::Value(LimitLocationMember::UndOvr)
            ),
            &settings
        ),
        LimitLocation::UndOvr
    );
    settings.nary_limits = LimitLocation::UndOvr;
    assert_eq!(
        limit_location(
            &nary(
                Stated::Value(SUMMATION),
                Stated::Value(LimitLocationMember::SubSup)
            ),
            &settings
        ),
        LimitLocation::SubSup
    );
}

#[test]
fn an_objects_limit_location_without_a_value_is_under_over() {
    let mut settings = defaults();
    settings.integral_limits = LimitLocation::SubSup;
    assert_eq!(
        limit_location(&nary(Stated::Value(INTEGRAL), Stated::Bare), &settings),
        LimitLocation::UndOvr
    );
}
