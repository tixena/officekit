//! A number exactly as its decimal text writes it, and the sums, differences and products of such
//! numbers, worked out with no rounding.

#[cfg(test)]
mod tests;

use core::cmp::Ordering;

/// The greatest power of ten of a double's first digit (XML Schema Part 2, section 3.2.5).
const LARGEST: i64 = 308;

/// The least power of ten of a double's first digit; a number below it is zero.
const SMALLEST: i64 = -324;

/// A number: its digits times ten to `power`, negative when `negative`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Exact {
    /// One digit, 0 to 9, per entry, the least significant first; no zero first or last, and none
    /// at all for zero.
    digits: Vec<u8>,
    negative: bool,
    /// The power of ten of the first digit.
    power: i64,
}

impl Exact {
    /// The count `count`.
    pub(super) fn count(count: usize) -> Self {
        Self::whole(false, count as u128)
    }

    /// The greatest whole number not above this one; `None` beyond an `i64`.
    pub(super) fn floor(&self) -> Option<i64> {
        let mut whole = 0_i64;
        let mut dropped = false;
        for (at, digit) in self.digits.iter().enumerate().rev() {
            let place = self.power.checked_add(i64::try_from(at).ok()?)?;
            if place < 0 {
                dropped |= *digit != 0;
                continue;
            }
            let worth = 10_i64
                .checked_pow(u32::try_from(place).ok()?)?
                .checked_mul(i64::from(*digit))?;
            whole = whole.checked_add(worth)?;
        }
        if self.negative {
            whole.checked_neg()?.checked_sub(i64::from(dropped))
        } else {
            Some(whole)
        }
    }

    /// The whole number `value`.
    pub(super) fn integer(value: i128) -> Self {
        Self::whole(value < 0, value.unsigned_abs())
    }

    pub(super) const fn is_zero(&self) -> bool {
        self.digits.is_empty()
    }

    /// This number less `other`.
    pub(super) fn minus(&self, other: &Self) -> Self {
        self.plus(&other.negated())
    }

    fn negated(&self) -> Self {
        Self {
            digits: self.digits.clone(),
            negative: !self.negative && !self.is_zero(),
            power: self.power,
        }
    }

    /// The number of `digits`, the least significant first, times ten to `power`.
    fn normal(negative: bool, mut digits: Vec<u8>, power: i64) -> Self {
        while digits.last() == Some(&0) {
            digits.pop();
        }
        let zeros = digits.iter().take_while(|digit| **digit == 0).count();
        digits.drain(..zeros);
        if digits.is_empty() {
            return Self::default();
        }
        Self {
            digits,
            negative,
            power: power.saturating_add(count(zeros)),
        }
    }

    /// The number the text of an XML Schema double, or of a formula's numerical constant, states:
    /// a sign, digits with a full stop among them or not, and an exponent (XML Schema Part 2,
    /// section 3.2.5; ECMA-376 Part 1, section 18.17.2.1). `None` for `INF`, `-INF`, `NaN`, no
    /// number, and a number beyond a double's range; a number below that range is zero.
    pub(super) fn parse(written: &str) -> Option<Self> {
        let text = written.trim_matches([' ', '\t', '\n', '\r']);
        let (negative, unsigned) = match text.as_bytes().first() {
            Some(b'-') => (true, &text[1..]),
            Some(b'+') => (false, &text[1..]),
            _ => (false, text),
        };
        let (mantissa, exponent_text) = unsigned
            .split_once(['e', 'E'])
            .map_or((unsigned, None), |(before, after)| (before, Some(after)));
        let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
        let decimal = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
        if (whole.is_empty() && fraction.is_empty()) || !decimal(whole) || !decimal(fraction) {
            return None;
        }
        let exponent = match exponent_text {
            Some(stated) => {
                let digits = stated.strip_prefix(['+', '-']).unwrap_or(stated);
                if digits.is_empty() || !decimal(digits) {
                    return None;
                }
                stated.parse::<i64>().ok()?
            }
            None => 0,
        };
        let digits = whole
            .bytes()
            .chain(fraction.bytes())
            .rev()
            .map(|byte| byte - b'0')
            .collect();
        let number = Self::normal(
            negative,
            digits,
            exponent.checked_sub(count(fraction.len()))?,
        );
        if number.is_zero() {
            return Some(number);
        }
        let first = number.power.checked_add(count(number.digits.len()) - 1)?;
        if first < SMALLEST {
            Some(Self::default())
        } else {
            (first <= LARGEST).then_some(number)
        }
    }

    /// This number plus `other`.
    pub(super) fn plus(&self, other: &Self) -> Self {
        if self.is_zero() {
            return other.clone();
        }
        if other.is_zero() {
            return self.clone();
        }
        let power = self.power.min(other.power);
        let left = shifted(&self.digits, self.power - power);
        let right = shifted(&other.digits, other.power - power);
        if self.negative == other.negative {
            return Self::normal(self.negative, add(&left, &right), power);
        }
        match compare(&left, &right) {
            Ordering::Greater => Self::normal(self.negative, subtract(&left, &right), power),
            Ordering::Less => Self::normal(other.negative, subtract(&right, &left), power),
            Ordering::Equal => Self::default(),
        }
    }

    /// This number times ten to `power`.
    pub(super) fn scaled(&self, power: i64) -> Self {
        if self.is_zero() {
            return Self::default();
        }
        Self {
            digits: self.digits.clone(),
            negative: self.negative,
            power: self.power.saturating_add(power),
        }
    }

    /// -1, 0 or 1 as this number is below, at or above zero.
    pub(super) const fn signum(&self) -> i8 {
        if self.is_zero() {
            0
        } else if self.negative {
            -1
        } else {
            1
        }
    }

    /// This number times `other`.
    pub(super) fn times(&self, other: &Self) -> Self {
        Self::normal(
            self.negative != other.negative,
            multiply(&self.digits, &other.digits),
            self.power.saturating_add(other.power),
        )
    }

    /// The nearest double to this number.
    pub(super) fn to_f64(&self) -> f64 {
        let digits: String = self
            .digits
            .iter()
            .rev()
            .map(|digit| char::from(b'0' + digit))
            .collect();
        let sign = if self.negative { "-" } else { "" };
        format!("{sign}{digits}e{}", self.power)
            .parse()
            .unwrap_or_default()
    }

    /// The whole number `magnitude`, negative when `negative`.
    fn whole(negative: bool, magnitude: u128) -> Self {
        let mut digits = Vec::new();
        let mut rest = magnitude;
        while rest > 0 {
            digits.push(u8::try_from(rest % 10).unwrap_or_default());
            rest /= 10;
        }
        Self::normal(negative, digits, 0)
    }
}

impl Ord for Exact {
    fn cmp(&self, other: &Self) -> Ordering {
        self.signum().cmp(&other.signum()).then_with(|| {
            let first = |number: &Self| number.power + count(number.digits.len());
            let magnitude = first(self)
                .cmp(&first(other))
                .then_with(|| self.digits.iter().rev().cmp(other.digits.iter().rev()));
            if self.negative {
                magnitude.reverse()
            } else {
                magnitude
            }
        })
    }
}

impl PartialOrd for Exact {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// `part` over `whole` in `unit`ths, to the nearest, a half up: 0 when `part` is not above zero,
/// and `unit` when it is not below `whole`.
pub(super) fn share(part: &Exact, whole: &Exact, unit: u32) -> u32 {
    if part.signum() <= 0 {
        return 0;
    }
    if part >= whole {
        return unit;
    }
    // The greatest `q` with `q * 2 * whole <= 2 * part * unit + whole`: the rounded quotient.
    let target = part
        .times(&Exact::integer(2 * i128::from(unit)))
        .plus(whole);
    let twice = whole.times(&Exact::integer(2));
    let (mut low, mut high) = (0_u32, unit);
    while low < high {
        let middle = low + (high - low).div_ceil(2);
        if twice.times(&Exact::integer(i128::from(middle))) <= target {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    low
}

/// The digits of the sum of `left` and `right`.
fn add(left: &[u8], right: &[u8]) -> Vec<u8> {
    let length = left.len().max(right.len());
    let mut sum = Vec::with_capacity(length + 1);
    let mut carry = 0_u8;
    for at in 0..length {
        let total =
            left.get(at).copied().unwrap_or(0) + right.get(at).copied().unwrap_or(0) + carry;
        sum.push(total % 10);
        carry = total / 10;
    }
    if carry > 0 {
        sum.push(carry);
    }
    sum
}

/// The order of two whole numbers' digits, neither with a zero last.
fn compare(left: &[u8], right: &[u8]) -> Ordering {
    left.len()
        .cmp(&right.len())
        .then_with(|| left.iter().rev().cmp(right.iter().rev()))
}

/// `length` as a count a power of ten can be added to.
fn count(length: usize) -> i64 {
    i64::try_from(length).unwrap_or(i64::MAX)
}

/// The digits of the product of `left` and `right`.
fn multiply(left: &[u8], right: &[u8]) -> Vec<u8> {
    let mut product = vec![0_u8; left.len() + right.len()];
    for (from, high) in left.iter().enumerate() {
        let mut carry = 0_u8;
        for (offset, low) in right.iter().enumerate() {
            if let Some(slot) = product.get_mut(from + offset) {
                let total = *slot + high * low + carry;
                *slot = total % 10;
                carry = total / 10;
            }
        }
        let mut at = from + right.len();
        while carry > 0 {
            let Some(slot) = product.get_mut(at) else {
                break;
            };
            let total = *slot + carry;
            *slot = total % 10;
            carry = total / 10;
            at += 1;
        }
    }
    product
}

/// `digits` times ten to `places`.
fn shifted(digits: &[u8], places: i64) -> Vec<u8> {
    let mut moved = vec![0_u8; usize::try_from(places).unwrap_or(0)];
    moved.extend_from_slice(digits);
    moved
}

/// The digits of `larger` less `smaller`, `larger` not the smaller.
fn subtract(larger: &[u8], smaller: &[u8]) -> Vec<u8> {
    let mut difference = Vec::with_capacity(larger.len());
    let mut borrow = 0_u8;
    for (at, digit) in larger.iter().enumerate() {
        let taken = smaller.get(at).copied().unwrap_or(0) + borrow;
        if *digit >= taken {
            difference.push(digit - taken);
            borrow = 0;
        } else {
            difference.push(digit + 10 - taken);
            borrow = 1;
        }
    }
    difference
}
