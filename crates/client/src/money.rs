//! Money for display: integer cents to text, no floats.
//!
//! `format_money` groups whole units in thousands for readability:
//! `0.00`, `0.05`, `0.65`, `1.00`, `1,234.56`, `-0.05`. (`Money`'s own `Display`
//! in `game-core` is the plain machine form `1234.56`.)

use game_core::Money;

/// `money` as `[-]units.cc`, units grouped in thousands with `,`.
pub fn format_money(money: Money) -> String {
    let cents = money.cents();
    let mag = cents.unsigned_abs();
    let (units, frac) = (mag / 100, mag % 100);
    let digits = units.to_string();
    let mut out = String::new();
    if cents < 0 {
        out.push('-');
    }
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(d);
    }
    out.push('.');
    out.push_str(&format!("{frac:02}"));
    out
}
