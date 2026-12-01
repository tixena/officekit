//! The functions of dates (ECMA-376 Part 1, sections 18.17.7.74, .78, .220, .234, .326 and
//! .351): `DATE`, `DAY`, `MONTH`, `NOW`, `TODAY` and `YEAR`, each a line of
//! [`FUNCTIONS`](super::FUNCTIONS).
//!
//! A date is a serial number in the workbook's date system (section 18.17.4.1: "A serial date-time
//! is a number that represents a date and time. This signed value is in units of days relative to
//! the base date for the selected date system"), which [`Book::date_system`](super::Book::date_system) gives. The date
//! system a workbook counts in depends on its class:
//!
//! - A Strict workbook's 1900 system counts as Part 1 says: the "base date
//!   for this system is 00:00:00 on December 30th, 1899, which has a serial date-time of 0", with
//!   January 1st, 0001 as its lower limit ([`DateSystem::V1900`]).
//! - A Transitional workbook's 1900 system is Part 4's (section 15.3.4, which replaces Part 1's
//!   text): "the lower limit is January 1, 1900, 00:00:00, which has a serial date-time of 1" and
//!   "the base date for this date base system is December 31, 1899, which has a serial date-time of
//!   0". Office counts a February 29th, 1900 at serial 60, so 1900-03-01 is 61 and no date is
//!   serial 0 or 60 ([`DateSystem::V1900Transitional`]).
//! - The 1904 system counts alike in both classes, from January 1st, 1904 at 0.
//!
//! The functions turn a date into a serial number and back by the conversion the number formats
//! show a date by (`date_serial` and `serial_date` of the number format module), so that a date a
//! formula makes shows as the same year, month and day.

#[cfg(test)]
mod tests;

use super::evaluate::Why;
use super::functions::{Argument, Context};
use super::helpers::whole;
use super::value::{self, ErrorValue, Operand, Reading, Value};
use crate::xlsx::number_format::{DateSystem, cell_date, date_serial, serial_date};

/// The serial date-time of a date.
///
/// Section 18.17.7.74: "Computes the serial date-time for the given date." For `year`: "A positive
/// number, truncated to an integer representing the year, that together with month and day
/// specifies the date whose serial date-time is to be computed. For the 1900 date system: If year
/// is in the range 0-99, inclusive, the year shall be interpreted as year + 1900. If year is in
/// the range 100-9999, inclusive, the year shall be interpreted as year. For the 1904 date system:
/// If year is in the range 0-1899, inclusive, the year shall be interpreted as year + 1900. If
/// year is in the range 1900-9999, inclusive, the year shall be interpreted as year." For
/// `month`: "A month, truncated to integer ... month shall be interpreted as the number of months
/// relative to the final month of the year prior to the specified year", so that 13 is January of
/// the next year and 0 December of the year before. For `day`: "A day, truncated to integer ...
/// day shall be interpreted as the number of days relative to the last day of the month (and its
/// associated year) prior to the month (and its associated year) as determined from month and
/// year." Return type: "The serial date-time for the given date. However, if year is outside the
/// acceptable range for the date system currently in use, #NUM! is returned." A date the system
/// has no serial number for, before its lower limit or after December 31st, 9999, is `#NUM!` too.
///
/// The section's examples of the 1900 system, `DATE(1899,1,1)` giving 693598, give the number of
/// Excel, which reads a year from 0 to 1899 as year + 1900. They contradict the section's own rule
/// for `year` ("100-9999 ... as year"), and the rule is followed: in a Transitional workbook a
/// year of 1899 is before the system's lower limit, `#NUM!`, and in a Strict one it is a day of
/// 1899 before the base date, serial -363.
pub(super) fn date(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    let [year, month, day] = arguments else {
        return Err(Why::UnreadFormula);
    };
    let (year_read, month_read, day_read) = (
        context.number(year)?,
        context.number(month)?,
        context.number(day)?,
    );
    let (year_number, month_number, day_number) = match (year_read, month_read, day_read) {
        (Ok(first), Ok(second), Ok(third)) => (first, second, third),
        (Err(error), _, _) | (_, Err(error), _) | (_, _, Err(error)) => {
            return Ok(Operand::Value(Value::Error(error)));
        }
    };
    let system = context.book().date_system();
    Ok(Operand::Value(
        counted_date(year_number, month_number, day_number, system)
            .map_or(Value::Error(ErrorValue::Number), Value::Number),
    ))
}

/// The day of the month of a date.
///
/// Section 18.17.7.78: "Computes the numeric day of the month in the Gregorian calendar [ISO 8601
/// §3.2.1] for the date and/or time having the given date-value, taking into account the current
/// date system." For `date-value`: "That date and/or time shall be expressed either as a serial
/// date-time, in which case, its fractional part is ignored, or as a string-constant having any
/// date and/or time format, in which case, any time information shall be ignored." Return type:
/// "The day of the month ... The returned value shall be in the range 1-31. However, if date-value
/// is out of range for the current date system, #NUM! is returned." See [`year`] for the argument.
pub(super) fn day(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    part(arguments, context, |(_year, _month, day)| day)
}

/// The month of a date.
///
/// Section 18.17.7.220: "Computes the numeric month in the Gregorian calendar [ISO 8601 §3.2.1]
/// for the date and/or time having the given date-value, taking into account the current date
/// system." Its `date-value` is that of [`day`]. Return type: "The month ... in the range 1-12.
/// However, if date-value is out of range for the current date system, #NUM! is returned." See
/// [`year`] for the argument.
pub(super) fn month(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    part(arguments, context, |(_year, month, _day)| month)
}

/// The serial date-time of the caller's moment.
///
/// Section 18.17.7.234: "Computes the serial date-time of the current date and time, taking into
/// account the current date system." Return type: "The serial date-time of the current date and
/// time." officekit reads no clock: the moment is the caller's, a serial date-time in the
/// workbook's own date system ([`Given::now`](super::Given::now)), the same for every call of one
/// calculation. With none given the formula is left as [`Why::NoMoment`].
pub(super) fn now(_arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    Ok(Operand::Value(Value::Number(context.moment()?)))
}

/// The serial date-time of the caller's day.
///
/// Section 18.17.7.326: "Computes the serial date-time of the current date, taking into account
/// the current date base system." Return type: "The serial date-time of the current date." It is
/// the whole part of the moment of [`now`], the day the moment is in.
pub(super) fn today(
    _arguments: &[Argument<'_>],
    context: &mut Context<'_>,
) -> Result<Operand, Why> {
    Ok(Operand::Value(Value::Number(context.moment()?.floor())))
}

/// The year of a date.
///
/// Section 18.17.7.351: "Computes the numeric year in the Gregorian calendar [ISO 8601 §3.2.1] for
/// the date and/or time having the given date-value, taking into account the current date
/// system." For `date-value`: "That date and/or time shall be expressed either as a serial
/// date-time, in which case, its fractional part is ignored, or as a string-constant having any
/// date and/or time format, in which case, any time information shall be ignored." Return type:
/// "The year ... The range of return values is determined by the date system currently in use.
/// However, if date-value is out of range for the current date system, #NUM! is returned."
///
/// A number, a logical value and a blank are read as a serial date-time, by [`value::number`]; its
/// fractional part is ignored by taking the day the serial date-time is in, the greatest whole
/// number that does not exceed it (section 18.17.4.2). A text that reads as a number is that
/// number, a date in the caller's [`Locale`](super::Locale) too when it gives one. Any other text
/// may be in any date format, which depends on a place: a text in the ISO 8601 forms of section
/// 18.17.4 is read (a date, a date and a time of day, or a time of day alone, which is serial 0),
/// and for any other text the formula is left as [`Why::UnreadDate`], and no date is guessed.
pub(super) fn year(arguments: &[Argument<'_>], context: &mut Context<'_>) -> Result<Operand, Why> {
    part(arguments, context, |(year, _month, _day)| {
        year.unsigned_abs()
    })
}

/// The date `year`, `month` and `day` count to as DATE says, as a serial number in `system`.
fn counted_date(year: f64, month: f64, day: f64, system: DateSystem) -> Option<f64> {
    let year_read = whole(year)?;
    let counted_year = match (system, year_read) {
        (DateSystem::V1904, 0..=1899)
        | (DateSystem::V1900 | DateSystem::V1900Transitional, 0..=99) => year_read + 1900,
        (DateSystem::V1904, 1900..=9999)
        | (DateSystem::V1900 | DateSystem::V1900Transitional, 100..=9999) => year_read,
        _ => return None,
    };
    let months = whole(month)?.checked_sub(1)?;
    let (adjusted_year, adjusted_month) = (
        counted_year.checked_add(months.div_euclid(12))?,
        months.rem_euclid(12) + 1,
    );
    let serial = date_serial(adjusted_year, adjusted_month, whole(day)?, system)?;
    i32::try_from(serial).ok().map(f64::from)
}

/// The part `pick` takes of the date the argument is, as a number.
fn part(
    arguments: &[Argument<'_>],
    context: &mut Context<'_>,
    pick: fn((i32, u32, u32)) -> u32,
) -> Result<Operand, Why> {
    let [argument] = arguments else {
        return Err(Why::UnreadFormula);
    };
    let found = context.value(argument)?;
    let system = context.book().date_system();
    let serial = match serial_of(&found, system, context.reading())? {
        Ok(serial) => serial,
        Err(error) => return Ok(Operand::Value(Value::Error(error))),
    };
    let date = whole(serial.floor())
        .and_then(|day| serial_date(day, system))
        .map(pick);
    Ok(Operand::Value(
        date.map_or(Value::Error(ErrorValue::Number), |found_part| {
            Value::Number(f64::from(found_part))
        }),
    ))
}

/// The serial date-time `found` stands for: a number as itself, a text that `reading` reads as a
/// number as that number, a text in an ISO 8601 form as its date; the formula is left for any
/// other text.
fn serial_of(
    found: &Value,
    system: DateSystem,
    reading: &Reading<'_>,
) -> Result<Result<f64, ErrorValue>, Why> {
    let Value::Text(text) = found else {
        return Ok(value::number(found));
    };
    if let Ok(number) = reading.number(found) {
        return Ok(Ok(number));
    }
    let date = cell_date(text, matches!(system, DateSystem::V1904)).ok_or(Why::UnreadDate)?;
    if !text.contains('T') && text.contains(':') {
        return Ok(Ok(0.0));
    }
    Ok(date_serial(
        i64::from(date.year),
        i64::from(date.month),
        i64::from(date.day),
        system,
    )
    .and_then(|serial| i32::try_from(serial).ok())
    .map(f64::from)
    .ok_or(ErrorValue::Number))
}
