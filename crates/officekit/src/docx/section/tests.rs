use officekit_markup::common_simple_types::{
    MeasurementInTwentiethsOfAPoint, MeasurementInTwentiethsOfAPointMember, OnOffValue,
};
use officekit_markup::wordprocessing::{
    ColumnDefinitions, DecimalNumberValue, SingleColumnDefinition,
};

use super::{Column, Columns, columns};

/// An `ST_TwipsMeasure` of `value` twentieths of a point.
fn twips(value: i64) -> MeasurementInTwentiethsOfAPoint {
    MeasurementInTwentiethsOfAPoint::from(
        MeasurementInTwentiethsOfAPointMember::UnsignedDecimalNumberValue(value),
    )
}

/// An `ST_TwipsMeasure` spelled `text`, such as a universal measure.
fn twips_spelled(text: &str) -> MeasurementInTwentiethsOfAPoint {
    MeasurementInTwentiethsOfAPoint::from(text.to_owned())
}

/// A `w:col` of `w` with `space` after it.
fn col(
    w: Option<MeasurementInTwentiethsOfAPoint>,
    space: Option<MeasurementInTwentiethsOfAPoint>,
) -> SingleColumnDefinition {
    let mut element = SingleColumnDefinition::default();
    element.w = w;
    element.space = space;
    element
}

/// A `w:cols` stating `num` and `space`, and `equalWidth` when `equal` is given.
fn cols(equal: Option<bool>, num: Option<&str>, space: Option<i64>) -> ColumnDefinitions {
    let mut element = ColumnDefinitions::default();
    element.equal_width = equal.map(OnOffValue::from);
    element.num = num.map(|text| DecimalNumberValue::from(text.to_owned()));
    element.space = space.map(twips);
    element
}

/// The standard's example of own widths: `<w:cols w:equalWidth="0">` with a `w:col` of 2640 and
/// 720 after it, then a `w:col` of 6000.
fn own_widths_example() -> ColumnDefinitions {
    let mut element = cols(Some(false), None, None);
    element.single_column_definition = alloc::vec![
        col(Some(twips(2640)), Some(twips(720))),
        col(Some(twips(6000)), None),
    ];
    element
}

/// One column as wide as `width`, with no line.
fn whole(width: u32) -> Columns {
    Columns::new(alloc::vec![Column::new(width, 0)], false)
}

#[test]
fn no_columns_stated_give_one_column_as_wide_as_the_text_area() {
    assert_eq!(columns(None, 9360), whole(9360));
}

#[test]
fn three_equal_columns_share_the_width_less_the_two_gaps() {
    let found = columns(Some(&cols(Some(true), Some("3"), Some(720))), 9360);
    let each = (9360 - 720 * 2) / 3;
    assert_eq!(
        found,
        Columns::new(
            alloc::vec![
                Column::new(each, 720),
                Column::new(each, 720),
                Column::new(each, 0),
            ],
            false
        )
    );
}

#[test]
fn the_last_equal_column_takes_what_the_division_leaves() {
    let found = columns(Some(&cols(Some(true), Some("3"), Some(720))), 9361);
    let each = (9361 - 720 * 2) / 3;
    let last = each + (9361 - 720 * 2) % 3;
    assert_eq!(
        found,
        Columns::new(
            alloc::vec![
                Column::new(each, 720),
                Column::new(each, 720),
                Column::new(last, 0),
            ],
            false
        )
    );
    assert_eq!(last, 2641);
}

#[test]
fn an_absent_space_is_the_schemas_720() {
    let found = columns(Some(&cols(Some(true), Some("2"), None)), 9360);
    let each = (9360 - 720) / 2;
    assert_eq!(
        found,
        Columns::new(
            alloc::vec![Column::new(each, 720), Column::new(each, 0)],
            false
        )
    );
}

#[test]
fn an_absent_num_is_the_schemas_one_column() {
    assert_eq!(
        columns(Some(&cols(Some(true), None, Some(720))), 9360),
        whole(9360)
    );
}

#[test]
fn own_widths_give_each_col_its_width_and_the_space_after_it() {
    assert_eq!(
        columns(Some(&own_widths_example()), 9360),
        Columns::new(
            alloc::vec![Column::new(2640, 720), Column::new(6000, 0)],
            false
        )
    );
}

#[test]
fn own_widths_ignore_the_num_and_the_space_of_cols() {
    let mut definitions = own_widths_example();
    definitions.num = Some(DecimalNumberValue::from("3".to_owned()));
    definitions.space = Some(twips(1440));
    assert_eq!(
        columns(Some(&definitions), 9360),
        Columns::new(
            alloc::vec![Column::new(2640, 720), Column::new(6000, 0)],
            false
        )
    );
}

#[test]
fn equal_widths_ignore_each_col() {
    let mut definitions = cols(Some(true), Some("3"), Some(1440));
    definitions.single_column_definition = alloc::vec![
        col(Some(twips(2880)), Some(twips(2880))),
        col(Some(twips(2880)), Some(twips(1440))),
        col(Some(twips(2880)), None),
    ];
    let each = (9360 - 1440 * 2) / 3;
    assert_eq!(
        columns(Some(&definitions), 9360),
        Columns::new(
            alloc::vec![
                Column::new(each, 1440),
                Column::new(each, 1440),
                Column::new(each, 0),
            ],
            false
        )
    );
}

#[test]
fn an_absent_equal_width_holds() {
    let found = columns(Some(&cols(None, Some("2"), Some(720))), 9360);
    let each = (9360 - 720) / 2;
    assert_eq!(
        found,
        Columns::new(
            alloc::vec![Column::new(each, 720), Column::new(each, 0)],
            false
        )
    );
}

#[test]
fn sep_draws_a_line_between_the_columns() {
    let mut definitions = cols(Some(true), Some("3"), Some(720));
    definitions.sep = Some(OnOffValue::from(true));
    assert!(columns(Some(&definitions), 9360).separator);
    definitions.sep = Some(OnOffValue::from(false));
    assert!(!columns(Some(&definitions), 9360).separator);
}

#[test]
fn a_space_that_leaves_no_room_gives_one_column() {
    assert_eq!(
        columns(Some(&cols(None, Some("10"), Some(2000))), 9360),
        whole(9360)
    );
    assert_eq!(
        columns(Some(&cols(Some(true), Some("10"), Some(2000))), 9360),
        whole(9360)
    );
}

#[test]
fn a_space_that_leaves_a_column_no_width_gives_one_column() {
    assert_eq!(
        columns(Some(&cols(Some(true), Some("3"), Some(4679))), 9360),
        whole(9360)
    );
    assert_eq!(
        columns(Some(&cols(Some(true), Some("3"), Some(4678))), 9360),
        Columns::new(
            alloc::vec![
                Column::new((9360 - 4678 * 2) / 3, 4678),
                Column::new((9360 - 4678 * 2) / 3, 4678),
                Column::new((9360 - 4678 * 2) / 3 + (9360 - 4678 * 2) % 3, 0),
            ],
            false
        )
    );
}

#[test]
fn a_num_of_zero_or_above_45_gives_one_column() {
    for num in ["0", "46", "-2"] {
        assert_eq!(
            columns(Some(&cols(Some(true), Some(num), Some(0))), 9360),
            whole(9360)
        );
    }
    let found = columns(Some(&cols(Some(true), Some("45"), Some(0))), 9400);
    assert_eq!(found.columns.len(), 45);
    assert_eq!(found.columns.first(), Some(&Column::new(9400 / 45, 0)));
    assert_eq!(
        found.columns.last(),
        Some(&Column::new(9400 / 45 + 9400 % 45, 0))
    );
}

#[test]
fn cols_that_give_no_column_give_one_column() {
    assert_eq!(
        columns(Some(&cols(Some(false), Some("3"), Some(720))), 9360),
        whole(9360)
    );
    let mut definitions = cols(Some(false), None, None);
    definitions.single_column_definition = alloc::vec![col(None, Some(twips(720)))];
    assert_eq!(columns(Some(&definitions), 9360), whole(9360));
}

#[test]
fn a_col_with_no_width_is_left_out_and_the_last_has_no_gap() {
    let mut definitions = cols(Some(false), None, None);
    definitions.single_column_definition = alloc::vec![
        col(Some(twips(3000)), Some(twips(500))),
        col(None, Some(twips(900))),
        col(Some(twips(4000)), Some(twips(800))),
    ];
    assert_eq!(
        columns(Some(&definitions), 9360),
        Columns::new(
            alloc::vec![Column::new(3000, 500), Column::new(4000, 0)],
            false
        )
    );
}

#[test]
fn a_universal_measure_is_read_in_twentieths_of_a_point() {
    let mut definitions = cols(Some(false), None, None);
    definitions.single_column_definition = alloc::vec![
        col(Some(twips_spelled("2in")), Some(twips_spelled("0.5in"))),
        col(Some(twips_spelled("72pt")), None),
    ];
    assert_eq!(
        columns(Some(&definitions), 9360),
        Columns::new(
            alloc::vec![Column::new(2 * 1440, 1440 / 2), Column::new(72 * 20, 0)],
            false
        )
    );
}

#[test]
fn a_space_that_is_no_value_is_as_if_absent() {
    let mut definitions = cols(Some(true), Some("2"), None);
    definitions.space = Some(twips_spelled("wide"));
    let each = (9360 - 720) / 2;
    assert_eq!(
        columns(Some(&definitions), 9360),
        Columns::new(
            alloc::vec![Column::new(each, 720), Column::new(each, 0)],
            false
        )
    );
}
