//! The math properties of a document (ECMA-376 Part 1, section 22.1.2.62 and the sections of each
//! property): what is in force, with the standard's value for what the settings leave out.
//!
//! Lengths are in twentieths of a point, as the file writes them. Nothing here lays out or
//! measures.

#[cfg(test)]
mod tests;

use core::ops::RangeInclusive;

use officekit_markup::Spelling as _;
use officekit_markup::common_simple_types::{
    MeasurementInTwentiethsOfAPoint, MeasurementInTwentiethsOfAPointMember, OnOffValue,
};
use officekit_markup::math::{
    BreakBinaryOperatorsMember, LimitLocation as LimitLocationValue, LimitLocationMember,
    MathPropertiesContent, Nary, OfficeMathParagraph, StBreakBinSubMember, StJc, StJcMember,
};
use officekit_markup::wordprocessing::DocumentSettings;
use officekit_xml::conformance::ConformanceClass;

use super::lines::universal_twentieths;

/// The indent of a wrapped line, and the margin of `m:lMargin` and `m:rMargin`, when the element
/// is present without `m:val`: 1440 twentieths of a point, an inch.
const BARE_LENGTH: u64 = 1440;

/// The characters of the Unicode 18.0 data that are integral signs: the integrals of the
/// Mathematical Operators block, U+222B to U+2233 (integral, double, triple, contour, surface,
/// volume, clockwise and the two clockwise contour integrals), and those of the Supplemental
/// Mathematical Operators block, U+2A0B to U+2A1C (summation with integral through integral with
/// underbar). The pieces of a tall integral, U+2320, U+2321 and U+23AE, are not signs of an
/// operator.
const INTEGRAL_SIGNS: [RangeInclusive<char>; 2] =
    ['\u{222B}'..='\u{2233}', '\u{2A0B}'..='\u{2A1C}'];

/// Where the line breaks on a binary operator (`m:brkBin`, section 22.1.2.16).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum BreakOnBinary {
    /// The operator ends the line and repeats at the start of the next.
    After,
    /// The operator starts the wrapped line.
    Before,
    /// The operator is on both lines.
    Repeat,
}

/// How a subtraction operator is treated at a break when the break repeats binary operators
/// (`m:brkBinSub`, section 22.1.2.17).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum BreakOnSubtraction {
    /// `--`: a minus before the break and a minus after it.
    MinusMinus,
    /// `-+`: a minus before the break and a plus after it.
    MinusPlus,
    /// `+-`: a plus before the break and a minus after it.
    PlusMinus,
}

/// The justification of display math (`m:defJc`, `m:jc`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Justification {
    /// Centered.
    Center,
    /// Left aligned within a block that is centered with respect to the column margins.
    CenterGroup,
    /// Left justified.
    Left,
    /// Right justified.
    Right,
}

/// The place of an n-ary operator's limits (`m:intLim`, `m:naryLim`, `m:limLoc`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum LimitLocation {
    /// `subSup`: limits placed to the side of the base.
    SubSup,
    /// `undOvr`: limits directly above and below the base.
    UndOvr,
}

/// What a wrapped line of an equation does (`m:wrapIndent` or `m:wrapRight`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Wrap {
    /// The wrapped line is indented from the left margin by this many twentieths of a point.
    Indent(u64),
    /// The wrapped line is right aligned.
    Right,
}

/// Every property of `m:mathPr`, with the standard's value for each one the file leaves out.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct MathSettings<'settings> {
    /// `m:postSp` (section 22.1.2.85), in twentieths of a point: "the spacing after a math
    /// paragraph, in twips. If this element is omitted, no spacing is applied after the
    /// paragraph". Present without `m:val`, the section states nothing, and this is 0.
    pub after: u64,
    /// `m:preSp` (section 22.1.2.86), in twentieths of a point: "the spacing before a math
    /// paragraph, in twips. If this element is omitted, no spacing is applied". Present without
    /// `m:val`, the section states nothing, and this is 0.
    pub before: u64,
    /// `m:brkBin` (section 22.1.2.16): "If this element is omitted, the line break occurs before
    /// the binary operator ... Whether the element is absent or present without the val
    /// attribute, the default of the val attribute is before".
    pub break_on_binary: BreakOnBinary,
    /// `m:brkBinSub` (section 22.1.2.17): "how the subtraction operator is treated ... when brkBin
    /// is set to repeat. If this element is omitted, the subtraction operator is repeated before
    /// and after the break. Whether the element is absent or present without the val attribute,
    /// the default of the val attribute is --".
    pub break_on_subtraction: BreakOnSubtraction,
    /// `m:dispDef` (section 22.1.2.30): "When omitted, this element is set to 1 or true and
    /// special math settings are applied. Whether the element is absent or present without the
    /// val attribute, the default of the val attribute is 1".
    ///
    /// The section calls the element the document-level property "to overwrite paragraph settings
    /// for mathematical text". When it is false, the paragraph's own justification and indents
    /// apply in place of the math settings, and a caller ignores `justification`, `left_margin`,
    /// `right_margin` and `wrap`.
    pub display_defaults: bool,
    /// `m:mathFont` (section 22.1.2.61): "the default math font to be used in the document. If
    /// this element is omitted, font substitution (§17.8.2) should be used". `None` when the
    /// element is absent or has no `m:val`.
    pub font: Option<&'settings str>,
    /// `m:intLim` (section 22.1.2.49): "When this element is omitted, the default placement of
    /// integral limits is subSup (that is, the location of subscripts and superscripts, or just
    /// to the right of the base or operator). Whether the element is absent or present without
    /// the val attribute, the default of the val attribute is subSup". The values are `subSup`,
    /// limits to the side of the base, and `undOvr`, directly above and below the base.
    pub integral_limits: LimitLocation,
    /// `m:interSp` (section 22.1.2.48), in twentieths of a point: "spacing between equations,
    /// expressions, or other instances of mathematical text within a display math paragraph".
    /// The section states no default; absent, or present without `m:val`, this is 0.
    pub inter_equation: u64,
    /// `m:intraSp` (section 22.1.2.50), in twentieths of a point: "the spacing between adjacent
    /// display math paragraphs, in twips. If this element is omitted, no spacing is applied
    /// between adjacent math paragraphs". Present without `m:val`, the section states nothing,
    /// and this is 0.
    pub intra_equation: u64,
    /// `m:defJc` (section 22.1.2.25): "If this element is omitted, the default justification is
    /// centerGroup. Whether the element is absent or present without the val attribute, the
    /// default of the val attribute is centerGroup".
    pub justification: Justification,
    /// `m:lMargin` (section 22.1.2.59), in twentieths of a point: "the left margin for math, in
    /// twips. If this element is omitted, no left margin is used ... When the element is present
    /// and the val attribute is absent, the default of the val attribute is 1440 (or 1 inch)".
    pub left_margin: u64,
    /// `m:naryLim` (section 22.1.2.71): "When this element is omitted, the default placement of
    /// n-ary limits is undOvr (that is, the location of lower and upper limits). Whether the
    /// element is absent or present without the val attribute, the default of the val attribute
    /// is undOvr". It holds the n-ary operators other than integrals, "since integrals are most
    /// often written as subSup and other n-ary operators are most often written as undOvr".
    pub nary_limits: LimitLocation,
    /// `m:rMargin` (section 22.1.2.90), in twentieths of a point: "the right margin for math, in
    /// twips. If this element is omitted, no right margin is used ... When the element is present
    /// and the val attribute is absent, the default of the val attribute is 1440 (or 1 inch)".
    pub right_margin: u64,
    /// `m:smallFrac` (section 22.1.2.98): "When the element is absent, the default value of the
    /// option is 0 ... When the element is present and the val attribute is absent, the default
    /// of the val attribute is 1".
    pub small_fraction: bool,
    /// `m:wrapIndent` or `m:wrapRight`, a choice (sections 22.1.2.120 and 22.1.2.121): "The
    /// default indent is 1" ... In other words, whether the element is absent or present without
    /// the val attribute, the default of the val attribute is 1440 twips (or 1 inch)", or right
    /// aligned. `m:wrapRight` with a false value, "the default value of the option is 0 meaning
    /// that this option is not applied", is the default indent. With neither element, the
    /// default indent.
    pub wrap: Wrap,
}

impl<'settings> MathSettings<'settings> {
    /// The math properties of `settings`; the standard's defaults for a document with none.
    #[must_use = "this only returns the value"]
    pub fn of(settings: Option<&'settings DocumentSettings>) -> Self {
        let mut found = Self::standard();
        let Some(properties) = settings.and_then(|part| part.math_properties.as_deref()) else {
            return found;
        };
        if let Some(element) = properties.break_on_binary_operators.as_deref() {
            found.break_on_binary = element
                .val
                .as_ref()
                .and_then(|value| value.value().ok())
                .map_or(BreakOnBinary::Before, break_on_binary);
        }
        if let Some(element) = properties.break_on_binary_subtraction.as_deref() {
            found.break_on_subtraction = element
                .val
                .as_ref()
                .and_then(|value| value.value().ok())
                .map_or(BreakOnSubtraction::MinusMinus, break_on_subtraction);
        }
        if let Some(element) = properties.default_justification.as_deref() {
            found.justification = justification_of(element.val.as_ref());
        }
        if let Some(element) = properties.use_display_math_defaults.as_deref() {
            found.display_defaults = flag(element.val.as_ref(), true);
        }
        found.inter_equation = properties
            .inter_equation_spacing
            .as_deref()
            .map_or(0, |element| length(element.val.as_ref(), 0));
        found.intra_equation = properties
            .intra_equation_spacing
            .as_deref()
            .map_or(0, |element| length(element.val.as_ref(), 0));
        if let Some(element) = properties.integral_limit_locations.as_deref() {
            found.integral_limits = limits_of(element.val.as_ref(), LimitLocation::SubSup);
        }
        if let Some(element) = properties.nary_lim.as_deref() {
            found.nary_limits = limits_of(element.val.as_ref(), LimitLocation::UndOvr);
        }
        found.left_margin = properties
            .left_margin
            .as_deref()
            .map_or(0, |element| length(element.val.as_ref(), BARE_LENGTH));
        found.right_margin = properties
            .right_margin
            .as_deref()
            .map_or(0, |element| length(element.val.as_ref(), BARE_LENGTH));
        found.font = properties
            .math_font
            .as_deref()
            .and_then(|element| element.val.as_deref());
        found.before = properties
            .pre_paragraph_spacing
            .as_deref()
            .map_or(0, |element| length(element.val.as_ref(), 0));
        found.after = properties
            .post_paragraph_spacing
            .as_deref()
            .map_or(0, |element| length(element.val.as_ref(), 0));
        if let Some(element) = properties.small_fraction.as_deref() {
            found.small_fraction = flag(element.val.as_ref(), true);
        }
        found.wrap = wrap_of(properties.content.as_deref());
        found
    }

    /// Every property at the value the standard gives when the file states none.
    const fn standard() -> Self {
        Self {
            after: 0,
            before: 0,
            break_on_binary: BreakOnBinary::Before,
            break_on_subtraction: BreakOnSubtraction::MinusMinus,
            display_defaults: true,
            font: None,
            integral_limits: LimitLocation::SubSup,
            inter_equation: 0,
            intra_equation: 0,
            justification: Justification::CenterGroup,
            left_margin: 0,
            nary_limits: LimitLocation::UndOvr,
            right_margin: 0,
            small_fraction: false,
            wrap: Wrap::Indent(BARE_LENGTH),
        }
    }
}

/// The justification of a paragraph of equations: its own `m:oMathParaPr` `m:jc` when it states
/// one (section 22.1.2.79), else the document's `m:defJc`. An `m:jc` without `m:val` is
/// `centerGroup` (section 22.1.2.51).
///
/// When `settings.display_defaults` is false, the paragraph's own justification and indents apply
/// in place of the math settings: a caller ignores `settings.justification`, `left_margin`,
/// `right_margin` and `wrap`.
#[must_use = "this only returns the value"]
pub fn justification(
    paragraph: &OfficeMathParagraph,
    settings: &MathSettings<'_>,
) -> Justification {
    paragraph
        .properties
        .as_deref()
        .and_then(|properties| properties.justification.as_deref())
        .map_or(settings.justification, |element| {
            justification_of(element.val.as_ref())
        })
}

/// The place of the limits of an n-ary operator.
///
/// Its own `m:limLoc` (section 22.1.2.53) when its properties state one, else `settings.integral_limits` when its character is an integral sign
/// and `settings.nary_limits` when it is another. The character is `m:chr`: an integral when
/// absent (section 22.1.2.20), and no character, so not an integral, when present without
/// `m:val` or with an empty one. An `m:limLoc` without `m:val` is `undOvr`.
#[must_use = "this only returns the value"]
pub fn limit_location(nary: &Nary, settings: &MathSettings<'_>) -> LimitLocation {
    let own = nary.pr.as_deref();
    if let Some(element) = own.and_then(|stated| stated.lim_loc.as_deref()) {
        return limits_of(element.val.as_ref(), LimitLocation::UndOvr);
    }
    let integral = own
        .and_then(|stated| stated.character.as_deref())
        .is_none_or(|element| {
            element
                .val
                .as_ref()
                .and_then(|text| text.value().ok())
                .is_some_and(is_integral_sign)
        });
    if integral {
        settings.integral_limits
    } else {
        settings.nary_limits
    }
}

fn is_integral_sign(text: &str) -> bool {
    let mut characters = text.chars();
    match (characters.next(), characters.next()) {
        (Some(sign), None) => INTEGRAL_SIGNS.iter().any(|range| range.contains(&sign)),
        _ => false,
    }
}

const fn break_on_binary(member: BreakBinaryOperatorsMember) -> BreakOnBinary {
    match member {
        BreakBinaryOperatorsMember::After => BreakOnBinary::After,
        BreakBinaryOperatorsMember::Repeat => BreakOnBinary::Repeat,
        BreakBinaryOperatorsMember::Before | _ => BreakOnBinary::Before,
    }
}

const fn break_on_subtraction(member: StBreakBinSubMember) -> BreakOnSubtraction {
    match member {
        StBreakBinSubMember::MinusPlus => BreakOnSubtraction::MinusPlus,
        StBreakBinSubMember::PlusMinus => BreakOnSubtraction::PlusMinus,
        StBreakBinSubMember::MinusMinus | _ => BreakOnSubtraction::MinusMinus,
    }
}

fn justification_of(stated: Option<&StJc>) -> Justification {
    match stated.and_then(|found| found.value().ok()) {
        Some(StJcMember::Center) => Justification::Center,
        Some(StJcMember::Left) => Justification::Left,
        Some(StJcMember::Right) => Justification::Right,
        _ => Justification::CenterGroup,
    }
}

fn limits_of(stated: Option<&LimitLocationValue>, bare: LimitLocation) -> LimitLocation {
    match stated.and_then(|found| found.value().ok()) {
        Some(LimitLocationMember::SubSup) => LimitLocation::SubSup,
        Some(LimitLocationMember::UndOvr) => LimitLocation::UndOvr,
        _ => bare,
    }
}

fn flag(stated: Option<&OnOffValue>, bare: bool) -> bool {
    stated.and_then(|found| found.value().ok()).unwrap_or(bare)
}

fn length(value: Option<&MeasurementInTwentiethsOfAPoint>, bare: u64) -> u64 {
    value.and_then(twentieths).unwrap_or(bare)
}

fn wrap_of(content: Option<&MathPropertiesContent>) -> Wrap {
    match content {
        Some(MathPropertiesContent::WrapIndent(element)) => {
            Wrap::Indent(length(element.val.as_ref(), BARE_LENGTH))
        }
        Some(MathPropertiesContent::WrapRight(element)) if flag(element.val.as_ref(), true) => {
            Wrap::Right
        }
        _ => Wrap::Indent(BARE_LENGTH),
    }
}

/// An `ST_TwipsMeasure` in twentieths of a point; `None` for a text that is no value.
fn twentieths(measure: &MeasurementInTwentiethsOfAPoint) -> Option<u64> {
    let number = match measure.value().ok()? {
        MeasurementInTwentiethsOfAPointMember::UnsignedDecimalNumberValue(number) => number,
        MeasurementInTwentiethsOfAPointMember::PositiveUniversalMeasurement(found) => {
            universal_twentieths(
                &measure.spelling(ConformanceClass::Transitional),
                found.unit,
            )?
        }
        _ => return None,
    };
    u64::try_from(number).ok()
}
