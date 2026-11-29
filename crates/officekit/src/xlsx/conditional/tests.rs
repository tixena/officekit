use officekit_markup::spreadsheet::{
    Cell, CellType, CellValue, ColorScale, ConditionalFormatOperatorsMember,
    ConditionalFormatTypeMember, ConditionalFormatValueObject,
    ConditionalFormatValueObjectTypeMember, ConditionalFormatting, ConditionalFormattingRule,
    DataBar, DataBarColor, FormatId, Formula, IconSet, IconSetTypeMember, ReferenceSequence, Row,
    SharedStringTable, StringItem, Text, TimePeriodTypesMember, Worksheet,
};

use super::{Conditional, Holds, Outcome, Serial, WHOLE};
use crate::xlsx::number_format::DateSystem;
use crate::xlsx::reference::{CellReference, cell as reference};
use crate::xlsx::value::SharedStrings;

/// The cell `name` names.
fn at(name: &str) -> CellReference {
    reference(name).unwrap()
}

/// A cell at `name` whose `t` is `kind`, when given, and whose `v` is `value`.
fn cell(name: &str, kind: Option<&str>, value: &str) -> Cell {
    let mut stored = CellValue::default();
    stored.value = value.into();
    let mut node = Cell::default();
    node.r = Some(name.into());
    node.t = kind.map(|text| CellType::from(text.to_owned()));
    node.value = Some(Box::new(stored));
    node
}

/// A `cellIs` rule of `operator` over the formulas `operands`.
fn cell_is(
    operator: ConditionalFormatOperatorsMember,
    operands: &[&str],
) -> ConditionalFormattingRule {
    let mut node = rule(ConditionalFormatTypeMember::CellIs, "1");
    node.operator = Some(operator.into());
    node.formula = operands.iter().map(|text| formula(text)).collect();
    node
}

fn color(rgb: &str) -> DataBarColor {
    let mut node = DataBarColor::default();
    node.rgb = Some(rgb.to_owned().into());
    node
}

/// A colour scale rule over `thresholds`, its colours white, green and red, as many as the
/// thresholds.
fn color_scale(thresholds: Vec<ConditionalFormatValueObject>) -> ConditionalFormattingRule {
    let mut scale = ColorScale::default();
    scale.data_bar_color = ["FFFFFFFF", "FF00B050", "FFFF0000"]
        .into_iter()
        .take(thresholds.len())
        .map(color)
        .collect();
    scale.conditional_format_value_object = thresholds;
    let mut node = rule(ConditionalFormatTypeMember::ColorScale, "1");
    node.color_scale = Some(Box::new(scale));
    node
}

fn formatting(sqref: &str, rules: Vec<ConditionalFormattingRule>) -> ConditionalFormatting {
    let mut node = ConditionalFormatting::default();
    node.sqref = Some(ReferenceSequence::from(sqref.to_owned()));
    node.rule = rules;
    node
}

fn formula(text: &str) -> Formula {
    let mut node = Formula::default();
    node.value = text.into();
    node
}

/// Whether each outcome holds.
fn holds(outcomes: &[Outcome<'_>]) -> Vec<Holds> {
    outcomes.iter().map(|outcome| outcome.holds).collect()
}

/// The icon a `3TrafficLights1` set with thresholds at 0, 33 and 67 percent gives each of
/// `values`, in A1 to A3.
fn icons(values: &[&str], reverse: Option<&str>) -> Vec<usize> {
    let mut set = IconSet::default();
    set.icon_set = Some(IconSetTypeMember::Value3TrafficLights1.into());
    set.conditional_format_value_object = ["0", "33", "67"]
        .into_iter()
        .map(|value| threshold(ConditionalFormatValueObjectTypeMember::Percent, value))
        .collect();
    set.reverse = reverse.map(Into::into);
    let mut node = rule(ConditionalFormatTypeMember::IconSet, "1");
    node.icon_set = Some(Box::new(set));
    let worksheet = sheet(numbers(values), vec![formatting("A1:A3", vec![node])]);
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let set_rule = &worksheet.conditional_formatting[0].rule[0];
    ["A1", "A2", "A3"]
        .iter()
        .map(|name| conditional.icon(set_rule, at(name)).unwrap().index)
        .collect()
}

/// Numbers in column A from A1, in order.
fn numbers(values: &[&str]) -> Vec<Cell> {
    values
        .iter()
        .enumerate()
        .map(|(index, value)| cell(&format!("A{}", index + 1), None, value))
        .collect()
}

/// Whether the one rule over `name` holds.
fn one(conditional: &Conditional<'_>, name: &str) -> Holds {
    let outcomes = conditional.rules(at(name), None);
    assert_eq!(outcomes.len(), 1, "{name}");
    outcomes[0].holds
}

/// A rule of `kind` with `priority`.
fn rule(kind: ConditionalFormatTypeMember, priority: &str) -> ConditionalFormattingRule {
    let mut node = ConditionalFormattingRule::default();
    node.r#type = Some(kind.into());
    node.priority = Some(priority.into());
    node
}

/// A sheet holding `cells`, each in a row of its own, and `formats`.
fn sheet(cells: Vec<Cell>, formats: Vec<ConditionalFormatting>) -> Worksheet {
    let mut worksheet = Worksheet::default();
    for found in cells {
        let number = reference(found.r.as_deref().unwrap()).unwrap().row;
        let mut row = Row::default();
        row.r = Some(number.to_string().into());
        row.cell.push(found);
        worksheet.sheet_data.row.push(row);
    }
    worksheet.conditional_formatting = formats;
    worksheet
}

/// Shared strings in column A from A1, in order, and the table of them.
fn texts(values: &[&str]) -> (Vec<Cell>, SharedStrings) {
    let mut table = SharedStringTable::default();
    let cells = values
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let mut text = Text::default();
            text.value = (*value).into();
            let mut item = StringItem::default();
            item.text = Some(Box::new(text));
            table.string_item.push(item);
            cell(&format!("A{}", index + 1), Some("s"), &index.to_string())
        })
        .collect();
    (cells, SharedStrings::new(Some(&table)))
}

fn threshold(
    kind: ConditionalFormatValueObjectTypeMember,
    value: &str,
) -> ConditionalFormatValueObject {
    let mut node = ConditionalFormatValueObject::default();
    node.r#type = Some(kind.into());
    node.val = Some(value.into());
    node
}

fn top10(rank: &str) -> ConditionalFormattingRule {
    let mut node = rule(ConditionalFormatTypeMember::Top10, "1");
    node.rank = Some(rank.into());
    node
}

#[test]
fn rules_are_tried_in_ascending_priority_across_formats_and_in_document_order_at_one() {
    let mut second = rule(ConditionalFormatTypeMember::NotContainsBlanks, "2");
    second.dxf_id = Some(FormatId::from("7".to_owned()));
    let mut first = rule(ConditionalFormatTypeMember::NotContainsBlanks, "1");
    first.dxf_id = Some(FormatId::from("3".to_owned()));
    let tied = rule(ConditionalFormatTypeMember::ContainsBlanks, "2");
    let worksheet = sheet(
        numbers(&["5"]),
        vec![
            formatting("A1", vec![second]),
            formatting("A1:B2", vec![first, tied]),
        ],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let outcomes = conditional.rules(at("A1"), None);
    let differentials: Vec<Option<u32>> = outcomes
        .iter()
        .map(|outcome| outcome.differential)
        .collect();
    assert_eq!(differentials, [Some(3), Some(7), None]);
    assert_eq!(holds(&outcomes), [Holds::Yes, Holds::Yes, Holds::No]);
    assert_eq!(
        outcomes[0].rule,
        &worksheet.conditional_formatting[1].rule[0]
    );
    assert_eq!(
        holds(&conditional.rules(at("B2"), None)),
        [Holds::No, Holds::Yes]
    );
    assert_eq!(
        holds(&conditional.rules(at("C1"), None)),
        Vec::<Holds>::new()
    );
}

#[test]
fn a_rule_that_holds_and_stops_ends_the_list() {
    let mut stops = rule(ConditionalFormatTypeMember::NotContainsBlanks, "1");
    stops.stop_if_true = Some("1".into());
    let after = rule(ConditionalFormatTypeMember::NotContainsBlanks, "2");
    let worksheet = sheet(
        numbers(&["5"]),
        vec![formatting("A1:A2", vec![stops, after])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    assert_eq!(holds(&conditional.rules(at("A1"), None)), [Holds::Yes]);
    // A2 is blank: the rule that stops does not hold there, so the list goes on.
    assert_eq!(
        holds(&conditional.rules(at("A2"), None)),
        [Holds::No, Holds::No]
    );
}

#[test]
fn cell_is_between_holds_from_one_operand_to_the_other() {
    let between = cell_is(ConditionalFormatOperatorsMember::Between, &["10", "20"]);
    let outside = cell_is(ConditionalFormatOperatorsMember::NotBetween, &["20", "10"]);
    let worksheet = sheet(
        numbers(&["15", "25", "20"]),
        vec![formatting("A1:A3", vec![between, outside])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let held = |name: &str| holds(&conditional.rules(at(name), None));
    assert_eq!(held("A1"), [Holds::Yes, Holds::No]);
    assert_eq!(held("A2"), [Holds::No, Holds::Yes]);
    assert_eq!(held("A3"), [Holds::Yes, Holds::No]);
}

#[test]
fn cell_is_compares_each_kind_of_constant() {
    let (mut cells, strings) = texts(&["Apple"]);
    cells.push(cell("A2", None, "-2.5"));
    cells.push(cell("A3", Some("b"), "1"));
    cells.push(cell("A4", Some("e"), "#N/A"));
    let rules = vec![
        cell_is(ConditionalFormatOperatorsMember::Equal, &["\"APPLE\""]),
        cell_is(ConditionalFormatOperatorsMember::LessThan, &[" -2 "]),
        cell_is(ConditionalFormatOperatorsMember::Equal, &["TRUE"]),
        cell_is(ConditionalFormatOperatorsMember::NotEqual, &["1"]),
        cell_is(ConditionalFormatOperatorsMember::BeginsWith, &["\"ap\""]),
        cell_is(ConditionalFormatOperatorsMember::NotContains, &["\"pl\""]),
    ];
    let worksheet = sheet(cells, vec![formatting("A1:A4", rules)]);
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let held = |name: &str| holds(&conditional.rules(at(name), None));
    let (yes, no) = (Holds::Yes, Holds::No);
    assert_eq!(held("A1"), [yes, no, no, yes, yes, no]);
    assert_eq!(held("A2"), [no, yes, no, yes, no, yes]);
    assert_eq!(held("A3"), [no, no, yes, yes, no, yes]);
    // An operator given an error gives an error, so no operator holds for one.
    assert_eq!(held("A4"), [no; 6]);
}

#[test]
fn an_operand_that_is_no_constant_needs_a_formula() {
    let reference_operand = cell_is(ConditionalFormatOperatorsMember::GreaterThan, &["$B$1"]);
    let worksheet = sheet(
        numbers(&["5"]),
        vec![formatting("A1", vec![reference_operand])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    assert_eq!(one(&conditional, "A1"), Holds::NeedsFormula);
}

#[test]
fn top10_takes_the_greatest_the_least_or_a_share_of_the_range() {
    let top = top10("2");
    let mut bottom = top10("2");
    bottom.bottom = Some("1".into());
    let mut percent = top10("40");
    percent.percent = Some("1".into());
    let worksheet = sheet(
        numbers(&["3", "1", "5", "2", "4"]),
        vec![formatting("A1:A5", vec![top, bottom, percent])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let held = |name: &str| holds(&conditional.rules(at(name), None));
    let (yes, no) = (Holds::Yes, Holds::No);
    // 40 percent of five values is two of them.
    assert_eq!(held("A1"), [no, no, no]);
    assert_eq!(held("A2"), [no, yes, no]);
    assert_eq!(held("A3"), [yes, no, yes]);
    assert_eq!(held("A4"), [no, yes, no]);
    assert_eq!(held("A5"), [yes, no, yes]);
}

#[test]
fn above_average_holds_above_or_below_the_average() {
    let above = rule(ConditionalFormatTypeMember::AboveAverage, "1");
    let mut below = rule(ConditionalFormatTypeMember::AboveAverage, "1");
    below.above_average = Some("0".into());
    let worksheet = sheet(
        numbers(&["1", "2", "3", "10"]),
        vec![formatting("A1:A4", vec![above, below])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let held = |name: &str| holds(&conditional.rules(at(name), None));
    // The average is 16 / 4 = 4.
    for name in ["A1", "A2", "A3"] {
        assert_eq!(held(name), [Holds::No, Holds::Yes], "{name}");
    }
    assert_eq!(held("A4"), [Holds::Yes, Holds::No]);
}

#[test]
fn equal_average_includes_the_average_itself() {
    let mut equal = rule(ConditionalFormatTypeMember::AboveAverage, "1");
    equal.equal_average = Some("1".into());
    let strict = rule(ConditionalFormatTypeMember::AboveAverage, "2");
    let worksheet = sheet(
        numbers(&["1", "2", "3"]),
        vec![formatting("A1:A3", vec![equal, strict])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    assert_eq!(
        holds(&conditional.rules(at("A2"), None)),
        [Holds::Yes, Holds::No]
    );
}

#[test]
fn std_dev_holds_beyond_that_many_deviations_of_the_population() {
    let mut above = rule(ConditionalFormatTypeMember::AboveAverage, "1");
    above.std_dev = Some("1".into());
    let mut below = above.clone();
    below.above_average = Some("0".into());
    let worksheet = sheet(
        numbers(&["0", "2", "3"]),
        vec![formatting("A1:A3", vec![above, below])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let held = |name: &str| holds(&conditional.rules(at(name), None));
    // The average is 5/3, and the population's variance (0 + 4 + 9) / 3 - 25/9 = 14/9, so one
    // deviation is √14 / 3 = 1.247. 3 is 4/3 above the average, beyond it, and 0 is 5/3 below.
    // The sample's deviation, √(14/6) = 1.528, would leave 3 out.
    assert_eq!(held("A1"), [Holds::No, Holds::Yes]);
    assert_eq!(held("A2"), [Holds::No, Holds::No]);
    assert_eq!(held("A3"), [Holds::Yes, Holds::No]);
}

#[test]
fn duplicate_and_unique_values_count_the_values_of_the_range() {
    let duplicates = rule(ConditionalFormatTypeMember::DuplicateValues, "1");
    let unique = rule(ConditionalFormatTypeMember::UniqueValues, "2");
    let (cells, strings) = texts(&["a", "b", "a"]);
    let worksheet = sheet(cells, vec![formatting("A1:A4", vec![duplicates, unique])]);
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let held = |name: &str| holds(&conditional.rules(at(name), None));
    assert_eq!(held("A1"), [Holds::Yes, Holds::No]);
    assert_eq!(held("A2"), [Holds::No, Holds::Yes]);
    assert_eq!(held("A3"), [Holds::Yes, Holds::No]);
    assert_eq!(held("A4"), [Holds::No, Holds::No]);
}

#[test]
fn duplicate_text_is_found_without_regard_to_case() {
    let duplicates = rule(ConditionalFormatTypeMember::DuplicateValues, "1");
    let (cells, strings) = texts(&["Total", "TOTAL"]);
    let worksheet = sheet(cells, vec![formatting("A1:A2", vec![duplicates])]);
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    assert_eq!(one(&conditional, "A1"), Holds::Yes);
    assert_eq!(one(&conditional, "A2"), Holds::Yes);
}

#[test]
fn the_text_rules_search_and_compare_without_regard_to_case() {
    let mut contains = rule(ConditionalFormatTypeMember::ContainsText, "1");
    contains.text = Some("ab".into());
    let mut wildcard = rule(ConditionalFormatTypeMember::NotContainsText, "2");
    wildcard.text = Some("c?t".into());
    let mut begins = rule(ConditionalFormatTypeMember::BeginsWith, "3");
    begins.text = Some("CA".into());
    let mut ends = rule(ConditionalFormatTypeMember::EndsWith, "4");
    ends.text = Some("B".into());
    let (cells, strings) = texts(&["Cab", "cat"]);
    let worksheet = sheet(
        cells,
        vec![formatting("A1:A2", vec![contains, wildcard, begins, ends])],
    );
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let (yes, no) = (Holds::Yes, Holds::No);
    assert_eq!(
        holds(&conditional.rules(at("A1"), None)),
        [yes, yes, yes, yes]
    );
    assert_eq!(holds(&conditional.rules(at("A2"), None)), [no, no, yes, no]);
}

#[test]
fn search_reads_its_wildcards_and_the_tilde_before_them() {
    let searched = |text: &str| {
        let mut contains = rule(ConditionalFormatTypeMember::ContainsText, "1");
        contains.text = Some(text.into());
        let (cells, strings) = texts(&["a*c", "abc", "a?c"]);
        let worksheet = sheet(cells, vec![formatting("A1:A3", vec![contains])]);
        let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
        ["A1", "A2", "A3"]
            .iter()
            .map(|name| one(&conditional, name) == Holds::Yes)
            .collect::<Vec<_>>()
    };
    assert_eq!(searched("A*C"), [true, true, true]);
    assert_eq!(searched("a~*c"), [true, false, false]);
    assert_eq!(searched("a~?"), [false, false, true]);
    assert_eq!(searched("b?"), [false, true, false]);
    assert_eq!(searched(""), [true, true, true]);
}

#[test]
fn blanks_and_errors_hold_each_by_its_two_rules() {
    let rules = vec![
        rule(ConditionalFormatTypeMember::ContainsBlanks, "1"),
        rule(ConditionalFormatTypeMember::NotContainsBlanks, "2"),
        rule(ConditionalFormatTypeMember::ContainsErrors, "3"),
        rule(ConditionalFormatTypeMember::NotContainsErrors, "4"),
    ];
    let (mut cells, strings) = texts(&["   "]);
    cells.push(cell("A2", Some("e"), "#DIV/0!"));
    let worksheet = sheet(cells, vec![formatting("A1:A3", rules)]);
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let held = |name: &str| holds(&conditional.rules(at(name), None));
    let (yes, no) = (Holds::Yes, Holds::No);
    // A1 holds nothing but spaces, which TRIM removes; A3 is a cell the sheet does not store.
    assert_eq!(held("A1"), [yes, no, no, yes]);
    assert_eq!(held("A2"), [no, yes, yes, no]);
    assert_eq!(held("A3"), [yes, no, no, yes]);
}

#[test]
fn a_time_period_reads_the_cells_date_against_today() {
    let period = |kind: TimePeriodTypesMember| {
        let mut node = rule(ConditionalFormatTypeMember::TimePeriod, "1");
        node.time_period = Some(kind.into());
        node
    };
    // 46000 is Tuesday 2025-12-09 in the 1900 date system, 45995 the Thursday before it, and
    // 46022 the last day of 2025. A week runs from Sunday to Saturday.
    let mut cells = numbers(&["46000.75", "45995", "46022"]);
    cells.push(cell("A4", Some("d"), "2025-12-10T08:00:00"));
    let worksheet = sheet(
        cells,
        vec![formatting(
            "A1:A4",
            vec![
                period(TimePeriodTypesMember::Today),
                period(TimePeriodTypesMember::LastWeek),
                period(TimePeriodTypesMember::Last7Days),
                period(TimePeriodTypesMember::ThisMonth),
                period(TimePeriodTypesMember::Tomorrow),
            ],
        )],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let today = Some(Serial::new(46000, DateSystem::V1900Transitional));
    let held = |name: &str| holds(&conditional.rules(at(name), today));
    let (yes, no) = (Holds::Yes, Holds::No);
    assert_eq!(held("A1"), [yes, no, yes, yes, no]);
    assert_eq!(held("A2"), [no, yes, yes, yes, no]);
    assert_eq!(held("A3"), [no, no, no, yes, no]);
    assert_eq!(held("A4"), [no, no, no, yes, yes]);
    assert_eq!(
        holds(&conditional.rules(at("A1"), None)),
        [Holds::NeedsToday; 5]
    );
    // In the 1904 date system, serial 46000 is 2029-12-10, a Monday, and so is the number in A1;
    // the date cell A4 stays in 2025.
    let in_1904 = Some(Serial::new(46000, DateSystem::V1904));
    assert_eq!(
        holds(&conditional.rules(at("A1"), in_1904)),
        [yes, no, yes, yes, no]
    );
    assert_eq!(holds(&conditional.rules(at("A4"), in_1904)), [no; 5]);
}

#[test]
fn the_weeks_and_months_about_today() {
    let period = |kind: TimePeriodTypesMember| {
        let mut node = rule(ConditionalFormatTypeMember::TimePeriod, "1");
        node.time_period = Some(kind.into());
        node
    };
    // Today is Tuesday 2025-12-09, 46000; 46005 is Sunday 2025-12-14, 45999 Monday 2025-12-08,
    // 45993 Tuesday 2025-12-02, 45990 Saturday 2025-11-29 and 46023 Thursday 2026-01-01.
    let worksheet = sheet(
        numbers(&["46005", "45999", "45993", "45990", "46023"]),
        vec![formatting(
            "A1:A5",
            vec![
                period(TimePeriodTypesMember::ThisWeek),
                period(TimePeriodTypesMember::NextWeek),
                period(TimePeriodTypesMember::LastMonth),
                period(TimePeriodTypesMember::NextMonth),
                period(TimePeriodTypesMember::Yesterday),
            ],
        )],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let today = Some(Serial::new(46000, DateSystem::V1900Transitional));
    let held = |name: &str| holds(&conditional.rules(at(name), today));
    let (yes, no) = (Holds::Yes, Holds::No);
    assert_eq!(held("A1"), [no, yes, no, no, no]);
    assert_eq!(held("A2"), [yes, no, no, no, yes]);
    assert_eq!(held("A3"), [no, no, no, no, no]);
    assert_eq!(held("A4"), [no, no, yes, no, no]);
    assert_eq!(held("A5"), [no, no, no, yes, no]);
}

#[test]
fn a_colour_scale_gives_the_share_between_its_two_colours() {
    let scale = color_scale(vec![
        threshold(ConditionalFormatValueObjectTypeMember::Min, "0"),
        threshold(ConditionalFormatValueObjectTypeMember::Max, "0"),
    ]);
    let mut above = cell_is(ConditionalFormatOperatorsMember::GreaterThan, &["60"]);
    above.priority = Some("2".into());
    above.dxf_id = Some(FormatId::from("0".to_owned()));
    let worksheet = sheet(
        numbers(&["0", "50", "100"]),
        vec![formatting("A1:A3", vec![scale, above])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let scale_rule = &worksheet.conditional_formatting[0].rule[0];
    let scaled = conditional.scale(scale_rule, at("A2")).unwrap();
    assert_eq!(scaled.share, WHOLE / 2);
    assert_eq!(scaled.from, &color("FFFFFFFF"));
    assert_eq!(scaled.to, &color("FF00B050"));
    assert_eq!(conditional.scale(scale_rule, at("A1")).unwrap().share, 0);
    assert_eq!(
        conditional.scale(scale_rule, at("A3")).unwrap().share,
        WHOLE
    );
    let a3 = conditional.rules(at("A3"), None);
    assert_eq!(holds(&a3), [Holds::Yes, Holds::Yes]);
    assert_eq!(a3[1].differential, Some(0));
    assert_eq!(
        holds(&conditional.rules(at("A1"), None)),
        [Holds::Yes, Holds::No]
    );
    let above_rule = &worksheet.conditional_formatting[0].rule[1];
    assert_eq!(conditional.scale(above_rule, at("A2")), None);
    assert_eq!(conditional.scale(scale_rule, at("A4")), None);
}

#[test]
fn a_percentile_threshold_is_the_standards_percentile() {
    let scale = color_scale(vec![
        threshold(ConditionalFormatValueObjectTypeMember::Min, "0"),
        threshold(ConditionalFormatValueObjectTypeMember::Percentile, "50"),
        threshold(ConditionalFormatValueObjectTypeMember::Max, "0"),
    ]);
    let worksheet = sheet(
        numbers(&["1", "2", "3", "100"]),
        vec![formatting("A1:A4", vec![scale])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let scale_rule = &worksheet.conditional_formatting[0].rule[0];
    let scaled = |name: &str| conditional.scale(scale_rule, at(name)).unwrap();
    // PERCENTILE of 0.5 over four values is at place 0.5 × 3 = 1.5 from 0: 2 + 0.5 × (3 - 2) =
    // 2.5. 2 is (2 - 1) / (2.5 - 1) of the way from the first colour to the second, and 3 is
    // (3 - 2.5) / (100 - 2.5) = 0.00513 of the way from the second to the third.
    let two = scaled("A2");
    assert_eq!(
        (two.from, two.share, two.to),
        (&color("FFFFFFFF"), 66_667, &color("FF00B050"))
    );
    let three = scaled("A3");
    assert_eq!(
        (three.from, three.share, three.to),
        (&color("FF00B050"), 513, &color("FFFF0000"))
    );
}

#[test]
fn a_percent_threshold_is_that_share_of_the_way_from_the_least_to_the_greatest() {
    let scale = color_scale(vec![
        threshold(ConditionalFormatValueObjectTypeMember::Percent, "20"),
        threshold(ConditionalFormatValueObjectTypeMember::Num, "90"),
    ]);
    let worksheet = sheet(
        numbers(&["10", "50", "110"]),
        vec![formatting("A1:A3", vec![scale])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let scale_rule = &worksheet.conditional_formatting[0].rule[0];
    // 20 percent of the way from 10 to 110 is 30; 50 is (50 - 30) / (90 - 30) of the way to 90.
    let share = |name: &str| conditional.scale(scale_rule, at(name)).unwrap().share;
    assert_eq!(share("A1"), 0);
    assert_eq!(share("A2"), 33_333);
    assert_eq!(share("A3"), WHOLE);
}

#[test]
fn a_data_bar_is_between_its_shortest_and_longest() {
    let mut bar = DataBar::default();
    bar.color = Box::new(color("FF638EC6"));
    bar.conditional_format_value_object = vec![
        threshold(ConditionalFormatValueObjectTypeMember::Min, "0"),
        threshold(ConditionalFormatValueObjectTypeMember::Max, "0"),
    ];
    let mut node = rule(ConditionalFormatTypeMember::DataBar, "1");
    node.data_bar = Some(Box::new(bar));
    let worksheet = sheet(
        numbers(&["0", "50", "100"]),
        vec![formatting("A1:A3", vec![node])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let bar_rule = &worksheet.conditional_formatting[0].rule[0];
    let lengths: Vec<u32> = ["A1", "A2", "A3"]
        .iter()
        .map(|name| conditional.bar(bar_rule, at(name)).unwrap().length)
        .collect();
    assert_eq!(lengths, [WHOLE / 10, WHOLE / 2, WHOLE * 9 / 10]);
    let first = conditional.bar(bar_rule, at("A1")).unwrap();
    assert_eq!((first.color, first.show_value), (&color("FF638EC6"), true));
}

#[test]
fn a_data_bar_reads_its_stated_lengths() {
    let mut bar = DataBar::default();
    bar.conditional_format_value_object = vec![
        threshold(ConditionalFormatValueObjectTypeMember::Num, "0"),
        threshold(ConditionalFormatValueObjectTypeMember::Num, "8"),
    ];
    bar.min_length = Some("0".into());
    bar.max_length = Some("100".into());
    bar.show_value = Some("0".into());
    let mut node = rule(ConditionalFormatTypeMember::DataBar, "1");
    node.data_bar = Some(Box::new(bar));
    let worksheet = sheet(numbers(&["1", "9"]), vec![formatting("A1:A2", vec![node])]);
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let bar_rule = &worksheet.conditional_formatting[0].rule[0];
    // 1 is 1/8 of the way from 0 to 8, 12.5 percent: 12,500 thousandths of a percent.
    let one_eighth = conditional.bar(bar_rule, at("A1")).unwrap();
    assert_eq!((one_eighth.length, one_eighth.show_value), (12_500, false));
    assert_eq!(conditional.bar(bar_rule, at("A2")).unwrap().length, WHOLE);
}

#[test]
fn an_icon_set_gives_the_icon_of_the_last_threshold_passed() {
    // The thresholds are 33 and 67 percent of the way from 0 to 100: 33 and 67.
    assert_eq!(icons(&["0", "50", "100"], None), [0, 1, 2]);
    assert_eq!(icons(&["0", "50", "100"], Some("1")), [2, 1, 0]);
    assert_eq!(icons(&["0", "33", "100"], None), [0, 1, 2]);
}

#[test]
fn an_icon_threshold_with_gte_0_leaves_its_own_value_below() {
    let mut set = IconSet::default();
    set.conditional_format_value_object = vec![
        threshold(ConditionalFormatValueObjectTypeMember::Num, "0"),
        threshold(ConditionalFormatValueObjectTypeMember::Num, "5"),
        threshold(ConditionalFormatValueObjectTypeMember::Num, "10"),
    ];
    if let Some(second) = set.conditional_format_value_object.get_mut(1) {
        second.gte = Some("0".into());
    }
    let mut node = rule(ConditionalFormatTypeMember::IconSet, "1");
    node.icon_set = Some(Box::new(set));
    let worksheet = sheet(numbers(&["5", "10"]), vec![formatting("A1:A2", vec![node])]);
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let set_rule = &worksheet.conditional_formatting[0].rule[0];
    let five = conditional.icon(set_rule, at("A1")).unwrap();
    assert_eq!(five.index, 0);
    assert_eq!(five.set, IconSetTypeMember::Value3TrafficLights1);
    assert_eq!(
        (five.percent, five.reverse, five.show_value),
        (true, false, true)
    );
    assert_eq!(conditional.icon(set_rule, at("A2")).unwrap().index, 2);
}

#[test]
fn a_threshold_that_is_a_formula_needs_one() {
    let scale = color_scale(vec![
        threshold(ConditionalFormatValueObjectTypeMember::Min, "0"),
        threshold(ConditionalFormatValueObjectTypeMember::Num, "$B$1"),
    ]);
    let expression = rule(ConditionalFormatTypeMember::Expression, "2");
    let worksheet = sheet(
        numbers(&["1", "2"]),
        vec![formatting("A1:A2", vec![scale, expression])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let scale_rule = &worksheet.conditional_formatting[0].rule[0];
    assert_eq!(
        holds(&conditional.rules(at("A1"), None)),
        [Holds::NeedsFormula, Holds::NeedsFormula]
    );
    assert_eq!(conditional.scale(scale_rule, at("A1")), None);
}

#[test]
fn a_broken_rule_does_not_hold() {
    let mut no_type = rule(ConditionalFormatTypeMember::Top10, "1");
    no_type.r#type = None;
    let mut unknown = rule(ConditionalFormatTypeMember::Top10, "1");
    unknown.r#type = Some("sparkline".to_owned().into());
    let no_rank = rule(ConditionalFormatTypeMember::Top10, "1");
    let mut no_priority = rule(ConditionalFormatTypeMember::NotContainsBlanks, "1");
    no_priority.priority = None;
    let four = color_scale(vec![
        threshold(ConditionalFormatValueObjectTypeMember::Min, "0"),
        threshold(ConditionalFormatValueObjectTypeMember::Num, "1"),
        threshold(ConditionalFormatValueObjectTypeMember::Num, "2"),
        threshold(ConditionalFormatValueObjectTypeMember::Max, "0"),
    ]);
    let mut short_bar = rule(ConditionalFormatTypeMember::DataBar, "1");
    let mut bar = DataBar::default();
    bar.conditional_format_value_object =
        vec![threshold(ConditionalFormatValueObjectTypeMember::Min, "0")];
    short_bar.data_bar = Some(Box::new(bar));
    let mut short_icons = rule(ConditionalFormatTypeMember::IconSet, "1");
    let mut set = IconSet::default();
    set.icon_set = Some(IconSetTypeMember::Value5Rating.into());
    set.conditional_format_value_object =
        vec![threshold(ConditionalFormatValueObjectTypeMember::Min, "0")];
    short_icons.icon_set = Some(Box::new(set));
    let mut bad_flag = rule(ConditionalFormatTypeMember::AboveAverage, "1");
    bad_flag.equal_average = Some("maybe".into());
    let no_operator = rule(ConditionalFormatTypeMember::CellIs, "1");
    let no_period = rule(ConditionalFormatTypeMember::TimePeriod, "1");
    let worksheet = sheet(
        numbers(&["1"]),
        vec![formatting(
            "A1",
            vec![
                no_type,
                unknown,
                no_rank,
                four,
                short_bar,
                short_icons,
                bad_flag,
                no_operator,
                no_period,
                no_priority,
            ],
        )],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let today = Some(Serial::new(46000, DateSystem::V1900Transitional));
    assert_eq!(holds(&conditional.rules(at("A1"), today)), [Holds::No; 10]);
    let rules = &worksheet.conditional_formatting[0].rule;
    assert_eq!(conditional.scale(&rules[3], at("A1")), None);
    assert_eq!(conditional.bar(&rules[4], at("A1")), None);
    assert_eq!(conditional.icon(&rules[5], at("A1")), None);
}

#[test]
fn a_colour_scale_holds_only_for_a_number() {
    let scale = color_scale(vec![
        threshold(ConditionalFormatValueObjectTypeMember::Min, "0"),
        threshold(ConditionalFormatValueObjectTypeMember::Max, "0"),
    ]);
    let (mut cells, strings) = texts(&["text"]);
    cells.push(cell("A2", None, "4"));
    let worksheet = sheet(cells, vec![formatting("A1:A3", vec![scale])]);
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let scale_rule = &worksheet.conditional_formatting[0].rule[0];
    assert_eq!(one(&conditional, "A1"), Holds::No);
    assert_eq!(one(&conditional, "A2"), Holds::Yes);
    assert_eq!(one(&conditional, "A3"), Holds::No);
    assert_eq!(conditional.scale(scale_rule, at("A1")), None);
    // One number is both the least and the greatest: it is at the first colour.
    assert_eq!(conditional.scale(scale_rule, at("A2")).unwrap().share, 0);
}

#[test]
fn cells_and_rows_with_no_reference_follow_the_one_before() {
    let above = rule(ConditionalFormatTypeMember::AboveAverage, "1");
    let mut worksheet = sheet(Vec::new(), vec![formatting("B2:C3", vec![above])]);
    let mut first = Row::default();
    first.r = Some("2".into());
    first.cell = vec![cell("B2", None, "1"), cell("C2", None, "2")];
    if let Some(unreferenced) = first.cell.get_mut(1) {
        unreferenced.r = None;
    }
    let mut second = Row::default();
    let mut nine = cell("C3", None, "9");
    nine.r = None;
    second.cell = vec![cell("B3", None, "0"), nine];
    worksheet.sheet_data.row = vec![first, second];
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    // The average of 1, 2, 0 and 9 is 3: only C3 is above it.
    for name in ["B2", "C2", "B3"] {
        assert_eq!(one(&conditional, name), Holds::No, "{name}");
    }
    assert_eq!(one(&conditional, "C3"), Holds::Yes);
}

/// The outcomes of the single rule `node` over `cells` in A1:A3, in the date system `system`,
/// for cell `name`.
fn held_in(
    system: DateSystem,
    cells: Vec<Cell>,
    node: ConditionalFormattingRule,
    name: &str,
) -> Holds {
    let worksheet = sheet(cells, vec![formatting("A1:A3", vec![node])]);
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, system);
    one(&conditional, name)
}

#[test]
fn a_date_cell_is_counted_in_the_workbooks_date_system() {
    let equal_one = || cell_is(ConditionalFormatOperatorsMember::Equal, &["1"]);
    let dated = || vec![cell("A1", Some("d"), "1904-01-02T00:00:00")];
    // 1904-01-02 is day 1 in the 1904 date system and day 1463 in the 1900 date system.
    assert_eq!(
        held_in(DateSystem::V1904, dated(), equal_one(), "A1"),
        Holds::Yes
    );
    assert_eq!(
        held_in(DateSystem::V1900, dated(), equal_one(), "A1"),
        Holds::No
    );
    assert_eq!(
        held_in(DateSystem::V1900Transitional, dated(), equal_one(), "A1"),
        Holds::No
    );
}

#[test]
fn a_date_cell_is_among_the_numbers_of_its_range_in_the_workbooks_date_system() {
    let above = || rule(ConditionalFormatTypeMember::AboveAverage, "1");
    let mut cells = vec![cell("A1", Some("d"), "1904-01-11T00:00:00")];
    cells.extend([cell("A2", None, "0"), cell("A3", None, "20")]);
    // The date is day 10 of the 1904 date system: the average is 10, and 10 is not above it.
    assert_eq!(
        held_in(DateSystem::V1904, cells.clone(), above(), "A1"),
        Holds::No
    );
    assert_eq!(held_in(DateSystem::V1904, cells, above(), "A3"), Holds::Yes);
}

#[test]
fn a_transitional_date_cell_counts_the_false_leap_day() {
    let equal = |day: &str| cell_is(ConditionalFormatOperatorsMember::Equal, &[day]);
    let at_date = |text: &str| vec![cell("A1", Some("d"), text)];
    for (text, day) in [
        ("1900-01-01T00:00:00", "1"),
        ("1900-02-28T00:00:00", "59"),
        ("1900-03-01T00:00:00", "61"),
    ] {
        assert_eq!(
            held_in(
                DateSystem::V1900Transitional,
                at_date(text),
                equal(day),
                "A1"
            ),
            Holds::Yes,
            "{text}"
        );
    }
}
