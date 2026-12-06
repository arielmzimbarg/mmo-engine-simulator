//! Readable text form: hand-written expected spellings (reference), round trips,
//! and rejection of every non-canonical spelling tried.

#[allow(dead_code)]
mod common;

use common::{ToySim, inputs};
use game_core::text::{Text, from_text, to_text};
use game_core::{Fixed, Money, Sim, canon_enum, canon_struct};
use std::collections::{BTreeMap, BTreeSet};

canon_struct! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Pos { pub x: i16, pub y: i16 }
}

canon_struct! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Empty {}
}

canon_enum! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Act {
        Idle,
        Pay { from: u32, to: u32, amount: Money },
        Walk { to: Pos, run: bool },
        Bulk { ids: Vec<u8>, note: Option<String>, rate: Fixed },
        Nest { inner: Option<Box2> },
    }
}

canon_enum! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Box2 { A, B { v: (u8, bool) } }
}

fn round<T: Text + PartialEq + std::fmt::Debug>(v: &T, text: &str) {
    assert_eq!(to_text(v), text);
    assert_eq!(&from_text::<T>(text).unwrap(), v, "{text}");
}

#[test]
fn spellings_match_hand_written_text() {
    round(&0u8, "0");
    round(&-12i32, "-12");
    round(&u64::MAX, "18446744073709551615");
    round(&i64::MIN, "-9223372036854775808");
    round(&true, "true");
    round(&String::from("Iron \"Ore\"\n\\"), r#""Iron \"Ore\"\n\\""#);
    round(&String::from("a\u{1b}b\té"), r#""a\u{1b}b\té""#);
    round(&Fixed::from_ratio(1, 4).unwrap(), "0.25");
    round(&Fixed::from_int(-3), "-3");
    round(&Money::from_cents(-1250), "-1250");
    round(&vec![1u8, 2, 3], "[1 2 3]");
    round(&Vec::<u8>::new(), "[]");
    round(&[3u16, 9].into_iter().collect::<BTreeSet<_>>(), "[3 9]");
    round(&[(1u32, Money::from_cents(100)), (2, Money::ZERO)].into_iter().collect::<BTreeMap<_, _>>(), "{1=100 2=0}");
    round(&Some(3u8), "some(3)");
    round(&None::<u8>, "none");
    round(&(4u8, false), "(4 false)");
    round(&(1u8, -2i8, true), "(1 -2 true)");
    round(&Pos { x: 3, y: -1 }, "{x=3 y=-1}");
    round(&Empty {}, "{}");
    round(&Act::Idle, "Idle");
    round(&Act::Pay { from: 1, to: 2, amount: Money::from_cents(500) }, "Pay{from=1 to=2 amount=500}");
    round(&Act::Walk { to: Pos { x: 0, y: 7 }, run: true }, "Walk{to={x=0 y=7} run=true}");
    round(
        &Act::Bulk { ids: vec![], note: Some("hi there".into()), rate: Fixed::from_ratio(3, 2).unwrap() },
        r#"Bulk{ids=[] note=some("hi there") rate=1.5}"#,
    );
    round(&Act::Nest { inner: Some(Box2::B { v: (1, true) }) }, "Nest{inner=some(B{v=(1 true)})}");
    round(&Act::Nest { inner: Some(Box2::A) }, "Nest{inner=some(A)}");
}

#[test]
fn non_canonical_spellings_are_rejected_with_a_column() {
    let bad: &[(&str, usize, &str)] = &[
        ("Pay{from=01 to=2 amount=5}", 10, "not canonical; write `1`"),
        ("Pay{from=+1 to=2 amount=5}", 10, "not canonical"),
        ("Pay{from=1 to=2 amount=-0}", 24, "not canonical"),
        ("Pay{from=1  to=2 amount=5}", 12, "expected `to=`"),
        ("Pay{to=2 from=1 amount=5}", 5, "expected `from=`"),
        ("Pay{from=1 to=2}", 16, "expected ` `"),
        ("Pay{from=1 to=2 amount=5} ", 26, "after the value"),
        ("Pay {from=1 to=2 amount=5}", 4, "expected `{`, found ` `"),
        ("pay{from=1 to=2 amount=5}", 1, "unknown Act variant `pay`"),
        ("Idle{}", 5, "after the value"),
        ("Walk{to={y=7 x=0} run=true}", 10, "expected `x=`"),
        ("Walk{to={x=0 y=7} run=True}", 23, "not `true` or `false`"),
        ("Bulk{ids=[1  2] note=none rate=1}", 13, ""),
        ("Bulk{ids=[] note=some(\"a\") rate=1.50}", 33, "write `1.5`"),
        ("Bulk{ids=[] note=Some(\"a\") rate=1}", 18, "expected `none` or `some(...)`"),
        ("Bulk{ids=[] note=some(\"a\\q\") rate=1}", 25, "unknown escape"),
        ("Bulk{ids=[] note=some(\"\\u{41}\") rate=1}", 27, "only control characters"),
        ("Bulk{ids=[] note=some(\"\\u{001b}\") rate=1}", 27, "no leading zeros"),
        ("Bulk{ids=[] note=some(\"\\u{a}\") rate=1}", 27, "other than \\n"),
        ("Bulk{ids=[] note=some(\"a) rate=1}", 34, "unterminated string"),
        ("Walk{to={x=0 y=99999} run=true}", 16, "not a i16"),
    ];
    for (text, col, msg) in bad {
        let e = from_text::<Act>(text).unwrap_err();
        assert_eq!(e.col, *col, "{text}: {e}");
        assert!(e.what.contains(msg), "{text}: `{}` lacks `{msg}`", e.what);
    }
    let e = from_text::<BTreeSet<u8>>("[3 3]").unwrap_err();
    assert!(e.what.contains("strictly ascending"), "{e}");
    let e = from_text::<BTreeMap<u8, u8>>("{2=1 1=1}").unwrap_err();
    assert!(e.what.contains("strictly ascending"), "{e}");
    assert!(from_text::<String>("\"tab\there\"").is_err(), "raw control character");
}

/// Brute force: every char up to U+0800 (plus a few astral ones) survives a
/// string round trip, and the written text never contains a raw control character.
#[test]
fn every_string_char_round_trips() {
    let mut n = 0;
    for cp in (0u32..0x800).chain([0xfffd, 0x1_f600, 0x10_ffff]) {
        let Some(c) = char::from_u32(cp) else { continue };
        let s: String = ['x', c, c, 'y'].into_iter().collect();
        let t = to_text(&s);
        assert!(!t.chars().any(char::is_control), "{cp:#x}: {t:?}");
        assert_eq!(from_text::<String>(&t).unwrap(), s, "{cp:#x}");
        n += 1;
    }
    assert_eq!(n, 0x800 + 3);
}

/// The whole game state (streams, map of money, fixed price, log) has a text
/// form too, and it round-trips after 200 ticks of play.
#[test]
fn whole_state_round_trips_as_text() {
    let mut s = ToySim::new(7);
    for a in inputs(200, 9) {
        s.tick(&a);
        let t = to_text(&s);
        assert_eq!(from_text::<ToySim>(&t).unwrap(), s);
    }
    let t = to_text(&s);
    assert!(t.starts_with("{tick=200 streams={seed=7 streams={1="), "{}", &t[..60]);
}
