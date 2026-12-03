//! Which conditional format rules hold for a cell, and where its value is between a scale's
//! thresholds.
//!
//! The rules are ECMA-376 Part 1's: sections 18.3.1.10, 18.3.1.11, 18.3.1.16, 18.3.1.18,
//! 18.3.1.28 and 18.3.1.49 write a worksheet's conditional formats. A worksheet written since
//! Excel 2010 also writes rules in its extension list, in an `x14:conditionalFormattings` of the
//! namespace `http://schemas.microsoft.com/office/spreadsheetml/2009/9/main` ([MS-XLSX] sections
//! 2.2.4.12 and 2.6.1 to 2.6.36). Those rules join the standard's, each a [`Rule::Newer`]: its
//! type, operands, priority and `stopIfTrue` are read by the same code from the same attributes
//! and its `xm:f` formulas, and its format is the `x14:dxf` it holds.
//!
//! A plain rule and a newer one are tied by an id: the plain rule's extension list holds an
//! `x14:id` (section 2.4.28) that is the newer rule's `id`. Section 2.6.27 says of the newer
//! rule's `priority`: "If priority does not exist, this `CT_CfRule` specifies extension
//! information for a conditional formatting data bar rule ... The id attribute is used to
//! identify the associated `CT_CfRule` (\[ISO/IEC29500-4:2016\] section A.2), and the priority
//! attribute of this `CT_CfRule` (\[ISO/IEC29500-4:2016\] section A.2) specifies the relative
//! priority of this rule." Such a pair is one rule, the newer one, at the plain one's place and
//! with the plain one's priority; the plain one is left out. "If the priority attribute exists in
//! this element, id MUST be ignored": a newer rule with a priority pairs with none. A newer rule
//! with no priority that no plain rule names "MUST be ignored": it stays a rule of its own with no
//! priority, which does not hold. A plain rule no newer rule pairs with stays.
//!
//! The rules that cover a cell are tried in ascending `priority`: "Lower numeric values are higher
//! priority than higher numeric values, where 1 is the highest priority". Two rules of one priority
//! are tried in document order, the standard's list first, and a rule with no priority it can read
//! is tried last and does not hold. The list ends at `stopIfTrue`: "If this flag is 1, no rules
//! with lower priority shall be applied over this rule, when this rule evaluates to true."
//!
//! A cell's value is its stored value ([`content`]): a number, text, a logical value, an error,
//! or blank; a cell the sheet does not store is blank. A date is its serial number. A date cell
//! (`t="d"`) is its serial date-time in the workbook's date system, given to
//! [`Conditional::new`]; its date-time is an `xsd:dateTime`, and a date
//! cell holding none is blank.
//!
//! Text is compared without regard to case: `containsText` and `notContainsText` are SEARCH
//! (section 18.17.7.285), which is case-insensitive and reads `?`, `*` and `~`; for `beginsWith`,
//! `endsWith`, `cellIs` and the unique and duplicate values the standard does not say, and this is
//! officekit's reading. The text of a number or of a date cell is the text the file writes, of a
//! logical value `TRUE` or `FALSE`; an error has none. Two values of different types are neither
//! equal nor ordered, and `cellIs` with an error cell does not hold, as an operator given an error
//! gives an error (section 18.17.2.2).
//!
//! A rule whose answer needs a formula worked out, an `expression`, an operand or a threshold that
//! is no constant, gives [`Holds::NeedsFormula`], unless [`Conditional::with_formulas`] gives the
//! module a calculation over the workbook to work the formula out with.
//!
//! ```
//! use officekit::xlsx::conditional::{Conditional, Holds, Outcome, WHOLE};
//! use officekit::xlsx::number_format::DateSystem;
//! use officekit::xlsx::reference::CellReference;
//! use officekit::xlsx::value::SharedStrings;
//! use officekit_markup::spreadsheet::{
//!     Cell, CellValue, ColorScale, ConditionalFormatOperatorsMember, ConditionalFormatTypeMember,
//!     ConditionalFormatValueObject, ConditionalFormatValueObjectTypeMember, ConditionalFormatting,
//!     ConditionalFormattingRule, DataBarColor, FormatId, Formula, ReferenceSequence, Row,
//!     Worksheet,
//! };
//!
//! let threshold = |kind: ConditionalFormatValueObjectTypeMember| {
//!     let mut object = ConditionalFormatValueObject::default();
//!     object.r#type = Some(kind.into());
//!     object
//! };
//! let color = |rgb: &str| {
//!     let mut color = DataBarColor::default();
//!     color.rgb = Some(rgb.to_owned().into());
//!     color
//! };
//! let mut scale = ColorScale::default();
//! scale.conditional_format_value_object = vec![
//!     threshold(ConditionalFormatValueObjectTypeMember::Min),
//!     threshold(ConditionalFormatValueObjectTypeMember::Max),
//! ];
//! scale.data_bar_color = vec![color("FFFFFFFF"), color("FF00B050")];
//! let mut white_to_green = ConditionalFormattingRule::default();
//! white_to_green.r#type = Some(ConditionalFormatTypeMember::ColorScale.into());
//! white_to_green.priority = Some("1".into());
//! white_to_green.color_scale = Some(Box::new(scale));
//! let mut above_sixty = ConditionalFormattingRule::default();
//! above_sixty.r#type = Some(ConditionalFormatTypeMember::CellIs.into());
//! above_sixty.operator = Some(ConditionalFormatOperatorsMember::GreaterThan.into());
//! above_sixty.priority = Some("2".into());
//! above_sixty.dxf_id = Some(FormatId::from("0".to_owned()));
//! let mut sixty = Formula::default();
//! sixty.value = "60".into();
//! above_sixty.formula.push(sixty);
//! let mut formatting = ConditionalFormatting::default();
//! formatting.sqref = Some(ReferenceSequence::from("A1:A3".to_owned()));
//! formatting.rule = vec![white_to_green, above_sixty];
//!
//! let mut worksheet = Worksheet::default();
//! for (number, stored) in [(1, "0"), (2, "50"), (3, "100")] {
//!     let mut value = CellValue::default();
//!     value.value = stored.into();
//!     let mut cell = Cell::default();
//!     cell.r = Some(format!("A{number}").into());
//!     cell.value = Some(Box::new(value));
//!     let mut row = Row::default();
//!     row.r = Some(number.to_string().into());
//!     row.cell.push(cell);
//!     worksheet.sheet_data.row.push(row);
//! }
//! worksheet.conditional_formatting.push(formatting);
//!
//! let strings = SharedStrings::default();
//! let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
//! let holds = |outcomes: &[Outcome<'_>]| -> Vec<Holds> {
//!     outcomes.iter().map(|outcome| outcome.holds).collect()
//! };
//! let (a1, a2, a3) = (CellReference::new(1, 1), CellReference::new(1, 2), CellReference::new(1, 3));
//! let scale_rule = &worksheet.conditional_formatting[0].rule[0];
//! let scaled = conditional.scale(scale_rule, a2);
//! assert_eq!(scaled.map(|scaled| scaled.share), Some(WHOLE / 2));
//! let third = conditional.rules(a3, None);
//! assert_eq!(holds(&third), [Holds::Yes, Holds::Yes]);
//! assert_eq!(third[1].differential, Some(0));
//! assert_eq!(holds(&conditional.rules(a1, None)), [Holds::Yes, Holds::No]);
//! ```

mod exact;
#[cfg(test)]
mod tests;

use alloc::borrow::Cow;
use alloc::collections::BTreeMap;
use core::cmp::Ordering;
use core::ptr;

use officekit_markup::Read as _;
use officekit_markup::drawing::AnyElementContent;
use officekit_markup::office_excel_2006_main::F;
use officekit_markup::office_spreadsheetml_2009_9_main::{
    self as x14, CfIcon, CfRule, Cfvo, CfvoTypeMember, DataBarAxisPositionMember,
    DataBarDirectionMember, Dxf,
};
use officekit_markup::spreadsheet::{
    ConditionalFormatOperators, ConditionalFormatOperatorsMember, ConditionalFormatType,
    ConditionalFormatTypeMember, ConditionalFormatValueObject,
    ConditionalFormatValueObjectTypeMember, ConditionalFormattingRule, DataBarColor, Extension,
    Formatting, Formula, IconSetType, IconSetTypeMember, TimePeriodTypes, TimePeriodTypesMember,
    Worksheet,
};
use officekit_xml::element::{Element, Node};
use officekit_xml::name::Namespace;
use officekit_xml::values::DateTime;
use officekit_xml::values::parse::{boolean, date_time as iso_date_time};

use self::exact::{Exact, share};
use crate::xlsx::formula::{Calculation, Value as Calculated, Why};
use crate::xlsx::number_format::{DAY, DateSystem, date_time, days_from_civil};
use crate::xlsx::reference::{Area, CellReference, LAST_ROW, area, cell as cell_reference};
use crate::xlsx::value::{CellContent, SharedStrings, content};

/// The standard's colour element holding what the newer colour element `$node` states:
/// [MS-XLSX] section 2.6.30 gives each the type `x:CT_Color`, the standard's (section 18.3.1.15).
macro_rules! standard_color {
    ($node:expr) => {{
        let mut color = DataBarColor::default();
        color.auto.clone_from(&$node.auto);
        color.indexed.clone_from(&$node.indexed);
        color.rgb.clone_from(&$node.rgb);
        color.theme.clone_from(&$node.theme);
        color.tint.clone_from(&$node.tint);
        color
    }};
}

/// The decimal places a date cell's time of day is given in its serial date-time, past a
/// double's precision.
const TIME_PLACES: u32 = 20;

/// A share's whole, as `ST_Percentage` counts a percentage (section 20.1.10.40): a thousandth of
/// a percent is 1, and 100 percent is 100,000.
pub const WHOLE: u32 = 100_000;

/// The namespace of the newer conditional formats ([MS-XLSX] section 2.2).
const X14: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";

/// Where a data bar puts a cell's value (section 18.3.1.28; [MS-XLSX] section 2.6.30).
///
/// A newer rule's `x14:dataBar` takes the defaults of section 2.6.30's schema, as the schema data
/// of officekit's inputs states none.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Bar<'rule> {
    /// Where the axis is, a share of the cell's width in [`WHOLE`] from the edge the bar starts
    /// at: [`WHOLE`] / 2 for `middle`, "The axis position for the data bar is the midpoint of the
    /// cell" (section 2.7.8). `None` for a plain rule; for `none`, "There is no axis for the data
    /// bar"; and for `automatic`, whose place section 2.7.8 does not state: "The axis position for
    /// the data bar is calculated automatically".
    pub axis: Option<u32>,
    /// `x14:axisColor`, as the file states it; `None` when it states none and for a plain rule.
    pub axis_color: Option<&'rule DataBarColor>,
    /// `axisPosition`: `automatic` when absent; `None` for a plain rule.
    pub axis_position: Option<DataBarAxisPositionMember>,
    /// `border`: "whether the data bar has a border"; false when absent, `None` for a plain rule.
    pub border: Option<bool>,
    /// `x14:borderColor`, as the file states it; `None` when it states none and for a plain rule.
    pub border_color: Option<&'rule DataBarColor>,
    /// The bar's colour, as the file states it: a plain rule's `color`, and a newer rule's
    /// `x14:fillColor`. A newer rule with no `priority` states none, as `fillColor` "MUST exist if
    /// and only if the priority attribute of the `CT_CfRule` that is a parent of this complex
    /// type exists" (section 2.6.30): its colour is the `color` of the plain rule it replaces.
    pub color: &'rule DataBarColor,
    /// `direction`: `context` when absent, `None` for a plain rule. Section 2.7.7 does not state
    /// what `context` is: "The direction of the data bar is determined by context".
    pub direction: Option<DataBarDirectionMember>,
    /// The bar's two ends, shares of the cell's width in [`WHOLE`] from the edge it starts at:
    /// from 0 to [`length`](Self::length) for a plain rule, and for a newer rule with no axis and
    /// a value not below zero. `None` where [MS-XLSX] states no rule: how a bar sits against the
    /// axis of `middle` and of `automatic`, and the length and side of a bar below zero, which
    /// sections 2.6.26, 2.6.30 and 2.7.8 do not state.
    pub ends: Option<[u32; 2]>,
    /// `gradient`: "whether the data bar has a gradient fill"; true when absent, `None` for a
    /// plain rule.
    pub gradient: Option<bool>,
    /// The value of the second threshold, as [`length`](Self::length) is worked out from it.
    pub high: f64,
    /// The bar's length, a share of the cell's width in [`WHOLE`]: "minLength + (cell value -
    /// minimum value in the range) / (maximum value in the range - minimum value in the range) *
    /// (maxLength - minLength)", with the two thresholds for the minimum and the maximum, and
    /// `minLength` and `maxLength` 10 and 90 percent when absent. A value at or below the first
    /// threshold is at `minLength`, one at or above the second at `maxLength`. A newer rule's is
    /// worked out the same, as [MS-XLSX] gives no other rule, its thresholds `autoMin` and
    /// `autoMax` included.
    pub length: u32,
    /// The value of the first threshold, as [`length`](Self::length) is worked out from it.
    pub low: f64,
    /// `maxLength`, the longest bar, in [`WHOLE`]: 90 percent when absent.
    pub max_length: u32,
    /// `minLength`, the shortest bar, in [`WHOLE`]: 10 percent when absent.
    pub min_length: u32,
    /// `negativeBarBorderColorSameAsPositive`: true when absent, `None` for a plain rule.
    pub negative_bar_border_color_same_as_positive: Option<bool>,
    /// `negativeBarColorSameAsPositive`: false when absent, `None` for a plain rule.
    pub negative_bar_color_same_as_positive: Option<bool>,
    /// `x14:negativeBorderColor`, as the file states it; `None` when it states none and for a
    /// plain rule.
    pub negative_border_color: Option<&'rule DataBarColor>,
    /// `x14:negativeFillColor`, as the file states it; `None` when it states none and for a plain
    /// rule.
    pub negative_fill_color: Option<&'rule DataBarColor>,
    /// `showValue`: whether the cell shows its value; true when absent.
    pub show_value: bool,
    /// The cell's number, as [`length`](Self::length) is worked out from it.
    pub value: f64,
}

/// The conditional formats of a worksheet, ready to answer for a cell. The values of each range
/// are read once, when it is made.
#[derive(Clone, Debug)]
pub struct Conditional<'sheet> {
    /// Every rule, in the order rules are tried.
    entries: Vec<Entry<'sheet>>,
    /// The rules of the worksheet's extension list, in document order.
    newer: Vec<Newer<'sheet>>,
    /// What each `conditionalFormatting` reads of its range: the standard's in document order,
    /// then the extension list's.
    ranges: Vec<Range<'sheet>>,
    /// The value of each stored cell inside a range, by its row and its column.
    values: BTreeMap<(u32, u32), Value<'sheet>>,
}

impl<'sheet> Conditional<'sheet> {
    /// Where the value of `cell` puts a data bar `rule` (section 18.3.1.28; [MS-XLSX] section
    /// 2.6.30). `None` when `rule` is no `dataBar` of the sheet, does not cover `cell`, or cannot
    /// be read, when `cell` holds no number, when a threshold is a formula, for which
    /// [`rules`](Self::rules) gives [`Holds::NeedsFormula`], and when a newer rule's formula is no
    /// constant or is zero.
    #[must_use = "this only returns the value"]
    pub fn bar<'rule, R>(&self, rule: R, cell: CellReference) -> Option<Bar<'_>>
    where
        R: Into<Rule<'rule>>,
    {
        let (source, range, number) =
            self.drawn(rule.into(), cell, ConditionalFormatTypeMember::DataBar)?;
        bar(source, range, number).ok()
    }

    /// The rule `rule` is, its range, and the number of `cell`, when `rule` is a rule of `kind` of
    /// the sheet that covers `cell`, and `cell` holds a number.
    fn drawn(
        &self,
        rule: Rule<'_>,
        cell: CellReference,
        kind: ConditionalFormatTypeMember,
    ) -> Option<(Source<'_>, &Range<'_>, &Exact)> {
        let (entry, source) = self.entries.iter().find_map(|entry| {
            let source = self.source(entry.rule)?;
            source.rule().is(rule).then_some((entry, source))
        })?;
        entry.priority?;
        if Attributes::of(source.rule()).kind() != Some(kind) {
            return None;
        }
        let range = self.ranges.get(entry.range)?;
        if !range.covers(cell) {
            return None;
        }
        let number = self.values.get(&(cell.row, cell.column))?.number()?;
        Some((source, range, number))
    }

    /// The icon an icon set `rule` gives the value of `cell` (section 18.3.1.49; [MS-XLSX]
    /// section 2.6.28). `None` when `rule` is no `iconSet` of the sheet, does not cover `cell`, or
    /// cannot be read, when `cell` holds no number, when a threshold is a formula, for which
    /// [`rules`](Self::rules) gives [`Holds::NeedsFormula`], and when a newer rule's formula is no
    /// constant or is zero.
    #[must_use = "this only returns the value"]
    pub fn icon<'rule, R>(&self, rule: R, cell: CellReference) -> Option<Icon>
    where
        R: Into<Rule<'rule>>,
    {
        let (source, range, number) =
            self.drawn(rule.into(), cell, ConditionalFormatTypeMember::IconSet)?;
        icon(source, range, number).ok()
    }

    /// The conditional formats of `worksheet`, its `conditionalFormatting` list and the
    /// `x14:conditionalFormattings` of its extension list, a shared string taken from `strings`, a
    /// date cell counted in the date system `system` of the workbook.
    #[must_use = "this only builds the value"]
    pub fn new(
        worksheet: &'sheet Worksheet,
        strings: &'sheet SharedStrings,
        system: DateSystem,
    ) -> Self {
        let extended = newer_formattings(worksheet);
        let mut ranges: Vec<Range<'sheet>> = worksheet
            .conditional_formatting
            .iter()
            .map(|formatting| Range::new(formatting.sqref.as_ref().map(|sqref| &*sqref.0)))
            .chain(extended.iter().map(|formatting| {
                Range::new(formatting.sqref.as_deref().map(|sqref| &*sqref.value))
            }))
            .collect();
        let values = cell_values(worksheet, strings, system, &mut ranges);
        let (entries, newer) = tried(worksheet, extended);
        Self {
            entries,
            newer,
            ranges,
            values,
        }
    }

    /// The rules that cover `cell`, in the order they are tried, each with whether it holds;
    /// the list ends at a rule that holds and stops. `today` is today's date, which a
    /// `timePeriod` rule reads; with none, such a rule over a number gives
    /// [`Holds::NeedsToday`]. A rule that gives [`Holds::NeedsFormula`] or
    /// [`Holds::NeedsToday`] does not end the list: a caller that finds it holds and stops drops
    /// the rules after it.
    #[must_use = "this only returns the value"]
    pub fn rules(&self, cell: CellReference, today: Option<Serial>) -> Vec<Outcome<'_>> {
        let blank = Value::Blank;
        let value = self.values.get(&(cell.row, cell.column)).unwrap_or(&blank);
        let mut outcomes = Vec::new();
        for entry in &self.entries {
            let Some(range) = self
                .ranges
                .get(entry.range)
                .filter(|range| range.covers(cell))
            else {
                continue;
            };
            let Some(source) = self.source(entry.rule) else {
                continue;
            };
            let attributes = Attributes::of(source.rule());
            let (holds, why) = if entry.priority.is_some() {
                holds(range, source, &attributes, value, cell, today)
            } else {
                (Holds::No, None)
            };
            let (differential, format) = match source {
                Source::Newer(newer) => (None, newer.format.as_ref()),
                Source::Plain(rule) => (
                    rule.dxf_id
                        .as_ref()
                        .and_then(|index| index.value().ok())
                        .and_then(|index| u32::try_from(index).ok()),
                    None,
                ),
            };
            outcomes.push(Outcome {
                differential,
                format,
                holds,
                rule: source.rule(),
                why,
            });
            if holds == Holds::Yes && flag(attributes.stop_if_true, false) == Ok(true) {
                break;
            }
        }
        outcomes
    }

    /// Where the value of `cell` is between the colours of a colour scale `rule` (section
    /// 18.3.1.16; [MS-XLSX] section 2.6.29). `None` when `rule` is no `colorScale` of the sheet,
    /// does not cover `cell`, or cannot be read, when `cell` holds no number, when a threshold is
    /// a formula, for which [`rules`](Self::rules) gives [`Holds::NeedsFormula`], and when a newer
    /// rule's formula is no constant or is zero.
    #[must_use = "this only returns the value"]
    pub fn scale<'rule, R>(&self, rule: R, cell: CellReference) -> Option<Scaled<'_>>
    where
        R: Into<Rule<'rule>>,
    {
        let (source, range, number) =
            self.drawn(rule.into(), cell, ConditionalFormatTypeMember::ColorScale)?;
        scale(source, range, number).ok()
    }

    /// The rule `held` names.
    fn source(&self, held: Held<'sheet>) -> Option<Source<'_>> {
        match held {
            Held::Newer(at) => self.newer.get(at).map(Source::Newer),
            Held::Plain(rule) => Some(Source::Plain(rule)),
        }
    }

    /// These conditional formats answering through `calculation`, a calculation over the workbook,
    /// for the sheet at index `sheet`: the formulas of an `expression` rule, of a `cellIs` operand
    /// and of a threshold of the type `formula` are worked out by it, so that
    /// [`Holds::NeedsFormula`] is left for a formula it does not work out, with the reason in
    /// [`Outcome::why`]. A rule's formula is written for the top-left cell of the first area its
    /// range names, and each other cell reads it moved by its distance from that cell; officekit's
    /// reading for a range of several areas, which the standard does not state. A threshold's
    /// formula is worked out for that cell alone.
    ///
    /// The same calculation can serve every sheet's rules: a cell more than one formula reads is
    /// worked out once.
    #[must_use = "this only builds the value"]
    pub fn with_formulas(mut self, calculation: &'sheet Calculation<'sheet>, sheet: usize) -> Self {
        for range in &mut self.ranges {
            range.worked = Some(Worked { calculation, sheet });
        }
        self
    }
}

/// Whether a rule holds for a cell.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Holds {
    /// Its answer needs a formula worked out: an `expression`, or an operand or a threshold that
    /// is no constant.
    NeedsFormula,
    /// A `timePeriod` rule over a number, asked with no date for today.
    NeedsToday,
    /// It does not hold, or the rule cannot be read: it has no type or an unknown one, misses an
    /// attribute it needs, states one that is no value of its type, or has a threshold list of
    /// the wrong length.
    No,
    /// It holds. A `colorScale`, a `dataBar` or an `iconSet` holds for every number it can place,
    /// a newer one while its formula, when it has one, is not zero; what it draws is asked of
    /// [`Conditional::scale`], [`Conditional::bar`] and [`Conditional::icon`].
    Yes,
}

/// The icon an icon set gives a cell's value (section 18.3.1.49; [MS-XLSX] section 2.6.28 for a
/// newer rule's `x14:iconSet`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Icon {
    /// The icon the value takes, from 0 for the set's first: the greatest whose threshold the
    /// value passes, at or above it, or above it alone when the threshold's `gte` is 0 ("0
    /// indicates 'greater than' is used instead of 'greater than or equal to'"); 0 when it passes
    /// none. Counted from the set's last when `reverse`.
    pub index: usize,
    /// `percent`: "whether the thresholds indicate percentile values, instead of number values";
    /// true when absent. Each threshold's own type places it; of a newer rule's, [MS-XLSX] section
    /// 2.6.28 says "Undefined and MUST be ignored".
    pub percent: bool,
    /// `reverse`: "If 1, reverses the default order of the icons in this icon set"; false when
    /// absent, and false for a custom set, as "If custom equals "true" this value MUST be
    /// ignored".
    pub reverse: bool,
    /// The set; `3TrafficLights1` when absent.
    pub set: IconSetName,
    /// `showValue`: whether the cell shows its value; true when absent.
    pub show_value: bool,
    /// The icon the cell shows: the set's icon at [`index`](Self::index), or, for a custom set,
    /// the one the `x14:cfIcon` at that index names, "the icons specified by the cfIcon elements
    /// are used rather than those specified by iconSet". `None` for `NoIcons`, of the set or of
    /// that `x14:cfIcon`, "No icon set".
    pub shown: Option<SetIcon>,
}

/// An icon set's name: one of the standard's `ST_IconSetType` (section 18.18.42), or one of the
/// four [MS-XLSX] section 2.7.10 adds.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum IconSetName {
    /// `3Stars`, `3Triangles`, `5Boxes`, or `NoIcons`, "No icon set".
    Added(x14::IconSetTypeMember),
    /// A set the standard lists, whichever list the rule is in.
    Standard(IconSetTypeMember),
}

impl PartialEq<IconSetTypeMember> for IconSetName {
    fn eq(&self, other: &IconSetTypeMember) -> bool {
        *self == Self::Standard(*other)
    }
}

/// A rule that covers a cell, and whether it holds for it.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Outcome<'rule> {
    /// The rule's `dxfId`, "an index to a dxf element in the Styles Part"; `None` when it states
    /// none it can read, and for a newer rule, which holds its format in [`format`](Self::format).
    pub differential: Option<u32>,
    /// The `x14:dxf` a newer rule holds, "the differential formatting ... applied to the range"
    /// ([MS-XLSX] section 2.6.27), as the standard's `dxf` (section 18.8.14); `None` when it holds
    /// none, and for a plain rule, which names its format by
    /// [`differential`](Self::differential).
    pub format: Option<&'rule Formatting>,
    /// Whether the rule holds.
    pub holds: Holds,
    /// The rule.
    pub rule: Rule<'rule>,
    /// Why the formula the rule needs was not worked out, for [`Holds::NeedsFormula`] after
    /// [`Conditional::with_formulas`]; `None` otherwise, and when no calculation was given.
    pub why: Option<Why>,
}

/// A conditional format rule of either list.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Rule<'rule> {
    /// An `x14:cfRule` of the worksheet's extension list ([MS-XLSX] section 2.6.27).
    Newer(&'rule CfRule),
    /// A `cfRule` of the worksheet's `conditionalFormatting` list (section 18.3.1.10).
    Plain(&'rule ConditionalFormattingRule),
}

impl Rule<'_> {
    /// Whether this is the node `other` is.
    fn is(self, other: Rule<'_>) -> bool {
        match (self, other) {
            (Self::Newer(one), Rule::Newer(two)) => ptr::eq(one, two),
            (Self::Plain(one), Rule::Plain(two)) => ptr::eq(one, two),
            (Self::Newer(_), Rule::Plain(_)) | (Self::Plain(_), Rule::Newer(_)) => false,
        }
    }
}

impl<'rule> From<&'rule CfRule> for Rule<'rule> {
    fn from(rule: &'rule CfRule) -> Self {
        Self::Newer(rule)
    }
}

impl<'rule> From<&'rule ConditionalFormattingRule> for Rule<'rule> {
    fn from(rule: &'rule ConditionalFormattingRule) -> Self {
        Self::Plain(rule)
    }
}

impl PartialEq<&ConditionalFormattingRule> for Rule<'_> {
    fn eq(&self, other: &&ConditionalFormattingRule) -> bool {
        matches!(self, Self::Plain(rule) if rule == other)
    }
}

/// Where a cell's value is between two colours of a colour scale (section 18.3.1.16): "The first
/// `<cfvo>` element corresponds with the first `<color>` definition, and so on".
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Scaled<'rule> {
    /// The colour of the threshold at or below the value, as the file states it; a newer rule's
    /// `x14:color` in the standard's colour element.
    pub from: &'rule DataBarColor,
    /// The value's share of the way from `from`'s threshold to `to`'s, in [`WHOLE`]: a value
    /// below the first threshold is at the first colour, 0, and one above the last at the last,
    /// [`WHOLE`].
    pub share: u32,
    /// The colour of the threshold at or above the value, as the file states it; a newer rule's
    /// `x14:color` in the standard's colour element.
    pub to: &'rule DataBarColor,
}

/// Today's date as a workbook counts its days: a serial day in a date system (section
/// 18.17.4.1).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Serial {
    /// The serial day, the whole days of a serial date-time.
    pub day: i64,
    /// The workbook's date system.
    pub system: DateSystem,
}

impl Serial {
    /// The day `day` of `system`.
    #[must_use = "this only builds the value"]
    pub const fn new(day: i64, system: DateSystem) -> Self {
        Self { day, system }
    }
}

/// One icon of an icon set.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct SetIcon {
    /// Its index in the set, from 0 for the set's first, as an `x14:cfIcon`'s `iconId` counts it
    /// ([MS-XLSX] section 2.6.36).
    pub id: usize,
    /// The set.
    pub set: IconSetName,
}

/// What a rule of either list is evaluated by: its attributes, and its formulas.
#[derive(Clone, Copy, Debug)]
struct Attributes<'rule> {
    above_average: Option<&'rule str>,
    bottom: Option<&'rule str>,
    equal_average: Option<&'rule str>,
    formulas: Formulas<'rule>,
    kind: Option<&'rule ConditionalFormatType>,
    operator: Option<&'rule ConditionalFormatOperators>,
    percent: Option<&'rule str>,
    rank: Option<&'rule str>,
    std_dev: Option<&'rule str>,
    stop_if_true: Option<&'rule str>,
    text: Option<&'rule str>,
    time_period: Option<&'rule TimePeriodTypes>,
}

impl<'rule> Attributes<'rule> {
    /// The type the rule states, when it is one this module knows.
    fn kind(&self) -> Option<ConditionalFormatTypeMember> {
        self.kind?.value().ok()
    }

    /// What `rule` is evaluated by: [MS-XLSX] section 2.6.27 gives a newer rule the standard
    /// rule's attributes, and its operands in `xm:f`.
    fn of(rule: Rule<'rule>) -> Self {
        match rule {
            Rule::Newer(newer) => Self {
                above_average: newer.above_average.as_deref(),
                bottom: newer.bottom.as_deref(),
                equal_average: newer.equal_average.as_deref(),
                formulas: Formulas::Newer(&newer.f),
                kind: newer.r#type.as_ref(),
                operator: newer.operator.as_ref(),
                percent: newer.percent.as_deref(),
                rank: newer.rank.as_deref(),
                std_dev: newer.std_dev.as_deref(),
                stop_if_true: newer.stop_if_true.as_deref(),
                text: newer.text.as_deref(),
                time_period: newer.time_period.as_ref(),
            },
            Rule::Plain(plain) => Self {
                above_average: plain.above_average.as_deref(),
                bottom: plain.bottom.as_deref(),
                equal_average: plain.equal_average.as_deref(),
                formulas: Formulas::Plain(&plain.formula),
                kind: plain.r#type.as_ref(),
                operator: plain.operator.as_ref(),
                percent: plain.percent.as_deref(),
                rank: plain.rank.as_deref(),
                std_dev: plain.std_dev.as_deref(),
                stop_if_true: plain.stop_if_true.as_deref(),
                text: plain.text.as_deref(),
                time_period: plain.time_period.as_ref(),
            },
        }
    }
}

/// A newer rule's colours, each in the standard's colour element.
#[derive(Clone, Debug, Default)]
struct Colors {
    axis: Option<DataBarColor>,
    border: Option<DataBarColor>,
    fill: Option<DataBarColor>,
    negative_border: Option<DataBarColor>,
    negative_fill: Option<DataBarColor>,
    /// The colours of its colour scale, in order.
    scale: Vec<DataBarColor>,
}

/// A formula that is one constant (section 18.17.2.1).
enum Constant<'rule> {
    Boolean(bool),
    /// A number, and its text as the formula writes it.
    Number(Exact, Cow<'rule, str>),
    Text(String),
}

impl Constant<'_> {
    /// Its text, as a text operator reads it.
    fn text(&self) -> String {
        match self {
            Self::Boolean(true) => "TRUE".to_owned(),
            Self::Boolean(false) => "FALSE".to_owned(),
            Self::Number(_, written) => written.clone().into_owned(),
            Self::Text(text) => text.clone(),
        }
    }
}

/// A day of the calendar: its days from 1970-01-01, and its months from January of year 0.
#[derive(Clone, Copy)]
struct Day {
    days: i64,
    months: i64,
}

impl Day {
    /// The day of `date`.
    fn of(date: DateTime) -> Self {
        Self {
            days: days_from_civil(
                i64::from(date.year),
                i64::from(date.month),
                i64::from(date.day),
            ),
            months: i64::from(date.year) * 12 + i64::from(date.month) - 1,
        }
    }
}

/// A rule, the index of its range, and the priority it is tried by.
#[derive(Clone, Debug)]
struct Entry<'sheet> {
    /// The rule's `priority`, or that of the plain rule a newer one replaces; `None` when it
    /// states none it can read.
    priority: Option<i64>,
    range: usize,
    rule: Held<'sheet>,
}

/// The formulas of a rule of either list.
#[derive(Clone, Copy, Debug)]
enum Formulas<'rule> {
    Newer(&'rule [F]),
    Plain(&'rule [Formula]),
}

impl<'rule> Formulas<'rule> {
    /// The text of the formula at `index`.
    fn get(self, index: usize) -> Option<&'rule str> {
        match self {
            Self::Newer(formulas) => formulas.get(index).map(|formula| &*formula.value),
            Self::Plain(formulas) => formulas.get(index).map(|formula| &*formula.value),
        }
    }
}

/// A rule as [`Conditional`] keeps it: a plain rule of the sheet, or the index of a newer one.
#[derive(Clone, Copy, Debug)]
enum Held<'sheet> {
    Newer(usize),
    Plain(&'sheet ConditionalFormattingRule),
}

/// A value as unique and duplicate values compare it: text without regard to case.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Key {
    Boolean(bool),
    Number(Exact),
    Text(String),
}

/// Why a rule gives no answer.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Miss {
    /// It needs a formula worked out: none was asked, or this is why it was not worked out.
    Formula(Option<Why>),
    /// It cannot be read.
    No,
    /// It needs today's date.
    Today,
}

/// A rule of the extension list, and what it holds in the standard's element types.
#[derive(Clone, Debug)]
struct Newer<'sheet> {
    colors: Colors,
    /// Its `x14:dxf` as the standard's `dxf`.
    format: Option<Formatting>,
    /// The plain rule it replaces.
    paired: Option<&'sheet ConditionalFormattingRule>,
    rule: CfRule,
}

impl<'sheet> Newer<'sheet> {
    /// `rule`, which replaces `paired` when given.
    fn new(rule: CfRule, paired: Option<&'sheet ConditionalFormattingRule>) -> Self {
        let data_bar = rule.data_bar.as_deref();
        let colors = Colors {
            axis: data_bar
                .and_then(|bar| bar.axis_color.as_deref())
                .map(|color| standard_color!(color)),
            border: data_bar
                .and_then(|bar| bar.border_color.as_deref())
                .map(|color| standard_color!(color)),
            fill: data_bar
                .and_then(|bar| bar.fill_color.as_deref())
                .map(|color| standard_color!(color)),
            negative_border: data_bar
                .and_then(|bar| bar.negative_border_color.as_deref())
                .map(|color| standard_color!(color)),
            negative_fill: data_bar
                .and_then(|bar| bar.negative_fill_color.as_deref())
                .map(|color| standard_color!(color)),
            scale: rule.color_scale.as_deref().map_or_default(|scale| {
                scale
                    .color
                    .iter()
                    .map(|color| standard_color!(color))
                    .collect()
            }),
        };
        let format = rule.dxf.as_deref().map(standard_format);
        Self {
            colors,
            format,
            paired,
            rule,
        }
    }
}

/// What the rules of a `conditionalFormatting` read of its range.
#[derive(Clone, Debug, Default)]
struct Range<'sheet> {
    areas: Vec<Area>,
    /// How many cells hold each value.
    counts: BTreeMap<Key, usize>,
    /// The top-left cell of the first area written, for which a rule's formulas are written.
    first: Option<CellReference>,
    /// The numbers, ascending once every cell is taken.
    numbers: Vec<Exact>,
    /// The sum of the squares of the numbers.
    squares: Exact,
    /// The sum of the numbers.
    sum: Exact,
    /// The calculation that works its rules' formulas out, when the caller gave one.
    worked: Option<Worked<'sheet>>,
}

impl Range<'_> {
    /// How many cells of the range hold `value`; 0 for a blank and an error.
    fn count(&self, value: &Value<'_>) -> usize {
        value
            .key()
            .and_then(|key| self.counts.get(&key))
            .copied()
            .unwrap_or(0)
    }

    fn covers(&self, cell: CellReference) -> bool {
        self.areas.iter().any(|area| {
            (area.first_column..=area.last_column).contains(&cell.column)
                && (area.first_row..=area.last_row).contains(&cell.row)
        })
    }

    /// The range the references `sqref` names, each of its references an area; a reference that
    /// is none is passed over.
    fn new(sqref: Option<&str>) -> Self {
        let areas: Vec<Area> = sqref.map_or_default(|sequence| {
            sequence
                .split([' ', '\t', '\n', '\r'])
                .filter_map(area)
                .collect()
        });
        Self {
            first: areas
                .first()
                .map(|first| CellReference::new(first.first_column, first.first_row)),
            areas,
            ..Self::default()
        }
    }

    /// Count `value` among the range's values.
    fn take(&mut self, value: &Value<'_>) {
        if let Some(number) = value.number() {
            self.sum = self.sum.plus(number);
            self.squares = self.squares.plus(&number.times(number));
            self.numbers.push(number.clone());
        }
        if let Some(key) = value.key() {
            *self.counts.entry(key).or_insert(0) += 1;
        }
    }
}

/// A rule of either list, as the module reads it.
#[derive(Clone, Copy, Debug)]
enum Source<'rule> {
    Newer(&'rule Newer<'rule>),
    Plain(&'rule ConditionalFormattingRule),
}

impl<'rule> Source<'rule> {
    /// The rule.
    const fn rule(self) -> Rule<'rule> {
        match self {
            Self::Newer(newer) => Rule::Newer(&newer.rule),
            Self::Plain(rule) => Rule::Plain(rule),
        }
    }
}

/// A part of a `containsText` text as SEARCH reads it (section 18.17.7.285).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Token {
    /// `?`: any one character.
    Any,
    /// A character to match.
    Character(char),
    /// `*`: any run of characters.
    Run,
}

/// A cell's stored value.
#[derive(Clone, Debug)]
enum Value<'sheet> {
    Blank,
    Boolean(bool),
    /// A date cell: its date-time, its serial date-time in the 1900 date system, and its text.
    Date(DateTime, Exact, &'sheet str),
    Error,
    /// A number, and its text as the file writes it.
    Number(Exact, &'sheet str),
    Text(String),
}

impl<'sheet> Value<'sheet> {
    /// Whether it is blank as `containsBlanks` reads it, "Equivalent of using LEN(TRIM())": no
    /// value, or text of nothing but the spaces TRIM removes, U+0020 (section 18.17.7.329).
    fn is_blank(&self) -> bool {
        match self {
            Self::Blank => true,
            Self::Text(text) => text.chars().all(|character| character == ' '),
            Self::Boolean(_) | Self::Date(..) | Self::Error | Self::Number(..) => false,
        }
    }

    /// The value as unique and duplicate values compare it; `None` for a blank and an error.
    fn key(&self) -> Option<Key> {
        match self {
            Self::Boolean(logical) => Some(Key::Boolean(*logical)),
            Self::Date(_, number, _) | Self::Number(number, _) => Some(Key::Number(number.clone())),
            Self::Text(text) => Some(Key::Text(text.to_lowercase())),
            Self::Blank | Self::Error => None,
        }
    }

    /// Its number: a number's, or a date cell's serial date-time.
    const fn number(&self) -> Option<&Exact> {
        match self {
            Self::Date(_, number, _) | Self::Number(number, _) => Some(number),
            Self::Blank | Self::Boolean(_) | Self::Error | Self::Text(_) => None,
        }
    }

    /// The value `stored` holds.
    fn of(stored: CellContent<'sheet>, system: DateSystem) -> Self {
        match stored {
            CellContent::Boolean(logical) => Self::Boolean(logical),
            CellContent::Date(text) => iso_date_time(text)
                .and_then(|date| Some(Self::Date(date, serial(date, system)?, text)))
                .unwrap_or(Self::Blank),
            CellContent::Error(_) => Self::Error,
            CellContent::Number(text) => {
                Exact::parse(text).map_or(Self::Blank, |number| Self::Number(number, text))
            }
            CellContent::Text(runs) => Self::Text(runs.iter().map(|run| &*run.text).collect()),
            CellContent::Blank => Self::Blank,
        }
    }

    /// Its text, as the text rules read it; `None` for an error.
    fn text(&self) -> Option<String> {
        match self {
            Self::Blank => Some(String::new()),
            Self::Boolean(true) => Some("TRUE".to_owned()),
            Self::Boolean(false) => Some("FALSE".to_owned()),
            Self::Date(_, _, text) | Self::Number(_, text) => Some((*text).to_owned()),
            Self::Error => None,
            Self::Text(text) => Some(text.clone()),
        }
    }
}

/// The calculation that works a sheet's rules' formulas out, and the sheet.
#[derive(Clone, Copy, Debug)]
struct Worked<'sheet> {
    calculation: &'sheet Calculation<'sheet>,
    sheet: usize,
}

/// Whether `aboveAverage` holds for `value` (section 18.3.1.10): above the average of the range's
/// numbers, or below it when `aboveAverage` is 0, the average itself included when
/// `equalAverage` is 1. "If a value is present for stdDev and the rule type = aboveAverage, then
/// this rule is automatically an "above or below N standard deviations" rule": the bound is that
/// many standard deviations above or below the average, the standard deviation of the
/// population, STDEVP (section 18.17.7.301), as the rule reads every value of its range; that
/// is officekit's reading, which the standard does not state.
fn above_average(
    rule: &Attributes<'_>,
    range: &Range<'_>,
    value: &Value<'_>,
) -> Result<bool, Miss> {
    let above = flag(rule.above_average, true)?;
    let equal = flag(rule.equal_average, false)?;
    let deviations = rule
        .std_dev
        .map(|text| text.trim().parse::<i64>().ok().ok_or(Miss::No))
        .transpose()?;
    let Some(number) = value.number() else {
        return Ok(false);
    };
    let count = Exact::count(range.numbers.len());
    // The count times the value's distance from the average, and the count squared times the
    // variance, keep the comparison in whole numbers of the values' digits.
    let lead = count.times(number).minus(&range.sum);
    let order = deviations.map_or_else(
        || lead.signum().cmp(&0),
        |stated| {
            let spread = count
                .times(&range.squares)
                .minus(&range.sum.times(&range.sum));
            against_root(&lead, if above { stated } else { -stated }, &spread)
        },
    );
    Ok(match order {
        Ordering::Greater => above,
        Ordering::Less => !above,
        Ordering::Equal => equal,
    })
}

/// The order of `left` against `factor` times the square root of `square`, not below zero.
fn against_root(left: &Exact, factor: i64, square: &Exact) -> Ordering {
    let right = if square.is_zero() { 0 } else { factor.signum() };
    let sign = i64::from(left.signum());
    if sign != right || sign == 0 {
        return sign.cmp(&right);
    }
    let magnitude = left
        .times(left)
        .cmp(&Exact::integer(i128::from(factor) * i128::from(factor)).times(square));
    if sign > 0 {
        magnitude
    } else {
        magnitude.reverse()
    }
}

/// Where `number` puts the data bar `source`.
fn bar<'rule>(
    source: Source<'rule>,
    range: &Range<'_>,
    number: &Exact,
) -> Result<Bar<'rule>, Miss> {
    match source {
        Source::Newer(newer) => newer_bar(newer, range, number),
        Source::Plain(rule) => plain_bar(rule, range, number),
    }
}

/// The value a number the calculation gave stands for.
fn calculated_number(number: f64) -> Result<(Exact, String), Miss> {
    let text = number.to_string();
    Exact::parse(&text)
        .map(|exact| (exact, text))
        .ok_or(Miss::No)
}

/// Whether `cellIs` holds for `value` (sections 18.3.1.10 and 18.18.15), its operands each a
/// constant.
fn cell_is(
    rule: &Attributes<'_>,
    range: &Range<'_>,
    value: &Value<'_>,
    cell: CellReference,
) -> Result<bool, Miss> {
    let operator = rule
        .operator
        .and_then(|stated| stated.value().ok())
        .ok_or(Miss::No)?;
    let needed = match operator {
        ConditionalFormatOperatorsMember::Between
        | ConditionalFormatOperatorsMember::NotBetween => 2,
        ConditionalFormatOperatorsMember::BeginsWith
        | ConditionalFormatOperatorsMember::ContainsText
        | ConditionalFormatOperatorsMember::EndsWith
        | ConditionalFormatOperatorsMember::Equal
        | ConditionalFormatOperatorsMember::GreaterThan
        | ConditionalFormatOperatorsMember::GreaterThanOrEqual
        | ConditionalFormatOperatorsMember::LessThan
        | ConditionalFormatOperatorsMember::LessThanOrEqual
        | ConditionalFormatOperatorsMember::NotContains
        | ConditionalFormatOperatorsMember::NotEqual
        | _ => 1,
    };
    let formulas: Vec<&str> = (0..needed)
        .map(|index| rule.formulas.get(index).ok_or(Miss::No))
        .collect::<Result<_, _>>()?;
    let operands: Vec<Constant<'_>> = formulas
        .into_iter()
        .map(|formula| operand(formula, range, cell))
        .collect::<Result<_, _>>()?;
    let [first, rest @ ..] = operands.as_slice() else {
        return Err(Miss::No);
    };
    if matches!(value, Value::Error) {
        return Ok(false);
    }
    let order = compare(value, first);
    let text = || value.text().unwrap_or_default().to_lowercase();
    Ok(match operator {
        ConditionalFormatOperatorsMember::BeginsWith => {
            text().starts_with(&first.text().to_lowercase())
        }
        ConditionalFormatOperatorsMember::Between
        | ConditionalFormatOperatorsMember::NotBetween => {
            let other = rest.first().map(|second| compare(value, second));
            let inside = match (order, other.flatten()) {
                (Some(one), Some(two)) => one.is_ge() && two.is_le() || one.is_le() && two.is_ge(),
                _ => false,
            };
            inside == (operator == ConditionalFormatOperatorsMember::Between)
        }
        ConditionalFormatOperatorsMember::ContainsText => found(&first.text(), &text()),
        ConditionalFormatOperatorsMember::EndsWith => {
            text().ends_with(&first.text().to_lowercase())
        }
        ConditionalFormatOperatorsMember::Equal => order == Some(Ordering::Equal),
        ConditionalFormatOperatorsMember::GreaterThan => order == Some(Ordering::Greater),
        ConditionalFormatOperatorsMember::GreaterThanOrEqual => order.is_some_and(Ordering::is_ge),
        ConditionalFormatOperatorsMember::LessThan => order == Some(Ordering::Less),
        ConditionalFormatOperatorsMember::LessThanOrEqual => order.is_some_and(Ordering::is_le),
        ConditionalFormatOperatorsMember::NotContains => !found(&first.text(), &text()),
        ConditionalFormatOperatorsMember::NotEqual => order != Some(Ordering::Equal),
        _ => return Err(Miss::No),
    })
}

/// The value of each stored cell of `worksheet` inside one of `ranges`, by its row and its
/// column, each counted among the values of every range it is in, whose numbers end ascending.
fn cell_values<'sheet>(
    worksheet: &'sheet Worksheet,
    strings: &'sheet SharedStrings,
    system: DateSystem,
    ranges: &mut [Range<'sheet>],
) -> BTreeMap<(u32, u32), Value<'sheet>> {
    let mut values = BTreeMap::new();
    let mut row_number = 0_u32;
    for row in &worksheet.sheet_data.row {
        row_number = row
            .r
            .as_deref()
            .and_then(|text| text.trim().parse().ok())
            .filter(|number| (1..=LAST_ROW).contains(number))
            .unwrap_or_else(|| row_number.saturating_add(1));
        let mut column = 0_u32;
        for found in &row.cell {
            column = found
                .r
                .as_deref()
                .and_then(cell_reference)
                .map_or_else(|| column.saturating_add(1), |reference| reference.column);
            let place = CellReference::new(column, row_number);
            let inside: Vec<usize> = (0..ranges.len())
                .filter(|index| ranges.get(*index).is_some_and(|range| range.covers(place)))
                .collect();
            if inside.is_empty() {
                continue;
            }
            let value = Value::of(content(found, strings), system);
            for index in inside {
                if let Some(range) = ranges.get_mut(index) {
                    range.take(&value);
                }
            }
            values.insert((row_number, column), value);
        }
    }
    for range in ranges.iter_mut() {
        range.numbers.sort();
    }
    values
}

/// The order of `value` against `constant`: numbers by their value, text without regard to case,
/// and FALSE before TRUE; `None` for two values of different types.
fn compare(value: &Value<'_>, constant: &Constant<'_>) -> Option<Ordering> {
    match (value, constant) {
        (Value::Boolean(logical), Constant::Boolean(other)) => Some(logical.cmp(other)),
        (Value::Date(_, number, _) | Value::Number(number, _), Constant::Number(other, _)) => {
            Some(number.cmp(other))
        }
        (Value::Text(text), Constant::Text(other)) => {
            Some(text.to_lowercase().cmp(&other.to_lowercase()))
        }
        _ => None,
    }
}

/// The constant `formula` is (section 18.17.2.1): a number, with a minus sign before it or not,
/// a string between double quotes with each `""` in it a `"`, or `TRUE` or `FALSE` in any case;
/// `None` for any other formula.
fn constant(formula: &str) -> Option<Constant<'_>> {
    let text = formula.trim_matches([' ', '\t', '\n', '\r']);
    if let Some(quoted) = text
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        let mut unquoted = String::with_capacity(quoted.len());
        let mut characters = quoted.chars();
        while let Some(character) = characters.next() {
            if character == '"' && characters.next() != Some('"') {
                return None;
            }
            unquoted.push(character);
        }
        return Some(Constant::Text(unquoted));
    }
    if text.eq_ignore_ascii_case("TRUE") {
        return Some(Constant::Boolean(true));
    }
    if text.eq_ignore_ascii_case("FALSE") {
        return Some(Constant::Boolean(false));
    }
    Exact::parse(text).map(|number| Constant::Number(number, Cow::Borrowed(text)))
}

/// The icon a custom set's `x14:cfIcon` `chosen` names ([MS-XLSX] section 2.6.36): its `iconSet`
/// and its `iconId`, "the icon to be used", below the set's count of icons; `None` for `NoIcons`.
fn custom_icon(chosen: &CfIcon) -> Result<Option<SetIcon>, Miss> {
    let set = chosen
        .icon_set
        .as_ref()
        .and_then(|stated| stated.value().ok())
        .and_then(set_name)
        .ok_or(Miss::No)?;
    let id: usize = chosen
        .icon_id
        .as_deref()
        .and_then(|text| text.trim().parse().ok())
        .ok_or(Miss::No)?;
    match icons(set)? {
        None => Ok(None),
        Some(count) if id < count => Ok(Some(SetIcon { id, set })),
        Some(_) => Err(Miss::No),
    }
}

/// Whether a newer colour scale, data bar or icon set `source` is shown, by the formula it holds
/// in `xm:f` ([MS-XLSX] section 2.6.27): "When the formula returns zero, conditional formatting
/// is not displayed. When the formula returns a nonzero value, or is not present, conditional
/// formatting is displayed", and `activePresent` "MUST be "true" if, and only if, a formula is
/// present in f". [`Miss::Formula`] for a formula that is no constant; a plain rule's is not read.
fn displayed(source: Source<'_>) -> Result<bool, Miss> {
    let Source::Newer(newer) = source else {
        return Ok(true);
    };
    let Some(formula) = newer.rule.f.first() else {
        return Ok(true);
    };
    match constant(&formula.value) {
        Some(Constant::Number(number, _)) => Ok(!number.is_zero()),
        Some(Constant::Boolean(shown)) => Ok(shown),
        Some(Constant::Text(_)) => Err(Miss::No),
        None => Err(Miss::Formula(None)),
    }
}

/// A cell's rule `expression`: whether its formula holds for `cell`.
fn expression(rule: &Attributes<'_>, range: &Range<'_>, cell: CellReference) -> Result<bool, Miss> {
    let worked = range.worked.ok_or(Miss::Formula(None))?;
    let first = range.first.ok_or(Miss::No)?;
    let formula = rule.formulas.get(0).ok_or(Miss::No)?;
    worked
        .calculation
        .holds(formula, worked.sheet, first, cell)
        .map_err(|why| Miss::Formula(Some(why)))
}

/// The elements of the newer namespace named `local` that `extensions` hold, each an `ext` whose
/// content the typed tree keeps as a node it does not declare.
fn extension_elements<'node>(
    extensions: &'node [Extension],
    local: &'static str,
) -> impl Iterator<Item = &'node Element> {
    extensions.iter().filter_map(move |extension| {
        if let AnyElementContent::Other(node) = &*extension.content
            && let Node::Element(element) = &**node
            && &*element.name.local == local
            && element.name.namespace == Namespace::from_uri(X14)
        {
            Some(element)
        } else {
            None
        }
    })
}

/// The boolean `stated` writes, or `default` when it writes none; [`Miss::No`] for a text that is
/// no boolean.
fn flag(stated: Option<&str>, default: bool) -> Result<bool, Miss> {
    stated.map_or(Ok(default), |text| boolean(text).ok_or(Miss::No))
}

/// The number a threshold of the type `formula` stands for: a constant, or the formula worked out
/// for the range's first cell.
fn formula_threshold(formula: Option<&str>, range: &Range<'_>) -> Result<Exact, Miss> {
    let text = formula.ok_or(Miss::No)?;
    if let Some(Constant::Number(number, _)) = constant(text) {
        return Ok(number);
    }
    let worked = range.worked.ok_or(Miss::Formula(None))?;
    let first = range.first.ok_or(Miss::No)?;
    match worked
        .calculation
        .worked(text, worked.sheet, first, first)
        .map_err(|why| Miss::Formula(Some(why)))?
    {
        Calculated::Number(number) => calculated_number(number).map(|(exact, _)| exact),
        Calculated::Blank | Calculated::Boolean(_) | Calculated::Error(_) | Calculated::Text(_) => {
            Err(Miss::No)
        }
    }
}

/// Whether `pattern` is found in `text` as SEARCH finds it (section 18.17.7.285): without regard
/// to case, `?` any one character, `*` any run of characters, and a `~` before a `?` or a `*`
/// that character itself; an empty pattern is found in every text.
fn found(pattern: &str, text: &str) -> bool {
    let mut tokens = vec![Token::Run];
    let mut characters = pattern.chars().flat_map(char::to_lowercase).peekable();
    while let Some(character) = characters.next() {
        tokens.push(match character {
            '?' => Token::Any,
            '*' => Token::Run,
            '~' => Token::Character(
                characters
                    .next_if(|next| matches!(next, '?' | '*'))
                    .unwrap_or('~'),
            ),
            other => Token::Character(other),
        });
    }
    tokens.push(Token::Run);
    let searched: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
    matches(&tokens, &searched)
}

/// Whether the rule `source`, read as `rule`, holds for a cell of `range` that holds `value`.
fn holds(
    range: &Range<'_>,
    source: Source<'_>,
    rule: &Attributes<'_>,
    value: &Value<'_>,
    cell: CellReference,
    today: Option<Serial>,
) -> (Holds, Option<Why>) {
    let Some(kind) = rule.kind() else {
        return (Holds::No, None);
    };
    let answer = match kind {
        ConditionalFormatTypeMember::AboveAverage => above_average(rule, range, value),
        ConditionalFormatTypeMember::BeginsWith
        | ConditionalFormatTypeMember::ContainsText
        | ConditionalFormatTypeMember::EndsWith
        | ConditionalFormatTypeMember::NotContainsText => text_rule(rule, kind, value),
        ConditionalFormatTypeMember::CellIs => cell_is(rule, range, value, cell),
        ConditionalFormatTypeMember::ColorScale => value.number().map_or(Ok(false), |number| {
            scale(source, range, number).map(|_| true)
        }),
        ConditionalFormatTypeMember::ContainsBlanks => Ok(value.is_blank()),
        ConditionalFormatTypeMember::ContainsErrors => Ok(matches!(value, Value::Error)),
        ConditionalFormatTypeMember::DataBar => value
            .number()
            .map_or(Ok(false), |number| bar(source, range, number).map(|_| true)),
        ConditionalFormatTypeMember::DuplicateValues => Ok(range.count(value) > 1),
        ConditionalFormatTypeMember::Expression => expression(rule, range, cell),
        ConditionalFormatTypeMember::IconSet => value.number().map_or(Ok(false), |number| {
            icon(source, range, number).map(|_| true)
        }),
        ConditionalFormatTypeMember::NotContainsBlanks => Ok(!value.is_blank()),
        ConditionalFormatTypeMember::NotContainsErrors => Ok(!matches!(value, Value::Error)),
        ConditionalFormatTypeMember::TimePeriod => time_period(rule, value, today),
        ConditionalFormatTypeMember::Top10 => top10(rule, range, value),
        ConditionalFormatTypeMember::UniqueValues => Ok(range.count(value) == 1),
        _ => Err(Miss::No),
    };
    match answer {
        Ok(true) => (Holds::Yes, None),
        Ok(false) | Err(Miss::No) => (Holds::No, None),
        Err(Miss::Formula(why)) => (Holds::NeedsFormula, why),
        Err(Miss::Today) => (Holds::NeedsToday, None),
    }
}

/// The icon `number` takes in the icon set `source`.
fn icon(source: Source<'_>, range: &Range<'_>, number: &Exact) -> Result<Icon, Miss> {
    match source {
        Source::Newer(newer) => newer_icon(newer, range, number),
        Source::Plain(rule) => plain_icon(rule, range, number),
    }
}

/// How many icons the set `set` has (section 18.18.42; [MS-XLSX] section 2.7.10); `None` for
/// `NoIcons`, "No icon set".
const fn icons(set: IconSetName) -> Result<Option<usize>, Miss> {
    match set {
        IconSetName::Added(x14::IconSetTypeMember::NoIcons) => Ok(None),
        IconSetName::Added(
            x14::IconSetTypeMember::Value3Stars | x14::IconSetTypeMember::Value3Triangles,
        )
        | IconSetName::Standard(
            IconSetTypeMember::Value3Arrows
            | IconSetTypeMember::Value3ArrowsGray
            | IconSetTypeMember::Value3Flags
            | IconSetTypeMember::Value3Signs
            | IconSetTypeMember::Value3Symbols
            | IconSetTypeMember::Value3Symbols2
            | IconSetTypeMember::Value3TrafficLights1
            | IconSetTypeMember::Value3TrafficLights2,
        ) => Ok(Some(3)),
        IconSetName::Standard(
            IconSetTypeMember::Value4Arrows
            | IconSetTypeMember::Value4ArrowsGray
            | IconSetTypeMember::Value4Rating
            | IconSetTypeMember::Value4RedToBlack
            | IconSetTypeMember::Value4TrafficLights,
        ) => Ok(Some(4)),
        IconSetName::Added(x14::IconSetTypeMember::Value5Boxes)
        | IconSetName::Standard(
            IconSetTypeMember::Value5Arrows
            | IconSetTypeMember::Value5ArrowsGray
            | IconSetTypeMember::Value5Quarters
            | IconSetTypeMember::Value5Rating,
        ) => Ok(Some(5)),
        IconSetName::Added(_) | IconSetName::Standard(_) => Err(Miss::No),
    }
}

/// A data bar's length the `xsd:unsignedInt` `stated` gives in percent, or `default` percent when
/// it gives none, in [`WHOLE`].
fn length(stated: Option<&str>, default: u32) -> Result<u32, Miss> {
    stated
        .map_or(Ok(default), |text| text.trim().parse().ok().ok_or(Miss::No))?
        .checked_mul(WHOLE / 100)
        .ok_or(Miss::No)
}

/// Whether `tokens` match every character of `text`.
fn matches(tokens: &[Token], text: &[char]) -> bool {
    let (mut token, mut at) = (0, 0);
    // The token after the last run met, and the character that run's match ends at.
    let mut retry: Option<(usize, usize)> = None;
    while at < text.len() {
        match tokens.get(token) {
            Some(Token::Run) => {
                token += 1;
                retry = Some((token, at));
            }
            Some(Token::Any) => {
                token += 1;
                at += 1;
            }
            Some(Token::Character(expected)) if text.get(at) == Some(expected) => {
                token += 1;
                at += 1;
            }
            _ => {
                let Some((after, end)) = retry else {
                    return false;
                };
                token = after;
                at = end + 1;
                retry = Some((after, at));
            }
        }
    }
    tokens
        .get(token..)
        .is_some_and(|rest| rest.iter().all(|left| *left == Token::Run))
}

/// Where `number` puts the newer data bar `newer` ([MS-XLSX] section 2.6.30). Its defaults are
/// those of section 2.6.30's schema: `minLength` 10, `maxLength` 90, `showValue` true, `border`
/// false, `gradient` true, `direction` `context`, `negativeBarColorSameAsPositive` false,
/// `negativeBarBorderColorSameAsPositive` true and `axisPosition` `automatic`.
fn newer_bar<'rule>(
    newer: &'rule Newer<'rule>,
    range: &Range<'_>,
    number: &Exact,
) -> Result<Bar<'rule>, Miss> {
    if !displayed(Source::Newer(newer))? {
        return Err(Miss::No);
    }
    let data_bar = newer.rule.data_bar.as_deref().ok_or(Miss::No)?;
    let [first, second] = data_bar.cfvo.as_slice() else {
        return Err(Miss::No);
    };
    let low = newer_threshold(range, first)?;
    let high = newer_threshold(range, second)?;
    let min_length = length(data_bar.min_length.as_deref(), 10)?;
    let max_length = length(data_bar.max_length.as_deref(), 90)?;
    let axis_position = data_bar
        .axis_position
        .as_ref()
        .map_or(Ok(DataBarAxisPositionMember::Automatic), |stated| {
            stated.value().ok().ok_or(Miss::No)
        })?;
    let direction = data_bar
        .direction
        .as_ref()
        .map_or(Ok(DataBarDirectionMember::Context), |stated| {
            stated.value().ok().ok_or(Miss::No)
        })?;
    let color = newer
        .colors
        .fill
        .as_ref()
        .or_else(|| Some(&*newer.paired?.data_bar.as_deref()?.color))
        .ok_or(Miss::No)?;
    let length = stretch(number, &low, &high, min_length, max_length);
    let unaxed = axis_position == DataBarAxisPositionMember::None && number.signum() >= 0;
    Ok(Bar {
        axis: (axis_position == DataBarAxisPositionMember::Middle).then_some(WHOLE / 2),
        axis_color: newer.colors.axis.as_ref(),
        axis_position: Some(axis_position),
        border: Some(flag(data_bar.border.as_deref(), false)?),
        border_color: newer.colors.border.as_ref(),
        color,
        direction: Some(direction),
        ends: unaxed.then_some([0, length]),
        gradient: Some(flag(data_bar.gradient.as_deref(), true)?),
        high: high.to_f64(),
        length,
        low: low.to_f64(),
        max_length,
        min_length,
        negative_bar_border_color_same_as_positive: Some(flag(
            data_bar
                .negative_bar_border_color_same_as_positive
                .as_deref(),
            true,
        )?),
        negative_bar_color_same_as_positive: Some(flag(
            data_bar.negative_bar_color_same_as_positive.as_deref(),
            false,
        )?),
        negative_border_color: newer.colors.negative_border.as_ref(),
        negative_fill_color: newer.colors.negative_fill.as_ref(),
        show_value: flag(data_bar.show_value.as_deref(), true)?,
        value: number.to_f64(),
    })
}

/// The `x14:conditionalFormatting`s of `worksheet`'s extension list, in document order, each
/// read from the `x14:conditionalFormattings` an `ext` holds ([MS-XLSX] section 2.2.4.12).
fn newer_formattings(worksheet: &Worksheet) -> Vec<x14::ConditionalFormatting> {
    worksheet
        .future_feature_data_storage_area
        .iter()
        .flat_map(|list| extension_elements(&list.extension, "conditionalFormattings"))
        .flat_map(|element| x14::ConditionalFormattings::read(element).conditional_formatting)
        .collect()
}

/// The icon `number` takes in the newer icon set `newer` ([MS-XLSX] section 2.6.28): "There MUST
/// be greater than or equal to three cfvo elements and MUST be less than or equal to five", as
/// many as the set has icons, or, for a custom set, as many as its `x14:cfIcon`s, "If this value
/// is "true", there MUST be the same number of cfIcon elements as cfvo elements".
fn newer_icon(newer: &Newer<'_>, range: &Range<'_>, number: &Exact) -> Result<Icon, Miss> {
    if !displayed(Source::Newer(newer))? {
        return Err(Miss::No);
    }
    let set_node = newer.rule.icon_set.as_deref().ok_or(Miss::No)?;
    let set = set_node.icon_set.as_ref().map_or(
        Ok(IconSetName::Standard(
            IconSetTypeMember::Value3TrafficLights1,
        )),
        |stated| stated.value().ok().and_then(set_name).ok_or(Miss::No),
    )?;
    let custom = flag(set_node.custom.as_deref(), false)?;
    let objects = &set_node.cfvo;
    let count = objects.len();
    let fits = if custom {
        set_node.cf_icon.len() == count && (3..=5).contains(&count)
    } else {
        icons(set)?.map_or_else(|| (3..=5).contains(&count), |known| known == count)
    };
    if !fits {
        return Err(Miss::No);
    }
    let percent = flag(set_node.percent.as_deref(), true)?;
    let reverse = if custom {
        false
    } else {
        flag(set_node.reverse.as_deref(), false)?
    };
    let show_value = flag(set_node.show_value.as_deref(), true)?;
    let reached = passed(number, objects, |object| {
        Ok((newer_threshold(range, object)?, object.gte.as_deref()))
    })?;
    let index = if reverse {
        count - 1 - reached
    } else {
        reached
    };
    let shown = if custom {
        custom_icon(set_node.cf_icon.get(index).ok_or(Miss::No)?)?
    } else {
        icons(set)?.map(|_| SetIcon { id: index, set })
    };
    Ok(Icon {
        index,
        percent,
        reverse,
        set,
        show_value,
        shown,
    })
}

/// The value a newer threshold `object` stands for in `range` ([MS-XLSX] sections 2.6.26 and
/// 2.7.9). Its `X` is the number its `xm:f` states: "If the f element in the parent `CT_Cfvo`
/// element is absent, then the value of X is 0". The types the standard has are read as the
/// standard's, and `formula` is "X, or if the f element is formed by the numerical-constant rule
/// alone ..., the formula is ignored and X is 0". `autoMin` is "The smaller of zero or the
/// minimum value from the range of cells that the conditional formatting rule applies to", and
/// `autoMax` "The larger of zero or the maximum value from the range of cells".
fn newer_threshold(range: &Range<'_>, object: &Cfvo) -> Result<Exact, Miss> {
    let kind = object
        .r#type
        .as_ref()
        .and_then(|stated| stated.value().ok())
        .ok_or(Miss::No)?;
    let lowest = range.numbers.first().ok_or(Miss::No)?;
    let highest = range.numbers.last().ok_or(Miss::No)?;
    let stated = || match object.f.as_deref().map(|formula| constant(&formula.value)) {
        None => Ok(Exact::integer(0)),
        Some(Some(Constant::Number(number, _))) => Ok(number),
        Some(Some(Constant::Boolean(_) | Constant::Text(_))) => Err(Miss::No),
        Some(None) => Err(Miss::Formula(None)),
    };
    match kind {
        CfvoTypeMember::AutoMax => Ok(highest.clone().max(Exact::integer(0))),
        CfvoTypeMember::AutoMin => Ok(lowest.clone().min(Exact::integer(0))),
        CfvoTypeMember::Formula => match object.f.as_deref() {
            Some(formula) if constant(&formula.value).is_none() => {
                formula_threshold(Some(&formula.value), range)
            }
            _ => stated().map(|_ignored| Exact::integer(0)),
        },
        CfvoTypeMember::Max => Ok(highest.clone()),
        CfvoTypeMember::Min => Ok(lowest.clone()),
        CfvoTypeMember::Num => stated(),
        CfvoTypeMember::Percent => Ok(part_way(lowest, highest, &stated()?)),
        CfvoTypeMember::Percentile => percentile(&range.numbers, &stated()?),
        _ => Err(Miss::No),
    }
}

/// The operand of a `cellIs` rule that `formula` writes: a constant, or the formula worked out
/// for `cell`.
fn operand<'rule>(
    formula: &'rule str,
    range: &Range<'_>,
    cell: CellReference,
) -> Result<Constant<'rule>, Miss> {
    if let Some(found) = constant(formula) {
        return Ok(found);
    }
    let worked = range.worked.ok_or(Miss::Formula(None))?;
    let first = range.first.ok_or(Miss::No)?;
    match worked
        .calculation
        .worked(formula, worked.sheet, first, cell)
        .map_err(|why| Miss::Formula(Some(why)))?
    {
        Calculated::Blank => Ok(Constant::Number(Exact::integer(0), Cow::Borrowed("0"))),
        Calculated::Boolean(logical) => Ok(Constant::Boolean(logical)),
        Calculated::Number(number) => {
            calculated_number(number).map(|(exact, text)| Constant::Number(exact, Cow::Owned(text)))
        }
        Calculated::Text(text) => Ok(Constant::Text(text)),
        Calculated::Error(_) => Err(Miss::No),
    }
}

/// The value `percent` percent of the way from `lowest` to `highest`.
fn part_way(lowest: &Exact, highest: &Exact, percent: &Exact) -> Exact {
    lowest.plus(&highest.minus(lowest).times(percent).scaled(-2))
}

/// The index of the last threshold of `objects`, past the first, that `number` passes, each
/// placed by `place` with its `gte` as it is reached: at or above it, or above it alone when its
/// `gte` is 0; 0 when it passes none.
fn passed<'object, T, P>(number: &Exact, objects: &'object [T], place: P) -> Result<usize, Miss>
where
    P: Fn(&'object T) -> Result<(Exact, Option<&'object str>), Miss>,
{
    let mut index = 0;
    for (at, object) in objects.iter().enumerate().skip(1) {
        let (bound, gte) = place(object)?;
        let passes = match number.cmp(&bound) {
            Ordering::Greater => true,
            Ordering::Equal => flag(gte, true)?,
            Ordering::Less => false,
        };
        if passes {
            index = at;
        }
    }
    Ok(index)
}

/// The value of `numbers`, ascending and not empty, at `percent` percent as PERCENTILE works it
/// out (section 18.17.7.248): "If k is not a multiple of 1/(n - 1), PERCENTILE interpolates to
/// determine the value at the kth percentile", between the two values about place k(n - 1)
/// counted from 0; [`Miss::No`] for a percent outside 0 to 100, for which PERCENTILE gives
/// `#NUM!`.
fn percentile(numbers: &[Exact], percent: &Exact) -> Result<Exact, Miss> {
    if percent.signum() < 0 || *percent > Exact::integer(100) {
        return Err(Miss::No);
    }
    let last = Exact::count(numbers.len().checked_sub(1).ok_or(Miss::No)?);
    let place = percent.times(&last).scaled(-2);
    let below = place.floor().ok_or(Miss::No)?;
    let index = usize::try_from(below).ok().ok_or(Miss::No)?;
    let lower = numbers.get(index).ok_or(Miss::No)?;
    let Some(upper) = numbers.get(index + 1) else {
        return Ok(lower.clone());
    };
    let fraction = place.minus(&Exact::integer(i128::from(below)));
    Ok(lower.plus(&upper.minus(lower).times(&fraction)))
}

/// Where `number` puts the data bar `rule` (section 18.3.1.28).
fn plain_bar<'rule>(
    rule: &'rule ConditionalFormattingRule,
    range: &Range<'_>,
    number: &Exact,
) -> Result<Bar<'rule>, Miss> {
    let data_bar = rule.data_bar.as_deref().ok_or(Miss::No)?;
    let [first, second] = data_bar.conditional_format_value_object.as_slice() else {
        return Err(Miss::No);
    };
    let low = threshold(range, first)?;
    let high = threshold(range, second)?;
    let min_length = length(data_bar.min_length.as_deref(), 10)?;
    let max_length = length(data_bar.max_length.as_deref(), 90)?;
    let show_value = flag(data_bar.show_value.as_deref(), true)?;
    let length = stretch(number, &low, &high, min_length, max_length);
    Ok(Bar {
        axis: None,
        axis_color: None,
        axis_position: None,
        border: None,
        border_color: None,
        color: &data_bar.color,
        direction: None,
        ends: Some([0, length]),
        gradient: None,
        high: high.to_f64(),
        length,
        low: low.to_f64(),
        max_length,
        min_length,
        negative_bar_border_color_same_as_positive: None,
        negative_bar_color_same_as_positive: None,
        negative_border_color: None,
        negative_fill_color: None,
        show_value,
        value: number.to_f64(),
    })
}

/// The icon `number` takes in the icon set `rule` (section 18.3.1.49).
fn plain_icon(
    rule: &ConditionalFormattingRule,
    range: &Range<'_>,
    number: &Exact,
) -> Result<Icon, Miss> {
    let set_node = rule.icon_set.as_deref().ok_or(Miss::No)?;
    let set = set_node
        .icon_set
        .as_ref()
        .map_or(Ok(IconSetTypeMember::Value3TrafficLights1), |stated| {
            stated.value().ok().ok_or(Miss::No)
        })?;
    let count = icons(IconSetName::Standard(set))?.ok_or(Miss::No)?;
    let objects = &set_node.conditional_format_value_object;
    if objects.len() != count {
        return Err(Miss::No);
    }
    let percent = flag(set_node.percent.as_deref(), true)?;
    let reverse = flag(set_node.reverse.as_deref(), false)?;
    let show_value = flag(set_node.show_value.as_deref(), true)?;
    let reached = passed(number, objects, |object| {
        Ok((threshold(range, object)?, object.gte.as_deref()))
    })?;
    let index = if reverse {
        count - 1 - reached
    } else {
        reached
    };
    Ok(Icon {
        index,
        percent,
        reverse,
        set: IconSetName::Standard(set),
        show_value,
        shown: Some(SetIcon {
            id: index,
            set: IconSetName::Standard(set),
        }),
    })
}

/// The `x14:id` a plain rule's extension list holds ([MS-XLSX] sections 2.2.4.12 and 2.4.28).
fn plain_id(rule: &ConditionalFormattingRule) -> Option<Box<str>> {
    let list = rule.future_feature_data_storage_area.as_deref()?;
    let element = extension_elements(&list.extension, "id").next()?;
    Some(x14::Id::read(element).value)
}

/// The `priority` `stated` gives; `None` for none it can read.
fn priority(stated: Option<&str>) -> Option<i64> {
    let text = stated?;
    text.trim().parse().ok()
}

/// Whether `one` and `other` are the same GUID, its hexadecimal digits in either case.
fn same_guid(one: &str, other: &str) -> bool {
    one.trim().eq_ignore_ascii_case(other.trim())
}

/// Where `number` is between the colours of the colour scale `source` (section 18.3.1.16;
/// [MS-XLSX] section 2.6.29).
fn scale<'rule>(
    source: Source<'rule>,
    range: &Range<'_>,
    number: &Exact,
) -> Result<Scaled<'rule>, Miss> {
    match source {
        Source::Newer(newer) => {
            if !displayed(source)? {
                return Err(Miss::No);
            }
            let color_scale = newer.rule.color_scale.as_deref().ok_or(Miss::No)?;
            scaled(
                range,
                &color_scale.cfvo,
                &newer.colors.scale,
                number,
                newer_threshold,
            )
        }
        Source::Plain(rule) => {
            let color_scale = rule.color_scale.as_deref().ok_or(Miss::No)?;
            scaled(
                range,
                &color_scale.conditional_format_value_object,
                &color_scale.data_bar_color,
                number,
                threshold,
            )
        }
    }
}

/// Where `number` is between `colors`, two or three, each at the threshold of `objects` that
/// `place` places in `range`.
fn scaled<'rule, T>(
    range: &Range<'_>,
    objects: &[T],
    colors: &'rule [DataBarColor],
    number: &Exact,
    place: fn(&Range<'_>, &T) -> Result<Exact, Miss>,
) -> Result<Scaled<'rule>, Miss> {
    if !(2..=3).contains(&objects.len()) || colors.len() != objects.len() {
        return Err(Miss::No);
    }
    let thresholds: Vec<Exact> = objects
        .iter()
        .map(|object| place(range, object))
        .collect::<Result<_, _>>()?;
    let last = thresholds.len() - 1;
    let between = |from: usize, share: u32| {
        Some(Scaled {
            from: colors.get(from)?,
            share,
            to: colors.get(from + 1)?,
        })
    };
    let placed = if thresholds.first().is_some_and(|first| number <= first) {
        between(0, 0)
    } else if thresholds.last().is_some_and(|end| number >= end) {
        between(last - 1, WHOLE)
    } else {
        thresholds
            .windows(2)
            .position(|pair| matches!(pair, [low, high] if low <= number && number <= high))
            .and_then(|from| {
                let low = thresholds.get(from)?;
                let high = thresholds.get(from + 1)?;
                between(from, share(&number.minus(low), &high.minus(low), WHOLE))
            })
    };
    placed.ok_or(Miss::No)
}

/// The serial date-time of `date` in the date system `system`, its time of day to
/// [`TIME_PLACES`] decimal places, a half up.
fn serial(date: DateTime, system: DateSystem) -> Option<Exact> {
    let day = system.serial_day(Day::of(date).days)?;
    let seconds =
        (i128::from(date.hour) * 60 + i128::from(date.minute)) * 60 + i128::from(date.second);
    let nanoseconds = seconds * 1_000_000_000 + i128::from(date.nanosecond);
    let places = 10_i128.checked_pow(TIME_PLACES)?;
    let fraction = (nanoseconds.checked_mul(places)?.checked_mul(2)? + DAY) / (2 * DAY);
    Some(
        Exact::integer(i128::from(day))
            .plus(&Exact::integer(fraction).scaled(-i64::from(TIME_PLACES))),
    )
}

/// The name of the newer set `member`: the standard's when the standard lists it.
fn set_name(member: x14::IconSetTypeMember) -> Option<IconSetName> {
    IconSetType::value_of(member.as_str())
        .map(IconSetName::Standard)
        .or_else(|| {
            matches!(
                member,
                x14::IconSetTypeMember::NoIcons
                    | x14::IconSetTypeMember::Value3Stars
                    | x14::IconSetTypeMember::Value3Triangles
                    | x14::IconSetTypeMember::Value5Boxes
            )
            .then_some(IconSetName::Added(member))
        })
}

/// The `dxf` of the standard holding what the newer `x14:dxf` `dxf` holds: [MS-XLSX] section
/// 2.6.27 gives it the type `x:CT_Dxf`, the standard's (section 18.8.14).
fn standard_format(dxf: &Dxf) -> Formatting {
    let mut format = Formatting::default();
    format.alignment.clone_from(&dxf.alignment);
    format.border.clone_from(&dxf.border);
    format.fill.clone_from(&dxf.fill);
    format.font.clone_from(&dxf.font);
    format
        .future_feature_data_storage_area
        .clone_from(&dxf.future_feature_data_storage_area);
    format.number_format.clone_from(&dxf.number_format);
    format
        .protection_properties
        .clone_from(&dxf.protection_properties);
    format
}

/// A data bar's length in [`WHOLE`] for `number`: `shortest` at `low`, `longest` at `high`, and
/// the share of the way between them in between (section 18.3.1.28).
fn stretch(number: &Exact, low: &Exact, high: &Exact, shortest: u32, longest: u32) -> u32 {
    let part = number.minus(low);
    let whole = high.minus(low);
    if longest >= shortest {
        shortest + share(&part, &whole, longest - shortest)
    } else {
        shortest - share(&part, &whole, shortest - longest)
    }
}

/// The value a threshold `object` stands for in `range` (sections 18.3.1.11 and 18.18.13).
fn threshold(range: &Range<'_>, object: &ConditionalFormatValueObject) -> Result<Exact, Miss> {
    let kind = object
        .r#type
        .as_ref()
        .and_then(|stated| stated.value().ok())
        .ok_or(Miss::No)?;
    let lowest = range.numbers.first().ok_or(Miss::No)?;
    let highest = range.numbers.last().ok_or(Miss::No)?;
    let stated = || match constant(object.val.as_deref().ok_or(Miss::No)?) {
        Some(Constant::Number(number, _)) => Ok(number),
        Some(Constant::Boolean(_) | Constant::Text(_)) => Err(Miss::No),
        None => Err(Miss::Formula(None)),
    };
    match kind {
        ConditionalFormatValueObjectTypeMember::Formula => {
            formula_threshold(object.val.as_deref(), range)
        }
        ConditionalFormatValueObjectTypeMember::Max => Ok(highest.clone()),
        ConditionalFormatValueObjectTypeMember::Min => Ok(lowest.clone()),
        ConditionalFormatValueObjectTypeMember::Num => stated(),
        ConditionalFormatValueObjectTypeMember::Percent => {
            Ok(part_way(lowest, highest, &stated()?))
        }
        ConditionalFormatValueObjectTypeMember::Percentile => {
            percentile(&range.numbers, &stated()?)
        }
        _ => Err(Miss::No),
    }
}

/// Whether the rule `containsText`, `notContainsText`, `beginsWith` or `endsWith`, `kind`, holds
/// for `value` (section 18.18.12): SEARCH for the first two, LEFT and RIGHT compared for the
/// others, with the rule's `text`.
fn text_rule(
    rule: &Attributes<'_>,
    kind: ConditionalFormatTypeMember,
    value: &Value<'_>,
) -> Result<bool, Miss> {
    let wanted = rule.text.ok_or(Miss::No)?;
    let text = value.text();
    let lower = || text.as_deref().map(str::to_lowercase);
    Ok(match kind {
        ConditionalFormatTypeMember::BeginsWith => {
            lower().is_some_and(|cell| cell.starts_with(&wanted.to_lowercase()))
        }
        ConditionalFormatTypeMember::ContainsText => {
            text.as_deref().is_some_and(|cell| found(wanted, cell))
        }
        ConditionalFormatTypeMember::EndsWith => {
            lower().is_some_and(|cell| cell.ends_with(&wanted.to_lowercase()))
        }
        ConditionalFormatTypeMember::NotContainsText | _ => {
            !text.as_deref().is_some_and(|cell| found(wanted, cell))
        }
    })
}

/// Whether `timePeriod` holds for `value` (section 18.18.82) on `today`: by the day of its
/// number in `today`'s date system, or of a date cell's date. "The last seven days" are today and
/// the six days before it, and a week runs from Sunday to Saturday, as WEEKDAY numbers the days
/// when given no flag (section 18.17.7.344); officekit's reading, which the standard does not
/// state.
fn time_period(
    rule: &Attributes<'_>,
    value: &Value<'_>,
    today: Option<Serial>,
) -> Result<bool, Miss> {
    let period = rule
        .time_period
        .and_then(|stated| stated.value().ok())
        .ok_or(Miss::No)?;
    if value.number().is_none() {
        return Ok(false);
    }
    let serial = today.ok_or(Miss::Today)?;
    let now = date_time(&serial.day.to_string(), serial.system)
        .map(Day::of)
        .ok_or(Miss::No)?;
    let found = match value {
        Value::Date(date, ..) => Some(Day::of(*date)),
        Value::Number(_, text) => date_time(text, serial.system).map(Day::of),
        Value::Blank | Value::Boolean(_) | Value::Error | Value::Text(_) => None,
    };
    let Some(day) = found else {
        return Ok(false);
    };
    let sunday = now.days - (now.days + 4).rem_euclid(7);
    let within = |first: i64, last: i64| (first..=last).contains(&day.days);
    Ok(match period {
        TimePeriodTypesMember::Last7Days => within(now.days - 6, now.days),
        TimePeriodTypesMember::LastMonth => day.months == now.months - 1,
        TimePeriodTypesMember::LastWeek => within(sunday - 7, sunday - 1),
        TimePeriodTypesMember::NextMonth => day.months == now.months + 1,
        TimePeriodTypesMember::NextWeek => within(sunday + 7, sunday + 13),
        TimePeriodTypesMember::ThisMonth => day.months == now.months,
        TimePeriodTypesMember::ThisWeek => within(sunday, sunday + 6),
        TimePeriodTypesMember::Today => day.days == now.days,
        TimePeriodTypesMember::Tomorrow => day.days == now.days + 1,
        TimePeriodTypesMember::Yesterday => day.days == now.days - 1,
        _ => return Err(Miss::No),
    })
}

/// Whether `top10` holds for `value` (section 18.3.1.10): among the `rank` greatest numbers of the
/// range, or the least when `bottom` is 1, or `rank` percent of them when `percent` is 1, the
/// count rounded down; a number equal to the last counted is among them.
fn top10(rule: &Attributes<'_>, range: &Range<'_>, value: &Value<'_>) -> Result<bool, Miss> {
    let rank: u32 = rule
        .rank
        .and_then(|text| text.trim().parse().ok())
        .ok_or(Miss::No)?;
    let percent = flag(rule.percent, false)?;
    let bottom = flag(rule.bottom, false)?;
    let Some(number) = value.number() else {
        return Ok(false);
    };
    let numbers = &range.numbers;
    let total = numbers.len();
    let wanted = if percent {
        total as u128 * u128::from(rank) / 100
    } else {
        u128::from(rank)
    };
    let counted = usize::try_from(wanted).unwrap_or(total).min(total);
    if counted == 0 {
        return Ok(false);
    }
    Ok(if bottom {
        numbers.get(counted - 1).is_some_and(|last| number <= last)
    } else {
        numbers
            .get(numbers.len() - counted)
            .is_some_and(|last| number >= last)
    })
}

/// Every rule of both lists, in the order they are tried, and the rules of the extension list
/// `extended`, whose ranges follow the standard's. A newer rule with no `priority` whose `id` a
/// plain rule's `x14:id` names takes that plain rule's place and priority, and the plain rule is
/// left out ([MS-XLSX] section 2.6.27); any other newer rule is a rule of its own.
fn tried<'sheet>(
    worksheet: &'sheet Worksheet,
    extended: Vec<x14::ConditionalFormatting>,
) -> (Vec<Entry<'sheet>>, Vec<Newer<'sheet>>) {
    let mut entries: Vec<Entry<'sheet>> = worksheet
        .conditional_formatting
        .iter()
        .enumerate()
        .flat_map(|(range, formatting)| {
            formatting.rule.iter().map(move |rule| Entry {
                priority: priority(rule.priority.as_deref()),
                range,
                rule: Held::Plain(rule),
            })
        })
        .collect();
    // The `x14:id` of each plain rule a newer one has not taken yet, by its entry.
    let mut ids: Vec<Option<Box<str>>> = entries
        .iter()
        .map(|entry| match entry.rule {
            Held::Plain(rule) => plain_id(rule),
            Held::Newer(_) => None,
        })
        .collect();
    let mut newer = Vec::new();
    let first_range = worksheet.conditional_formatting.len();
    for (offset, formatting) in extended.into_iter().enumerate() {
        let range = first_range + offset;
        for rule in formatting.cf_rule {
            let own = priority(rule.priority.as_deref());
            let taken = rule.id.as_deref().filter(|_| own.is_none()).and_then(|id| {
                ids.iter()
                    .position(|kept| kept.as_deref().is_some_and(|plain| same_guid(plain, id)))
            });
            let replaced = taken.and_then(|index| match entries.get(index)?.rule {
                Held::Plain(plain) => Some((index, plain)),
                Held::Newer(_) => None,
            });
            let at = newer.len();
            newer.push(Newer::new(rule, replaced.map(|(_, plain)| plain)));
            if let Some((index, _)) = replaced
                && let Some(entry) = entries.get_mut(index)
            {
                entry.range = range;
                entry.rule = Held::Newer(at);
                if let Some(id) = ids.get_mut(index) {
                    *id = None;
                }
            } else {
                entries.push(Entry {
                    priority: own,
                    range,
                    rule: Held::Newer(at),
                });
            }
        }
    }
    entries.sort_by(|first, second| match (first.priority, second.priority) {
        (Some(one), Some(other)) => one.cmp(&other),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    });
    (entries, newer)
}
