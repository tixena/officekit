use alloc::collections::BTreeMap;

use officekit_markup::drawing::AnyElementContent;
use officekit_markup::office_excel_2006_main::{F, Sqref};
use officekit_markup::office_spreadsheetml_2009_9_main::{
    self as x14, BorderColor, CfIcon, CfRule, Cfvo, CfvoTypeMember, DataBarAxisPositionMember,
    DataBarDirectionMember, Dxf, FillColor, NegativeFillColor, SparklineGroups,
};
use officekit_markup::spreadsheet::{
    Bold, Cell, CellType, CellValue, ColorScale, ConditionalFormatOperatorsMember,
    ConditionalFormatTypeMember, ConditionalFormatValueObject,
    ConditionalFormatValueObjectTypeMember, ConditionalFormatting, ConditionalFormattingRule,
    DataBar, DataBarColor, Extension, Fill, FillContent, Font, FontContent, FormatId, Formula,
    FormulaF, FutureFeatureDataStorageArea, IconSet, IconSetTypeMember, Pattern, ReferenceSequence,
    Row, SharedStringTable, SheetInformation, StringItem, Text, TimePeriodTypesMember, Worksheet,
};
use officekit_markup::{Write, generic};

use super::{Conditional, Holds, Icon, IconSetName, Outcome, Rule, Serial, SetIcon, WHOLE};
use crate::parts::kinds::SpreadsheetKind;
use crate::parts::part_root::store;
use crate::parts::worksheet as worksheet_part;
use crate::xlsx::Xlsx;
use crate::xlsx::format::Differential;
use crate::xlsx::formula::{Book, Calculation, Given, Why};
use crate::xlsx::number_format::DateSystem;
use crate::xlsx::reference::{CellReference, cell as reference};
use crate::xlsx::value::SharedStrings;
use officekit_xml::conformance::ConformanceClass;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::write::WriteOptions;

/// The `x14:id` of a plain data bar and its newer form.
const PAIRED: &str = "{6C1B8F2A-3D4E-4F50-8A61-7B2C9D0E1F23}";

/// An `x14:id` no rule of the sheet holds.
const UNPAIRED: &str = "{0A1B2C3D-4E5F-4A6B-8C7D-9E0F1A2B3C4D}";

/// The `uri` of a worksheet's `ext` that holds its newer conditional formats.
const WORKSHEET_FORMATS: &str = "{78C0D931-6437-407D-A8EE-F0AAD7539E65}";

/// The `uri` of a plain rule's `ext` that holds its `x14:id`.
const RULE_ID: &str = "{B025F937-C7B1-47D3-B67F-A62EFF666E3E}";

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

/// A cell at `name` that holds the formula `text` and stores nothing.
fn computed(name: &str, text: &str) -> Cell {
    let mut found = cell(name, None, "0");
    let mut written = FormulaF::default();
    written.value = text.into();
    found.formula_f = Some(Box::new(written));
    found
}

/// The rule `text` as an `expression` rule of priority 1.
fn expression(text: &str) -> ConditionalFormattingRule {
    let mut node = rule(ConditionalFormatTypeMember::Expression, "1");
    node.formula = vec![formula(text)];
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

/// A sheet whose rows hold `cells` together, in order, and `formats`.
fn grid(cells: Vec<Cell>, formats: Vec<ConditionalFormatting>) -> Worksheet {
    let mut rows: BTreeMap<u32, Vec<Cell>> = BTreeMap::new();
    for found in cells {
        let at = reference(found.r.as_deref().unwrap()).unwrap();
        rows.entry(at.row).or_default().push(found);
    }
    let mut worksheet = Worksheet::default();
    for (number, mut held) in rows {
        held.sort_by_key(|found| reference(found.r.as_deref().unwrap()).unwrap().column);
        let mut row = Row::default();
        row.r = Some(number.to_string().into());
        row.cell = held;
        worksheet.sheet_data.row.push(row);
    }
    worksheet.conditional_formatting = formats;
    worksheet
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

/// A workbook of one sheet, `Sheet1`, holding `worksheet`.
fn workbook(worksheet: &Worksheet) -> Xlsx {
    let mut xlsx = Xlsx::new(SpreadsheetKind::Workbook).unwrap();
    let main = xlsx.workbook_part().clone();
    let part = PartName::new("/xl/worksheets/book1.xml").unwrap();
    store(
        xlsx.package_mut(),
        &part,
        worksheet_part::CONTENT_TYPE,
        worksheet,
        ConformanceClass::Transitional,
        WriteOptions::default(),
    )
    .unwrap();
    let id = xlsx
        .package_mut()
        .relate(
            Some(&main),
            &part,
            worksheet_part::RELATIONSHIP_TYPE.transitional,
        )
        .unwrap();
    let mut information = SheetInformation::default();
    information.id = Some(id.into());
    information.name = Some("Sheet1".into());
    information.sheet_id = Some("1".into());
    let mut root = xlsx.workbook().unwrap();
    root.sheets.sheet_information = vec![information];
    xlsx.set_workbook(&root).unwrap();
    xlsx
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

fn border(rgb: &str) -> BorderColor {
    let mut node = BorderColor::default();
    node.rgb = Some(rgb.to_owned().into());
    node
}

fn cf_icon(set: x14::IconSetTypeMember, id: &str) -> CfIcon {
    let mut node = CfIcon::default();
    node.icon_set = Some(set.into());
    node.icon_id = Some(id.into());
    node
}

/// `worksheet` with `formats` in an `x14:conditionalFormattings` of its extension list.
fn extend(worksheet: &mut Worksheet, formats: Vec<x14::ConditionalFormatting>) {
    let mut formattings = x14::ConditionalFormattings::default();
    formattings.conditional_formatting = formats;
    worksheet.future_feature_data_storage_area = Some(Box::new(extension_list(vec![extension(
        WORKSHEET_FORMATS,
        &formattings,
    )])));
}

/// An `ext` of `uri` holding the node `item` is written as, which the typed tree keeps as a
/// node it does not declare.
fn extension<T>(uri: &str, item: &T) -> Extension
where
    T: Write,
{
    let mut node = Extension::default();
    node.uri = Some(uri.into());
    node.content = Box::new(AnyElementContent::Other(Box::new(generic(item))));
    node
}

fn extension_list(extensions: Vec<Extension>) -> FutureFeatureDataStorageArea {
    let mut node = FutureFeatureDataStorageArea::default();
    node.extension = extensions;
    node
}

fn fill(rgb: &str) -> FillColor {
    let mut node = FillColor::default();
    node.rgb = Some(rgb.to_owned().into());
    node
}

/// `node` with an `x14:id` of `id` in its extension list.
fn identified(mut node: ConditionalFormattingRule, id: &str) -> ConditionalFormattingRule {
    let mut held = x14::Id::default();
    held.value = id.into();
    node.future_feature_data_storage_area =
        Some(Box::new(extension_list(vec![extension(RULE_ID, &held)])));
    node
}

/// A newer data bar from `autoMin` to `autoMax`, its bars 0 to 100 percent long, filled blue.
fn newer_bar() -> x14::DataBar {
    let mut node = x14::DataBar::default();
    node.cfvo = vec![
        newer_threshold(CfvoTypeMember::AutoMin, None),
        newer_threshold(CfvoTypeMember::AutoMax, None),
    ];
    node.min_length = Some("0".into());
    node.max_length = Some("100".into());
    node.fill_color = Some(Box::new(fill("FF638EC6")));
    node
}

/// The bar the newer data bar `data_bar` of priority 1 over A1 to A3 gives each of `values`.
fn newer_bars(
    data_bar: x14::DataBar,
    values: &[&str],
) -> Vec<(Option<u32>, Option<[u32; 2]>, u32)> {
    let mut node = newer_rule(ConditionalFormatTypeMember::DataBar, Some("1"));
    node.data_bar = Some(Box::new(data_bar));
    let mut worksheet = sheet(numbers(values), Vec::new());
    extend(
        &mut worksheet,
        vec![newer_formatting(Some("A1:A3"), vec![node])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let bar_rule = worksheet_rule(&conditional, "A1");
    ["A1", "A2", "A3"]
        .iter()
        .take(values.len())
        .map(|name| {
            let found = conditional.bar(bar_rule, at(name)).unwrap();
            (found.axis, found.ends, found.length)
        })
        .collect()
}

/// An `x14:conditionalFormatting` over `sqref`, when given, of `rules`.
fn newer_formatting(sqref: Option<&str>, rules: Vec<CfRule>) -> x14::ConditionalFormatting {
    let mut node = x14::ConditionalFormatting::default();
    node.sqref = sqref.map(|text| {
        let mut range = Sqref::default();
        range.value = text.into();
        Box::new(range)
    });
    node.cf_rule = rules;
    node
}

/// The icons the newer icon set `set` of priority 1 gives each of `values`, from A1 down.
fn newer_icons(set: x14::IconSet, values: &[&str]) -> Vec<Icon> {
    let mut node = newer_rule(ConditionalFormatTypeMember::IconSet, Some("1"));
    node.icon_set = Some(Box::new(set));
    let mut worksheet = sheet(numbers(values), Vec::new());
    extend(
        &mut worksheet,
        vec![newer_formatting(Some("A1:A5"), vec![node])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let set_rule = worksheet_rule(&conditional, "A1");
    (1..=values.len())
        .map(|row| conditional.icon(set_rule, at(&format!("A{row}"))).unwrap())
        .collect()
}

/// A newer rule of `kind`, with `priority` when given.
fn newer_rule(kind: ConditionalFormatTypeMember, priority: Option<&str>) -> CfRule {
    let mut node = CfRule::default();
    node.r#type = Some(kind.into());
    node.priority = priority.map(Into::into);
    node
}

/// A newer threshold of `kind`, its `xm:f` `value` when given.
fn newer_threshold(kind: CfvoTypeMember, value: Option<&str>) -> Cfvo {
    let mut node = Cfvo::default();
    node.r#type = Some(kind.into());
    node.f = value.map(|text| Box::new(xm_formula(text)));
    node
}

/// A newer icon set of `set` over thresholds at 0, 33 and 67 percent.
fn newer_set(set: x14::IconSetTypeMember) -> x14::IconSet {
    let mut node = x14::IconSet::default();
    node.icon_set = Some(set.into());
    node.cfvo = ["0", "33", "67"]
        .into_iter()
        .map(|value| newer_threshold(CfvoTypeMember::Percent, Some(value)))
        .collect();
    node
}

/// The rule of the one outcome for `name`.
fn worksheet_rule<'rule>(conditional: &'rule Conditional<'_>, name: &str) -> Rule<'rule> {
    let outcomes = conditional.rules(at(name), None);
    assert_eq!(outcomes.len(), 1, "{name}");
    outcomes[0].rule
}

fn xm_formula(text: &str) -> F {
    let mut node = F::default();
    node.value = text.into();
    node
}

#[test]
fn an_extension_list_of_other_content_changes_no_rule() {
    let mut shown = rule(ConditionalFormatTypeMember::NotContainsBlanks, "1");
    shown.dxf_id = Some(FormatId::from("4".to_owned()));
    let plain = sheet(numbers(&["5"]), vec![formatting("A1", vec![shown])]);
    let mut extended = plain.clone();
    // Sparklines, and an `ext` holding no element at all.
    extended.future_feature_data_storage_area = Some(Box::new(extension_list(vec![
        extension(
            "{05C60535-1F16-4FD2-B633-F4F36F0B64E0}",
            &SparklineGroups::default(),
        ),
        Extension::default(),
    ])));
    let strings = SharedStrings::default();
    let before = Conditional::new(&plain, &strings, DateSystem::V1900Transitional);
    let after = Conditional::new(&extended, &strings, DateSystem::V1900Transitional);
    let outcomes = after.rules(at("A1"), None);
    assert_eq!(before.rules(at("A1"), None), outcomes);
    assert_eq!(
        outcomes[0].rule,
        Rule::Plain(&extended.conditional_formatting[0].rule[0])
    );
    assert_eq!(
        (outcomes[0].differential, outcomes[0].format),
        (Some(4), None)
    );
}

#[test]
fn a_plain_data_bar_and_its_newer_form_are_one_rule_the_newer() {
    let mut plain_bar = DataBar::default();
    plain_bar.color = Box::new(color("FF5B9BD5"));
    plain_bar.conditional_format_value_object = vec![
        threshold(ConditionalFormatValueObjectTypeMember::Min, "0"),
        threshold(ConditionalFormatValueObjectTypeMember::Max, "0"),
    ];
    let mut plain = rule(ConditionalFormatTypeMember::DataBar, "2");
    plain.data_bar = Some(Box::new(plain_bar));
    let first = rule(ConditionalFormatTypeMember::NotContainsBlanks, "1");
    let mut solid = newer_bar();
    solid.fill_color = None;
    solid.gradient = Some("0".into());
    solid.border = Some("1".into());
    solid.border_color = Some(Box::new(border("FF5B9BD5")));
    let mut negative = NegativeFillColor::default();
    negative.rgb = Some("FFFF0000".to_owned().into());
    solid.negative_fill_color = Some(Box::new(negative));
    let mut newer = newer_rule(ConditionalFormatTypeMember::DataBar, None);
    newer.id = Some(PAIRED.into());
    newer.data_bar = Some(Box::new(solid));
    let mut worksheet = sheet(
        numbers(&["0", "50", "100"]),
        vec![formatting("A1:A3", vec![identified(plain, PAIRED), first])],
    );
    extend(
        &mut worksheet,
        vec![newer_formatting(Some("A1:A3"), vec![newer])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let outcomes = conditional.rules(at("A2"), None);
    // The plain bar is left out; its newer form takes its priority, 2, after the rule of 1.
    assert_eq!(holds(&outcomes), [Holds::Yes, Holds::Yes]);
    assert_eq!(
        outcomes[0].rule,
        &worksheet.conditional_formatting[0].rule[1]
    );
    assert!(matches!(outcomes[1].rule, Rule::Newer(found) if found.id.as_deref() == Some(PAIRED)));
    let found = conditional.bar(outcomes[1].rule, at("A2")).unwrap();
    assert_eq!((found.gradient, found.border), (Some(false), Some(true)));
    // A newer bar with no priority states no fill: the plain rule's colour is its fill.
    assert_eq!(found.color, &color("FF5B9BD5"));
    assert_eq!(found.border_color, Some(&color("FF5B9BD5")));
    assert_eq!(found.negative_fill_color, Some(&color("FFFF0000")));
    // autoMin is the smaller of 0 and the least value, 0, and autoMax the larger of 0 and the
    // greatest, 100: 50 is half way, and the bars run from 0 to 100 percent.
    assert_eq!(found.length, WHOLE / 2);
    let plain_rule = &worksheet.conditional_formatting[0].rule[0];
    assert_eq!(conditional.bar(plain_rule, at("A2")), None);
}

#[test]
fn a_newer_rule_alone_holds_with_the_format_it_holds() {
    let mut font = Font::default();
    font.content
        .push(FontContent::Bold(Box::new(Bold::default())));
    let mut dxf = Dxf::default();
    dxf.font = Some(Box::new(font.clone()));
    let mut above = newer_rule(ConditionalFormatTypeMember::CellIs, Some("1"));
    above.operator = Some(ConditionalFormatOperatorsMember::GreaterThan.into());
    above.f = vec![xm_formula("60")];
    above.dxf = Some(Box::new(dxf));
    let mut worksheet = sheet(numbers(&["50", "100"]), Vec::new());
    extend(
        &mut worksheet,
        vec![newer_formatting(Some("A1:A2"), vec![above])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    assert_eq!(one(&conditional, "A1"), Holds::No);
    let outcomes = conditional.rules(at("A2"), None);
    assert_eq!(holds(&outcomes), [Holds::Yes]);
    assert_eq!(outcomes[0].differential, None);
    let held = outcomes[0]
        .format
        .and_then(|format| format.font.as_deref())
        .map(|bold| &bold.content);
    assert_eq!(held, Some(&font.content));
}

#[test]
fn a_newer_rule_s_format_is_laid_through_the_differential_builder_and_finds_its_fill() {
    let mut fill = Fill::default();
    fill.content = Some(Box::new(FillContent::from(Pattern::default())));
    let mut dxf = Dxf::default();
    dxf.fill = Some(Box::new(fill.clone()));
    let mut above = newer_rule(ConditionalFormatTypeMember::CellIs, Some("1"));
    above.operator = Some(ConditionalFormatOperatorsMember::GreaterThan.into());
    above.f = vec![xm_formula("60")];
    above.dxf = Some(Box::new(dxf));
    let mut worksheet = sheet(numbers(&["100"]), Vec::new());
    extend(
        &mut worksheet,
        vec![newer_formatting(Some("A1"), vec![above])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let outcomes = conditional.rules(at("A1"), None);
    let laid = outcomes[0].format.map(Differential::of);
    let found = laid
        .and_then(|found| found.fill)
        .map(|found| &found.content);
    assert_eq!(found, Some(&fill.content));
    assert!(fill.content.is_some());
}

#[test]
fn an_unmatched_id_leaves_each_rule_a_rule_of_its_own() {
    let plain = identified(
        rule(ConditionalFormatTypeMember::NotContainsBlanks, "1"),
        PAIRED,
    );
    // No plain rule holds this one's id, and it has no priority.
    let mut stray = newer_rule(ConditionalFormatTypeMember::DataBar, None);
    stray.id = Some(UNPAIRED.into());
    stray.data_bar = Some(Box::new(newer_bar()));
    // A priority: its id is ignored, and it pairs with no rule.
    let mut own = newer_rule(ConditionalFormatTypeMember::NotContainsBlanks, Some("2"));
    own.id = Some(PAIRED.into());
    let mut worksheet = sheet(numbers(&["5"]), vec![formatting("A1", vec![plain])]);
    extend(
        &mut worksheet,
        vec![newer_formatting(Some("A1"), vec![stray, own])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let outcomes = conditional.rules(at("A1"), None);
    assert_eq!(holds(&outcomes), [Holds::Yes, Holds::Yes, Holds::No]);
    assert_eq!(
        outcomes[0].rule,
        &worksheet.conditional_formatting[0].rule[0]
    );
    assert!(matches!(outcomes[1].rule, Rule::Newer(found) if found.priority.is_some()));
    assert!(matches!(outcomes[2].rule, Rule::Newer(found) if found.priority.is_none()));
    assert_eq!(conditional.bar(outcomes[2].rule, at("A1")), None);
}

#[test]
fn a_solid_newer_bar_with_a_border_and_the_defaults_it_leaves_out() {
    let mut solid = newer_bar();
    solid.gradient = Some("0".into());
    solid.border = Some("1".into());
    solid.border_color = Some(Box::new(border("FF000000")));
    solid.min_length = None;
    solid.max_length = None;
    let mut node = newer_rule(ConditionalFormatTypeMember::DataBar, Some("1"));
    node.data_bar = Some(Box::new(solid));
    let mut worksheet = sheet(numbers(&["0", "100"]), Vec::new());
    extend(
        &mut worksheet,
        vec![newer_formatting(Some("A1:A2"), vec![node])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let found = conditional
        .bar(worksheet_rule(&conditional, "A1"), at("A1"))
        .unwrap();
    assert_eq!((found.gradient, found.border), (Some(false), Some(true)));
    assert_eq!(found.color, &color("FF638EC6"));
    assert_eq!(found.border_color, Some(&color("FF000000")));
    assert_eq!(
        (found.axis_color, found.negative_border_color),
        (None, None)
    );
    // [MS-XLSX]'s defaults: lengths of 10 and 90 percent, a direction from context, an axis
    // placed automatically, a negative fill of its own and a negative border like the positive.
    assert_eq!(
        (found.min_length, found.max_length),
        (WHOLE / 10, WHOLE * 9 / 10)
    );
    assert_eq!(found.direction, Some(DataBarDirectionMember::Context));
    assert_eq!(
        found.axis_position,
        Some(DataBarAxisPositionMember::Automatic)
    );
    assert_eq!(
        (
            found.negative_bar_color_same_as_positive,
            found.negative_bar_border_color_same_as_positive
        ),
        (Some(false), Some(true))
    );
    assert!(found.show_value);
    // 0 is the least value, at the shortest bar.
    assert_eq!(found.length, WHOLE / 10);
}

#[test]
fn a_plain_bar_states_none_of_the_newer_properties() {
    let mut plain_bar = DataBar::default();
    plain_bar.color = Box::new(color("FF638EC6"));
    plain_bar.conditional_format_value_object = vec![
        threshold(ConditionalFormatValueObjectTypeMember::Min, "0"),
        threshold(ConditionalFormatValueObjectTypeMember::Max, "0"),
    ];
    let mut node = rule(ConditionalFormatTypeMember::DataBar, "1");
    node.data_bar = Some(Box::new(plain_bar));
    let worksheet = sheet(
        numbers(&["0", "100"]),
        vec![formatting("A1:A2", vec![node])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let found = conditional
        .bar(&worksheet.conditional_formatting[0].rule[0], at("A2"))
        .unwrap();
    assert_eq!(
        (found.border, found.gradient, found.direction),
        (None, None, None)
    );
    assert_eq!((found.axis, found.axis_position), (None, None));
    assert_eq!(found.ends, Some([0, WHOLE * 9 / 10]));
    assert_eq!(
        (found.min_length, found.max_length),
        (WHOLE / 10, WHOLE * 9 / 10)
    );
}

/// The thresholds' values and the cell's value of each of `values`, for the newer data bar
/// `data_bar` of priority 1 over A1 to A3.
fn newer_bar_numbers(data_bar: x14::DataBar, values: &[&str]) -> Vec<[f64; 3]> {
    let mut node = newer_rule(ConditionalFormatTypeMember::DataBar, Some("1"));
    node.data_bar = Some(Box::new(data_bar));
    let mut worksheet = sheet(numbers(values), Vec::new());
    extend(
        &mut worksheet,
        vec![newer_formatting(Some("A1:A3"), vec![node])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let bar_rule = worksheet_rule(&conditional, "A1");
    ["A1", "A2", "A3"]
        .iter()
        .take(values.len())
        .map(|name| {
            let found = conditional.bar(bar_rule, at(name)).unwrap();
            [found.low, found.high, found.value]
        })
        .collect()
}

fn assert_numbers(found: &[[f64; 3]], expected: &[[i32; 3]]) {
    assert_eq!(found.len(), expected.len());
    for (left, right) in found.iter().flatten().zip(expected.iter().flatten()) {
        let wanted = f64::from(*right);
        assert!(
            (left - wanted).abs() < f64::EPSILON,
            "{left} against {wanted}"
        );
    }
}

#[test]
fn a_newer_bar_gives_its_thresholds_and_its_value_with_a_negative_low() {
    let found = newer_bar_numbers(newer_bar(), &["-50", "0", "50"]);
    let expected: [[i32; 3]; 3] = [[-50, 50, -50], [-50, 50, 0], [-50, 50, 50]];
    assert_numbers(&found, &expected);
}

#[test]
fn an_auto_min_is_never_above_zero_and_an_auto_max_never_below() {
    let above: [[i32; 3]; 3] = [[0, 30, 10], [0, 30, 20], [0, 30, 30]];
    assert_numbers(&newer_bar_numbers(newer_bar(), &["10", "20", "30"]), &above);
    let below: [[i32; 3]; 3] = [[-30, 0, -30], [-30, 0, -20], [-30, 0, -10]];
    assert_numbers(
        &newer_bar_numbers(newer_bar(), &["-30", "-20", "-10"]),
        &below,
    );
}

#[test]
fn a_plain_bar_gives_a_percent_threshold_as_a_value() {
    let mut bar = DataBar::default();
    bar.color = Box::new(color("FF638EC6"));
    bar.conditional_format_value_object = vec![
        threshold(ConditionalFormatValueObjectTypeMember::Percent, "20"),
        threshold(ConditionalFormatValueObjectTypeMember::Num, "90"),
    ];
    let mut node = rule(ConditionalFormatTypeMember::DataBar, "1");
    node.data_bar = Some(Box::new(bar));
    let worksheet = sheet(
        numbers(&["10", "50", "110"]),
        vec![formatting("A1:A3", vec![node])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let bar_rule = &worksheet.conditional_formatting[0].rule[0];
    // 20 percent of the way from 10 to 110 is 30.
    let found: Vec<[f64; 3]> = ["A1", "A2", "A3"]
        .iter()
        .map(|name| {
            let drawn = conditional.bar(bar_rule, at(name)).unwrap();
            [drawn.low, drawn.high, drawn.value]
        })
        .collect();
    let expected: [[i32; 3]; 3] = [[30, 90, 10], [30, 90, 50], [30, 90, 110]];
    assert_numbers(&found, &expected);
}

#[test]
fn negative_values_give_the_axis_and_the_ends_ms_xlsx_states() {
    let placed = |position: DataBarAxisPositionMember| {
        let mut data_bar = newer_bar();
        data_bar.axis_position = Some(position.into());
        newer_bars(data_bar, &["-50", "0", "50"])
    };
    // autoMin is the smaller of 0 and -50, and autoMax the larger of 0 and 50: with bars 0 to
    // 100 percent long, -50 is at 0, 0 half way, and 50 at the whole width. Where the axis
    // sits for `automatic`, and a bar against an axis or below zero, [MS-XLSX] does not state.
    let lengths = [0, WHOLE / 2, WHOLE];
    let automatic = placed(DataBarAxisPositionMember::Automatic);
    assert_eq!(automatic, lengths.map(|length| (None, None, length)));
    let middle = placed(DataBarAxisPositionMember::Middle);
    assert_eq!(
        middle,
        lengths.map(|length| (Some(WHOLE / 2), None, length))
    );
    let unaxed = placed(DataBarAxisPositionMember::None);
    assert_eq!(
        unaxed,
        [
            (None, None, 0),
            (None, Some([0, WHOLE / 2]), WHOLE / 2),
            (None, Some([0, WHOLE]), WHOLE),
        ]
    );
}

#[test]
fn newer_thresholds_reach_zero_as_ms_xlsx_states() {
    // autoMin is the smaller of 0 and 10, 0, and autoMax the larger of 0 and 30, 30: 10 is a
    // third of the way.
    let auto = newer_bars(newer_bar(), &["10", "20", "30"]);
    assert_eq!(auto[0].2, 33_333);
    // A `formula` threshold of a number alone is 0, and a `num` threshold with no `xm:f` is 0:
    // 20 is a quarter of the way from 0 to 80, not 0 from 20.
    let mut stated = newer_bar();
    stated.cfvo = vec![
        newer_threshold(CfvoTypeMember::Formula, Some("20")),
        newer_threshold(CfvoTypeMember::Num, Some("80")),
    ];
    assert_eq!(newer_bars(stated, &["20"])[0].2, WHOLE / 4);
    let mut absent = newer_bar();
    absent.cfvo = vec![
        newer_threshold(CfvoTypeMember::Num, None),
        newer_threshold(CfvoTypeMember::Num, Some("80")),
    ];
    assert_eq!(newer_bars(absent, &["20"])[0].2, WHOLE / 4);
}

#[test]
fn a_newer_bar_is_shown_while_its_formula_is_not_zero() {
    let shown = |formula: &str| {
        let mut node = newer_rule(ConditionalFormatTypeMember::DataBar, Some("1"));
        node.data_bar = Some(Box::new(newer_bar()));
        node.active_present = Some("1".into());
        node.f = vec![xm_formula(formula)];
        let mut worksheet = sheet(numbers(&["1"]), Vec::new());
        extend(
            &mut worksheet,
            vec![newer_formatting(Some("A1"), vec![node])],
        );
        let strings = SharedStrings::default();
        let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
        one(&conditional, "A1")
    };
    assert_eq!(shown("1"), Holds::Yes);
    assert_eq!(shown("0"), Holds::No);
    assert_eq!(shown("$B$1"), Holds::NeedsFormula);
}

#[test]
fn a_newer_colour_scale_gives_its_own_colours() {
    let mut scale = x14::ColorScale::default();
    scale.cfvo = vec![
        newer_threshold(CfvoTypeMember::Min, None),
        newer_threshold(CfvoTypeMember::Max, None),
    ];
    scale.color = ["FFFFFFFF", "FF00B050"]
        .into_iter()
        .map(|rgb| {
            let mut node = x14::Color::default();
            node.rgb = Some(rgb.to_owned().into());
            node
        })
        .collect();
    let mut node = newer_rule(ConditionalFormatTypeMember::ColorScale, Some("1"));
    node.color_scale = Some(Box::new(scale));
    let mut worksheet = sheet(numbers(&["0", "25", "100"]), Vec::new());
    extend(
        &mut worksheet,
        vec![newer_formatting(Some("A1:A3"), vec![node])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let scaled = conditional
        .scale(worksheet_rule(&conditional, "A2"), at("A2"))
        .unwrap();
    assert_eq!(
        (scaled.from, scaled.share, scaled.to),
        (&color("FFFFFFFF"), WHOLE / 4, &color("FF00B050"))
    );
}

#[test]
fn three_stars_is_a_newer_set_of_three() {
    let icons = newer_icons(
        newer_set(x14::IconSetTypeMember::Value3Stars),
        &["0", "50", "100"],
    );
    let stars = IconSetName::Added(x14::IconSetTypeMember::Value3Stars);
    // The thresholds are 33 and 67 percent of the way from 0 to 100: 33 and 67.
    for (index, found) in icons.iter().enumerate() {
        assert_eq!((found.index, found.set), (index, stars));
        assert_eq!(
            found.shown,
            Some(SetIcon {
                id: index,
                set: stars
            })
        );
    }
}

#[test]
fn custom_icons_give_each_threshold_its_own_set_and_icon() {
    let mut set = newer_set(x14::IconSetTypeMember::Value3TrafficLights1);
    set.custom = Some("1".into());
    // A custom set ignores `reverse`.
    set.reverse = Some("1".into());
    set.cf_icon = vec![
        cf_icon(x14::IconSetTypeMember::Value3Arrows, "2"),
        cf_icon(x14::IconSetTypeMember::Value3Stars, "1"),
        cf_icon(x14::IconSetTypeMember::Value5Boxes, "4"),
    ];
    let icons = newer_icons(set, &["0", "50", "100"]);
    let shown: Vec<Option<SetIcon>> = icons.iter().map(|found| found.shown).collect();
    assert_eq!(
        shown,
        [
            Some(SetIcon {
                id: 2,
                set: IconSetName::Standard(IconSetTypeMember::Value3Arrows),
            }),
            Some(SetIcon {
                id: 1,
                set: IconSetName::Added(x14::IconSetTypeMember::Value3Stars),
            }),
            Some(SetIcon {
                id: 4,
                set: IconSetName::Added(x14::IconSetTypeMember::Value5Boxes),
            }),
        ]
    );
    let indexes: Vec<(usize, bool)> = icons
        .iter()
        .map(|found| (found.index, found.reverse))
        .collect();
    assert_eq!(indexes, [(0, false), (1, false), (2, false)]);
    assert_eq!(icons[0].set, IconSetTypeMember::Value3TrafficLights1);
}

#[test]
fn no_icons_shows_no_icon_for_the_values_it_covers() {
    let mut set = newer_set(x14::IconSetTypeMember::Value3Flags);
    set.custom = Some("1".into());
    set.cf_icon = vec![
        cf_icon(x14::IconSetTypeMember::NoIcons, "0"),
        cf_icon(x14::IconSetTypeMember::Value3Flags, "1"),
        cf_icon(x14::IconSetTypeMember::Value3Flags, "0"),
    ];
    let shown: Vec<bool> = newer_icons(set, &["0", "50", "100"])
        .iter()
        .map(|found| found.shown.is_some())
        .collect();
    assert_eq!(shown, [false, true, true]);
    let none = newer_icons(
        newer_set(x14::IconSetTypeMember::NoIcons),
        &["0", "50", "100"],
    );
    let placed: Vec<(usize, Option<SetIcon>)> = none
        .iter()
        .map(|found| (found.index, found.shown))
        .collect();
    assert_eq!(placed, [(0, None), (1, None), (2, None)]);
}

#[test]
fn a_newer_rule_with_no_ranges_covers_no_cell() {
    let mut worksheet = sheet(numbers(&["1"]), Vec::new());
    extend(
        &mut worksheet,
        vec![newer_formatting(
            None,
            vec![newer_rule(
                ConditionalFormatTypeMember::NotContainsBlanks,
                Some("1"),
            )],
        )],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    assert_eq!(conditional.rules(at("A1"), None), Vec::new());
}

#[test]
fn an_expression_rule_is_unanswered_without_a_calculation() {
    let worksheet = grid(
        Vec::new(),
        vec![formatting("A1:D10", vec![expression("MOD(ROW(),2)=0")])],
    );
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let outcomes = conditional.rules(at("C4"), None);
    assert_eq!(holds(&outcomes), [Holds::NeedsFormula]);
    assert_eq!(outcomes[0].why, None);
}

#[test]
fn an_expression_rule_over_every_second_row_holds_for_the_even_rows() {
    let worksheet = grid(
        Vec::new(),
        vec![formatting("A1:D10", vec![expression("MOD(ROW(),2)=0")])],
    );
    let xlsx = workbook(&worksheet);
    let book = Book::of(&xlsx).unwrap();
    let calculation = Calculation::new(&book, &Given::new());
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional)
        .with_formulas(&calculation, 0);
    for (place, held) in [
        ("C4", Holds::Yes),
        ("C5", Holds::No),
        ("A1", Holds::No),
        ("D10", Holds::Yes),
        ("B8", Holds::Yes),
    ] {
        let outcomes = conditional.rules(at(place), None);
        assert_eq!(holds(&outcomes), [held], "{place}");
        assert_eq!(outcomes[0].why, None, "{place}");
    }
}

#[test]
fn an_expression_rule_that_reads_a_column_shades_the_whole_row() {
    let worksheet = grid(
        vec![
            cell("D1", Some("str"), "Late"),
            cell("D2", Some("str"), "On time"),
            cell("D3", Some("str"), "Late"),
        ],
        vec![formatting("A1:D3", vec![expression("$D1=\"Late\"")])],
    );
    let xlsx = workbook(&worksheet);
    let book = Book::of(&xlsx).unwrap();
    let calculation = Calculation::new(&book, &Given::new());
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional)
        .with_formulas(&calculation, 0);
    let rows: Vec<Vec<Holds>> = ["A1", "D1", "B2", "A3", "C3"]
        .iter()
        .map(|place| holds(&conditional.rules(at(place), None)))
        .collect();
    assert_eq!(
        rows,
        [
            vec![Holds::Yes],
            vec![Holds::Yes],
            vec![Holds::No],
            vec![Holds::Yes],
            vec![Holds::Yes]
        ]
    );
}

#[test]
fn a_relative_reference_of_an_expression_rule_compares_each_row_with_its_own() {
    let worksheet = grid(
        vec![
            cell("A1", None, "5"),
            cell("B1", None, "3"),
            cell("A2", None, "1"),
            cell("B2", None, "3"),
            cell("A3", None, "4"),
            cell("B3", None, "4"),
        ],
        vec![formatting("A1:A3", vec![expression("A1>B1")])],
    );
    let xlsx = workbook(&worksheet);
    let book = Book::of(&xlsx).unwrap();
    let calculation = Calculation::new(&book, &Given::new());
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional)
        .with_formulas(&calculation, 0);
    let outcomes: Vec<Holds> = ["A1", "A2", "A3"]
        .iter()
        .map(|place| one(&conditional, place))
        .collect();
    assert_eq!(outcomes, [Holds::Yes, Holds::No, Holds::No]);
}

#[test]
fn a_range_of_several_areas_writes_its_formulas_for_the_first_cell_of_the_first_area() {
    let worksheet = grid(
        vec![cell("A1", None, "1"), cell("C5", None, "0")],
        vec![formatting("C5:D6 A1:B2", vec![expression("C5>0")])],
    );
    let xlsx = workbook(&worksheet);
    let book = Book::of(&xlsx).unwrap();
    let calculation = Calculation::new(&book, &Given::new());
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional)
        .with_formulas(&calculation, 0);
    assert_eq!(one(&conditional, "A1"), Holds::Yes);
    assert_eq!(one(&conditional, "C5"), Holds::No);
    assert_eq!(one(&conditional, "B2"), Holds::No);
}

#[test]
fn a_cell_is_operand_that_is_a_reference_is_compared_for_each_cell() {
    let greater = cell_is(ConditionalFormatOperatorsMember::GreaterThan, &["B1"]);
    let between = cell_is(ConditionalFormatOperatorsMember::Between, &["B1", "B1+10"]);
    let worksheet = grid(
        vec![
            cell("A1", None, "5"),
            cell("A2", None, "2"),
            cell("A3", None, "5"),
            cell("B1", None, "10"),
            cell("B2", None, "1"),
            cell("B3", None, "5"),
        ],
        vec![
            formatting("A1:A3", vec![greater]),
            formatting(
                "A1:A3",
                vec![{
                    let mut node = between;
                    node.priority = Some("2".into());
                    node
                }],
            ),
        ],
    );
    let xlsx = workbook(&worksheet);
    let book = Book::of(&xlsx).unwrap();
    let calculation = Calculation::new(&book, &Given::new());
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional)
        .with_formulas(&calculation, 0);
    let rows: Vec<Vec<Holds>> = ["A1", "A2", "A3"]
        .iter()
        .map(|place| holds(&conditional.rules(at(place), None)))
        .collect();
    assert_eq!(
        rows,
        [
            vec![Holds::No, Holds::No],
            vec![Holds::Yes, Holds::Yes],
            vec![Holds::No, Holds::Yes]
        ]
    );
    let bare = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    assert_eq!(
        holds(&bare.rules(at("A1"), None)),
        [Holds::NeedsFormula, Holds::NeedsFormula]
    );
}

#[test]
fn a_cell_is_operand_worked_out_to_text_compares_as_text() {
    let equal = cell_is(ConditionalFormatOperatorsMember::Equal, &["B1&\"x\""]);
    let worksheet = grid(
        vec![
            cell("A1", Some("str"), "ax"),
            cell("A2", Some("str"), "bx"),
            cell("B1", Some("str"), "a"),
            cell("B2", Some("str"), "a"),
        ],
        vec![formatting("A1:A2", vec![equal])],
    );
    let xlsx = workbook(&worksheet);
    let book = Book::of(&xlsx).unwrap();
    let calculation = Calculation::new(&book, &Given::new());
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional)
        .with_formulas(&calculation, 0);
    assert_eq!(one(&conditional, "A1"), Holds::Yes);
    assert_eq!(one(&conditional, "A2"), Holds::No);
}

#[test]
fn a_colour_scale_threshold_that_is_a_formula_is_the_number_it_works_out_to() {
    let scale_rule = color_scale(vec![
        threshold(ConditionalFormatValueObjectTypeMember::Formula, "$C$1"),
        threshold(ConditionalFormatValueObjectTypeMember::Max, ""),
    ]);
    let worksheet = grid(
        vec![
            cell("A1", None, "0"),
            cell("A2", None, "75"),
            cell("A3", None, "100"),
            computed("C1", "20*2.5"),
        ],
        vec![formatting("A1:A3", vec![scale_rule])],
    );
    let xlsx = workbook(&worksheet);
    let book = Book::of(&xlsx).unwrap();
    let calculation = Calculation::new(&book, &Given::new());
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional)
        .with_formulas(&calculation, 0);
    let rule_node = &worksheet.conditional_formatting[0].rule[0];
    let shares: Vec<Option<u32>> = ["A1", "A2", "A3"]
        .iter()
        .map(|place| {
            conditional
                .scale(rule_node, at(place))
                .map(|scaled| scaled.share)
        })
        .collect();
    assert_eq!(shares, [Some(0), Some(WHOLE / 2), Some(WHOLE)]);
    assert_eq!(one(&conditional, "A2"), Holds::Yes);
    let bare = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    assert_eq!(one(&bare, "A2"), Holds::NeedsFormula);
    assert_eq!(bare.scale(rule_node, at("A2")), None);
}

#[test]
fn an_icon_set_threshold_that_is_a_formula_places_the_icon() {
    let mut set = IconSet::default();
    set.icon_set = Some(IconSetTypeMember::Value3TrafficLights1.into());
    set.conditional_format_value_object = vec![
        threshold(ConditionalFormatValueObjectTypeMember::Num, "0"),
        threshold(ConditionalFormatValueObjectTypeMember::Formula, "$C$1"),
        threshold(ConditionalFormatValueObjectTypeMember::Num, "80"),
    ];
    let mut node = rule(ConditionalFormatTypeMember::IconSet, "1");
    node.icon_set = Some(Box::new(set));
    let worksheet = grid(
        vec![
            cell("A1", None, "10"),
            cell("A2", None, "60"),
            cell("A3", None, "90"),
            computed("C1", "25+25"),
        ],
        vec![formatting("A1:A3", vec![node])],
    );
    let xlsx = workbook(&worksheet);
    let book = Book::of(&xlsx).unwrap();
    let calculation = Calculation::new(&book, &Given::new());
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional)
        .with_formulas(&calculation, 0);
    let rule_node = &worksheet.conditional_formatting[0].rule[0];
    let indexes: Vec<usize> = ["A1", "A2", "A3"]
        .iter()
        .map(|place| conditional.icon(rule_node, at(place)).unwrap().index)
        .collect();
    assert_eq!(indexes, [0, 1, 2]);
}

#[test]
fn rules_that_the_attributes_answer_are_answered_as_before_with_a_calculation() {
    let mut contains = rule(ConditionalFormatTypeMember::ContainsText, "2");
    contains.text = Some("ab".into());
    let cells = vec![cell("A1", Some("str"), "xABy"), cell("A2", None, "7")];
    let formats = vec![formatting(
        "A1:A2",
        vec![expression("ISNUMBER(A1)"), contains, {
            let mut node = cell_is(ConditionalFormatOperatorsMember::Equal, &["7"]);
            node.priority = Some("3".into());
            node
        }],
    )];
    let worksheet = grid(cells, formats);
    let xlsx = workbook(&worksheet);
    let book = Book::of(&xlsx).unwrap();
    let calculation = Calculation::new(&book, &Given::new());
    let strings = SharedStrings::default();
    let with = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional)
        .with_formulas(&calculation, 0);
    let without = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    assert_eq!(
        holds(&without.rules(at("A1"), None)),
        [Holds::NeedsFormula, Holds::Yes, Holds::No]
    );
    assert_eq!(
        holds(&with.rules(at("A1"), None)),
        [Holds::No, Holds::Yes, Holds::No]
    );
    assert_eq!(
        holds(&with.rules(at("A2"), None)),
        [Holds::Yes, Holds::No, Holds::Yes]
    );
}

#[test]
fn a_formula_that_is_not_worked_out_leaves_needs_formula_with_the_reason() {
    let unknown = "XIRR(A1:A3,B1:B3)=0";
    let cell_rule = {
        let mut node = cell_is(ConditionalFormatOperatorsMember::Equal, &["XIRR(A1,B1)"]);
        node.priority = Some("2".into());
        node
    };
    let scale_rule = {
        let mut node = color_scale(vec![
            threshold(
                ConditionalFormatValueObjectTypeMember::Formula,
                "XIRR(A1,B1)",
            ),
            threshold(ConditionalFormatValueObjectTypeMember::Max, ""),
        ]);
        node.priority = Some("3".into());
        node
    };
    let worksheet = grid(
        vec![cell("A1", None, "1"), cell("A2", None, "2")],
        vec![formatting(
            "A1:A2",
            vec![expression(unknown), cell_rule, scale_rule],
        )],
    );
    let xlsx = workbook(&worksheet);
    let book = Book::of(&xlsx).unwrap();
    let calculation = Calculation::new(&book, &Given::new());
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional)
        .with_formulas(&calculation, 0);
    let outcomes = conditional.rules(at("A2"), None);
    assert_eq!(holds(&outcomes), [Holds::NeedsFormula; 3]);
    let reasons: Vec<Option<Why>> = outcomes.iter().map(|outcome| outcome.why.clone()).collect();
    assert_eq!(
        reasons,
        vec![Some(Why::UnknownFunction("XIRR".to_owned())); 3]
    );
    assert_eq!(
        conditional.scale(&worksheet.conditional_formatting[0].rule[2], at("A2")),
        None
    );
}

#[test]
fn an_expression_rule_that_reads_a_cell_that_holds_a_formula_reads_its_result() {
    let worksheet = grid(
        vec![cell("A1", None, "4"), computed("B1", "A1*2")],
        vec![formatting("C1", vec![expression("B1=8")])],
    );
    let xlsx = workbook(&worksheet);
    let book = Book::of(&xlsx).unwrap();
    let calculation = Calculation::new(&book, &Given::new());
    let strings = SharedStrings::default();
    let conditional = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional)
        .with_formulas(&calculation, 0);
    assert_eq!(one(&conditional, "C1"), Holds::Yes);
}

/// The icon index each of `values`, in A1 down, takes in a newer 3-icon set whose middle threshold
/// is of the type formula, `formula`, with `extra` cells, a calculation given when `worked`.
fn formula_set_indexes(
    formula: &str,
    extra: Vec<Cell>,
    values: &[&str],
    worked: bool,
) -> Vec<usize> {
    let mut set = x14::IconSet::default();
    set.icon_set = Some(x14::IconSetTypeMember::Value3TrafficLights1.into());
    set.cfvo = vec![
        newer_threshold(CfvoTypeMember::Num, Some("0")),
        newer_threshold(CfvoTypeMember::Formula, Some(formula)),
        newer_threshold(CfvoTypeMember::Num, Some("80")),
    ];
    let mut node = newer_rule(ConditionalFormatTypeMember::IconSet, Some("1"));
    node.icon_set = Some(Box::new(set));
    let mut cells = numbers(values);
    cells.extend(extra);
    let mut worksheet = grid(cells, Vec::new());
    extend(
        &mut worksheet,
        vec![newer_formatting(Some("A1:A5"), vec![node])],
    );
    let xlsx = workbook(&worksheet);
    let book = Book::of(&xlsx).unwrap();
    let calculation = Calculation::new(&book, &Given::new());
    let strings = SharedStrings::default();
    let plain = Conditional::new(&worksheet, &strings, DateSystem::V1900Transitional);
    let conditional = if worked {
        plain.with_formulas(&calculation, 0)
    } else {
        plain
    };
    let set_rule = worksheet_rule(&conditional, "A1");
    (1..=values.len())
        .map(|row| {
            conditional
                .icon(set_rule, at(&format!("A{row}")))
                .unwrap()
                .index
        })
        .collect()
}

#[test]
fn a_newer_threshold_of_the_type_formula_that_is_a_number_alone_is_zero() {
    assert_eq!(
        formula_set_indexes("5", Vec::new(), &["4", "5", "6", "90"], false),
        [1, 1, 1, 2]
    );
}

#[test]
fn a_newer_threshold_of_the_type_formula_that_reads_a_cell_uses_the_cell_s_value() {
    let extra = vec![cell("C1", None, "50")];
    assert_eq!(
        formula_set_indexes("$C$1", extra, &["10", "49", "50", "60"], true),
        [0, 0, 1, 1]
    );
}
