//! The conditional formats and the data validations an insert or a delete moves, those of the
//! sheets' extension lists among them. One formula of such a rule stands for every cell of its
//! range, so a rule is split into one per group of cells that need the same formula.

#[cfg(test)]
mod tests;

use alloc::collections::{BTreeMap, BTreeSet};
use core::iter;
use std::time::SystemTime;

use officekit_xml::element::{Element, Node};
use officekit_xml::name::Namespace;
use officekit_xml::packaging::part_name::PartName;

use super::{Sheets, last_line, range_text, refused, shifted, span, with_span};
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::text::child_text;
use crate::edit::tree::{Loc, S, at_mut, attribute, is_named, locations, set_attribute};
use crate::edit::workbook::cells::one;
use crate::edit::workbook::reference::{Sheet, area_text};
use crate::edit::workbook::{children_mut, related_parts, sheet_children};
use crate::parts::{pivot_table, styles};
use crate::xlsx::Xlsx;
use crate::xlsx::formula::same_name;
use crate::xlsx::formula::shift::{Axis, Change, Edit, Refusal, moved_text, named_lines, shift};
use crate::xlsx::reference::{Area, CellReference, area, cell};

pub const X14: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
pub const XM: &str = "http://schemas.microsoft.com/office/excel/2006/main";
const XR: &str = "http://schemas.microsoft.com/office/spreadsheetml/2014/revision";

/// The elements that go with the last rule they hold.
const LISTS: [(&str, &str); 5] = [
    (S, "dataValidations"),
    (S, "ext"),
    (S, "extLst"),
    (X14, "conditionalFormattings"),
    (X14, "dataValidations"),
];

/// The elements of a rule whose text is a formula.
const TEXTS: [(&str, &str); 4] = [(S, "formula"), (S, "formula1"), (S, "formula2"), (XM, "f")];

/// What the copies of a sheet's rules take from the workbook: a differential format and an id each.
struct Copies<'session> {
    /// The new id for each old one and the number of its copy: the two rules of a pair ask alike.
    ids: BTreeMap<(String, usize), String>,
    now: SystemTime,
    session: &'session mut Session<Xlsx>,
    styles: Option<PartName>,
}

impl Copies<'_> {
    /// Give the rules of `copy`, copy number `number` of a conditional format, their own
    /// differential formats and ids; `shown` is its first cell.
    fn complete(
        &mut self,
        copy: &mut Element,
        number: usize,
        shown: &str,
    ) -> Result<(), EditError> {
        let places: Vec<Loc> = locations(copy).into_iter().map(|(loc, _)| loc).collect();
        for loc in places {
            let Some(element) = at_mut(copy, &loc) else {
                continue;
            };
            if is_named(element, S, "cfRule") {
                if let Some(held) = attribute(element, "", "dxfId")
                    && let Some(added) = self.format(held)?
                {
                    set_attribute(element, "", "", "dxfId", &added.to_string());
                }
            } else if is_named(element, X14, "cfRule") {
                if let Some(held) = attribute(element, "", "id") {
                    let id = self.id(held, number, shown)?;
                    set_attribute(element, "", "", "id", &id);
                }
            } else if is_named(element, X14, "id") {
                let id = self.id(&child_text(element), number, shown)?;
                element.children = vec![Node::Text(id)];
            } else {
                // Nothing else of a rule is its own.
            }
        }
        Ok(())
    }

    /// The index of a copy of the differential format `index`, put at the end of the list; `None`
    /// when the workbook has no such format.
    fn format(&mut self, index: &str) -> Result<Option<usize>, EditError> {
        let Some(part) = &self.styles else {
            return Ok(None);
        };
        let formats: Vec<&Element> = sheet_children(&self.session.read(part)?.root, "dxfs")
            .filter(|format| is_named(format, S, "dxf"))
            .collect();
        let count = formats.len();
        let Some(copy) = index
            .trim()
            .parse::<usize>()
            .ok()
            .and_then(|place| formats.get(place))
            .map(|format| (*format).clone())
        else {
            return Ok(None);
        };
        let root = &mut self.session.tree(part)?.root;
        if let Some(list) = children_mut(root, "dxfs").next() {
            list.children.push(Node::Element(copy));
            if attribute(list, "", "count").is_some() {
                set_attribute(list, "", "", "count", &(count + 1).to_string());
            }
        }
        Ok(Some(count))
    }

    /// The id copy number `number` of the rule `old` takes.
    fn id(&mut self, old: &str, number: usize, shown: &str) -> Result<String, EditError> {
        let key = (folded(old), number);
        if let Some(id) = self.ids.get(&key) {
            return Ok(id.clone());
        }
        let id = self
            .session
            .new_guid(self.now, &format!("conditional format {shown}"))?;
        self.ids.insert(key, id.clone());
        Ok(id)
    }
}

/// A `conditionalFormatting` or a `dataValidation`, of the sheet or of its extension list.
struct Holder<'tree> {
    areas: Vec<Area>,
    element: &'tree Element,
    formulas: Vec<String>,
    /// The ids that tie its rules to those of the other list.
    ids: Vec<String>,
    loc: Loc,
}

/// Cells that need one formula: their areas after the change, and their formulas, written for the
/// first cell of the first area.
#[derive(Clone, Debug, PartialEq)]
struct Piece {
    areas: Vec<Area>,
    formulas: Vec<String>,
}

/// A rule to write anew: its place, itself, and the pieces it is split into, none when its every
/// cell is deleted.
struct Plan {
    element: Element,
    loc: Loc,
    pieces: Vec<Piece>,
}

/// The new number of the first rule, in document order, that had each old priority: of the sheet's
/// own rules, and of those of its extension list.
#[derive(Default)]
struct Renumbered {
    extension: BTreeMap<i64, usize>,
    own: BTreeMap<i64, usize>,
}

/// A rule before the change, to work out what its cells hold after it.
struct Rule<'rule> {
    change: Change<'rule>,
    formulas: &'rule [String],
    /// Whether its cells stand on the changed sheet.
    is_moved: bool,
    /// The cell its formulas are written for.
    origin: CellReference,
    /// The sheet it stands on.
    own: &'rule str,
}

impl Rule<'_> {
    /// The bands of `strip` along the changed axis whose cells need one formula; single lines
    /// where each line needs its own, as when an area's end is deleted.
    fn bands(&self, strip: Area, starts: &BTreeSet<i64>) -> Result<Vec<(u32, u32)>, Refusal> {
        let mut found = Vec::new();
        for (first, last) in bands(span(self.change.axis, strip), starts) {
            if first == last || self.is_alike(strip, first, last)? {
                found.push((first, last));
            } else {
                found.extend((first..=last).map(|line| (line, line)));
            }
        }
        Ok(found)
    }

    /// The formulas the cell `at` holds after the change.
    fn formulas_at(&self, at: CellReference) -> Result<Vec<String>, Refusal> {
        carried(self.formulas, self.origin, at)?
            .iter()
            .map(|text| shift(text, Some(self.own), &self.change))
            .collect()
    }

    /// Whether the lines `first` and `last` of `strip` need one formula, as those between them do
    /// then.
    fn is_alike(&self, strip: Area, first: u32, last: u32) -> Result<bool, Refusal> {
        let from = corner(with_span(self.change.axis, strip, (first, first)));
        let to = corner(with_span(self.change.axis, strip, (last, last)));
        let Some((new_from, new_to)) = self.place(from).zip(self.place(to)) else {
            return Ok(true);
        };
        Ok(carried(&self.formulas_at(from)?, new_from, new_to)? == self.formulas_at(to)?)
    }

    /// Where the cell `at` goes; `None` when it is deleted or pushed off the sheet.
    fn place(&self, at: CellReference) -> Option<CellReference> {
        if self.is_moved {
            self.change.place(at)
        } else {
            Some(at)
        }
    }

    /// The lines of `axis` a band can start at: those from which on a cell, or one it reads, is
    /// treated in another way than on the line before.
    fn starts(&self, axis: Axis) -> Result<BTreeSet<i64>, Refusal> {
        let mut named = Vec::new();
        for text in self.formulas {
            named.extend(named_lines(text, axis).map_err(Refusal::Unread)?);
        }
        let last = i64::from(last_line(axis));
        let mut read = BTreeSet::from([1, last + 1]);
        let mut starts = BTreeSet::new();
        if axis == self.change.axis {
            let edges = match self.change.edit {
                Edit::Delete { at, count } => [i64::from(at), i64::from(at) + i64::from(count)],
                Edit::Insert { at, count } => [i64::from(at), last + 1 - i64::from(count)],
            };
            starts.extend(edges);
            read.extend(edges);
            // An area that reaches an edge of the sheet is not moved as another is.
            read.extend([2, last]);
            // Where a relative end passes an absolute one, the area's first end becomes its last.
            for (line, _) in named.iter().filter(|(_, is_absolute)| *is_absolute) {
                read.extend([i64::from(*line), i64::from(*line) + 1]);
            }
        }
        let (own, _) = span(axis, one((self.origin.row, self.origin.column)));
        for (line, _) in named.iter().filter(|(_, is_absolute)| !is_absolute) {
            let distance = i64::from(*line) - i64::from(own);
            starts.extend(read.iter().map(|start| start - distance));
        }
        Ok(starts)
    }

    /// Add the cells of `strip`, a part of one area of the rule, to `pieces`; `held` counts the
    /// areas each piece had before that area.
    fn take(
        &self,
        strip: Area,
        starts: &BTreeSet<i64>,
        held: &[usize],
        pieces: &mut Vec<Piece>,
    ) -> Result<(), Refusal> {
        let axis = self.change.axis;
        let edge = last_line(axis);
        let mut end = None;
        let mut left = self.bands(strip, starts)?;
        left.reverse();
        while let Some(band) = left.pop() {
            let cells = with_span(axis, strip, band);
            let last = corner(with_span(axis, strip, (band.1, band.1)));
            let Some((new_first, new_last)) = self.place(corner(cells)).zip(self.place(last))
            else {
                continue;
            };
            let formulas = self.formulas_at(corner(cells))?;
            let found = piece_of(pieces, new_first, &formulas)?;
            if band.0 < band.1 && found != piece_of(pieces, new_last, &self.formulas_at(last)?)? {
                // A piece whose formula leaves the sheet in some of these cells fits those alone.
                let middle = band.0 + (band.1 - band.0) / 2;
                left.extend([(middle + 1, band.1), (band.0, middle)]);
                continue;
            }
            let index = found.unwrap_or(pieces.len());
            if found.is_none() {
                pieces.push(Piece {
                    areas: Vec::new(),
                    formulas,
                });
            }
            let from = held.get(index).copied().unwrap_or(0);
            let (start, _) = span(axis, one((new_first.row, new_first.column)));
            let (mut stop, _) = span(axis, one((new_last.row, new_last.column)));
            if self.is_moved
                && let Edit::Insert { at, count } = self.change.edit
                && band.1 + 1 == at
            {
                stop = stop.saturating_add(count).min(edge);
            }
            join(
                &mut pieces[index].areas,
                from,
                with_span(axis, strip, (start, stop)),
            );
            end = Some((index, from, stop));
        }
        let (first, last) = span(axis, strip);
        // An area of several lines that reaches the sheet's edge still does after a delete.
        if self.is_moved
            && first != last
            && last == edge
            && let Some((index, from, stop)) = end
            && stop < edge
        {
            join(
                &mut pieces[index].areas,
                from,
                with_span(axis, strip, (stop + 1, edge)),
            );
        }
        Ok(())
    }
}

/// Move the conditional formats and data validations of every sheet, each split into one rule per
/// group of cells that need the same formula.
///
/// # Errors
///
/// [`EditError::Blocked`], naming the range of a rule whose formula cannot be moved.
pub fn change(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    change: &Change<'_>,
    now: SystemTime,
) -> Result<(), EditError> {
    for sheet in iter::once(&book.changed).chain(&book.others) {
        let plans = plans(&session.read(&sheet.part)?.root, sheet, change)?;
        if !plans.is_empty() {
            write(session, sheet, plans, now)?;
        }
    }
    Ok(())
}

/// Whether `element` is a conditional format or a data validation, of a sheet or of its extension
/// list.
pub fn is_rule(element: &Element) -> bool {
    is_format(element)
        || is_named(element, S, "dataValidation")
        || is_named(element, X14, "dataValidation")
}

/// `lines` cut before each of `starts`.
fn bands((first, last): (u32, u32), starts: &BTreeSet<i64>) -> Vec<(u32, u32)> {
    let cuts: Vec<u32> = starts
        .iter()
        .filter_map(|start| u32::try_from(*start).ok())
        .filter(|start| first < *start && *start <= last)
        .collect();
    let ends = cuts.iter().map(|start| start - 1).chain([last]);
    iter::once(first)
        .chain(cuts.iter().copied())
        .zip(ends)
        .collect()
}

/// `formulas`, which the cell `from` holds, as the cell `to` holds them.
fn carried(
    formulas: &[String],
    from: CellReference,
    to: CellReference,
) -> Result<Vec<String>, Refusal> {
    if from == to {
        return Ok(formulas.to_vec());
    }
    let columns = i64::from(to.column) - i64::from(from.column);
    let rows = i64::from(to.row) - i64::from(from.row);
    formulas
        .iter()
        .map(|text| moved_text(text, columns, rows).map_err(Refusal::Unread))
        .collect()
}

/// The top-left cell of `cells`.
const fn corner(cells: Area) -> CellReference {
    CellReference::new(cells.first_column, cells.first_row)
}

fn folded(id: &str) -> String {
    id.trim().to_ascii_uppercase()
}

/// The formula `element` of a rule holds: its text, or the value of a threshold; `None` for an
/// element that holds none.
pub fn formula_of(element: &Element) -> Option<String> {
    let text = if is_named(element, S, "cfvo") {
        attribute(element, "", "val")?.to_owned()
    } else if TEXTS
        .iter()
        .any(|(uri, local)| is_named(element, uri, local))
    {
        child_text(element)
    } else {
        return None;
    };
    (!text.trim().is_empty()).then_some(text)
}

/// The number of the group of each of `holders`: tied conditional formats over the same cells are
/// one group.
fn groups(holders: &[Holder<'_>]) -> Vec<usize> {
    let mut groups: Vec<usize> = (0..holders.len()).collect();
    let mut owners: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (index, holder) in holders.iter().enumerate() {
        for id in &holder.ids {
            let tied = owners.entry(id).or_default();
            if let Some(other) = tied
                .iter()
                .find(|other| holders[**other].areas == holder.areas)
            {
                let (old, new) = (groups[index], groups[*other]);
                for group in groups.iter_mut().filter(|group| **group == old) {
                    *group = new;
                }
            }
            tied.push(index);
        }
    }
    groups
}

/// The conditional formats and data validations of the sheet `root` that hold cells, in document
/// order, the formulas of each read.
fn holders<'tree>(
    root: &'tree Element,
    sheet: &Sheet,
    change: &Change<'_>,
) -> Result<Vec<Holder<'tree>>, EditError> {
    let mut found = Vec::new();
    for (loc, element) in outside_cells(root) {
        if !is_rule(element) {
            continue;
        }
        let stated = range_of(element).unwrap_or_default();
        let areas: Vec<Area> = stated
            .split_whitespace()
            .map(area)
            .collect::<Option<_>>()
            .unwrap_or_default();
        let shown = || shown(sheet, &areas);
        let inner = locations(element);
        let formulas: Vec<String> = inner
            .iter()
            .filter_map(|(_, held)| formula_of(held))
            .collect();
        for text in &formulas {
            let is_moved = shifted(text, Some(&sheet.name), change, shown)?.is_some();
            if is_moved && areas.is_empty() {
                return Err(EditError::Blocked {
                    range: sheet.name.clone(),
                    reason: format!("holds the formula `{text}` for cells that cannot be read"),
                });
            }
        }
        if !areas.is_empty() {
            found.push(Holder {
                areas,
                element,
                formulas,
                ids: inner.iter().filter_map(|(_, held)| own_id(held)).collect(),
                loc,
            });
        }
    }
    Ok(found)
}

/// Whether `element` is a conditional format of either list.
fn is_format(element: &Element) -> bool {
    is_named(element, S, "conditionalFormatting") || is_named(element, X14, "conditionalFormatting")
}

/// Add `cells` to `areas`, as one with those from the place `from` on that they touch.
fn join(areas: &mut Vec<Area>, from: usize, cells: Area) {
    let mut index = areas.len();
    areas.push(cells);
    while let Some(other) =
        (from..areas.len()).find(|other| *other != index && touch(areas[*other], areas[index]))
    {
        let (low, high) = (index.min(other), index.max(other));
        let (one, two) = (areas[low], areas[high]);
        areas[low] = Area::new(
            one.first_column.min(two.first_column),
            one.first_row.min(two.first_row),
            one.last_column.max(two.last_column),
            one.last_row.max(two.last_row),
        );
        areas.remove(high);
        index = low;
    }
}

/// Every element under the sheet `root` but its cells, with its place, in document order.
pub fn outside_cells(root: &Element) -> impl Iterator<Item = (Loc, &Element)> {
    root.children
        .iter()
        .enumerate()
        .filter_map(|(index, node)| {
            if let Node::Element(child) = node
                && !is_named(child, S, "sheetData")
            {
                Some((index, child))
            } else {
                None
            }
        })
        .flat_map(|(index, child)| {
            locations(child).into_iter().map(move |(mut loc, element)| {
                loc.insert(0, index);
                (loc, element)
            })
        })
}

/// The id `element` gives a rule: an `x14:cfRule`'s own, or the `x14:id` a rule of the sheet names
/// its partner with.
fn own_id(element: &Element) -> Option<String> {
    if is_named(element, X14, "cfRule") {
        attribute(element, "", "id").map(folded)
    } else if is_named(element, X14, "id") {
        Some(folded(&child_text(element)))
    } else {
        None
    }
}

/// The place in `pieces` of the first one whose formulas are `formulas` in the cell `at`.
fn piece_of(
    pieces: &[Piece],
    at: CellReference,
    formulas: &[String],
) -> Result<Option<usize>, Refusal> {
    for (index, piece) in pieces.iter().enumerate() {
        if let Some(first) = piece.areas.first()
            && carried(&piece.formulas, corner(*first), at)? == formulas
        {
            return Ok(Some(index));
        }
    }
    Ok(None)
}

/// What `change` makes of each rule of the sheet `root` that it does not leave as it is, in
/// document order.
fn plans(root: &Element, sheet: &Sheet, change: &Change<'_>) -> Result<Vec<Plan>, EditError> {
    let is_moved = same_name(&sheet.name, change.sheet);
    let holders = holders(root, sheet, change)?;
    let mut members: BTreeMap<usize, Vec<&Holder<'_>>> = BTreeMap::new();
    for (holder, group) in holders.iter().zip(groups(&holders)) {
        members.entry(group).or_default().push(holder);
    }
    let mut plans = Vec::new();
    for group in members.values() {
        let formulas: Vec<String> = group
            .iter()
            .flat_map(|holder| holder.formulas.iter().cloned())
            .collect();
        let Some(areas) = group.first().map(|holder| &holder.areas) else {
            continue;
        };
        if !is_moved && !formulas.iter().any(|text| text.contains('!')) {
            continue;
        }
        let pieces = split(areas, &formulas, &sheet.name, change)
            .map_err(|refusal| refused(shown(sheet, areas), &refusal))?;
        let mut done = 0;
        for holder in group {
            let end = done + holder.formulas.len();
            let own: Vec<Piece> = pieces
                .iter()
                .map(|piece| Piece {
                    areas: piece.areas.clone(),
                    formulas: piece.formulas[done..end].to_vec(),
                })
                .collect();
            done = end;
            let is_kept = matches!(own.as_slice(), [piece]
                if piece.areas == holder.areas && piece.formulas == holder.formulas);
            if !is_kept {
                plans.push(Plan {
                    element: holder.element.clone(),
                    loc: holder.loc.clone(),
                    pieces: own,
                });
            }
        }
    }
    plans.sort_by(|one, other| one.loc.cmp(&other.loc));
    Ok(plans)
}

/// The cells the rule `element` states it is for.
fn range_of(element: &Element) -> Option<String> {
    attribute(element, "", "sqref")
        .map(str::to_owned)
        .or_else(|| {
            element
                .child_elements()
                .find(|held| is_named(held, XM, "sqref"))
                .map(child_text)
        })
}

/// Give the conditional formats of the pivot tables of `sheet` the new priorities of the rules they
/// name. One that names no rule stays.
fn rename_pivot_rules(
    session: &mut Session<Xlsx>,
    sheet: &PartName,
    renumbered: &Renumbered,
) -> Result<(), EditError> {
    for part in related_parts(session, sheet, &pivot_table::RELATIONSHIP_TYPE) {
        let mut renamed: Vec<(Loc, usize)> = Vec::new();
        for (loc, element) in locations(&session.read(&part)?.root) {
            let numbers = if is_named(element, S, "conditionalFormat") {
                &renumbered.own
            } else if is_named(element, X14, "conditionalFormat") {
                &renumbered.extension
            } else {
                continue;
            };
            if let Some(old) =
                attribute(element, "", "priority").and_then(|text| text.trim().parse::<i64>().ok())
                && let Some(new) = numbers.get(&old)
                && i64::try_from(*new) != Ok(old)
            {
                renamed.push((loc, *new));
            }
        }
        if !renamed.is_empty() {
            let root = &mut session.tree(&part)?.root;
            for (loc, new) in renamed {
                if let Some(format) = at_mut(root, &loc) {
                    set_attribute(format, "", "", "priority", &new.to_string());
                }
            }
        }
    }
    Ok(())
}

/// Number the conditional formatting rules of the sheet `root`, of both lists, from 1 on in the
/// order of their priorities; two of one priority keep their order in the document, and a tied pair
/// of one priority keeps one. Returns what each old priority became.
fn renumber(root: &mut Element) -> Renumbered {
    let mut rules: Vec<(i64, Option<String>, Loc)> = outside_cells(root)
        .filter(|(_, element)| is_named(element, S, "cfRule") || is_named(element, X14, "cfRule"))
        .filter_map(|(loc, element)| {
            let priority = attribute(element, "", "priority")?.trim().parse().ok()?;
            let id = locations(element)
                .into_iter()
                .find_map(|(_, held)| own_id(held));
            Some((priority, id, loc))
        })
        .collect();
    rules.sort_by_key(|(priority, _, _)| *priority);
    let mut pairs: BTreeMap<(i64, String), usize> = BTreeMap::new();
    let mut last = 0;
    let mut renumbered = Renumbered::default();
    for (priority, id, loc) in rules {
        let mut next = || {
            last += 1;
            last
        };
        let number = match id {
            Some(tie) => *pairs.entry((priority, tie)).or_insert_with(next),
            None => next(),
        };
        if let Some(rule) = at_mut(root, &loc) {
            set_attribute(rule, "", "", "priority", &number.to_string());
            let numbers = if is_named(rule, X14, "cfRule") {
                &mut renumbered.extension
            } else {
                &mut renumbered.own
            };
            numbers.entry(priority).or_insert(number);
        }
    }
    renumbered
}

/// Put `elements` in the place of the rule at `loc`, and count its list anew; a list left empty
/// goes, with the extension that held it.
fn replace(root: &mut Element, loc: &[usize], elements: Vec<Element>) {
    let Some((index, mut place)) = loc.split_last() else {
        return;
    };
    if let Some(list) = at_mut(root, place) {
        list.children
            .splice(*index..=*index, elements.into_iter().map(Node::Element));
    }
    while let Some((own, parent)) = place.split_last() {
        let Some(list) = at_mut(root, place) else {
            return;
        };
        if !LISTS.iter().any(|(uri, local)| is_named(list, uri, local)) {
            return;
        }
        let count = list.child_elements().count();
        if count > 0 {
            if attribute(list, "", "count").is_some() {
                set_attribute(list, "", "", "count", &count.to_string());
            }
            return;
        }
        if let Some(holder) = at_mut(root, parent) {
            holder.children.remove(*own);
        }
        place = parent;
    }
}

/// `areas` of `sheet` as a refusal names them.
fn shown(sheet: &Sheet, areas: &[Area]) -> String {
    let Some((first, rest)) = areas.split_first() else {
        return sheet.name.clone();
    };
    iter::once(sheet.shown(*first))
        .chain(rest.iter().map(|cells| area_text(*cells)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The rule over `areas`, whose `formulas` are written for the first cell of the first area, after
/// `change`: one piece per group, the one that holds the range's first cell first. `own` is the
/// sheet the rule stands on.
///
/// The cells are worked out by bands of lines that need one formula, one cell of each.
fn split(
    areas: &[Area],
    formulas: &[String],
    own: &str,
    change: &Change<'_>,
) -> Result<Vec<Piece>, Refusal> {
    let Some(first) = areas.first() else {
        return Ok(Vec::new());
    };
    let rule = Rule {
        change: *change,
        formulas,
        is_moved: same_name(own, change.sheet),
        origin: corner(*first),
        own,
    };
    let across = match change.axis {
        Axis::Columns => Axis::Rows,
        Axis::Rows => Axis::Columns,
    };
    let starts = rule.starts(change.axis)?;
    let across_starts = rule.starts(across)?;
    let mut pieces: Vec<Piece> = Vec::new();
    for cells in areas {
        let held: Vec<usize> = pieces.iter().map(|piece| piece.areas.len()).collect();
        for lines in bands(span(across, *cells), &across_starts) {
            rule.take(
                with_span(across, *cells, lines),
                &starts,
                &held,
                &mut pieces,
            )?;
        }
    }
    Ok(pieces)
}

/// Whether two areas side by side make one.
const fn touch(one: Area, other: Area) -> bool {
    let same_rows = one.first_row == other.first_row && one.last_row == other.last_row;
    let same_columns =
        one.first_column == other.first_column && one.last_column == other.last_column;
    (same_rows
        && (one.last_column + 1 == other.first_column || other.last_column + 1 == one.first_column))
        || (same_columns
            && (one.last_row + 1 == other.first_row || other.last_row + 1 == one.first_row))
}

/// Write `plans` into `sheet`.
fn write(
    session: &mut Session<Xlsx>,
    sheet: &Sheet,
    plans: Vec<Plan>,
    now: SystemTime,
) -> Result<(), EditError> {
    let is_copied = plans
        .iter()
        .any(|plan| plan.pieces.len() > 1 && is_format(&plan.element));
    let mut copies = Copies {
        ids: BTreeMap::new(),
        now,
        styles: session.related(&styles::RELATIONSHIP_TYPE)?,
        session,
    };
    let mut written = Vec::with_capacity(plans.len());
    for plan in plans {
        let mut elements = Vec::with_capacity(plan.pieces.len());
        for (number, piece) in plan.pieces.iter().enumerate() {
            let mut element = plan.element.clone();
            write_piece(&mut element, piece);
            if number > 0 {
                element.attributes.retain(|held| {
                    &*held.name.local != "uid" || held.name.namespace != Namespace::from_uri(XR)
                });
                if is_format(&element)
                    && let Some(first) = piece.areas.first()
                {
                    let place = corner(*first);
                    let named = sheet.shown(one((place.row, place.column)));
                    copies.complete(&mut element, number, &named)?;
                }
            }
            elements.push(element);
        }
        written.push((plan.loc, elements));
    }
    let root = &mut copies.session.tree(&sheet.part)?.root;
    // From the last on, so that the places of those before still hold.
    for (loc, elements) in written.into_iter().rev() {
        replace(root, &loc, elements);
    }
    if is_copied {
        let renumbered = renumber(root);
        rename_pivot_rules(copies.session, &sheet.part, &renumbered)?;
    }
    Ok(())
}

/// Give `element` of a rule the formula `text` where [`formula_of`] reads it.
pub fn write_formula(element: &mut Element, text: &str) {
    if is_named(element, S, "cfvo") {
        set_attribute(element, "", "", "val", text);
    } else {
        element.children = vec![Node::Text(text.to_owned())];
    }
}

/// Give the rule `element` the cells and the formulas of `piece`.
fn write_piece(element: &mut Element, piece: &Piece) {
    let stated = range_of(element).unwrap_or_default();
    let whole_lines = stated
        .split_whitespace()
        .find(|part| part.split(':').any(|end| cell(end).is_none()))
        .unwrap_or("A1");
    let range = piece
        .areas
        .iter()
        .map(|cells| range_text(*cells, whole_lines))
        .collect::<Vec<_>>()
        .join(" ");
    if attribute(element, "", "sqref").is_some() {
        set_attribute(element, "", "", "sqref", &range);
    } else if let Some(held) = element.children.iter_mut().find_map(|node| {
        if let Node::Element(child) = node
            && is_named(child, XM, "sqref")
        {
            Some(child)
        } else {
            None
        }
    }) {
        held.children = vec![Node::Text(range)];
    } else {
        // A rule that states no cells is not written.
    }
    let places: Vec<Loc> = locations(element)
        .into_iter()
        .filter(|(_, held)| formula_of(held).is_some())
        .map(|(loc, _)| loc)
        .collect();
    for (loc, text) in places.iter().zip(&piece.formulas) {
        if let Some(held) = at_mut(element, loc) {
            write_formula(held, text);
        }
    }
}
