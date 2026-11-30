use crate::xlsx::Xlsx;
use crate::xlsx::formula::fixture::{Built, at, formula, number, one_sheet, value_of, why_not};
use crate::xlsx::formula::{
    Book, Calculation, ErrorValue, FUNCTIONS, Given, Value, Why, evaluate, function,
};
use crate::xlsx::number_format::{DateSystem, NumberFormat, date_serial, serial_date};

fn n(value: f64) -> Value {
    Value::Number(value)
}

fn e(value: ErrorValue) -> Value {
    Value::Error(value)
}

/// A workbook in the Transitional class's 1900 date system.
fn transitional() -> Xlsx {
    one_sheet(Vec::new())
}

/// A workbook in the 1904 date system.
fn of_1904() -> Xlsx {
    Built::default().dates_of_1904().xlsx()
}

/// A Strict workbook, in the 1900 date system as Part 1 counts it, or in the 1904 one.
#[cfg(feature = "strict")]
fn strict(date1904: bool) -> Xlsx {
    use crate::parts::kinds::SpreadsheetKind;
    use officekit_markup::spreadsheet::WorkbookProperties;
    use officekit_xml::conformance::ConformanceClass;
    use officekit_xml::packaging::package::OpenOptions;

    let bytes = Xlsx::new(SpreadsheetKind::Workbook)
        .unwrap()
        .to_bytes_strict()
        .unwrap();
    let mut xlsx = Xlsx::from_bytes(bytes, OpenOptions::default()).unwrap();
    assert_eq!(xlsx.conformance_class(), ConformanceClass::Strict);
    if date1904 {
        let mut root = xlsx.workbook().unwrap();
        let mut properties = WorkbookProperties::default();
        properties.date1904 = Some(Box::from("1"));
        root.properties = Some(Box::new(properties));
        xlsx.set_workbook(&root).unwrap();
    }
    xlsx
}

/// A workbook of each class and date system the build can make.
#[cfg(feature = "strict")]
fn every_class() -> Vec<Xlsx> {
    vec![transitional(), of_1904(), strict(false), strict(true)]
}

/// A workbook of each class and date system the build can make.
#[cfg(not(feature = "strict"))]
fn every_class() -> Vec<Xlsx> {
    vec![transitional(), of_1904()]
}

/// `formula_text` worked out in `xlsx`, nothing given.
fn worked(xlsx: &Xlsx, formula_text: &str) -> Value {
    value_of(formula_text, "Z99", &Book::of(xlsx).unwrap())
}

/// Why `formula_text` is left in `xlsx`, nothing given.
fn left(xlsx: &Xlsx, formula_text: &str) -> Why {
    why_not(formula_text, "Z99", &Book::of(xlsx).unwrap())
}

/// `formula_text` worked out in `xlsx`, the moment `now` given.
fn worked_at(xlsx: &Xlsx, formula_text: &str, now: f64) -> Value {
    let book = Book::of(xlsx).unwrap();
    evaluate(
        formula_text,
        0,
        at("Z99"),
        &book,
        &Given::new().with_now(now),
    )
    .unwrap()
}

/// The number `formula_text` gives in `xlsx`.
fn worked_number(xlsx: &Xlsx, formula_text: &str) -> f64 {
    match worked(xlsx, formula_text) {
        Value::Number(found) => found,
        Value::Blank | Value::Boolean(_) | Value::Error(_) | Value::Text(_) => f64::NAN,
    }
}

#[test]
fn a_date_is_the_serial_number_the_workbook_s_date_system_counts() {
    // 2024-01-01 is 45292 in the 1900 systems and 43830 in the 1904 one.
    assert_eq!(worked(&transitional(), "DATE(2024,1,31)"), n(45_322.0));
    assert_eq!(worked(&of_1904(), "DATE(2024,1,31)"), n(43_860.0));
    #[cfg(feature = "strict")]
    {
        assert_eq!(worked(&strict(false), "DATE(2024,1,31)"), n(45_322.0));
        assert_eq!(worked(&strict(true), "DATE(2024,1,31)"), n(43_860.0));
    }
}

#[test]
fn the_examples_of_the_date_section_for_the_1900_backward_compatible_system() {
    let book = transitional();
    assert_eq!(worked(&book, "DATE(0,1,1)"), n(1.0));
    assert_eq!(worked(&book, "DATE(1900,1,1)"), n(1.0));
    assert_eq!(worked(&book, "DATE(9999,12,31)"), n(2_958_465.0));
}

#[test]
fn the_examples_of_the_date_section_for_the_1904_system() {
    let book = of_1904();
    assert_eq!(worked(&book, "DATE(4,1,1)"), n(0.0));
    assert_eq!(worked(&book, "DATE(1904,1,1)"), n(0.0));
    assert_eq!(worked(&book, "DATE(9999,12,31)"), n(2_957_003.0));
    // A year from 0 to 1899 is the year + 1900, here 3799.
    assert_eq!(worked(&book, "DATE(1899,1,1)"), n(692_136.0));
}

#[test]
fn a_year_of_1899_follows_the_rule_of_the_section_and_not_its_example_for_the_1900_system() {
    // The section writes 693598 for it, the number Excel stores by reading 1899 as 3799; its own
    // rule reads a year from 100 to 9999 as it is.
    assert_eq!(
        worked(&transitional(), "DATE(1899,1,1)"),
        e(ErrorValue::Number)
    );
    #[cfg(feature = "strict")]
    assert_eq!(worked(&strict(false), "DATE(1899,1,1)"), n(-363.0));
}

#[test]
fn a_strict_workbook_counts_from_the_base_date_of_part_1() {
    #[cfg(feature = "strict")]
    {
        let book = strict(false);
        assert_eq!(worked(&book, "DATE(1899,12,30)"), n(0.0));
        assert_eq!(worked(&book, "DATE(1900,1,1)"), n(2.0));
        assert_eq!(worked(&book, "DATE(0,1,1)"), n(2.0));
        assert_eq!(worked(&book, "DATE(1900,3,1)"), n(61.0));
        assert_eq!(worked(&book, "DATE(100,1,1)"), n(-657_434.0));
        assert_eq!(worked(&book, "DATE(9999,12,31)"), n(2_958_465.0));
    }
}

#[test]
fn a_short_year_is_read_by_the_ranges_of_the_section() {
    let book = transitional();
    assert_eq!(worked(&book, "DATE(24,1,1)"), n(8767.0));
    assert_eq!(worked(&book, "DATE(99,12,31)"), n(36_525.0));
    assert_eq!(worked(&book, "DATE(100,1,1)"), e(ErrorValue::Number));
    // In the 1904 system 124 is 2024 (0 to 1899 is year + 1900), and 1900 is 1900.
    let book_1904 = of_1904();
    assert_eq!(worked(&book_1904, "DATE(124,1,1)"), n(43_830.0));
    assert_eq!(worked(&book_1904, "DATE(1900,1,1)"), n(-1460.0));
}

#[test]
fn a_year_outside_the_range_of_the_system_is_an_error() {
    let book = transitional();
    assert_eq!(worked(&book, "DATE(10000,1,1)"), e(ErrorValue::Number));
    assert_eq!(worked(&book, "DATE(-1,1,1)"), e(ErrorValue::Number));
    assert_eq!(worked(&book, "DATE(9999,12,32)"), e(ErrorValue::Number));
    assert_eq!(worked(&book, "DATE(1900,1,0)"), e(ErrorValue::Number));
    assert_eq!(worked(&book, "DATE(1E+300,1,1)"), e(ErrorValue::Number));
    assert_eq!(worked(&book, "DATE(2024,1E+300,1)"), e(ErrorValue::Number));
}

#[test]
fn the_months_and_the_days_count_from_the_year_and_the_month_before() {
    let book = transitional();
    // The section: (2007,12,32), (2007,13,1) and (2008,1,1) are one date.
    let first = worked_number(&book, "DATE(2007,12,32)");
    assert_eq!(first, worked_number(&book, "DATE(2007,13,1)"));
    assert_eq!(first, worked_number(&book, "DATE(2008,1,1)"));
    assert_eq!(worked(&book, "MONTH(DATE(2024,14,1))"), n(2.0));
    assert_eq!(worked(&book, "YEAR(DATE(2024,14,1))"), n(2025.0));
    assert_eq!(worked(&book, "MONTH(DATE(2024,0,1))"), n(12.0));
    assert_eq!(worked(&book, "YEAR(DATE(2024,0,1))"), n(2023.0));
    assert_eq!(worked(&book, "MONTH(DATE(2024,-1,1))"), n(11.0));
    assert_eq!(worked(&book, "YEAR(DATE(2024,-12,1))"), n(2022.0));
    assert_eq!(worked(&book, "DAY(DATE(2024,3,0))"), n(29.0));
    assert_eq!(worked(&book, "DAY(DATE(2024,3,-1))"), n(28.0));
    assert_eq!(worked(&book, "MONTH(DATE(2024,1,366))"), n(12.0));
    assert_eq!(worked(&book, "DAY(DATE(2024,2,30))"), n(1.0));
}

#[test]
fn the_arguments_of_a_date_are_cut_to_their_whole_part_and_read_as_numbers() {
    let book = transitional();
    assert_eq!(
        worked(&book, "DATE(2024.9,1.9,1.9)"),
        worked(&book, "DATE(2024,1,1)")
    );
    assert_eq!(
        worked(&book, "DATE(\"2024\",\"1\",TRUE)"),
        worked(&book, "DATE(2024,1,1)")
    );
    assert_eq!(worked(&book, "DATE(\"x\",1,1)"), e(ErrorValue::Value));
    assert_eq!(
        worked(&book, "DATE(2024,1/0,1)"),
        e(ErrorValue::DivideByZero)
    );
}

#[test]
fn the_examples_of_the_year_month_and_day_sections_give_their_results() {
    let book = transitional();
    assert_eq!(worked(&book, "YEAR(DATE(2006,1,2))"), n(2006.0));
    assert_eq!(worked(&book, "YEAR(DATE(2006,0,2))"), n(2005.0));
    assert_eq!(worked(&book, "MONTH(DATE(2006,1,2))"), n(1.0));
    assert_eq!(worked(&book, "MONTH(DATE(2006,0,2))"), n(12.0));
    assert_eq!(worked(&book, "DAY(DATE(2006,1,2))"), n(2.0));
    assert_eq!(worked(&book, "DAY(DATE(2006,0,2))"), n(2.0));
    assert_eq!(worked(&book, "DAY(DATE(2013,9,0))"), n(31.0));
    assert_eq!(worked(&book, "YEAR(30000)"), n(1982.0));
    assert_eq!(worked(&book, "MONTH(30000)"), n(2.0));
    assert_eq!(worked(&book, "DAY(30000)"), n(18.0));
    let book_1904 = of_1904();
    assert_eq!(worked(&book_1904, "YEAR(30000)"), n(1986.0));
    assert_eq!(worked(&book_1904, "MONTH(30000)"), n(2.0));
    assert_eq!(worked(&book_1904, "DAY(30000)"), n(19.0));
}

#[test]
fn the_fractional_part_of_a_serial_date_time_is_ignored() {
    let book = transitional();
    assert_eq!(worked(&book, "DAY(30000.99999)"), n(18.0));
    assert_eq!(worked(&book, "DAY(30000.5)"), n(18.0));
    assert_eq!(worked(&book, "YEAR(30000.25)"), n(1982.0));
    assert_eq!(worked(&book, "DAY(DATE(2024,2,29)+0.75)"), n(29.0));
}

#[test]
fn a_serial_number_outside_the_range_of_the_system_is_an_error() {
    let book = transitional();
    assert_eq!(worked(&book, "YEAR(3000000)"), e(ErrorValue::Number));
    assert_eq!(worked(&book, "MONTH(-1)"), e(ErrorValue::Number));
    assert_eq!(worked(&book, "DAY(1E+300)"), e(ErrorValue::Number));
    assert_eq!(worked(&book, "YEAR(2958465)"), n(9999.0));
    assert_eq!(worked(&book, "YEAR(2958466)"), e(ErrorValue::Number));
    assert_eq!(worked(&of_1904(), "YEAR(-1)"), n(1903.0));
    assert_eq!(worked(&book, "YEAR(1/0)"), e(ErrorValue::DivideByZero));
}

#[test]
fn the_first_days_of_the_1900_system_are_as_the_number_formats_show_them() {
    let book = transitional();
    let shown = |serial: u32| {
        let format = NumberFormat::parse("yyyy-mm-dd").unwrap();
        format
            .number(&serial.to_string(), DateSystem::V1900Transitional)
            .map(|found| found.plain())
    };
    for serial in [1_u32, 59, 61, 62] {
        let year = worked_number(&book, &format!("YEAR({serial})"));
        let month = worked_number(&book, &format!("MONTH({serial})"));
        let day = worked_number(&book, &format!("DAY({serial})"));
        assert_eq!(
            shown(serial),
            Some(format!("{year:04}-{month:02}-{day:02}")),
            "{serial}"
        );
    }
    // No date is serial 0 or serial 60 in a Transitional workbook: the day after 1900-02-28 is
    // 1900-03-01.
    assert_eq!(worked(&book, "DAY(0)"), e(ErrorValue::Number));
    assert_eq!(worked(&book, "DAY(60)"), e(ErrorValue::Number));
    assert_eq!(worked(&book, "MONTH(59)"), n(2.0));
    assert_eq!(worked(&book, "DAY(59)"), n(28.0));
    assert_eq!(worked(&book, "MONTH(61)"), n(3.0));
    assert_eq!(worked(&book, "DAY(61)"), n(1.0));
    assert_eq!(worked(&book, "DATE(1900,3,1)"), n(61.0));
    assert_eq!(worked(&book, "DATE(1900,2,28)"), n(59.0));
}

#[test]
fn the_first_days_of_the_1900_system_of_a_strict_workbook_are_those_of_part_1() {
    #[cfg(feature = "strict")]
    {
        let book = strict(false);
        assert_eq!(worked(&book, "DAY(60)"), n(28.0));
        assert_eq!(worked(&book, "MONTH(60)"), n(2.0));
        assert_eq!(worked(&book, "DAY(59)"), n(27.0));
        assert_eq!(worked(&book, "DAY(61)"), n(1.0));
        assert_eq!(worked(&book, "MONTH(61)"), n(3.0));
        // The section: -1.25 is 1899-12-28 at 18:00, and 1.5 is 1899-12-31 at noon.
        assert_eq!(worked(&book, "DAY(-1.25)"), n(28.0));
        assert_eq!(worked(&book, "DAY(1.5)"), n(31.0));
        assert_eq!(worked(&book, "YEAR(1.5)"), n(1899.0));
        assert_eq!(worked(&book, "YEAR(-693593)"), n(1.0));
        assert_eq!(worked(&book, "YEAR(-693594)"), e(ErrorValue::Number));
    }
}

#[test]
fn a_date_the_workbook_makes_shows_as_the_same_year_month_and_day() {
    let dates: [(i32, i32, i32); 8] = [
        (2024, 2, 29),
        (1900, 3, 1),
        (1900, 1, 1),
        (1900, 2, 28),
        (1904, 1, 1),
        (1999, 12, 31),
        (2000, 1, 1),
        (9999, 12, 31),
    ];
    let format = NumberFormat::parse("yyyy-mm-dd").unwrap();
    for xlsx in &every_class() {
        let book = Book::of(xlsx).unwrap();
        let system = book.date_system();
        for (year, month, day) in dates {
            let serial = worked_number(xlsx, &format!("DATE({year},{month},{day})"));
            if serial >= 0.0_f64 {
                let shown = format.number(&format!("{serial}"), system).unwrap().plain();
                assert_eq!(
                    shown,
                    format!("{year:04}-{month:02}-{day:02}"),
                    "{system:?}"
                );
            }
            assert_eq!(worked(xlsx, &format!("YEAR({serial})")), n(f64::from(year)));
            assert_eq!(
                worked(xlsx, &format!("MONTH({serial})")),
                n(f64::from(month))
            );
            assert_eq!(worked(xlsx, &format!("DAY({serial})")), n(f64::from(day)));
        }
    }
}

#[test]
fn the_shared_conversion_turns_a_date_to_its_serial_day_and_back_for_each_date_system() {
    let format = NumberFormat::parse("yyyy-mm-dd").unwrap();
    for system in [
        DateSystem::V1900,
        DateSystem::V1900Transitional,
        DateSystem::V1904,
    ] {
        let dates: [(i64, i64, i64); 6] = [
            (1900, 3, 1),
            (1900, 1, 1),
            (1904, 1, 1),
            (1970, 1, 1),
            (2024, 2, 29),
            (9999, 12, 31),
        ];
        for (year, month, day) in dates {
            let serial = date_serial(year, month, day, system).unwrap();
            assert_eq!(
                serial_date(serial, system),
                Some((
                    i32::try_from(year).unwrap(),
                    u32::try_from(month).unwrap(),
                    u32::try_from(day).unwrap()
                )),
                "{system:?} {year}-{month}-{day}"
            );
            if serial >= 0 {
                assert_eq!(
                    format.number(&serial.to_string(), system).unwrap().plain(),
                    format!("{year:04}-{month:02}-{day:02}")
                );
            }
        }
    }
    assert_eq!(
        date_serial(1900, 3, 1, DateSystem::V1900Transitional),
        Some(61)
    );
    assert_eq!(date_serial(1900, 3, 1, DateSystem::V1900), Some(61));
    assert_eq!(
        date_serial(1900, 1, 1, DateSystem::V1900Transitional),
        Some(1)
    );
    assert_eq!(date_serial(1900, 1, 1, DateSystem::V1900), Some(2));
    assert_eq!(date_serial(1904, 1, 1, DateSystem::V1904), Some(0));
    assert_eq!(
        date_serial(1899, 12, 31, DateSystem::V1900Transitional),
        None
    );
    assert_eq!(date_serial(10_000, 1, 1, DateSystem::V1900), None);
    assert_eq!(serial_date(60, DateSystem::V1900Transitional), None);
    assert_eq!(serial_date(0, DateSystem::V1900Transitional), None);
    assert_eq!(
        serial_date(60, DateSystem::V1900),
        Some((1900_i32, 2_u32, 28_u32))
    );
}

#[test]
fn a_date_in_the_iso_8601_forms_is_read() {
    let book = transitional();
    assert_eq!(worked(&book, "YEAR(\"2006-01-02T10:45:00\")"), n(2006.0));
    assert_eq!(worked(&book, "MONTH(\"2006-01-02\")"), n(1.0));
    assert_eq!(worked(&book, "DAY(\"2006-01-02T10:45\")"), n(2.0));
    assert_eq!(worked(&book, "DAY(\"2006-01-02T23:59:59.999\")"), n(2.0));
    assert_eq!(worked(&book, "YEAR(\"30000\")"), n(1982.0));
    assert_eq!(worked(&book, "YEAR(\"1899-12-31\")"), e(ErrorValue::Number));
    assert_eq!(worked(&book, "YEAR(\"08:30\")"), e(ErrorValue::Number));
    assert_eq!(worked(&of_1904(), "YEAR(\"08:30\")"), n(1904.0));
}

#[test]
fn a_date_written_as_text_in_another_form_leaves_the_formula() {
    let book = transitional();
    for text in [
        "2006/1/2 10:45 AM",
        "3/4/2006",
        "abc",
        "",
        "2 Jan 2006",
        "2006-13-45",
    ] {
        assert_eq!(
            left(&book, &format!("YEAR(\"{text}\")")),
            Why::UnreadDate,
            "{text}"
        );
    }
}

#[test]
fn a_cell_that_holds_text_in_another_form_is_left_and_the_formulas_that_read_it_read_its_stored_value()
 {
    let xlsx = one_sheet(vec![
        formula("A1", "YEAR(\"3/4/2006\")", Some("7")),
        formula("B1", "A1+1", None),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let mut work = Calculation::new(&book, &Given::new());
    assert_eq!(work.value(0, at("A1")), Err(Why::UnreadDate));
    assert_eq!(work.value(0, at("B1")).unwrap(), n(8.0));
    assert_eq!(work.left().len(), 1);
}

#[test]
fn now_and_today_answer_with_the_moment_the_caller_gives() {
    let book = transitional();
    // 2025-01-01 at 18:00.
    assert_eq!(worked_at(&book, "NOW()", 45_658.75), n(45_658.75));
    assert_eq!(worked_at(&book, "TODAY()", 45_658.75), n(45_658.0));
    assert_eq!(worked_at(&book, "YEAR(TODAY())", 45_658.75), n(2025.0));
    assert_eq!(worked_at(&book, "MONTH(NOW())", 45_658.75), n(1.0));
    assert_eq!(worked_at(&book, "DAY(NOW())", 45_658.75), n(1.0));
    assert_eq!(worked_at(&book, "NOW()-TODAY()", 45_658.75), n(0.75));
}

#[test]
fn the_examples_of_the_now_and_today_sections_give_their_results() {
    // 2006-02-26 at 23:01, in the 1900 system and in the 1904 system.
    let book = transitional();
    assert_eq!(
        worked_at(&book, "NOW()", 38_774.959_586_111_1),
        n(38_774.959_586_111_1)
    );
    assert_eq!(
        worked_at(&book, "DAY(NOW())", 38_774.959_586_111_1),
        n(26.0)
    );
    assert_eq!(
        worked_at(&book, "MONTH(NOW())", 38_774.959_586_111_1),
        n(2.0)
    );
    assert_eq!(
        worked_at(&book, "YEAR(NOW())", 38_774.959_586_111_1),
        n(2006.0)
    );
    let book_1904 = of_1904();
    assert_eq!(
        worked_at(&book_1904, "DAY(NOW())", 37_312.959_825_694_4),
        n(26.0)
    );
    assert_eq!(
        worked_at(&book_1904, "YEAR(NOW())", 37_312.959_825_694_4),
        n(2006.0)
    );
    // 2006-02-25: 38773 in the 1900 system, 37311 in the 1904 system.
    assert_eq!(worked_at(&transitional(), "TODAY()", 38_773.4), n(38_773.0));
    assert_eq!(
        worked_at(&transitional(), "DAY(TODAY())", 38_773.4),
        n(25.0)
    );
    assert_eq!(worked_at(&book_1904, "TODAY()", 37_311.4), n(37_311.0));
    assert_eq!(worked_at(&book_1904, "DAY(TODAY())", 37_311.4), n(25.0));
}

#[test]
fn a_formula_that_reaches_the_moment_with_none_given_is_left() {
    let book = transitional();
    assert_eq!(left(&book, "NOW()"), Why::NoMoment);
    assert_eq!(left(&book, "TODAY()"), Why::NoMoment);
    assert_eq!(left(&book, "YEAR(TODAY())"), Why::NoMoment);
    assert_eq!(worked(&book, "IF(TRUE,1,NOW())"), n(1.0));
}

#[test]
fn a_formula_that_reaches_the_moment_through_another_cell_is_left_only_if_that_cell_was() {
    let xlsx = one_sheet(vec![
        formula("A1", "NOW()", Some("5")),
        formula("B1", "A1+1", None),
        formula("C1", "TODAY()", None),
        formula("D1", "C1+1", None),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let mut without = Calculation::new(&book, &Given::new());
    assert_eq!(without.value(0, at("A1")), Err(Why::NoMoment));
    assert_eq!(without.value(0, at("B1")).unwrap(), n(6.0));
    assert_eq!(without.value(0, at("C1")), Err(Why::NoMoment));
    assert_eq!(without.value(0, at("D1")).unwrap(), n(1.0));
    let mut with = Calculation::new(&book, &Given::new().with_now(100.5));
    assert_eq!(with.value(0, at("B1")).unwrap(), n(101.5));
    assert_eq!(with.value(0, at("D1")).unwrap(), n(101.0));
    assert_eq!(with.left(), []);
}

#[test]
fn every_call_of_one_calculation_gives_the_same_moment() {
    let xlsx = one_sheet(vec![
        formula("A1", "NOW()", None),
        formula("B1", "NOW()", None),
        formula("C1", "A1=B1", None),
        formula("D1", "TODAY()+0.5=NOW()", None),
    ]);
    let book = Book::of(&xlsx).unwrap();
    let mut work = Calculation::new(&book, &Given::new().with_now(45_658.5));
    assert_eq!(work.value(0, at("C1")), Ok(Value::Boolean(true)));
    assert_eq!(work.value(0, at("D1")), Ok(Value::Boolean(true)));
}

#[test]
fn the_table_holds_the_functions_of_dates_with_the_arguments_their_sections_give() {
    let lines = [
        ("DATE", 3, 3, false),
        ("DAY", 1, 1, false),
        ("MONTH", 1, 1, false),
        ("NOW", 0, 0, true),
        ("TODAY", 0, 0, true),
        ("YEAR", 1, 1, false),
    ];
    for (name, least, most, volatile) in lines {
        let found = function(name).unwrap();
        assert_eq!(*found.arguments.start(), least, "{name}");
        assert_eq!(*found.arguments.end(), most, "{name}");
        assert_eq!(found.volatile, volatile, "{name}");
        assert!(FUNCTIONS.iter().any(|line| line.name == name));
    }
}

#[test]
fn a_number_cell_is_read_as_a_date() {
    let xlsx = one_sheet(vec![number("A1", "45292")]);
    let book = Book::of(&xlsx).unwrap();
    assert_eq!(value_of("YEAR(A1)", "B1", &book), n(2024.0));
    assert_eq!(value_of("DAY(A1)", "B1", &book), n(1.0));
}
