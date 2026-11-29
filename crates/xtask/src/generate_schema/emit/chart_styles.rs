//! The default formatting of a chart's elements under each of the 48 chart styles, and under
//! Microsoft's styles 101 to 148 of `c14:style`, written to
//! `crates/officekit/src/drawing/chart_style/tables.rs`.
//!
//! `chart_styles.toml` holds Tables 1 to 6 of section 21.2.3.46 of Part 1 in the standard's
//! words, and the exceptions of [MS-ODRAWXML] section 2.7.4.1 in Microsoft's; the generator
//! follows Table 1's references into Tables 2 to 5 and writes, for each kind of chart element, its
//! themed line, fill and effect under each style: once from the standard's tables, and once with
//! the exceptions laid over them.

#[cfg(test)]
mod tests;

use alloc::collections::BTreeSet;
use core::fmt::{self, Write as _};
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use officekit_xml::ready::ready_now;
use os_shim::System;
use os_shim::bucket::Condition;

use super::namespaces;
use crate::generate_schema::inputs::Inputs;

/// Where the tables are written, from the workspace root.
pub const PATH: &str = "crates/officekit/src/drawing/chart_style/tables.rs";

/// The standard's six tables in its words.
pub const DATA_PATH: &str = "crates/xtask/data/chart_styles.toml";

/// The rows of Table 1 in its order, each with the name of its table in the generated file.
const ELEMENTS: [(&str, &str); 21] = [
    ("Axis", "AXIS"),
    ("Axis Title", "AXIS_TITLE"),
    ("Chart Area", "CHART_AREA"),
    ("Chart Title", "CHART_TITLE"),
    ("Data Labels", "DATA_LABELS"),
    ("Data Table", "DATA_TABLE"),
    ("Down Bars", "DOWN_BARS"),
    ("Fills for Data Points (2-D)", "FILLS_2D"),
    ("Fills for Data Points (3-D)", "FILLS_3D"),
    ("Floor", "FLOOR"),
    ("Legend", "LEGEND"),
    ("Lines for Data Points", "LINES"),
    ("Major Gridlines", "MAJOR_GRIDLINES"),
    ("Markers for Data Points", "MARKERS"),
    ("Minor Gridlines", "MINOR_GRIDLINES"),
    ("Other Lines", "OTHER_LINES"),
    ("Plot Area (2-D charts)", "PLOT_AREA_2D"),
    ("Plot Area (3-D charts)", "PLOT_AREA_3D"),
    ("Trendline Labels", "TRENDLINE_LABELS"),
    ("Up Bars", "UP_BARS"),
    ("Walls", "WALLS"),
];

/// The chart styles, 1 to 48.
const STYLES: u8 = 48;

/// The row of a table for each style, as its cells after the first and the row's first style.
type Rows<'grid> = Vec<(&'grid [String], u8)>;

/// A line, a fill or an effect: the three parts of Table 1.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Aspect {
    Effect,
    Fill,
    Line,
}

impl Aspect {
    /// The column of Table 1, counted after the first, of the aspect's themed entry; its colour's
    /// is the next.
    const fn column(self) -> usize {
        match self {
            Self::Line => 0,
            Self::Fill => 2,
            Self::Effect => 4,
        }
    }

    /// The heading Table 1 and Table 5 write over the aspect's columns.
    const fn heading(self) -> &'static str {
        match self {
            Self::Effect => "Effect",
            Self::Fill => "Fill",
            Self::Line => "Line",
        }
    }
}

/// A tint or a shade with the share of the colour that stays, in thousandths of a percent.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Change {
    Shade(u32),
    Tint(u32),
}

/// A theme colour of the tables with the tint or shade a cell states: "50% tint of tx1".
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Colour {
    change: Option<Change>,
    name: Name,
}

impl Colour {
    /// The name of the colour's constant in the generated file: `TX1_TINT_50000`.
    fn constant(self) -> String {
        match self.change {
            None => self.name.constant().to_owned(),
            Some(Change::Shade(share)) => format!("{}_SHADE_{share}", self.name.constant()),
            Some(Change::Tint(share)) => format!("{}_TINT_{share}", self.name.constant()),
        }
    }

    /// The colour as the tables write it: "50% tint of tx1".
    fn words(self) -> String {
        match self.change {
            None => self.name.words().to_owned(),
            Some(Change::Shade(share)) => {
                format!("{}% shade of {}", percent(share), self.name.words())
            }
            Some(Change::Tint(share)) => {
                format!("{}% tint of {}", percent(share), self.name.words())
            }
        }
    }
}

/// A column of a table of the data: its heading, the words under it, and the rows of Table 1 it
/// serves.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Column {
    elements: Vec<String>,
    heading: String,
    under: String,
}

/// The six tables of the data, and the exceptions laid over them: none for the standard's styles.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Data {
    /// Table 5's arrows: for each row of Table 1 they stand over, the columns, from 0.
    arrows: Vec<(String, Vec<usize>)>,
    effect: Option<Effect>,
    replaced: Vec<Replaced>,
    table1: Grid,
    table2: Grid,
    table3: Grid,
    table4: Grid,
    table5: Grid,
    table6: Grid,
}

/// An exception's colour of the themed effect Table 1 takes from one of `tables`.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Effect {
    colour: Colour,
    tables: Vec<u8>,
}

/// The default of an element under one style: its effect, fill and line, and its line's width
/// factor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Entry {
    effect: Part,
    fill: Part,
    line: Part,
    width: Option<u8>,
}

/// [MS-ODRAWXML]'s exceptions, from the data's `[[exception]]` entries.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Exceptions {
    /// The font size in points of the chart where it states none.
    chart_size: u32,
    effect: Option<Effect>,
    /// What is added to the standard's number of a style.
    number: u8,
    replaced: Vec<Replaced>,
    /// The font size in points of the chart title where the chart states none.
    title_size: u32,
}

/// A table of the data: its columns after the first, and its rows, each a first cell and one
/// cell per column.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Grid {
    columns: Vec<Column>,
    rows: Vec<Vec<String>>,
}

/// A theme colour by its name in the tables.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Name {
    Accent1,
    Accent2,
    Accent3,
    Accent4,
    Accent5,
    Accent6,
    Bg1,
    Dk1,
    Lt1,
    Tx1,
}

impl Name {
    /// The accents in their order.
    const ACCENTS: [Self; 6] = [
        Self::Accent1,
        Self::Accent2,
        Self::Accent3,
        Self::Accent4,
        Self::Accent5,
        Self::Accent6,
    ];

    /// Every name.
    const ALL: [Self; 10] = [
        Self::Accent1,
        Self::Accent2,
        Self::Accent3,
        Self::Accent4,
        Self::Accent5,
        Self::Accent6,
        Self::Bg1,
        Self::Dk1,
        Self::Lt1,
        Self::Tx1,
    ];

    /// The name of its constant in the generated file.
    const fn constant(self) -> &'static str {
        match self {
            Self::Accent1 => "ACCENT1",
            Self::Accent2 => "ACCENT2",
            Self::Accent3 => "ACCENT3",
            Self::Accent4 => "ACCENT4",
            Self::Accent5 => "ACCENT5",
            Self::Accent6 => "ACCENT6",
            Self::Bg1 => "BG1",
            Self::Dk1 => "DK1",
            Self::Lt1 => "LT1",
            Self::Tx1 => "TX1",
        }
    }

    /// The member of officekit's `Scheme`.
    const fn member(self) -> &'static str {
        match self {
            Self::Accent1 => "Accent1",
            Self::Accent2 => "Accent2",
            Self::Accent3 => "Accent3",
            Self::Accent4 => "Accent4",
            Self::Accent5 => "Accent5",
            Self::Accent6 => "Accent6",
            Self::Bg1 => "Bg1",
            Self::Dk1 => "Dk1",
            Self::Lt1 => "Lt1",
            Self::Tx1 => "Tx1",
        }
    }

    /// The name `text` writes, in any case: the page prints one "Accent5".
    fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|name| name.words().eq_ignore_ascii_case(text))
    }

    /// The name as the tables write it.
    const fn words(self) -> &'static str {
        match self {
            Self::Accent1 => "accent1",
            Self::Accent2 => "accent2",
            Self::Accent3 => "accent3",
            Self::Accent4 => "accent4",
            Self::Accent5 => "accent5",
            Self::Accent6 => "accent6",
            Self::Bg1 => "bg1",
            Self::Dk1 => "dk1",
            Self::Lt1 => "lt1",
            Self::Tx1 => "tx1",
        }
    }
}

/// A colour of a line, a fill or an effect before a data point's place is known.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Paint {
    Absent,
    /// Table 5's fade over the colour.
    Fade(Name),
    Fixed(Colour),
    /// A pattern of Table 6 by its number, from 1.
    Pattern(u8),
}

/// A themed line, fill or effect with its colour.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Part {
    paint: Paint,
    strength: Strength,
}

impl Part {
    /// The part of `strength` in `paint`; with no colour when the strength is none.
    const fn new(strength: Strength, paint: Paint) -> Self {
        Self {
            paint: if matches!(strength, Strength::None) {
                Paint::Absent
            } else {
                paint
            },
            strength,
        }
    }
}

/// The cell of `column` of table `table` an exception replaces with `value` under the standard's
/// styles `low` to `high`; "accent1-6" in `value` counts from `low`.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Replaced {
    column: usize,
    high: u8,
    low: u8,
    table: u8,
    value: String,
}

/// A themed entry of the theme's lists, or none.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Strength {
    Intense,
    Moderate,
    None,
    Subtle,
}

impl Strength {
    /// The member of officekit's `Strength`.
    const fn member(self) -> &'static str {
        match self {
            Self::Intense => "Intense",
            Self::Moderate => "Moderate",
            Self::None => "None",
            Self::Subtle => "Subtle",
        }
    }
}

/// What the generator writes: each row of Table 1 with its entry under each of the standard's
/// styles and under each of Microsoft's, the patterns of Table 6, and Microsoft's numbering and
/// font sizes.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Tables {
    chart_size: u32,
    elements: Vec<Vec<Entry>>,
    microsoft: Vec<Vec<Entry>>,
    number: u8,
    patterns: Vec<[Colour; 6]>,
    title_size: u32,
}

/// Table 5's arrows: each row of Table 1 they name, with the columns they stand over, from 0.
fn arrows(root: &toml::Table, table1: &Grid) -> Result<Vec<(String, Vec<usize>)>> {
    let rows = root
        .get("table5")
        .and_then(|table| table.get("arrows"))
        .and_then(toml::Value::as_array)
        .with_context(|| format!("{DATA_PATH} gives Table 5 no `arrows`"))?;
    rows.iter()
        .map(|row| {
            let element = row
                .get("element")
                .and_then(toml::Value::as_str)
                .with_context(|| format!("an arrow of {DATA_PATH} names no element"))?;
            if !table1.rows.iter().any(|cells| first(cells) == element) {
                bail!("Table 5's arrows name {element}, which is no row of Table 1");
            }
            let columns = row
                .get("columns")
                .and_then(toml::Value::as_array)
                .with_context(|| format!("the arrows of {element} name no column"))?
                .iter()
                .map(|column| {
                    column
                        .as_integer()
                        .and_then(|number| usize::try_from(number).ok())
                        .and_then(|number| number.checked_sub(1))
                        .with_context(|| format!("the arrows of {element} name no column"))
                })
                .collect::<Result<Vec<usize>>>()?;
            Ok((element.to_owned(), columns))
        })
        .collect()
}

/// For each style, the row of `grid` whose first cell covers it, as its cells after the first and
/// the first style of the row.
///
/// # Errors
///
/// A first cell that is no style or range of styles, or a style no row or two rows cover.
fn by_style<'grid>(grid: &'grid Grid, table: &str) -> Result<Rows<'grid>> {
    let mut found: Vec<Option<(&[String], u8)>> = vec![None; usize::from(STYLES)];
    for row in &grid.rows {
        let (low, high) = range(first(row))?;
        for style in low..=high {
            let slot = found
                .get_mut(usize::from(style) - 1)
                .with_context(|| format!("{table} gives style {style}, which is no chart style"))?;
            if slot
                .replace((row.get(1..).unwrap_or_default(), low))
                .is_some()
            {
                bail!("{table} gives style {style} twice");
            }
        }
    }
    found
        .into_iter()
        .zip(1..=STYLES)
        .map(|(row, style)| row.with_context(|| format!("{table} gives no row for style {style}")))
        .collect()
}

/// The cell of `column` in a row of cells after the first.
fn cell(cells: &[String], column: usize) -> &str {
    cells.get(column).map_or("", String::as_str)
}

/// The cell of `column` of table `number` under `style`, from the rows `rows` of the table, with
/// the first style of the range it is written for: the cell an exception of `data` lays over the
/// table, else the table's own.
fn cell_of<'cells>(
    data: &'cells Data,
    rows: &'cells [(&'cells [String], u8)],
    number: u8,
    column: usize,
    style: u8,
) -> Result<(&'cells str, u8)> {
    let laid = data.replaced.iter().find(|laid| {
        laid.table == number && laid.column == column && (laid.low..=laid.high).contains(&style)
    });
    if let Some(found) = laid {
        return Ok((&found.value, found.low));
    }
    let (row, low) = row_of(rows, style)?;
    Ok((cell(row, column), low))
}

/// The colour `text` states for `style` in a row whose first style is `low`: "tx1", "50% tint of
/// tx1", or "accent1-6", accent1 for the first style of the range up to accent6 for the sixth.
/// `None` for an empty cell and for "None".
///
/// # Errors
///
/// Text that is no colour of the tables, or "accent1-6" past the sixth style of its range.
fn colour(text: &str, style: u8, low: u8) -> Result<Option<Colour>> {
    if text.is_empty() || text == "None" {
        return Ok(None);
    }
    let (change, named) = match text.split_once(" of ") {
        Some((amount, named)) => {
            let (share, kind) = amount
                .split_once("% ")
                .with_context(|| format!("the colour {text:?} states no percent"))?;
            let kept = thousandths(share)?;
            let change = match kind {
                "shade" => Change::Shade(kept),
                "tint" => Change::Tint(kept),
                other => bail!("the colour {text:?} is a {other}, neither a tint nor a shade"),
            };
            (Some(change), named)
        }
        None => (None, text),
    };
    let name = if named.eq_ignore_ascii_case("accent1-6") {
        let place = usize::from(style - low);
        *Name::ACCENTS
            .get(place)
            .with_context(|| format!("style {style} is past the sixth of a range of accent1-6"))?
    } else {
        Name::parse(named).with_context(|| format!("{named:?} is no colour of the tables"))?
    };
    Ok(Some(Colour { change, name }))
}

/// The column of table `number` that gives `element`'s colour for `aspect`: under "Color" in
/// Table 2, "Default line formatting per chart style", for a line, and in Table 3, "Default fill
/// formatting per chart style", for a fill; under "Line Color" or "Fill Color" in any table.
fn colour_column(grid: &Grid, number: u8, element: &str, aspect: Aspect) -> Result<usize> {
    let own = format!("{} Color", aspect.heading());
    let bare = matches!((number, aspect), (2, Aspect::Line) | (3, Aspect::Fill));
    only(grid, number, element, |column| {
        column.under == own || (bare && column.under == "Color")
    })
}

/// The default of the row `cells` of Table 1 under `style`, its effect in the colour of `data`'s
/// exception where Table 1 takes the effect from one of the exception's tables.
fn entry(data: &Data, cells: &[String], style: u8) -> Result<Entry> {
    let element = first(cells);
    let (line, width) = part(data, element, Aspect::Line, cells, style)?;
    let (fill, _) = part(data, element, Aspect::Fill, cells, style)?;
    let (mut effect, _) = part(data, element, Aspect::Effect, cells, style)?;
    let source = table_number(cell(
        cells.get(1..).unwrap_or_default(),
        Aspect::Effect.column(),
    ));
    if let Some(laid) = &data.effect
        && source.is_some_and(|number| laid.tables.contains(&number))
    {
        effect = Part::new(effect.strength, Paint::Fixed(laid.colour));
    }
    Ok(Entry {
        effect,
        fill,
        line,
        width,
    })
}

/// Read `chart_styles.toml` and write the tables; the count of elements and of patterns.
///
/// # Errors
///
/// An input that cannot be read, a table [`tables`] refuses, or an output that cannot be written.
pub fn emit<S>(system: &S, inputs: &Inputs) -> Result<(usize, usize)>
where
    S: System + ?Sized,
{
    let text = ready_now(system.read_to_string(Path::new(DATA_PATH)))
        .with_context(|| format!("cannot read {DATA_PATH}"))?;
    let written = tables(&text)?;
    let header = namespaces::header(
        inputs.checksums(),
        inputs.tools(),
        &[],
        &[(Path::new(DATA_PATH), text.as_bytes())],
    )?;
    let out = Path::new(PATH);
    if let Some(parent) = out.parent() {
        ready_now(system.create_dir_all(parent))
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    ready_now(system.write(
        out,
        format!("{header}\n{}", render(&written)).as_bytes(),
        Condition::None,
    ))
    .with_context(|| format!("cannot write {}", out.display()))?;
    Ok((written.elements.len(), written.patterns.len()))
}

/// The data's `[[exception]]` entries, each checked against its own `words`; `data` holds the
/// standard's tables, each cell an exception replaces is checked against.
///
/// # Errors
///
/// An entry whose words do not say one of its fields, a numbering or font sizes no entry or two
/// entries give, or a cell [`replacement`] refuses.
fn exceptions(root: &toml::Table, data: &Data) -> Result<Exceptions> {
    let entries = root
        .get("exception")
        .and_then(toml::Value::as_array)
        .with_context(|| format!("{DATA_PATH} has no [[exception]]"))?;
    let mut added = None;
    let mut sizes = None;
    let mut effect = None;
    let mut cells = Vec::new();
    for entry in entries {
        let words = text_of(entry, "words")?;
        if entry.get("number").is_some() {
            let value = u8::try_from(number_of(entry, "number")?)
                .with_context(|| format!("the exception {words:?} adds more than 255"))?;
            says(
                words,
                &format!("is {value} plus the corresponding style number"),
            )?;
            if added.replace(value).is_some() {
                bail!("two exceptions give the number of a style");
            }
        } else if entry.get("chart_size").is_some() {
            let chart = number_of(entry, "chart_size")?;
            let title = number_of(entry, "title_size")?;
            says(
                words,
                &format!("the default font size for the chart is {chart} points"),
            )?;
            says(
                words,
                &format!("the default font size for the chart title is {title} points"),
            )?;
            if sizes.replace((chart, title)).is_some() {
                bail!("two exceptions give the font size of a chart that states none");
            }
        } else if entry.get("effect").is_some() {
            let named = text_of(entry, "effect")?;
            let tables = entry
                .get("tables")
                .and_then(toml::Value::as_array)
                .with_context(|| format!("the exception {words:?} names no table"))?
                .iter()
                .map(|table| {
                    table
                        .as_integer()
                        .and_then(|value| u8::try_from(value).ok())
                        .with_context(|| format!("the exception {words:?} names no table"))
                })
                .collect::<Result<Vec<u8>>>()?;
            says(
                words,
                &format!(
                    "in tables {} that the effect color is \"{named}\"",
                    listed(&tables)
                ),
            )?;
            let found = colour(named, 1, 1)?
                .with_context(|| format!("the exception {words:?} gives no colour"))?;
            if effect
                .replace(Effect {
                    colour: found,
                    tables,
                })
                .is_some()
            {
                bail!("two exceptions give the colour of an effect");
            }
        } else {
            cells.push((words, entry));
        }
    }
    let number = added.context("no exception gives the number of a style")?;
    let (chart_size, title_size) =
        sizes.context("no exception gives the font size of a chart that states none")?;
    let replaced = cells
        .into_iter()
        .map(|(words, entry)| replacement(data, number, words, entry))
        .collect::<Result<Vec<Replaced>>>()?;
    Ok(Exceptions {
        chart_size,
        effect,
        number,
        replaced,
        title_size,
    })
}

/// The first cell of a row.
fn first(cells: &[String]) -> &str {
    cells.first().map_or("", String::as_str)
}

/// The `styles` and `value` of the side `key` of an exception: `standard` or `microsoft`.
fn given<'entry>(entry: &'entry toml::Value, key: &str) -> Result<(&'entry str, &'entry str)> {
    let side = entry
        .get(key)
        .with_context(|| format!("an exception of {DATA_PATH} has no `{key}`"))?;
    Ok((text_of(side, "styles")?, text_of(side, "value")?))
}

/// The table `key` of the data: its `columns` and its `rows`, each row one cell longer than the
/// columns.
fn grid(root: &toml::Table, key: &str) -> Result<Grid> {
    let table = root
        .get(key)
        .and_then(toml::Value::as_table)
        .with_context(|| format!("{DATA_PATH} has no [{key}]"))?;
    let strings = |value: Option<&toml::Value>, what: &str| -> Result<Vec<String>> {
        value
            .and_then(toml::Value::as_array)
            .map_or(Ok(Vec::new()), |items| {
                items
                    .iter()
                    .map(|item| {
                        item.as_str()
                            .map(str::to_owned)
                            .with_context(|| format!("a {what} of [{key}] is no text"))
                    })
                    .collect()
            })
    };
    let columns = table
        .get("columns")
        .and_then(toml::Value::as_array)
        .with_context(|| format!("[{key}] has no `columns`"))?
        .iter()
        .map(|column| {
            Ok(Column {
                elements: strings(column.get("elements"), "column's element")?,
                heading: column
                    .get("heading")
                    .and_then(toml::Value::as_str)
                    .with_context(|| format!("a column of [{key}] has no heading"))?
                    .to_owned(),
                under: column
                    .get("under")
                    .and_then(toml::Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            })
        })
        .collect::<Result<Vec<Column>>>()?;
    let rows = table
        .get("rows")
        .and_then(toml::Value::as_array)
        .with_context(|| format!("[{key}] has no `rows`"))?
        .iter()
        .map(|row| {
            let cells = strings(Some(row), "cell")?;
            if cells.len() != columns.len() + 1 {
                bail!(
                    "the row {:?} of [{key}] has {} cells for {} columns",
                    first(&cells),
                    cells.len(),
                    columns.len() + 1
                );
            }
            Ok(cells)
        })
        .collect::<Result<Vec<Vec<String>>>>()?;
    Ok(Grid { columns, rows })
}

/// Numbers as the exceptions list them: "4 and 5".
fn listed(numbers: &[u8]) -> String {
    let written: Vec<String> = numbers.iter().map(u8::to_string).collect();
    match written.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => written.concat(),
    }
}

/// The one column of table `number` that `name` names: by its heading, or by its heading and the
/// words under it, as "Line Color or Pattern".
fn named_column(grid: &Grid, number: u8, name: &str) -> Result<usize> {
    let found: Vec<usize> = grid
        .columns
        .iter()
        .enumerate()
        .filter(|(_, column)| {
            column.heading == name || format!("{} {}", column.heading, column.under) == name
        })
        .map(|(index, _)| index)
        .collect();
    match found.as_slice() {
        [one] => Ok(*one),
        [] => bail!("Table {number} has no column {name}"),
        _ => bail!("Table {number} has more than one column {name}"),
    }
}

/// The whole number `key` of an exception.
fn number_of(entry: &toml::Value, key: &str) -> Result<u32> {
    entry
        .get(key)
        .and_then(toml::Value::as_integer)
        .and_then(|value| u32::try_from(value).ok())
        .with_context(|| format!("an exception of {DATA_PATH} has no number `{key}`"))
}

/// The number of a cell that refers to a table: 2 for "Table 2".
fn table_number(text: &str) -> Option<u8> {
    text.strip_prefix("Table ")?.parse().ok()
}

/// The one column of table `number` serving `element` that `wanted` accepts.
fn only<F>(grid: &Grid, number: u8, element: &str, wanted: F) -> Result<usize>
where
    F: Fn(&Column) -> bool,
{
    let found: Vec<usize> = grid
        .columns
        .iter()
        .enumerate()
        .filter(|(_, column)| {
            column.elements.iter().any(|served| served == element) && wanted(column)
        })
        .map(|(index, _)| index)
        .collect();
    match found.as_slice() {
        [one] => Ok(*one),
        [] => bail!("Table {number} has no column for {element}"),
        _ => bail!("Table {number} has more than one column for {element}"),
    }
}

/// The colour of a cell of Table 5 under `style`: a pattern of Table 6 by its number ("2", or
/// "Pattern 3"), a fade ("accent1 fade"), a colour, or none.
fn paint(text: &str, style: u8) -> Result<Paint> {
    if let Some(named) = text.strip_suffix(" fade") {
        return Name::parse(named)
            .map(Paint::Fade)
            .with_context(|| format!("{named:?} is no colour of the tables"));
    }
    let number = text.strip_prefix("Pattern ").unwrap_or(text);
    if !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()) {
        return Ok(Paint::Pattern(number.parse()?));
    }
    Ok(colour(text, style, style)?.map_or(Paint::Absent, Paint::Fixed))
}

/// The line, fill or effect of the row `cells` of Table 1 under `style`, with the line's width
/// factor where Table 5 gives one.
///
/// Table 1 gives the aspect's themed entry and its colour, or names the table that does; where a
/// named table holds a column of that colour for the element, its cell for the style is the
/// colour.
fn part(
    data: &Data,
    element: &str,
    aspect: Aspect,
    cells: &[String],
    style: u8,
) -> Result<(Part, Option<u8>)> {
    let at = aspect.column();
    let themed = cell(cells.get(1..).unwrap_or_default(), at);
    let coloured = cell(cells.get(1..).unwrap_or_default(), at + 1);
    if themed == "Table 5" || coloured == "Table 5" {
        return point(data, element, aspect, themed, coloured, style);
    }
    let entry_strength = match table_number(themed) {
        Some(number) => {
            let (grid, rows) = per_style(data, number)?;
            let under = format!("Themed {}", aspect.heading());
            let column = only(grid, number, element, |column| column.under == under)?;
            strength_of(cell_of(data, &rows, number, column, style)?.0)?
        }
        None => strength_of(themed)?,
    };
    let source =
        table_number(coloured).or_else(|| table_number(themed).filter(|_| coloured.is_empty()));
    let entry_paint = match source {
        Some(number) => {
            let (grid, rows) = per_style(data, number)?;
            let column = colour_column(grid, number, element, aspect)?;
            let (text, low) = cell_of(data, &rows, number, column, style)?;
            colour(text, style, low)?.map_or(Paint::Absent, Paint::Fixed)
        }
        None => colour(coloured, style, style)?.map_or(Paint::Absent, Paint::Fixed),
    };
    Ok((Part::new(entry_strength, entry_paint), None))
}

/// The table `number` of Tables 2 to 5 with its rows by style.
fn per_style(data: &Data, number: u8) -> Result<(&Grid, Rows<'_>)> {
    let grid = match number {
        2 => &data.table2,
        3 => &data.table3,
        4 => &data.table4,
        5 => &data.table5,
        other => bail!("Table 1 refers to Table {other}, which gives no style's formatting"),
    };
    Ok((grid, by_style(grid, &format!("Table {number}"))?))
}

/// `share` thousandths of a percent as the tables write the percent: 88.5 for 88500.
fn percent(share: u32) -> String {
    let whole = share / 1000;
    let fraction = share % 1000;
    if fraction == 0 {
        whole.to_string()
    } else {
        format!("{whole}.{fraction:03}")
            .trim_end_matches('0')
            .to_owned()
    }
}

/// The line, fill or effect of a data point from Table 5 under `style`, with the line's width
/// factor.
///
/// "The arrows across the top of the table indicate which columns apply for that row": a themed
/// column under an arrow gives the strength, even where Table 1 states one (Table 1 writes
/// "Subtle" for the line of fills for data points, whose arrows stand over Table 5's "Themed Line",
/// "No Line" in most styles); with no arrow, Table 1's own entry stands, or the aspect's one themed
/// column of Table 5 where Table 1 names Table 5 for it, as for the effect, over which no arrow
/// stands. A colour or pattern column under an arrow gives the colour, else Table 1's colour cell.
fn point(
    data: &Data,
    element: &str,
    aspect: Aspect,
    themed: &str,
    coloured: &str,
    style: u8,
) -> Result<(Part, Option<u8>)> {
    let (grid, rows) = per_style(data, 5)?;
    let at = |column: usize| cell_of(data, &rows, 5, column, style).map(|(text, _)| text);
    let arrows = data
        .arrows
        .iter()
        .find(|(named, _)| named == element)
        .map(|(_, columns)| columns.as_slice())
        .with_context(|| format!("Table 5's arrows name no column for {element}"))?;
    let heading = aspect.heading();
    let of_aspect = |column: &Column| column.heading == heading;
    let themed_columns: Vec<usize> = grid
        .columns
        .iter()
        .enumerate()
        .filter(|(_, column)| of_aspect(column) && column.under.starts_with("Themed"))
        .map(|(index, _)| index)
        .collect();
    let under_arrows = |accepted: &dyn Fn(&Column) -> bool| -> Vec<usize> {
        arrows
            .iter()
            .copied()
            .filter(|index| grid.columns.get(*index).is_some_and(accepted))
            .collect()
    };
    let themed_arrowed =
        under_arrows(&|column| of_aspect(column) && column.under.starts_with("Themed"));
    let point_strength = match (themed_arrowed.as_slice(), themed_columns.as_slice()) {
        ([one], _) => strength_of(at(*one)?)?,
        ([], [one]) if themed == "Table 5" => strength_of(at(*one)?)?,
        ([], _) if themed != "Table 5" => strength_of(themed)?,
        _ => bail!("Table 5 gives {element} no one themed {heading}"),
    };
    let colour_columns = under_arrows(&|column| {
        of_aspect(column) && !column.under.starts_with("Themed") && column.under != "Width"
    });
    let point_paint = match colour_columns.as_slice() {
        [one] => paint(at(*one)?, style)?,
        [] if coloured != "Table 5" => {
            colour(coloured, style, style)?.map_or(Paint::Absent, Paint::Fixed)
        }
        _ => bail!("Table 5 gives {element} no one colour of its {heading}"),
    };
    let widths = under_arrows(&|column| of_aspect(column) && column.under == "Width");
    let width = match widths.as_slice() {
        [one] => Some(
            at(*one)?
                .parse()
                .with_context(|| format!("Table 5 gives style {style} no width"))?,
        ),
        _ => None,
    };
    Ok((Part::new(point_strength, point_paint), width))
}

/// Each row of Table 6 as its six colours, in the patterns' order.
fn patterns(grid: &Grid) -> Result<Vec<[Colour; 6]>> {
    grid.rows
        .iter()
        .zip(1_u8..)
        .map(|(row, number)| {
            if first(row) != number.to_string() {
                bail!("Table 6's pattern {number} is written {:?}", first(row));
            }
            let mut colours = [Colour {
                change: None,
                name: Name::Tx1,
            }; 6];
            for (slot, text) in colours.iter_mut().zip(row.get(1..).unwrap_or_default()) {
                *slot = colour(text, 1, 1)?
                    .with_context(|| format!("Table 6's pattern {number} has an empty cell"))?;
            }
            Ok(colours)
        })
        .collect()
}

/// A range of styles as the tables write it: "1-32", or "11" alone.
fn range(text: &str) -> Result<(u8, u8)> {
    let (low, high) = text.split_once('-').unwrap_or((text, text));
    let parsed = |number: &str| -> Result<u8> {
        number
            .parse()
            .with_context(|| format!("{text:?} is no style or range of styles"))
    };
    let bounds = (parsed(low)?, parsed(high)?);
    if bounds.0 == 0 || bounds.0 > bounds.1 {
        bail!("{text:?} is no range of styles");
    }
    Ok(bounds)
}

/// The cell an exception of `words` replaces, from its `table`, `column`, `standard` and
/// `microsoft`, whose styles are the standard's plus `number`.
///
/// # Errors
///
/// A field the words do not say, styles that are not the standard's plus `number`, or a value the
/// standard's tables in `data` do not give where the exception says they do.
fn replacement(data: &Data, number: u8, words: &str, entry: &toml::Value) -> Result<Replaced> {
    let table = u8::try_from(number_of(entry, "table")?)
        .with_context(|| format!("the exception {words:?} names no table"))?;
    let column = text_of(entry, "column")?;
    let (was_for, was) = given(entry, "standard")?;
    let (styles, value) = given(entry, "microsoft")?;
    let (standard_styles, _) = spelled(was_for)?;
    says(
        words,
        &format!("table {table}, column {column} has a value of \"{was}\" for {standard_styles}"),
    )?;
    let (microsoft_styles, verb) = spelled(styles)?;
    says(
        words,
        &format!("{microsoft_styles} {verb} a value of \"{value}\""),
    )?;
    let (low, high) = range(was_for)?;
    if low.checked_add(number).zip(high.checked_add(number)) != Some(range(styles)?) {
        bail!("the exception {words:?} gives styles {styles} for the standard's {was_for}");
    }
    let (grid, rows) = per_style(data, table)?;
    let index = named_column(grid, table, column)?;
    for style in low..=high {
        let (found, _) = cell_of(data, &rows, table, index, style)?;
        if found != was {
            bail!(
                "Table {table} gives style {style} {found:?} under {column}, not the {was:?} of \
                 the exception {words:?}"
            );
        }
    }
    Ok(Replaced {
        column: index,
        high,
        low,
        table,
        value: value.to_owned(),
    })
}

/// The generated file's text after its header.
fn render(tables: &Tables) -> String {
    let first = tables.number.saturating_add(1);
    let mut text = String::new();
    let _: fmt::Result = write!(
        text,
        "//! The default formatting of each kind of chart element under each of the 48 chart styles\n\
         //! (ECMA-376 Part 1, section 21.2.3.46, Tables 1 to 6), and under each of Microsoft's styles\n\
         //! {first} to {} of `c14:style` with the exceptions of [MS-ODRAWXML] section 2.7.4.1, from\n\
         //! `crates/xtask/data/chart_styles.toml`.\n",
        tables.number.saturating_add(STYLES)
    );
    text.push_str(
        "\n\
         use super::{ChartColour, Entry, Paint, Planned, Scheme, Strength, plain, shade, tint};\n\
         \n\
         /// No line, no fill or no effect.\n\
         const NONE: Planned = Planned(Strength::None, Paint::Absent);\n\
         \n\
         /// No line, no fill and no effect.\n\
         const NOTHING: Entry = Entry {\n    effect: NONE,\n    fill: NONE,\n    line: NONE,\n    width: None,\n};\n",
    );
    let mut colours: BTreeSet<Colour> = tables.patterns.iter().flatten().copied().collect();
    for entry in tables.elements.iter().chain(&tables.microsoft).flatten() {
        for part in [entry.effect, entry.fill, entry.line] {
            if let Paint::Fixed(found) = part.paint {
                colours.insert(found);
            }
        }
    }
    for found in &colours {
        let value = match found.change {
            None => format!("plain(Scheme::{})", found.name.member()),
            Some(Change::Shade(share)) => {
                format!("shade(Scheme::{}, {})", found.name.member(), grouped(share))
            }
            Some(Change::Tint(share)) => {
                format!("tint(Scheme::{}, {})", found.name.member(), grouped(share))
            }
        };
        let _: fmt::Result = write!(
            text,
            "\n/// {}.\nconst {}: ChartColour = {value};\n",
            found.words(),
            found.constant()
        );
    }
    let _: fmt::Result = write!(
        text,
        "\n/// Table 6: the colours of data points 1 to 6 of each pattern, from pattern 1.\n\
         pub(super) static PATTERNS: [[ChartColour; 6]; {}] = [\n",
        tables.patterns.len()
    );
    for pattern in &tables.patterns {
        let names: Vec<String> = pattern.iter().copied().map(Colour::constant).collect();
        let line = names.join(", ");
        if line.len() <= 60 {
            let _: fmt::Result = writeln!(text, "    [{line}],");
        } else {
            text.push_str("    [\n");
            for name in &names {
                let _: fmt::Result = writeln!(text, "        {name},");
            }
            text.push_str("    ],\n");
        }
    }
    text.push_str("];\n");
    for ((words, constant), entries) in ELEMENTS.iter().zip(&tables.elements) {
        let _: fmt::Result = write!(
            text,
            "\n/// {words}: its default under each chart style, from style 1.\n\
             pub(super) static {constant}: [Entry; {STYLES}] = "
        );
        if entries.iter().all(|entry| *entry == nothing()) {
            let _: fmt::Result = writeln!(text, "[NOTHING; {STYLES}];");
            continue;
        }
        push_entries(&mut text, entries, 1);
    }
    let _: fmt::Result = write!(
        text,
        "\n/// The font size in points of the text of every element but the chart title under\n\
         /// Microsoft's chart styles, where the chart states none.\n\
         pub(super) const MICROSOFT_SIZE: u32 = {};\n\
         \n\
         /// The font size in points of the chart title under Microsoft's chart styles, where the\n\
         /// chart states none.\n\
         pub(super) const MICROSOFT_TITLE_SIZE: u32 = {};\n",
        tables.chart_size, tables.title_size
    );
    let sets = tables.elements.iter().zip(&tables.microsoft);
    for ((words, constant), (standard, entries)) in ELEMENTS.iter().zip(sets) {
        let _: fmt::Result = write!(
            text,
            "\n/// {words}: its default under each of Microsoft's chart styles, from style {first}.\n\
             pub(super) static MICROSOFT_{constant}: &[Entry; {STYLES}] = "
        );
        if entries == standard {
            let _: fmt::Result = writeln!(text, "&{constant};");
        } else if entries.iter().all(|entry| *entry == nothing()) {
            let _: fmt::Result = writeln!(text, "&[NOTHING; {STYLES}];");
        } else {
            text.push('&');
            push_entries(&mut text, entries, first);
        }
    }
    text
}

/// `entries` as an array, each under a comment with its style, from `first`.
fn push_entries(text: &mut String, entries: &[Entry], first: u8) {
    text.push_str("[\n");
    for (entry, style) in entries.iter().zip(first..) {
        let _: fmt::Result = writeln!(text, "    // Style {style}.");
        if *entry == nothing() {
            text.push_str("    NOTHING,\n");
            continue;
        }
        let width = entry
            .width
            .map_or_else(|| "None".to_owned(), |factor| format!("Some({factor})"));
        let _: fmt::Result = write!(
            text,
            "    Entry {{\n        effect: {},\n        fill: {},\n        line: {},\n        \
             width: {width},\n    }},\n",
            planned(entry.effect),
            planned(entry.fill),
            planned(entry.line),
        );
    }
    text.push_str("];\n");
}

/// `value` with an underscore between each group of three digits: `88_500`.
fn grouped(value: u32) -> String {
    let digits = value.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push('_');
        }
        text.push(digit);
    }
    text
}

/// The entry of an element with no line, no fill and no effect.
const fn nothing() -> Entry {
    let none = Part {
        paint: Paint::Absent,
        strength: Strength::None,
    };
    Entry {
        effect: none,
        fill: none,
        line: none,
        width: None,
    }
}

/// A part as the generated file writes it.
fn planned(part: Part) -> String {
    if matches!(part.strength, Strength::None) {
        return "NONE".to_owned();
    }
    let paint = match part.paint {
        Paint::Absent => "Paint::Absent".to_owned(),
        Paint::Fade(name) => format!("Paint::Fade(Scheme::{})", name.member()),
        Paint::Fixed(found) => format!("Paint::Fixed({})", found.constant()),
        Paint::Pattern(number) => format!("Paint::Pattern({})", number - 1),
    };
    format!("Planned(Strength::{}, {paint})", part.strength.member())
}

/// Each row of Table 1 with its entry under each style, from style 1, as `data` gives them.
fn resolve(data: &Data) -> Result<Vec<Vec<Entry>>> {
    data.table1
        .rows
        .iter()
        .map(|cells| {
            (1..=STYLES)
                .map(|style| entry(data, cells, style))
                .collect::<Result<Vec<Entry>>>()
        })
        .collect()
}

/// The row of `rows` for `style`.
fn row_of<'rows>(rows: &'rows [(&'rows [String], u8)], style: u8) -> Result<(&'rows [String], u8)> {
    rows.get(usize::from(style) - 1)
        .copied()
        .with_context(|| format!("no row for style {style}"))
}

/// Stops where the exception `words` does not say `part`.
fn says(words: &str, part: &str) -> Result<()> {
    if words.contains(part) {
        return Ok(());
    }
    bail!("the exception {words:?} does not say {part:?}")
}

/// Styles as [MS-ODRAWXML] writes them, with the verb it gives them: "styles 1 to 32" and "have",
/// or "style 33" and "has".
fn spelled(text: &str) -> Result<(String, &'static str)> {
    let (low, high) = range(text)?;
    Ok(if low == high {
        (format!("style {low}"), "has")
    } else {
        (format!("styles {low} to {high}"), "have")
    })
}

/// The themed entry a cell writes: "Subtle", "Moderate", "Intense", or none.
fn strength_of(text: &str) -> Result<Strength> {
    Ok(match text {
        "Intense" => Strength::Intense,
        "Moderate" => Strength::Moderate,
        "N/A" | "No Effect" | "No Fill" | "No Line" | "None" => Strength::None,
        "Subtle" => Strength::Subtle,
        other => bail!("{other:?} is no themed entry of the tables"),
    })
}

/// The tables `text` writes, each element's default under each style resolved, once from the
/// standard's tables and once with the exceptions laid over them.
///
/// # Errors
///
/// Text that is not TOML, a table whose cells the generator cannot read, an element Table 1 does
/// not hold in its order, a reference no table answers, or an exception [`exceptions`] refuses.
fn tables(text: &str) -> Result<Tables> {
    let root: toml::Table = text
        .parse()
        .with_context(|| format!("{DATA_PATH} is not TOML"))?;
    let table1 = grid(&root, "table1")?;
    let data = Data {
        arrows: arrows(&root, &table1)?,
        effect: None,
        replaced: Vec::new(),
        table2: grid(&root, "table2")?,
        table3: grid(&root, "table3")?,
        table4: grid(&root, "table4")?,
        table5: grid(&root, "table5")?,
        table6: grid(&root, "table6")?,
        table1,
    };
    let named: Vec<&str> = data.table1.rows.iter().map(|row| first(row)).collect();
    let expected: Vec<&str> = ELEMENTS.iter().map(|(words, _)| *words).collect();
    if named != expected {
        bail!("Table 1's rows are {named:?}, not the elements {expected:?}");
    }
    for grid_of in [&data.table2, &data.table3, &data.table4] {
        for served in grid_of.columns.iter().flat_map(|column| &column.elements) {
            if !expected.contains(&served.as_str()) {
                bail!("a column serves {served}, which is no row of Table 1");
            }
        }
    }
    let colours = patterns(&data.table6)?;
    let elements = resolve(&data)?;
    let Exceptions {
        chart_size,
        effect,
        number,
        replaced,
        title_size,
    } = exceptions(&root, &data)?;
    let microsoft = resolve(&Data {
        effect,
        replaced,
        ..data
    })?;
    for entry_of in elements.iter().chain(&microsoft).flatten() {
        for part_of in [entry_of.effect, entry_of.fill, entry_of.line] {
            if let Paint::Pattern(pattern) = part_of.paint
                && (pattern == 0 || usize::from(pattern) > colours.len())
            {
                bail!("Table 5 names pattern {pattern}, which Table 6 does not give");
            }
        }
    }
    Ok(Tables {
        chart_size,
        elements,
        microsoft,
        number,
        patterns: colours,
        title_size,
    })
}

/// The text `key` of an exception.
fn text_of<'entry>(entry: &'entry toml::Value, key: &str) -> Result<&'entry str> {
    entry
        .get(key)
        .and_then(toml::Value::as_str)
        .with_context(|| format!("an exception of {DATA_PATH} has no text `{key}`"))
}

/// A percent as the tables write it, in thousandths of a percent: 88500 for "88.5".
fn thousandths(text: &str) -> Result<u32> {
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    if !digits(whole) || (!fraction.is_empty() && !digits(fraction)) || fraction.len() > 3 {
        bail!("{text:?} is no percent of the tables");
    }
    let padded = format!("{fraction:0<3}");
    let share = whole.parse::<u32>()? * 1000 + padded.parse::<u32>()?;
    if share > 100_000 {
        bail!("{text:?} is more than 100 percent");
    }
    Ok(share)
}
