//! What names a sheet: every place of the workbook that holds a formula, a link to cells or a
//! sheet's plain name, for a rename to write and a delete to look at.

use alloc::collections::BTreeSet;
use core::iter;

use officekit_xml::element::Element;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::Target;

use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::text::child_text;
use crate::edit::tree::{Loc, R, S, at_mut, attribute, is_named, locations, set_attribute};
use crate::edit::workbook::cells::cells;
use crate::edit::workbook::lines::drawn::{ATTRIBUTES, TEXTS, XVML, holds_formula};
use crate::edit::workbook::lines::formats::{formula_of, outside_cells, write_formula};
use crate::edit::workbook::lines::parts_of_type;
use crate::edit::workbook::lines::refusals::{C, CHART_FORMULAS};
use crate::edit::workbook::tables::COLUMN_FORMULAS;
use crate::edit::workbook::{child_place, number};
use crate::parts::{
    chart, chart_drawing, chartsheet, connections, control_properties, dialogsheet, drawings,
    extended_chart, international_macro_sheet, macro_sheet, pivot_table_cache_definition,
    slicer_cache, table_definition, time_line_cache, vml_drawing, volatile_dependencies, worksheet,
};
use crate::xlsx::Xlsx;
use crate::xlsx::formula::shift::renamed;
use crate::xlsx::formula::{Expression, ParseError, parse_defined_name, same_name};

/// The content types of the parts that can name a sheet, besides the workbook part.
const READ: [&str; 13] = [
    chart::CONTENT_TYPE,
    chart_drawing::CONTENT_TYPE,
    chartsheet::CONTENT_TYPE,
    connections::CONTENT_TYPE,
    control_properties::CONTENT_TYPE,
    dialogsheet::CONTENT_TYPE,
    drawings::CONTENT_TYPE,
    extended_chart::CONTENT_TYPE,
    international_macro_sheet::CONTENT_TYPE,
    macro_sheet::CONTENT_TYPE,
    pivot_table_cache_definition::CONTENT_TYPE,
    table_definition::CONTENT_TYPE,
    worksheet::CONTENT_TYPE,
];

/// How a text names a sheet.
#[derive(Clone, Copy)]
enum Form {
    /// As a formula does.
    Formula,
    /// As a formula does, in a text that need not be one.
    Link,
    /// By its name alone, with no quotes.
    Sheet,
}

/// Where an element holds a text.
#[derive(Clone, Copy)]
enum Slot {
    Attribute(&'static str),
    /// Where [`write_formula`] writes it.
    Formula,
    /// After the `#` of a relationship's target, its spaces written `%20` or as they are.
    Target {
        is_encoded: bool,
    },
}

/// What a delete takes with a sheet, which may name it.
#[derive(Default)]
pub struct Inside {
    /// The folded names of the sheet's part and of the parts only it relates.
    parts: BTreeSet<String>,
    /// The sheet's place, which the names scoped to it state.
    position: Option<u32>,
}

/// A text of the workbook that can name a sheet.
pub struct Naming {
    form: Form,
    /// Whether it is in a chart or a pivot cache, which no operation writes.
    is_fixed: bool,
    loc: Loc,
    part: PartName,
    slot: Slot,
    text: String,
}

/// What an element holds: where, how it names a sheet, whether it is fixed, and the text.
type Held = (Slot, Form, bool, String);

impl Inside {
    fn holds(&self, part: &PartName) -> bool {
        self.parts.contains(&part.folded())
    }

    /// What goes with the sheet at `position`, whose part is `sheet`: the parts
    /// [`Session::remove_part`] removes with it.
    pub fn of(
        session: &Session<Xlsx>,
        sheet: Option<&PartName>,
        position: u32,
    ) -> Result<Self, EditError> {
        let mut inside = Self {
            parts: sheet.map(PartName::folded).into_iter().collect(),
            position: Some(position),
        };
        let package = session.file().package();
        let sources: Vec<Option<PartName>> = iter::once(None)
            .chain(package.part_names()?.into_iter().map(Some))
            .collect();
        let related: Vec<(Option<String>, BTreeSet<String>)> = sources
            .iter()
            .map(|source| {
                let targets = package
                    .relationships_of(source.as_ref())
                    .into_iter()
                    .filter_map(|related| match related.ok()?.target {
                        Target::Part(part) => Some(part.folded()),
                        Target::External(_) | _ => None,
                    })
                    .collect();
                (source.as_ref().map(PartName::folded), targets)
            })
            .collect();
        loop {
            let is_in = |source: &Option<String>| {
                source
                    .as_ref()
                    .is_some_and(|name| inside.parts.contains(name))
            };
            let (own, others): (Vec<_>, Vec<_>) =
                related.iter().partition(|(source, _)| is_in(source));
            let added: Vec<String> = own
                .into_iter()
                .flat_map(|(_, targets)| targets)
                .filter(|name| !inside.parts.contains(*name))
                .filter(|name| !others.iter().any(|(_, targets)| targets.contains(*name)))
                .cloned()
                .collect();
            if added.is_empty() {
                return Ok(inside);
            }
            inside.parts.extend(added);
        }
    }
}

impl Naming {
    pub const fn is_fixed(&self) -> bool {
        self.is_fixed
    }

    /// Whether the text is a link that names `sheet` with no quotes where a formula needs them:
    /// `Q1 sales!A1` reads as two names.
    fn is_unquoted_link(&self, sheet: &str) -> bool {
        matches!(self.form, Form::Link)
            && self
                .text
                .rsplit_once('!')
                .is_some_and(|(name, _)| same_name(name, sheet))
    }

    /// Whether the text names `sheet`, or one of the tables `tables`; `None` when it cannot be read
    /// and may.
    pub fn names(&self, sheet: &str, tables: &[String]) -> Option<bool> {
        if matches!(self.form, Form::Sheet) {
            return Some(same_name(&self.text, sheet));
        }
        let read = || -> Result<bool, ParseError> {
            let expression = parse_defined_name(&self.text)?;
            Ok(names(&self.text, sheet)?
                || tables.iter().any(|table| reads_table(&expression, table)))
        };
        match read() {
            Ok(true) => Some(true),
            Ok(false) if self.is_unquoted_link(sheet) => None,
            Err(_) if matches!(self.form, Form::Formula) || holds(&self.text, sheet) => None,
            Ok(false) | Err(_) => Some(false),
        }
    }

    pub const fn part(&self) -> &PartName {
        &self.part
    }

    /// The part of the text, and its place there.
    pub fn place(self) -> (PartName, Loc) {
        (self.part, self.loc)
    }

    /// Give the sheet `old` its name `new` in the text under `root`, the root of the part.
    pub fn rename(&self, root: &mut Element, old: &str, new: &str) {
        let written = match self.form {
            Form::Sheet => same_name(&self.text, old).then(|| new.to_owned()),
            Form::Formula | Form::Link => renamed(&self.text, old, new).ok(),
        };
        let Some((text, element)) = written
            .filter(|text| *text != self.text)
            .zip(at_mut(root, &self.loc))
        else {
            return;
        };
        match self.slot {
            Slot::Attribute(name) => set_attribute(element, "", "", name, &text),
            Slot::Formula => write_formula(element, &text),
            Slot::Target { is_encoded } => {
                let place = if is_encoded {
                    text.replace(' ', "%20")
                } else {
                    text
                };
                set_attribute(element, "", "", "Target", &format!("#{place}"));
            }
        }
    }
}

/// Every text outside `inside` that can name a sheet.
pub fn namings(session: &mut Session<Xlsx>, inside: &Inside) -> Result<Vec<Naming>, EditError> {
    let main = session.file().workbook_part().clone();
    let mut found = of_part(session, &main, inside)?;
    for content_type in READ {
        for part in parts_of_type(session, content_type)? {
            if inside.holds(&part) {
                continue;
            }
            found.extend(of_part(session, &part, inside)?);
            if [drawings::CONTENT_TYPE, chart_drawing::CONTENT_TYPE].contains(&content_type) {
                found.extend(links(session, &part)?);
            }
        }
    }
    for part in parts_of_type(session, vml_drawing::CONTENT_TYPE)? {
        // A VML part with no formula is not parsed, so one that is not well-formed refuses nothing.
        if !inside.holds(&part) && holds_formula(session, &part)? {
            found.extend(of_part(session, &part, inside)?);
        }
    }
    Ok(found)
}

/// The elements outside `inside` that name by its id the sheet of the id `sheet`, or one of the
/// tables of the ids `tables`: those of the volatile dependencies, of slicers and of timelines.
pub fn listed(
    session: &mut Session<Xlsx>,
    inside: &Inside,
    sheet: u32,
    tables: &[u32],
) -> Result<Vec<(PartName, Loc)>, EditError> {
    let mut found = Vec::new();
    for content_type in [
        slicer_cache::CONTENT_TYPE,
        time_line_cache::CONTENT_TYPE,
        volatile_dependencies::CONTENT_TYPE,
    ] {
        for part in parts_of_type(session, content_type)? {
            if inside.holds(&part) {
                continue;
            }
            for (loc, element) in locations(&session.read(&part)?.root) {
                let states = |name: &str| attribute(element, "", name).and_then(number);
                let is_naming = match &*element.name.local {
                    "pivotTable" => states("tabId") == Some(sheet),
                    "tableSlicerCache" => states("tableId").is_some_and(|id| tables.contains(&id)),
                    "tr" => states("s") == Some(sheet),
                    _ => false,
                };
                if is_naming {
                    found.push((part.clone(), loc));
                }
            }
        }
    }
    Ok(found)
}

/// What `element` holds that can name a sheet.
fn held(element: &Element) -> Vec<Held> {
    let own = |name: &'static str, form: Form, is_fixed: bool| {
        attribute(element, "", name)
            .map(|text| (Slot::Attribute(name), form, is_fixed, text.to_owned()))
    };
    let is = |local: &str| is_named(element, S, local);
    let is_text = is("definedName")
        || COLUMN_FORMULAS.iter().any(|local| is(local))
        || TEXTS.iter().any(|local| is_named(element, XVML, local));
    let is_chart = CHART_FORMULAS
        .iter()
        .flat_map(|(_, holders)| *holders)
        .any(|(uri, local)| is_named(element, uri, local));
    let text = if is_text || is_chart {
        Some(child_text(element))
    } else {
        formula_of(element)
    };
    let mut found: Vec<Held> = text
        .map(|formula| (Slot::Formula, Form::Formula, is_chart, formula))
        .into_iter()
        .collect();
    found.extend(
        ATTRIBUTES
            .iter()
            .filter(|(uri, local, _)| is_named(element, uri, local))
            .map(|(_, _, name)| *name)
            .chain(["textlink"])
            .filter_map(|name| own(name, Form::Formula, false)),
    );
    if is_named(element, C, "pivotSource") {
        // `[Book.xlsx]Sheet1!PivotTable1`, whose book is this one.
        found.extend(
            element
                .child_elements()
                .filter(|name| is_named(name, C, "name"))
                .map(|name| {
                    let stated = child_text(name);
                    let place = stated
                        .rsplit_once(']')
                        .map_or(&*stated, |(_, place)| place)
                        .to_owned();
                    (Slot::Formula, Form::Link, true, place)
                }),
        );
    }
    // With a relationship, the element names a place of another file.
    if attribute(element, R, "id").is_none() {
        if is("hyperlink") {
            found.extend(own("location", Form::Link, false));
        } else if is("parameter") {
            found.extend(own("cell", Form::Link, false));
        } else if is("dataRef") || is("rangeSet") || is("worksheetSource") {
            let is_fixed = !is("dataRef");
            found.extend(own("sheet", Form::Sheet, is_fixed));
            found.extend(own("name", Form::Link, is_fixed));
        } else {
            // Nothing else names a sheet.
        }
    }
    found.retain(|(_, _, _, held_text)| !held_text.trim().is_empty());
    found
}

/// Whether `text` holds the name `sheet` anywhere, in any case.
fn holds(text: &str, sheet: &str) -> bool {
    text.to_lowercase().contains(&sheet.to_lowercase())
}

/// The places of the workbook that the relationships of `drawing` name after a `#`.
fn links(session: &mut Session<Xlsx>, drawing: &PartName) -> Result<Vec<Naming>, EditError> {
    let part = PartName::new(&drawing.relationships_part())?;
    if !session.file().package().contains(&part) {
        return Ok(Vec::new());
    }
    Ok(locations(&session.read(&part)?.root)
        .into_iter()
        .filter_map(|(loc, relationship)| {
            let text = attribute(relationship, "", "Target")?.strip_prefix('#')?;
            Some(Naming {
                form: Form::Link,
                is_fixed: false,
                loc,
                part: part.clone(),
                slot: Slot::Target {
                    is_encoded: text.contains("%20"),
                },
                text: text.replace("%20", " "),
            })
        })
        .collect())
}

/// Whether `formula` names the sheet `sheet`: renaming it would change the text.
fn names(formula: &str, sheet: &str) -> Result<bool, ParseError> {
    Ok(renamed(formula, sheet, &format!("{sheet}_"))? != formula)
}

/// Every text of `part` that can name a sheet, but the names scoped to the sheet of `inside`.
fn of_part(
    session: &mut Session<Xlsx>,
    part: &PartName,
    inside: &Inside,
) -> Result<Vec<Naming>, EditError> {
    let root = &session.read(part)?.root;
    let naming = |loc: Loc, (slot, form, is_fixed, text): Held| Naming {
        form,
        is_fixed,
        loc,
        part: part.clone(),
        slot,
        text,
    };
    let mut found = Vec::new();
    if let Some(data) = child_place(root, "sheetData") {
        for (_, [row, column], cell) in cells(root) {
            if let Some((index, formula)) = child_place(cell, "f").zip(super::child(cell, "f")) {
                let text = child_text(formula);
                if !text.trim().is_empty() {
                    let formula_held = (Slot::Formula, Form::Formula, false, text);
                    found.push(naming(vec![data, row, column, index], formula_held));
                }
            }
        }
    }
    for (loc, element) in iter::once((Vec::new(), root)).chain(outside_cells(root)) {
        let is_inside = inside.position.is_some()
            && is_named(element, S, "definedName")
            && attribute(element, "", "localSheetId").and_then(number) == inside.position;
        if !is_inside {
            found.extend(
                held(element)
                    .into_iter()
                    .map(|text| naming(loc.clone(), text)),
            );
        }
    }
    Ok(found)
}

/// Whether the formula tree `expression` reads the table `table` by its name.
fn reads_table(expression: &Expression, table: &str) -> bool {
    let reads = |held: &Expression| reads_table(held, table);
    match expression {
        Expression::Array(rows) => rows.iter().flatten().any(reads),
        Expression::Call {
            arguments,
            name: _name,
        } => arguments.iter().flatten().any(reads),
        Expression::Infix {
            left,
            operator: _operator,
            right,
        } => reads(left) || reads(right),
        Expression::Name(name) => same_name(name, table),
        Expression::Postfix {
            operand,
            operator: _operator,
        } => reads(operand),
        Expression::Prefix {
            operand,
            operator: _operator,
        } => reads(operand),
        Expression::StructuredReference {
            items: _items,
            table: read,
        } => read.as_deref().is_some_and(|name| same_name(name, table)),
        Expression::Error(_)
        | Expression::Logical(_)
        | Expression::Number(_)
        | Expression::Reference(_)
        | Expression::Text(_) => false,
    }
}
