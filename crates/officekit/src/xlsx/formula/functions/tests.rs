use core::cmp::Ordering;

use super::{Argument, Context, FUNCTIONS, Function, by_name, find, function};
use crate::xlsx::formula::{Operand, Value, Why};

/// A function that gives its first argument, or a blank.
fn first(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    arguments
        .first()
        .map_or(Ok(Operand::Value(Value::Blank)), |argument| {
            context.operand(argument)
        })
}

/// A line of a table of the tests' own.
fn line(name: &'static str, least: usize, most: usize) -> Function {
    Function {
        arguments: least..=most,
        name,
        run: first,
        volatile: false,
    }
}

/// What is wrong with `table`: a name out of order, a name twice, and a line whose least argument
/// count is above its most.
fn faults(table: &[Function]) -> Vec<String> {
    let mut found = Vec::new();
    for pair in table.windows(2) {
        if let [one, other] = pair {
            match by_name(one.name, other.name) {
                Ordering::Less => {}
                Ordering::Equal => found.push(format!("{} twice", other.name)),
                Ordering::Greater => found.push(format!("{} out of order", other.name)),
            }
        }
    }
    for each in table {
        if each.arguments.start() > each.arguments.end() {
            found.push(format!("{} takes no argument count", each.name));
        }
    }
    found
}

#[test]
fn the_table_is_in_order_with_no_name_twice_and_a_range_to_each_line() {
    assert_eq!(faults(FUNCTIONS), Vec::<String>::new());
}

#[test]
fn a_table_out_of_order_fails_the_table_s_test() {
    let table = [line("B", 0, 1), line("A", 0, 1)];
    assert_eq!(faults(&table), ["A out of order"]);
}

#[test]
fn a_name_twice_fails_the_table_s_test_without_regard_to_case() {
    let table = [line("A", 0, 1), line("a", 0, 1)];
    assert_eq!(faults(&table), ["a twice"]);
}

#[test]
fn a_least_count_above_the_most_fails_the_table_s_test() {
    let table = [line("A", 2, 1)];
    assert_eq!(faults(&table), ["A takes no argument count"]);
}

#[test]
fn the_names_are_ordered_by_their_capitals() {
    // `_` is between the capitals and the small letters in ASCII: the order is the capitals'.
    let table = [line("A.B", 0, 0), line("AB", 0, 0), line("a_b", 0, 0)];
    assert_eq!(faults(&table), Vec::<String>::new());
}

#[test]
fn a_name_is_found_without_regard_to_case_and_past_the_standard_s_prefixes() {
    let table = [
        line("ABS", 1, 1),
        line("CEILING", 2, 2),
        line("ISO.CEILING", 1, 2),
        line("SUM", 1, 255),
    ];
    let found = |name: &str| find(&table, name).map(|each| each.name);
    assert_eq!(found("sum"), Some("SUM"));
    assert_eq!(found("Abs"), Some("ABS"));
    assert_eq!(found("ECMA.CEILING"), Some("CEILING"));
    assert_eq!(found("iso.sum"), Some("SUM"));
    // A function whose own name starts with a prefix is found by that name.
    assert_eq!(found("ISO.CEILING"), Some("ISO.CEILING"));
    assert_eq!(found("ISO."), None);
    assert_eq!(found("XIRR"), None);
    assert_eq!(found(""), None);
}

#[test]
fn the_public_lookup_reads_the_table_of_officekit() {
    assert!(function("XIRR").is_none());
    for each in FUNCTIONS {
        assert_eq!(function(each.name).map(|found| found.name), Some(each.name));
        let lower = each.name.to_ascii_lowercase();
        assert_eq!(function(&lower).map(|found| found.name), Some(each.name));
    }
}
