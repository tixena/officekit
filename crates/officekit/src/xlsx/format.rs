//! The format in force for a cell of a worksheet.
//!
//! The cell format its index names, with the font, the fill, the border and the number format
//! that entry names (ECMA-376 Part 1, sections 18.3.1.4, 18.3.1.13, 18.3.1.73, 18.8.45 and 18.8.30),
//! that format as one look a differential format is laid over (sections 18.8.14 and 18.8.15), and
//! the cells of a cell fill's pattern (section 18.18.55).
//!
//! ```
//! use officekit::parts::kinds::SpreadsheetKind;
//! use officekit::xlsx::Xlsx;
//! use officekit::xlsx::format::{CellFormats, FontProperties};
//! use officekit_markup::spreadsheet::{Bold, Cell, Row, RunProperties, RunPropertiesContent};
//!
//! # fn main() -> Result<(), Box<dyn core::error::Error>> {
//! let xlsx = Xlsx::new(SpreadsheetKind::Workbook)?;
//! let formats = xlsx.cell_formats()?;
//! let mut cell = Cell::default();
//! cell.s = Some("0".into());
//! let format = formats.format(CellFormats::index(&[], &Row::default(), Some(&cell), 1));
//! assert_eq!(format.number_format, "General");
//! let font = format.font.or(formats.normal_font()).map(FontProperties::from).unwrap_or_default();
//! let mut run = RunProperties::default();
//! run.content.push(RunPropertiesContent::from(Bold::default()));
//! assert_eq!(FontProperties::from(&run).over(&font).bold, Some(true));
//! # Ok(())
//! # }
//! ```

mod builtin;
mod patterns;
#[cfg(test)]
mod tests;

use officekit_markup::common_simple_types::VerticalPositioningLocationMember;
use officekit_markup::spreadsheet::{
    Alignment, Border, BorderLineStylesMember, Cell, ColumnInformation, ColumnWidthFormatting,
    DataBarColor, Fill, FillContent, Font, FontContent, FontSchemeStylesMember, Formatting,
    Gradient, HorizontalAlignmentTypeMember, Pattern, PatternTypeMember, Row, RunProperties,
    RunPropertiesContent, StyleSheet, TextRotationMember, UnderlineTypesMember,
    VerticalAlignmentTypesMember,
};
use officekit_xml::values::parse::boolean;

use crate::xlsx::color::SheetColor;
use builtin::BUILTIN_FORMATS;
use patterns::CELL_PATTERNS;

/// The line the edge element `$edge`, an `Option<Box<_>>` of a border, states; nothing when the
/// border has no such element.
macro_rules! edge {
    ($edge:expr) => {
        $edge
            .as_deref()
            .map_or_else(LineProperties::default, |found| LineProperties {
                color: found.data_bar_color.as_deref().map(SheetColor::from),
                style: found.style.as_ref().and_then(|value| value.value().ok()),
            })
    };
}

/// The properties `$members` state, each a variant of `$content`; `$family` and `$name` are the
/// variants that hold the family and the name. A member written twice takes the last.
macro_rules! font_properties {
    ($members:expr, $content:ident, $family:ident, $name:ident) => {{
        let mut properties = FontProperties::default();
        for member in $members {
            match member {
                $content::Bold(node) => properties.bold = toggle(node.val.as_deref()),
                $content::CharacterSet(node) => properties.character_set = node.val.as_deref(),
                $content::Condense(node) => properties.condense = toggle(node.val.as_deref()),
                $content::DataBarColor(node) => properties.color = Some(node),
                $content::Extend(node) => properties.extend = toggle(node.val.as_deref()),
                $content::$family(node) => {
                    properties.family = node.val.as_ref().map(AsRef::<str>::as_ref);
                }
                $content::$name(node) => properties.name = node.val.as_deref(),
                $content::FontSize(node) => properties.size = node.val.as_deref(),
                $content::Italic(node) => properties.italic = toggle(node.val.as_deref()),
                $content::Outline(node) => properties.outline = toggle(node.val.as_deref()),
                $content::Scheme(node) => {
                    properties.scheme = node.val.as_ref().and_then(|value| value.value().ok());
                }
                $content::Shadow(node) => properties.shadow = toggle(node.val.as_deref()),
                $content::StrikeThrough(node) => properties.strike = toggle(node.val.as_deref()),
                $content::Underline(node) => {
                    properties.underline = node
                        .val
                        .as_ref()
                        .map_or(Some(UnderlineTypesMember::Single), |value| {
                            value.value().ok()
                        });
                }
                $content::VerticalAlignment(node) => {
                    properties.vertical_alignment =
                        node.val.as_ref().and_then(|value| value.value().ok());
                }
                $content::Other(_) | _ => {}
            }
        }
        properties
    }};
}

/// The code of the general number format, built-in id 0 (section 18.8.30).
const GENERAL: &str = "General";

/// What an `alignment` states (section 18.8.1). Each value is `None` when it does not state it, or
/// states no value of its type.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct AlignmentProperties {
    /// `horizontal`.
    pub horizontal: Option<HorizontalAlignmentTypeMember>,
    /// `indent`.
    pub indent: Option<u32>,
    /// `justifyLastLine`.
    pub justify_last_line: Option<bool>,
    /// `readingOrder`.
    pub reading_order: Option<u32>,
    /// `relativeIndent`.
    pub relative_indent: Option<i32>,
    /// `shrinkToFit`.
    pub shrink_to_fit: Option<bool>,
    /// `textRotation`'s number, as the file writes it.
    pub text_rotation: Option<i64>,
    /// `vertical`.
    pub vertical: Option<VerticalAlignmentTypesMember>,
    /// `wrapText`.
    pub wrap_text: Option<bool>,
}

impl AlignmentProperties {
    /// What `alignment` states.
    fn of(alignment: &Alignment) -> Self {
        Self {
            horizontal: alignment
                .horizontal
                .as_ref()
                .and_then(|value| value.value().ok()),
            indent: number(alignment.indent.as_deref()),
            justify_last_line: alignment.justify_last_line.as_deref().and_then(boolean),
            reading_order: number(alignment.reading_order.as_deref()),
            relative_indent: alignment
                .relative_indent
                .as_deref()
                .and_then(|text| text.parse().ok()),
            shrink_to_fit: alignment.shrink_to_fit.as_deref().and_then(boolean),
            text_rotation: alignment.text_rotation.as_ref().and_then(|value| {
                match value.value().ok()? {
                    TextRotationMember::Member1(degrees) | TextRotationMember::Member2(degrees) => {
                        Some(degrees)
                    }
                    _ => None,
                }
            }),
            vertical: alignment
                .vertical
                .as_ref()
                .and_then(|value| value.value().ok()),
            wrap_text: alignment.wrap_text.as_deref().and_then(boolean),
        }
    }

    /// Each value of `self` that is stated, and `lower`'s for the others.
    #[must_use = "this only returns the value"]
    pub fn over(self, lower: Self) -> Self {
        Self {
            horizontal: self.horizontal.or(lower.horizontal),
            indent: self.indent.or(lower.indent),
            justify_last_line: self.justify_last_line.or(lower.justify_last_line),
            reading_order: self.reading_order.or(lower.reading_order),
            relative_indent: self.relative_indent.or(lower.relative_indent),
            shrink_to_fit: self.shrink_to_fit.or(lower.shrink_to_fit),
            text_rotation: self.text_rotation.or(lower.text_rotation),
            vertical: self.vertical.or(lower.vertical),
            wrap_text: self.wrap_text.or(lower.wrap_text),
        }
    }
}

/// The lines of a border (section 18.8.4): its four edges and its diagonal, each a style and a
/// colour, and whether the diagonal runs up and down. Each value is `None` when it is not stated.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct BorderProperties<'styles> {
    /// `bottom`.
    pub bottom: LineProperties<'styles>,
    /// `diagonal`, the line of both diagonals.
    pub diagonal: LineProperties<'styles>,
    /// `diagonalDown`: whether the diagonal runs from the top left corner to the bottom right.
    pub diagonal_down: Option<bool>,
    /// `diagonalUp`: whether the diagonal runs from the bottom left corner to the top right.
    pub diagonal_up: Option<bool>,
    /// `left`, or `start` when `left` states nothing.
    pub left: LineProperties<'styles>,
    /// `right`, or `end` when `right` states nothing.
    pub right: LineProperties<'styles>,
    /// `top`.
    pub top: LineProperties<'styles>,
}

impl BorderProperties<'_> {
    /// Each line of `self` laid on `lower`'s ([`LineProperties::over`]), and each flag of `self`
    /// that is stated, and `lower`'s for the others.
    #[must_use = "this only returns the value"]
    pub fn over(self, lower: Self) -> Self {
        Self {
            bottom: self.bottom.over(lower.bottom),
            diagonal: self.diagonal.over(lower.diagonal),
            diagonal_down: self.diagonal_down.or(lower.diagonal_down),
            diagonal_up: self.diagonal_up.or(lower.diagonal_up),
            left: self.left.over(lower.left),
            right: self.right.over(lower.right),
            top: self.top.over(lower.top),
        }
    }
}

/// What one cell format names, each piece `None` when the styles part has no such entry.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct CellFormat<'styles> {
    /// The entry's own `alignment`.
    pub alignment: Option<&'styles Alignment>,
    /// The border its `borderId` names.
    pub border: Option<&'styles Border>,
    /// The fill its `fillId` names.
    pub fill: Option<&'styles Fill>,
    /// The font its `fontId` names.
    pub font: Option<&'styles Font>,
    /// The code of its number format: the workbook's own, a built-in id's, or `General`.
    pub number_format: &'styles str,
}

/// The cell formats of a workbook's styles part (section 18.8.10), ready to answer for an index.
#[derive(Clone, Debug, Default)]
pub struct CellFormats {
    styles: Option<StyleSheet>,
}

impl CellFormats {
    /// The entry of `dxfs` at `index`, counted from 0 (sections 18.8.14 and 18.8.15); `None` past
    /// the end and for a workbook with no `dxfs`.
    #[must_use = "this only returns the value"]
    pub fn differential(&self, index: u32) -> Option<Differential<'_>> {
        let list = &self.styles.as_ref()?.formats.as_deref()?.formatting;
        Some(Differential::of(at(list, Some(i64::from(index)))?))
    }

    /// The entry of `cellXfs` at `index`, with the font, fill and border its ids name in `fonts`,
    /// `fills` and `borders` (section 18.8.45); its `apply` attributes and `xfId` are not read.
    #[must_use = "this only returns the value"]
    pub fn format(&self, index: u32) -> CellFormat<'_> {
        let Some((styles, entry)) = self.styles.as_ref().and_then(|styles| {
            let list = &styles.cell_formats.as_deref()?.format;
            Some((styles, at(list, Some(i64::from(index)))?))
        }) else {
            return CellFormat {
                alignment: None,
                border: None,
                fill: None,
                font: None,
                number_format: GENERAL,
            };
        };
        CellFormat {
            alignment: entry.alignment.as_deref(),
            border: styles
                .borders
                .as_deref()
                .and_then(|list| at(&list.border, entry.border_id.as_ref()?.value().ok())),
            fill: styles
                .fills
                .as_deref()
                .and_then(|list| at(&list.fill, entry.fill_id.as_ref()?.value().ok())),
            font: styles
                .fonts
                .as_deref()
                .and_then(|list| at(&list.font, entry.font_id.as_ref()?.value().ok())),
            number_format: entry
                .num_fmt_id
                .as_ref()
                .and_then(|id| self.number_format(id.value().ok()?))
                .unwrap_or(GENERAL),
        }
    }

    /// The cell formats of the styles part's root `styles`, taken as it is.
    pub(super) const fn from_styles(styles: Option<StyleSheet>) -> Self {
        Self { styles }
    }

    /// The index of the cell format in force for a cell (sections 18.3.1.4, 18.3.1.73 and
    /// 18.3.1.13): the cell's `s`, `0` when it states none; with no cell node, the row's `s` when
    /// the row states `customFormat`, else the `style` of the `col` holding `column`, else `0`.
    ///
    /// `column` is counted from 1.
    #[must_use = "this only returns the value"]
    pub fn index(
        columns: &[ColumnInformation],
        row: &Row,
        cell: Option<&Cell>,
        column: u32,
    ) -> u32 {
        if let Some(node) = cell {
            return number(node.s.as_deref()).unwrap_or(0);
        }
        if row.custom_format.as_deref().and_then(boolean) == Some(true) {
            return number(row.s.as_deref()).unwrap_or(0);
        }
        columns
            .iter()
            .flat_map(|information| &information.column_width_formatting)
            .find(|entry| holds(entry, column))
            .and_then(|entry| number(entry.style.as_deref()))
            .unwrap_or(0)
    }

    /// The cell formats of `styles`, the styles part's root; `None` for a workbook with none.
    #[must_use = "this only builds the value"]
    pub fn new(styles: Option<&StyleSheet>) -> Self {
        Self {
            styles: styles.cloned(),
        }
    }

    /// The font of the cell style Normal: the font of the `cellStyleXfs` entry that the
    /// `cellStyle` with `builtinId="0"` names (section 18.8.7), else the first font of `fonts`.
    #[must_use = "this only returns the value"]
    pub fn normal_font(&self) -> Option<&Font> {
        let styles = self.styles.as_ref()?;
        let fonts = &styles.fonts.as_deref()?.font;
        let normal = styles.cell_styles.as_deref().and_then(|list| {
            list.cell_style
                .iter()
                .find(|style| number(style.builtin_id.as_deref()) == Some(0))
        });
        normal
            .and_then(|style| {
                let records = &styles.formatting_records.as_deref()?.format;
                let entry = at(records, style.xf_id.as_ref()?.value().ok())?;
                at(fonts, entry.font_id.as_ref()?.value().ok())
            })
            .or_else(|| fonts.first())
    }

    /// The code of number format `id`: the `formatCode` of the workbook's `numFmt` with that id,
    /// else the code section 18.8.30 gives a built-in id.
    fn number_format(&self, id: i64) -> Option<&str> {
        let own = self
            .styles
            .as_ref()
            .and_then(|sheet| sheet.number_formats.as_deref())
            .and_then(|list| {
                list.number_format.iter().find(|format| {
                    format
                        .num_fmt_id
                        .as_ref()
                        .and_then(|stated| stated.value().ok())
                        == Some(id)
                })
            })
            .and_then(|format| format.format_code.as_deref());
        own.or_else(|| builtin_code(u32::try_from(id).ok()?))
    }

    /// The styles part's root these formats answer from; `None` for a workbook with none.
    pub(super) const fn style_sheet(&self) -> Option<&StyleSheet> {
        self.styles.as_ref()
    }
}

/// A cell's format resolved to properties, piece by piece, that differential formats are laid over
/// ([`CellLook::with`]). Colours stay as the file states them; [`color`](super::color::color)
/// resolves them.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct CellLook<'styles> {
    alignment: AlignmentProperties,
    /// Whether a differential format stated the fill's background colour.
    background_laid: bool,
    border: BorderProperties<'styles>,
    fill: FillProperties<'styles>,
    font: FontProperties<'styles>,
    inner_horizontal: LineProperties<'styles>,
    inner_vertical: LineProperties<'styles>,
    number_format: &'styles str,
    /// Whether a differential format stated the fill's pattern type.
    pattern_laid: bool,
}

impl<'styles> CellLook<'styles> {
    /// The alignment's attributes.
    #[must_use = "this only returns the value"]
    pub const fn alignment(&self) -> &AlignmentProperties {
        &self.alignment
    }

    /// The border's edges, its diagonal and the diagonal's flags.
    #[must_use = "this only returns the value"]
    pub const fn border(&self) -> &BorderProperties<'styles> {
        &self.border
    }

    /// The fill: a pattern's type and its two colours, or a gradient.
    #[must_use = "this only returns the value"]
    pub const fn fill(&self) -> &FillProperties<'styles> {
        &self.fill
    }

    /// The one colour a drawer fills the cell with when the fill is one colour; `None` for a
    /// gradient, for a pattern of two colours and for no fill.
    ///
    /// Section 18.8.32 says of `patternType` "Default is none, when missing", and of the colours
    /// "For solid cell fills (no pattern), fgColor is used. For cell fills with patterns specified,
    /// then the cell fill color is specified by the bgColor element". A `solid` fill gives its
    /// foreground. A differential format's fill gives its background colour when the pattern type
    /// in force is `solid` or no differential format states one: spreadsheet programs write a
    /// conditional format's plain fill as a `bgColor` with no `patternType`. That second case is
    /// officekit's reading, measured against another engine, which fills both forms in the
    /// background colour.
    #[must_use = "this only returns the value"]
    pub fn fill_colour(&self) -> Option<SheetColor<'styles>> {
        let FillProperties::Pattern(pattern) = self.fill else {
            return None;
        };
        let solid = pattern.pattern_type == Some(PatternTypeMember::Solid);
        if self.background_laid && (solid || !self.pattern_laid) {
            return pattern.background;
        }
        pattern.foreground.filter(|_| solid)
    }

    /// The font's properties.
    #[must_use = "this only returns the value"]
    pub const fn font(&self) -> &FontProperties<'styles> {
        &self.font
    }

    /// The line between two cells one above the other of a range: a border's `horizontal`.
    #[must_use = "this only returns the value"]
    pub const fn inner_horizontal(&self) -> &LineProperties<'styles> {
        &self.inner_horizontal
    }

    /// The line between two cells side by side of a range: a border's `vertical`.
    #[must_use = "this only returns the value"]
    pub const fn inner_vertical(&self) -> &LineProperties<'styles> {
        &self.inner_vertical
    }

    /// The number format's code.
    #[must_use = "this only returns the value"]
    pub const fn number_format(&self) -> &'styles str {
        self.number_format
    }

    /// The look of the cell format `format`: what its font, fill, border and alignment state, and
    /// its number format's code.
    #[must_use = "this only builds the value"]
    pub fn of(format: &CellFormat<'styles>) -> Self {
        let (border, inner_horizontal, inner_vertical) = format.border.map_or_default(lines);
        Self {
            alignment: format.alignment.map_or_default(AlignmentProperties::of),
            background_laid: false,
            border,
            fill: format.fill.and_then(fill_of).unwrap_or_default(),
            font: format.font.map_or_default(FontProperties::from),
            inner_horizontal,
            inner_vertical,
            number_format: format.number_format,
            pattern_laid: false,
        }
    }

    /// This look with `over` laid on it (ECMA-376 Part 1, section 18.8.15): each property `over`
    /// states in its place. Section 18.8.15 applies a differential format "on top of or in
    /// addition to any formatting already present" and goes no further; officekit reads it piece
    /// by piece:
    ///
    /// - **Font**: each property `over`'s font states replaces that property
    ///   ([`FontProperties::over`]).
    /// - **Number format**: `over`'s code replaces the look's.
    /// - **Alignment**: each attribute `over`'s `alignment` states replaces that attribute.
    /// - **Border**: an edge element of `over`'s border that states a style replaces that edge,
    ///   with its colour; one that states only a colour replaces the edge's colour; one with no
    ///   style and no colour states nothing. Its `vertical` and `horizontal`, the lines between
    ///   the cells of a range, are laid alike and kept for [`Self::inner_vertical`] and
    ///   [`Self::inner_horizontal`]. A `diagonalUp` or `diagonalDown` it states replaces the
    ///   look's.
    /// - **Fill**: a `gradientFill` replaces the whole fill. A `patternFill` replaces the pattern
    ///   type when it states one, and each colour it states.
    ///
    /// Formats laid in turn, `look.with(&first).with(&second)`, give the second's property where
    /// both state one.
    #[must_use = "this only returns the value"]
    pub fn with(&self, over: &Differential<'styles>) -> Self {
        let mut look = self.clone();
        if let Some(alignment) = over.alignment {
            look.alignment = AlignmentProperties::of(alignment).over(self.alignment);
        }
        if let Some(border) = over.border {
            let (stated, horizontal, vertical) = lines(border);
            look.border = stated.over(self.border);
            look.inner_horizontal = horizontal.over(self.inner_horizontal);
            look.inner_vertical = vertical.over(self.inner_vertical);
        }
        if let Some(font) = over.font {
            look.font = FontProperties::from(font).over(&self.font);
        }
        if let Some(code) = over.number_format {
            look.number_format = code;
        }
        match over.fill.and_then(fill_of) {
            Some(FillProperties::Gradient(gradient)) => {
                look.fill = FillProperties::Gradient(gradient);
                look.background_laid = false;
                look.pattern_laid = false;
            }
            Some(FillProperties::Pattern(stated)) if stated != PatternProperties::default() => {
                let (lower, background_laid, pattern_laid) = match self.fill {
                    FillProperties::Pattern(own) => (own, self.background_laid, self.pattern_laid),
                    FillProperties::Gradient(_) => (PatternProperties::default(), false, false),
                };
                look.fill = FillProperties::Pattern(PatternProperties {
                    background: stated.background.or(lower.background),
                    foreground: stated.foreground.or(lower.foreground),
                    pattern_type: stated.pattern_type.or(lower.pattern_type),
                });
                look.background_laid = stated.background.is_some() || background_laid;
                look.pattern_laid = stated.pattern_type.is_some() || pattern_laid;
            }
            Some(FillProperties::Pattern(_)) | None => {}
        }
        look
    }

    /// This look with its alignment replaced by `alignment`.
    #[must_use = "this only returns the value"]
    pub const fn with_alignment(mut self, alignment: AlignmentProperties) -> Self {
        self.alignment = alignment;
        self
    }

    /// This look with its border replaced by `border`. The lines between the cells of a range
    /// ([`Self::inner_horizontal`], [`Self::inner_vertical`]) stay.
    #[must_use = "this only returns the value"]
    pub const fn with_border(mut self, border: BorderProperties<'styles>) -> Self {
        self.border = border;
        self
    }

    /// This look with its fill replaced by `fill`, read as [`Self::with`] reads a differential
    /// format's: a pattern's background colour and pattern type count as stated when `fill` has
    /// them, and a gradient states neither.
    #[must_use = "this only returns the value"]
    pub const fn with_fill(mut self, fill: FillProperties<'styles>) -> Self {
        (self.background_laid, self.pattern_laid) = match fill {
            FillProperties::Pattern(pattern) => {
                (pattern.background.is_some(), pattern.pattern_type.is_some())
            }
            FillProperties::Gradient(_) => (false, false),
        };
        self.fill = fill;
        self
    }

    /// This look with its font replaced by `font`.
    #[must_use = "this only returns the value"]
    pub const fn with_font(mut self, font: FontProperties<'styles>) -> Self {
        self.font = font;
        self
    }

    /// This look with its number format's code replaced by `code`.
    #[must_use = "this only returns the value"]
    pub const fn with_number_format(mut self, code: &'styles str) -> Self {
        self.number_format = code;
        self
    }
}

/// What one differential format (`dxf`) states, each piece `None` when it states none.
///
/// Sections 18.8.14 and 18.8.15. Its schema type is `CT_Dxf`: `font`, `numFmt`, `fill`,
/// `alignment`, `border` and `protection`, in that order; `protection` is not given, as it draws
/// nothing.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct Differential<'styles> {
    /// Its `alignment`.
    pub alignment: Option<&'styles Alignment>,
    /// Its `border`.
    pub border: Option<&'styles Border>,
    /// Its `fill`.
    pub fill: Option<&'styles Fill>,
    /// Its `font`.
    pub font: Option<&'styles Font>,
    /// The `formatCode` of its `numFmt`.
    pub number_format: Option<&'styles str>,
}

impl<'styles> Differential<'styles> {
    /// What the dxf `entry` states: an entry of the styles part's `dxfs` or the `x14:dxf` of a
    /// newer conditional format rule alike (section 18.8.14).
    #[must_use = "this only returns the value"]
    pub fn of(entry: &'styles Formatting) -> Self {
        Self {
            alignment: entry.alignment.as_deref(),
            border: entry.border.as_deref(),
            fill: entry.fill.as_deref(),
            font: entry.font.as_deref(),
            number_format: entry
                .number_format
                .as_deref()
                .and_then(|format| format.format_code.as_deref()),
        }
    }
}

/// What a fill states (section 18.8.20): a pattern's type and its two colours, or a gradient.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum FillProperties<'styles> {
    /// A `gradientFill`, as the file states it.
    Gradient(&'styles Gradient),
    /// A `patternFill`'s type and colours; each `None` with no fill.
    Pattern(PatternProperties<'styles>),
}

impl Default for FillProperties<'_> {
    fn default() -> Self {
        Self::Pattern(PatternProperties::default())
    }
}

/// What a font states, from a font of the styles part or from a run of a string (sections 18.8.22
/// and 18.4.7). Each value is `None` when the font does not state it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct FontProperties<'font> {
    /// `b`.
    pub bold: Option<bool>,
    /// `charset`'s value.
    pub character_set: Option<&'font str>,
    /// `color`.
    pub color: Option<&'font DataBarColor>,
    /// `condense`.
    pub condense: Option<bool>,
    /// `extend`.
    pub extend: Option<bool>,
    /// `family`'s value.
    pub family: Option<&'font str>,
    /// `i`.
    pub italic: Option<bool>,
    /// `name`'s value in a font, `rFont`'s in a run.
    pub name: Option<&'font str>,
    /// `outline`.
    pub outline: Option<bool>,
    /// `scheme`'s value.
    pub scheme: Option<FontSchemeStylesMember>,
    /// `shadow`.
    pub shadow: Option<bool>,
    /// `sz`'s value: a decimal number of points, as the file writes it.
    pub size: Option<&'font str>,
    /// `strike`.
    pub strike: Option<bool>,
    /// `u`'s value; `single` when it states none.
    pub underline: Option<UnderlineTypesMember>,
    /// `vertAlign`'s value.
    pub vertical_alignment: Option<VerticalPositioningLocationMember>,
}

impl FontProperties<'_> {
    /// Each value of `self` that is stated, and `lower`'s for the others.
    #[must_use = "this only returns the value"]
    pub fn over(&self, lower: &Self) -> Self {
        Self {
            bold: self.bold.or(lower.bold),
            character_set: self.character_set.or(lower.character_set),
            color: self.color.or(lower.color),
            condense: self.condense.or(lower.condense),
            extend: self.extend.or(lower.extend),
            family: self.family.or(lower.family),
            italic: self.italic.or(lower.italic),
            name: self.name.or(lower.name),
            outline: self.outline.or(lower.outline),
            scheme: self.scheme.or(lower.scheme),
            shadow: self.shadow.or(lower.shadow),
            size: self.size.or(lower.size),
            strike: self.strike.or(lower.strike),
            underline: self.underline.or(lower.underline),
            vertical_alignment: self.vertical_alignment.or(lower.vertical_alignment),
        }
    }
}

impl<'font> From<&'font Font> for FontProperties<'font> {
    fn from(font: &'font Font) -> Self {
        font_properties!(&font.content, FontContent, FontFamily, FontName)
    }
}

impl<'font> From<&'font RunProperties> for FontProperties<'font> {
    fn from(run: &'font RunProperties) -> Self {
        font_properties!(
            &run.content,
            RunPropertiesContent,
            FontFamilyIntProperty,
            FontRFont
        )
    }
}

/// What one line of a border states (section 18.8.4), each `None` when it states none.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct LineProperties<'styles> {
    /// The `color` child, as the file states it.
    pub color: Option<SheetColor<'styles>>,
    /// `style`.
    pub style: Option<BorderLineStylesMember>,
}

impl LineProperties<'_> {
    /// This line laid on `lower`: all of it when it states a style, else its colour on `lower`'s
    /// style.
    #[must_use = "this only returns the value"]
    pub fn over(self, lower: Self) -> Self {
        if self.style.is_some() {
            return self;
        }
        Self {
            color: self.color.or(lower.color),
            style: lower.style,
        }
    }

    /// Whether it states a style or a colour.
    const fn stated(&self) -> bool {
        self.color.is_some() || self.style.is_some()
    }
}

/// What a `patternFill` states (section 18.8.32), each `None` when it states none.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct PatternProperties<'styles> {
    /// `bgColor`, as the file states it.
    pub background: Option<SheetColor<'styles>>,
    /// `fgColor`, as the file states it.
    pub foreground: Option<SheetColor<'styles>>,
    /// `patternType`.
    pub pattern_type: Option<PatternTypeMember>,
}

/// The code section 18.8.30 gives the built-in number format `id`; `None` for an id it does not
/// list for all languages.
pub(crate) fn builtin_code<'code>(id: u32) -> Option<&'code str> {
    let found = BUILTIN_FORMATS
        .binary_search_by_key(&id, |&(builtin, _)| builtin)
        .ok()?;
    BUILTIN_FORMATS.get(found).map(|&(_, code)| code)
}

/// The 8 rows of 8 cells of the cell fill pattern `pattern`, from the top (ECMA-376 Part 1, section
/// 18.18.55); `None` for `none` and `solid`, which have no pattern.
///
/// In each row bit 7 is the leftmost cell. A set bit is a cell in the pattern's own colour,
/// `fgColor`, and a clear bit a cell in the colour behind it, `bgColor`: "For solid cell fills (no
/// pattern), fgColor is used. For cell fills with patterns specified, then the cell fill color is
/// specified by the bgColor element" (section 18.8.32), and the section's pictures, which "use
/// yellow background and black foreground colors", draw the pattern's lines black.
#[must_use = "this only returns the value"]
pub fn pattern_cells(pattern: PatternTypeMember) -> Option<[u8; 8]> {
    let index = CELL_PATTERNS
        .binary_search_by_key(&pattern.as_str(), |&(name, _)| name)
        .ok()?;
    CELL_PATTERNS.get(index).map(|&(_, cells)| cells)
}

/// The item of `list` at `id`; `None` for no id and for an id past the list.
fn at<T>(list: &[T], id: Option<i64>) -> Option<&T> {
    list.get(usize::try_from(id?).ok()?)
}

/// What `fill` states; `None` for a fill with no `patternFill` and no `gradientFill`.
fn fill_of(fill: &Fill) -> Option<FillProperties<'_>> {
    match fill.content.as_deref()? {
        FillContent::Gradient(gradient) => Some(FillProperties::Gradient(gradient)),
        FillContent::Pattern(pattern) => Some(FillProperties::Pattern(pattern_of(pattern))),
        FillContent::Other(_) | _ => None,
    }
}

/// Whether the `col` entry `entry` holds `column`, from its `min` to its `max` (section 18.3.1.13).
fn holds(entry: &ColumnWidthFormatting, column: u32) -> bool {
    let first = number(entry.min.as_deref());
    let last = number(entry.max.as_deref());
    first
        .zip(last)
        .is_some_and(|(min, max)| (min..=max).contains(&column))
}

/// The lines `border` states, its `horizontal` and its `vertical`; `start` and `end` stand for a
/// `left` and a `right` that state nothing.
fn lines(border: &Border) -> (BorderProperties<'_>, LineProperties<'_>, LineProperties<'_>) {
    let left = edge!(border.leading_edge_border_left);
    let right = edge!(border.trailing_edge_border_right);
    let stated = BorderProperties {
        bottom: edge!(border.bottom),
        diagonal: edge!(border.diagonal),
        diagonal_down: border.diagonal_down.as_deref().and_then(boolean),
        diagonal_up: border.diagonal_up.as_deref().and_then(boolean),
        left: if left.stated() {
            left
        } else {
            edge!(border.leading_edge_border_start)
        },
        right: if right.stated() {
            right
        } else {
            edge!(border.trailing_edge_border_end)
        },
        top: edge!(border.top),
    };
    (
        stated,
        edge!(border.horizontal_inner_borders),
        edge!(border.vertical_inner),
    )
}

/// The `xsd:unsignedInt` `text` states; `None` when it is absent or no such number.
fn number(text: Option<&str>) -> Option<u32> {
    text?.parse().ok()
}

/// What `pattern` states.
fn pattern_of(pattern: &Pattern) -> PatternProperties<'_> {
    PatternProperties {
        background: pattern.background_color.as_deref().map(SheetColor::from),
        foreground: pattern.foreground_color.as_deref().map(SheetColor::from),
        pattern_type: pattern
            .pattern_type
            .as_ref()
            .and_then(|value| value.value().ok()),
    }
}

/// A boolean property's value: `true` with no `val` (section 18.8.2), `None` for a `val` that is
/// no boolean.
fn toggle(val: Option<&str>) -> Option<bool> {
    val.map_or(Some(true), boolean)
}
