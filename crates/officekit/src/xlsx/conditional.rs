//! Which conditional format rules hold for a cell, and where its value is between a scale's
//! thresholds.
//!
//! The rules are ECMA-376 Part 1's: sections 18.3.1.10, 18.3.1.11, 18.3.1.16, 18.3.1.18,
//! 18.3.1.28 and 18.3.1.49 write a worksheet's conditional formats.
//!
//! The rules that cover a cell are tried in ascending `priority`: "Lower numeric values are higher
//! priority than higher numeric values, where 1 is the highest priority". Two rules of one priority
//! are tried in document order, and a rule with no priority it can read is tried last and does not
//! hold. The list ends at `stopIfTrue`: "If this flag is 1, no rules with lower priority shall be
//! applied over this rule, when this rule evaluates to true."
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
//! is no constant, gives [`Holds::NeedsFormula`]. officekit's formula module is not called here:
//! a caller asks it and passes nothing back in.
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

use alloc::collections::BTreeMap;
use core::cmp::Ordering;
use core::ptr;

use officekit_markup::spreadsheet::{
    ConditionalFormatOperatorsMember, ConditionalFormatTypeMember, ConditionalFormatValueObject,
    ConditionalFormatValueObjectTypeMember, ConditionalFormattingRule, DataBarColor,
    IconSetTypeMember, ReferenceSequence, TimePeriodTypesMember, Worksheet,
};
use officekit_xml::values::DateTime;
use officekit_xml::values::parse::{boolean, date_time as iso_date_time};

use self::exact::{Exact, share};
use crate::xlsx::number_format::{DAY, DateSystem, date_time, days_from_civil};
use crate::xlsx::reference::{Area, CellReference, LAST_ROW, area, cell as cell_reference};
use crate::xlsx::value::{CellContent, SharedStrings, content};

/// The decimal places a date cell's time of day is given in its serial date-time, past a
/// double's precision.
const TIME_PLACES: u32 = 20;

/// A share's whole, as `ST_Percentage` counts a percentage (section 20.1.10.40): a thousandth of
/// a percent is 1, and 100 percent is 100,000.
pub const WHOLE: u32 = 100_000;

/// Where a data bar puts a cell's value (section 18.3.1.28).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Bar<'sheet> {
    /// The bar's colour, as the file states it.
    pub color: &'sheet DataBarColor,
    /// The bar's length, a share of the cell's width in [`WHOLE`]: "minLength + (cell value -
    /// minimum value in the range) / (maximum value in the range - minimum value in the range) *
    /// (maxLength - minLength)", with the two thresholds for the minimum and the maximum, and
    /// `minLength` and `maxLength` 10 and 90 percent when absent. A value at or below the first
    /// threshold is at `minLength`, one at or above the second at `maxLength`.
    pub length: u32,
    /// `showValue`: whether the cell shows its value; true when absent.
    pub show_value: bool,
}

/// The conditional formats of a worksheet, ready to answer for a cell. The values of each range
/// are read once, when it is made.
#[derive(Clone, Debug)]
pub struct Conditional<'sheet> {
    /// Every rule, in the order rules are tried.
    entries: Vec<Entry<'sheet>>,
    /// What each `conditionalFormatting` reads of its range, in document order.
    ranges: Vec<Range>,
    /// The value of each stored cell inside a range, by its row and its column.
    values: BTreeMap<(u32, u32), Value<'sheet>>,
}

impl<'sheet> Conditional<'sheet> {
    /// Where the value of `cell` puts a data bar `rule` (section 18.3.1.28). `None` when `rule` is
    /// no `dataBar` of the sheet, does not cover `cell`, or cannot be read, when `cell` holds no
    /// number, and when a threshold is a formula, for which [`rules`](Self::rules) gives
    /// [`Holds::NeedsFormula`].
    #[must_use = "this only returns the value"]
    pub fn bar(
        &self,
        rule: &ConditionalFormattingRule,
        cell: CellReference,
    ) -> Option<Bar<'sheet>> {
        let (entry, range, number) =
            self.drawn(rule, cell, ConditionalFormatTypeMember::DataBar)?;
        bar(entry.rule, range, number).ok()
    }

    /// The rule `rule` is, its range, and the number of `cell`, when `rule` is a rule of `kind` of
    /// the sheet that covers `cell`, and `cell` holds a number.
    fn drawn(
        &self,
        rule: &ConditionalFormattingRule,
        cell: CellReference,
        kind: ConditionalFormatTypeMember,
    ) -> Option<(&Entry<'sheet>, &Range, &Exact)> {
        let entry = self
            .entries
            .iter()
            .find(|entry| ptr::eq(entry.rule, rule))?;
        entry.priority?;
        if kind_of(entry.rule) != Some(kind) {
            return None;
        }
        let range = self.ranges.get(entry.range)?;
        if !range.covers(cell) {
            return None;
        }
        let number = self.values.get(&(cell.row, cell.column))?.number()?;
        Some((entry, range, number))
    }

    /// The icon an icon set `rule` gives the value of `cell` (section 18.3.1.49). `None` when
    /// `rule` is no `iconSet` of the sheet, does not cover `cell`, or cannot be read, when `cell`
    /// holds no number, and when a threshold is a formula, for which [`rules`](Self::rules) gives
    /// [`Holds::NeedsFormula`].
    #[must_use = "this only returns the value"]
    pub fn icon(&self, rule: &ConditionalFormattingRule, cell: CellReference) -> Option<Icon> {
        let (entry, range, number) =
            self.drawn(rule, cell, ConditionalFormatTypeMember::IconSet)?;
        icon(entry.rule, range, number).ok()
    }

    /// The conditional formats of `worksheet`, a shared string taken from `strings`, a date cell
    /// counted in the date system `system` of the workbook.
    #[must_use = "this only builds the value"]
    pub fn new(
        worksheet: &'sheet Worksheet,
        strings: &'sheet SharedStrings,
        system: DateSystem,
    ) -> Self {
        let mut ranges: Vec<Range> = worksheet
            .conditional_formatting
            .iter()
            .map(|formatting| Range::new(formatting.sqref.as_ref()))
            .collect();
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
        for range in &mut ranges {
            range.numbers.sort();
        }
        let mut entries: Vec<Entry<'sheet>> = worksheet
            .conditional_formatting
            .iter()
            .enumerate()
            .flat_map(|(range, formatting)| {
                formatting.rule.iter().map(move |rule| Entry {
                    priority: rule
                        .priority
                        .as_deref()
                        .and_then(|text| text.trim().parse().ok()),
                    range,
                    rule,
                })
            })
            .collect();
        entries.sort_by(|first, second| match (first.priority, second.priority) {
            (Some(one), Some(other)) => one.cmp(&other),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        });
        Self {
            entries,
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
    pub fn rules(&self, cell: CellReference, today: Option<Serial>) -> Vec<Outcome<'sheet>> {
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
            let holds = if entry.priority.is_some() {
                holds(range, entry, value, today)
            } else {
                Holds::No
            };
            outcomes.push(Outcome {
                differential: entry
                    .rule
                    .dxf_id
                    .as_ref()
                    .and_then(|index| index.value().ok())
                    .and_then(|index| u32::try_from(index).ok()),
                holds,
                rule: entry.rule,
            });
            if holds == Holds::Yes && flag(entry.rule.stop_if_true.as_deref(), false) == Ok(true) {
                break;
            }
        }
        outcomes
    }

    /// Where the value of `cell` is between the colours of a colour scale `rule` (section
    /// 18.3.1.16). `None` when `rule` is no `colorScale` of the sheet, does not cover `cell`, or
    /// cannot be read, when `cell` holds no number, and when a threshold is a formula, for which
    /// [`rules`](Self::rules) gives [`Holds::NeedsFormula`].
    #[must_use = "this only returns the value"]
    pub fn scale(
        &self,
        rule: &ConditionalFormattingRule,
        cell: CellReference,
    ) -> Option<Scaled<'sheet>> {
        let (entry, range, number) =
            self.drawn(rule, cell, ConditionalFormatTypeMember::ColorScale)?;
        scale(entry.rule, range, number).ok()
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
    /// It holds. A `colorScale`, a `dataBar` or an `iconSet` holds for every number it can place;
    /// what it draws is asked of [`Conditional::scale`], [`Conditional::bar`] and
    /// [`Conditional::icon`].
    Yes,
}

/// The icon an icon set gives a cell's value (section 18.3.1.49).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Icon {
    /// The icon the value takes, from 0 for the set's first: the greatest whose threshold the
    /// value passes, at or above it, or above it alone when the threshold's `gte` is 0 ("0
    /// indicates 'greater than' is used instead of 'greater than or equal to'"); 0 when it passes
    /// none. Counted from the set's last when `reverse`.
    pub index: usize,
    /// `percent`: "whether the thresholds indicate percentile values, instead of number values";
    /// true when absent. Each threshold's own type places it.
    pub percent: bool,
    /// `reverse`: "If 1, reverses the default order of the icons in this icon set"; false when
    /// absent.
    pub reverse: bool,
    /// The set (`ST_IconSetType`, section 18.18.42); `3TrafficLights1` when absent.
    pub set: IconSetTypeMember,
    /// `showValue`: whether the cell shows its value; true when absent.
    pub show_value: bool,
}

/// A rule that covers a cell, and whether it holds for it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Outcome<'sheet> {
    /// The rule's `dxfId`, "an index to a dxf element in the Styles Part"; `None` when it states
    /// none it can read.
    pub differential: Option<u32>,
    /// Whether the rule holds.
    pub holds: Holds,
    /// The rule.
    pub rule: &'sheet ConditionalFormattingRule,
}

/// Where a cell's value is between two colours of a colour scale (section 18.3.1.16): "The first
/// `<cfvo>` element corresponds with the first `<color>` definition, and so on".
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Scaled<'sheet> {
    /// The colour of the threshold at or below the value, as the file states it.
    pub from: &'sheet DataBarColor,
    /// The value's share of the way from `from`'s threshold to `to`'s, in [`WHOLE`]: a value
    /// below the first threshold is at the first colour, 0, and one above the last at the last,
    /// [`WHOLE`].
    pub share: u32,
    /// The colour of the threshold at or above the value, as the file states it.
    pub to: &'sheet DataBarColor,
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

/// A formula that is one constant (section 18.17.2.1).
enum Constant<'rule> {
    Boolean(bool),
    /// A number, and its text as the formula writes it.
    Number(Exact, &'rule str),
    Text(String),
}

impl Constant<'_> {
    /// Its text, as a text operator reads it.
    fn text(&self) -> String {
        match self {
            Self::Boolean(true) => "TRUE".to_owned(),
            Self::Boolean(false) => "FALSE".to_owned(),
            Self::Number(_, written) => (*written).to_owned(),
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
    /// The rule's `priority`; `None` when it states none it can read.
    priority: Option<i64>,
    range: usize,
    rule: &'sheet ConditionalFormattingRule,
}

/// A value as unique and duplicate values compare it: text without regard to case.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Key {
    Boolean(bool),
    Number(Exact),
    Text(String),
}

/// Why a rule gives no answer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Miss {
    /// It needs a formula worked out.
    Formula,
    /// It cannot be read.
    No,
    /// It needs today's date.
    Today,
}

/// What the rules of a `conditionalFormatting` read of its range.
#[derive(Clone, Debug, Default)]
struct Range {
    areas: Vec<Area>,
    /// How many cells hold each value.
    counts: BTreeMap<Key, usize>,
    /// The numbers, ascending once every cell is taken.
    numbers: Vec<Exact>,
    /// The sum of the squares of the numbers.
    squares: Exact,
    /// The sum of the numbers.
    sum: Exact,
}

impl Range {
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

    /// The range `sqref` names, each of its references an area; a reference that is none is
    /// passed over.
    fn new(sqref: Option<&ReferenceSequence>) -> Self {
        Self {
            areas: sqref.map_or_default(|sequence| {
                sequence
                    .0
                    .split([' ', '\t', '\n', '\r'])
                    .filter_map(area)
                    .collect()
            }),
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

/// Whether `aboveAverage` holds for `value` (section 18.3.1.10): above the average of the range's
/// numbers, or below it when `aboveAverage` is 0, the average itself included when
/// `equalAverage` is 1. "If a value is present for stdDev and the rule type = aboveAverage, then
/// this rule is automatically an "above or below N standard deviations" rule": the bound is that
/// many standard deviations above or below the average, the standard deviation of the
/// population, STDEVP (section 18.17.7.301), as the rule reads every value of its range; that
/// is officekit's reading, which the standard does not state.
fn above_average(
    rule: &ConditionalFormattingRule,
    range: &Range,
    value: &Value<'_>,
) -> Result<bool, Miss> {
    let above = flag(rule.above_average.as_deref(), true)?;
    let equal = flag(rule.equal_average.as_deref(), false)?;
    let deviations = rule
        .std_dev
        .as_deref()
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

/// Where `number` puts the data bar `rule` (section 18.3.1.28).
fn bar<'sheet>(
    rule: &'sheet ConditionalFormattingRule,
    range: &Range,
    number: &Exact,
) -> Result<Bar<'sheet>, Miss> {
    let data_bar = rule.data_bar.as_deref().ok_or(Miss::No)?;
    let [first, second] = data_bar.conditional_format_value_object.as_slice() else {
        return Err(Miss::No);
    };
    let low = threshold(range, first)?;
    let high = threshold(range, second)?;
    let shortest = length(data_bar.min_length.as_deref(), 10)?;
    let longest = length(data_bar.max_length.as_deref(), 90)?;
    let show_value = flag(data_bar.show_value.as_deref(), true)?;
    let part = number.minus(&low);
    let whole = high.minus(&low);
    let length = if longest >= shortest {
        shortest + share(&part, &whole, longest - shortest)
    } else {
        shortest - share(&part, &whole, shortest - longest)
    };
    Ok(Bar {
        color: &data_bar.color,
        length,
        show_value,
    })
}

/// Whether `cellIs` holds for `value` (sections 18.3.1.10 and 18.18.15), its operands each a
/// constant.
fn cell_is(rule: &ConditionalFormattingRule, value: &Value<'_>) -> Result<bool, Miss> {
    let operator = rule
        .operator
        .as_ref()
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
    let formulas = rule.formula.get(..needed).ok_or(Miss::No)?;
    let operands: Vec<Constant<'_>> = formulas
        .iter()
        .map(|formula| constant(&formula.value).ok_or(Miss::Formula))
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
    Exact::parse(text).map(|number| Constant::Number(number, text))
}

/// The boolean `stated` writes, or `default` when it writes none; [`Miss::No`] for a text that is
/// no boolean.
fn flag(stated: Option<&str>, default: bool) -> Result<bool, Miss> {
    stated.map_or(Ok(default), |text| boolean(text).ok_or(Miss::No))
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

/// Whether the rule `entry` holds for a cell of `range` that holds `value`.
fn holds(range: &Range, entry: &Entry<'_>, value: &Value<'_>, today: Option<Serial>) -> Holds {
    let rule = entry.rule;
    let Some(kind) = kind_of(rule) else {
        return Holds::No;
    };
    let answer = match kind {
        ConditionalFormatTypeMember::AboveAverage => above_average(rule, range, value),
        ConditionalFormatTypeMember::BeginsWith
        | ConditionalFormatTypeMember::ContainsText
        | ConditionalFormatTypeMember::EndsWith
        | ConditionalFormatTypeMember::NotContainsText => text_rule(rule, kind, value),
        ConditionalFormatTypeMember::CellIs => cell_is(rule, value),
        ConditionalFormatTypeMember::ColorScale => value
            .number()
            .map_or(Ok(false), |number| scale(rule, range, number).map(|_| true)),
        ConditionalFormatTypeMember::ContainsBlanks => Ok(value.is_blank()),
        ConditionalFormatTypeMember::ContainsErrors => Ok(matches!(value, Value::Error)),
        ConditionalFormatTypeMember::DataBar => value
            .number()
            .map_or(Ok(false), |number| bar(rule, range, number).map(|_| true)),
        ConditionalFormatTypeMember::DuplicateValues => Ok(range.count(value) > 1),
        ConditionalFormatTypeMember::Expression => Err(Miss::Formula),
        ConditionalFormatTypeMember::IconSet => value
            .number()
            .map_or(Ok(false), |number| icon(rule, range, number).map(|_| true)),
        ConditionalFormatTypeMember::NotContainsBlanks => Ok(!value.is_blank()),
        ConditionalFormatTypeMember::NotContainsErrors => Ok(!matches!(value, Value::Error)),
        ConditionalFormatTypeMember::TimePeriod => time_period(rule, value, today),
        ConditionalFormatTypeMember::Top10 => top10(rule, range, value),
        ConditionalFormatTypeMember::UniqueValues => Ok(range.count(value) == 1),
        _ => Err(Miss::No),
    };
    match answer {
        Ok(true) => Holds::Yes,
        Ok(false) | Err(Miss::No) => Holds::No,
        Err(Miss::Formula) => Holds::NeedsFormula,
        Err(Miss::Today) => Holds::NeedsToday,
    }
}

/// The icon `number` takes in the icon set `rule` (section 18.3.1.49).
fn icon(rule: &ConditionalFormattingRule, range: &Range, number: &Exact) -> Result<Icon, Miss> {
    let set_node = rule.icon_set.as_deref().ok_or(Miss::No)?;
    let set = set_node
        .icon_set
        .as_ref()
        .map_or(Ok(IconSetTypeMember::Value3TrafficLights1), |stated| {
            stated.value().ok().ok_or(Miss::No)
        })?;
    let icons = match set {
        IconSetTypeMember::Value3Arrows
        | IconSetTypeMember::Value3ArrowsGray
        | IconSetTypeMember::Value3Flags
        | IconSetTypeMember::Value3Signs
        | IconSetTypeMember::Value3Symbols
        | IconSetTypeMember::Value3Symbols2
        | IconSetTypeMember::Value3TrafficLights1
        | IconSetTypeMember::Value3TrafficLights2 => 3,
        IconSetTypeMember::Value4Arrows
        | IconSetTypeMember::Value4ArrowsGray
        | IconSetTypeMember::Value4Rating
        | IconSetTypeMember::Value4RedToBlack
        | IconSetTypeMember::Value4TrafficLights => 4,
        IconSetTypeMember::Value5Arrows
        | IconSetTypeMember::Value5ArrowsGray
        | IconSetTypeMember::Value5Quarters
        | IconSetTypeMember::Value5Rating => 5,
        _ => return Err(Miss::No),
    };
    let objects = &set_node.conditional_format_value_object;
    if objects.len() != icons {
        return Err(Miss::No);
    }
    let percent = flag(set_node.percent.as_deref(), true)?;
    let reverse = flag(set_node.reverse.as_deref(), false)?;
    let show_value = flag(set_node.show_value.as_deref(), true)?;
    let mut index = 0;
    for (at, object) in objects.iter().enumerate().skip(1) {
        let bound = threshold(range, object)?;
        let passes = match number.cmp(&bound) {
            Ordering::Greater => true,
            Ordering::Equal => flag(object.gte.as_deref(), true)?,
            Ordering::Less => false,
        };
        if passes {
            index = at;
        }
    }
    Ok(Icon {
        index: if reverse { icons - 1 - index } else { index },
        percent,
        reverse,
        set,
        show_value,
    })
}

/// The type of `rule`, when it states one this module knows.
fn kind_of(rule: &ConditionalFormattingRule) -> Option<ConditionalFormatTypeMember> {
    rule.r#type.as_ref()?.value().ok()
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

/// Where `number` is between the colours of the colour scale `rule` (section 18.3.1.16), of two or
/// three thresholds.
fn scale<'sheet>(
    rule: &'sheet ConditionalFormattingRule,
    range: &Range,
    number: &Exact,
) -> Result<Scaled<'sheet>, Miss> {
    let color_scale = rule.color_scale.as_deref().ok_or(Miss::No)?;
    let objects = &color_scale.conditional_format_value_object;
    let colors = &color_scale.data_bar_color;
    if !(2..=3).contains(&objects.len()) || colors.len() != objects.len() {
        return Err(Miss::No);
    }
    let thresholds: Vec<Exact> = objects
        .iter()
        .map(|object| threshold(range, object))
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

/// The value a threshold `object` stands for in `range` (sections 18.3.1.11 and 18.18.13).
fn threshold(range: &Range, object: &ConditionalFormatValueObject) -> Result<Exact, Miss> {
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
        None => Err(Miss::Formula),
    };
    match kind {
        ConditionalFormatValueObjectTypeMember::Formula => Err(Miss::Formula),
        ConditionalFormatValueObjectTypeMember::Max => Ok(highest.clone()),
        ConditionalFormatValueObjectTypeMember::Min => Ok(lowest.clone()),
        ConditionalFormatValueObjectTypeMember::Num => stated(),
        ConditionalFormatValueObjectTypeMember::Percent => {
            Ok(lowest.plus(&highest.minus(lowest).times(&stated()?).scaled(-2)))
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
    rule: &ConditionalFormattingRule,
    kind: ConditionalFormatTypeMember,
    value: &Value<'_>,
) -> Result<bool, Miss> {
    let wanted = rule.text.as_deref().ok_or(Miss::No)?;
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
    rule: &ConditionalFormattingRule,
    value: &Value<'_>,
    today: Option<Serial>,
) -> Result<bool, Miss> {
    let period = rule
        .time_period
        .as_ref()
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
fn top10(rule: &ConditionalFormattingRule, range: &Range, value: &Value<'_>) -> Result<bool, Miss> {
    let rank: u32 = rule
        .rank
        .as_deref()
        .and_then(|text| text.trim().parse().ok())
        .ok_or(Miss::No)?;
    let percent = flag(rule.percent.as_deref(), false)?;
    let bottom = flag(rule.bottom.as_deref(), false)?;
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
