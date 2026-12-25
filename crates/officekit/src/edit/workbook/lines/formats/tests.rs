#[cfg(feature = "transitional")]
mod written;

use alloc::collections::BTreeSet;

use crate::xlsx::formula::shift::{Axis, Change, Edit, moved_text, shift};
use crate::xlsx::reference::{Area, CellReference, LAST_ROW, area};

use super::{Piece, split};

const SHEETS: [&str; 2] = ["Data", "Summary"];

/// Cells that hold one formula, by their column and row, and what the first of them holds.
type Alike = (Vec<(u32, u32)>, Vec<String>);

const fn change_of(axis: Axis, edit: Edit) -> Change<'static> {
    Change::new(axis, edit, "Data", &SHEETS)
}

fn areas_of(text: &str) -> Vec<Area> {
    text.split(' ').map(|part| area(part).unwrap()).collect()
}

fn texts(formulas: &[&str]) -> Vec<String> {
    formulas.iter().map(|text| (*text).to_owned()).collect()
}

fn carried(formulas: &[String], from: (u32, u32), to: (u32, u32)) -> Vec<String> {
    let columns = i64::from(to.0) - i64::from(from.0);
    let rows = i64::from(to.1) - i64::from(from.1);
    formulas
        .iter()
        .map(|text| moved_text(text, columns, rows).unwrap())
        .collect()
}

/// The cells of `cells`, those of one line across the changed axis after another.
fn cells_of(cells: Area, axis: Axis) -> Vec<(u32, u32)> {
    let columns = cells.first_column..=cells.last_column;
    let rows = cells.first_row..=cells.last_row;
    match axis {
        Axis::Columns => rows
            .flat_map(|row| columns.clone().map(move |column| (column, row)))
            .collect(),
        Axis::Rows => columns
            .flat_map(|column| rows.clone().map(move |row| (column, row)))
            .collect(),
    }
}

/// What [`split`] is to give, each cell worked out alone.
fn cell_by_cell(areas: &[Area], formulas: &[String], own: &str, change: &Change<'_>) -> Vec<Alike> {
    let origin = (areas[0].first_column, areas[0].first_row);
    let mut groups: Vec<Alike> = Vec::new();
    for from in areas.iter().flat_map(|cells| cells_of(*cells, change.axis)) {
        let to = if own == change.sheet {
            let Some(place) = change.place(CellReference::new(from.0, from.1)) else {
                continue;
            };
            (place.column, place.row)
        } else {
            from
        };
        let held: Vec<String> = carried(formulas, origin, from)
            .iter()
            .map(|text| shift(text, Some(own), change).unwrap())
            .collect();
        let index = groups
            .iter()
            .position(|(cells, first)| carried(first, cells[0], to) == held)
            .unwrap_or_else(|| {
                groups.push((Vec::new(), held));
                groups.len() - 1
            });
        groups[index].0.push(to);
        let line = match change.axis {
            Axis::Columns => from.0,
            Axis::Rows => from.1,
        };
        if own == change.sheet
            && let Edit::Insert { at, count } = change.edit
            && line + 1 == at
        {
            groups[index]
                .0
                .extend((1..=count).map(|added| match change.axis {
                    Axis::Columns => (to.0 + added, to.1),
                    Axis::Rows => (to.0, to.1 + added),
                }));
        }
    }
    groups
}

fn assert_same(pieces: &[Piece], groups: &[Alike], shown: &str) {
    assert_eq!(pieces.len(), groups.len(), "{shown}");
    for (piece, (cells, first)) in pieces.iter().zip(groups) {
        let start = (piece.areas[0].first_column, piece.areas[0].first_row);
        assert_eq!(start, cells[0], "{shown}");
        assert_eq!(
            carried(&piece.formulas, start, start),
            carried(first, start, start),
            "{shown}"
        );
        let held: Vec<(u32, u32)> = piece
            .areas
            .iter()
            .flat_map(|part| cells_of(*part, Axis::Rows))
            .collect();
        let once: BTreeSet<(u32, u32)> = held.iter().copied().collect();
        assert_eq!(held.len(), once.len(), "{shown}");
        assert_eq!(once, cells.iter().copied().collect(), "{shown}");
    }
}

#[test]
fn a_split_gives_what_each_cell_gives_alone() {
    let rules: [&[&str]; 11] = [
        &["B1>40"],
        &["$C$3*5", "E$1*10"],
        &["SUM(B1:C5)"],
        &["SUM(B$8:C9)", "$B9"],
        &["SUM($B8:$C9)"],
        &["SUM(C4:C12)+D5"],
        &["Summary!B7+Data!C6"],
        &["SUM(B:B)*SUM(7:8)"],
        &["b1:C3:D$6"],
        &["1"],
        &["A4>0"],
    ];
    let ranges = ["B4:C12", "D5:D8 B5:C6 F12:G20", "C6 B9:E9"];
    for axis in [Axis::Columns, Axis::Rows] {
        for at in [1, 2, 4, 6, 9, 13] {
            for count in [1, 3] {
                for edit in [Edit::Insert { at, count }, Edit::Delete { at, count }] {
                    let change = change_of(axis, edit);
                    for (rule, range, own) in rules.iter().flat_map(|rule| {
                        ranges
                            .iter()
                            .flat_map(move |range| SHEETS.map(|own| (rule, range, own)))
                    }) {
                        let areas = areas_of(range);
                        let formulas = texts(rule);
                        let pieces = split(&areas, &formulas, own, &change).unwrap();
                        let alone = cell_by_cell(&areas, &formulas, own, &change);
                        let shown = format!("{axis:?} {edit:?} {rule:?} {range} {own}");
                        assert_same(&pieces, &alone, &shown);
                    }
                }
            }
        }
    }
}

#[test]
fn whole_columns_are_split_by_bands() {
    let change = change_of(Axis::Rows, Edit::Insert { at: 6, count: 1 });
    let whole = areas_of("B1:B1048576");
    let alike = split(&whole, &texts(&["B1>$A$1"]), "Data", &change).unwrap();
    assert_eq!(
        alike,
        [Piece {
            areas: whole.clone(),
            formulas: texts(&["B1>$A$1"]),
        }]
    );

    let cut = texts(&["B2>B1"]);
    let mut short = split(&areas_of("B1:B50"), &cut, "Data", &change).unwrap();
    assert_eq!(short[0].areas, areas_of("B1:B4 B7:B51"));
    assert_eq!(short[1].areas, areas_of("B5:B6"));
    short[0].areas[1].last_row = LAST_ROW;
    assert_eq!(split(&whole, &cut, "Data", &change).unwrap(), short);
}

#[test]
fn an_area_at_the_edge_still_reaches_it_after_a_delete() {
    let change = change_of(Axis::Rows, Edit::Delete { at: 6, count: 2 });
    for range in ["B1:B1048576", "B3:B1048576"] {
        let areas = areas_of(range);
        let pieces = split(&areas, &texts(&["$A$1"]), "Data", &change).unwrap();
        assert_eq!(pieces.len(), 1);
        assert_eq!(pieces[0].areas, areas);
    }
    let rest = change_of(
        Axis::Rows,
        Edit::Delete {
            at: 6,
            count: LAST_ROW,
        },
    );
    let areas = areas_of("B3:B1048576");
    let pieces = split(&areas, &texts(&["$A$1"]), "Data", &rest).unwrap();
    assert_eq!(pieces[0].areas, areas);
}

#[test]
fn cells_that_read_past_the_edge_are_worked_out() {
    let change = change_of(Axis::Rows, Edit::Insert { at: 9, count: 3 });
    let areas = areas_of("B1048560:B1048576");
    let formulas = texts(&["SUM(B1048563:B1048566)"]);
    let pieces = split(&areas, &formulas, "Data", &change).unwrap();
    assert_same(
        &pieces,
        &cell_by_cell(&areas, &formulas, "Data", &change),
        "at the edge",
    );
}
