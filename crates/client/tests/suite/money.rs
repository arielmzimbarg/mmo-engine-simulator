//! Money display: hand-checked cases, plus a cross-check against core's plain form.

use game_client::format_money;
use game_core::Money;

fn m(cents: i64) -> String {
    format_money(Money::from_cents(cents))
}

#[test]
fn hand_checked_cases() {
    let cases: &[(i64, &str)] = &[
        (0, "0.00"),
        (5, "0.05"),
        (65, "0.65"),
        (99, "0.99"),
        (100, "1.00"),
        (105, "1.05"),
        (99_999, "999.99"),
        (100_000, "1,000.00"),
        (123_456, "1,234.56"),
        (12_345_678, "123,456.78"),
        (123_456_789, "1,234,567.89"),
        (-5, "-0.05"),
        (-65, "-0.65"),
        (-123_456, "-1,234.56"),
        (i64::MAX, "92,233,720,368,547,758.07"),
        (i64::MIN, "-92,233,720,368,547,758.08"),
    ];
    for &(cents, want) in cases {
        assert_eq!(m(cents), want, "cents = {cents}");
    }
}

/// Independent check: without the separators it equals core's `Money` Display,
/// and every separator sits between groups of exactly three digits.
#[test]
fn matches_core_display_without_separators() {
    let mut cents: Vec<i64> = (-2_000..=2_000).collect();
    let mut p: i64 = 1;
    while let Some(next) = p.checked_mul(10) {
        cents.extend([p - 1, p, p + 1, -p, 7 * p / 3]);
        p = next;
    }
    for c in cents {
        let s = m(c);
        assert_eq!(s.replace(',', ""), Money::from_cents(c).to_string(), "cents = {c}");
        let units = s.trim_start_matches('-').split('.').next().unwrap();
        let groups: Vec<&str> = units.split(',').collect();
        assert!((1..=3).contains(&groups[0].len()), "{s}");
        assert!(groups[1..].iter().all(|g| g.len() == 3), "{s}");
    }
}
