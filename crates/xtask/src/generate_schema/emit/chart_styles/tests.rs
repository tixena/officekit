use core::fmt::{self, Write as _};

use sha2::{Digest as _, Sha256};

use super::{
    Change, Colour, DATA_PATH, ELEMENTS, Grid, Name, Paint, Part, Strength, by_style, colour,
    render, tables, thousandths,
};

const DATA: &str = include_str!("../../../../data/chart_styles.toml");

const COMMITTED: &str = include_str!("../../../../../officekit/src/drawing/chart_style/tables.rs");

/// The entry of `element` of Table 1 under `style`, from the committed data.
fn entry_of(element: &str, style: usize) -> super::Entry {
    let place = ELEMENTS
        .iter()
        .position(|(words, _)| *words == element)
        .unwrap();
    tables(DATA).unwrap().elements[place][style - 1]
}

fn rows(cells: &[&[&str]]) -> Grid {
    Grid {
        columns: vec![super::Column {
            elements: Vec::new(),
            heading: "Color".to_owned(),
            under: String::new(),
        }],
        rows: cells
            .iter()
            .map(|row| row.iter().map(|cell| (*cell).to_owned()).collect())
            .collect(),
    }
}

#[test]
fn the_committed_table_is_what_the_data_gives() {
    let mut sum = String::new();
    for byte in Sha256::digest(DATA.as_bytes()) {
        let _: fmt::Result = write!(sum, "{byte:02x}");
    }
    let (header, body) = COMMITTED.split_once("\n\n").unwrap();
    assert!(
        header.contains(&format!("//   {sum}  {DATA_PATH}")),
        "the committed table was not generated from the committed data: run `cargo xtask \
         generate-schema`"
    );
    assert_eq!(body, render(&tables(DATA).unwrap()));
}

#[test]
fn a_colour_cell_is_read_as_its_percent_its_change_and_its_name() {
    assert_eq!(
        colour("88.5% tint of dk1", 1, 1).unwrap(),
        Some(Colour {
            change: Some(Change::Tint(88_500)),
            name: Name::Dk1,
        })
    );
    assert_eq!(
        colour("25% shade of accent1-6", 13, 11).unwrap(),
        Some(Colour {
            change: Some(Change::Shade(25_000)),
            name: Name::Accent3,
        })
    );
    assert_eq!(
        colour("Accent5", 2, 2).unwrap().map(|found| found.name),
        Some(Name::Accent5)
    );
    assert_eq!(colour("None", 1, 1).unwrap(), None);
    assert_eq!(colour("", 1, 1).unwrap(), None);
    assert!(
        colour("accent1-6", 9, 3)
            .unwrap_err()
            .to_string()
            .contains("past the sixth")
    );
    assert!(
        colour("50% blend of tx1", 1, 1)
            .unwrap_err()
            .to_string()
            .contains("neither a tint nor a shade")
    );
    assert_eq!(thousandths("92.5").unwrap(), 92_500);
    assert!(
        thousandths("100.5")
            .unwrap_err()
            .to_string()
            .contains("more than 100 percent")
    );
}

#[test]
fn a_style_no_row_or_two_rows_give_stops_the_generation() {
    let gap = rows(&[&["1-32", "tx1"], &["34-48", "dk1"]]);
    assert!(
        by_style(&gap, "Table 2")
            .unwrap_err()
            .to_string()
            .contains("no row for style 33")
    );
    let twice = rows(&[&["1-33", "tx1"], &["33-48", "dk1"]]);
    assert!(
        by_style(&twice, "Table 2")
            .unwrap_err()
            .to_string()
            .contains("style 33 twice")
    );
}

#[test]
fn table_one_takes_a_line_or_fill_from_the_column_that_serves_the_element() {
    let chart_area = entry_of("Chart Area", 41);
    assert_eq!(chart_area.line.strength, Strength::None);
    assert_eq!(
        chart_area.fill,
        Part {
            paint: Paint::Fixed(Colour {
                change: None,
                name: Name::Dk1,
            }),
            strength: Strength::Subtle,
        }
    );
    let plot_area = entry_of("Plot Area (2-D charts)", 36);
    assert_eq!(
        plot_area.fill.paint,
        Paint::Fixed(Colour {
            change: None,
            name: Name::Accent2,
        })
    );
    let down_bars = entry_of("Down Bars", 17);
    assert_eq!(down_bars.effect.strength, Strength::Moderate);
    assert_eq!(down_bars.line.strength, Strength::None);
}

#[test]
fn the_arrows_of_table_five_choose_the_columns_of_each_data_point() {
    let fill = entry_of("Fills for Data Points (2-D)", 9);
    assert_eq!(fill.fill.paint, Paint::Pattern(1));
    assert_eq!(
        fill.line.paint,
        Paint::Fixed(Colour {
            change: None,
            name: Name::Lt1,
        })
    );
    assert_eq!(fill.width, None);
    assert_eq!(
        entry_of("Fills for Data Points (2-D)", 1).line.strength,
        Strength::None
    );
    assert_eq!(
        entry_of("Fills for Data Points (3-D)", 18).fill.strength,
        Strength::Intense
    );
    assert_eq!(
        entry_of("Fills for Data Points (2-D)", 17).fill.strength,
        Strength::Intense
    );
    assert_eq!(
        entry_of("Fills for Data Points (3-D)", 17).fill.strength,
        Strength::Subtle
    );
    let line = entry_of("Lines for Data Points", 27);
    assert_eq!(line.line.strength, Strength::Subtle);
    assert_eq!(line.line.paint, Paint::Fade(Name::Accent1));
    assert_eq!(line.width, Some(7));
    assert_eq!(line.effect.strength, Strength::None);
    let marker = entry_of("Markers for Data Points", 34);
    assert_eq!(marker.line.paint, Paint::Pattern(2));
    assert_eq!(marker.effect.strength, Strength::None);
    assert_eq!(
        entry_of("Markers for Data Points", 25).effect.paint,
        Paint::Fixed(Colour {
            change: None,
            name: Name::Dk1,
        })
    );
}

#[test]
fn microsofts_exceptions_replace_only_the_cells_they_name() {
    let written = tables(DATA).unwrap();
    let place = |element: &str| {
        ELEMENTS
            .iter()
            .position(|(words, _)| *words == element)
            .unwrap()
    };
    let axis = place("Axis");
    assert_eq!(
        written.microsoft[axis][0].line.paint,
        Paint::Fixed(Colour {
            change: Some(Change::Tint(75_000)),
            name: Name::Tx1,
        })
    );
    assert_eq!(
        written.elements[axis][0].line.paint,
        Paint::Fixed(Colour {
            change: None,
            name: Name::Tx1,
        })
    );
    let walls = place("Walls");
    assert_eq!(
        written.microsoft[walls][35].fill.paint,
        Paint::Fixed(Colour {
            change: Some(Change::Tint(20_000)),
            name: Name::Accent2,
        })
    );
    // The effect colour "dk1" is the one Table 1 already gives each element that takes its effect
    // from Table 4 or 5.
    for element in [
        "Chart Area",
        "Up Bars",
        "Markers for Data Points",
        "Lines for Data Points",
    ] {
        assert_eq!(
            written.microsoft[place(element)],
            written.elements[place(element)],
            "{element}"
        );
    }
    assert_eq!(
        (written.number, written.chart_size, written.title_size),
        (100, 10, 18)
    );
}

#[test]
fn an_exception_its_words_do_not_say_stops_the_generation() {
    let altered = DATA.replace(
        "microsoft = { styles = \"101-132\", value = \"75% tint of tx1\" }",
        "microsoft = { styles = \"101-132\", value = \"70% tint of tx1\" }",
    );
    assert_ne!(altered, DATA);
    assert!(
        tables(&altered)
            .unwrap_err()
            .to_string()
            .contains("does not say \"styles 101 to 132 have a value of \\\"70% tint of tx1\\\"\"")
    );
    let title = DATA.replace("title_size = 18", "title_size = 20");
    assert!(
        tables(&title)
            .unwrap_err()
            .to_string()
            .contains("the chart title is 20 points")
    );
}

#[test]
fn an_exception_the_standards_tables_do_not_bear_out_stops_the_generation() {
    let altered = DATA.replace(
        "[\"1-32\", \"tx1\", \"50% tint of tx1\"",
        "[\"1-32\", \"dk1\", \"50% tint of tx1\"",
    );
    assert_ne!(altered, DATA);
    assert!(
        tables(&altered).unwrap_err().to_string().contains(
            "Table 2 gives style 1 \"dk1\" under Axis & Major Gridlines, not the \"tx1\""
        )
    );
    let shifted = DATA.replace(
        "microsoft = { styles = \"133\", value",
        "microsoft = { styles = \"134\", value",
    );
    assert!(
        tables(&shifted)
            .unwrap_err()
            .to_string()
            .contains("does not say \"style 134 has")
    );
}
