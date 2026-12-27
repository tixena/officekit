use officekit_markup::common_simple_types::{Guid, HexadecimalColorValue};
use officekit_markup::drawing::{
    self, Band1Horizontal, Band1Vertical, Band2Horizontal, Band2Vertical, BevelPresets,
    BevelPresetsMember, BottomBorder, BottomBorderLineProperties, Cell3D, ColorContent,
    ColorScheme, EffectContainerEffectLst, EffectPropertiesContent, EndLineCap, EndLineCapMember,
    FillPropertiesContent, FillReference, FirstColumn, FirstRow, FontCollectionIndex,
    FontCollectionIndexMember, FontFontCollection, FontReference, FormatScheme,
    InsideHorizontalBorder, InsideVerticalBorder, LastColumn, LastRow, LeftBorder, LightRig,
    LightRigDirection, LightRigDirectionMember, LightRigType, LightRigTypeMember, LineFillContent,
    LineReference, LineWidth, NoFill, NortheastCell, NorthwestCell, OnOffStyleType,
    OnOffStyleTypeMember, Outline, PositiveCoordinate, PresetMaterialType,
    PresetMaterialTypeMember, RGBColorModelHexVariant, RightBorder, SchemeColor, SoftEdgeEffect,
    SolidFill, SoutheastCell, SouthwestCell, StSchemeColorVal, StSchemeColorValMember,
    StyleMatrixColumnIndex, TableBackground, TableBackgroundEffectContent, TableCellBorders,
    TableCellProperties, TableCellStyle, TableCellTextStyle, TableCellTextStyleFontContent,
    TableProperties, TablePropertiesStyleContent, TableStyle, TableStyleID, TableStyleList,
    TableStyleTblStyle, ThemeableFillStyleContent, ThemeableLineStyleContent, TopBorder,
    TopBorderLineProperties, TopLeftToBottomRightBorder, TopRightToBottomLeftBorder, WholeTable,
};

use super::{
    Background, Between, CellFont, CellFormat, CellText, ORDER, Part, Position, Styled, TableFormat,
};
use crate::drawing::color::Rgba;
use crate::drawing::scheme::{SchemeMap, ThemeColors};
use crate::drawing::shape::{CellEdge, Effect, Fill, Formats, Line};
use crate::drawing::solid::{Bevel, Cell, PresetBevel, PresetMaterial, Rig};

/// A boxed border of type `$border` whose content is `$content`.
macro_rules! border {
    ($border:ty, $content:expr) => {{
        let mut node = <$border>::default();
        *node.content = $content;
        Some(Box::new(node))
    }};
}

/// A boxed part of type `$part` holding `$cell` and `$text`.
macro_rules! part {
    ($part:ty, $cell:expr, $text:expr) => {{
        let mut node = <$part>::default();
        node.table_cell_style = $cell.map(Box::new);
        node.table_cell_text_style = $text.map(Box::new);
        Some(Box::new(node))
    }};
}

const STYLE_ID: &str = "{5C22544A-7EE6-4342-B048-85BDC9FD1C3A}";

const EDGES: [CellEdge; 6] = [
    CellEdge::Bottom,
    CellEdge::BottomLeftToTopRight,
    CellEdge::Left,
    CellEdge::Right,
    CellEdge::Top,
    CellEdge::TopLeftToBottomRight,
];

const fn rgba(red: u8, green: u8, blue: u8) -> Rgba {
    Rgba::new(red, green, blue, 100_000)
}

/// The opaque solid fill of `red`, `green` and `blue`.
const fn solid_rgb(red: u8, green: u8, blue: u8) -> Fill {
    Fill::Solid(Some(rgba(red, green, blue)))
}

/// An `a:srgbClr` of six hexadecimal digits.
fn hex(digits: &str) -> ColorContent {
    let mut color = RGBColorModelHexVariant::default();
    color.val = Some(HexadecimalColorValue::from(digits.to_owned()));
    ColorContent::from(color)
}

/// An `a:schemeClr` of `name`.
fn scheme_color(name: StSchemeColorValMember) -> ColorContent {
    let mut color = SchemeColor::default();
    color.val = Some(StSchemeColorVal::from(name));
    ColorContent::from(color)
}

fn solid(content: ColorContent) -> SolidFill {
    let mut fill = SolidFill::default();
    fill.content = Some(Box::new(content));
    fill
}

/// An `a:solidFill` of six hexadecimal digits.
fn solid_hex(digits: &str) -> FillPropertiesContent {
    FillPropertiesContent::from(solid(hex(digits)))
}

/// An `a:ln` of `width` and a solid fill of `content`.
fn outline(width: &str, content: ColorContent) -> Outline {
    let mut line = Outline::default();
    line.w = Some(LineWidth::from(width.to_owned()));
    line.line_fill_content = Some(Box::new(LineFillContent::from(solid(content))));
    line
}

/// An `a:ln` of `width` in black, as a border's content.
fn ln(width: &str) -> ThemeableLineStyleContent {
    ThemeableLineStyleContent::from(outline(width, hex("000000")))
}

/// An `a:lnRef` of `idx` holding `accent2`, as a border's content.
fn ln_ref(idx: u32) -> ThemeableLineStyleContent {
    let mut reference = LineReference::default();
    reference.idx = Some(StyleMatrixColumnIndex::from(idx.to_string()));
    reference.content = Some(Box::new(scheme_color(StSchemeColorValMember::Accent2)));
    ThemeableLineStyleContent::from(reference)
}

/// An `a:fillRef` of `idx` holding `accent1`.
fn fill_ref(idx: u32) -> ThemeableFillStyleContent {
    let mut reference = FillReference::default();
    reference.idx = Some(StyleMatrixColumnIndex::from(idx.to_string()));
    reference.content = Some(Box::new(scheme_color(StSchemeColorValMember::Accent1)));
    ThemeableFillStyleContent::from(reference)
}

/// An `a:fill` holding `content`.
fn fill_of(content: FillPropertiesContent) -> ThemeableFillStyleContent {
    let mut fill = drawing::Fill::default();
    *fill.content = content;
    ThemeableFillStyleContent::from(fill)
}

/// An `a:tcStyle` holding `fill` and `borders`.
fn cell_style(
    fill: Option<ThemeableFillStyleContent>,
    borders: Option<TableCellBorders>,
) -> TableCellStyle {
    let mut style = TableCellStyle::default();
    style.content = fill.map(Box::new);
    style.table_cell_borders = borders.map(Box::new);
    style
}

/// An `a:tcStyle` holding an `a:solidFill` of six hexadecimal digits and nothing more.
fn filled(digits: &str) -> TableCellStyle {
    cell_style(Some(fill_of(solid_hex(digits))), None)
}

/// An `a:tcTxStyle` stating `b`.
fn bold(value: OnOffStyleTypeMember) -> TableCellTextStyle {
    let mut text = TableCellTextStyle::default();
    text.b = Some(OnOffStyleType::from(value));
    text
}

/// Sets `part` of `style` to hold `cell` and `text`.
fn put(
    style: &mut TableStyleTblStyle,
    part: Part,
    cell: Option<TableCellStyle>,
    text: Option<TableCellTextStyle>,
) {
    match part {
        Part::Band1Horizontal => style.band_1_horizontal = part!(Band1Horizontal, cell, text),
        Part::Band1Vertical => style.band_1_vertical = part!(Band1Vertical, cell, text),
        Part::Band2Horizontal => style.band_2_horizontal = part!(Band2Horizontal, cell, text),
        Part::Band2Vertical => style.band_2_vertical = part!(Band2Vertical, cell, text),
        Part::FirstColumn => style.first_column = part!(FirstColumn, cell, text),
        Part::FirstRow => style.first_row = part!(FirstRow, cell, text),
        Part::LastColumn => style.last_column = part!(LastColumn, cell, text),
        Part::LastRow => style.last_row = part!(LastRow, cell, text),
        Part::NortheastCell => style.northeast_cell = part!(NortheastCell, cell, text),
        Part::NorthwestCell => style.northwest_cell = part!(NorthwestCell, cell, text),
        Part::SoutheastCell => style.southeast_cell = part!(SoutheastCell, cell, text),
        Part::SouthwestCell => style.southwest_cell = part!(SouthwestCell, cell, text),
        Part::WholeTable => {
            let mut whole = WholeTable::default();
            whole.cell_style = cell.map(Box::new);
            whole.cell_text_style = text.map(Box::new);
            style.whole_table = Some(Box::new(whole));
        }
    }
}

/// A listed style of [`STYLE_ID`] whose `parts` each fill with their six hexadecimal digits.
fn filling(parts: &[(Part, &str)]) -> TableStyleTblStyle {
    let mut style = TableStyleTblStyle::default();
    style.style_id = Some(Guid::from(STYLE_ID.to_owned()));
    for &(part, digits) in parts {
        put(&mut style, part, Some(filled(digits)), None);
    }
    style
}

fn list(style: TableStyleTblStyle) -> TableStyleList {
    let mut styles = TableStyleList::default();
    styles.table_style_tbl_style = vec![style];
    styles
}

/// An `a:tblPr` naming `id`, with each switch of `on` set to `1`.
fn properties(id: Option<&str>, on: &[&str]) -> TableProperties {
    let mut table = TableProperties::default();
    let set = |name: &str| on.contains(&name).then(|| Box::from("1"));
    table.band_col = set("bandCol");
    table.band_row = set("bandRow");
    table.first_col = set("firstCol");
    table.first_row = set("firstRow");
    table.last_col = set("lastCol");
    table.last_row = set("lastRow");
    table.style_content = id.map(|value| {
        let mut named = TableStyleID::default();
        named.value = Guid::from(value.to_owned());
        Box::new(TablePropertiesStyleContent::from(named))
    });
    table
}

/// A theme whose `accent1` is 4472C4, `accent2` ED7D31, `dk1` 000000 and `lt1` FFFFFF.
fn theme_colors() -> ThemeColors {
    let mut colors = ColorScheme::default();
    *colors.accent_1.content = hex("4472C4");
    *colors.accent_2.content = hex("ED7D31");
    *colors.dark_1.content = hex("000000");
    *colors.light_1.content = hex("FFFFFF");
    ThemeColors::new(Some(&colors), SchemeMap::default())
}

/// A theme's `a:fmtScheme`: fill styles of 111111, `phClr` and 333333; line styles of 6350,
/// 12700 and 19050 in `phClr` with a flat cap.
fn scheme() -> FormatScheme {
    let placeholder = || scheme_color(StSchemeColorValMember::PhClr);
    let mut matrix = FormatScheme::default();
    matrix.fill_style_list.content = vec![
        solid_hex("111111"),
        FillPropertiesContent::from(solid(placeholder())),
        solid_hex("333333"),
    ];
    matrix.line_style_list.outline = ["6350", "12700", "19050"]
        .into_iter()
        .map(|width| {
            let mut style = outline(width, placeholder());
            style.cap = Some(EndLineCap::from(EndLineCapMember::Flat));
            style
        })
        .collect();
    matrix
}

/// The format of the cell at `position` stating `own`, in the theme of [`theme_colors`] and
/// [`scheme`].
fn cell_at(
    format: &TableFormat<'_>,
    position: Position,
    own: Option<&TableCellProperties>,
) -> CellFormat {
    let colors = theme_colors();
    let matrix = scheme();
    format.cell(position, own, Formats::new(&colors, Some(&matrix)))
}

/// Each cell's format of a table of `rows` and `columns`, cells stating nothing.
fn grid(format: &TableFormat<'_>, rows: usize, columns: usize) -> Vec<CellFormat> {
    (0..rows)
        .flat_map(|row| (0..columns).map(move |column| Position::new(row, column)))
        .map(|position| cell_at(format, position, None))
        .collect()
}

/// The fill of the cell at `row` and `column` stating nothing.
fn fill_at(format: &TableFormat<'_>, row: usize, column: usize) -> Fill {
    cell_at(format, Position::new(row, column), None).fill()
}

/// The line the cell at `position`, stating nothing, takes for `edge`.
fn line_at(format: &TableFormat<'_>, position: Position, edge: CellEdge) -> Option<Line> {
    cell_at(format, position, None).line(edge)
}

/// The width of the line the cell at `row` and `column` takes for `edge`.
fn width_at(format: &TableFormat<'_>, row: usize, column: usize, edge: CellEdge) -> Option<i64> {
    line_at(format, Position::new(row, column), edge).map(|line| line.width)
}

/// A cell stating an `a:solidFill` of 70AD47 and an `a:lnB` of 25400 in black.
fn own_cell() -> TableCellProperties {
    let mut bottom = BottomBorderLineProperties::default();
    bottom.w = Some(LineWidth::from("25400".to_owned()));
    bottom.line_fill_content = Some(Box::new(LineFillContent::from(solid(hex("000000")))));
    let mut cell = TableCellProperties::default();
    cell.content = Some(Box::new(solid_hex("70AD47")));
    cell.bottom_border_line_properties = Some(Box::new(bottom));
    cell
}

#[test]
fn a_table_that_names_no_style_keeps_its_cells_own_format() {
    let styles = list(filling(&[(Part::WholeTable, "ED7D31")]));
    let unnamed = properties(None, &["firstRow"]);
    let own = own_cell();
    for format in [
        TableFormat::new(Some(&unnamed), Some(&styles), (2, 2)),
        TableFormat::new(None, Some(&styles), (2, 2)),
    ] {
        assert_eq!(format.styled(), Styled::None);
        let stated = cell_at(&format, Position::new(0, 0), Some(&own));
        assert_eq!(stated.fill(), solid_rgb(0x70, 0xAD, 0x47));
        assert_eq!(
            stated.line(CellEdge::Bottom).map(|line| line.width),
            Some(25_400)
        );
        for edge in EDGES.into_iter().filter(|&edge| edge != CellEdge::Bottom) {
            assert_eq!(stated.line(edge), None);
        }
        assert_eq!(stated.text(), CellText::default());
        let bare = cell_at(&format, Position::new(1, 1), None);
        assert_eq!(bare.fill(), Fill::None);
        assert!(EDGES.into_iter().all(|edge| bare.line(edge).is_none()));
    }
}

/// An `a:cell3D` whose `a:bevel` states `size` as its `w` and `h`, and `preset`.
fn cell_3d(size: &str, preset: BevelPresetsMember) -> Cell3D {
    let mut stated = Cell3D::default();
    stated.bevel.w = Some(PositiveCoordinate::from(size.to_owned()));
    stated.bevel.h = Some(PositiveCoordinate::from(size.to_owned()));
    stated.bevel.prst = Some(BevelPresets::from(preset));
    stated
}

/// [`cell_3d`] of `size` and `preset`, in `metal` and lit by `threePt` from the top.
fn lit_cell_3d(size: &str, preset: BevelPresetsMember) -> Cell3D {
    let mut rig = LightRig::default();
    rig.dir = Some(LightRigDirection::from(LightRigDirectionMember::T));
    rig.rig = Some(LightRigType::from(LightRigTypeMember::ThreePt));
    let mut stated = cell_3d(size, preset);
    stated.prst_material = Some(PresetMaterialType::from(PresetMaterialTypeMember::Metal));
    stated.light_rig = Some(Box::new(rig));
    stated
}

/// An `a:tcStyle` holding `stated` and nothing more.
fn bevelled(stated: Cell3D) -> TableCellStyle {
    let mut style = cell_style(None, None);
    style.cell_3_d = Some(Box::new(stated));
    style
}

/// The form of a bevel of `size` and `preset` in `plastic`, with no rig.
const fn plastic(size: i64, preset: PresetBevel) -> Cell {
    Cell {
        bevel: Bevel {
            height: size,
            preset,
            width: size,
        },
        material: PresetMaterial::Plastic,
        rig: None,
    }
}

/// The form [`lit_cell_3d`] of `size` and `preset` gives.
const fn lit(size: i64, preset: PresetBevel) -> Cell {
    let mut form = plastic(size, preset);
    form.material = PresetMaterial::Metal;
    form.rig = Some(Rig {
        direction: LightRigDirectionMember::T,
        preset: LightRigTypeMember::ThreePt,
        turn: None,
    });
    form
}

/// A cell stating `stated` and nothing more.
fn own_3d(stated: Cell3D) -> TableCellProperties {
    let mut cell = TableCellProperties::default();
    cell.cell_3_d = Some(Box::new(stated));
    cell
}

#[test]
fn the_whole_tables_bevel_reaches_every_cell_that_states_none() {
    let mut style = filling(&[]);
    put(
        &mut style,
        Part::WholeTable,
        Some(bevelled(cell_3d("76200", BevelPresetsMember::Circle))),
        None,
    );
    let styles = list(style);
    let named = properties(Some(STYLE_ID), &[]);
    let format = TableFormat::new(Some(&named), Some(&styles), (2, 2));
    let forms: Vec<Option<Cell>> = grid(&format, 2, 2).iter().map(CellFormat::solid).collect();
    assert_eq!(forms, vec![Some(plastic(76_200, PresetBevel::Circle)); 4]);
    let own = own_cell();
    assert_eq!(
        cell_at(&format, Position::new(0, 0), Some(&own)).solid(),
        Some(plastic(76_200, PresetBevel::Circle))
    );
}

#[test]
fn a_later_parts_bevel_wins_only_when_its_switch_is_on() {
    let mut style = filling(&[]);
    put(
        &mut style,
        Part::WholeTable,
        Some(bevelled(cell_3d("76200", BevelPresetsMember::Circle))),
        None,
    );
    put(
        &mut style,
        Part::FirstRow,
        Some(bevelled(lit_cell_3d("12700", BevelPresetsMember::Cross))),
        None,
    );
    let styles = list(style);
    let whole = Some(plastic(76_200, PresetBevel::Circle));
    let first = Some(lit(12_700, PresetBevel::Cross));
    let on = properties(Some(STYLE_ID), &["firstRow"]);
    let headed = TableFormat::new(Some(&on), Some(&styles), (2, 2));
    let forms: Vec<Option<Cell>> = grid(&headed, 2, 2).iter().map(CellFormat::solid).collect();
    assert_eq!(forms, [first.clone(), first, whole.clone(), whole.clone()]);
    let off = properties(Some(STYLE_ID), &[]);
    let unheaded = TableFormat::new(Some(&off), Some(&styles), (2, 2));
    let plain: Vec<Option<Cell>> = grid(&unheaded, 2, 2)
        .iter()
        .map(CellFormat::solid)
        .collect();
    assert_eq!(plain, vec![whole; 4]);
}

#[test]
fn a_cells_own_bevel_wins_whole_over_the_styles() {
    let mut style = filling(&[]);
    put(
        &mut style,
        Part::WholeTable,
        Some(bevelled(lit_cell_3d("50800", BevelPresetsMember::Cross))),
        None,
    );
    let styles = list(style);
    let named = properties(Some(STYLE_ID), &[]);
    let format = TableFormat::new(Some(&named), Some(&styles), (2, 2));
    let mut stated = Cell3D::default();
    stated.bevel.w = Some(PositiveCoordinate::from("12700".to_owned()));
    let own = own_3d(stated);
    let mut expected = plastic(76_200, PresetBevel::Circle);
    expected.bevel.width = 12_700;
    assert_eq!(
        cell_at(&format, Position::new(0, 0), Some(&own)).solid(),
        Some(expected)
    );
}

#[test]
fn a_part_that_states_no_bevel_hides_no_earlier_parts() {
    let mut style = filling(&[(Part::FirstRow, "4472C4")]);
    put(
        &mut style,
        Part::WholeTable,
        Some(bevelled(lit_cell_3d("12700", BevelPresetsMember::Cross))),
        None,
    );
    let styles = list(style);
    let named = properties(Some(STYLE_ID), &["firstRow"]);
    let format = TableFormat::new(Some(&named), Some(&styles), (2, 2));
    let header = cell_at(&format, Position::new(0, 0), None);
    assert_eq!(header.fill(), solid_rgb(0x44, 0x72, 0xC4));
    assert_eq!(header.solid(), Some(lit(12_700, PresetBevel::Cross)));
}

#[test]
fn a_table_with_no_style_gives_the_cells_own_bevel_or_none() {
    let format = TableFormat::new(None, None, (2, 2));
    let own = own_3d(lit_cell_3d("12700", BevelPresetsMember::Cross));
    assert_eq!(
        cell_at(&format, Position::new(0, 0), Some(&own)).solid(),
        Some(lit(12_700, PresetBevel::Cross))
    );
    assert_eq!(cell_at(&format, Position::new(0, 1), None).solid(), None);
    assert_eq!(
        cell_at(&format, Position::new(1, 0), Some(&own_cell())).solid(),
        None
    );
}

#[test]
fn a_style_no_style_answers_is_missing_and_keeps_the_cells_own_format() {
    let styles = list(filling(&[(Part::WholeTable, "ED7D31")]));
    let other = properties(Some("{00000000-0000-0000-0000-000000000000}"), &[]);
    let named = properties(Some(STYLE_ID), &[]);
    for format in [
        TableFormat::new(Some(&other), Some(&styles), (2, 2)),
        TableFormat::new(Some(&named), None, (2, 2)),
    ] {
        assert_eq!(format.styled(), Styled::Missing);
        assert_eq!(fill_at(&format, 0, 0), Fill::None);
        assert_eq!(fill_at(&format, 1, 1), Fill::None);
    }
}

#[test]
fn the_whole_table_gives_every_cell_its_fill_and_lines() {
    let mut borders = TableCellBorders::default();
    borders.left_border = border!(LeftBorder, ln("12700"));
    borders.right_border = border!(RightBorder, ln("12700"));
    borders.top_border = border!(TopBorder, ln("12700"));
    borders.bottom_border = border!(BottomBorder, ln("12700"));
    borders.inside_horizontal_border = border!(InsideHorizontalBorder, ln("12700"));
    borders.inside_vertical_border = border!(InsideVerticalBorder, ln("12700"));
    let whole = || {
        let mut part = WholeTable::default();
        part.cell_style = Some(Box::new(cell_style(
            Some(fill_of(solid_hex("4472C4"))),
            Some(borders.clone()),
        )));
        Some(Box::new(part))
    };
    let mut listed = filling(&[]);
    listed.whole_table = whole();
    let styles = list(listed);
    let named = properties(Some(STYLE_ID), &[]);
    let mut inline = TableStyle::default();
    inline.whole_table = whole();
    let mut holding = properties(None, &[]);
    holding.style_content = Some(Box::new(TablePropertiesStyleContent::from(inline)));
    for format in [
        TableFormat::new(Some(&named), Some(&styles), (3, 3)),
        TableFormat::new(Some(&holding), None, (3, 3)),
    ] {
        assert_eq!(format.styled(), Styled::Found);
        for cell in grid(&format, 3, 3) {
            assert_eq!(cell.fill(), solid_rgb(0x44, 0x72, 0xC4));
            for edge in [
                CellEdge::Bottom,
                CellEdge::Left,
                CellEdge::Right,
                CellEdge::Top,
            ] {
                let line = cell.line(edge).unwrap();
                assert_eq!(line.width, 12_700);
                assert_eq!(line.fill, solid_rgb(0, 0, 0));
            }
            assert_eq!(cell.line(CellEdge::TopLeftToBottomRight), None);
        }
    }
}

#[test]
fn the_first_row_reaches_row_0_only_and_only_when_on() {
    use Part::{FirstRow, WholeTable};
    let styles = list(filling(&[(WholeTable, "ED7D31"), (FirstRow, "4472C4")]));
    let on = properties(Some(STYLE_ID), &["firstRow"]);
    let headed = TableFormat::new(Some(&on), Some(&styles), (3, 2));
    for column in 0..2 {
        assert_eq!(
            headed.parts(Position::new(0, column)),
            [WholeTable, FirstRow]
        );
        assert_eq!(fill_at(&headed, 0, column), solid_rgb(0x44, 0x72, 0xC4));
        for row in 1..3 {
            assert_eq!(headed.parts(Position::new(row, column)), [WholeTable]);
            assert_eq!(fill_at(&headed, row, column), solid_rgb(0xED, 0x7D, 0x31));
        }
    }
    let mut off = properties(Some(STYLE_ID), &[]);
    off.first_row = Some(Box::from("0"));
    let unheaded = TableFormat::new(Some(&off), Some(&styles), (3, 2));
    for row in 0..3 {
        assert_eq!(unheaded.parts(Position::new(row, 0)), [WholeTable]);
        assert_eq!(fill_at(&unheaded, row, 0), solid_rgb(0xED, 0x7D, 0x31));
    }
}

#[test]
fn bands_alternate_from_the_row_after_the_first_row() {
    use Part::{Band1Horizontal, Band2Horizontal, FirstRow, WholeTable};
    let mut style = filling(&[
        (WholeTable, "EEEEEE"),
        (FirstRow, "4472C4"),
        (Band1Horizontal, "D9E2F3"),
    ]);
    put(
        &mut style,
        Band2Horizontal,
        None,
        Some(bold(OnOffStyleTypeMember::On)),
    );
    let styles = list(style);
    let named = properties(Some(STYLE_ID), &["firstRow", "bandRow"]);
    let headed = TableFormat::new(Some(&named), Some(&styles), (4, 3));
    assert_eq!(headed.parts(Position::new(0, 1)), [WholeTable, FirstRow]);
    assert_eq!(
        headed.parts(Position::new(1, 1)),
        [WholeTable, Band1Horizontal]
    );
    assert_eq!(
        headed.parts(Position::new(2, 1)),
        [WholeTable, Band2Horizontal]
    );
    assert_eq!(
        headed.parts(Position::new(3, 1)),
        [WholeTable, Band1Horizontal]
    );
    assert_eq!(fill_at(&headed, 0, 1), solid_rgb(0x44, 0x72, 0xC4));
    assert_eq!(fill_at(&headed, 1, 1), solid_rgb(0xD9, 0xE2, 0xF3));
    assert_eq!(fill_at(&headed, 2, 1), solid_rgb(0xEE, 0xEE, 0xEE));
    assert_eq!(fill_at(&headed, 3, 1), solid_rgb(0xD9, 0xE2, 0xF3));
    let banded = properties(Some(STYLE_ID), &["bandRow"]);
    let unheaded = TableFormat::new(Some(&banded), Some(&styles), (4, 3));
    assert_eq!(
        unheaded.parts(Position::new(0, 0)),
        [WholeTable, Band1Horizontal]
    );
    assert_eq!(
        unheaded.parts(Position::new(1, 0)),
        [WholeTable, Band2Horizontal]
    );
}

#[test]
fn column_bands_start_after_the_first_column() {
    use Part::{Band1Vertical, Band2Vertical, FirstColumn, WholeTable};
    let styles = list(filling(&[]));
    let named = properties(Some(STYLE_ID), &["firstCol", "bandCol"]);
    let format = TableFormat::new(Some(&named), Some(&styles), (2, 4));
    assert_eq!(format.parts(Position::new(1, 0)), [WholeTable, FirstColumn]);
    assert_eq!(
        format.parts(Position::new(1, 1)),
        [WholeTable, Band1Vertical]
    );
    assert_eq!(
        format.parts(Position::new(1, 2)),
        [WholeTable, Band2Vertical]
    );
    assert_eq!(
        format.parts(Position::new(1, 3)),
        [WholeTable, Band1Vertical]
    );
}

#[test]
fn the_last_row_takes_no_band() {
    use Part::{
        Band1Horizontal, Band2Horizontal, Band2Vertical, LastColumn, LastRow, SoutheastCell,
        WholeTable,
    };
    let styles = list(filling(&[]));
    let named = properties(
        Some(STYLE_ID),
        &["bandRow", "lastRow", "bandCol", "lastCol"],
    );
    let format = TableFormat::new(Some(&named), Some(&styles), (4, 3));
    let rows: Vec<Vec<Part>> = (0..4)
        .map(|row| format.parts(Position::new(row, 1)))
        .collect();
    assert_eq!(
        rows,
        [
            vec![WholeTable, Band1Horizontal, Band2Vertical],
            vec![WholeTable, Band2Horizontal, Band2Vertical],
            vec![WholeTable, Band1Horizontal, Band2Vertical],
            vec![WholeTable, Band2Vertical, LastRow],
        ]
    );
    assert_eq!(
        format.parts(Position::new(3, 2)),
        [WholeTable, LastColumn, LastRow, SoutheastCell]
    );
    assert_eq!(
        format.parts(Position::spanning(2, 1, 2, 1)),
        [WholeTable, Band1Horizontal, Band2Vertical, LastRow]
    );
}

#[test]
fn a_corner_needs_both_its_switches() {
    use Part::{FirstRow, LastColumn, NortheastCell, NorthwestCell, WholeTable};
    let styles = list(filling(&[
        (FirstRow, "4472C4"),
        (LastColumn, "ED7D31"),
        (NortheastCell, "70AD47"),
        (NorthwestCell, "111111"),
    ]));
    let named = properties(Some(STYLE_ID), &["firstRow", "lastCol"]);
    let both = TableFormat::new(Some(&named), Some(&styles), (3, 3));
    assert_eq!(
        both.parts(Position::new(0, 2)),
        [WholeTable, LastColumn, FirstRow, NortheastCell]
    );
    assert_eq!(fill_at(&both, 0, 2), solid_rgb(0x70, 0xAD, 0x47));
    assert_eq!(fill_at(&both, 0, 0), solid_rgb(0x44, 0x72, 0xC4));
    assert_eq!(fill_at(&both, 1, 2), solid_rgb(0xED, 0x7D, 0x31));
    let corners = (0..3)
        .flat_map(|row| (0..3).map(move |column| Position::new(row, column)))
        .filter(|&position| both.parts(position).contains(&NortheastCell))
        .count();
    assert_eq!(corners, 1);
    let first_row_only = properties(Some(STYLE_ID), &["firstRow"]);
    let one = TableFormat::new(Some(&first_row_only), Some(&styles), (3, 3));
    assert_eq!(one.parts(Position::new(0, 2)), [WholeTable, FirstRow]);
}

#[test]
fn every_part_on_one_cell_lays_in_the_order() {
    let named = properties(
        Some(STYLE_ID),
        &[
            "firstRow", "lastRow", "firstCol", "lastCol", "bandRow", "bandCol",
        ],
    );
    let empty = list(filling(&[]));
    let format = TableFormat::new(Some(&named), Some(&empty), (1, 1));
    let unbanded: Vec<Part> = ORDER
        .into_iter()
        .filter(|part| {
            !matches!(
                part,
                Part::Band1Horizontal
                    | Part::Band2Horizontal
                    | Part::Band1Vertical
                    | Part::Band2Vertical
            )
        })
        .collect();
    assert_eq!(format.parts(Position::new(0, 0)), unbanded);
    let layered = list(filling(&[
        (Part::LastColumn, "111111"),
        (Part::FirstColumn, "222222"),
        (Part::LastRow, "333333"),
        (Part::FirstRow, "444444"),
    ]));
    let filled_format = TableFormat::new(Some(&named), Some(&layered), (1, 1));
    assert_eq!(fill_at(&filled_format, 0, 0), solid_rgb(0x44, 0x44, 0x44));
}

#[test]
fn outer_lines_on_a_regions_outline_and_inside_lines_between_its_cells() {
    let mut whole = TableCellBorders::default();
    whole.left_border = border!(LeftBorder, ln("38100"));
    whole.right_border = border!(RightBorder, ln("38100"));
    whole.top_border = border!(TopBorder, ln("25400"));
    whole.bottom_border = border!(BottomBorder, ln("25400"));
    whole.inside_vertical_border = border!(InsideVerticalBorder, ln("6350"));
    whole.inside_horizontal_border = border!(InsideHorizontalBorder, ln("3175"));
    whole.top_left_to_bottom_right_border = border!(TopLeftToBottomRightBorder, ln("1000"));
    whole.top_right_to_bottom_left_border = border!(TopRightToBottomLeftBorder, ln("2000"));
    let mut band = TableCellBorders::default();
    band.top_border = border!(TopBorder, ln("19050"));
    band.bottom_border = border!(BottomBorder, ln("19050"));
    let mut style = filling(&[]);
    put(
        &mut style,
        Part::WholeTable,
        Some(cell_style(None, Some(whole))),
        None,
    );
    put(
        &mut style,
        Part::Band1Horizontal,
        Some(cell_style(None, Some(band))),
        None,
    );
    let styles = list(style);
    let named = properties(Some(STYLE_ID), &["bandRow"]);
    let format = TableFormat::new(Some(&named), Some(&styles), (4, 3));
    let widths = |row: usize, edge| {
        (0..3)
            .map(|column| width_at(&format, row, column, edge))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        widths(1, CellEdge::Left),
        [Some(38_100), Some(6_350), Some(6_350)]
    );
    assert_eq!(
        widths(1, CellEdge::Right),
        [Some(6_350), Some(6_350), Some(38_100)]
    );
    assert_eq!(widths(0, CellEdge::Top), [Some(19_050); 3]);
    assert_eq!(widths(0, CellEdge::Bottom), [Some(19_050); 3]);
    assert_eq!(widths(1, CellEdge::Top), [Some(3_175); 3]);
    assert_eq!(widths(1, CellEdge::Bottom), [Some(3_175); 3]);
    assert_eq!(widths(2, CellEdge::Bottom), [Some(19_050); 3]);
    assert_eq!(widths(3, CellEdge::Top), [Some(3_175); 3]);
    assert_eq!(widths(3, CellEdge::Bottom), [Some(25_400); 3]);
    assert_eq!(widths(2, CellEdge::TopLeftToBottomRight), [Some(1_000); 3]);
    assert_eq!(widths(2, CellEdge::BottomLeftToTopRight), [Some(2_000); 3]);
    let spanning = Position::spanning(1, 0, 1, 3);
    assert_eq!(
        line_at(&format, spanning, CellEdge::Right).map(|line| line.width),
        Some(38_100)
    );
}

#[test]
fn a_line_reference_takes_the_themes_line_style_in_its_colour() {
    let mut whole = TableCellBorders::default();
    whole.left_border = border!(LeftBorder, ln_ref(2));
    let mut first = TableCellBorders::default();
    first.left_border = border!(LeftBorder, ln_ref(9));
    let mut style = filling(&[]);
    put(
        &mut style,
        Part::WholeTable,
        Some(cell_style(None, Some(whole))),
        None,
    );
    put(
        &mut style,
        Part::FirstRow,
        Some(cell_style(None, Some(first))),
        None,
    );
    let styles = list(style);
    let named = properties(Some(STYLE_ID), &["firstRow"]);
    let format = TableFormat::new(Some(&named), Some(&styles), (2, 2));
    let line = line_at(&format, Position::new(1, 0), CellEdge::Left).unwrap();
    assert_eq!(line.width, 12_700);
    assert_eq!(line.fill, solid_rgb(0xED, 0x7D, 0x31));
    assert_eq!(line.cap, EndLineCap::from(EndLineCapMember::Flat));
    assert_eq!(line_at(&format, Position::new(0, 0), CellEdge::Left), None);
}

#[test]
fn the_cells_own_fill_and_line_win_over_the_style() {
    let mut whole = TableCellBorders::default();
    whole.left_border = border!(LeftBorder, ln("12700"));
    whole.right_border = border!(RightBorder, ln("12700"));
    whole.top_border = border!(TopBorder, ln("12700"));
    whole.bottom_border = border!(BottomBorder, ln("12700"));
    let mut style = filling(&[]);
    put(
        &mut style,
        Part::WholeTable,
        Some(cell_style(Some(fill_of(solid_hex("4472C4"))), Some(whole))),
        None,
    );
    let styles = list(style);
    let named = properties(Some(STYLE_ID), &[]);
    let format = TableFormat::new(Some(&named), Some(&styles), (1, 1));
    let own = own_cell();
    let cell = cell_at(&format, Position::new(0, 0), Some(&own));
    assert_eq!(cell.fill(), solid_rgb(0x70, 0xAD, 0x47));
    assert_eq!(
        cell.line(CellEdge::Bottom).map(|line| line.width),
        Some(25_400)
    );
    for edge in [CellEdge::Left, CellEdge::Right, CellEdge::Top] {
        assert_eq!(cell.line(edge).map(|line| line.width), Some(12_700));
    }
    let mut none = TableCellProperties::default();
    none.content = Some(Box::new(FillPropertiesContent::from(NoFill::default())));
    assert_eq!(
        cell_at(&format, Position::new(0, 0), Some(&none)).fill(),
        Fill::None
    );
}

#[test]
fn text_from_the_last_part_that_states_it() {
    let mut whole = bold(OnOffStyleTypeMember::Off);
    whole.color_content = Some(Box::new(scheme_color(StSchemeColorValMember::Dk1)));
    let mut typefaces = FontFontCollection::default();
    typefaces.latin_font.typeface = Some(Box::from("Calibri"));
    whole.font_content = Some(Box::new(TableCellTextStyleFontContent::from(
        typefaces.clone(),
    )));
    let mut minor = FontReference::default();
    minor.idx = Some(FontCollectionIndex::from(FontCollectionIndexMember::Minor));
    minor.content = Some(Box::new(hex("000000")));
    let mut first = bold(OnOffStyleTypeMember::On);
    first.font_content = Some(Box::new(TableCellTextStyleFontContent::from(minor)));
    first.color_content = Some(Box::new(scheme_color(StSchemeColorValMember::Lt1)));
    let mut major = FontReference::default();
    major.idx = Some(FontCollectionIndex::from(FontCollectionIndexMember::Major));
    major.content = Some(Box::new(scheme_color(StSchemeColorValMember::Accent2)));
    let mut band = bold(OnOffStyleTypeMember::Def);
    band.font_content = Some(Box::new(TableCellTextStyleFontContent::from(major)));
    let mut style = filling(&[]);
    put(&mut style, Part::WholeTable, None, Some(whole));
    put(&mut style, Part::FirstRow, None, Some(first));
    put(&mut style, Part::Band1Horizontal, None, Some(band));
    let styles = list(style);
    let named = properties(Some(STYLE_ID), &["firstRow", "bandRow"]);
    let format = TableFormat::new(Some(&named), Some(&styles), (3, 1));
    let texts: Vec<CellText> = grid(&format, 3, 1).iter().map(CellFormat::text).collect();
    assert_eq!(
        texts,
        [
            CellText {
                bold: Some(true),
                color: Some(rgba(0xFF, 0xFF, 0xFF)),
                font: Some(CellFont::Theme(FontCollectionIndexMember::Minor)),
                italic: None,
            },
            CellText {
                bold: Some(false),
                color: Some(rgba(0xED, 0x7D, 0x31)),
                font: Some(CellFont::Theme(FontCollectionIndexMember::Major)),
                italic: None,
            },
            CellText {
                bold: Some(false),
                color: Some(rgba(0, 0, 0)),
                font: Some(CellFont::Stated(typefaces)),
                italic: None,
            },
        ]
    );
}

#[test]
fn the_background_takes_the_themes_fill_and_the_tables_own_wins() {
    let mut soft = SoftEdgeEffect::default();
    soft.rad = Some(PositiveCoordinate::from("12700".to_owned()));
    let mut effects = EffectContainerEffectLst::default();
    effects.soft_edge_effect = Some(Box::new(soft));
    let mut effect = drawing::Effect::default();
    *effect.content = EffectPropertiesContent::from(effects);
    let mut background = TableBackground::default();
    background.themeable_fill_style_content = Some(Box::new(fill_ref(2)));
    background.effect_content = Some(Box::new(TableBackgroundEffectContent::from(effect)));
    let mut style = filling(&[]);
    style.table_background = Some(Box::new(background));
    let styles = list(style);
    let colors = theme_colors();
    let matrix = scheme();
    let formats = Formats::new(&colors, Some(&matrix));
    let named = properties(Some(STYLE_ID), &[]);
    assert_eq!(
        TableFormat::new(Some(&named), Some(&styles), (1, 1)).background(formats),
        Background {
            effect: vec![Effect::SoftEdge { radius: 12_700 }],
            fill: solid_rgb(0x44, 0x72, 0xC4),
        }
    );
    let mut own = properties(Some(STYLE_ID), &[]);
    own.fill_properties_content = Some(Box::new(solid_hex("70AD47")));
    own.effect_properties_content = Some(Box::new(EffectPropertiesContent::from(
        EffectContainerEffectLst::default(),
    )));
    assert_eq!(
        TableFormat::new(Some(&own), Some(&styles), (1, 1)).background(formats),
        Background {
            effect: Vec::new(),
            fill: solid_rgb(0x70, 0xAD, 0x47),
        }
    );
    assert_eq!(
        TableFormat::new(None, None, (1, 1)).background(formats),
        Background {
            effect: Vec::new(),
            fill: Fill::None,
        }
    );
}

/// An `a:ln` of `width` in `digits`, as a border's content.
fn ln_in(width: &str, digits: &str) -> ThemeableLineStyleContent {
    ThemeableLineStyleContent::from(outline(width, hex(digits)))
}

/// An `a:tcBdr` stating each of `lines`, named `top`, `bottom`, `left`, `right`, `insideH` or
/// `insideV`, with its width and its colour.
fn lines(lines: &[(&str, &str, &str)]) -> TableCellBorders {
    let mut borders = TableCellBorders::default();
    for &(name, width, digits) in lines {
        match name {
            "top" => borders.top_border = border!(TopBorder, ln_in(width, digits)),
            "bottom" => borders.bottom_border = border!(BottomBorder, ln_in(width, digits)),
            "left" => borders.left_border = border!(LeftBorder, ln_in(width, digits)),
            "right" => borders.right_border = border!(RightBorder, ln_in(width, digits)),
            "insideH" => {
                borders.inside_horizontal_border =
                    border!(InsideHorizontalBorder, ln_in(width, digits));
            }
            _ => {
                borders.inside_vertical_border =
                    border!(InsideVerticalBorder, ln_in(width, digits));
            }
        }
    }
    borders
}

/// A style whose `parts` each state their `a:tcBdr` lines.
fn bordered(parts: &[(Part, TableCellBorders)]) -> TableStyleList {
    let mut style = filling(&[]);
    for (part, borders) in parts {
        put(
            &mut style,
            *part,
            Some(cell_style(None, Some(borders.clone()))),
            None,
        );
    }
    list(style)
}

/// The line drawn between the cells at `first` and `second`, in the theme of [`theme_colors`].
fn shared_at(
    format: &TableFormat<'_>,
    (first, first_own): (Position, Option<&TableCellProperties>),
    (second, second_own): (Position, Option<&TableCellProperties>),
    between: Between,
) -> Option<Line> {
    let colors = theme_colors();
    let matrix = scheme();
    format.shared(
        (first, first_own),
        (second, second_own),
        between,
        Formats::new(&colors, Some(&matrix)),
    )
}

/// Asserts `line` is a solid one of `width` in the colour of `red`, `green` and `blue`.
fn assert_stated(line: Option<Line>, width: i64, (red, green, blue): (u8, u8, u8)) {
    assert_eq!(
        line.map(|found| (found.width, found.fill)),
        Some((width, solid_rgb(red, green, blue)))
    );
}

/// The cells of column `column` in rows `row` and the next.
fn rows_at(row: usize, column: usize) -> (Position, Position) {
    (Position::new(row, column), Position::new(row + 1, column))
}

/// The cells of row `row` in columns `column` and the next.
fn columns_at(row: usize, column: usize) -> (Position, Position) {
    (Position::new(row, column), Position::new(row, column + 1))
}

fn first_row_table() -> (TableProperties, TableStyleList) {
    let styles = bordered(&[
        (
            Part::WholeTable,
            lines(&[("insideH", "1000", "111111"), ("top", "1100", "121212")]),
        ),
        (
            Part::FirstRow,
            lines(&[("top", "2000", "222222"), ("bottom", "2100", "232323")]),
        ),
    ]);
    (properties(Some(STYLE_ID), &["firstRow"]), styles)
}

#[test]
fn a_header_rows_bottom_wins_over_the_rows_below_it() {
    let (named, styles) = first_row_table();
    let format = TableFormat::new(Some(&named), Some(&styles), (5, 5));
    let (above, below) = rows_at(0, 2);
    assert_stated(
        shared_at(&format, (above, None), (below, None), Between::Rows),
        2_100,
        (0x23, 0x23, 0x23),
    );
}

#[test]
fn rows_below_the_header_share_the_whole_tables_inside_line() {
    let (named, styles) = first_row_table();
    let format = TableFormat::new(Some(&named), Some(&styles), (5, 5));
    let (above, below) = rows_at(1, 2);
    assert_stated(
        shared_at(&format, (above, None), (below, None), Between::Rows),
        1_000,
        (0x11, 0x11, 0x11),
    );
}

fn banded_table() -> (TableProperties, TableStyleList) {
    let styles = bordered(&[
        (Part::WholeTable, lines(&[("insideH", "1000", "111111")])),
        (
            Part::Band1Horizontal,
            lines(&[("top", "3000", "333333"), ("bottom", "3100", "343434")]),
        ),
    ]);
    (properties(Some(STYLE_ID), &["bandRow"]), styles)
}

#[test]
fn a_bands_bottom_wins_when_the_band_is_the_upper_cell() {
    let (named, styles) = banded_table();
    let format = TableFormat::new(Some(&named), Some(&styles), (5, 5));
    let (above, below) = rows_at(0, 1);
    assert_stated(
        shared_at(&format, (above, None), (below, None), Between::Rows),
        3_100,
        (0x34, 0x34, 0x34),
    );
}

#[test]
fn a_bands_top_wins_when_the_band_is_the_lower_cell() {
    let (named, styles) = banded_table();
    let format = TableFormat::new(Some(&named), Some(&styles), (5, 5));
    let (above, below) = rows_at(1, 1);
    assert_stated(
        shared_at(&format, (above, None), (below, None), Between::Rows),
        3_000,
        (0x33, 0x33, 0x33),
    );
}

fn first_column_table() -> (TableProperties, TableStyleList) {
    let styles = bordered(&[
        (Part::WholeTable, lines(&[("insideV", "1000", "111111")])),
        (
            Part::FirstColumn,
            lines(&[("left", "4000", "444444"), ("right", "4100", "454545")]),
        ),
    ]);
    (properties(Some(STYLE_ID), &["firstCol"]), styles)
}

#[test]
fn a_first_columns_right_wins_over_the_column_beside_it() {
    let (named, styles) = first_column_table();
    let format = TableFormat::new(Some(&named), Some(&styles), (5, 5));
    let (left, right) = columns_at(2, 0);
    assert_stated(
        shared_at(&format, (left, None), (right, None), Between::Columns),
        4_100,
        (0x45, 0x45, 0x45),
    );
}

#[test]
fn columns_beside_the_first_share_the_whole_tables_inside_line() {
    let (named, styles) = first_column_table();
    let format = TableFormat::new(Some(&named), Some(&styles), (5, 5));
    let (left, right) = columns_at(2, 1);
    assert_stated(
        shared_at(&format, (left, None), (right, None), Between::Columns),
        1_000,
        (0x11, 0x11, 0x11),
    );
}

#[test]
fn a_part_that_states_no_line_for_the_edge_leaves_the_earlier_parts() {
    let styles = bordered(&[
        (Part::WholeTable, lines(&[("insideH", "1000", "111111")])),
        (Part::FirstRow, lines(&[("top", "2000", "222222")])),
    ]);
    let named = properties(Some(STYLE_ID), &["firstRow"]);
    let format = TableFormat::new(Some(&named), Some(&styles), (5, 5));
    let (above, below) = rows_at(0, 2);
    assert_stated(
        shared_at(&format, (above, None), (below, None), Between::Rows),
        1_000,
        (0x11, 0x11, 0x11),
    );
}

/// A cell stating an `a:lnT` of `width` in `digits`.
fn own_top(width: &str, digits: &str) -> TableCellProperties {
    let mut top = TopBorderLineProperties::default();
    top.w = Some(LineWidth::from(width.to_owned()));
    top.line_fill_content = Some(Box::new(LineFillContent::from(solid(hex(digits)))));
    let mut cell = TableCellProperties::default();
    cell.top_border_line_properties = Some(Box::new(top));
    cell
}

/// A cell stating an `a:lnB` of `width` in `digits`.
fn own_bottom(width: &str, digits: &str) -> TableCellProperties {
    let mut bottom = BottomBorderLineProperties::default();
    bottom.w = Some(LineWidth::from(width.to_owned()));
    bottom.line_fill_content = Some(Box::new(LineFillContent::from(solid(hex(digits)))));
    let mut cell = TableCellProperties::default();
    cell.bottom_border_line_properties = Some(Box::new(bottom));
    cell
}

#[test]
fn the_second_cells_own_line_wins_over_the_style() {
    let (named, styles) = first_row_table();
    let format = TableFormat::new(Some(&named), Some(&styles), (5, 5));
    let (above, below) = rows_at(0, 2);
    let own = own_top("5000", "555555");
    assert_stated(
        shared_at(&format, (above, None), (below, Some(&own)), Between::Rows),
        5_000,
        (0x55, 0x55, 0x55),
    );
}

#[test]
fn only_the_first_cells_own_line_is_the_line_of_the_edge() {
    let (named, styles) = first_row_table();
    let format = TableFormat::new(Some(&named), Some(&styles), (5, 5));
    let (above, below) = rows_at(0, 2);
    let own = own_bottom("6000", "666666");
    assert_stated(
        shared_at(&format, (above, Some(&own)), (below, None), Between::Rows),
        6_000,
        (0x66, 0x66, 0x66),
    );
}

#[test]
fn when_both_cells_state_their_own_line_the_second_wins() {
    let (named, styles) = first_row_table();
    let format = TableFormat::new(Some(&named), Some(&styles), (5, 5));
    let (above, below) = rows_at(0, 2);
    let upper = own_bottom("6000", "666666");
    let lower = own_top("5000", "555555");
    assert_stated(
        shared_at(
            &format,
            (above, Some(&upper)),
            (below, Some(&lower)),
            Between::Rows,
        ),
        5_000,
        (0x55, 0x55, 0x55),
    );
}

#[test]
fn an_edge_nothing_gives_a_line_has_none() {
    let bare = TableFormat::new(None, None, (5, 5));
    let (above, below) = rows_at(0, 2);
    assert_eq!(
        shared_at(&bare, (above, None), (below, None), Between::Rows),
        None
    );
    let (left, right) = columns_at(0, 2);
    assert_eq!(
        shared_at(&bare, (left, None), (right, None), Between::Columns),
        None
    );
}

#[test]
fn a_cells_format_is_the_style_lines_whatever_shared_reads() {
    let (named, styles) = first_row_table();
    let format = TableFormat::new(Some(&named), Some(&styles), (5, 5));
    let header = cell_at(&format, Position::new(0, 2), None);
    assert_stated(header.line(CellEdge::Bottom), 2_100, (0x23, 0x23, 0x23));
    assert_stated(header.line(CellEdge::Top), 2_000, (0x22, 0x22, 0x22));
    let body = cell_at(&format, Position::new(1, 2), None);
    assert_stated(body.line(CellEdge::Top), 1_000, (0x11, 0x11, 0x11));
    assert_stated(body.line(CellEdge::Bottom), 1_000, (0x11, 0x11, 0x11));
}

/// Whether anything states the line between the cells at `first` and `second`, in the theme of
/// [`theme_colors`].
fn stated_at(
    format: &TableFormat<'_>,
    (first, first_own): (Position, Option<&TableCellProperties>),
    (second, second_own): (Position, Option<&TableCellProperties>),
    between: Between,
) -> bool {
    let colors = theme_colors();
    let matrix = scheme();
    format.shared_is_stated(
        (first, first_own),
        (second, second_own),
        between,
        Formats::new(&colors, Some(&matrix)),
    )
}

/// A table with `lastCol` on whose last column states `border` alone.
fn last_column_table(border: TableCellBorders) -> (TableProperties, TableStyleList) {
    let styles = bordered(&[(Part::LastColumn, border)]);
    (properties(Some(STYLE_ID), &["lastCol"]), styles)
}

#[test]
fn a_reference_to_no_line_of_the_theme_states_a_shared_edge() {
    let mut borders = TableCellBorders::default();
    borders.left_border = border!(LeftBorder, ln_ref(0));
    let (named, styles) = last_column_table(borders);
    let format = TableFormat::new(Some(&named), Some(&styles), (5, 5));

    let (left, right) = columns_at(2, 3);
    assert_eq!(
        shared_at(&format, (left, None), (right, None), Between::Columns),
        None
    );
    assert!(stated_at(
        &format,
        (left, None),
        (right, None),
        Between::Columns
    ));

    let (first, second) = columns_at(2, 0);
    assert_eq!(
        shared_at(&format, (first, None), (second, None), Between::Columns),
        None
    );
    assert!(!stated_at(
        &format,
        (first, None),
        (second, None),
        Between::Columns
    ));
}

#[test]
fn a_reference_to_no_line_of_the_theme_states_an_outer_edge() {
    let mut borders = TableCellBorders::default();
    borders.right_border = border!(RightBorder, ln_ref(0));
    let (named, styles) = last_column_table(borders);
    let format = TableFormat::new(Some(&named), Some(&styles), (5, 5));

    let last = cell_at(&format, Position::new(2, 4), None);
    assert_eq!(last.line(CellEdge::Right), None);
    assert!(last.is_stated(CellEdge::Right));

    let first = cell_at(&format, Position::new(2, 0), None);
    assert_eq!(first.line(CellEdge::Left), None);
    assert!(!first.is_stated(CellEdge::Left));
}

#[test]
fn an_edge_a_part_gives_a_line_is_stated() {
    let (named, styles) = first_row_table();
    let format = TableFormat::new(Some(&named), Some(&styles), (5, 5));
    let (above, below) = rows_at(0, 2);
    assert!(stated_at(
        &format,
        (above, None),
        (below, None),
        Between::Rows
    ));
    assert!(cell_at(&format, above, None).is_stated(CellEdge::Top));
}

#[test]
fn an_edge_a_cell_states_of_its_own_is_stated() {
    let bare = TableFormat::new(None, None, (5, 5));
    let (above, below) = rows_at(0, 2);
    let upper = own_bottom("6000", "666666");
    let lower = own_top("5000", "555555");
    assert!(stated_at(
        &bare,
        (above, Some(&upper)),
        (below, None),
        Between::Rows
    ));
    assert!(stated_at(
        &bare,
        (above, None),
        (below, Some(&lower)),
        Between::Rows
    ));
    let cell = cell_at(&bare, below, Some(&lower));
    assert!(cell.is_stated(CellEdge::Top));
    assert!(!cell.is_stated(CellEdge::Bottom));
}

#[test]
fn an_edge_stated_with_no_fill_is_stated() {
    let mut line = Outline::default();
    line.line_fill_content = Some(Box::new(LineFillContent::from(NoFill::default())));
    let mut borders = TableCellBorders::default();
    borders.top_border = border!(TopBorder, ThemeableLineStyleContent::from(line));
    let styles = bordered(&[(Part::WholeTable, borders)]);
    let named = properties(Some(STYLE_ID), &[]);
    let format = TableFormat::new(Some(&named), Some(&styles), (5, 5));
    assert!(cell_at(&format, Position::new(0, 2), None).is_stated(CellEdge::Top));

    let mut top = TopBorderLineProperties::default();
    top.line_fill_content = Some(Box::new(LineFillContent::from(NoFill::default())));
    let mut own = TableCellProperties::default();
    own.top_border_line_properties = Some(Box::new(top));
    let bare = TableFormat::new(None, None, (5, 5));
    let (above, below) = rows_at(0, 2);
    assert!(stated_at(
        &bare,
        (above, None),
        (below, Some(&own)),
        Between::Rows
    ));
    assert!(cell_at(&bare, below, Some(&own)).is_stated(CellEdge::Top));
}

#[test]
fn a_part_that_states_no_line_for_the_edge_hides_no_earlier_parts_statement() {
    let mut whole = TableCellBorders::default();
    whole.inside_horizontal_border = border!(InsideHorizontalBorder, ln_ref(0));
    let styles = bordered(&[
        (Part::WholeTable, whole),
        (Part::FirstRow, lines(&[("top", "2000", "222222")])),
    ]);
    let named = properties(Some(STYLE_ID), &["firstRow"]);
    let format = TableFormat::new(Some(&named), Some(&styles), (5, 5));
    let (above, below) = rows_at(0, 2);
    assert_eq!(
        shared_at(&format, (above, None), (below, None), Between::Rows),
        None
    );
    assert!(stated_at(
        &format,
        (above, None),
        (below, None),
        Between::Rows
    ));
    assert!(cell_at(&format, above, None).is_stated(CellEdge::Bottom));
}
