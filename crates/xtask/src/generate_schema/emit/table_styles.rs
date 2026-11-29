//! The built-in table styles of ECMA-376 Part 1, Annex G, written to
//! `crates/officekit/src/xlsx/table/presets.rs`.
//!
//! `presetTableStyles.xml` holds each style as an element named by the style, with its `dxfs` and
//! a `tableStyles` of one `tableStyle`. A table style's `dxfId`s count from 1, where its pivot
//! table styles' count from 0: a table style of seven formats names them 1 to 7, which the table
//! writes as 0 to 6. The style's name is its element's: two `tableStyle`s of the file name theirs
//! otherwise, `TableStyleLight14 ` with a space after it and `TableStyleDark9 2`, and
//! `TableStyleLight14`'s `dxfs` says `count="10"` and holds 9. The 84 pivot table styles, each a
//! `tableStyle` with `table="0"`, are not written.

#[cfg(test)]
mod tests;

use core::slice;
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use officekit_xml::element::Element;
use officekit_xml::name::Namespace;
use officekit_xml::parse::parse;
use officekit_xml::ready::ready_now;
use os_shim::System;
use os_shim::bucket::Condition;

use super::markup::render::layout::{self, Expr};
use super::namespaces;
use crate::generate_schema::inputs::Inputs;

/// The number of table styles the file defines.
pub const COUNT: usize = 60;

/// The three families of table styles and how many each holds: `TableStyleLight1` to `21`,
/// `TableStyleMedium1` to `28` and `TableStyleDark1` to `11`.
const FAMILIES: [(&str, u32); 3] = [("Dark", 11), ("Light", 21), ("Medium", 28)];

/// Where the table is written, from the workspace root.
pub const PATH: &str = "crates/officekit/src/xlsx/table/presets.rs";

/// The number of pivot table styles the file defines, which are not written.
pub const PIVOT_COUNT: usize = 84;

/// The values of `ST_TableStyleType` (section 18.18.77) that name a region of a table.
const TABLE_TYPES: [&str; 13] = [
    "firstColumn",
    "firstColumnStripe",
    "firstHeaderCell",
    "firstRowStripe",
    "firstTotalCell",
    "headerRow",
    "lastColumn",
    "lastHeaderCell",
    "lastTotalCell",
    "secondColumnStripe",
    "secondRowStripe",
    "totalRow",
    "wholeTable",
];

/// A colour of the file: a theme colour and its tint, as the file writes them.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Colour {
    pub theme: String,
    pub tint: Option<String>,
}

/// A `patternFill`: its type and its two colours.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Fill {
    /// `bgColor`.
    pub background: Colour,
    /// `fgColor`.
    pub foreground: Colour,
    /// `patternType`.
    pub pattern: String,
}

/// A `font`: whether it has a `b`, and its `color`.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Font {
    pub bold: bool,
    pub colour: Colour,
}

/// One `dxf`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct Format {
    /// Each child of its `border`: the child's name, its `style` and its `color`.
    pub border: Vec<(String, String, Colour)>,
    pub fill: Option<Fill>,
    pub font: Option<Font>,
}

/// One table style.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct Style {
    /// Each `tableStyleElement`: its `type` and the index of its format, counted from 0.
    pub elements: Vec<(String, u32)>,
    pub formats: Vec<Format>,
    pub name: String,
}

/// Read `presetTableStyles.xml`, write the table to [`PATH`], and give the number of styles
/// written.
///
/// # Errors
///
/// An input that cannot be read, a file [`read`] refuses, or an output that cannot be written.
pub fn emit<S>(system: &S, inputs: &Inputs) -> Result<usize>
where
    S: System + ?Sized,
{
    let input = &inputs.preset_table_styles;
    let (bytes, _) = ready_now(system.read(input))
        .with_context(|| format!("cannot read {}", input.display()))?;
    let styles = read(&bytes).with_context(|| format!("in {}", input.display()))?;
    let header = namespaces::header(
        inputs.checksums(),
        inputs.tools(),
        slice::from_ref(input),
        &[],
    )?;
    let out = Path::new(PATH);
    if let Some(parent) = out.parent() {
        ready_now(system.create_dir_all(parent))
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    ready_now(system.write(out, render(&header, &styles).as_bytes(), Condition::None))
        .with_context(|| format!("cannot write {}", out.display()))?;
    Ok(styles.len())
}

/// The table styles of the file, sorted by name.
///
/// # Errors
///
/// Bytes that are not XML; a style with no `dxfs` or no `tableStyle`; a child, an attribute or
/// an element type the generator does not know; a `dxfId` that names no format of its style; a
/// band size, which the table does not carry; a count of table styles other than [`COUNT`] or of
/// pivot table styles other than [`PIVOT_COUNT`]; or names other than the 60 of the families.
pub fn read(bytes: &[u8]) -> Result<Vec<Style>> {
    let document = parse(bytes).context("not XML")?;
    let mut styles = Vec::new();
    let mut pivots = 0_usize;
    for element in document.root.child_elements() {
        let name = String::from(&*element.name.local);
        let found = table_style(element).with_context(|| format!("in {name}"))?;
        if found.attribute(&Namespace::None, "table") == Some("0") {
            pivots += 1;
        } else {
            styles.push(style(name.clone(), element, found).with_context(|| format!("in {name}"))?);
        }
    }
    if styles.len() != COUNT {
        bail!("{} table styles, not {COUNT}", styles.len());
    }
    if pivots != PIVOT_COUNT {
        bail!("{pivots} pivot table styles, not {PIVOT_COUNT}");
    }
    styles.sort_by(|left, right| left.name.cmp(&right.name));
    let mut expected: Vec<String> = FAMILIES
        .iter()
        .flat_map(|&(family, count)| {
            (1..=count).map(move |number| format!("TableStyle{family}{number}"))
        })
        .collect();
    expected.sort();
    let names: Vec<&String> = styles.iter().map(|found| &found.name).collect();
    if names != expected.iter().collect::<Vec<_>>() {
        bail!(
            "the table styles are not TableStyleLight1 to 21, TableStyleMedium1 to 28 and \
             TableStyleDark1 to 11"
        );
    }
    Ok(styles)
}

/// The text of the table: `header`, then the styles.
#[must_use = "this only returns the value"]
pub fn render(header: &str, styles: &[Style]) -> String {
    let mut out = format!(
        "{header}\n//! The built-in table styles of ECMA-376 Part 1's `presetTableStyles.xml`, \
         Annex G.\n\nuse super::{{BorderLine, Preset, PresetFill, PresetFont, PresetFormat, \
         ThemeColour}};\n\n/// The {count} table styles the standard's `presetTableStyles.xml` \
         defines, sorted by name: each\n/// style's differential formats, and each of its \
         elements' type and format, counted from 0.\npub(super) static PRESETS: [Preset; \
         {count}] = [\n",
        count = styles.len(),
    );
    for found in styles {
        layout::line("    ", &style_expr(found), ",", &mut out);
    }
    out.push_str("];\n");
    out
}

/// The value of the attribute `name`, which the element must have.
fn attribute(element: &Element, name: &str) -> Result<String> {
    element
        .attribute(&Namespace::None, name)
        .map(str::to_owned)
        .with_context(|| format!("{} has no {name}", element.name.local))
}

/// The child of `element` named `name`, which it must have.
fn child<'element>(element: &'element Element, name: &str) -> Result<&'element Element> {
    element
        .child_elements()
        .find(|found| &*found.name.local == name)
        .with_context(|| format!("{} has no {name}", element.name.local))
}

/// A `color`, `fgColor` or `bgColor`: a theme colour and its tint.
fn colour(element: &Element) -> Result<Colour> {
    known_attributes(element, &["theme", "tint"])?;
    Ok(Colour {
        theme: attribute(element, "theme")?,
        tint: element
            .attribute(&Namespace::None, "tint")
            .map(str::to_owned),
    })
}

/// The expression of a colour.
fn colour_expr(colour: &Colour) -> Expr {
    let tint = colour.tint.as_ref().map_or_else(
        || Expr::atom("None"),
        |tint| Expr::call("Some", vec![Expr::atom(&layout::string(tint))]),
    );
    Expr::call(
        "ThemeColour",
        vec![Expr::atom(&layout::string(&colour.theme)), tint],
    )
}

/// The only child of `element`, which must have no other.
fn only_child(element: &Element) -> Result<&Element> {
    let mut children = element.child_elements();
    match (children.next(), children.next()) {
        (Some(found), None) => Ok(found),
        _ => bail!("{} has not exactly one child", element.name.local),
    }
}

/// One `dxf`: a `font`, a `fill` and a `border`, each optional.
fn format(element: &Element) -> Result<Format> {
    known_attributes(element, &[])?;
    let mut found = Format::default();
    for part in element.child_elements() {
        match &*part.name.local {
            "border" => {
                known_attributes(part, &[])?;
                for line in part.child_elements() {
                    let name = String::from(&*line.name.local);
                    if !["bottom", "horizontal", "left", "right", "top", "vertical"]
                        .contains(&name.as_str())
                    {
                        bail!("border has the child {name}");
                    }
                    known_attributes(line, &["style"])?;
                    let style = attribute(line, "style")?;
                    found.border.push((name, style, colour(only_child(line)?)?));
                }
            }
            "fill" => {
                known_attributes(part, &[])?;
                let pattern = only_child(part)?;
                if &*pattern.name.local != "patternFill" {
                    bail!("fill has the child {}", pattern.name.local);
                }
                known_attributes(pattern, &["patternType"])?;
                if pattern.child_elements().count() != 2 {
                    bail!("patternFill has not exactly an fgColor and a bgColor");
                }
                found.fill = Some(Fill {
                    background: colour(child(pattern, "bgColor")?)?,
                    foreground: colour(child(pattern, "fgColor")?)?,
                    pattern: attribute(pattern, "patternType")?,
                });
            }
            "font" => {
                known_attributes(part, &[])?;
                let mut bold = false;
                let mut stated = None;
                for property in part.child_elements() {
                    match &*property.name.local {
                        "b" => {
                            known_attributes(property, &[])?;
                            bold = true;
                        }
                        "color" => stated = Some(colour(property)?),
                        other => bail!("font has the child {other}"),
                    }
                }
                found.font = Some(Font {
                    bold,
                    colour: stated.context("font has no color")?,
                });
            }
            other => bail!("dxf has the child {other}"),
        }
    }
    Ok(found)
}

/// Refuses an attribute of `element` other than `known`.
fn known_attributes(element: &Element, known: &[&str]) -> Result<()> {
    if let Some(attribute) = element
        .attributes
        .iter()
        .find(|attribute| !known.contains(&&*attribute.name.local))
    {
        bail!(
            "{} has the attribute {}",
            element.name.local,
            attribute.name.local
        );
    }
    Ok(())
}

/// The expression of one `dxf`.
fn format_expr(format: &Format) -> Expr {
    let border = format
        .border
        .iter()
        .map(|(name, style, colour)| {
            let line = match name.as_str() {
                "bottom" => "BorderLine::Bottom",
                "horizontal" => "BorderLine::Horizontal",
                "left" => "BorderLine::Left",
                "right" => "BorderLine::Right",
                "top" => "BorderLine::Top",
                _ => "BorderLine::Vertical",
            };
            Expr::Tuple(vec![
                Expr::atom(line),
                Expr::atom(&layout::string(style)),
                colour_expr(colour),
            ])
        })
        .collect();
    let fill = format.fill.as_ref().map_or_else(
        || Expr::atom("None"),
        |fill| {
            Expr::call(
                "Some",
                vec![Expr::Struct(
                    "PresetFill".to_owned(),
                    vec![
                        ("background".to_owned(), colour_expr(&fill.background)),
                        ("foreground".to_owned(), colour_expr(&fill.foreground)),
                        (
                            "pattern".to_owned(),
                            Expr::atom(&layout::string(&fill.pattern)),
                        ),
                    ],
                )],
            )
        },
    );
    let font = format.font.as_ref().map_or_else(
        || Expr::atom("None"),
        |font| {
            Expr::call(
                "Some",
                vec![Expr::Struct(
                    "PresetFont".to_owned(),
                    vec![
                        ("bold".to_owned(), Expr::atom(&font.bold.to_string())),
                        ("colour".to_owned(), colour_expr(&font.colour)),
                    ],
                )],
            )
        },
    );
    Expr::Struct(
        "PresetFormat".to_owned(),
        vec![
            ("border".to_owned(), Expr::Slice(border)),
            ("fill".to_owned(), fill),
            ("font".to_owned(), font),
        ],
    )
}

/// One table style: the formats of its `dxfs` and the elements of `table`, its `tableStyle`.
fn style(name: String, element: &Element, table: &Element) -> Result<Style> {
    let formats = child(element, "dxfs")?
        .child_elements()
        .map(|dxf| {
            if &*dxf.name.local == "dxf" {
                format(dxf)
            } else {
                bail!("dxfs has the child {}", dxf.name.local)
            }
        })
        .collect::<Result<Vec<Format>>>()?;
    let elements = table
        .child_elements()
        .map(|found| {
            known_attributes(found, &["type", "dxfId"])?;
            let kind = attribute(found, "type")?;
            if !TABLE_TYPES.contains(&kind.as_str()) {
                bail!("a tableStyleElement of type {kind}");
            }
            let id = attribute(found, "dxfId")?;
            let index = id
                .parse::<u32>()
                .ok()
                .and_then(|number| number.checked_sub(1))
                .filter(|&index| usize::try_from(index).is_ok_and(|at| at < formats.len()))
                .with_context(|| format!("the {kind} names dxfId {id}, no format of the style"))?;
            Ok((kind, index))
        })
        .collect::<Result<Vec<(String, u32)>>>()?;
    Ok(Style {
        elements,
        formats,
        name,
    })
}

/// The expression of one table style.
fn style_expr(style: &Style) -> Expr {
    Expr::Struct(
        "Preset".to_owned(),
        vec![
            (
                "elements".to_owned(),
                Expr::Slice(
                    style
                        .elements
                        .iter()
                        .map(|(kind, index)| {
                            Expr::Tuple(vec![
                                Expr::atom(&layout::string(kind)),
                                Expr::atom(&index.to_string()),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "formats".to_owned(),
                Expr::Slice(style.formats.iter().map(format_expr).collect()),
            ),
            ("name".to_owned(), Expr::atom(&layout::string(&style.name))),
        ],
    )
}

/// The `tableStyle` of a style of the file: the one child of its `tableStyles`.
fn table_style(element: &Element) -> Result<&Element> {
    let found = only_child(child(element, "tableStyles")?)?;
    if &*found.name.local != "tableStyle" {
        bail!("tableStyles has the child {}", found.name.local);
    }
    Ok(found)
}
