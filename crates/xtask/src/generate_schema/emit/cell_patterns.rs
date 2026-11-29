//! The cells of each pattern of a cell fill, written to
//! `crates/officekit/src/xlsx/format/patterns.rs`.
//!
//! `cell_patterns.toml` holds each pattern as 8 rows of 8 cells, read from its picture in section
//! 18.18.55 of Part 1; the section's text gives the names it holds.

#[cfg(test)]
mod tests;

use core::fmt::{self, Write as _};
use core::slice;
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use officekit_xml::ready::ready_now;
use os_shim::System;
use os_shim::bucket::Condition;

use super::{namespaces, preset_patterns};
use crate::generate_schema::inputs::Inputs;
use crate::generate_schema::standard_text;

/// Where the table is written, from the workspace root.
pub const PATH: &str = "crates/officekit/src/xlsx/format/patterns.rs";

/// The patterns as rows of `#` and `.`.
pub const DATA_PATH: &str = "crates/xtask/data/cell_patterns.toml";

/// The values of `ST_PatternType` that are no pattern: no fill, and the foreground colour alone.
const UNPATTERNED: [&str; 2] = ["none", "solid"];

/// The patterns of `cell_patterns.toml`, each a name and its 8 rows from the top, sorted by name:
/// in each row bit 7 is the leftmost cell, set for a `#`.
///
/// # Errors
///
/// Text that is not TOML, no pattern, or a pattern whose `rows` are not 8 texts of 8 `#` or `.`.
pub fn patterns(text: &str) -> Result<Vec<(String, [u8; 8])>> {
    let table: toml::Table = text
        .parse()
        .with_context(|| format!("{DATA_PATH} is not TOML"))?;
    if table.is_empty() {
        bail!("{DATA_PATH} has no pattern");
    }
    let mut rows = table
        .iter()
        .map(|(name, pattern)| {
            Ok((
                name.clone(),
                preset_patterns::cells(name, pattern, DATA_PATH)?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    rows.sort_unstable();
    Ok(rows)
}

/// The rows of the patterns of `data_text`, sorted by name.
///
/// # Errors
///
/// No value in section 18.18.55 of `part1_text`, a value the section lists that has no pattern
/// and is neither `none` nor `solid`, a pattern for `none` or `solid`, a pattern whose name the
/// section does not list, or data [`patterns`] refuses.
pub fn table(part1_text: &str, data_text: &str) -> Result<Vec<(String, [u8; 8])>> {
    let listed = standard_text::cell_patterns(part1_text);
    if listed.is_empty() {
        bail!("section 18.18.55 lists no pattern type");
    }
    let rows = patterns(data_text)?;
    if let Some(name) = listed.iter().find(|name| {
        !UNPATTERNED.contains(&name.as_str()) && !rows.iter().any(|(found, _)| found == *name)
    }) {
        bail!("section 18.18.55 lists {name}, which {DATA_PATH} has no pattern for");
    }
    if let Some((name, _)) = rows
        .iter()
        .find(|(name, _)| UNPATTERNED.contains(&name.as_str()))
    {
        bail!("{DATA_PATH} has a pattern for {name}, which is no pattern");
    }
    if let Some((name, _)) = rows.iter().find(|(name, _)| !listed.contains(name)) {
        bail!("{DATA_PATH} has the pattern {name}, which section 18.18.55 does not list");
    }
    Ok(rows)
}

/// Read `cell_patterns.toml` and the names of section 18.18.55 of Part 1 and write the table; the
/// count of patterns written.
///
/// # Errors
///
/// An input that cannot be read, data [`table`] refuses, or an output that cannot be written.
pub fn emit<S>(system: &S, inputs: &Inputs) -> Result<usize>
where
    S: System + ?Sized,
{
    let text = ready_now(system.read_to_string(&inputs.part1_text))
        .with_context(|| format!("cannot read {}", inputs.part1_text.display()))?;
    let data_text = ready_now(system.read_to_string(Path::new(DATA_PATH)))
        .with_context(|| format!("cannot read {DATA_PATH}"))?;
    let rows = table(&text, &data_text)?;
    let header = namespaces::header(
        inputs.checksums(),
        inputs.tools(),
        slice::from_ref(&inputs.part1_text),
        &[(Path::new(DATA_PATH), data_text.as_bytes())],
    )?;
    let out = Path::new(PATH);
    if let Some(parent) = out.parent() {
        ready_now(system.create_dir_all(parent))
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    ready_now(system.write(out, render(&header, &rows).as_bytes(), Condition::None))
        .with_context(|| format!("cannot write {}", out.display()))?;
    Ok(rows.len())
}

/// The table's source: `header`, then one entry per pattern in the order given, each row a binary
/// literal on its own line.
#[must_use = "this only returns the value"]
pub fn render(header: &str, rows: &[(String, [u8; 8])]) -> String {
    let mut text = format!(
        "{header}\n//! The 8 rows of 8 cells of each pattern of a cell fill, ECMA-376 Part 1, section \
         18.18.55, from\n//! `{DATA_PATH}`.\n\n/// Each pattern's rows from the top, sorted by name: \
         in each row bit 7 is the leftmost cell, and a\n/// set bit is a cell in the foreground \
         colour.\npub(super) static CELL_PATTERNS: [(&str, [u8; 8]); {}] = [\n",
        rows.len()
    );
    for (name, cells) in rows {
        let _: fmt::Result = writeln!(text, "    (\n        \"{name}\",\n        [");
        for row in cells {
            let _: fmt::Result =
                writeln!(text, "            0b{:04b}_{:04b},", row >> 4_u8, row & 0xF);
        }
        text.push_str("        ],\n    ),\n");
    }
    text.push_str("];\n");
    text
}
