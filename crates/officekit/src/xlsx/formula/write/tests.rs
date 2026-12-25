use core::fmt::Write as _;

use super::written;
use crate::parts::worksheet;
#[cfg(feature = "transitional")]
use crate::validation::validator::Validator;
use crate::xlsx::Xlsx;
use crate::xlsx::formula::fixture::{
    Built, array, blank, dynamic_array, error, formula, number, one_sheet, stored, text,
};
use crate::xlsx::formula::{Given, Left, Why};
use crate::xlsx::reference::cell;
#[cfg(feature = "transitional")]
use crate::xlsx::value::CellContent;
use crate::xlsx::value::{SharedStrings, content};
use officekit_markup::spreadsheet::{
    Cell, CellType, CellTypeMember, FormulaF, FormulaType, FormulaTypeMember, Worksheet,
};
#[cfg(feature = "transitional")]
use officekit_xml::name::OfficeVersion;

fn sheet_of(xlsx: &Xlsx, index: usize) -> Worksheet {
    let part = xlsx.sheets().unwrap()[index].part.clone();
    worksheet::load(xlsx.package(), &part, xlsx.options()).unwrap()
}

fn cell_of(xlsx: &Xlsx, place: &str) -> Cell {
    let wanted = cell(place).unwrap();
    sheet_of(xlsx, 0)
        .sheet_data
        .row
        .into_iter()
        .flat_map(|row| row.cell)
        .find(|held| held.r.as_deref().and_then(cell) == Some(wanted))
        .unwrap()
}

fn part_text(xlsx: &Xlsx, index: usize) -> String {
    let part = xlsx.sheets().unwrap()[index].part.clone();
    String::from_utf8(xlsx.package().part_bytes(&part).unwrap()).unwrap()
}

fn value_of(xlsx: &Xlsx, place: &str) -> Option<String> {
    cell_of(xlsx, place)
        .value
        .as_deref()
        .map(|stored| stored.value.to_string())
}

fn shared(place: &str, range: Option<&str>, group: &str, text_of: &str) -> Cell {
    let mut held = formula(place, text_of, Some("0"));
    let mut f = FormulaF::default();
    f.t = Some(FormulaType::Member(FormulaTypeMember::Shared));
    f.si = Some(group.into());
    f.r#ref = range.map(Into::into);
    f.value = text_of.into();
    held.formula_f = Some(Box::new(f));
    held
}

#[test]
fn the_sum_of_two_cells_is_written_beside_its_formula() {
    let mut xlsx = one_sheet(vec![
        number("C3", "400"),
        number("C4", "600"),
        formula("C5", "SUM(C3:C4)", None),
    ]);
    let before = part_text(&xlsx, 0);
    assert!(
        before.contains(r#"<x:c r="C5"><x:f>SUM(C3:C4)</x:f></x:c>"#),
        "{before}"
    );
    let done = xlsx.recalculate(&Given::new()).unwrap();
    assert_eq!(done.written, 1);
    assert_eq!(done.left, []);
    let after = part_text(&xlsx, 0);
    assert!(after.contains(r#"<x:c r="C5"><x:f>SUM(C3:C4)</x:f><x:v>1000</x:v></x:c>"#));
    assert_eq!(
        after,
        before.replace("</x:f></x:c>", "</x:f><x:v>1000</x:v></x:c>")
    );
}

#[test]
fn a_third_is_written_with_every_digit_that_reads_back_in_a_cell() {
    let mut xlsx = one_sheet(vec![formula("A1", "1/3", None)]);
    let done = xlsx.recalculate(&Given::new()).unwrap();
    assert_eq!(done.written, 1);
    assert_eq!(value_of(&xlsx, "A1").as_deref(), Some("0.3333333333333333"));
}

#[test]
fn each_kind_of_value_gets_its_type() {
    let mut xlsx = one_sheet(vec![
        formula("A1", "1+2", None),
        formula("A2", "\"a\"&\"b\"", None),
        formula("A3", "1=1", None),
        formula("A4", "1=2", None),
        formula("A5", "1/0", None),
        formula("A6", "Z9", None),
        formula("A7", "-0", None),
    ]);
    let done = xlsx.recalculate(&Given::new()).unwrap();
    assert_eq!(done.written, 7);
    let expected = [
        ("A1", None, "3"),
        ("A2", Some(CellTypeMember::Str), "ab"),
        ("A3", Some(CellTypeMember::B), "1"),
        ("A4", Some(CellTypeMember::B), "0"),
        ("A5", Some(CellTypeMember::E), "#DIV/0!"),
        ("A6", None, "0"),
        ("A7", None, "-0"),
    ];
    for (place, kind, text_of) in expected {
        assert_eq!(
            cell_of(&xlsx, place).t,
            kind.map(CellType::Member),
            "{place}"
        );
        assert_eq!(value_of(&xlsx, place).as_deref(), Some(text_of), "{place}");
    }
}

#[test]
fn a_stale_value_is_replaced_and_a_current_one_is_not_counted() {
    let mut xlsx = one_sheet(vec![
        number("A1", "5"),
        formula("B1", "A1+2", Some("5")),
        formula("B2", "1+2", Some("3")),
    ]);
    let done = xlsx.recalculate(&Given::new()).unwrap();
    assert_eq!(done.written, 1);
    assert_eq!(value_of(&xlsx, "B1").as_deref(), Some("7"));
    assert_eq!(value_of(&xlsx, "B2").as_deref(), Some("3"));
    let before = part_text(&xlsx, 0);
    assert_eq!(xlsx.recalculate(&Given::new()).unwrap().written, 0);
    assert_eq!(part_text(&xlsx, 0), before);
}

#[test]
fn a_shared_formula_gives_each_of_its_cells_its_own_value() {
    let mut xlsx = one_sheet(vec![
        number("A1", "1"),
        number("A2", "2"),
        number("A3", "3"),
        shared("B1", Some("B1:B3"), "0", "A1*10"),
        shared("B2", None, "0", ""),
        shared("B3", None, "0", ""),
    ]);
    let done = xlsx.recalculate(&Given::new()).unwrap();
    assert_eq!(done.written, 3);
    assert_eq!(value_of(&xlsx, "B1").as_deref(), Some("10"));
    assert_eq!(value_of(&xlsx, "B2").as_deref(), Some("20"));
    assert_eq!(value_of(&xlsx, "B3").as_deref(), Some("30"));
}

#[test]
fn a_dynamic_array_formula_larger_than_its_range_is_written_as_value_with_cm_and_vm_kept() {
    let mut xlsx = one_sheet(vec![
        number("A1", "10"),
        number("A2", "20"),
        number("A3", "30"),
        number("A4", "40"),
        number("A5", "50"),
        dynamic_array("B1", "B1", "A1:A5"),
        number("B2", "7"),
    ]);
    let done = xlsx.recalculate(&Given::new()).unwrap();
    assert_eq!(done.left, []);
    let held = cell_of(&xlsx, "B1");
    assert_eq!(held.t, Some(CellType::Member(CellTypeMember::E)));
    assert_eq!(value_of(&xlsx, "B1").as_deref(), Some("#VALUE!"));
    assert_eq!(held.cm.as_deref(), Some("1"));
    assert_eq!(held.vm.as_deref(), Some("1"));
    assert_eq!(value_of(&xlsx, "B2").as_deref(), Some("7"));
}

#[test]
fn a_formula_that_reads_a_cycle_keeps_its_stored_value_and_is_left_with_it() {
    let mut xlsx = one_sheet(vec![
        formula("A1", "A1", Some("0")),
        formula("B1", "A1+1", Some("0")),
        formula("C1", "B1*2", Some("0")),
        formula("D1", "5+1", None),
    ]);
    let done = xlsx.recalculate(&Given::new()).unwrap();
    assert_eq!(done.written, 1);
    let left: Vec<_> = done
        .left
        .iter()
        .map(|each: &Left| (each.cell, each.why.clone()))
        .collect();
    assert_eq!(
        left,
        [
            (cell("A1").unwrap(), Why::Cycle),
            (cell("B1").unwrap(), Why::Cycle),
            (cell("C1").unwrap(), Why::Cycle),
        ]
    );
    assert_eq!(value_of(&xlsx, "B1").as_deref(), Some("0"));
    assert_eq!(value_of(&xlsx, "C1").as_deref(), Some("0"));
    assert_eq!(value_of(&xlsx, "D1").as_deref(), Some("6"));
}

#[test]
fn an_array_formula_fills_its_range_adding_the_cells_and_rows_it_lacks() {
    let mut xlsx = one_sheet(vec![
        number("A1", "1"),
        number("A2", "2"),
        number("A3", "3"),
        array("D1", "D1:D3", "A1:A3*10"),
        number("A4", "4"),
        number("A5", "5"),
        array("E4", "E4:E5", "A4:A5*2"),
        blank("F4"),
    ]);
    let done = xlsx.recalculate(&Given::new()).unwrap();
    assert_eq!(done.left, []);
    assert_eq!(done.written, 5);
    for (place, expected) in [
        ("D1", "10"),
        ("D2", "20"),
        ("D3", "30"),
        ("E4", "8"),
        ("E5", "10"),
    ] {
        assert_eq!(value_of(&xlsx, place).as_deref(), Some(expected), "{place}");
    }
    let rows = sheet_of(&xlsx, 0).sheet_data.row;
    let names: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            row.cell
                .iter()
                .map(|held| held.r.as_deref().unwrap().to_owned())
                .collect()
        })
        .collect();
    assert_eq!(
        names,
        [
            vec!["A1", "D1"],
            vec!["A2", "D2"],
            vec!["A3", "D3"],
            vec!["A4", "E4", "F4"],
            vec!["A5", "E5"],
        ]
    );
    assert!(cell_of(&xlsx, "D2").s.is_none());
    assert!(cell_of(&xlsx, "D2").formula_f.is_none());
}

#[test]
fn what_is_left_is_not_written_and_is_reported_in_order() {
    let mut xlsx = one_sheet(vec![
        formula("A1", "A2+1", Some("11")),
        formula("A2", "A1+1", Some("12")),
        formula("B1", "FOOBAR(1)", Some("9")),
        formula("B2", "B1+1", Some("9")),
        formula("C1", "1+1", None),
    ]);
    let done = xlsx.recalculate(&Given::new()).unwrap();
    assert_eq!(done.written, 2);
    let left: Vec<_> = done
        .left
        .iter()
        .map(|each: &Left| (each.cell, each.why.clone()))
        .collect();
    assert_eq!(
        left,
        [
            (cell("A1").unwrap(), Why::Cycle),
            (
                cell("B1").unwrap(),
                Why::UnknownFunction("FOOBAR".to_owned())
            ),
            (cell("A2").unwrap(), Why::Cycle),
        ]
    );
    assert_eq!(value_of(&xlsx, "A1").as_deref(), Some("11"));
    assert_eq!(value_of(&xlsx, "A2").as_deref(), Some("12"));
    assert_eq!(value_of(&xlsx, "B1").as_deref(), Some("9"));
    assert_eq!(value_of(&xlsx, "B2").as_deref(), Some("10"));
    assert_eq!(value_of(&xlsx, "C1").as_deref(), Some("2"));
}

#[test]
fn a_formula_over_several_lines_is_written_and_an_unread_one_keeps_its_stored_value() {
    let mut xlsx = one_sheet(vec![
        formula("A1", "SUM(\n1,2\n)", Some("9")),
        formula("A2", "SUM(1,2", Some("4")),
    ]);
    let done = xlsx.recalculate(&Given::new()).unwrap();
    assert_eq!(done.written, 1);
    let left: Vec<_> = done
        .left
        .iter()
        .map(|each: &Left| (each.cell, each.why.clone()))
        .collect();
    assert_eq!(left, [(cell("A2").unwrap(), Why::UnreadFormula)]);
    assert_eq!(value_of(&xlsx, "A1").as_deref(), Some("3"));
    assert_eq!(value_of(&xlsx, "A2").as_deref(), Some("4"));
}

#[test]
fn without_a_moment_the_cells_that_need_it_are_left_and_every_other_is_written() {
    let cells = || {
        vec![
            formula("A1", "NOW()", Some("1")),
            formula("A2", "A1+1", Some("1")),
            formula("A3", "2+2", None),
            formula("A4", "TODAY()+1", None),
        ]
    };
    let mut without = one_sheet(cells());
    let done = without.recalculate(&Given::new()).unwrap();
    assert_eq!(done.written, 2);
    assert_eq!(
        done.left
            .iter()
            .map(|each| each.why.clone())
            .collect::<Vec<_>>(),
        [Why::NoMoment, Why::NoMoment]
    );
    assert_eq!(value_of(&without, "A3").as_deref(), Some("4"));
    assert_eq!(value_of(&without, "A1").as_deref(), Some("1"));
    let mut with = one_sheet(cells());
    let with_moment = with.recalculate(&Given::new().with_now(45000.5)).unwrap();
    assert_eq!(with_moment.written, 4);
    assert_eq!(with_moment.left, []);
    assert_eq!(value_of(&with, "A1").as_deref(), Some("45000.5"));
}

#[test]
fn a_changed_value_changes_nothing_else_of_the_part() {
    let mut cell_a = stored("A1", None, Some("4"));
    cell_a.s = Some("2".into());
    let mut cell_b = formula("B1", "A1+1", Some("9"));
    cell_b.s = Some("3".into());
    cell_b.cm = Some("1".into());
    cell_b.vm = Some("2".into());
    let mut xlsx = Built::default()
        .sheet(
            "Sheet1",
            vec![
                cell_a,
                cell_b,
                formula("C1", "1", Some("1")),
                text("D1", "x"),
            ],
        )
        .sheet("Sheet2", vec![number("A1", "1")])
        .xlsx();
    let before = part_text(&xlsx, 0);
    let other = part_text(&xlsx, 1);
    assert!(before.contains("<x:v>9</x:v>"), "{before}");
    let done = xlsx.recalculate(&Given::new()).unwrap();
    assert_eq!(done.written, 1);
    assert_eq!(
        part_text(&xlsx, 0),
        before.replace("<x:v>9</x:v>", "<x:v>5</x:v>")
    );
    assert_eq!(part_text(&xlsx, 1), other);
}

#[test]
fn a_number_is_written_as_the_shortest_text_that_reads_back() {
    let numbers = [
        0.1_f64,
        1.0_f64 / 3.0_f64,
        1e21_f64,
        5e-324_f64,
        f64::MAX,
        f64::MIN_POSITIVE,
        -0.0_f64,
        0.0_f64,
        1e-7_f64,
        123_456_789_012_345_680_000.0_f64,
        -2.5e-10_f64,
        1e20_f64,
        0.000_001_f64,
    ];
    for number_of in numbers {
        let written_text = written(number_of);
        let read: f64 = written_text.parse().unwrap();
        assert_eq!(read.to_bits(), number_of.to_bits(), "{written_text}");
    }
    assert_eq!(written(0.1), "0.1");
    assert_eq!(written(-0.0), "-0");
    assert_eq!(written(1e21), "1E+21");
    assert_eq!(written(5e-324), "5E-324");
    assert_eq!(written(1e-7), "1E-07");
    assert_eq!(written(1000.0), "1000");
}

#[test]
fn a_text_is_written_escaped_and_reads_back_equal() {
    let raws = [
        "line\nbreak",
        " padded ",
        "_x005F_x0041_",
        "_x0001_ctrl",
        "tab\there",
        "",
    ];
    let mut cells = Vec::new();
    for (index, raw) in raws.iter().enumerate() {
        let row = index + 1;
        cells.push(text(&format!("A{row}"), raw));
        cells.push(formula(&format!("B{row}"), &format!("A{row}"), None));
    }
    let mut xlsx = one_sheet(cells);
    xlsx.recalculate(&Given::new()).unwrap();
    let strings = SharedStrings::default();
    for (index, raw) in raws.iter().enumerate() {
        let row = index + 1;
        let held = cell_of(&xlsx, &format!("B{row}"));
        let original = cell_of(&xlsx, &format!("A{row}"));
        assert_eq!(held.t, Some(CellType::Member(CellTypeMember::Str)));
        assert_eq!(
            content(&held, &strings),
            content(&original, &strings),
            "{raw:?}"
        );
    }
    assert_eq!(
        cell_of(&xlsx, "B2")
            .value
            .as_deref()
            .unwrap()
            .space
            .as_deref(),
        Some("preserve")
    );
    assert_eq!(value_of(&xlsx, "B3").as_deref(), Some("_x005F_x0041_"));
}

#[cfg(feature = "transitional")]
#[test]
fn the_saved_file_reads_back_with_the_new_values_and_validates_as_before() {
    let mut xlsx = one_sheet(vec![
        number("C3", "400"),
        number("C4", "600"),
        formula("C5", "SUM(C3:C4)", None),
    ]);
    let validator = Validator::new(OfficeVersion::Microsoft365);
    let before = validator.validate(xlsx.package(), false).errors;
    xlsx.recalculate(&Given::new()).unwrap();
    assert_eq!(validator.validate(xlsx.package(), false).errors, before);
    let (bytes, _warnings) = xlsx.to_bytes_transitional().unwrap();
    let again = Xlsx::from_bytes(bytes, xlsx.options()).unwrap();
    let held = cell_of(&again, "C5");
    assert_eq!(
        content(&held, &SharedStrings::default()),
        CellContent::Number("1000")
    );
    assert!(held.formula_f.is_some());
    assert_eq!(validator.validate(again.package(), false).errors, before);
}

#[test]
fn a_workbook_with_no_formula_is_left_as_it_is() {
    let mut xlsx = one_sheet(vec![
        number("A1", "1"),
        text("A2", "x"),
        error("A3", "#N/A"),
    ]);
    let before = part_text(&xlsx, 0);
    let done = xlsx.recalculate(&Given::new()).unwrap();
    assert_eq!(done.written, 0);
    assert_eq!(done.left, []);
    assert_eq!(part_text(&xlsx, 0), before);
}

#[test]
fn a_chain_of_two_hundred_thousand_formulas_is_recalculated() {
    const LAST: u32 = 200_000;
    let mut cells = Vec::new();
    for row in 1..LAST {
        let mut text_of = String::new();
        write!(text_of, "A{}+1", row + 1).unwrap();
        cells.push(formula(&format!("A{row}"), &text_of, None));
    }
    cells.push(number(&format!("A{LAST}"), "1"));
    let mut xlsx = one_sheet(cells);
    let done = xlsx.recalculate(&Given::new()).unwrap();
    assert_eq!(done.written, 199_999);
    assert_eq!(done.left, []);
    assert_eq!(value_of(&xlsx, "A1").as_deref(), Some("200000"));
}

#[test]
fn an_array_range_past_the_bound_is_left_whole() {
    let mut xlsx = one_sheet(vec![
        array("A1", "A1:A1000001", "1"),
        number("B1", "7"),
        formula("C1", "1+1", None),
    ]);
    let before = part_text(&xlsx, 0);
    let done = xlsx.recalculate(&Given::new()).unwrap();
    assert_eq!(done.written, 1);
    assert_eq!(
        done.left,
        [Left {
            cell: cell("A1").unwrap(),
            sheet: 0,
            why: Why::TooLarge,
        }]
    );
    assert_eq!(value_of(&xlsx, "A1").as_deref(), Some("0"));
    assert_eq!(value_of(&xlsx, "C1").as_deref(), Some("2"));
    assert_eq!(sheet_of(&xlsx, 0).sheet_data.row.len(), 1);
    assert_eq!(
        part_text(&xlsx, 0),
        before.replace(
            "<x:c r=\"C1\"><x:f>1+1</x:f></x:c>",
            "<x:c r=\"C1\"><x:f>1+1</x:f><x:v>2</x:v></x:c>"
        )
    );
}
