//! A diagram layout shape's `dgm:adj` handles (section 21.4.2.1) as the named adjust values of a
//! preset shape.

use super::{Command, PRESETS, Preset, UnknownPreset};

/// What a handle's `val` is multiplied by to give a fraction-unit adjust value (1/100000ths).
const FRACTION_UNIT: f64 = 100_000.0;

/// What a handle's `val` is multiplied by to give an angle-unit adjust value (60000ths of a degree).
const ANGLE_UNIT: f64 = 60_000.0;

/// The preset's adjust guide names that its guides and paths use as an angle.
fn angle_names<'text>(found: &Preset<'text>) -> Vec<&'text str> {
    let mut names: Vec<&str> = Vec::new();
    for path in found.paths {
        for command in path.commands {
            if let &Command::ArcTo {
                h_r,
                st_ang,
                sw_ang,
                w_r,
            } = command
            {
                names.extend(
                    [st_ang, sw_ang]
                        .into_iter()
                        .filter(|&n| n != h_r && n != w_r),
                );
            }
        }
    }
    for &(_, formula) in found.guides {
        let mut words = formula.split_whitespace();
        if matches!(words.next(), Some("cos" | "sin" | "tan")) {
            names.extend(words.nth(1));
        }
    }
    loop {
        let before = names.len();
        for &(name, formula) in found.guides {
            if !names.contains(&name) {
                continue;
            }
            let mut words = formula.split_whitespace();
            let operands: Vec<&str> = match words.next() {
                Some("pin" | "+-") => words.take(3).collect(),
                Some("+/" | "min" | "max") => words.take(2).collect(),
                Some("val" | "abs" | "*/") => words.take(1).collect(),
                Some("?:") => words.skip(1).take(2).collect(),
                _ => Vec::new(),
            };
            for operand in operands {
                if !names.contains(&operand) {
                    names.push(operand);
                }
            }
        }
        if names.len() == before {
            break;
        }
    }
    names
}

/// `val` times `unit`, rounded to a whole number; `None` for a `val` that is not a finite
/// `xsd:double` or a value that does not fit.
fn scaled(val: &str, unit: f64) -> Option<i64> {
    let number = val
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|number| number.is_finite())?;
    format!("{:.0}", (number * unit).round()).parse().ok()
}

/// The named adjust values of the preset `name` that the diagram layout shape's `dgm:adj`
/// handles, each an `idx` and a `val` text, state (section 21.4.2.1), in the preset's own units.
///
/// The standard names no unit for `val`; the rule here is the one Office's own layout definitions
/// follow: `val` is the adjust value with the preset's unit divided out. For an adjust guide the
/// preset uses as an angle (its default is in 60000ths of a degree, as `arc`'s `adj1`), `val` is in
/// degrees and the value is `val` times 60000; for every other adjust guide `val` is a fraction
/// and the value is `val` times 100000, so `.1` on `roundRect`, as the `hierarchy1` layout writes
/// it, is `adj` 10000. `idx` counts from 1 along the preset's adjust guides in definition order.
/// A handle past the last adjust guide, or with a `val` that is no finite number, is left out; the
/// rest come in the order given. `upArrow` has the adjust guides of `downArrow`.
///
/// # Errors
///
/// [`UnknownPreset`] for a name `presetShapeDefinitions.xml` does not define, `upArrow` apart.
pub fn preset_adjusts(
    name: &str,
    handles: &[(u32, &str)],
) -> Result<Vec<(&'static str, i64)>, UnknownPreset> {
    let looked_up = if name == "upArrow" { "downArrow" } else { name };
    let found = PRESETS
        .binary_search_by(|candidate| candidate.name.cmp(looked_up))
        .ok()
        .and_then(|index| PRESETS.get(index))
        .ok_or_else(|| UnknownPreset(name.to_owned()))?;
    let angles = angle_names(found);
    Ok(handles
        .iter()
        .filter_map(|&(idx, val)| {
            let (guide, _) = usize::try_from(idx)
                .ok()
                .and_then(|position| position.checked_sub(1))
                .and_then(|position| found.adjust.get(position))?;
            let unit = if angles.contains(guide) {
                ANGLE_UNIT
            } else {
                FRACTION_UNIT
            };
            Some((*guide, scaled(val, unit)?))
        })
        .collect())
}
