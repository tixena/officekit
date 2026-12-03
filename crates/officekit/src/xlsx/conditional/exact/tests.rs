use core::cmp::Ordering;

use super::{Exact, share};

fn number(text: &str) -> Exact {
    Exact::parse(text).unwrap()
}

#[test]
fn a_number_is_read_in_every_form_a_double_writes_it() {
    assert_eq!(number("1.50"), number("15e-1"));
    assert_eq!(number("+.5"), number("0.5"));
    assert_eq!(number(" 2. "), Exact::integer(2));
    assert_eq!(number("-1E+3"), Exact::integer(-1000));
    assert_eq!(number("-0"), Exact::integer(0));
    assert_eq!(number("1e-400"), Exact::integer(0));
    for refused in [
        "", ".", "INF", "-INF", "NaN", "1e", "1e+", "1,5", "1e309", "0x10",
    ] {
        assert_eq!(Exact::parse(refused), None, "{refused}");
    }
}

#[test]
fn sums_differences_and_products_are_exact() {
    assert_eq!(number("0.1").plus(&number("0.2")), number("0.3"));
    assert_eq!(number("0.1").minus(&number("0.3")), number("-0.2"));
    assert_eq!(number("-2.5").plus(&number("2.5")), Exact::integer(0));
    assert_eq!(number("99.99").plus(&number("0.01")), Exact::integer(100));
    assert_eq!(number("1e300").minus(&number("1e300")), Exact::integer(0));
    assert_eq!(number("-1.5").times(&number("-1.5")), number("2.25"));
    assert_eq!(
        number("123456789").times(&number("987654321")),
        number("121932631112635269")
    );
    assert_eq!(number("0.3").times(&number("-20")), Exact::integer(-6));
    assert_eq!(number("12.5").scaled(-2), number("0.125"));
}

#[test]
fn numbers_order_by_their_value() {
    let ascending = [
        "-1e10",
        "-2.5",
        "-2",
        "0",
        "1e-300",
        "0.30000000000000004",
        "2",
        "10",
    ];
    for (low, high) in ascending.iter().zip(ascending.iter().skip(1)) {
        assert_eq!(
            number(low).cmp(&number(high)),
            Ordering::Less,
            "{low} {high}"
        );
        assert_eq!(
            number(high).cmp(&number(low)),
            Ordering::Greater,
            "{low} {high}"
        );
    }
    assert_eq!(number("2.50").cmp(&number("2.5")), Ordering::Equal);
}

#[test]
fn the_floor_is_the_greatest_whole_number_not_above() {
    assert_eq!(number("2.75").floor(), Some(2));
    assert_eq!(number("-2.25").floor(), Some(-3));
    assert_eq!(number("-2").floor(), Some(-2));
    assert_eq!(number("0.5").floor(), Some(0));
    assert_eq!(number("4500e1").floor(), Some(45_000));
    assert_eq!(number("1e300").floor(), None);
}

#[test]
fn a_share_is_rounded_to_the_nearest_a_half_up() {
    assert_eq!(share(&number("1"), &number("3"), 100_000), 33_333);
    assert_eq!(share(&number("2"), &number("3"), 100_000), 66_667);
    assert_eq!(share(&number("1"), &number("8"), 100), 13);
    assert_eq!(share(&number("1"), &number("2"), 100_000), 50_000);
    assert_eq!(share(&number("-1"), &number("2"), 100_000), 0);
    assert_eq!(share(&number("3"), &number("2"), 100_000), 100_000);
}

#[test]
fn a_number_is_the_nearest_double() {
    for (text, expected) in [
        ("0", 0_f64),
        ("-50", -50_f64),
        ("12.5", 25_f64 / 2_f64),
        ("-0.25", -1_f64 / 4_f64),
        ("1e300", 1e300_f64),
        ("0.1", 1_f64 / 10_f64),
    ] {
        assert!((number(text).to_f64() - expected).abs() <= f64::EPSILON * expected.abs());
    }
}
