//! The formulas an insert or a delete moves: those of the cells of every sheet, their shared groups
//! grouped again, and the defined names.

use alloc::collections::BTreeMap;
use core::iter;

use officekit_xml::element::{Element, Node};
use officekit_xml::packaging::part_name::PartName;

use super::{Sheets, range_text, refused, shifted, span, with_span};
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::text::child_text;
use crate::edit::tree::{Loc, S, at, at_mut, attribute, is_named, set_attribute};
use crate::edit::workbook::cells::{Place, cells, drop_attributes, one};
use crate::edit::workbook::child_place;
use crate::edit::workbook::reference::{Sheet, area_text};
use crate::xlsx::Xlsx;
use crate::xlsx::formula::ParseError;
use crate::xlsx::formula::shift::{Change, Group, Refusal, moved_text, regrouped, shift};
use crate::xlsx::reference::{Area, CellReference, area, cell};

/// The cells of a shared group, each with the place of its `f` and the `f`.
type Members<'tree> = BTreeMap<Place, (Loc, &'tree Element)>;

/// What an element that holds a formula is to hold.
#[derive(Default)]
struct Rewrite {
    /// The attributes set, or removed for `None`.
    attributes: Vec<(&'static str, Option<String>)>,
    loc: Loc,
    /// The new text; `None` keeps the one there.
    text: Option<String>,
}

impl Rewrite {
    fn apply(self, root: &mut Element) {
        let Some(element) = at_mut(root, &self.loc) else {
            return;
        };
        for (name, value) in self.attributes {
            if let Some(written) = value {
                set_attribute(element, "", "", name, &written);
            } else {
                drop_attributes(element, &[name]);
            }
        }
        if let Some(text) = self.text {
            element.children = if text.is_empty() {
                Vec::new()
            } else {
                vec![Node::Text(text)]
            };
        }
    }

    /// The formula at `loc` as the ordinary formula `text`.
    fn ordinary(loc: &Loc, text: String) -> Self {
        Self {
            attributes: vec![("t", None), ("ref", None), ("si", None)],
            loc: loc.clone(),
            text: Some(text),
        }
    }
}

/// Move the formulas of every sheet's cells and of the defined names. The cells themselves stay
/// where they are.
///
/// # Errors
///
/// [`EditError::Blocked`], naming the cell or the name whose formula cannot be moved.
pub fn change(
    session: &mut Session<Xlsx>,
    book: &Sheets,
    change: &Change<'_>,
) -> Result<(), EditError> {
    for sheet in iter::once(&book.changed).chain(&book.others) {
        let is_changed = sheet.part == book.changed.part;
        let rewrites = of_cells(&session.read(&sheet.part)?.root, sheet, is_changed, change)?;
        apply(session, &sheet.part, rewrites)?;
    }
    let main = session.file().workbook_part().clone();
    let rewrites = of_names(&session.read(&main)?.root, change)?;
    apply(session, &main, rewrites)
}

/// Make `rewrites` in `part`, which is left alone when there are none.
fn apply(
    session: &mut Session<Xlsx>,
    part: &PartName,
    rewrites: Vec<Rewrite>,
) -> Result<(), EditError> {
    if !rewrites.is_empty() {
        let root = &mut session.tree(part)?.root;
        for rewrite in rewrites {
            rewrite.apply(root);
        }
    }
    Ok(())
}

/// The distance from `from` to `to`, in columns and in rows.
fn distance(from: CellReference, to: CellReference) -> (i64, i64) {
    (
        i64::from(to.column) - i64::from(from.column),
        i64::from(to.row) - i64::from(from.row),
    )
}

/// The cells of `definition` and `others`, whose places stay, grouped by their formula after
/// `change`; `None` when no formula changes. `own` is the sheet they stand on.
fn grouped_in_place(
    definition: &(CellReference, String),
    others: &[CellReference],
    own: &str,
    change: &Change<'_>,
) -> Result<Option<Vec<Group>>, Refusal> {
    let (from, formula) = definition;
    let mut groups: Vec<Group> = Vec::new();
    let mut is_moved = false;
    for place in iter::once(from).chain(others) {
        let text = if place == from {
            formula.clone()
        } else {
            text_at(definition, *place).map_err(Refusal::Unread)?
        };
        let after = shift(&text, Some(own), change)?;
        is_moved |= after != text;
        let mut joined = None;
        // Neighbours mostly share a formula, so the last group is the first one tried.
        for (index, group) in groups.iter().enumerate().rev() {
            if text_at(&group.definition, *place).map_err(Refusal::Unread)? == after {
                joined = Some(index);
                break;
            }
        }
        if let Some(index) = joined {
            groups[index].cells.push(*place);
        } else {
            groups.push(Group {
                cells: Vec::new(),
                definition: (*place, after),
            });
        }
    }
    Ok(is_moved.then_some(groups))
}

/// The rewrites of the cells of the sheet `root`.
fn of_cells(
    root: &Element,
    sheet: &Sheet,
    is_changed: bool,
    change: &Change<'_>,
) -> Result<Vec<Rewrite>, EditError> {
    let Some(data) = child_place(root, "sheetData") else {
        return Ok(Vec::new());
    };
    let mut rewrites = Vec::new();
    let mut shared: BTreeMap<&str, Members<'_>> = BTreeMap::new();
    for (place, [row, column], held) in cells(root) {
        let Some((index, formula)) =
            child_place(held, "f").and_then(|index| Some((index, at(held, &[index])?)))
        else {
            continue;
        };
        let loc = vec![data, row, column, index];
        let kind = attribute(formula, "", "t");
        if kind == Some("shared")
            && let Some(group) = attribute(formula, "", "si")
        {
            shared
                .entry(group)
                .or_default()
                .entry(place)
                .or_insert((loc, formula));
            continue;
        }
        let text = shifted(&child_text(formula), Some(&sheet.name), change, || {
            sheet.shown(one(place))
        })?;
        let attributes = if is_changed && matches!(kind, Some("array" | "dataTable")) {
            range_attributes(formula, change)
        } else {
            Vec::new()
        };
        if text.is_some() || !attributes.is_empty() {
            rewrites.push(Rewrite {
                attributes,
                loc,
                text,
            });
        }
    }
    for members in shared.values() {
        rewrites.extend(of_group(members, sheet, is_changed, change)?);
    }
    Ok(rewrites)
}

/// The rewrites of the shared group `members`. One with no cell that holds a text stays.
fn of_group(
    members: &Members<'_>,
    sheet: &Sheet,
    is_changed: bool,
    change: &Change<'_>,
) -> Result<Vec<Rewrite>, EditError> {
    let Some((place, text)) = members.iter().find_map(|(place, (_, formula))| {
        let text = child_text(formula);
        (!text.is_empty()).then_some((*place, text))
    }) else {
        return Ok(Vec::new());
    };
    let shown = || sheet.shown(one(place));
    let stopped = |refusal: &Refusal| refused(shown(), refusal);
    // A group whose every cell is deleted is not worked out, and its formula must still be read.
    shifted(&text, Some(&sheet.name), change, shown)?;
    let from = reference(place);
    let definition = (from, text);
    let others: Vec<CellReference> = members
        .keys()
        .map(|member| reference(*member))
        .filter(|member| *member != from)
        .collect();
    let groups = if is_changed {
        regrouped(&definition, &others, change).map_err(|refusal| stopped(&refusal))?
    } else if definition.1.contains('!')
        && let Some(found) = grouped_in_place(&definition, &others, &sheet.name, change)
            .map_err(|refusal| stopped(&refusal))?
    {
        found
    } else {
        return Ok(Vec::new());
    };
    let locs: BTreeMap<Place, &Loc> = members
        .iter()
        .filter_map(|(member, (loc, _))| {
            let new = if is_changed {
                change.place(reference(*member))?
            } else {
                reference(*member)
            };
            Some(((new.row, new.column), loc))
        })
        .collect();
    let kept = shared_one(&groups);
    let mut rewrites = Vec::with_capacity(locs.len());
    for (index, group) in groups.iter().enumerate() {
        let is_shared = kept == Some(index);
        let first = group.definition.0;
        for member in iter::once(&first).chain(&group.cells) {
            let Some(loc) = locs.get(&(member.row, member.column)) else {
                continue;
            };
            let own = || {
                if *member == first {
                    Ok(group.definition.1.clone())
                } else {
                    text_at(&group.definition, *member)
                        .map_err(|error| stopped(&Refusal::Unread(error)))
                }
            };
            rewrites.push(if !is_shared {
                Rewrite::ordinary(loc, own()?)
            } else if *member == first {
                Rewrite {
                    attributes: vec![("ref", Some(range_text(smallest(group), "A1")))],
                    loc: (*loc).clone(),
                    text: Some(own()?),
                }
            } else {
                Rewrite {
                    attributes: vec![("ref", None)],
                    loc: (*loc).clone(),
                    text: Some(String::new()),
                }
            });
        }
    }
    Ok(rewrites)
}

/// The rewrites of the defined names of the workbook `root`.
fn of_names(root: &Element, change: &Change<'_>) -> Result<Vec<Rewrite>, EditError> {
    let Some((place, names)) =
        child_place(root, "definedNames").and_then(|place| Some((place, at(root, &[place])?)))
    else {
        return Ok(Vec::new());
    };
    let mut rewrites = Vec::new();
    for (index, node) in names.children.iter().enumerate() {
        if let Node::Element(name) = node
            && is_named(name, S, "definedName")
        {
            let text = shifted(&child_text(name), None, change, || {
                attribute(name, "", "name").unwrap_or_default().to_owned()
            })?;
            if text.is_some() {
                rewrites.push(Rewrite {
                    loc: vec![place, index],
                    text,
                    ..Rewrite::default()
                });
            }
        }
    }
    Ok(rewrites)
}

/// What `change` makes of the range of the array formula or data table `formula`, which it does not
/// cut, and of a data table's input cells. A deleted input cell gives way to its `del1` or `del2`.
fn range_attributes(formula: &Element, change: &Change<'_>) -> Vec<(&'static str, Option<String>)> {
    let mut attributes = Vec::new();
    if let Some(stated) = attribute(formula, "", "ref")
        && let Some(range) = area(stated)
    {
        let (first, last) = span(change.axis, range);
        if let Some((start, _)) = change.lines(first, first)
            && start != first
        {
            let moved = with_span(change.axis, range, (start, start + (last - first)));
            attributes.push(("ref", Some(range_text(moved, stated))));
        }
    }
    for (input, deleted) in [("r1", "del1"), ("r2", "del2")] {
        let Some(from) = attribute(formula, "", input).and_then(cell) else {
            continue;
        };
        match change.place(from) {
            Some(to) if to == from => {}
            Some(to) => {
                attributes.push((input, Some(area_text(one((to.row, to.column))))));
            }
            None => attributes.extend([(input, None), (deleted, Some("1".to_owned()))]),
        }
    }
    attributes
}

const fn reference((row, column): Place) -> CellReference {
    CellReference::new(column, row)
}

/// The place in `groups` of the one that stays shared: the largest, the first when two are equal;
/// `None` when it has one cell.
fn shared_one(groups: &[Group]) -> Option<usize> {
    let most = groups.iter().map(|group| group.cells.len()).max()?;
    if most == 0 {
        return None;
    }
    groups.iter().position(|group| group.cells.len() == most)
}

/// The smallest area that holds the cells of `group`.
fn smallest(group: &Group) -> Area {
    let first = group.definition.0;
    group
        .cells
        .iter()
        .fold(one((first.row, first.column)), |whole, member| {
            Area::new(
                whole.first_column.min(member.column),
                whole.first_row.min(member.row),
                whole.last_column.max(member.column),
                whole.last_row.max(member.row),
            )
        })
}

/// The formula of `definition` as the cell `place` holds it.
fn text_at(
    (from, text): &(CellReference, String),
    place: CellReference,
) -> Result<String, ParseError> {
    let (columns, rows) = distance(*from, place);
    moved_text(text, columns, rows)
}
