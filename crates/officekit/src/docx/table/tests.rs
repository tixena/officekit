use officekit_markup::wordprocessing::{
    BookmarkStart, CellLevelCustomXMLElement, CellLevelStructuredDocumentTag,
    CellLevelStructuredDocumentTagContent, RowLevelCustomXMLElement, RowLevelStructuredDocumentTag,
    RowLevelStructuredDocumentTagContent, TableCell, TableRowCellSpacing,
};
use officekit_markup::wordprocessing::{
    MeasurementOrPercentageValue, MeasurementOrPercentageValueMember, PreferredTableWidth,
    TableWidthUnits, TableWidthUnitsMember,
};
use officekit_markup::wordprocessing::{
    TableAlignmentException, TableAlignmentType, TableProperties,
};

use super::{
    BlockContent, ContentCellContent, ContentRowContent, ParagraphContent, PreferredWidth,
    RowAlignment, Table, TableRow, TableRowPropertiesContent, TableRows as _, TextRunContent,
    cell_spacing, every_cell, every_row, preferred_width, row_alignment,
};
use super::{FloatingAlignment, FloatingAnchor, FloatingPosition, floating};
use alloc::boxed::Box;
use alloc::vec::Vec;
use officekit_markup::common_simple_types::{
    HorizontalAlignmentLocation, MeasurementInTwentiethsOfAPoint, VerticalAlignmentLocation,
};
use officekit_markup::wordprocessing::{
    FloatingTableAllowsOverlap, FloatingTablePositioning, HorizontalAnchorLocation,
    SignedMeasurementInTwentiethsOfPoint, TableOverlapSetting, VerticalAnchorLocation,
};

const ROOM: u32 = 9360;

fn two_rows() -> Table {
    let mut table = Table::default();
    table.append_row(&["a", "b"]);
    table.append_row(&["c", "d"]);
    table
}

fn marked(row: &TableRow) -> bool {
    row.properties.as_ref().is_some_and(|properties| {
        properties
            .content
            .iter()
            .any(|item| matches!(item, TableRowPropertiesContent::RepeatTableRow(_)))
    })
}

fn row_with_cells(cells: usize) -> TableRow {
    let mut table = Table::default();
    let texts = alloc::vec!["x"; cells];
    table.append_row(&texts).clone()
}

fn sdt_row() -> ContentRowContent {
    let mut control = RowLevelStructuredDocumentTag::default();
    control.content = Some(Box::new(RowLevelStructuredDocumentTagContent::default()));
    ContentRowContent::from(control)
}

#[test]
fn append_row_holds_one_preserved_paragraph_per_cell() {
    let mut table = Table::default();
    let row = table.append_row(&[" a ", "b"]);
    assert_eq!(row.content.len(), 2);
    assert!(matches!(
        row.content.first(),
        Some(ContentCellContent::TableCell(cell))
            if matches!(
                cell.content.as_slice(),
                [BlockContent::Paragraph(paragraph)]
                    if matches!(
                        paragraph.content.as_slice(),
                        [ParagraphContent::TextRun(run)]
                            if matches!(
                                run.content.as_slice(),
                                [TextRunContent::Text(text)]
                                    if text.space.as_deref() == Some("preserve") && &*text.value == " a "
                            )
                    )
            )
    ));
    assert_eq!(table.table_rows().count(), 1);
}

#[test]
fn repeat_header_rows_marks_only_the_first_rows() {
    let mut table = two_rows();
    table.repeat_header_rows(1);
    let flags: Vec<bool> = table.table_rows().map(marked).collect();
    assert_eq!(flags, [true, false]);
    table.repeat_header_rows(2);
    table.repeat_header_rows(0);
    assert!(table.table_rows().all(|row| !marked(row)));
}

#[test]
fn insert_row_keeps_a_bookmark_before_the_new_row() {
    let mut table = two_rows();
    table
        .content_row_content
        .insert(1, ContentRowContent::from(BookmarkStart::default()));
    assert_eq!(table.insert_row(1, row_with_cells(3)), Ok(()));
    assert!(matches!(
        table.content_row_content[1],
        ContentRowContent::BookmarkStart(_)
    ));
    assert!(matches!(
        &table.content_row_content[2],
        ContentRowContent::TableRow(inserted) if inserted.content.len() == 3
    ));
    assert_eq!(table.table_rows().count(), 3);
}

#[test]
fn insert_row_at_the_row_count_goes_after_the_last_row() {
    let mut table = two_rows();
    assert_eq!(table.insert_row(2, row_with_cells(1)), Ok(()));
    assert_eq!(table.table_rows().count(), 3);
    assert_eq!(
        table.table_rows().last().map(|row| row.content.len()),
        Some(1)
    );
}

#[test]
fn insert_row_above_the_row_count_gives_the_row_back() {
    let mut table = two_rows();
    let row = row_with_cells(4);
    let back = table.insert_row(3, row.clone());
    assert_eq!(back, Err(Box::new(row)));
    assert_eq!(table.table_rows().count(), 2);
}

#[test]
fn remove_row_skips_a_row_level_content_control() {
    let mut table = two_rows();
    table.content_row_content.insert(1, sdt_row());
    let removed = table.remove_row(1);
    assert_eq!(removed.map(|row| row.content.len()), Some(2));
    assert_eq!(table.table_rows().count(), 1);
    assert!(matches!(
        table.content_row_content[1],
        ContentRowContent::RowLevelStructuredDocumentTag(_)
    ));
    assert_eq!(table.remove_row(1), None);
}

#[test]
fn table_rows_skips_a_row_level_content_control() {
    let mut table = two_rows();
    table.content_row_content.insert(1, sdt_row());
    assert_eq!(table.table_rows().count(), 2);
}

#[test]
fn every_row_takes_the_rows_inside_content_controls_and_custom_xml_in_order() {
    let mut table = two_rows();
    let mut control = RowLevelStructuredDocumentTag::default();
    let mut inner = RowLevelStructuredDocumentTagContent::default();
    inner.content = alloc::vec![ContentRowContent::from(row_with_cells(3))];
    control.content = Some(Box::new(inner));
    let mut custom = RowLevelCustomXMLElement::default();
    custom.content = alloc::vec![ContentRowContent::from(row_with_cells(4))];
    table
        .content_row_content
        .insert(1, ContentRowContent::from(control));
    table
        .content_row_content
        .push(ContentRowContent::from(custom));
    let widths: Vec<usize> = every_row(&table)
        .iter()
        .map(|row| row.content.len())
        .collect();
    assert_eq!(widths, [2, 3, 2, 4]);
}

#[test]
fn every_cell_takes_the_cells_inside_content_controls_and_custom_xml_in_order() {
    let tagged = |id: &str| {
        let mut cell = TableCell::default();
        cell.id = Some(Box::from(id));
        ContentCellContent::from(cell)
    };
    let mut control = CellLevelStructuredDocumentTag::default();
    let mut inner = CellLevelStructuredDocumentTagContent::default();
    inner.content = alloc::vec![tagged("b")];
    control.content = Some(Box::new(inner));
    let mut custom = CellLevelCustomXMLElement::default();
    custom.content = alloc::vec![tagged("c")];
    let mut row = TableRow::default();
    row.content = alloc::vec![
        tagged("a"),
        ContentCellContent::from(control),
        ContentCellContent::from(custom),
        ContentCellContent::from(BookmarkStart::default()),
        tagged("d"),
    ];
    let ids: Vec<Option<&str>> = every_cell(&row)
        .iter()
        .map(|cell| cell.id.as_deref())
        .collect();
    assert_eq!(ids, [Some("a"), Some("b"), Some("c"), Some("d")]);
}

fn table_width(
    units: Option<TableWidthUnitsMember>,
    measure: Option<MeasurementOrPercentageValueMember>,
) -> PreferredTableWidth {
    let mut width = PreferredTableWidth::default();
    width.r#type = units.map(TableWidthUnits::Member);
    width.w = measure.map(MeasurementOrPercentageValue::Member);
    width
}

fn bare(number: i64) -> MeasurementOrPercentageValueMember {
    MeasurementOrPercentageValueMember::PercentageValueWithoutPercentSign(number)
}

#[test]
fn a_dxa_width_is_its_twentieths() {
    let width = table_width(Some(TableWidthUnitsMember::Dxa), Some(bare(4320)));
    assert_eq!(
        preferred_width(Some(&width), ROOM),
        Some(PreferredWidth::Twentieths(4320))
    );
}

#[test]
fn a_pct_of_5000_is_all_of_the_room() {
    let width = table_width(Some(TableWidthUnitsMember::Pct), Some(bare(5000)));
    assert_eq!(
        preferred_width(Some(&width), ROOM),
        Some(PreferredWidth::Twentieths(ROOM))
    );
}

#[test]
fn a_pct_of_2500_is_half_of_the_room() {
    let width = table_width(Some(TableWidthUnitsMember::Pct), Some(bare(2500)));
    assert_eq!(
        preferred_width(Some(&width), ROOM),
        Some(PreferredWidth::Twentieths(ROOM / 2))
    );
}

#[test]
fn a_pct_past_a_hundred_percent_is_kept() {
    let width = table_width(Some(TableWidthUnitsMember::Pct), Some(bare(7500)));
    assert_eq!(
        preferred_width(Some(&width), ROOM),
        Some(PreferredWidth::Twentieths(ROOM * 3 / 2))
    );
}

#[test]
fn a_pct_with_a_percent_sign_is_that_share_of_the_room() {
    let width = table_width(
        Some(TableWidthUnitsMember::Pct),
        Some(MeasurementOrPercentageValueMember::PercentageValueWithSign(
            50.0,
        )),
    );
    assert_eq!(
        preferred_width(Some(&width), ROOM),
        Some(PreferredWidth::Twentieths(ROOM / 2))
    );
}

#[test]
fn a_share_is_rounded_to_the_nearest_twentieth() {
    let below = table_width(Some(TableWidthUnitsMember::Pct), Some(bare(3333)));
    let exact = 9360 * 3333;
    assert_eq!(exact % 5000, 1880);
    assert_eq!(
        preferred_width(Some(&below), ROOM),
        Some(PreferredWidth::Twentieths(exact / 5000))
    );
    let above = table_width(Some(TableWidthUnitsMember::Pct), Some(bare(1)));
    assert_eq!(ROOM % 5000, 4360);
    assert_eq!(
        preferred_width(Some(&above), ROOM),
        Some(PreferredWidth::Twentieths(ROOM / 5000 + 1))
    );
}

#[test]
fn a_dxa_with_a_percent_sign_is_a_share_and_a_pct_with_a_length_is_that_length() {
    let share = table_width(
        Some(TableWidthUnitsMember::Dxa),
        Some(MeasurementOrPercentageValueMember::PercentageValueWithSign(
            25.0,
        )),
    );
    assert_eq!(
        preferred_width(Some(&share), ROOM),
        Some(PreferredWidth::Twentieths(ROOM / 4))
    );
    let length = table_width(
        Some(TableWidthUnitsMember::Pct),
        MeasurementOrPercentageValue::parse("3in").ok(),
    );
    assert_eq!(
        preferred_width(Some(&length), ROOM),
        Some(PreferredWidth::Twentieths(3 * 1440))
    );
}

#[test]
fn auto_is_auto_whatever_its_value() {
    let width = table_width(Some(TableWidthUnitsMember::Auto), Some(bare(4320)));
    assert_eq!(
        preferred_width(Some(&width), ROOM),
        Some(PreferredWidth::Auto)
    );
}

#[test]
fn nil_and_an_absent_element_are_no_width() {
    let width = table_width(Some(TableWidthUnitsMember::Nil), Some(bare(4320)));
    assert_eq!(preferred_width(Some(&width), ROOM), None);
    assert_eq!(preferred_width(None, ROOM), None);
}

#[test]
fn a_value_that_is_no_value_is_no_width() {
    let mut width = table_width(Some(TableWidthUnitsMember::Dxa), None);
    width.w = Some(MeasurementOrPercentageValue::Spelled(Box::from("wide")));
    assert_eq!(preferred_width(Some(&width), ROOM), None);
    let mut unit = table_width(None, Some(bare(4320)));
    unit.r#type = Some(TableWidthUnits::Spelled(Box::from("em")));
    assert_eq!(preferred_width(Some(&unit), ROOM), None);
}

#[test]
fn a_width_below_zero_is_no_width() {
    let width = table_width(Some(TableWidthUnitsMember::Dxa), Some(bare(-1)));
    assert_eq!(preferred_width(Some(&width), ROOM), None);
}

#[test]
fn an_absent_type_reads_as_dxa_and_an_absent_value_as_zero() {
    let typeless = table_width(None, Some(bare(4320)));
    assert_eq!(
        preferred_width(Some(&typeless), ROOM),
        Some(PreferredWidth::Twentieths(4320))
    );
    let valueless = table_width(Some(TableWidthUnitsMember::Pct), None);
    assert_eq!(
        preferred_width(Some(&valueless), ROOM),
        Some(PreferredWidth::Twentieths(0))
    );
}

fn spelled<T>(make: fn(Box<str>) -> T, text: &str) -> T {
    make(Box::from(text))
}

fn placed() -> FloatingTablePositioning {
    FloatingTablePositioning::default()
}

fn overlap_of(text: &str) -> FloatingTableAllowsOverlap {
    let mut element = FloatingTableAllowsOverlap::default();
    element.val = Some(spelled(TableOverlapSetting::Spelled, text));
    element
}

#[test]
fn an_empty_floating_table_takes_every_default() {
    let table = floating(Some(&placed()), None).map(|found| {
        (
            found.across().anchor(),
            found.across().position(),
            found.down().anchor(),
            found.down().position(),
            found.distances(),
            found.overlap(),
        )
    });
    assert_eq!(
        table,
        Some((
            FloatingAnchor::Page,
            FloatingPosition::Offset(0),
            FloatingAnchor::Page,
            FloatingPosition::Offset(0),
            (0, 0, 0, 0),
            true
        ))
    );
}

#[test]
fn no_positioning_is_not_floating_whatever_the_overlap() {
    assert_eq!(floating(None, Some(&overlap_of("never"))), None);
    assert_eq!(floating(None, None), None);
}

#[test]
fn distances_come_in_bottom_left_right_top_order() {
    let mut stated = placed();
    stated.bottom_from_text = Some(spelled(MeasurementInTwentiethsOfAPoint::Spelled, "1"));
    stated.left_from_text = Some(spelled(MeasurementInTwentiethsOfAPoint::Spelled, "2"));
    stated.right_from_text = Some(spelled(MeasurementInTwentiethsOfAPoint::Spelled, "3"));
    stated.top_from_text = Some(spelled(MeasurementInTwentiethsOfAPoint::Spelled, "4"));
    assert_eq!(
        floating(Some(&stated), None).map(|found| found.distances()),
        Some((1, 2, 3, 4))
    );
}

#[test]
fn a_distance_that_is_no_value_reads_as_omitted() {
    let mut stated = placed();
    stated.left_from_text = Some(spelled(MeasurementInTwentiethsOfAPoint::Spelled, "far"));
    stated.top_from_text = Some(spelled(MeasurementInTwentiethsOfAPoint::Spelled, "-5"));
    assert_eq!(
        floating(Some(&stated), None).map(|found| found.distances()),
        Some((0, 0, 0, 0))
    );
}

#[test]
fn anchors_are_read_and_a_value_outside_the_list_is_page() {
    let mut stated = placed();
    stated.horz_anchor = Some(spelled(HorizontalAnchorLocation::Spelled, "margin"));
    stated.vert_anchor = Some(spelled(VerticalAnchorLocation::Spelled, "text"));
    assert_eq!(
        floating(Some(&stated), None).map(|found| (found.across().anchor(), found.down().anchor())),
        Some((FloatingAnchor::Margin, FloatingAnchor::Text))
    );
    stated.horz_anchor = Some(spelled(HorizontalAnchorLocation::Spelled, "column"));
    stated.vert_anchor = Some(spelled(VerticalAnchorLocation::Spelled, "line"));
    assert_eq!(
        floating(Some(&stated), None).map(|found| (found.across().anchor(), found.down().anchor())),
        Some((FloatingAnchor::Page, FloatingAnchor::Page))
    );
}

#[test]
fn a_negative_offset_is_before_the_anchor() {
    let mut stated = placed();
    stated.tblp_x = Some(spelled(
        SignedMeasurementInTwentiethsOfPoint::Spelled,
        "-720",
    ));
    stated.tblp_y = Some(spelled(
        SignedMeasurementInTwentiethsOfPoint::Spelled,
        "1in",
    ));
    assert_eq!(
        floating(Some(&stated), None)
            .map(|found| (found.across().position(), found.down().position())),
        Some((
            FloatingPosition::Offset(-720),
            FloatingPosition::Offset(1440)
        ))
    );
}

#[test]
fn the_x_spec_supersedes_the_x_and_without_it_the_x_stands() {
    let mut stated = placed();
    stated.tblp_x = Some(spelled(
        SignedMeasurementInTwentiethsOfPoint::Spelled,
        "720",
    ));
    assert_eq!(
        floating(Some(&stated), None).map(|found| found.across().position()),
        Some(FloatingPosition::Offset(720))
    );
    stated.tblp_x_spec = Some(spelled(HorizontalAlignmentLocation::Spelled, "center"));
    assert_eq!(
        floating(Some(&stated), None).map(|found| found.across().position()),
        Some(FloatingPosition::Alignment(FloatingAlignment::Center))
    );
}

#[test]
fn every_horizontal_alignment_has_its_place() {
    let cases = [
        ("center", FloatingAlignment::Center),
        ("inside", FloatingAlignment::Inside),
        ("left", FloatingAlignment::Start),
        ("outside", FloatingAlignment::Outside),
        ("right", FloatingAlignment::End),
    ];
    for (text, expected) in cases {
        let mut stated = placed();
        stated.tblp_x_spec = Some(spelled(HorizontalAlignmentLocation::Spelled, text));
        assert_eq!(
            floating(Some(&stated), None).map(|found| found.across().position()),
            Some(FloatingPosition::Alignment(expected))
        );
    }
}

#[test]
fn an_x_spec_outside_the_list_reads_as_omitted() {
    let mut stated = placed();
    stated.tblp_x = Some(spelled(
        SignedMeasurementInTwentiethsOfPoint::Spelled,
        "720",
    ));
    stated.tblp_x_spec = Some(spelled(HorizontalAlignmentLocation::Spelled, "middle"));
    assert_eq!(
        floating(Some(&stated), None).map(|found| found.across().position()),
        Some(FloatingPosition::Offset(720))
    );
}

#[test]
fn the_y_spec_supersedes_the_y_off_the_text_anchor() {
    let cases = [
        ("bottom", FloatingAlignment::End),
        ("center", FloatingAlignment::Center),
        ("inline", FloatingAlignment::Inline),
        ("inside", FloatingAlignment::Inside),
        ("outside", FloatingAlignment::Outside),
        ("top", FloatingAlignment::Start),
    ];
    for anchor in ["page", "margin"] {
        for (text, expected) in cases {
            let mut stated = placed();
            stated.vert_anchor = Some(spelled(VerticalAnchorLocation::Spelled, anchor));
            stated.tblp_y = Some(spelled(
                SignedMeasurementInTwentiethsOfPoint::Spelled,
                "240",
            ));
            stated.tblp_y_spec = Some(spelled(VerticalAlignmentLocation::Spelled, text));
            assert_eq!(
                floating(Some(&stated), None).map(|found| found.down().position()),
                Some(FloatingPosition::Alignment(expected))
            );
        }
    }
    let mut stated = placed();
    stated.tblp_y = Some(spelled(
        SignedMeasurementInTwentiethsOfPoint::Spelled,
        "240",
    ));
    assert_eq!(
        floating(Some(&stated), None).map(|found| found.down().position()),
        Some(FloatingPosition::Offset(240))
    );
}

#[test]
fn a_text_anchor_ignores_the_y_spec() {
    let mut stated = placed();
    stated.vert_anchor = Some(spelled(VerticalAnchorLocation::Spelled, "text"));
    stated.tblp_y = Some(spelled(
        SignedMeasurementInTwentiethsOfPoint::Spelled,
        "240",
    ));
    stated.tblp_y_spec = Some(spelled(VerticalAlignmentLocation::Spelled, "center"));
    assert_eq!(
        floating(Some(&stated), None).map(|found| found.down().position()),
        Some(FloatingPosition::Offset(240))
    );
    stated.tblp_y = None;
    assert_eq!(
        floating(Some(&stated), None).map(|found| found.down().position()),
        Some(FloatingPosition::Offset(0))
    );
}

#[test]
fn only_never_stops_overlap() {
    let stated = placed();
    let allows = |overlap: Option<&FloatingTableAllowsOverlap>| {
        floating(Some(&stated), overlap).map(|found| found.overlap())
    };
    assert_eq!(allows(None), Some(true));
    assert_eq!(
        allows(Some(&FloatingTableAllowsOverlap::default())),
        Some(true)
    );
    assert_eq!(allows(Some(&overlap_of("overlap"))), Some(true));
    assert_eq!(allows(Some(&overlap_of("never"))), Some(false));
    assert_eq!(allows(Some(&overlap_of("sometimes"))), Some(true));
}

fn level(
    units: Option<TableWidthUnitsMember>,
    measure: Option<MeasurementOrPercentageValueMember>,
) -> TableRowCellSpacing {
    let mut spacing = TableRowCellSpacing::default();
    spacing.r#type = units.map(TableWidthUnits::Member);
    spacing.w = measure.map(MeasurementOrPercentageValue::Member);
    spacing
}

fn dxa(twentieths: i64) -> TableRowCellSpacing {
    level(Some(TableWidthUnitsMember::Dxa), Some(bare(twentieths)))
}

#[test]
fn each_spacing_level_alone_is_in_force() {
    assert_eq!(cell_spacing(Some(&dxa(40)), None, None), Some(40));
    assert_eq!(cell_spacing(None, Some(&dxa(60)), None), Some(60));
    assert_eq!(cell_spacing(None, None, Some(&dxa(100))), Some(100));
}

#[test]
fn a_nearer_level_supersedes_a_farther_one() {
    let (own, excepted, table) = (dxa(40), dxa(60), dxa(100));
    assert_eq!(cell_spacing(Some(&own), Some(&excepted), None), Some(40));
    assert_eq!(cell_spacing(Some(&own), None, Some(&table)), Some(40));
    assert_eq!(cell_spacing(None, Some(&excepted), Some(&table)), Some(60));
    assert_eq!(
        cell_spacing(Some(&own), Some(&excepted), Some(&table)),
        Some(40)
    );
}

#[test]
fn nil_and_zero_at_a_level_are_no_spacing_over_a_length_below() {
    let nil = level(Some(TableWidthUnitsMember::Nil), Some(bare(50)));
    let zero = dxa(0);
    let (excepted, table) = (dxa(60), dxa(100));
    assert_eq!(
        cell_spacing(Some(&nil), Some(&excepted), Some(&table)),
        None
    );
    assert_eq!(cell_spacing(None, Some(&nil), Some(&table)), None);
    assert_eq!(cell_spacing(Some(&zero), None, Some(&table)), None);
}

#[test]
fn pct_and_auto_at_a_level_leave_the_length_below_in_force() {
    for units in [TableWidthUnitsMember::Pct, TableWidthUnitsMember::Auto] {
        let ignored = level(Some(units), Some(bare(50)));
        let (excepted, table) = (dxa(60), dxa(100));
        assert_eq!(
            cell_spacing(Some(&ignored), Some(&excepted), Some(&table)),
            Some(60)
        );
        assert_eq!(cell_spacing(None, Some(&ignored), Some(&table)), Some(100));
        assert_eq!(cell_spacing(None, None, Some(&ignored)), None);
    }
}

#[test]
fn a_negative_length_is_zero_and_an_unreadable_value_is_ignored() {
    let table = dxa(100);
    assert_eq!(cell_spacing(Some(&dxa(-5)), None, Some(&table)), None);
    let mut spelled = dxa(40);
    spelled.w = Some(MeasurementOrPercentageValue::Spelled(Box::from("wide")));
    assert_eq!(cell_spacing(Some(&spelled), None, Some(&table)), Some(100));
    let mut unit = dxa(40);
    unit.r#type = Some(TableWidthUnits::Spelled(Box::from("em")));
    assert_eq!(cell_spacing(Some(&unit), None, Some(&table)), Some(100));
}

#[test]
fn an_absent_type_reads_as_dxa_and_no_level_is_no_spacing() {
    assert_eq!(
        cell_spacing(Some(&level(None, Some(bare(40)))), None, None),
        Some(40)
    );
    assert_eq!(cell_spacing(None, None, None), None);
}

fn jc(text: &str) -> TableAlignmentException {
    let mut element = TableAlignmentException::default();
    element.val = Some(TableAlignmentType::from(text.to_owned()));
    element
}

fn table_jc(text: &str) -> TableProperties {
    let mut properties = TableProperties::default();
    properties.table_alignment_exception = Some(Box::new(jc(text)));
    properties
}

#[test]
fn a_row_s_own_alignment_alone_is_in_force() {
    assert_eq!(
        row_alignment(Some(&jc("center")), &TableProperties::default()),
        RowAlignment::Center
    );
}

#[test]
fn the_table_s_alignment_alone_is_in_force() {
    assert_eq!(row_alignment(None, &table_jc("end")), RowAlignment::End);
}

#[test]
fn a_row_s_own_alignment_wins_over_the_table_s() {
    assert_eq!(
        row_alignment(Some(&jc("start")), &table_jc("center")),
        RowAlignment::Start
    );
}

#[test]
fn a_row_with_no_alignment_anywhere_is_at_the_start() {
    assert_eq!(
        row_alignment(None, &TableProperties::default()),
        RowAlignment::Start
    );
}

#[test]
fn the_transitional_values_read_as_start_and_end() {
    let none = TableProperties::default();
    assert_eq!(row_alignment(Some(&jc("left")), &none), RowAlignment::Start);
    assert_eq!(row_alignment(Some(&jc("right")), &none), RowAlignment::End);
}

#[test]
fn a_value_outside_the_list_reads_as_omitted() {
    assert_eq!(
        row_alignment(Some(&jc("both")), &table_jc("center")),
        RowAlignment::Center
    );
    assert_eq!(
        row_alignment(Some(&jc("both")), &TableProperties::default()),
        RowAlignment::Start
    );
}
