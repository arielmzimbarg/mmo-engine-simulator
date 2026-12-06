//! The single fixed-point type.
//!
//! `Fixed` is an `i64` counting units of 1/[`SCALE`]: **SCALE = 10 000**, i.e. four
//! decimal places. `1.25` is stored as `12_500`. Range is about ±922 337 203 685 477.
//!
//! Rounding: `*`, `/`, [`Fixed::from_ratio`] and [`Fixed::round_to_int`] round to the
//! nearest representable value, **ties away from zero** (`0.00005 -> 0.0001`,
//! `-0.00005 -> -0.0001`). Intermediates use i128, so only the final result can
//! overflow. Operators panic on overflow; `checked_*` return `None`.
//!
//! Text form (Display / [`Fixed::parse`]): optional `-`, integer part without
//! leading zeros, then `.` and 1..=4 digits without trailing zeros, omitted when
//! zero. Examples: `0`, `3`, `-0.5`, `1.25`, `0.0001`.

use crate::canon::{Canon, DecodeError, Reader};
use std::fmt;
use std::ops::{Add, Div, Mul, Neg, Sub};

/// Fixed-point scale: one unit is 1/10 000.
pub const SCALE: i64 = 10_000;
/// Decimal places implied by [`SCALE`].
pub const DECIMALS: usize = 4;

#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct Fixed(i64);

/// `n / d` rounded to nearest, ties away from zero. `None` if `d == 0` or the
/// result does not fit in i64.
pub fn div_round(n: i128, d: i128) -> Option<i64> {
    if d == 0 {
        return None;
    }
    let q = n / d; // truncates toward zero
    let r = n % d;
    let q = if 2 * r.unsigned_abs() >= d.unsigned_abs() {
        if (n < 0) != (d < 0) { q - 1 } else { q + 1 }
    } else {
        q
    };
    i64::try_from(q).ok()
}

impl Fixed {
    pub const ZERO: Fixed = Fixed(0);
    pub const ONE: Fixed = Fixed(SCALE);
    pub const MAX: Fixed = Fixed(i64::MAX);
    pub const MIN: Fixed = Fixed(i64::MIN);

    /// From raw units of 1/SCALE.
    pub const fn from_raw(raw: i64) -> Fixed {
        Fixed(raw)
    }

    pub const fn raw(self) -> i64 {
        self.0
    }

    /// From a whole number. Panics on overflow.
    pub const fn from_int(n: i64) -> Fixed {
        match n.checked_mul(SCALE) {
            Some(v) => Fixed(v),
            None => panic!("Fixed::from_int overflow"),
        }
    }

    /// `num / den`, rounded. `None` if `den == 0` or out of range.
    pub fn from_ratio(num: i64, den: i64) -> Option<Fixed> {
        div_round(num as i128 * SCALE as i128, den as i128).map(Fixed)
    }

    /// Nearest whole number, ties away from zero.
    pub fn round_to_int(self) -> i64 {
        div_round(self.0 as i128, SCALE as i128).expect("in range")
    }

    pub fn checked_add(self, rhs: Fixed) -> Option<Fixed> {
        self.0.checked_add(rhs.0).map(Fixed)
    }

    pub fn checked_sub(self, rhs: Fixed) -> Option<Fixed> {
        self.0.checked_sub(rhs.0).map(Fixed)
    }

    pub fn checked_mul(self, rhs: Fixed) -> Option<Fixed> {
        div_round(self.0 as i128 * rhs.0 as i128, SCALE as i128).map(Fixed)
    }

    pub fn checked_div(self, rhs: Fixed) -> Option<Fixed> {
        div_round(self.0 as i128 * SCALE as i128, rhs.0 as i128).map(Fixed)
    }

    pub fn abs(self) -> Fixed {
        Fixed(self.0.checked_abs().expect("Fixed::abs overflow"))
    }

    /// Clamp into `lo..=hi`.
    pub fn clamp(self, lo: Fixed, hi: Fixed) -> Fixed {
        Ord::clamp(self, lo, hi)
    }

    /// Parse the text form (see module docs). Accepts non-canonical input such as
    /// `1.50` or `00.5`; callers needing canonical text compare `to_string()`.
    pub fn parse(s: &str) -> Result<Fixed, String> {
        let (neg, body) = match s.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, s),
        };
        let (int_part, frac_part) = match body.split_once('.') {
            Some((i, f)) => (i, Some(f)),
            None => (body, None),
        };
        let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
        if !digits(int_part) {
            return Err(format!("`{s}` is not a decimal number"));
        }
        let mut frac_raw: i128 = 0;
        if let Some(f) = frac_part {
            if !digits(f) {
                return Err(format!("`{s}` is not a decimal number"));
            }
            if f.len() > DECIMALS {
                return Err(format!("`{s}` has more than {DECIMALS} decimal places"));
            }
            let padded = format!("{f:0<width$}", width = DECIMALS);
            frac_raw = padded.parse::<i128>().expect("digits");
        }
        let int_val: i128 = int_part
            .parse::<i128>()
            .map_err(|_| format!("`{s}` is out of range"))?;
        let mag = int_val
            .checked_mul(SCALE as i128)
            .and_then(|v| v.checked_add(frac_raw))
            .ok_or_else(|| format!("`{s}` is out of range"))?;
        let raw = if neg { -mag } else { mag };
        i64::try_from(raw).map(Fixed).map_err(|_| format!("`{s}` is out of range"))
    }
}

impl fmt::Display for Fixed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mag = self.0.unsigned_abs();
        let sign = if self.0 < 0 { "-" } else { "" };
        let int = mag / SCALE as u64;
        let frac = mag % SCALE as u64;
        if frac == 0 {
            write!(f, "{sign}{int}")
        } else {
            let digits = format!("{frac:0width$}", width = DECIMALS);
            write!(f, "{sign}{int}.{}", digits.trim_end_matches('0'))
        }
    }
}

impl Add for Fixed {
    type Output = Fixed;
    fn add(self, rhs: Fixed) -> Fixed {
        self.checked_add(rhs).expect("Fixed add overflow")
    }
}

impl Sub for Fixed {
    type Output = Fixed;
    fn sub(self, rhs: Fixed) -> Fixed {
        self.checked_sub(rhs).expect("Fixed sub overflow")
    }
}

impl Mul for Fixed {
    type Output = Fixed;
    fn mul(self, rhs: Fixed) -> Fixed {
        self.checked_mul(rhs).expect("Fixed mul overflow")
    }
}

impl Div for Fixed {
    type Output = Fixed;
    fn div(self, rhs: Fixed) -> Fixed {
        self.checked_div(rhs).expect("Fixed div by zero or overflow")
    }
}

impl Neg for Fixed {
    type Output = Fixed;
    fn neg(self) -> Fixed {
        Fixed(self.0.checked_neg().expect("Fixed neg overflow"))
    }
}

impl Canon for Fixed {
    fn encode(&self, out: &mut Vec<u8>) {
        self.0.encode(out)
    }
    fn decode(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
        Ok(Fixed(i64::decode(r)?))
    }
    fn schema(out: &mut String) {
        out.push_str("Fixed");
    }
}
