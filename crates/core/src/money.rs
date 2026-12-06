//! Integer money.
//!
//! `Money` is a signed `i64` count of **cents** (1/100 of the currency unit).
//! Never stored as `Fixed` or float. Arithmetic is exact; the only rounding is
//! [`Money::mul_fixed`] (half away from zero, to the cent). [`Money::split`]
//! divides an amount into parts that always add back to the original.
//!
//! Text form (Display): `12.34`, `-0.05`, `0.00`. Data files store plain cents.

use crate::canon::{Canon, DecodeError, Reader};
use crate::fixed::{Fixed, SCALE, div_round};
use std::fmt;
use std::ops::{Add, Neg, Sub};

#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct Money(i64);

impl Money {
    pub const ZERO: Money = Money(0);

    pub const fn from_cents(cents: i64) -> Money {
        Money(cents)
    }

    pub const fn cents(self) -> i64 {
        self.0
    }

    pub fn checked_add(self, rhs: Money) -> Option<Money> {
        self.0.checked_add(rhs.0).map(Money)
    }

    pub fn checked_sub(self, rhs: Money) -> Option<Money> {
        self.0.checked_sub(rhs.0).map(Money)
    }

    /// `self * qty` exactly. `None` on overflow.
    pub fn checked_times(self, qty: i64) -> Option<Money> {
        self.0.checked_mul(qty).map(Money)
    }

    /// `self * f`, rounded to the nearest cent, ties away from zero
    /// (e.g. a tax rate or price multiplier). `None` on overflow.
    pub fn mul_fixed(self, f: Fixed) -> Option<Money> {
        div_round(self.0 as i128 * f.raw() as i128, SCALE as i128).map(Money)
    }

    /// Split into `parts` amounts that sum exactly to `self`. Amounts differ by at
    /// most one cent; the larger ones come first. Panics if `parts == 0`.
    pub fn split(self, parts: u32) -> Vec<Money> {
        assert!(parts > 0, "Money::split into 0 parts");
        let n = parts as i64;
        let base = self.0.div_euclid(n);
        let extra = self.0.rem_euclid(n);
        (0..n).map(|i| Money(base + i64::from(i < extra))).collect()
    }
}

impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let mag = self.0.unsigned_abs();
        write!(f, "{sign}{}.{:02}", mag / 100, mag % 100)
    }
}

impl Add for Money {
    type Output = Money;
    fn add(self, rhs: Money) -> Money {
        self.checked_add(rhs).expect("Money add overflow")
    }
}

impl Sub for Money {
    type Output = Money;
    fn sub(self, rhs: Money) -> Money {
        self.checked_sub(rhs).expect("Money sub overflow")
    }
}

impl Neg for Money {
    type Output = Money;
    fn neg(self) -> Money {
        Money(self.0.checked_neg().expect("Money neg overflow"))
    }
}

impl Canon for Money {
    fn encode(&self, out: &mut Vec<u8>) {
        self.0.encode(out)
    }
    fn decode(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
        Ok(Money(i64::decode(r)?))
    }
    fn schema(out: &mut String) {
        out.push_str("Money");
    }
}
