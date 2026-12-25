//! The checks of a workbook that no row of the constraint table can say: the order and the places
//! of rows and cells, shared string indices, number cells, merged ranges, the calculation
//! chain, the cells of comments and the shapes of a Strict workbook's comments.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString as _};
use alloc::vec::Vec;
use core::mem;

use officekit_xml::conformance::ConformanceClass;
use officekit_xml::element::{Element, Node};
use officekit_xml::name::Namespace;
use officekit_xml::packaging::package::OpenOptions;
use officekit_xml::packaging::part_name::PartName;
use officekit_xml::packaging::relationship::{RelationshipType, Target};

use super::{PartChecks, Problem, Run, whole_number};
use crate::validation::error::{ErrorCode, Errors, Step};
use crate::validation::schema::simple_types::has_value;
use crate::validation::schema::types::ValueClass;
use crate::validation::validator::package_class;
use crate::xlsx::reference::{Area, CellReference, area, cell, column_name};

const COMMENTS: &str = "WorksheetCommentsPart";
const DRAWING: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const RELATIONSHIPS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const STRINGS: &str = "/WorkbookPart/SharedStringTablePart";

/// What the checks keep across a workbook's parts.
#[derive(Default)]
pub(super) struct BookChecks {
    chain: Vec<ChainEntry>,
    comments: Vec<CommentEntry>,
    /// The cells that hold a formula, by the folded name of their sheet's part.
    formulas: BTreeMap<String, FormulaCells>,
    /// Each sheet's name and its part's folded name, by its `sheetId`; no part when its
    /// relationship names none.
    sheets: BTreeMap<i32, (String, Option<String>)>,
    /// The number of `si` entries, counted on first use.
    strings: Option<usize>,
}

/// An entry of the calculation chain: the cell and the `sheetId` it names.
struct ChainEntry {
    at: CellReference,
    part: PartName,
    path: Vec<Step>,
    sheet: i32,
    shown: String,
}

/// A comment: its cell as written, the shape it names, and where it is.
struct CommentEntry {
    part: PartName,
    path: Vec<Step>,
    /// `None` when its `shapeId` is 0, is no number or is absent.
    shape: Option<u32>,
    shown: String,
}

/// The cells of a sheet that hold a formula.
#[derive(Default)]
struct FormulaCells {
    /// The row and the column of each cell that has an `f`.
    cells: BTreeSet<(u32, u32)>,
    /// The ranges of the array formulas and the data tables.
    ranges: Vec<Area>,
}

struct Merged {
    area: Area,
    path: Vec<Step>,
    shown: String,
}

/// What the checks keep of one part.
#[derive(Default)]
pub(super) struct SheetChecks {
    /// The `i` of the last calculation chain entry that has one.
    chain_sheet: Option<i32>,
    /// The columns of the cells met in the row being walked, in its order.
    columns: Vec<u32>,
    /// The row and the column of each cell a comment met in the part is on.
    commented: BTreeSet<(u32, u32)>,
    formulas: FormulaCells,
    /// The highest of `columns`.
    highest: u32,
    merged: Vec<Merged>,
    /// The `r` of the last row that has one.
    row: Option<u32>,
}

impl FormulaCells {
    /// Keep the formula `formula` of the cell at `at`.
    fn add(&mut self, at: CellReference, formula: &Element) {
        self.cells.insert((at.row, at.column));
        if matches!(attribute(formula, "t"), Some("array" | "dataTable"))
            && let Some(range) = attribute(formula, "ref").and_then(area)
        {
            self.ranges.push(range);
        }
    }

    /// Whether the cell at `at` holds a formula: one of its own, or its part of a range's.
    fn holds(&self, at: CellReference) -> bool {
        self.cells.contains(&(at.row, at.column))
            || self.ranges.iter().any(|range| {
                (range.first_row..=range.last_row).contains(&at.row)
                    && (range.first_column..=range.last_column).contains(&at.column)
            })
    }
}

impl PartChecks<'_, '_> {
    /// Rules 3, 4 and 5: the cell's place in its row. The row itself is shown after its cells.
    fn cell_place(&mut self, element: &Element, parent: Option<&Element>) -> Option<Problem> {
        let shown = attribute(element, "r")?;
        let at = cell(shown)?;
        if let Some(formula) = child(element, "f") {
            self.sheet.formulas.add(at, formula);
        }
        if let Some(row) = parent.and_then(row_number)
            && row != at.row
        {
            return Some(Problem {
                arguments: vec![("cell", shown.to_owned()), ("row", row.to_string())],
                code: ErrorCode::CellOutsideRow,
            });
        }
        let previous = self.sheet.columns.last().copied();
        // A cell right of every cell before it is in order, so only the others are looked up.
        let repeated = at.column <= self.sheet.highest && self.sheet.columns.contains(&at.column);
        self.sheet.columns.push(at.column);
        self.sheet.highest = self.sheet.highest.max(at.column);
        if repeated {
            return Some(Problem {
                arguments: vec![("attribute", "r".to_owned()), ("value", shown.to_owned())],
                code: ErrorCode::DuplicateAttributeValue,
            });
        }
        let before = previous.filter(|column| at.column < *column)?;
        Some(Problem {
            arguments: vec![
                ("cell", shown.to_owned()),
                ("previous", column_name(before).unwrap_or_default()),
            ],
            code: ErrorCode::CellOutOfOrder,
        })
    }

    /// Rules 1 and 7: the cell's stored value read as its type says.
    fn cell_value(&mut self, element: &Element) -> Option<Problem> {
        let value = text(child(element, "v")?);
        match attribute(element, "t").unwrap_or("n") {
            // Excel was not checked on an empty value, so it is no finding.
            "n" if !value.trim().is_empty()
                && !has_value(&ValueClass::Double, &value, self.run.version) =>
            {
                Some(Problem {
                    arguments: vec![
                        (
                            "cell",
                            attribute(element, "r").unwrap_or_default().to_owned(),
                        ),
                        ("value", value),
                    ],
                    code: ErrorCode::NumberCellNotNumber,
                })
            }
            "s" => {
                let index = whole_number(&value)?;
                let count = self.string_items();
                if usize::try_from(index).is_ok_and(|found| found < count) {
                    return None;
                }
                let referenced = self.run.referenced(self.part, self.rule, STRINGS);
                Some(Problem {
                    arguments: vec![
                        ("attribute", "v".to_owned()),
                        ("element", "x:si".to_owned()),
                        ("index", value),
                        (
                            "part",
                            self.run
                                .part_shown(self.part, self.rule, referenced, STRINGS),
                        ),
                    ],
                    code: ErrorCode::IndexedElementNotFound,
                })
            }
            _ => None,
        }
    }

    /// Keep the calculation chain entry for the end of the run; it finds no error here.
    fn chain_entry(&mut self, element: &Element, path: &[Step]) -> Option<Problem> {
        if let Some(sheet) = attribute(element, "i").and_then(whole_number) {
            self.sheet.chain_sheet = Some(sheet);
        }
        let shown = attribute(element, "r")?;
        self.run.workbook.chain.push(ChainEntry {
            at: cell(shown)?,
            part: self.part.clone(),
            path: path.to_vec(),
            sheet: self.sheet.chain_sheet?,
            shown: shown.to_owned(),
        });
        None
    }

    /// Rule 10: a comment on a cell that an earlier comment of the part is on. The comment is kept
    /// for rule 9 either way.
    fn comment_entry(&mut self, element: &Element, path: &[Step]) -> Option<Problem> {
        let shown = attribute(element, "ref")?;
        self.run.workbook.comments.push(CommentEntry {
            part: self.part.clone(),
            path: path.to_vec(),
            shape: attribute(element, "shapeId")
                .and_then(shape_id)
                .filter(|id| *id != 0),
            shown: shown.to_owned(),
        });
        let at = cell(shown)?;
        if self.sheet.commented.insert((at.row, at.column)) {
            return None;
        }
        Some(Problem {
            arguments: vec![("cell", shown.to_owned())],
            code: ErrorCode::TwoCommentsOnOneCell,
        })
    }

    /// Rule 6, and the sheet's formula cells kept for rule 8.
    pub(super) fn finish_sheet(&mut self, errors: &mut Errors) {
        for (first, second) in overlaps(&self.sheet.merged) {
            let (one, other) = (&self.sheet.merged[second], &self.sheet.merged[first]);
            let problem = Problem {
                arguments: vec![("other", other.shown.clone()), ("range", one.shown.clone())],
                code: ErrorCode::OverlappingMergedRanges,
            };
            errors.push(problem.into_error(self.part, &one.path));
        }
        let formulas = mem::take(&mut self.sheet.formulas);
        self.run
            .workbook
            .formulas
            .insert(self.part.folded(), formulas);
    }

    /// Keep the merged range for the end of the part; it finds no error here.
    fn merged_range(&mut self, element: &Element, path: &[Step]) -> Option<Problem> {
        let shown = attribute(element, "ref")?;
        self.sheet.merged.push(Merged {
            area: area(shown)?,
            path: path.to_vec(),
            shown: shown.to_owned(),
        });
        None
    }

    /// Rule 2: the row's `r` above the one before it.
    fn row_place(&mut self, element: &Element) -> Option<Problem> {
        self.sheet.columns.clear();
        self.sheet.highest = 0;
        let row = row_number(element)?;
        let previous = self
            .sheet
            .row
            .replace(row)
            .filter(|before| row <= *before)?;
        Some(Problem {
            arguments: vec![("previous", previous.to_string()), ("row", row.to_string())],
            code: ErrorCode::RowOutOfOrder,
        })
    }

    /// Keep the sheet's part by its `sheetId`; it finds no error here.
    fn sheet_entry(&mut self, element: &Element) -> Option<Problem> {
        let id = attribute(element, "sheetId").and_then(whole_number)?;
        let relationship = element.attribute(&Namespace::from_uri(RELATIONSHIPS), "id");
        let part = self.relationships().iter().find_map(|related| {
            if Some(related.id.as_str()) == relationship
                && let Target::Part(part) = &related.target
            {
                Some(part.folded())
            } else {
                None
            }
        });
        let name = attribute(element, "name").unwrap_or_default().to_owned();
        self.run.workbook.sheets.insert(id, (name, part));
        None
    }

    /// The number of `si` entries of the shared string table, 0 when the workbook has none;
    /// counted once per run.
    fn string_items(&mut self) -> usize {
        if let Some(found) = self.run.workbook.strings {
            return found;
        }
        let count = self
            .run
            .referenced(self.part, self.rule, STRINGS)
            .map_or(0, |(part, _)| self.run.string_items_of(&part));
        self.run.workbook.strings = Some(count);
        count
    }

    /// The checks of one element of a workbook, by its type.
    pub(super) fn workbook_element(
        &mut self,
        type_name: &str,
        (element, parent): (&Element, Option<&Element>),
        path: &[Step],
    ) {
        let problem = match type_name {
            "x:CT_CalcCell/x:c" => self.chain_entry(element, path),
            "x:CT_Cell/x:c" => {
                if let Some(value) = self.cell_value(element) {
                    self.errors.push(value.into_error(self.part, path));
                }
                self.cell_place(element, parent)
            }
            "x:CT_Comment/x:comment" => self.comment_entry(element, path),
            "x:CT_MergeCell/x:mergeCell" => self.merged_range(element, path),
            "x:CT_Row/x:row" => self.row_place(element),
            "x:CT_Sheet/x:sheet" => self.sheet_entry(element),
            _ => None,
        };
        if let Some(found) = problem {
            self.errors.push(found.into_error(self.part, path));
        }
    }
}

impl Run<'_> {
    /// Rule 8: each calculation chain entry whose cell holds no formula. An entry whose `i` is no
    /// sheet's id, or whose sheet relates to no part or to one that does not load, gives none:
    /// another check reports it.
    pub(super) fn finish_chain(&self, errors: &mut Errors) {
        for entry in &self.workbook.chain {
            let Some((name, Some(part))) = self.workbook.sheets.get(&entry.sheet) else {
                continue;
            };
            let walked = self.workbook.formulas.get(part);
            if walked.is_none_or(|formulas| formulas.holds(entry.at)) {
                continue;
            }
            let problem = Problem {
                arguments: vec![("cell", entry.shown.clone()), ("sheet", name.clone())],
                code: ErrorCode::CalculationChainCellWithoutFormula,
            };
            errors.push(problem.into_error(&entry.part, &entry.path));
        }
    }

    /// Rule 9: in a Strict workbook, each comment whose shape no drawing of its sheet holds. A
    /// comments part no sheet relates to, or whose sheet's drawing does not load, gives none.
    pub(super) fn finish_comments(&mut self, errors: &mut Errors) {
        if package_class(self.package) != Some(ConformanceClass::Strict) {
            return;
        }
        let mut drawn: BTreeMap<String, Option<BTreeSet<u32>>> = BTreeMap::new();
        for entry in mem::take(&mut self.workbook.comments) {
            let Some(shapes) = drawn
                .entry(entry.part.folded())
                .or_insert_with(|| self.shapes_beside(&entry.part))
            else {
                continue;
            };
            let shape = match entry.shape {
                Some(id) if shapes.contains(&id) => continue,
                Some(id) => format!("the shape {id}, which no drawing of its sheet holds"),
                None => "no shape".to_owned(),
            };
            let problem = Problem {
                arguments: vec![("cell", entry.shown), ("shape", shape)],
                code: ErrorCode::CommentWithoutShape,
            };
            errors.push(problem.into_error(&entry.part, &entry.path));
        }
    }

    /// The ids of the shapes a drawing part holds, in either branch of a markup compatibility
    /// block too; `None` when the part does not load.
    fn shape_ids_of(&mut self, part: &PartName) -> Option<BTreeSet<u32>> {
        let package = self.package;
        let tree = self
            .trees
            .entry(part.folded())
            .or_insert_with(|| package.load_tree(part, OpenOptions::default()).ok())
            .as_ref()?;
        let drawing = Namespace::from_uri(DRAWING);
        let mut ids = BTreeSet::new();
        let mut open = vec![&tree.root];
        while let Some(element) = open.pop() {
            if &*element.name.local == "cNvPr" && element.name.namespace == drawing {
                ids.extend(attribute(element, "id").and_then(shape_id));
            }
            open.extend(element.child_elements());
        }
        Some(ids)
    }

    /// The ids of the shapes in the drawings of the sheets that relate to the comments part
    /// `comments`; `None` when no sheet does, or when a drawing of one does not load.
    fn shapes_beside(&mut self, comments: &PartName) -> Option<BTreeSet<u32>> {
        let mut found = None;
        for (sheet, rule) in self.parts {
            if !rule.children.iter().any(|child| child.name == COMMENTS) {
                continue;
            }
            let Ok(related) = self.package.related(Some(sheet)) else {
                continue;
            };
            let holds = related.iter().any(|one| {
                RelationshipType::COMMENTS.matches(&one.type_uri)
                    && matches!(&one.target, Target::Part(part) if part.folded() == comments.folded())
            });
            if !holds {
                continue;
            }
            let shapes = found.get_or_insert_with(BTreeSet::new);
            for one in related {
                if !RelationshipType::DRAWING.matches(&one.type_uri) {
                    continue;
                }
                let Target::Part(drawing) = one.target else {
                    return None;
                };
                shapes.extend(self.shape_ids_of(&drawing)?);
            }
        }
        found
    }

    fn string_items_of(&mut self, part: &PartName) -> usize {
        let package = self.package;
        self.trees
            .entry(part.folded())
            .or_insert_with(|| package.load_tree(part, OpenOptions::default()).ok())
            .as_ref()
            .map_or(0, |tree| {
                tree.root
                    .child_elements()
                    .filter(|item| &*item.name.local == "si")
                    .count()
            })
    }
}

fn attribute<'element>(element: &'element Element, local: &str) -> Option<&'element str> {
    element.attribute(&Namespace::None, local)
}

fn child<'element>(element: &'element Element, local: &str) -> Option<&'element Element> {
    element
        .child_elements()
        .find(|found| &*found.name.local == local && found.name.namespace == element.name.namespace)
}

/// Each merged range that overlaps an earlier one of the file, once, as the places of the
/// earliest it overlaps and its own.
fn overlaps(merged: &[Merged]) -> Vec<(usize, usize)> {
    let mut order: Vec<usize> = (0..merged.len()).collect();
    order.sort_by_key(|index| merged[*index].area.first_row);
    let mut open: Vec<usize> = Vec::new();
    let mut found: BTreeMap<usize, usize> = BTreeMap::new();
    for index in order {
        let own = merged[index].area;
        open.retain(|other| merged[*other].area.last_row >= own.first_row);
        for other in &open {
            let held = merged[*other].area;
            if held.first_column <= own.last_column && own.first_column <= held.last_column {
                let (first, second) = (index.min(*other), index.max(*other));
                let earliest = found.entry(second).or_insert(first);
                *earliest = first.min(*earliest);
            }
        }
        open.push(index);
    }
    found
        .into_iter()
        .map(|(second, first)| (first, second))
        .collect()
}

fn row_number(row: &Element) -> Option<u32> {
    attribute(row, "r")?.trim().parse().ok()
}

fn shape_id(text: &str) -> Option<u32> {
    text.trim().parse().ok()
}

fn text(element: &Element) -> String {
    element
        .children
        .iter()
        .filter_map(|node| {
            if let Node::CData(held) | Node::Text(held) = node {
                Some(held.as_str())
            } else {
                None
            }
        })
        .collect()
}
