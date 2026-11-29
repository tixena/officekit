use core::fmt::{self, Write as _};

use sha2::{Digest as _, Sha256};

use super::{DATA_PATH, patterns, render, table};

const DATA: &str = include_str!("../../../../data/cell_patterns.toml");

const COMMITTED: &str = include_str!("../../../../../officekit/src/xlsx/format/patterns.rs");

const SECTION: &str = concat!(
    "18.18.55 ST_PatternType (Pattern Type)\n",
    "                   Enumeration Value                                                  Description\n",
    "darkHorizontal (Dark Horizontal)      The fill style is dark horizontal.\n",
    "darkVertical (Dark Vertical)          The fill style is 'dark vertical'.\n",
    "none (None)                            The fill style is none (no fill). When foreground and/or\n",
    "solid (Solid)                                                The fill style is solid. When solid is specified, the\n",
    "18.18.56 ST_PhoneticAlignment (Phonetic Alignment Types)\n",
);

const HORIZONTAL: [&str; 8] = [
    "########", "########", "........", "........", "########", "########", "........", "........",
];

const VERTICAL: [&str; 8] = [
    "..##..##", "..##..##", "..##..##", "..##..##", "..##..##", "..##..##", "..##..##", "..##..##",
];

/// A pattern of the data's form: `name` and its rows.
fn pattern(name: &str, rows: &[&str]) -> String {
    let quoted: Vec<String> = rows.iter().map(|row| format!("\"{row}\"")).collect();
    format!("[{name}]\nrows = [{}]\n", quoted.join(", "))
}

#[test]
fn the_committed_table_is_what_the_data_gives() {
    let mut sum = String::new();
    for byte in Sha256::digest(DATA.as_bytes()) {
        let _: fmt::Result = write!(sum, "{byte:02x}");
    }
    let (header, _) = COMMITTED.split_once("\n\n").unwrap();
    assert!(
        header.contains(&format!("//   {sum}  {DATA_PATH}")),
        "the committed table was not generated from the committed data: run `cargo xtask \
         generate-schema`"
    );
    assert_eq!(
        COMMITTED,
        render(&format!("{header}\n"), &patterns(DATA).unwrap())
    );
}

#[test]
fn a_row_is_a_byte_whose_bit_7_is_its_leftmost_cell_and_the_patterns_are_sorted_by_name() {
    let data = [
        pattern("darkVertical", &VERTICAL),
        pattern(
            "gray0625",
            &[
                "......#.", "........", "..#.....", "........", "......#.", "........", "..#.....",
                "........",
            ],
        ),
        pattern("darkHorizontal", &HORIZONTAL),
    ]
    .concat();
    assert_eq!(
        patterns(&data).unwrap(),
        [
            (
                "darkHorizontal".to_owned(),
                [0xFF, 0xFF, 0, 0, 0xFF, 0xFF, 0, 0]
            ),
            ("darkVertical".to_owned(), [0x33; 8]),
            ("gray0625".to_owned(), [0x02, 0, 0x20, 0, 0x02, 0, 0x20, 0]),
        ]
    );
}

#[test]
fn a_pattern_that_is_not_8_rows_of_8_cells_of_a_hash_or_a_point_stops_the_generation() {
    let short = pattern("darkHorizontal", &HORIZONTAL[..7]);
    assert!(patterns(&short).unwrap_err().to_string().contains(&format!(
        "the pattern darkHorizontal of {DATA_PATH} has 7 rows, not 8"
    )));
    let mut long = HORIZONTAL;
    long[1] = "#########";
    assert!(
        patterns(&pattern("darkHorizontal", &long))
            .unwrap_err()
            .to_string()
            .contains("is not 8 cells")
    );
    let mut other = HORIZONTAL;
    other[2] = "...x....";
    assert!(
        patterns(&pattern("darkHorizontal", &other))
            .unwrap_err()
            .to_string()
            .contains("has 'x'")
    );
    assert!(
        patterns("[darkHorizontal]\n")
            .unwrap_err()
            .to_string()
            .contains("has no `rows`")
    );
    assert!(
        patterns("")
            .unwrap_err()
            .to_string()
            .contains("has no pattern")
    );
}

#[test]
fn the_patterns_are_the_values_the_section_lists_but_none_and_solid() {
    let both = [
        pattern("darkHorizontal", &HORIZONTAL),
        pattern("darkVertical", &VERTICAL),
    ]
    .concat();
    assert_eq!(table(SECTION, &both).unwrap().len(), 2);
    assert!(
        table(SECTION, &pattern("darkHorizontal", &HORIZONTAL))
            .unwrap_err()
            .to_string()
            .contains("lists darkVertical")
    );
    let solid = [both.clone(), pattern("solid", &HORIZONTAL)].concat();
    assert!(
        table(SECTION, &solid)
            .unwrap_err()
            .to_string()
            .contains("a pattern for solid, which is no pattern")
    );
    let more = [both, pattern("zigzag", &HORIZONTAL)].concat();
    assert!(
        table(SECTION, &more)
            .unwrap_err()
            .to_string()
            .contains("the pattern zigzag")
    );
    assert!(
        table("", &pattern("darkHorizontal", &HORIZONTAL))
            .unwrap_err()
            .to_string()
            .contains("lists no pattern type")
    );
}

#[test]
fn the_table_is_one_entry_per_pattern_with_a_row_to_a_line() {
    let text = render(
        "// Generated by `cargo xtask generate-schema`; do not edit.\n",
        &[(
            "lightHorizontal".to_owned(),
            [0xFF, 0, 0, 0, 0xFF, 0, 0, 0x81],
        )],
    );
    assert_eq!(
        text,
        concat!(
            "// Generated by `cargo xtask generate-schema`; do not edit.\n",
            "\n",
            "//! The 8 rows of 8 cells of each pattern of a cell fill, ECMA-376 Part 1, section 18.18.55, from\n",
            "//! `crates/xtask/data/cell_patterns.toml`.\n",
            "\n",
            "/// Each pattern's rows from the top, sorted by name: in each row bit 7 is the leftmost cell, and a\n",
            "/// set bit is a cell in the foreground colour.\n",
            "pub(super) static CELL_PATTERNS: [(&str, [u8; 8]); 1] = [\n",
            "    (\n",
            "        \"lightHorizontal\",\n",
            "        [\n",
            "            0b1111_1111,\n",
            "            0b0000_0000,\n",
            "            0b0000_0000,\n",
            "            0b0000_0000,\n",
            "            0b1111_1111,\n",
            "            0b0000_0000,\n",
            "            0b0000_0000,\n",
            "            0b1000_0001,\n",
            "        ],\n",
            "    ),\n",
            "];\n",
        )
    );
}
