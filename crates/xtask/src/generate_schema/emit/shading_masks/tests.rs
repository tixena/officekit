use core::fmt::{self, Write as _};

use sha2::{Digest as _, Sha256};

use super::{DATA_PATH, masks, render, table};

const DATA: &str = include_str!("../../../../data/shading_masks.toml");

const COMMITTED: &str = include_str!("../../../../../officekit/src/docx/lines/shading_masks.rs");

const SECTION: &str = concat!(
    "17.18.78 ST_Shd (Shading Patterns)\n",
    "                  Enumeration Value                                                Description\n",
    "horzStripe (Horizontal Stripe Pattern)   Specifies that the following mask shall be applied as\n",
    "pct12 (12.5% Fill Pattern)               Specifies that the following mask shall be applied as\n",
    "17.18.79 ST_ShortHexNumber (Four Digit Hexadecimal Value)\n",
);

const HORZ: [&str; 8] = [
    "........", "########", "########", "........", "........", "########", "########", "........",
];

const PCT: [&str; 8] = [
    "........", "..#.....", "........", "......#.", "........", "..#.....", "........", "......#.",
];

/// A mask of the data's form: `name`, its share when it has one, and its rows.
fn mask(name: &str, share: Option<u16>, rows: &[&str]) -> String {
    let quoted: Vec<String> = rows.iter().map(|row| format!("\"{row}\"")).collect();
    let share_line = share.map_or_else(String::new, |tenths| format!("share = {tenths}\n"));
    format!("[{name}]\n{share_line}rows = [{}]\n", quoted.join(", "))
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
        render(&format!("{header}\n"), &masks(DATA).unwrap())
    );
}

#[test]
fn the_data_holds_the_38_values_of_st_shd_and_a_share_for_each_pct_value() {
    let masks = masks(DATA).unwrap();
    assert_eq!(masks.len(), 38);
    for (name, share, _) in &masks {
        assert_eq!(name.starts_with("pct"), share.is_some(), "{name}");
    }
}

#[test]
fn a_mask_is_its_name_its_share_and_its_rows_sorted_by_name() {
    let data = [
        mask("pct12", Some(125), &PCT),
        mask("horzStripe", None, &HORZ),
    ]
    .concat();
    assert_eq!(
        masks(&data).unwrap(),
        [
            (
                "horzStripe".to_owned(),
                None,
                [0, 0xFF, 0xFF, 0, 0, 0xFF, 0xFF, 0]
            ),
            (
                "pct12".to_owned(),
                Some(125),
                [0, 0x20, 0, 0x02, 0, 0x20, 0, 0x02]
            ),
        ]
    );
}

#[test]
fn a_share_that_is_no_whole_number_or_rows_that_are_no_mask_stop_the_generation() {
    assert!(
        masks("[pct12]\nshare = 12.5\nrows = []\n")
            .unwrap_err()
            .to_string()
            .contains("is no whole number")
    );
    assert!(
        masks(&mask("pct12", Some(125), &PCT[..7]))
            .unwrap_err()
            .to_string()
            .contains("has 7 rows, not 8")
    );
    assert!(masks("").unwrap_err().to_string().contains("has no mask"));
}

#[test]
fn the_masks_are_the_values_the_section_lists_and_each_share_is_its_title() {
    let both = [
        mask("horzStripe", None, &HORZ),
        mask("pct12", Some(125), &PCT),
    ]
    .concat();
    assert_eq!(table(SECTION, &both).unwrap().len(), 2);
    let missing = mask("horzStripe", None, &HORZ);
    assert!(
        table(SECTION, &missing)
            .unwrap_err()
            .to_string()
            .contains("lists pct12")
    );
    let more = [both.clone(), mask("vertStripe", None, &HORZ)].concat();
    assert!(
        table(SECTION, &more)
            .unwrap_err()
            .to_string()
            .contains("the mask vertStripe")
    );
    let wrong = [
        mask("horzStripe", None, &HORZ),
        mask("pct12", Some(120), &PCT),
    ]
    .concat();
    assert!(
        table(SECTION, &wrong)
            .unwrap_err()
            .to_string()
            .contains("is not what its title \"12.5% Fill Pattern\" names")
    );
    let unstated = [mask("horzStripe", None, &HORZ), mask("pct12", None, &PCT)].concat();
    assert!(
        table(SECTION, &unstated)
            .unwrap_err()
            .to_string()
            .contains("pct12 has no share")
    );
    let stray = [
        mask("horzStripe", Some(500), &HORZ),
        mask("pct12", Some(125), &PCT),
    ]
    .concat();
    assert!(
        table(SECTION, &stray)
            .unwrap_err()
            .to_string()
            .contains("is no `pct` value")
    );
    assert!(
        table("", &both)
            .unwrap_err()
            .to_string()
            .contains("lists no shading pattern")
    );
}

#[test]
fn the_table_is_one_entry_per_mask_with_its_share_and_a_row_to_a_line() {
    let text = render(
        "// Generated by `cargo xtask generate-schema`; do not edit.\n",
        &[
            (
                "horzStripe".to_owned(),
                None,
                [0xFF, 0, 0, 0, 0, 0, 0, 0x81],
            ),
            ("pct12".to_owned(), Some(125), [0; 8]),
        ],
    );
    assert_eq!(
        text,
        concat!(
            "// Generated by `cargo xtask generate-schema`; do not edit.\n",
            "\n",
            "//! The 8 rows of 8 cells of the mask of each shading pattern of ECMA-376 Part 1, section\n",
            "//! 17.18.78, from `crates/xtask/data/shading_masks.toml`.\n",
            "\n",
            "/// Each shading pattern sorted by name, with the percent a `pct` value's title names, in\n",
            "/// tenths, and its rows from the top: in each row bit 7 is the leftmost cell, and a set bit is a\n",
            "/// cell in the pattern colour.\n",
            "pub(super) static SHADING_MASKS: [(&str, Option<u16>, [u8; 8]); 2] = [\n",
            "    (\n",
            "        \"horzStripe\",\n",
            "        None,\n",
            "        [\n",
            "            0b1111_1111,\n",
            "            0b0000_0000,\n",
            "            0b0000_0000,\n",
            "            0b0000_0000,\n",
            "            0b0000_0000,\n",
            "            0b0000_0000,\n",
            "            0b0000_0000,\n",
            "            0b1000_0001,\n",
            "        ],\n",
            "    ),\n",
            "    (\n",
            "        \"pct12\",\n",
            "        Some(125),\n",
            "        [\n",
            "            0b0000_0000,\n",
            "            0b0000_0000,\n",
            "            0b0000_0000,\n",
            "            0b0000_0000,\n",
            "            0b0000_0000,\n",
            "            0b0000_0000,\n",
            "            0b0000_0000,\n",
            "            0b0000_0000,\n",
            "        ],\n",
            "    ),\n",
            "];\n",
        )
    );
}
