use officekit_markup::common_simple_types::{
    MeasurementInTwentiethsOfAPoint, MeasurementInTwentiethsOfAPointMember, OnOffValue,
};
use officekit_markup::wordprocessing::{
    ColumnDefinitions, DecimalNumberValue, LineNumberingRestartPosition, LineNumberingSettings,
    SingleColumnDefinition,
};

use officekit_markup::wordprocessing::{
    BottomBorderWith, DocumentGrid, DocumentGridTypes, PageBorderDisplayOptions,
    PageBorderPositioningBase, PageBorderZOrder, PageBorders as MarkupPageBorders,
    TableCellVerticalAlignment, TopBorderWith, VerticalAlignmentType,
};

use super::{
    BorderBase, BorderPages, Column, Columns, GridKind, LineNumberRestart, LineNumbering,
    VerticalAlignment, columns, document_grid, line_numbering, page_borders, vertical_alignment,
};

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

#[test]
fn page_borders_with_no_attribute_have_the_schemas_defaults() {
    let found = page_borders(&MarkupPageBorders::default());
    assert_eq!(found.base, BorderBase::Text);
    assert_eq!(found.pages, BorderPages::All);
    assert!(found.front);
    assert_eq!(found.top, None);
    assert_eq!(found.bottom, None);
    assert_eq!(found.left, None);
    assert_eq!(found.right, None);
}

#[test]
fn page_borders_give_each_stated_value() {
    let bases = [("page", BorderBase::Page), ("text", BorderBase::Text)];
    for (text, expected) in bases {
        let mut element = MarkupPageBorders::default();
        element.offset_from = Some(PageBorderPositioningBase::from(text.to_owned()));
        assert_eq!(page_borders(&element).base, expected, "{text}");
    }
    let displays = [
        ("allPages", BorderPages::All),
        ("firstPage", BorderPages::First),
        ("notFirstPage", BorderPages::NotFirst),
    ];
    for (text, expected) in displays {
        let mut element = MarkupPageBorders::default();
        element.display = Some(PageBorderDisplayOptions::from(text.to_owned()));
        assert_eq!(page_borders(&element).pages, expected, "{text}");
    }
    let orders = [("back", false), ("front", true)];
    for (text, expected) in orders {
        let mut element = MarkupPageBorders::default();
        element.z_order = Some(PageBorderZOrder::from(text.to_owned()));
        assert_eq!(page_borders(&element).front, expected, "{text}");
    }
}

#[test]
fn page_borders_with_an_unknown_value_have_the_default() {
    let mut element = MarkupPageBorders::default();
    element.offset_from = Some(PageBorderPositioningBase::from("margin".to_owned()));
    element.display = Some(PageBorderDisplayOptions::from("secondPage".to_owned()));
    element.z_order = Some(PageBorderZOrder::from("middle".to_owned()));
    let found = page_borders(&element);
    assert_eq!(found.base, BorderBase::Text);
    assert_eq!(found.pages, BorderPages::All);
    assert!(found.front);
}

#[test]
fn page_borders_give_the_sides_that_are_present() {
    let mut element = MarkupPageBorders::default();
    element.top_border = Some(Box::new(TopBorderWith::default()));
    element.bottom_border = Some(Box::new(BottomBorderWith::default()));
    let found = page_borders(&element);
    assert!(found.top.is_some());
    assert!(found.bottom.is_some());
    assert_eq!(found.left, None);
    assert_eq!(found.right, None);
}

/// A `w:docGrid` of `kind` and `pitch`, each only when given.
fn grid(kind: Option<&str>, pitch: Option<&str>) -> DocumentGrid {
    let mut element = DocumentGrid::default();
    element.r#type = kind.map(|text| DocumentGridTypes::from(text.to_owned()));
    element.line_pitch = pitch.map(|text| DecimalNumberValue::from(text.to_owned()));
    element
}

#[test]
fn no_grid_or_a_grid_with_no_type_is_the_default_kind_with_no_pitch() {
    for found in [
        None,
        Some(grid(None, Some("360"))),
        Some(grid(Some("default"), Some("360"))),
    ] {
        let result = document_grid(found.as_ref());
        assert_eq!(result.kind, GridKind::Default);
        assert_eq!(result.line_pitch, None);
    }
}

#[test]
fn a_grid_of_lines_gives_its_line_pitch() {
    let kinds = [
        ("lines", GridKind::Lines),
        ("linesAndChars", GridKind::LinesAndChars),
        ("snapToChars", GridKind::SnapToChars),
    ];
    for (text, expected) in kinds {
        let result = document_grid(Some(&grid(Some(text), Some("360"))));
        assert_eq!(result.kind, expected, "{text}");
        assert_eq!(result.line_pitch, Some(360), "{text}");
    }
}

#[test]
fn a_line_pitch_of_zero_or_less_or_none_gives_no_pitch() {
    for pitch in [Some("0"), Some("-5"), Some("many"), None] {
        let result = document_grid(Some(&grid(Some("lines"), pitch)));
        assert_eq!(result.kind, GridKind::Lines);
        assert_eq!(result.line_pitch, None, "{pitch:?}");
    }
}

#[test]
fn a_grid_of_an_unknown_type_is_the_default_kind() {
    let result = document_grid(Some(&grid(Some("rows"), Some("360"))));
    assert_eq!(result.kind, GridKind::Default);
    assert_eq!(result.line_pitch, None);
}

/// A grid whose `w:charSpace` is `space`.
fn grid_with_char_space(space: Option<&str>) -> DocumentGrid {
    let mut element = DocumentGrid::default();
    element.char_space = space.map(|text| DecimalNumberValue::from(text.to_owned()));
    element
}

#[test]
fn an_absent_char_space_is_zero() {
    assert!(document_grid(None).char_space.abs() < f64::EPSILON);
    let result = document_grid(Some(&grid_with_char_space(None)));
    assert!(result.char_space.abs() < f64::EPSILON);
}

#[test]
fn a_char_space_is_its_value_over_4096_points() {
    let positive = document_grid(Some(&grid_with_char_space(Some("2048"))));
    assert!((positive.char_space - 0.5).abs() < f64::EPSILON);
    let negative = document_grid(Some(&grid_with_char_space(Some("-8192"))));
    assert!((negative.char_space + 2.0).abs() < f64::EPSILON);
}

#[test]
fn the_standards_char_space_example_is_ten_points() {
    let result = document_grid(Some(&grid_with_char_space(Some("40960"))));
    assert!((result.char_space - 10.0).abs() < f64::EPSILON);
}

#[test]
fn no_vertical_alignment_is_top() {
    assert_eq!(vertical_alignment(None), VerticalAlignment::Top);
    let empty = TableCellVerticalAlignment::default();
    assert_eq!(vertical_alignment(Some(&empty)), VerticalAlignment::Top);
}

#[test]
fn each_stated_vertical_alignment_is_given() {
    let values = [
        ("both", VerticalAlignment::Both),
        ("bottom", VerticalAlignment::Bottom),
        ("center", VerticalAlignment::Center),
        ("top", VerticalAlignment::Top),
        ("middle", VerticalAlignment::Top),
    ];
    for (text, expected) in values {
        let mut element = TableCellVerticalAlignment::default();
        element.val = Some(VerticalAlignmentType::from(text.to_owned()));
        assert_eq!(vertical_alignment(Some(&element)), expected, "{text}");
    }
}

/// A `w:lnNumType` stating each attribute that is given.
fn line_numbers(
    count_by: Option<&str>,
    distance: Option<MeasurementInTwentiethsOfAPoint>,
    restart: Option<&str>,
    start: Option<&str>,
) -> LineNumberingSettings {
    let mut element = LineNumberingSettings::default();
    element.count_by = count_by.map(|text| DecimalNumberValue::from(text.to_owned()));
    element.distance = distance;
    element.restart = restart.map(|text| LineNumberingRestartPosition::from(text.to_owned()));
    element.start = start.map(|text| DecimalNumberValue::from(text.to_owned()));
    element
}

#[test]
fn no_line_numbering_element_is_no_numbering() {
    assert_eq!(line_numbering(None), None);
}

#[test]
fn a_count_by_that_is_missing_zero_negative_or_no_value_is_no_numbering() {
    for count_by in [None, Some("0"), Some("-1"), Some("-5"), Some("often")] {
        let element = line_numbers(count_by, Some(twips(720)), Some("newPage"), Some("3"));
        assert_eq!(line_numbering(Some(&element)), None, "{count_by:?}");
    }
}

#[test]
fn a_count_by_alone_has_the_standards_defaults() {
    let element = line_numbers(Some("1"), None, None, None);
    assert_eq!(
        line_numbering(Some(&element)),
        Some(LineNumbering::new(1, None, LineNumberRestart::NewPage, 1))
    );
}

#[test]
fn the_standards_example_of_a_start_and_a_count_by_is_read() {
    let element = line_numbers(Some("5"), None, None, Some("3"));
    let found = line_numbering(Some(&element)).unwrap();
    assert_eq!(found.count_by, 5);
    assert_eq!(found.start, 3);
}

#[test]
fn a_distance_is_in_points_and_none_when_zero_absent_or_no_value() {
    let cases = [
        (Some(twips(720)), Some(36.0_f64)),
        (Some(twips(30)), Some(1.5_f64)),
        (None, None),
        (Some(twips(0)), None),
        (Some(twips_spelled("far")), None),
    ];
    for (distance, expected) in cases {
        let element = line_numbers(Some("1"), distance, None, None);
        assert_eq!(line_numbering(Some(&element)).unwrap().distance, expected);
    }
}

#[test]
fn each_restart_value_is_read() {
    let restarts = [
        ("continuous", LineNumberRestart::Continuous),
        ("newPage", LineNumberRestart::NewPage),
        ("newSection", LineNumberRestart::NewSection),
        ("sometimes", LineNumberRestart::NewPage),
    ];
    for (text, expected) in restarts {
        let element = line_numbers(Some("1"), None, Some(text), None);
        assert_eq!(
            line_numbering(Some(&element)).unwrap().restart,
            expected,
            "{text}"
        );
    }
}

#[test]
fn a_start_that_is_no_value_is_one() {
    for (text, expected) in [("first", 1), ("-4", -4)] {
        let element = line_numbers(Some("1"), None, None, Some(text));
        assert_eq!(line_numbering(Some(&element)).unwrap().start, expected);
    }
}
