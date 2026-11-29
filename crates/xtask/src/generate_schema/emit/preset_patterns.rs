//! The cells of each preset pattern of a pattern fill, written to
//! `crates/officekit/src/drawing/shape/patterns.rs`.
//!
//! `preset_patterns.toml` holds each pattern as 8 rows of 8 cells, read from its illustration in
//! section 20.1.10.51 of Part 1; the section's text gives the names it holds.

#[cfg(test)]
mod tests;

use core::fmt::{self, Write as _};
use core::slice;
use std::path::Path;

use anyhow::{Context as _, Result, bail};
use officekit_xml::ready::ready_now;
use os_shim::System;
use os_shim::bucket::Condition;

use super::namespaces;
use crate::generate_schema::inputs::Inputs;
use crate::generate_schema::standard_text;

/// Where the table is written, from the workspace root.
pub const PATH: &str = "crates/officekit/src/drawing/shape/patterns.rs";

/// The patterns as rows of `#` and `.`.
pub const DATA_PATH: &str = "crates/xtask/data/preset_patterns.toml";

/// The rows of a pattern, and the cells of a row.
const SIDE: usize = 8;

/// The patterns of `preset_patterns.toml`, each a name and its 8 rows from the top, sorted by
/// name: in each row bit 7 is the leftmost cell, set for a `#`.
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
        .map(|(name, pattern)| Ok((name.clone(), cells(name, pattern, DATA_PATH)?)))
        .collect::<Result<Vec<_>>>()?;
    rows.sort_unstable();
    Ok(rows)
}

/// The rows of the pattern `name` of the data at `path`, each a byte whose bit 7 is its leftmost
/// cell.
///
/// # Errors
///
/// A pattern whose `rows` are not 8 texts of 8 `#` or `.`.
pub fn cells(name: &str, pattern: &toml::Value, path: &str) -> Result<[u8; 8]> {
    let rows = pattern
        .get("rows")
        .and_then(toml::Value::as_array)
        .with_context(|| format!("the pattern {name} of {path} has no `rows`"))?;
    if rows.len() != SIDE {
        bail!(
            "the pattern {name} of {path} has {} rows, not 8",
            rows.len()
        );
    }
    let mut bytes = [0_u8; SIDE];
    for (byte, row) in bytes.iter_mut().zip(rows) {
        let text = row
            .as_str()
            .with_context(|| format!("a row of the pattern {name} of {path} is no text"))?;
        if text.chars().count() != SIDE {
            bail!("the row {text:?} of the pattern {name} of {path} is not 8 cells");
        }
        for cell in text.chars() {
            let set = match cell {
                '#' => 1,
                '.' => 0,
                other => {
                    bail!("the row {text:?} of the pattern {name} of {path} has {other:?}")
                }
            };
            *byte = (*byte << 1_u8) | set;
        }
    }
    Ok(bytes)
}

/// The rows of the patterns of `data_text`, sorted by name.
///
/// # Errors
///
/// No value in section 20.1.10.51 of `part1_text`, a value the section lists that has no
/// pattern, a pattern whose name the section does not list, or data [`patterns`] refuses.
pub fn table(part1_text: &str, data_text: &str) -> Result<Vec<(String, [u8; 8])>> {
    let listed = standard_text::preset_patterns(part1_text);
    if listed.is_empty() {
        bail!("section 20.1.10.51 lists no preset pattern");
    }
    let rows = patterns(data_text)?;
    if let Some(name) = listed
        .iter()
        .find(|name| !rows.iter().any(|(found, _)| found == *name))
    {
        bail!("section 20.1.10.51 lists {name}, which {DATA_PATH} has no pattern for");
    }
    if let Some((name, _)) = rows.iter().find(|(name, _)| !listed.contains(name)) {
        bail!("{DATA_PATH} has the pattern {name}, which section 20.1.10.51 does not list");
    }
    Ok(rows)
}

/// Read `preset_patterns.toml` and the names of section 20.1.10.51 of Part 1 and write the table;
/// the count of patterns written.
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
        "{header}\n//! The 8 rows of 8 cells of each preset pattern of ECMA-376 Part 1, section \
         20.1.10.51, from\n//! `{DATA_PATH}`.\n\n/// Each preset pattern's rows from the \
         top, sorted by name: in each row bit 7 is the leftmost\n/// cell, and a set bit is a cell \
         in the foreground colour.\npub(super) static PRESET_PATTERNS: [(&str, [u8; 8]); {}] = \
         [\n",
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
