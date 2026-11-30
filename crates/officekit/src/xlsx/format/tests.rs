use officekit_markup::common_simple_types::{
    VerticalPositioningLocation, VerticalPositioningLocationMember,
};
use officekit_markup::spreadsheet::{
    Alignment, BackgroundColor, Bold, Border, BorderId, BorderLineStyles, BorderLineStylesMember,
    Borders, BottomBorder, Cell, CellFormats as CellFormatList, CellStyle, CellStyleFormatId,
    CellStyles, CharacterSet, ColumnInformation, ColumnWidthFormatting, Condense, DataBarColor,
    Extend, Fill, FillContent, FillId, Fills, Font, FontContent, FontFamily, FontFamilyIntProperty,
    FontId, FontName, FontRFont, FontSchemeStyles, FontSchemeStylesMember, FontSize, Fonts,
    ForegroundColor, Format, Formats, Formatting, FormattingRecords, Gradient, GradientStop,
    HexUnsignedInteger, HorizontalAlignmentType, HorizontalAlignmentTypeMember, Italic,
    LeadingEdgeBorderLeft, LeadingEdgeBorderStart, NumberFormat, NumberFormatId, NumberFormats,
    Outline, Pattern, PatternType, PatternTypeMember, Row, RunProperties, RunPropertiesContent,
    Scheme, Shadow, StFontFamily, StrikeThrough, StyleSheet, TopBorder, TrailingEdgeBorderRight,
    Underline, UnderlineTypes, UnderlineTypesMember, VerticalAlignment, VerticalAlignmentTypes,
    VerticalAlignmentTypesMember, VerticalInnerBorder,
};

use super::{
    AlignmentProperties, BorderProperties, CellFormat, CellFormats, CellLook, Differential,
    FillProperties, FontProperties, LineProperties, PatternProperties, pattern_cells,
};
use crate::parts::kinds::SpreadsheetKind;
use crate::xlsx::Xlsx;
use crate::xlsx::color::SheetColor;

/// An edge element of type `$edge` with `style` and a `color` of the six digits `hex`, each left
/// out when `None`, boxed for a border's field.
macro_rules! edge {
    ($edge:ident, $style:expr, $hex:expr) => {{
        let mut line = $edge::default();
        line.style = $style.map(|text: &str| BorderLineStyles::from(text.to_owned()));
        line.data_bar_color = $hex.map(|hex: &str| Box::new(line_color(hex)));
        Some(Box::new(line))
    }};
}

/// Every value of `ST_PatternType` but `none` and `solid`, in the order of section 18.18.55.
const EVERY_PATTERN: [PatternTypeMember; 17] = [
    PatternTypeMember::DarkDown,
    PatternTypeMember::DarkGray,
    PatternTypeMember::DarkGrid,
    PatternTypeMember::DarkHorizontal,
    PatternTypeMember::DarkTrellis,
    PatternTypeMember::DarkUp,
    PatternTypeMember::DarkVertical,
    PatternTypeMember::Gray0625,
    PatternTypeMember::Gray125,
    PatternTypeMember::LightDown,
    PatternTypeMember::LightGray,
    PatternTypeMember::LightGrid,
    PatternTypeMember::LightHorizontal,
    PatternTypeMember::LightTrellis,
    PatternTypeMember::LightUp,
    PatternTypeMember::LightVertical,
    PatternTypeMember::MediumGray,
];

/// A font that states only its name.
fn font_named(name: &str) -> Font {
    let mut node = FontName::default();
    node.val = Some(Box::from(name));
    let mut font = Font::default();
    font.content.push(FontContent::from(node));
    font
}

/// A pattern fill of `pattern`.
fn fill(pattern: &str) -> Fill {
    let mut node = Pattern::default();
    node.pattern_type = Some(PatternType::from(pattern.to_owned()));
    let mut fill = Fill::default();
    fill.content = Some(Box::new(FillContent::from(node)));
    fill
}

/// A border told apart from the others by its `outline`.
fn border(marker: &str) -> Border {
    let mut border = Border::default();
    border.outline = Some(Box::from(marker));
    border
}

/// An `xf` naming `font`, `fill`, `border` and number format `format`.
fn entry(font: &str, fill: &str, border: &str, format: &str) -> Format {
    let mut entry = Format::default();
    entry.font_id = Some(FontId::from(font.to_owned()));
    entry.fill_id = Some(FillId::from(fill.to_owned()));
    entry.border_id = Some(BorderId::from(border.to_owned()));
    entry.num_fmt_id = Some(NumberFormatId::from(format.to_owned()));
    entry
}

/// A styles part of two fonts, three fills and two borders, whose `cellXfs` are `entries`.
fn styles(entries: Vec<Format>) -> StyleSheet {
    let mut fonts = Fonts::default();
    fonts.font = vec![font_named("Calibri"), font_named("Arial")];
    let mut fills = Fills::default();
    fills.fill = vec![fill("none"), fill("gray125"), fill("solid")];
    let mut borders = Borders::default();
    borders.border = vec![border("0"), border("1")];
    let mut list = CellFormatList::default();
    list.format = entries;
    let mut sheet = StyleSheet::default();
    sheet.fonts = Some(Box::new(fonts));
    sheet.fills = Some(Box::new(fills));
    sheet.borders = Some(Box::new(borders));
    sheet.cell_formats = Some(Box::new(list));
    sheet
}

fn number_format(id: &str, code: &str) -> NumberFormat {
    let mut format = NumberFormat::default();
    format.num_fmt_id = Some(NumberFormatId::from(id.to_owned()));
    format.format_code = Some(Box::from(code));
    format
}

fn nothing(format: &CellFormat<'_>) -> bool {
    format.alignment.is_none()
        && format.border.is_none()
        && format.fill.is_none()
        && format.font.is_none()
}

#[test]
fn an_entry_gives_the_font_fill_and_border_its_ids_name_and_its_alignment() {
    let mut alignment = Alignment::default();
    alignment.horizontal = Some(HorizontalAlignmentType::from("center".to_owned()));
    let mut first = entry("1", "2", "1", "0");
    first.alignment = Some(Box::new(alignment.clone()));
    let formats = CellFormats::new(Some(&styles(vec![first])));
    let format = formats.format(0);
    assert_eq!(format.font, Some(&font_named("Arial")));
    assert_eq!(format.fill, Some(&fill("solid")));
    assert_eq!(format.border, Some(&border("1")));
    assert_eq!(format.alignment, Some(&alignment));
    assert_eq!(format.number_format, "General");
}

#[test]
fn an_index_or_an_id_past_its_list_gives_none_for_that_piece() {
    let formats = CellFormats::new(Some(&styles(vec![entry("7", "1", "9", "0")])));
    let past = formats.format(99);
    assert!(nothing(&past));
    assert_eq!(past.number_format, "General");
    let ids_past = formats.format(0);
    assert_eq!(ids_past.font, None);
    assert_eq!(ids_past.fill, Some(&fill("gray125")));
    assert_eq!(ids_past.border, None);
}

#[test]
fn a_workbook_with_no_styles_part_has_no_piece_and_the_general_format() {
    for formats in [CellFormats::new(None), CellFormats::default()] {
        let format = formats.format(0);
        assert!(nothing(&format));
        assert_eq!(format.number_format, "General");
        assert_eq!(formats.normal_font(), None);
    }
}

#[test]
fn the_workbook_s_own_number_format_comes_before_a_built_in_one() {
    let mut sheet = styles(vec![entry("0", "0", "0", "164"), entry("0", "0", "0", "4")]);
    let mut own = NumberFormats::default();
    own.number_format = vec![
        number_format("164", "yyyy-mm-dd"),
        number_format("4", "0.0"),
    ];
    sheet.number_formats = Some(Box::new(own));
    let formats = CellFormats::new(Some(&sheet));
    assert_eq!(formats.format(0).number_format, "yyyy-mm-dd");
    assert_eq!(formats.format(1).number_format, "0.0");
}

#[test]
fn a_built_in_id_gives_the_code_of_the_list_for_all_languages() {
    let ids = ["0", "4", "9", "14", "49"];
    let formats = CellFormats::new(Some(&styles(
        ids.iter().map(|id| entry("0", "0", "0", id)).collect(),
    )));
    let codes: Vec<&str> = (0..5)
        .map(|index| formats.format(index).number_format)
        .collect();
    assert_eq!(codes, ["General", "#,##0.00", "0%", "mm-dd-yy", "@"]);
}

#[test]
fn an_id_nothing_gives_is_the_general_format() {
    let mut no_id = entry("0", "0", "0", "0");
    no_id.num_fmt_id = None;
    let formats = CellFormats::new(Some(&styles(vec![entry("0", "0", "0", "200"), no_id])));
    assert_eq!(formats.format(0).number_format, "General");
    assert_eq!(formats.format(1).number_format, "General");
}

#[test]
fn the_apply_attributes_and_the_style_s_entry_change_nothing() {
    let mut applied = entry("1", "2", "1", "4");
    for apply in [
        &mut applied.apply_font,
        &mut applied.apply_fill,
        &mut applied.apply_border,
        &mut applied.apply_number_format,
        &mut applied.apply_alignment,
    ] {
        *apply = Some(Box::from("0"));
    }
    applied.xf_id = Some(CellStyleFormatId::from("0".to_owned()));
    let mut sheet = styles(vec![applied]);
    let mut records = FormattingRecords::default();
    records.format = vec![entry("0", "0", "0", "0")];
    sheet.formatting_records = Some(Box::new(records));
    let formats = CellFormats::new(Some(&sheet));
    let format = formats.format(0);
    assert_eq!(format.font, Some(&font_named("Arial")));
    assert_eq!(format.fill, Some(&fill("solid")));
    assert_eq!(format.border, Some(&border("1")));
    assert_eq!(format.number_format, "#,##0.00");
}

fn row(s: Option<&str>, custom_format: Option<&str>) -> Row {
    let mut row = Row::default();
    row.s = s.map(Box::from);
    row.custom_format = custom_format.map(Box::from);
    row
}

/// One `cols` holding a `col` of columns 2 to 4 with style 5.
fn columns() -> Vec<ColumnInformation> {
    let mut column = ColumnWidthFormatting::default();
    column.min = Some(Box::from("2"));
    column.max = Some(Box::from("4"));
    column.style = Some(Box::from("5"));
    let mut information = ColumnInformation::default();
    information.column_width_formatting.push(column);
    vec![information]
}

#[test]
fn a_cell_takes_its_own_index_then_its_row_s_then_its_column_s() {
    let columns = columns();
    let mut cell = Cell::default();
    cell.s = Some(Box::from("3"));
    let custom = row(Some("2"), Some("1"));
    let plain = row(Some("2"), None);
    assert_eq!(CellFormats::index(&columns, &custom, Some(&cell), 3), 3);
    assert_eq!(CellFormats::index(&columns, &custom, None, 3), 2);
    assert_eq!(CellFormats::index(&columns, &plain, None, 3), 5);
    assert_eq!(CellFormats::index(&columns, &plain, None, 5), 0);
    assert_eq!(
        CellFormats::index(&columns, &row(None, Some("true")), None, 3),
        0
    );
}

#[test]
fn a_cell_node_that_states_no_index_has_the_schema_s_default_0() {
    let columns = columns();
    let custom = row(Some("2"), Some("1"));
    assert_eq!(
        CellFormats::index(&columns, &custom, Some(&Cell::default()), 3),
        0
    );
    assert_eq!(CellFormats::index(&columns, &custom, None, 3), 2);
    assert_eq!(CellFormats::index(&[], &row(None, None), None, 3), 0);
}

#[test]
fn the_normal_font_is_the_one_of_the_style_normal_else_the_first() {
    let mut sheet = styles(Vec::new());
    let mut normal = CellStyle::default();
    normal.name = Some(Box::from("Normal"));
    normal.xf_id = Some(CellStyleFormatId::from("0".to_owned()));
    normal.builtin_id = Some(Box::from("0"));
    let mut cell_styles = CellStyles::default();
    cell_styles.cell_style.push(normal);
    sheet.cell_styles = Some(Box::new(cell_styles));
    let mut records = FormattingRecords::default();
    records.format = vec![entry("1", "0", "0", "0")];
    sheet.formatting_records = Some(Box::new(records));
    assert_eq!(
        CellFormats::new(Some(&sheet)).normal_font(),
        Some(&font_named("Arial"))
    );
    sheet.cell_styles = None;
    assert_eq!(
        CellFormats::new(Some(&sheet)).normal_font(),
        Some(&font_named("Calibri"))
    );
    sheet.fonts = None;
    assert_eq!(CellFormats::new(Some(&sheet)).normal_font(), None);
}

/// The font `<b/><i val="0"/><u/><sz val="11"/><name val="Arial"/>`.
fn plain_members() -> Vec<FontContent> {
    let mut italic = Italic::default();
    italic.val = Some(Box::from("0"));
    let mut size = FontSize::default();
    size.val = Some(Box::from("11"));
    let mut name = FontName::default();
    name.val = Some(Box::from("Arial"));
    vec![
        FontContent::from(Bold::default()),
        FontContent::from(italic),
        FontContent::from(Underline::default()),
        FontContent::from(size),
        FontContent::from(name),
    ]
}

#[test]
fn a_font_states_its_members_a_boolean_and_u_with_no_val_being_true_and_single() {
    let mut font = Font::default();
    font.content = plain_members();
    let properties = FontProperties::from(&font);
    assert_eq!(properties.bold, Some(true));
    assert_eq!(properties.italic, Some(false));
    assert_eq!(properties.underline, Some(UnderlineTypesMember::Single));
    assert_eq!(properties.size, Some("11"));
    assert_eq!(properties.name, Some("Arial"));
    assert_eq!(properties.strike, None);
}

#[test]
fn a_member_written_twice_takes_the_last_and_a_val_that_is_no_value_states_nothing() {
    let mut first = Bold::default();
    first.val = Some(Box::from("1"));
    let mut last = Bold::default();
    last.val = Some(Box::from("0"));
    let mut nonsense = Italic::default();
    nonsense.val = Some(Box::from("maybe"));
    let mut underline = Underline::default();
    underline.val = Some(UnderlineTypes::from("wavy".to_owned()));
    let mut font = Font::default();
    font.content = vec![
        FontContent::from(first),
        FontContent::from(last),
        FontContent::from(nonsense),
        FontContent::from(underline),
    ];
    let properties = FontProperties::from(&font);
    assert_eq!(properties.bold, Some(false));
    assert_eq!(properties.italic, None);
    assert_eq!(properties.underline, None);
}

#[test]
fn a_run_s_properties_give_the_value_of_the_same_font() {
    let mut italic = Italic::default();
    italic.val = Some(Box::from("0"));
    let mut size = FontSize::default();
    size.val = Some(Box::from("11"));
    let mut name = FontRFont::default();
    name.val = Some(Box::from("Arial"));
    let mut run = RunProperties::default();
    run.content = vec![
        RunPropertiesContent::from(Bold::default()),
        RunPropertiesContent::from(italic),
        RunPropertiesContent::from(Underline::default()),
        RunPropertiesContent::from(size),
        RunPropertiesContent::from(name),
    ];
    let mut font = Font::default();
    font.content = plain_members();
    assert_eq!(FontProperties::from(&run), FontProperties::from(&font));
}

#[test]
fn every_member_of_a_font_and_of_a_run_is_read_alike() {
    let mut charset = CharacterSet::default();
    charset.val = Some(Box::from("1"));
    let mut color = DataBarColor::default();
    color.theme = Some(Box::from("1"));
    let mut family = FontFamily::default();
    family.val = Some(StFontFamily::from("2".to_owned()));
    let mut run_family = FontFamilyIntProperty::default();
    run_family.val = Some(Box::from("2"));
    let mut scheme = Scheme::default();
    scheme.val = Some(FontSchemeStyles::from("minor".to_owned()));
    let mut vertical = VerticalAlignment::default();
    vertical.val = Some(VerticalPositioningLocation::from("superscript".to_owned()));
    let mut font = Font::default();
    font.content = vec![
        FontContent::from(charset.clone()),
        FontContent::from(Condense::default()),
        FontContent::from(color.clone()),
        FontContent::from(Extend::default()),
        FontContent::from(family),
        FontContent::from(Outline::default()),
        FontContent::from(scheme.clone()),
        FontContent::from(Shadow::default()),
        FontContent::from(StrikeThrough::default()),
        FontContent::from(vertical.clone()),
    ];
    let mut run = RunProperties::default();
    run.content = vec![
        RunPropertiesContent::from(charset),
        RunPropertiesContent::from(Condense::default()),
        RunPropertiesContent::from(color.clone()),
        RunPropertiesContent::from(Extend::default()),
        RunPropertiesContent::from(run_family),
        RunPropertiesContent::from(Outline::default()),
        RunPropertiesContent::from(scheme),
        RunPropertiesContent::from(Shadow::default()),
        RunPropertiesContent::from(StrikeThrough::default()),
        RunPropertiesContent::from(vertical),
    ];
    let from_font = FontProperties::from(&font);
    assert_eq!(from_font, FontProperties::from(&run));
    assert_eq!(from_font.character_set, Some("1"));
    assert_eq!(from_font.color, Some(&color));
    assert_eq!(from_font.family, Some("2"));
    assert_eq!(from_font.scheme, Some(FontSchemeStylesMember::Minor));
    assert_eq!(
        from_font.vertical_alignment,
        Some(VerticalPositioningLocationMember::Superscript)
    );
    for stated in [
        from_font.condense,
        from_font.extend,
        from_font.outline,
        from_font.shadow,
        from_font.strike,
    ] {
        assert_eq!(stated, Some(true));
    }
}

#[test]
fn a_run_over_a_font_keeps_what_the_run_states_and_takes_the_rest_from_the_font() {
    let mut font = Font::default();
    font.content = plain_members();
    font.content.push(FontContent::from(Italic::default()));
    let lower = FontProperties::from(&font);
    let mut run = RunProperties::default();
    run.content
        .push(RunPropertiesContent::from(Bold::default()));
    let merged = FontProperties::from(&run).over(&lower);
    assert_eq!(merged.bold, Some(true));
    assert_eq!(merged.italic, Some(true));
    assert_eq!(merged.size, Some("11"));
    assert_eq!(merged.name, Some("Arial"));
    assert_eq!(FontProperties::default().over(&lower), lower);
}

#[test]
fn a_new_workbook_has_empty_cell_formats() {
    let xlsx = Xlsx::new(SpreadsheetKind::Workbook).unwrap();
    let formats = xlsx.cell_formats().unwrap();
    assert!(nothing(&formats.format(0)));
    assert_eq!(formats.normal_font(), None);
}

/// The opaque `rgb` of the six digits `hex`.
fn argb(hex: &str) -> HexUnsignedInteger {
    HexUnsignedInteger::from(format!("FF{hex}"))
}

/// A `color` of the six digits `hex`.
fn line_color(hex: &str) -> DataBarColor {
    let mut color = DataBarColor::default();
    color.rgb = Some(argb(hex));
    color
}

fn background(hex: &str) -> BackgroundColor {
    let mut color = BackgroundColor::default();
    color.rgb = Some(argb(hex));
    color
}

fn foreground(hex: &str) -> ForegroundColor {
    let mut color = ForegroundColor::default();
    color.rgb = Some(argb(hex));
    color
}

/// A `patternFill` of `pattern`, `fgColor` `fore` and `bgColor` `back`, each left out when `None`.
fn pattern_fill(pattern: Option<&str>, fore: Option<&str>, back: Option<&str>) -> Fill {
    let mut node = Pattern::default();
    node.pattern_type = pattern.map(|text| PatternType::from(text.to_owned()));
    node.foreground_color = fore.map(|hex| Box::new(foreground(hex)));
    node.background_color = back.map(|hex| Box::new(background(hex)));
    let mut fill = Fill::default();
    fill.content = Some(Box::new(FillContent::from(node)));
    fill
}

/// The font Calibri of 11 points.
fn calibri() -> Font {
    let mut size = FontSize::default();
    size.val = Some(Box::from("11"));
    let mut font = font_named("Calibri");
    font.content.push(FontContent::from(size));
    font
}

/// A font stating `members`.
fn font_of(members: Vec<FontContent>) -> Font {
    let mut font = Font::default();
    font.content = members;
    font
}

/// A font `color` of the six digits `hex`.
fn font_color(hex: &str) -> FontContent {
    FontContent::from(line_color(hex))
}

/// A border whose four edges are thin lines of `000000`.
fn boxed() -> Border {
    let mut border = Border::default();
    border.leading_edge_border_left = edge!(LeadingEdgeBorderLeft, Some("thin"), Some("000000"));
    border.trailing_edge_border_right =
        edge!(TrailingEdgeBorderRight, Some("thin"), Some("000000"));
    border.top = edge!(TopBorder, Some("thin"), Some("000000"));
    border.bottom = edge!(BottomBorder, Some("thin"), Some("000000"));
    border
}

/// A `dxf` stating `font`, `fill` and `border`, each left out when `None`.
fn differential(font: Option<Font>, fill: Option<Fill>, border: Option<Border>) -> Formatting {
    let mut entry = Formatting::default();
    entry.font = font.map(Box::new);
    entry.fill = fill.map(Box::new);
    entry.border = border.map(Box::new);
    entry
}

/// The cell formats of a styles part whose `cellXfs` are a plain cell of Calibri 11 and a cell of
/// Calibri 11 with a solid fill of `4472C4` on `000000` and thin `000000` edges, and whose `dxfs`
/// are `differentials`.
fn cells(differentials: Vec<Formatting>) -> CellFormats {
    let mut fonts = Fonts::default();
    fonts.font = vec![calibri()];
    let mut fills = Fills::default();
    fills.fill = vec![
        pattern_fill(Some("none"), None, None),
        pattern_fill(Some("solid"), Some("4472C4"), Some("000000")),
    ];
    let mut borders = Borders::default();
    borders.border = vec![Border::default(), boxed()];
    let mut list = CellFormatList::default();
    list.format = vec![entry("0", "0", "0", "0"), entry("0", "1", "1", "0")];
    let mut dxfs = Formats::default();
    dxfs.formatting = differentials;
    let mut sheet = StyleSheet::default();
    sheet.fonts = Some(Box::new(fonts));
    sheet.fills = Some(Box::new(fills));
    sheet.borders = Some(Box::new(borders));
    sheet.cell_formats = Some(Box::new(list));
    sheet.formats = Some(Box::new(dxfs));
    CellFormats::new(Some(&sheet))
}

/// The look of cell format `index` of `formats` with `dxfs` entry `over` laid on it.
fn laid(formats: &CellFormats, index: u32, over: u32) -> CellLook<'_> {
    CellLook::of(&formats.format(index)).with(&formats.differential(over).unwrap())
}

#[test]
fn a_differential_font_over_a_cell_s_font_gives_its_bold_and_colour_and_the_cell_s_name_and_size() {
    let dxf = font_of(vec![
        FontContent::from(Bold::default()),
        font_color("9C0006"),
    ]);
    let formats = cells(vec![differential(Some(dxf), None, None)]);
    let look = laid(&formats, 0, 0);
    assert_eq!(look.font().bold, Some(true));
    assert_eq!(look.font().color, Some(&line_color("9C0006")));
    assert_eq!(look.font().name, Some("Calibri"));
    assert_eq!(look.font().size, Some("11"));
    assert_eq!(CellLook::of(&formats.format(0)).font().bold, None);
}

#[test]
fn a_background_colour_with_no_pattern_type_is_kept_as_stated_and_is_the_fill_colour() {
    let dxf = font_of(vec![
        FontContent::from(Bold::default()),
        font_color("9C0006"),
    ]);
    let fill = pattern_fill(None, None, Some("FFC7CE"));
    let formats = cells(vec![differential(Some(dxf), Some(fill), None)]);
    let look = laid(&formats, 0, 0);
    let stated = background("FFC7CE");
    assert_eq!(
        look.fill(),
        &FillProperties::Pattern(PatternProperties {
            background: Some(SheetColor::from(&stated)),
            foreground: None,
            pattern_type: Some(PatternTypeMember::None),
        })
    );
    assert_eq!(
        look.fill_colour().and_then(|color| color.rgb),
        Some([0xFF, 0xC7, 0xCE])
    );
    assert_eq!(look.font().bold, Some(true));
    assert_eq!(look.font().name, Some("Calibri"));
    assert_eq!(CellLook::of(&formats.format(0)).fill_colour(), None);
}

#[test]
fn a_background_colour_over_a_cell_with_no_fill_leaves_the_pattern_type_unstated() {
    let mut sheet = StyleSheet::default();
    let mut list = CellFormatList::default();
    list.format = vec![entry("0", "0", "0", "0")];
    sheet.cell_formats = Some(Box::new(list));
    let mut dxfs = Formats::default();
    dxfs.formatting = vec![differential(
        None,
        Some(pattern_fill(None, None, Some("FFC7CE"))),
        None,
    )];
    sheet.formats = Some(Box::new(dxfs));
    let formats = CellFormats::new(Some(&sheet));
    let look = laid(&formats, 0, 0);
    let stated = background("FFC7CE");
    assert_eq!(
        look.fill(),
        &FillProperties::Pattern(PatternProperties {
            background: Some(SheetColor::from(&stated)),
            foreground: None,
            pattern_type: None,
        })
    );
    assert_eq!(
        look.fill_colour().and_then(|color| color.rgb),
        Some([0xFF, 0xC7, 0xCE])
    );
}

#[test]
fn a_cell_s_solid_fill_gives_its_foreground_and_a_differential_s_its_background() {
    let both = pattern_fill(Some("solid"), Some("00FF00"), Some("FFC7CE"));
    let unnamed = pattern_fill(None, Some("00FF00"), Some("FFC7CE"));
    let fore_only = pattern_fill(Some("solid"), Some("00FF00"), None);
    let formats = cells(vec![
        differential(None, Some(both), None),
        differential(None, Some(unnamed), None),
        differential(None, Some(fore_only), None),
    ]);
    let colour = |look: &CellLook<'_>| look.fill_colour()?.rgb;
    assert_eq!(
        colour(&CellLook::of(&formats.format(1))),
        Some([0x44, 0x72, 0xC4])
    );
    assert_eq!(colour(&laid(&formats, 0, 0)), Some([0xFF, 0xC7, 0xCE]));
    assert_eq!(colour(&laid(&formats, 0, 1)), Some([0xFF, 0xC7, 0xCE]));
    assert_eq!(colour(&laid(&formats, 1, 1)), Some([0xFF, 0xC7, 0xCE]));
    assert_eq!(colour(&laid(&formats, 0, 2)), Some([0x00, 0xFF, 0x00]));
}

#[test]
fn a_differential_gradient_replaces_a_cell_s_solid_fill() {
    let mut stop = GradientStop::default();
    stop.position = Some(Box::from("0"));
    stop.data_bar_color = Box::new(line_color("FF0000"));
    let mut gradient = Gradient::default();
    gradient.degree = Some(Box::from("90"));
    gradient.stop = vec![stop];
    let mut fill = Fill::default();
    fill.content = Some(Box::new(FillContent::from(gradient.clone())));
    let formats = cells(vec![differential(None, Some(fill), None)]);
    let look = laid(&formats, 1, 0);
    assert_eq!(look.fill(), &FillProperties::Gradient(&gradient));
    assert_eq!(look.fill_colour(), None);
}

#[test]
fn a_differential_border_of_one_edge_replaces_that_edge_and_keeps_the_cell_s_others() {
    let mut dxf = Border::default();
    dxf.bottom = edge!(BottomBorder, Some("double"), Some("FF0000"));
    dxf.top = edge!(TopBorder, None::<&str>, None::<&str>);
    let formats = cells(vec![differential(None, None, Some(dxf))]);
    let own = CellLook::of(&formats.format(1));
    let look = laid(&formats, 1, 0);
    assert_eq!(look.border().left, own.border().left);
    assert_eq!(look.border().right, own.border().right);
    assert_eq!(look.border().top, own.border().top);
    assert_eq!(own.border().top.style, Some(BorderLineStylesMember::Thin));
    let red = line_color("FF0000");
    assert_eq!(
        look.border().bottom,
        LineProperties {
            color: Some(SheetColor::from(&red)),
            style: Some(BorderLineStylesMember::Double),
        }
    );
}

#[test]
fn an_edge_of_only_a_colour_recolours_the_edge_and_start_stands_for_a_left_that_states_nothing() {
    let mut dxf = Border::default();
    dxf.top = edge!(TopBorder, None::<&str>, Some("00B050"));
    dxf.leading_edge_border_left = edge!(LeadingEdgeBorderLeft, None::<&str>, None::<&str>);
    dxf.leading_edge_border_start = edge!(LeadingEdgeBorderStart, Some("medium"), None::<&str>);
    let formats = cells(vec![differential(None, None, Some(dxf))]);
    let look = laid(&formats, 1, 0);
    let green = line_color("00B050");
    assert_eq!(
        look.border().top,
        LineProperties {
            color: Some(SheetColor::from(&green)),
            style: Some(BorderLineStylesMember::Thin),
        }
    );
    assert_eq!(
        look.border().left,
        LineProperties {
            color: None,
            style: Some(BorderLineStylesMember::Medium),
        }
    );
}

#[test]
fn a_differential_s_vertical_line_is_its_inner_vertical_and_leaves_the_cell_s_edges() {
    let mut dxf = Border::default();
    dxf.vertical_inner = edge!(VerticalInnerBorder, Some("thin"), Some("00B050"));
    let formats = cells(vec![differential(None, None, Some(dxf))]);
    let own = CellLook::of(&formats.format(1));
    let look = laid(&formats, 1, 0);
    let green = line_color("00B050");
    assert_eq!(
        look.inner_vertical(),
        &LineProperties {
            color: Some(SheetColor::from(&green)),
            style: Some(BorderLineStylesMember::Thin),
        }
    );
    assert_eq!(look.inner_horizontal(), &LineProperties::default());
    assert_eq!(look.border(), own.border());
    assert_eq!(own.inner_vertical(), &LineProperties::default());
}

#[test]
fn a_differential_number_format_gives_its_code() {
    let mut dxf = Formatting::default();
    dxf.number_format = Some(Box::new(number_format("164", "0.00%")));
    let formats = cells(vec![dxf]);
    assert_eq!(
        formats.differential(0).unwrap().number_format,
        Some("0.00%")
    );
    assert_eq!(CellLook::of(&formats.format(0)).number_format(), "General");
    assert_eq!(laid(&formats, 0, 0).number_format(), "0.00%");
}

#[test]
fn two_differentials_laid_in_turn_give_the_second_s_property_where_both_state_one() {
    let first = font_of(vec![
        FontContent::from(Bold::default()),
        font_color("FF0000"),
    ]);
    let second = font_of(vec![font_color("0000FF")]);
    let formats = cells(vec![
        differential(Some(first), None, None),
        differential(Some(second), None, None),
    ]);
    let look = CellLook::of(&formats.format(0))
        .with(&formats.differential(0).unwrap())
        .with(&formats.differential(1).unwrap());
    assert_eq!(look.font().color, Some(&line_color("0000FF")));
    assert_eq!(look.font().bold, Some(true));
    assert_eq!(look.font().name, Some("Calibri"));
}

#[test]
fn a_differential_alignment_replaces_each_attribute_it_states() {
    let mut own = Alignment::default();
    own.wrap_text = Some(Box::from("1"));
    own.vertical = Some(VerticalAlignmentTypes::from("top".to_owned()));
    let mut cell = entry("0", "0", "0", "0");
    cell.alignment = Some(Box::new(own));
    let mut stated = Alignment::default();
    stated.horizontal = Some(HorizontalAlignmentType::from("center".to_owned()));
    stated.vertical = Some(VerticalAlignmentTypes::from("bottom".to_owned()));
    let mut dxf = Formatting::default();
    dxf.alignment = Some(Box::new(stated));
    let mut dxfs = Formats::default();
    dxfs.formatting = vec![dxf];
    let mut sheet = styles(vec![cell]);
    sheet.formats = Some(Box::new(dxfs));
    let formats = CellFormats::new(Some(&sheet));
    let look = laid(&formats, 0, 0);
    let expected = AlignmentProperties {
        horizontal: Some(HorizontalAlignmentTypeMember::Center),
        vertical: Some(VerticalAlignmentTypesMember::Bottom),
        wrap_text: Some(true),
        ..AlignmentProperties::default()
    };
    assert_eq!(look.alignment(), &expected);
}

#[test]
fn a_differential_built_from_one_dxf_gives_each_piece_it_states() {
    let mut alignment = Alignment::default();
    alignment.horizontal = Some(HorizontalAlignmentType::from("center".to_owned()));
    let font = font_of(vec![font_color("9C0006")]);
    let fill = pattern_fill(Some("solid"), Some("FFC7CE"), Some("FFC7CE"));
    let mut dxf = differential(Some(font.clone()), Some(fill.clone()), Some(boxed()));
    dxf.alignment = Some(Box::new(alignment.clone()));
    dxf.number_format = Some(Box::new(number_format("164", "0.00")));
    let built = Differential::of(&dxf);
    assert_eq!(built.alignment, Some(&alignment));
    assert_eq!(built.border, Some(&boxed()));
    assert_eq!(built.fill, Some(&fill));
    assert_eq!(built.font, Some(&font));
    assert_eq!(built.number_format, Some("0.00"));
    let bare = Formatting::default();
    let nothing = Differential::of(&bare);
    assert!(nothing.alignment.is_none() && nothing.border.is_none());
    assert!(nothing.fill.is_none() && nothing.font.is_none());
    assert_eq!(nothing.number_format, None);
}

#[test]
fn a_differential_past_the_end_of_dxfs_or_in_a_workbook_with_none_is_none() {
    let formats = cells(vec![Formatting::default(), Formatting::default()]);
    assert!(formats.differential(1).is_some());
    assert!(formats.differential(2).is_none());
    assert!(formats.differential(99).is_none());
    let none = CellFormats::new(Some(&styles(vec![entry("0", "0", "0", "0")])));
    assert!(none.differential(0).is_none());
    assert!(CellFormats::default().differential(0).is_none());
}

/// The cells of the pattern `member`, taken from the value a fill's `patternType` keeps.
fn cells_of(member: PatternTypeMember) -> [u8; 8] {
    pattern_cells(PatternType::from(member).value().unwrap()).unwrap()
}

/// How many of the 64 cells of `member` are in the pattern's own colour.
fn set_cells(member: PatternTypeMember) -> u32 {
    cells_of(member).iter().map(|row| row.count_ones()).sum()
}

#[test]
fn every_pattern_of_a_cell_fill_has_its_cells() {
    for member in EVERY_PATTERN {
        assert!(pattern_cells(member).is_some(), "{member}");
    }
}

#[test]
fn none_solid_and_a_value_that_is_no_member_have_no_cells() {
    assert_eq!(pattern_cells(PatternTypeMember::None), None);
    assert_eq!(pattern_cells(PatternTypeMember::Solid), None);
    let unknown = PatternType::from("zigzag".to_owned());
    assert_eq!(unknown.value().ok().and_then(pattern_cells), None);
}

#[test]
fn the_horizontal_patterns_are_whole_rows_and_the_vertical_ones_whole_columns() {
    assert_eq!(
        cells_of(PatternTypeMember::DarkHorizontal),
        [0xFF, 0xFF, 0, 0, 0xFF, 0xFF, 0, 0]
    );
    assert_eq!(
        cells_of(PatternTypeMember::LightHorizontal),
        [0xFF, 0, 0, 0, 0xFF, 0, 0, 0]
    );
    assert_eq!(cells_of(PatternTypeMember::DarkVertical), [0b0011_0011; 8]);
    assert_eq!(cells_of(PatternTypeMember::LightVertical), [0b0010_0010; 8]);
}

#[test]
fn each_up_pattern_is_its_down_one_mirrored_left_to_right() {
    for (up, down) in [
        (PatternTypeMember::DarkUp, PatternTypeMember::DarkDown),
        (PatternTypeMember::LightUp, PatternTypeMember::LightDown),
    ] {
        assert_eq!(cells_of(up), cells_of(down).map(u8::reverse_bits), "{up}");
    }
}

#[test]
fn each_light_pattern_has_fewer_set_cells_than_its_dark_one() {
    for (light, dark) in [
        (PatternTypeMember::LightDown, PatternTypeMember::DarkDown),
        (PatternTypeMember::LightGray, PatternTypeMember::DarkGray),
        (PatternTypeMember::LightGrid, PatternTypeMember::DarkGrid),
        (
            PatternTypeMember::LightHorizontal,
            PatternTypeMember::DarkHorizontal,
        ),
        (
            PatternTypeMember::LightTrellis,
            PatternTypeMember::DarkTrellis,
        ),
        (PatternTypeMember::LightUp, PatternTypeMember::DarkUp),
        (
            PatternTypeMember::LightVertical,
            PatternTypeMember::DarkVertical,
        ),
    ] {
        assert!(set_cells(light) < set_cells(dark), "{light}");
    }
}

#[test]
fn the_grey_patterns_have_the_shares_their_names_give() {
    // 12.5 and 6.25 percent of 64 cells, and the greys in the order of their names.
    assert_eq!(set_cells(PatternTypeMember::Gray125), 8);
    assert_eq!(set_cells(PatternTypeMember::Gray0625), 4);
    assert_eq!(set_cells(PatternTypeMember::DarkGray), 48);
    assert_eq!(set_cells(PatternTypeMember::MediumGray), 32);
    assert_eq!(set_cells(PatternTypeMember::LightGray), 16);
}

/// A line of `style` and `color`.
fn line(
    style: Option<BorderLineStylesMember>,
    color: Option<SheetColor<'_>>,
) -> LineProperties<'_> {
    LineProperties { color, style }
}

/// The look of the cell format 1 of [`cells`], with a border, a fill and a font.
fn own_look(formats: &CellFormats) -> CellLook<'_> {
    CellLook::of(&formats.format(1))
}

#[test]
fn with_alignment_replaces_the_alignment_and_leaves_the_others() {
    let formats = cells(vec![]);
    let own = own_look(&formats);
    let alignment = AlignmentProperties {
        wrap_text: Some(true),
        ..AlignmentProperties::default()
    };
    let look = own.clone().with_alignment(alignment);
    assert_eq!(look.alignment(), &alignment);
    assert_eq!(look.border(), own.border());
    assert_eq!(look.fill(), own.fill());
    assert_eq!(look.font(), own.font());
    assert_eq!(look.number_format(), own.number_format());
}

#[test]
fn with_border_replaces_the_border_and_leaves_the_others() {
    let formats = cells(vec![]);
    let own = own_look(&formats);
    let border = BorderProperties {
        top: LineProperties {
            color: None,
            style: Some(BorderLineStylesMember::Double),
        },
        ..BorderProperties::default()
    };
    let look = own.clone().with_border(border);
    assert_eq!(look.border(), &border);
    assert_ne!(look.border(), own.border());
    assert_eq!(look.alignment(), own.alignment());
    assert_eq!(look.inner_vertical(), own.inner_vertical());
    assert_eq!(look.fill(), own.fill());
    assert_eq!(look.font(), own.font());
}

#[test]
fn with_fill_replaces_the_fill_and_leaves_the_others() {
    let formats = cells(vec![]);
    let own = own_look(&formats);
    let fill = FillProperties::Pattern(PatternProperties {
        pattern_type: Some(PatternTypeMember::Gray125),
        ..PatternProperties::default()
    });
    let look = own.clone().with_fill(fill);
    assert_eq!(look.fill(), &fill);
    assert_ne!(look.fill(), own.fill());
    assert_eq!(look.border(), own.border());
    assert_eq!(look.font(), own.font());
    assert_eq!(look.alignment(), own.alignment());
}

#[test]
fn with_font_replaces_the_font_and_leaves_the_others() {
    let formats = cells(vec![]);
    let own = own_look(&formats);
    let font = FontProperties {
        bold: Some(true),
        ..FontProperties::default()
    };
    let look = own.clone().with_font(font);
    assert_eq!(look.font(), &font);
    assert_ne!(look.font(), own.font());
    assert_eq!(look.fill(), own.fill());
    assert_eq!(look.border(), own.border());
    assert_eq!(look.number_format(), own.number_format());
}

#[test]
fn with_number_format_replaces_the_code_and_leaves_the_others() {
    let formats = cells(vec![]);
    let own = own_look(&formats);
    let look = own.clone().with_number_format("0.00");
    assert_eq!(look.number_format(), "0.00");
    assert_ne!(own.number_format(), "0.00");
    assert_eq!(look.font(), own.font());
    assert_eq!(look.alignment(), own.alignment());
    assert_eq!(look.fill(), own.fill());
}

#[test]
fn a_set_fill_with_only_a_background_colour_gives_that_colour() {
    let formats = cells(vec![]);
    let stated = background("FF0000");
    let colour = SheetColor::from(&stated);
    let fill = FillProperties::Pattern(PatternProperties {
        background: Some(colour),
        ..PatternProperties::default()
    });
    let look = CellLook::of(&formats.format(0)).with_fill(fill);
    assert_eq!(look.fill_colour(), Some(colour));
}

#[test]
fn a_set_fill_with_a_background_colour_and_a_pattern_type_gives_no_one_colour() {
    let formats = cells(vec![]);
    let stated = background("FF0000");
    let fill = FillProperties::Pattern(PatternProperties {
        background: Some(SheetColor::from(&stated)),
        pattern_type: Some(PatternTypeMember::Gray125),
        ..PatternProperties::default()
    });
    let look = CellLook::of(&formats.format(0)).with_fill(fill);
    assert_eq!(look.fill_colour(), None);
}

#[test]
fn a_line_with_a_style_laid_on_another_is_that_line() {
    let stated = line_color("FF0000");
    let lower_colour = line_color("00B050");
    let upper = line(
        Some(BorderLineStylesMember::Thin),
        Some(SheetColor::from(&stated)),
    );
    let lower = line(
        Some(BorderLineStylesMember::Double),
        Some(SheetColor::from(&lower_colour)),
    );
    assert_eq!(upper.over(lower), upper);
    let styled_only = line(Some(BorderLineStylesMember::Thin), None);
    assert_eq!(styled_only.over(lower), styled_only);
}

#[test]
fn a_line_with_only_a_colour_laid_on_another_is_its_colour_on_the_lower_style() {
    let stated = line_color("FF0000");
    let lower_colour = line_color("00B050");
    let colour = SheetColor::from(&stated);
    let upper = line(None, Some(colour));
    let lower = line(
        Some(BorderLineStylesMember::Double),
        Some(SheetColor::from(&lower_colour)),
    );
    assert_eq!(
        upper.over(lower),
        line(Some(BorderLineStylesMember::Double), Some(colour))
    );
    assert_eq!(LineProperties::default().over(lower), lower);
}

#[test]
fn an_alignment_laid_on_another_takes_each_stated_value_and_the_lower_one_for_the_rest() {
    let upper = AlignmentProperties {
        indent: Some(2),
        wrap_text: Some(false),
        ..AlignmentProperties::default()
    };
    let lower = AlignmentProperties {
        indent: Some(1),
        shrink_to_fit: Some(true),
        wrap_text: Some(true),
        ..AlignmentProperties::default()
    };
    assert_eq!(
        upper.over(lower),
        AlignmentProperties {
            indent: Some(2),
            shrink_to_fit: Some(true),
            wrap_text: Some(false),
            ..AlignmentProperties::default()
        }
    );
}

#[test]
fn a_border_laid_on_another_lays_each_line_and_takes_each_stated_flag() {
    let stated = line_color("FF0000");
    let colour = SheetColor::from(&stated);
    let upper = BorderProperties {
        diagonal_up: Some(true),
        left: line(Some(BorderLineStylesMember::Thin), None),
        top: line(None, Some(colour)),
        ..BorderProperties::default()
    };
    let lower = BorderProperties {
        diagonal_down: Some(true),
        diagonal_up: Some(false),
        left: line(Some(BorderLineStylesMember::Double), None),
        top: line(Some(BorderLineStylesMember::Medium), None),
        ..BorderProperties::default()
    };
    assert_eq!(
        upper.over(lower),
        BorderProperties {
            diagonal_down: Some(true),
            diagonal_up: Some(true),
            left: line(Some(BorderLineStylesMember::Thin), None),
            top: line(Some(BorderLineStylesMember::Medium), Some(colour)),
            ..BorderProperties::default()
        }
    );
}
