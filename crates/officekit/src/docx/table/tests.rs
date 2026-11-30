use officekit_markup::wordprocessing::{
    BookmarkStart, CellLevelCustomXMLElement, CellLevelStructuredDocumentTag,
    CellLevelStructuredDocumentTagContent, RowLevelCustomXMLElement, RowLevelStructuredDocumentTag,
    RowLevelStructuredDocumentTagContent, TableCell,
};
use officekit_markup::wordprocessing::{
    MeasurementOrPercentageValue, MeasurementOrPercentageValueMember, PreferredTableWidth,
    TableWidthUnits, TableWidthUnitsMember,
};

use super::{
    BlockContent, ContentCellContent, ContentRowContent, ParagraphContent, PreferredWidth, Table,
    TableRow, TableRowPropertiesContent, TableRows as _, TextRunContent, every_cell, every_row,
    preferred_width,
};
use alloc::boxed::Box;
use alloc::vec::Vec;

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
