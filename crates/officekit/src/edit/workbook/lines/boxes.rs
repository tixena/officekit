//! The boxes of the notes of the changed sheet, and what each gives the other copies of it: the
//! `commentPr` anchor of its comment and the hidden shape of the sheet's drawing.

use alloc::collections::{BTreeMap, BTreeSet};

use officekit_xml::element::Element;
use officekit_xml::packaging::part_name::PartName;

use super::drawn::{Moves, XVML, box_lines, is_note, legacy_drawing, shape_id};
use super::notes::note_cell;
use crate::edit::EditError;
use crate::edit::session::Session;
use crate::edit::text::child_text;
use crate::edit::tree::{attribute, is_named, locations};
use crate::edit::workbook::cells::Place;
use crate::edit::workbook::comments::vml::numbers;
use crate::edit::workbook::{related_parts, sheet_children};
use crate::parts::spreadsheet_comments;
use crate::xlsx::Xlsx;
use crate::xlsx::formula::shift::Axis;
use crate::xlsx::reference::area;

/// The first and last line, zero-based, of each note's box on one axis.
#[derive(Default)]
pub struct Boxes {
    /// By the cell of the note.
    cells: BTreeMap<Place, [u32; 2]>,
    /// How the hidden shape with the shape id of a comment moves.
    copies: BTreeMap<u32, Moves>,
    /// By the number of the id of the VML shape.
    numbers: BTreeMap<u32, [u32; 2]>,
}

impl Boxes {
    /// Add the box of `shape`, when it is a note's.
    fn add(&mut self, shape: &Element, axis: Axis) {
        let Some(data) = shape.child_elements().find(|data| is_note(data)) else {
            return;
        };
        let anchor = data
            .child_elements()
            .find(|held| is_named(held, XVML, "Anchor"));
        let Some([(_, first), (_, last)]) =
            anchor.and_then(|held| box_lines(&child_text(held), axis))
        else {
            return;
        };
        for number in numbers(shape) {
            self.numbers.entry(number).or_insert([first, last]);
        }
        if let Some(cell) = note_cell(data) {
            self.cells
                .entry((cell.row, cell.column))
                .or_insert([first, last]);
        }
    }

    /// The boxes the VML shapes of the sheet `sheet` have on `axis`. `shape_ids` are those of
    /// comments that may have no box.
    pub fn of(
        session: &mut Session<Xlsx>,
        sheet: &PartName,
        axis: Axis,
        shape_ids: &BTreeSet<u32>,
    ) -> Result<Self, EditError> {
        let mut found = Self {
            copies: shape_ids.iter().map(|id| (*id, Moves::Cut)).collect(),
            ..Self::default()
        };
        if let Some((_, part)) = legacy_drawing(session, sheet)? {
            for (_, shape) in locations(&session.read(&part)?.root) {
                found.add(shape, axis);
            }
        }
        for part in related_parts(session, sheet, &spreadsheet_comments::RELATIONSHIP_TYPE) {
            for comment in sheet_children(&session.read(&part)?.root, "commentList") {
                if let Some(id) = shape_id(comment) {
                    found.copies.insert(id, found.of_comment(comment));
                }
            }
        }
        Ok(found)
    }

    /// How the `commentPr` anchor of `comment` moves: to the box of the shape it names, or of the
    /// note on its cell.
    pub fn of_comment(&self, comment: &Element) -> Moves {
        shape_id(comment)
            .and_then(|id| self.numbers.get(&id))
            .or_else(|| {
                let cell = area(attribute(comment, "", "ref")?)?;
                self.cells.get(&(cell.first_row, cell.first_column))
            })
            .map_or(Moves::Cut, |lines| Moves::To(*lines))
    }

    /// How the hidden shape `id` moves; `None` when it is no comment's.
    pub fn of_copy(&self, id: u32) -> Option<Moves> {
        self.copies.get(&id).copied()
    }
}
