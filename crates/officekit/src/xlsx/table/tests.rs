use officekit_markup::spreadsheet::{
    BorderLineStylesMember, Font, FontContent, FontName, FormatId, Formats, Formatting,
    PatternTypeMember, StyleSheet, Table, TableColumn, TableStyle, TableStyleTableStyleElement,
    TableStyleTableStyleInfo, TableStyleType, TableStyles,
};

use super::{Edges, Placed, Region, Side, Styled, TableFormat, builtin};
use crate::xlsx::color::SheetColor;
use crate::xlsx::format::{
    CellFormats, CellLook, Differential, FillProperties, FontProperties, PatternProperties,
};
use crate::xlsx::reference::CellReference;

/// The cell at `column` and `row`, each from 1.
const fn at(column: u32, row: u32) -> CellReference {
    CellReference::new(column, row)
}

/// A differential format whose font states only the name `name`, which tells it apart.
fn dxf(name: &str) -> Formatting {
    let mut font_name = FontName::default();
    font_name.val = Some(name.into());
    let mut font = Font::default();
    font.content
        .push(FontContent::FontName(Box::new(font_name)));
    let mut format = Formatting::default();
    format.font = Some(Box::new(font));
    format
}

/// The `tableStyleElement` of type `kind` naming the format `dxf_id`, with the band size `size`.
fn element(kind: &str, dxf_id: Option<u32>, size: Option<&str>) -> TableStyleTableStyleElement {
    let mut element = TableStyleTableStyleElement::default();
    element.r#type = Some(TableStyleType::from(kind.to_owned()));
    element.dxf_id = dxf_id.map(|id| FormatId::from(id.to_string()));
    element.size = size.map(Into::into);
    element
}

/// The name of the font of `differential`, as [`dxf`] states it.
fn name_of<'styles>(differential: &Differential<'styles>) -> Option<&'styles str> {
    differential.font.map(FontProperties::from)?.name
}

/// The names of the formats of `placed`.
fn names<'styles>(placed: &[Placed<'styles>]) -> Vec<&'styles str> {
    placed
        .iter()
        .filter_map(|found| name_of(&found.differential))
        .collect()
}

/// The regions of the formats of the style that reach `cell`.
fn regions(format: &TableFormat<'_>, cell: CellReference) -> Vec<Region> {
    format
        .formats(cell)
        .iter()
        .map(|placed| placed.region)
        .collect()
}

/// A styles part whose `dxfs` are formats named by `dxfs`, in order, and whose `tableStyles` are
/// `styles` with the default `default`.
fn sheet(dxfs: &[&str], styles: Vec<TableStyle>, default: Option<&str>) -> CellFormats {
    let mut formats = Formats::default();
    formats.formatting = dxfs.iter().map(|name| dxf(name)).collect();
    let mut table_styles = TableStyles::default();
    table_styles.table_style = styles;
    table_styles.default_table_style = default.map(Into::into);
    let mut root = StyleSheet::default();
    root.formats = Some(Box::new(formats));
    root.table_styles = Some(Box::new(table_styles));
    CellFormats::new(Some(&root))
}

/// The workbook's table style `name` with `elements`.
fn style(name: &str, elements: Vec<TableStyleTableStyleElement>) -> TableStyle {
    let mut style = TableStyle::default();
    style.name = Some(name.into());
    style.table_style_element = elements;
    style
}

/// A table over `reference` whose `tableStyleInfo` names `name` and turns on each switch of
/// `switches`, by its attribute's name.
fn table(reference: &str, name: Option<&str>, switches: &[&str]) -> Table {
    let mut info = TableStyleTableStyleInfo::default();
    info.name = name.map(Into::into);
    for switch in switches {
        let on = Some("1".into());
        match *switch {
            "showColumnStripes" => info.show_column_stripes = on,
            "showFirstColumn" => info.show_first_column = on,
            "showLastColumn" => info.show_last_column = on,
            _ => info.show_row_stripes = on,
        }
    }
    let mut table = Table::default();
    table.r#ref = Some(reference.into());
    table.style_table_style_info = Some(Box::new(info));
    table
}

/// Edges with each side as given.
const fn edges(top: Side, right: Side, bottom: Side, left: Side) -> Edges {
    Edges {
        bottom,
        left,
        right,
        top,
    }
}

#[test]
fn the_sample_gives_the_header_row_and_the_first_stripe_of_table_style_medium_2() {
    let formats = CellFormats::default();
    let medium = table("A1:C4", Some("TableStyleMedium2"), &["showRowStripes"]);
    let format = TableFormat::new(&medium, &formats);
    assert_eq!(format.styled(), Styled::Builtin);
    assert_eq!(
        regions(&format, at(1, 1)),
        [Region::WholeTable, Region::HeaderRow]
    );
    assert_eq!(
        regions(&format, at(1, 2)),
        [Region::WholeTable, Region::FirstRowStripe]
    );
    assert_eq!(regions(&format, at(1, 3)), [Region::WholeTable]);
    assert_eq!(
        regions(&format, at(1, 4)),
        [Region::WholeTable, Region::FirstRowStripe]
    );
    let placed = format.formats(at(1, 2));
    let look = placed
        .iter()
        .fold(CellLook::of(&formats.format(0)), |look, found| {
            look.with(&found.differential)
        });
    let colour = SheetColor {
        theme: Some(4),
        tint: Some("0.79998168889431442"),
        ..SheetColor::default()
    };
    assert_eq!(look.fill_colour(), Some(colour));
}

#[test]
fn a_row_stripe_is_laid_after_a_column_stripe_and_both_after_the_whole_table() {
    let formats = sheet(
        &["whole", "column", "row"],
        vec![style(
            "Banded",
            vec![
                element("firstRowStripe", Some(2), None),
                element("firstColumnStripe", Some(1), None),
                element("wholeTable", Some(0), None),
            ],
        )],
        None,
    );
    let banded = table(
        "A1:C4",
        Some("Banded"),
        &["showRowStripes", "showColumnStripes"],
    );
    let format = TableFormat::new(&banded, &formats);
    assert_eq!(format.styled(), Styled::Workbook);
    let placed = format.formats(at(1, 2));
    assert_eq!(names(&placed), ["whole", "column", "row"]);
    assert_eq!(
        placed.iter().map(|found| found.region).collect::<Vec<_>>(),
        [
            Region::WholeTable,
            Region::FirstColumnStripe,
            Region::FirstRowStripe
        ]
    );
}

#[test]
fn a_stripe_of_two_rows_alternates_with_a_second_of_two() {
    let formats = sheet(
        &["first", "second"],
        vec![style(
            "Wide",
            vec![
                element("firstRowStripe", Some(0), Some("2")),
                element("secondRowStripe", Some(1), Some("2")),
            ],
        )],
        None,
    );
    let wide = table("A1:A7", Some("Wide"), &["showRowStripes"]);
    let format = TableFormat::new(&wide, &formats);
    let stripes: Vec<Vec<Region>> = (2..=7).map(|row| regions(&format, at(1, row))).collect();
    assert_eq!(
        stripes,
        [
            [Region::FirstRowStripe],
            [Region::FirstRowStripe],
            [Region::SecondRowStripe],
            [Region::SecondRowStripe],
            [Region::FirstRowStripe],
            [Region::FirstRowStripe],
        ]
    );
}

#[test]
fn a_stripe_of_two_rows_alternates_with_a_second_of_one_as_the_standard_draws_it() {
    let formats = sheet(
        &["first", "second"],
        vec![style(
            "Example",
            vec![
                element("firstRowStripe", Some(0), Some("2")),
                element("secondRowStripe", Some(1), None),
            ],
        )],
        None,
    );
    let example = table("A1:A9", Some("Example"), &["showRowStripes"]);
    let format = TableFormat::new(&example, &formats);
    let stripes: Vec<Vec<&str>> = (2..=9)
        .map(|row| names(&format.formats(at(1, row))))
        .collect();
    assert_eq!(
        stripes,
        [
            ["first"],
            ["first"],
            ["second"],
            ["first"],
            ["first"],
            ["second"],
            ["first"],
            ["first"],
        ]
    );
}

#[test]
fn a_table_with_no_header_row_stripes_from_its_first_row() {
    let formats = CellFormats::default();
    let mut bare = table("A1:A4", Some("TableStyleMedium2"), &["showRowStripes"]);
    bare.header_row_count = Some("0".into());
    let format = TableFormat::new(&bare, &formats);
    let found: Vec<Vec<Region>> = (1..=4).map(|row| regions(&format, at(1, row))).collect();
    assert_eq!(
        found,
        [
            vec![Region::WholeTable, Region::FirstRowStripe],
            vec![Region::WholeTable],
            vec![Region::WholeTable, Region::FirstRowStripe],
            vec![Region::WholeTable],
        ]
    );
}

#[test]
fn the_totals_row_is_the_last_row_and_takes_no_stripe() {
    let formats = CellFormats::default();
    let mut totalled = table(
        "A1:B4",
        Some("TableStyleMedium2"),
        &["showRowStripes", "showColumnStripes"],
    );
    totalled.totals_row_count = Some("1".into());
    let format = TableFormat::new(&totalled, &formats);
    assert_eq!(
        regions(&format, at(1, 4)),
        [Region::WholeTable, Region::TotalRow]
    );
    assert_eq!(
        regions(&format, at(1, 3)),
        [Region::WholeTable, Region::FirstColumnStripe]
    );
    assert_eq!(
        regions(&format, at(1, 2)),
        [
            Region::WholeTable,
            Region::FirstColumnStripe,
            Region::FirstRowStripe
        ]
    );
}

#[test]
fn the_first_column_is_a_region_only_with_its_switch() {
    let formats = CellFormats::default();
    let without = table("A1:B3", Some("TableStyleMedium2"), &[]);
    let format = TableFormat::new(&without, &formats);
    assert_eq!(regions(&format, at(1, 2)), [Region::WholeTable]);
    let with = table("A1:B3", Some("TableStyleMedium2"), &["showFirstColumn"]);
    let shown = TableFormat::new(&with, &formats);
    assert_eq!(
        regions(&shown, at(1, 2)),
        [Region::WholeTable, Region::FirstColumn]
    );
    assert_eq!(
        regions(&shown, at(1, 1)),
        [Region::WholeTable, Region::FirstColumn, Region::HeaderRow]
    );
    assert_eq!(regions(&shown, at(2, 2)), [Region::WholeTable]);
}

#[test]
fn the_last_column_is_a_region_only_with_its_switch() {
    let formats = CellFormats::default();
    let without = table("A1:B3", Some("TableStyleMedium2"), &[]);
    assert_eq!(
        regions(&TableFormat::new(&without, &formats), at(2, 2)),
        [Region::WholeTable]
    );
    let with = table("A1:B3", Some("TableStyleMedium2"), &["showLastColumn"]);
    assert_eq!(
        regions(&TableFormat::new(&with, &formats), at(2, 2)),
        [Region::WholeTable, Region::LastColumn]
    );
}

#[test]
fn a_corner_cell_is_the_last_region_of_its_cell_with_or_without_the_column_switches() {
    let formats = sheet(
        &["whole", "header", "first column", "corner", "last corner"],
        vec![style(
            "Cornered",
            vec![
                element("firstHeaderCell", Some(3), None),
                element("lastHeaderCell", Some(4), None),
                element("firstColumn", Some(2), None),
                element("headerRow", Some(1), None),
                element("wholeTable", Some(0), None),
            ],
        )],
        None,
    );
    let shown = table("A1:C3", Some("Cornered"), &["showFirstColumn"]);
    let format = TableFormat::new(&shown, &formats);
    assert_eq!(
        regions(&format, at(1, 1)),
        [
            Region::WholeTable,
            Region::FirstColumn,
            Region::HeaderRow,
            Region::FirstHeaderCell
        ]
    );
    assert_eq!(
        names(&format.formats(at(1, 1))),
        ["whole", "first column", "header", "corner"]
    );
    let hidden = table("A1:C3", Some("Cornered"), &[]);
    let plain = TableFormat::new(&hidden, &formats);
    assert_eq!(
        regions(&plain, at(1, 1)),
        [
            Region::WholeTable,
            Region::HeaderRow,
            Region::FirstHeaderCell
        ]
    );
    assert_eq!(
        regions(&plain, at(3, 1)),
        [
            Region::WholeTable,
            Region::HeaderRow,
            Region::LastHeaderCell
        ]
    );
    assert_eq!(
        regions(&plain, at(2, 1)),
        [Region::WholeTable, Region::HeaderRow]
    );
}

#[test]
fn the_corner_cells_of_the_totals_row_are_its_first_and_last() {
    let formats = sheet(
        &["first", "last"],
        vec![style(
            "Totalled",
            vec![
                element("firstTotalCell", Some(0), None),
                element("lastTotalCell", Some(1), None),
            ],
        )],
        None,
    );
    let mut totalled = table("A1:C3", Some("Totalled"), &[]);
    totalled.totals_row_count = Some("1".into());
    let format = TableFormat::new(&totalled, &formats);
    assert_eq!(names(&format.formats(at(1, 3))), ["first"]);
    assert_eq!(names(&format.formats(at(3, 3))), ["last"]);
    assert!(format.formats(at(2, 3)).is_empty());
    assert!(format.formats(at(1, 2)).is_empty());
}

#[test]
fn a_regions_edges_are_its_cells_sides_on_its_boundary() {
    let formats = CellFormats::default();
    let medium = table("A1:C4", Some("TableStyleMedium2"), &["showRowStripes"]);
    let format = TableFormat::new(&medium, &formats);
    let whole = |cell: CellReference| format.formats(cell)[0];
    assert_eq!(whole(at(1, 1)).region, Region::WholeTable);
    assert_eq!(
        whole(at(1, 1)).edges,
        edges(Side::Outer, Side::Inner, Side::Inner, Side::Outer)
    );
    assert_eq!(
        whole(at(2, 3)).edges,
        edges(Side::Inner, Side::Inner, Side::Inner, Side::Inner)
    );
    assert_eq!(
        whole(at(3, 4)).edges,
        edges(Side::Inner, Side::Outer, Side::Outer, Side::Inner)
    );
    let stripe = format.formats(at(2, 2))[1];
    assert_eq!(stripe.region, Region::FirstRowStripe);
    assert_eq!(
        stripe.edges,
        edges(Side::Outer, Side::Inner, Side::Outer, Side::Inner)
    );
}

#[test]
fn a_band_of_two_rows_has_an_inner_side_between_them() {
    let formats = sheet(
        &["first"],
        vec![style(
            "Wide",
            vec![element("firstRowStripe", Some(0), Some("2"))],
        )],
        None,
    );
    let wide = table("A1:A5", Some("Wide"), &["showRowStripes"]);
    let format = TableFormat::new(&wide, &formats);
    assert_eq!(
        format.formats(at(1, 2))[0].edges,
        edges(Side::Outer, Side::Outer, Side::Inner, Side::Outer)
    );
    assert_eq!(
        format.formats(at(1, 3))[0].edges,
        edges(Side::Inner, Side::Outer, Side::Outer, Side::Outer)
    );
    assert!(format.formats(at(1, 4)).is_empty());
    assert_eq!(
        format.formats(at(1, 5))[0].edges,
        edges(Side::Outer, Side::Outer, Side::Outer, Side::Outer)
    );
}

#[test]
fn every_built_in_name_gives_a_style() {
    let formats = CellFormats::default();
    let mut found = 0_u32;
    for (family, count) in [("Light", 21_u32), ("Medium", 28), ("Dark", 11)] {
        for number in 1..=count {
            let name = format!("TableStyle{family}{number}");
            let style_sheet = builtin(&name).unwrap();
            let styles = style_sheet.table_styles.as_deref().unwrap();
            assert_eq!(styles.table_style.len(), 1);
            assert_eq!(styles.table_style[0].name.as_deref(), Some(name.as_str()));
            let named = table("A1:B3", Some(&name), &[]);
            let format = TableFormat::new(&named, &formats);
            assert_eq!(format.styled(), Styled::Builtin, "{name}");
            assert_eq!(regions(&format, at(1, 2))[0], Region::WholeTable, "{name}");
            found += 1;
        }
    }
    assert_eq!(found, 60_u32);
    assert!(builtin("TableStyleMedium29").is_none());
    assert!(builtin("PivotStyleLight16").is_none());
}

#[test]
fn table_style_medium_2_is_the_standards() {
    let formats = CellFormats::default();
    let mut medium = table(
        "A1:B4",
        Some("TableStyleMedium2"),
        &["showRowStripes", "showColumnStripes"],
    );
    medium.totals_row_count = Some("1".into());
    let format = TableFormat::new(&medium, &formats);
    let header = format.formats(at(1, 1))[1].differential;
    let font = FontProperties::from(header.font.unwrap());
    assert_eq!(font.bold, Some(true));
    assert_eq!(
        font.color.and_then(|colour| colour.theme.as_deref()),
        Some("0")
    );
    let look = CellLook::of(&formats.format(0)).with(&header);
    let theme = SheetColor {
        theme: Some(4),
        ..SheetColor::default()
    };
    assert_eq!(look.fill_colour(), Some(theme));
    let totals = format.formats(at(1, 4))[1].differential;
    let lined = CellLook::of(&formats.format(0)).with(&totals);
    assert_eq!(
        lined.border().top.style,
        Some(BorderLineStylesMember::Double)
    );
    assert_eq!(lined.border().top.color, Some(theme));
    let whole = format.formats(at(1, 2))[0].differential;
    let ruled = CellLook::of(&formats.format(0)).with(&whole);
    let mut tinted = theme;
    tinted.tint = Some("0.39997558519241921");
    assert_eq!(
        ruled.border().left.style,
        Some(BorderLineStylesMember::Thin)
    );
    assert_eq!(ruled.border().left.color, Some(tinted));
    assert_eq!(ruled.inner_horizontal().color, Some(tinted));
    assert_eq!(ruled.inner_vertical().style, None);
    let column = format.formats(at(1, 3))[1].differential;
    let banded = CellLook::of(&formats.format(0)).with(&column);
    let mut light = theme;
    light.tint = Some("0.79998168889431442");
    assert_eq!(
        *banded.fill(),
        FillProperties::Pattern(PatternProperties {
            background: Some(light),
            foreground: Some(light),
            pattern_type: Some(PatternTypeMember::Solid),
        })
    );
}

#[test]
fn a_workbooks_own_style_wins_over_the_built_in_of_its_name() {
    let formats = sheet(
        &["own"],
        vec![style(
            "TableStyleMedium2",
            vec![element("wholeTable", Some(0), None)],
        )],
        None,
    );
    let medium = table("A1:C4", Some("TableStyleMedium2"), &["showRowStripes"]);
    let format = TableFormat::new(&medium, &formats);
    assert_eq!(format.styled(), Styled::Workbook);
    assert_eq!(names(&format.formats(at(1, 1))), ["own"]);
    assert_eq!(regions(&format, at(1, 2)), [Region::WholeTable]);
}

#[test]
fn a_workbooks_style_with_no_elements_is_the_built_in_of_its_name() {
    let formats = sheet(&[], vec![style("TableStyleMedium2", Vec::new())], None);
    let medium = table("A1:C4", Some("TableStyleMedium2"), &[]);
    let format = TableFormat::new(&medium, &formats);
    assert_eq!(format.styled(), Styled::Builtin);
    assert_eq!(
        regions(&format, at(1, 1)),
        [Region::WholeTable, Region::HeaderRow]
    );
}

#[test]
fn an_unknown_name_takes_the_default_style() {
    let formats = sheet(&[], Vec::new(), Some("TableStyleMedium9"));
    let unknown = table("A1:C4", Some("NoSuchStyle"), &["showFirstColumn"]);
    let format = TableFormat::new(&unknown, &formats);
    assert_eq!(format.styled(), Styled::Default);
    assert_eq!(
        regions(&format, at(1, 1)),
        [Region::WholeTable, Region::FirstColumn, Region::HeaderRow]
    );
    let own = sheet(
        &["default"],
        vec![style("Mine", vec![element("wholeTable", Some(0), None)])],
        Some("Mine"),
    );
    let mine = TableFormat::new(&unknown, &own);
    assert_eq!(mine.styled(), Styled::Default);
    assert_eq!(names(&mine.formats(at(2, 2))), ["default"]);
}

#[test]
fn an_unknown_name_with_no_default_has_no_style() {
    let formats = sheet(&[], Vec::new(), None);
    let unknown = table("A1:C4", Some("NoSuchStyle"), &["showRowStripes"]);
    let format = TableFormat::new(&unknown, &formats);
    assert_eq!(format.styled(), Styled::Unstyled);
    assert!(format.formats(at(1, 1)).is_empty());
    let empty = CellFormats::default();
    let nothing = TableFormat::new(&unknown, &empty);
    assert_eq!(nothing.styled(), Styled::Unstyled);
    let unknown_default = sheet(&[], Vec::new(), Some("NoSuchDefault"));
    assert_eq!(
        TableFormat::new(&unknown, &unknown_default).styled(),
        Styled::Unstyled
    );
}

#[test]
fn a_table_that_names_no_style_takes_the_default_style() {
    let formats = sheet(&[], Vec::new(), Some("TableStyleLight1"));
    let unnamed = table("A1:C4", None, &[]);
    let format = TableFormat::new(&unnamed, &formats);
    assert_eq!(format.styled(), Styled::Default);
    assert_eq!(
        regions(&format, at(1, 1)),
        [Region::WholeTable, Region::HeaderRow]
    );
}

#[test]
fn a_cell_outside_the_table_has_no_format() {
    let formats = sheet(&["header"], Vec::new(), None);
    let mut medium = table("A1:C4", Some("TableStyleMedium2"), &["showRowStripes"]);
    medium.header_row_dxf_id = Some(FormatId::from("0".to_owned()));
    let format = TableFormat::new(&medium, &formats);
    for cell in [at(4, 1), at(1, 5), at(4, 5)] {
        assert!(format.formats(cell).is_empty());
        assert!(format.own(cell).is_empty());
    }
    let unplaced = TableFormat::new(&Table::default(), &formats);
    assert!(unplaced.formats(at(1, 1)).is_empty());
}

#[test]
fn an_element_that_names_no_format_gives_none() {
    let formats = sheet(
        &["whole"],
        vec![style(
            "Sparse",
            vec![
                element("wholeTable", Some(0), None),
                element("headerRow", Some(5), None),
                element("totalRow", None, None),
                element("pageFieldLabels", Some(0), None),
            ],
        )],
        None,
    );
    let mut sparse = table("A1:A3", Some("Sparse"), &[]);
    sparse.totals_row_count = Some("1".into());
    let format = TableFormat::new(&sparse, &formats);
    assert_eq!(regions(&format, at(1, 1)), [Region::WholeTable]);
    assert_eq!(regions(&format, at(1, 3)), [Region::WholeTable]);
}

#[test]
fn the_tables_own_formats_are_kept_apart_from_its_style() {
    let formats = sheet(&["header", "data"], Vec::new(), None);
    let mut owned = table("A1:C4", Some("TableStyleMedium2"), &["showRowStripes"]);
    owned.header_row_dxf_id = Some(FormatId::from("0".to_owned()));
    for index in 0_u8..3 {
        let mut column = TableColumn::default();
        if index == 1 {
            column.data_dxf_id = Some(FormatId::from("1".to_owned()));
        }
        owned.columns.table_column.push(column);
    }
    let format = TableFormat::new(&owned, &formats);
    let header = format.own(at(1, 1));
    assert_eq!(names(&header), ["header"]);
    assert_eq!(header[0].region, Region::HeaderRow);
    assert_eq!(
        header[0].edges,
        edges(Side::Outer, Side::Inner, Side::Outer, Side::Outer)
    );
    let data = format.own(at(2, 2));
    assert_eq!(names(&data), ["data"]);
    assert_eq!(data[0].region, Region::ColumnData);
    assert_eq!(
        data[0].edges,
        edges(Side::Outer, Side::Outer, Side::Inner, Side::Outer)
    );
    assert!(format.own(at(1, 2)).is_empty());
    assert!(format.own(at(3, 3)).is_empty());
    for cell in [at(1, 1), at(2, 2)] {
        assert_eq!(names(&format.formats(cell)), Vec::<&str>::new());
    }
}

#[test]
fn the_tables_own_formats_come_before_its_columns() {
    let formats = sheet(
        &["border", "data", "column", "totals", "totals border"],
        Vec::new(),
        None,
    );
    let mut owned = table("A1:B4", None, &[]);
    owned.table_border_dxf_id = Some(FormatId::from("0".to_owned()));
    owned.data_dxf_id = Some(FormatId::from("1".to_owned()));
    owned.totals_row_dxf_id = Some(FormatId::from("3".to_owned()));
    owned.totals_row_border_dxf_id = Some(FormatId::from("4".to_owned()));
    owned.totals_row_count = Some("1".into());
    let mut column = TableColumn::default();
    column.data_dxf_id = Some(FormatId::from("2".to_owned()));
    column.totals_row_dxf_id = Some(FormatId::from("2".to_owned()));
    owned.columns.table_column.push(column);
    let format = TableFormat::new(&owned, &formats);
    let data = format.own(at(1, 2));
    assert_eq!(names(&data), ["border", "data", "column"]);
    assert_eq!(
        data.iter().map(|found| found.region).collect::<Vec<_>>(),
        [Region::WholeTable, Region::Data, Region::ColumnData]
    );
    assert_eq!(
        data[1].edges,
        edges(Side::Outer, Side::Inner, Side::Inner, Side::Outer)
    );
    let totals = format.own(at(1, 4));
    assert_eq!(
        names(&totals),
        ["border", "totals", "totals border", "column"]
    );
    assert_eq!(
        names(&format.own(at(2, 4))),
        ["border", "totals", "totals border"]
    );
}
