//! The text a reader sees: a paragraph's text joined from its runs, search over it, and the outline
//! of a Word document.

use alloc::collections::BTreeMap;

use officekit_xml::conformance::ConformanceClass;
use officekit_xml::element::{Element, Node};
use officekit_xml::name::Namespace;
use officekit_xml::packaging::part_name::PartName;
use regex::{Regex, RegexBuilder};
use serde_json::{Value, json};

use super::EditError;
use super::address::{Address, Position};
use super::tree::{A, Loc, MC, W, at, attribute, is_named, is_on, is_w, locations, path_of};

const WORDPROCESSING_DRAWING: &str =
    "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";

/// What to search for.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Query {
    /// Whether upper and lower case differ.
    pub case_sensitive: bool,
    /// Whether a workbook's formulas are searched too; a Word document has none.
    pub formulas: bool,
    /// Whether `text` is a regular expression, in the syntax of the `regex` crate.
    pub regex: bool,
    /// The text or the expression.
    pub text: String,
}

/// One match: where it starts and ends, and its paragraph.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Match {
    /// The position just after the match's last character.
    pub end: Position,
    /// Whether any of the match is hidden text (`w:vanish`).
    pub hidden: bool,
    /// The paragraph that holds the match.
    pub paragraph: Address,
    /// The paragraph's whole text.
    pub paragraph_text: String,
    /// The position of the match's first character.
    pub start: Position,
    /// The matched text.
    pub text: String,
}

/// One entry of the outline.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct OutlineEntry {
    /// The element: the heading paragraph, the table, the drawing, or the paragraph that ends the
    /// section.
    pub address: Address,
    /// What it is.
    pub kind: OutlineKind,
    /// Its text: the heading's, the first row's cells joined with ` | `, the picture's
    /// description, or empty for a section break.
    pub text: String,
}

/// What an outline entry is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum OutlineKind {
    /// A paragraph whose style or own properties give it an outline level; `level` counts from
    /// 1.
    Heading {
        /// The level, 1 for the top.
        level: u8,
    },
    /// A picture.
    Picture,
    /// The end of a section other than the last.
    SectionBreak,
    /// A table.
    Table,
}

/// Whose runs a paragraph holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextMarkup {
    /// `a:p` of `a:r`, `a:br` and `a:fld`.
    Drawing,
    /// `w:p` of `w:r`.
    Word,
}

/// One run's share of a paragraph's text.
#[derive(Clone, Debug)]
pub struct RunText {
    pub hidden: bool,
    pub len: usize,
    pub loc: Loc,
    /// Where the run's text starts in the paragraph's, in `char`s.
    pub start: usize,
}

/// A paragraph's text as the reader sees it, the runs it comes from, and where each range marker sits.
#[derive(Clone, Debug, Default)]
pub struct ParagraphText {
    /// Each range start or end met, its place and the `char` index it sits before.
    pub markers: Vec<(Loc, usize)>,
    pub runs: Vec<RunText>,
    pub text: String,
}

impl Query {
    /// The expression that finds the query's matches.
    ///
    /// # Errors
    ///
    /// [`EditError::Query`] for a regular expression that does not compile.
    pub(super) fn expression(&self) -> Result<Regex, EditError> {
        let pattern = if self.regex {
            self.text.clone()
        } else {
            regex::escape(&self.text)
        };
        RegexBuilder::new(&pattern)
            .case_insensitive(!self.case_sensitive)
            .build()
            .map_err(|error| EditError::Query(error.to_string()))
    }

    /// A search for `text`, case-insensitive and not a regular expression.
    #[must_use = "this only builds the value"]
    pub fn new(text: &str) -> Self {
        Self {
            case_sensitive: false,
            formulas: false,
            regex: false,
            text: text.to_owned(),
        }
    }

    /// The same search, with `case_sensitive` and `regex` set.
    #[must_use = "this only builds the value"]
    pub const fn with(mut self, case_sensitive: bool, regex: bool) -> Self {
        self.case_sensitive = case_sensitive;
        self.regex = regex;
        self
    }

    /// The same search, reading formulas too when `formulas` is set.
    #[must_use = "this only builds the value"]
    pub const fn with_formulas(mut self, formulas: bool) -> Self {
        self.formulas = formulas;
        self
    }
}

impl Match {
    /// The match as JSON.
    #[must_use = "this only returns the value"]
    pub fn to_json(&self) -> Value {
        json!({
            "paragraph": self.paragraph.to_string(),
            "start": self.start.to_json(),
            "end": self.end.to_json(),
            "text": self.text,
            "hidden": self.hidden,
            "paragraph_text": self.paragraph_text,
        })
    }
}

impl OutlineEntry {
    /// The entry as JSON.
    #[must_use = "this only returns the value"]
    pub fn to_json(&self) -> Value {
        let (kind, level) = match self.kind {
            OutlineKind::Heading { level } => ("heading", Some(level)),
            OutlineKind::Picture => ("picture", None),
            OutlineKind::SectionBreak => ("section_break", None),
            OutlineKind::Table => ("table", None),
        };
        let mut value =
            json!({ "address": self.address.to_string(), "kind": kind, "text": self.text });
        if let (Some(heading), Value::Object(object)) = (level, &mut value) {
            object.insert("level".to_owned(), json!(heading));
        }
        value
    }
}

impl RunText {
    /// Whether any of the run's text is in the characters `from..to` of the paragraph's.
    pub const fn overlaps(&self, from: usize, to: usize) -> bool {
        self.start < to && from < self.start + self.len
    }
}

impl ParagraphText {
    /// The `char` index in the paragraph's text of `offset` in the run at `run`.
    pub fn index_of(&self, run: &[usize], offset: usize) -> Option<usize> {
        let found = self.runs.iter().find(|found| found.loc == run)?;
        (offset <= found.len).then_some(found.start + offset)
    }

    /// The position of `char` index `index`: in the run that holds that character, or, for the
    /// paragraph's end, after the last run's text.
    pub fn position_at(&self, index: usize, end: bool) -> Option<(Loc, usize)> {
        let found = self.runs.iter().filter(|run| run.len > 0).find(|run| {
            if end {
                run.start < index && index <= run.start + run.len
            } else {
                run.start <= index && index < run.start + run.len
            }
        });
        if let Some(run) = found {
            return Some((run.loc.clone(), index - run.start));
        }
        let last = self.runs.iter().rev().find(|run| run.len > 0)?;
        (index >= last.start + last.len).then(|| (last.loc.clone(), last.len))
    }
}

impl TextMarkup {
    /// Whether `element` is a paragraph of this markup.
    pub fn is_paragraph(self, element: &Element) -> bool {
        match self {
            Self::Drawing => is_named(element, A, "p"),
            Self::Word => is_w(element, "p"),
        }
    }
}

/// The text of the paragraph at `paragraph` under `root`.
pub fn paragraph_text(markup: TextMarkup, root: &Element, paragraph: &[usize]) -> ParagraphText {
    let mut text = ParagraphText::default();
    if let Some(element) = at(root, paragraph) {
        let loc = paragraph.to_vec();
        match markup {
            TextMarkup::Drawing => collect_drawing(element, &loc, &mut text),
            TextMarkup::Word => collect(element, &loc, &mut text),
        }
    }
    text
}

fn collect(element: &Element, loc: &Loc, text: &mut ParagraphText) {
    for (index, node) in element.children.iter().enumerate() {
        let Node::Element(child) = node else {
            continue;
        };
        let mut inner = loc.clone();
        inner.push(index);
        if is_w(child, "r") {
            let (run_text, hidden) = run_text(child);
            let len = run_text.chars().count();
            text.runs.push(RunText {
                hidden,
                len,
                loc: inner,
                start: text.text.chars().count(),
            });
            text.text.push_str(&run_text);
        } else if is_range_marker(child) {
            text.markers.push((inner, text.text.chars().count()));
        } else if skipped(child) {
            // Deleted or moved-away text, properties, nested paragraphs and alternate content.
        } else {
            collect(child, &inner, text);
        }
    }
}

/// The text of the `a:p` at `loc`: `a:r` and `a:fld` give their `a:t`, `a:br` a line break.
fn collect_drawing(paragraph: &Element, loc: &Loc, text: &mut ParagraphText) {
    for (index, node) in paragraph.children.iter().enumerate() {
        let Node::Element(child) = node else {
            continue;
        };
        let shown: String = if is_named(child, A, "br") {
            "\n".to_owned()
        } else if is_named(child, A, "r") || is_named(child, A, "fld") {
            child
                .child_elements()
                .filter(|inner| is_named(inner, A, "t"))
                .map(child_text)
                .collect()
        } else {
            continue;
        };
        let mut inner = loc.clone();
        inner.push(index);
        text.runs.push(RunText {
            hidden: false,
            len: shown.chars().count(),
            loc: inner,
            start: text.text.chars().count(),
        });
        text.text.push_str(&shown);
    }
}

/// Whether `element` is a range start or end a paragraph's text keeps the place of.
pub fn is_range_marker(element: &Element) -> bool {
    element.name.namespace == Namespace::from_uri(W)
        && matches!(
            &*element.name.local,
            "bookmarkStart" | "bookmarkEnd" | "commentRangeStart" | "commentRangeEnd"
        )
}

fn skipped(element: &Element) -> bool {
    is_named(element, MC, "AlternateContent")
        || (element.name.namespace == Namespace::from_uri(W)
            && matches!(
                &*element.name.local,
                "del" | "moveFrom" | "p" | "pPr" | "txbxContent" | "rPr"
            ))
}

/// A run's text as Word shows it, and whether the run is hidden.
pub fn run_text(run: &Element) -> (String, bool) {
    let mut text = String::new();
    let mut hidden = false;
    for child in run.child_elements() {
        if child.name.namespace != Namespace::from_uri(W) {
            continue;
        }
        match &*child.name.local {
            "t" => text.push_str(&child_text(child)),
            "tab" | "ptab" => text.push('\t'),
            "br" | "cr" => text.push('\n'),
            "noBreakHyphen" => text.push('\u{2011}'),
            "rPr" => {
                hidden = child
                    .child_elements()
                    .find(|property| is_w(property, "vanish"))
                    .is_some_and(|vanish| is_on(attribute(vanish, W, "val")));
            }
            _ => {}
        }
    }
    (text, hidden)
}

/// The text nodes of `element`, joined.
pub fn child_text(element: &Element) -> String {
    element
        .children
        .iter()
        .filter_map(|node| {
            if let Node::Text(text) | Node::CData(text) = node {
                Some(text.as_str())
            } else {
                None
            }
        })
        .collect()
}

/// The places of the paragraphs under `root` whose text search reads, in document order; the
/// fallback copies of alternate content are left out.
pub fn paragraphs(markup: TextMarkup, root: &Element) -> Vec<Loc> {
    let mut found = Vec::new();
    walk_paragraphs(markup, root, &mut Vec::new(), &mut found);
    found
}

fn walk_paragraphs(markup: TextMarkup, element: &Element, loc: &mut Loc, found: &mut Vec<Loc>) {
    for (index, node) in element.children.iter().enumerate() {
        let Node::Element(child) = node else {
            continue;
        };
        if is_named(child, MC, "Fallback") {
            continue;
        }
        loc.push(index);
        if markup.is_paragraph(child) {
            found.push(loc.clone());
        }
        walk_paragraphs(markup, child, loc, found);
        loc.pop();
    }
}

/// Every match of `expression` in `text`, as `char` ranges.
pub fn find_all(expression: &Regex, text: &str) -> Vec<(usize, usize)> {
    let starts: Vec<usize> = text.char_indices().map(|(byte, _)| byte).collect();
    let char_at = |byte: usize| starts.partition_point(|start| *start < byte);
    expression
        .find_iter(text)
        .filter(|found| !found.is_empty())
        .map(|found| (char_at(found.start()), char_at(found.end())))
        .collect()
}

/// Every match of `query` in the paragraph at `paragraph` under `root`, the root of `part`.
///
/// # Errors
///
/// [`EditError::Query`] for a regular expression that does not compile.
pub fn matches(
    query: &Query,
    markup: TextMarkup,
    (part, root, class): (&PartName, &Element, ConformanceClass),
    paragraph: &[usize],
) -> Result<Vec<Match>, EditError> {
    let shown = paragraph_text(markup, root, paragraph);
    let address = |loc: &[usize]| Address::new(part.clone(), path_of(root, loc, class));
    Ok(find_all(&query.expression()?, &shown.text)
        .into_iter()
        .filter_map(|(start, end)| {
            let (start_run, start_offset) = shown.position_at(start, false)?;
            let (end_run, end_offset) = shown.position_at(end, true)?;
            Some(Match {
                end: Position::new(address(&end_run), end_offset),
                hidden: shown
                    .runs
                    .iter()
                    .any(|run| run.hidden && run.overlaps(start, end)),
                paragraph: address(paragraph),
                paragraph_text: shown.text.clone(),
                start: Position::new(address(&start_run), start_offset),
                text: shown.text.chars().skip(start).take(end - start).collect(),
            })
        })
        .collect())
}

/// The outline level each paragraph style of the styles part `styles` gives, through its
/// `w:basedOn` chain; `None` for a style that gives none.
pub fn style_levels(styles: Option<&Element>) -> BTreeMap<String, u8> {
    let mut own = BTreeMap::new();
    let mut based = BTreeMap::new();
    for style in styles.into_iter().flat_map(Element::child_elements) {
        if !is_w(style, "style") {
            continue;
        }
        let Some(id) = attribute(style, W, "styleId") else {
            continue;
        };
        if let Some(level) = style
            .child_elements()
            .find(|child| is_w(child, "pPr"))
            .and_then(outline_level)
        {
            own.insert(id.to_owned(), level);
        }
        if let Some(parent) = style
            .child_elements()
            .find(|child| is_w(child, "basedOn"))
            .and_then(|child| attribute(child, W, "val"))
        {
            based.insert(id.to_owned(), parent.to_owned());
        }
    }
    let mut levels = BTreeMap::new();
    for id in based.keys().chain(own.keys()) {
        let mut current = id.clone();
        for _ in 0_u8..16 {
            if let Some(level) = own.get(&current) {
                levels.insert(id.clone(), *level);
                break;
            }
            match based.get(&current) {
                Some(parent) => current.clone_from(parent),
                None => break,
            }
        }
    }
    levels.retain(|_, level| *level < 9);
    levels
}

/// The `w:outlineLvl` value of paragraph properties.
pub fn outline_level(properties: &Element) -> Option<u8> {
    properties
        .child_elements()
        .find(|child| is_w(child, "outlineLvl"))
        .and_then(|child| attribute(child, W, "val"))
        .and_then(|value| value.parse().ok())
}

/// The outline of the body `body`, the entries' places under the part root.
pub fn outline(
    root: &Element,
    body: &[usize],
    levels: &BTreeMap<String, u8>,
) -> Vec<(Loc, OutlineKind, String)> {
    let mut entries = Vec::new();
    if let Some(element) = at(root, body) {
        outline_into(root, element, &body.to_vec(), levels, &mut entries);
    }
    entries
}

fn outline_into(
    root: &Element,
    container: &Element,
    loc: &Loc,
    levels: &BTreeMap<String, u8>,
    entries: &mut Vec<(Loc, OutlineKind, String)>,
) {
    for (index, node) in container.children.iter().enumerate() {
        let Node::Element(child) = node else {
            continue;
        };
        let mut inner = loc.clone();
        inner.push(index);
        if is_w(child, "p") {
            paragraph_entries(root, child, &inner, levels, entries);
        } else if is_w(child, "tbl") {
            entries.push((
                inner.clone(),
                OutlineKind::Table,
                first_row_text(root, child, &inner),
            ));
            outline_into(root, child, &inner, levels, entries);
        } else if child.name.namespace == Namespace::from_uri(W)
            && matches!(
                &*child.name.local,
                "tr" | "tc" | "sdt" | "sdtContent" | "customXml"
            )
        {
            outline_into(root, child, &inner, levels, entries);
        } else {
            // Not a block or a block container.
        }
    }
}

fn paragraph_entries(
    root: &Element,
    paragraph: &Element,
    loc: &Loc,
    levels: &BTreeMap<String, u8>,
    entries: &mut Vec<(Loc, OutlineKind, String)>,
) {
    let properties = paragraph.child_elements().find(|child| is_w(child, "pPr"));
    let own = properties
        .and_then(outline_level)
        .filter(|level| *level < 9);
    let styled = properties
        .and_then(|found| found.child_elements().find(|child| is_w(child, "pStyle")))
        .and_then(|style| attribute(style, W, "val"))
        .and_then(|id| levels.get(id).copied());
    if let Some(level) = own.or(styled) {
        entries.push((
            loc.clone(),
            OutlineKind::Heading { level: level + 1 },
            paragraph_text(TextMarkup::Word, root, loc).text,
        ));
    }
    for (inner, element) in locations(paragraph) {
        if is_w(element, "drawing") {
            let mut whole = loc.clone();
            whole.extend(inner);
            entries.push((whole, OutlineKind::Picture, picture_description(element)));
        }
    }
    if properties.is_some_and(|found| found.child_elements().any(|child| is_w(child, "sectPr"))) {
        entries.push((loc.clone(), OutlineKind::SectionBreak, String::new()));
    }
}

/// A drawing's `wp:docPr` description, else its name.
fn picture_description(drawing: &Element) -> String {
    locations(drawing)
        .into_iter()
        .find(|(_, found)| is_named(found, WORDPROCESSING_DRAWING, "docPr"))
        .and_then(|(_, found)| {
            found
                .attribute(&Namespace::None, "descr")
                .filter(|text| !text.is_empty())
                .or_else(|| found.attribute(&Namespace::None, "name"))
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

fn first_row_text(root: &Element, table: &Element, loc: &Loc) -> String {
    let Some((row_index, row)) = table.children.iter().enumerate().find_map(|(index, node)| {
        if let Node::Element(child) = node
            && is_w(child, "tr")
        {
            Some((index, child))
        } else {
            None
        }
    }) else {
        return String::new();
    };
    let mut cells = Vec::new();
    for (cell_index, node) in row.children.iter().enumerate() {
        let Node::Element(cell) = node else {
            continue;
        };
        if !is_w(cell, "tc") {
            continue;
        }
        let mut cell_loc = loc.clone();
        cell_loc.extend([row_index, cell_index]);
        let texts: Vec<String> = paragraphs(TextMarkup::Word, cell)
            .into_iter()
            .map(|inner| {
                let mut whole = cell_loc.clone();
                whole.extend(inner);
                paragraph_text(TextMarkup::Word, root, &whole).text
            })
            .collect();
        cells.push(texts.join(" "));
    }
    cells.join(" | ")
}
