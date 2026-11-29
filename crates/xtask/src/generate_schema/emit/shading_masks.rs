//! The mask of each shading pattern of a Word shading, written to
//! `crates/officekit/src/docx/lines/shading_masks.rs`.
//!
//! `shading_masks.toml` holds each mask as 8 rows of 8 cells, read from its picture in section
//! 17.18.78 of Part 1, and the share each `pct` value's title names; the section's text gives the
//! names it holds and the titles the shares are checked against.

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
pub const PATH: &str = "crates/officekit/src/docx/lines/shading_masks.rs";

/// The masks as rows of `#` and `.`.
pub const DATA_PATH: &str = "crates/xtask/data/shading_masks.toml";

/// A shading pattern: its name, the percent a `pct` value's title names in tenths, and its 8 rows
/// from the top, in each row bit 7 the leftmost cell, set for a `#`.
pub type Mask = (String, Option<u16>, [u8; 8]);

/// The masks of `shading_masks.toml`, sorted by name.
///
/// # Errors
///
/// Text that is not TOML, no mask, a `share` that is no whole number from 0 to 65535, or a mask
/// whose `rows` are not 8 texts of 8 `#` or `.`.
pub fn masks(text: &str) -> Result<Vec<Mask>> {
    let table: toml::Table = text
        .parse()
        .with_context(|| format!("{DATA_PATH} is not TOML"))?;
    if table.is_empty() {
        bail!("{DATA_PATH} has no mask");
    }
    let mut masks = table
        .iter()
        .map(|(name, mask)| {
            let share = mask
                .get("share")
                .map(|value| {
                    value
                        .as_integer()
                        .and_then(|number| u16::try_from(number).ok())
                        .with_context(|| {
                            format!(
                                "the share of the mask {name} of {DATA_PATH} is no whole number \
                                 from 0 to 65535"
                            )
                        })
                })
                .transpose()?;
            let rows = preset_patterns::cells(name, mask, DATA_PATH)?;
            Ok((name.clone(), share, rows))
        })
        .collect::<Result<Vec<_>>>()?;
    masks.sort_unstable();
    Ok(masks)
}

/// The title a `pct` value with `share` has: `12.5% Fill Pattern` for 125.
fn title_of(share: u16) -> String {
    match share % 10 {
        0 => format!("{}% Fill Pattern", share / 10),
        tenth => format!("{}.{tenth}% Fill Pattern", share / 10),
    }
}

/// The masks of `data_text`, sorted by name, checked against section 17.18.78 of `part1_text`.
///
/// # Errors
///
/// No value in the section, a value the section lists that has no mask, a mask whose name the
/// section does not list, a `pct` value with no share or with one its title does not name, a
/// share on a value that is no `pct` one, or data [`masks`] refuses.
pub fn table(part1_text: &str, data_text: &str) -> Result<Vec<Mask>> {
    let listed = standard_text::shading_patterns(part1_text);
    if listed.is_empty() {
        bail!("section 17.18.78 lists no shading pattern");
    }
    let masks = masks(data_text)?;
    for (name, title) in &listed {
        let Some((_, share, _)) = masks.iter().find(|(found, _, _)| found == name) else {
            bail!("section 17.18.78 lists {name}, which {DATA_PATH} has no mask for");
        };
        match (name.starts_with("pct"), *share) {
            (true, Some(stated)) if title_of(stated) == *title => {}
            (true, Some(stated)) => {
                bail!(
                    "the share {stated} of {name} in {DATA_PATH} is not what its title {title:?} names"
                )
            }
            (true, None) => bail!("{name} has no share in {DATA_PATH}"),
            (false, Some(_)) => bail!("{name} has a share in {DATA_PATH}, and is no `pct` value"),
            (false, None) => {}
        }
    }
    if let Some((name, _, _)) = masks
        .iter()
        .find(|(name, _, _)| !listed.iter().any(|(found, _)| found == name))
    {
        bail!("{DATA_PATH} has the mask {name}, which section 17.18.78 does not list");
    }
    Ok(masks)
}

/// Read `shading_masks.toml` and section 17.18.78 of Part 1 and write the table; the count of masks
/// written.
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
    let masks = table(&text, &data_text)?;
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
    ready_now(system.write(out, render(&header, &masks).as_bytes(), Condition::None))
        .with_context(|| format!("cannot write {}", out.display()))?;
    Ok(masks.len())
}

/// The table's source: `header`, then one entry per mask in the order given, each row a binary
/// literal on its own line.
#[must_use = "this only returns the value"]
pub fn render(header: &str, masks: &[Mask]) -> String {
    let mut text = format!(
        "{header}\n//! The 8 rows of 8 cells of the mask of each shading pattern of ECMA-376 Part 1, \
         section\n//! 17.18.78, from `{DATA_PATH}`.\n\n/// Each shading pattern sorted by name, \
         with the percent a `pct` value's title names, in\n/// tenths, and its rows from the top: \
         in each row bit 7 is the leftmost cell, and a set bit is a\n/// cell in the pattern \
         colour.\npub(super) static SHADING_MASKS: [(&str, Option<u16>, [u8; 8]); {}] = [\n",
        masks.len()
    );
    for (name, share, rows) in masks {
        let _: fmt::Result = writeln!(text, "    (\n        \"{name}\",");
        let _: fmt::Result = match share {
            Some(tenths) => writeln!(text, "        Some({tenths}),"),
            None => writeln!(text, "        None,"),
        };
        text.push_str("        [\n");
        for row in rows {
            let _: fmt::Result =
                writeln!(text, "            0b{:04b}_{:04b},", row >> 4_u8, row & 0xF);
        }
        text.push_str("        ],\n    ),\n");
    }
    text.push_str("];\n");
    text
}
