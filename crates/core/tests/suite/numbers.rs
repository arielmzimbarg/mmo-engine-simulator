//! Fixed point and money, checked against independent reference versions.

use game_core::fixed::{DECIMALS, SCALE, div_round};
use game_core::{Fixed, Money};

/// Reference 1 (brute force): scan every candidate q and take the one closest to
/// n/d; on a tie take the one farther from zero.
fn ref_round_scan(n: i128, d: i128) -> i128 {
    let bound = n.abs() + 2;
    let mut best: Option<i128> = None;
    for q in -bound..=bound {
        let dist = (q * d - n).abs();
        best = match best {
            None => Some(q),
            Some(b) => {
                let bd = (b * d - n).abs();
                if dist < bd || (dist == bd && q.abs() > b.abs()) { Some(q) } else { Some(b) }
            }
        };
    }
    best.unwrap()
}

/// Reference 2 (floor-based, different formulation from the trunc-based real one).
fn ref_round_floor(n: i128, d: i128) -> i128 {
    let (n, d) = if d < 0 { (-n, -d) } else { (n, d) };
    let f = n.div_euclid(d);
    let rem = n - f * d; // 0..d
    match (2 * rem).cmp(&d) {
        std::cmp::Ordering::Greater => f + 1,
        std::cmp::Ordering::Less => f,
        // exact half: f + 0.5, away from zero
        std::cmp::Ordering::Equal => if f >= 0 { f + 1 } else { f },
    }
}

#[test]
fn div_round_matches_brute_force_scan() {
    let mut checked = 0;
    for n in -300i128..=300 {
        for d in -25i128..=25 {
            if d == 0 {
                assert_eq!(div_round(n, d), None);
                continue;
            }
            let want = ref_round_scan(n, d);
            assert_eq!(div_round(n, d).map(i128::from), Some(want), "{n}/{d}");
            assert_eq!(ref_round_floor(n, d), want, "references disagree at {n}/{d}");
            checked += 1;
        }
    }
    assert_eq!(checked, 601 * 50);
}

#[test]
fn fixed_mul_div_match_reference() {
    // Raw values spanning signs, ties, and both small and large magnitudes.
    let mut vals: Vec<i64> = (-60..=60).map(|i| i * 2_501).collect();
    vals.extend([1, -1, 5_000, -5_000, 15_000, 3, 7, 9_999, 123_456_789, -987_654_321]);
    let mut checked = 0;
    for &a in &vals {
        for &b in &vals {
            let (fa, fb) = (Fixed::from_raw(a), Fixed::from_raw(b));
            let want = ref_round_floor(a as i128 * b as i128, SCALE as i128);
            assert_eq!(fa.checked_mul(fb).map(|f| f.raw() as i128), Some(want), "{a}*{b}");
            if b != 0 {
                let want = ref_round_floor(a as i128 * SCALE as i128, b as i128);
                assert_eq!(fa.checked_div(fb).map(|f| f.raw() as i128), Some(want), "{a}/{b}");
            } else {
                assert_eq!(fa.checked_div(fb), None);
            }
            checked += 1;
        }
    }
    assert!(checked > 10_000);
}

#[test]
fn fixed_rounding_examples() {
    let f = |s: &str| Fixed::parse(s).unwrap();
    assert_eq!(f("0.0001") * f("0.5"), f("0.0001"), "tie rounds away from zero");
    assert_eq!(f("-0.0001") * f("0.5"), f("-0.0001"), "negative tie away from zero");
    assert_eq!(f("1.5") * f("1.5"), f("2.25"));
    assert_eq!(f("1") / f("3"), f("0.3333"));
    assert_eq!(f("2") / f("3"), f("0.6667"));
    assert_eq!(Fixed::from_ratio(1, 8), Some(f("0.125")));
    assert_eq!(f("2.5").round_to_int(), 3);
    assert_eq!(f("-2.5").round_to_int(), -3);
    assert_eq!(f("2.4999").round_to_int(), 2);
    assert_eq!(Fixed::ONE.raw(), SCALE);
    assert_eq!(SCALE, 10_000);
}

#[test]
fn fixed_overflow_is_detected() {
    assert_eq!(Fixed::MAX.checked_add(Fixed::from_raw(1)), None);
    assert_eq!(Fixed::MAX.checked_mul(Fixed::from_int(2)), None);
    assert_eq!(Fixed::ONE.checked_div(Fixed::ZERO), None);
    assert_eq!(Fixed::MIN.checked_div(Fixed::from_raw(-SCALE)), None);
    assert!(std::panic::catch_unwind(|| Fixed::MAX + Fixed::ONE).is_err());
}

/// Reference formatter built a different way: pad digits, insert the point, trim.
fn ref_format(raw: i64) -> String {
    let digits = format!("{:0>5}", raw.unsigned_abs());
    let (int, frac) = digits.split_at(digits.len() - DECIMALS);
    let frac = frac.trim_end_matches('0');
    let sign = if raw < 0 { "-" } else { "" };
    if frac.is_empty() { format!("{sign}{int}") } else { format!("{sign}{int}.{frac}") }
}

#[test]
fn fixed_text_round_trips_for_every_raw_value_in_range() {
    let mut n = 0;
    for raw in -30_000i64..=30_000 {
        let s = Fixed::from_raw(raw).to_string();
        assert_eq!(s, ref_format(raw), "raw {raw}");
        assert_eq!(Fixed::parse(&s), Ok(Fixed::from_raw(raw)), "{s}");
        n += 1;
    }
    assert_eq!(n, 60_001);
    for extreme in [i64::MAX, i64::MIN, i64::MIN + 1] {
        let s = Fixed::from_raw(extreme).to_string();
        assert_eq!(Fixed::parse(&s), Ok(Fixed::from_raw(extreme)), "{s}");
    }
}

#[test]
fn fixed_parse_rejects_bad_text() {
    for bad in ["", "-", ".5", "1.", "1.23456", "1e3", "+1", "1,5", " 1", "--1", "99999999999999999"] {
        assert!(Fixed::parse(bad).is_err(), "accepted `{bad}`");
    }
    // Accepted but non-canonical: canonical text differs.
    assert_eq!(Fixed::parse("1.50").unwrap().to_string(), "1.5");
    assert_eq!(Fixed::parse("-0").unwrap().to_string(), "0");
}

#[test]
fn money_split_conserves_every_cent() {
    let mut cases = 0;
    for cents in -500i64..=500 {
        for parts in 1u32..=12 {
            let split = Money::from_cents(cents).split(parts);
            assert_eq!(split.len(), parts as usize);
            let sum: i64 = split.iter().map(|m| m.cents()).sum();
            assert_eq!(sum, cents, "{cents} into {parts}");
            let max = split.iter().max().unwrap().cents();
            let min = split.iter().min().unwrap().cents();
            assert!(max - min <= 1, "{cents} into {parts}: {split:?}");
            assert!(split.windows(2).all(|w| w[0] >= w[1]), "larger parts first");
            if cents >= 0 {
                // Reference: deal one cent at a time, round robin.
                let mut deal = vec![0i64; parts as usize];
                for c in 0..cents {
                    deal[(c % parts as i64) as usize] += 1;
                }
                assert_eq!(split.iter().map(|m| m.cents()).collect::<Vec<_>>(), deal);
            }
            cases += 1;
        }
    }
    assert_eq!(cases, 1001 * 12);
}

#[test]
fn money_mul_fixed_matches_reference() {
    let mut n = 0;
    for cents in (-2_000i64..=2_000).step_by(7) {
        for rate_raw in (-12_000i64..=12_000).step_by(373) {
            let got = Money::from_cents(cents).mul_fixed(Fixed::from_raw(rate_raw)).unwrap();
            let want = ref_round_floor(cents as i128 * rate_raw as i128, SCALE as i128);
            assert_eq!(got.cents() as i128, want, "{cents} * {rate_raw}");
            n += 1;
        }
    }
    assert!(n > 30_000);
    // 5% tax on 0.10 = 0.005 -> rounds up to 0.01
    let tax = Money::from_cents(10).mul_fixed(Fixed::parse("0.05").unwrap()).unwrap();
    assert_eq!(tax, Money::from_cents(1));
}

#[test]
fn money_display_and_overflow() {
    assert_eq!(Money::from_cents(1234).to_string(), "12.34");
    assert_eq!(Money::from_cents(-5).to_string(), "-0.05");
    assert_eq!(Money::ZERO.to_string(), "0.00");
    assert_eq!(Money::from_cents(i64::MAX).checked_add(Money::from_cents(1)), None);
    assert_eq!(Money::from_cents(250).checked_times(3), Some(Money::from_cents(750)));
}
