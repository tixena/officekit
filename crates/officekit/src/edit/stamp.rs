//! The time and the ids an operation writes.

use core::fmt::{self, Write as _};
use std::time::{SystemTime, UNIX_EPOCH};

use sha1::{Digest as _, Sha1};

use crate::xlsx::number_format::{DateSystem, serial_date};

#[cfg(test)]
mod tests;

/// `now` in UTC as Office writes a comment's time: `2026-12-22T17:10:43.408`.
pub fn instant(now: SystemTime) -> String {
    let since = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = since.as_secs();
    let (year, month, day) = i64::try_from(seconds / 86_400)
        .ok()
        .and_then(|days| DateSystem::V1900.serial_day(days))
        .and_then(|serial| serial_date(serial, DateSystem::V1900))
        .unwrap_or((1970_i32, 1, 1));
    let clock = seconds % 86_400;
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}",
        clock / 3_600,
        clock % 3_600 / 60,
        clock % 60,
        since.subsec_millis()
    )
}

/// The SHA-1 of `time`, `purpose` and `count`, each on a line, in the form of a version 5 UUID.
pub fn guid(time: &str, purpose: &str, count: u32) -> String {
    let hash: [u8; 20] = Sha1::digest(format!("{time}\n{purpose}\n{count}")).into();
    let mut hex = String::new();
    for (index, byte) in hash.iter().take(16).enumerate() {
        let written = match index {
            6 => (byte & 0x0F) | 0x50,
            8 => (byte & 0x3F) | 0x80,
            _ => *byte,
        };
        if matches!(index, 4 | 6 | 8 | 10) {
            hex.push('-');
        }
        let _: fmt::Result = write!(hex, "{written:02X}");
    }
    format!("{{{hex}}}")
}
