//! `canon_enum!`: every variant and every field reaches the encoding (checksum,
//! snapshot) and the schema. Checked against hand-computed bytes, by brute-force
//! field sensitivity, and by round trips.

use game_core::canon::{from_bytes, schema_hash, schema_of, to_bytes};
use game_core::hash::Checksum;
use game_core::{Money, canon_enum, canon_struct};

canon_struct! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Pos { pub x: i16, pub y: i16 }
}

canon_enum! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Inner { Off, On { level: u8 } }
}

canon_enum! {
    /// Every shape the macro supports: unit, one field, several fields,
    /// nested struct, nested enum, collections.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Act {
        Idle,
        Wait { ticks: u16 },
        Pay { from: u32, to: u32, amount: Money },
        Walk { to: Pos, run: bool },
        Toggle { inner: Inner },
        Bulk { ids: Vec<u8>, note: Option<String> },
    }
}

/// One value of every variant, with every field set to a distinct non-zero value.
fn every_variant() -> Vec<Act> {
    vec![
        Act::Idle,
        Act::Wait { ticks: 0x0102 },
        Act::Pay { from: 7, to: 9, amount: Money::from_cents(-5) },
        Act::Walk { to: Pos { x: 3, y: -1 }, run: true },
        Act::Toggle { inner: Inner::On { level: 4 } },
        Act::Bulk { ids: vec![1, 2], note: Some("hi".into()) },
    ]
}

#[test]
fn encoding_matches_hand_computed_bytes() {
    #[rustfmt::skip]
    let expected: Vec<Vec<u8>> = vec![
        vec![0],
        vec![1, 0x02, 0x01],
        vec![2, 7, 0, 0, 0, 9, 0, 0, 0, 0xfb, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
        vec![3, 3, 0, 0xff, 0xff, 1],
        vec![4, 1, 4],
        vec![5, 2, 0, 0, 0, 1, 2, 1, 2, 0, 0, 0, b'h', b'i'],
    ];
    let values = every_variant();
    assert_eq!(values.len(), expected.len());
    for (v, e) in values.iter().zip(&expected) {
        assert_eq!(&to_bytes(v), e, "{v:?}");
        assert_eq!(&from_bytes::<Act>(e).unwrap(), v);
    }
    assert_eq!(to_bytes(&Inner::Off), [0]);
}

#[test]
fn schema_lists_every_variant_and_field() {
    assert_eq!(
        schema_of::<Act>(),
        "enum Act{Idle{}Wait{ticks:u16;}Pay{from:u32;to:u32;amount:Money;}\
         Walk{to:Pos{x:i16;y:i16;};run:bool;}Toggle{inner:enum Inner{Off{}On{level:u8;}};}\
         Bulk{ids:Vec<u8>;note:Option<String>;}}"
    );
}

/// Brute force: changing any single field of any variant changes the checksum,
/// and every variant has a different checksum from every other.
#[test]
fn every_field_reaches_the_checksum() {
    let base = every_variant();
    let mut tweaked = Vec::new();
    for v in &base {
        let mut out = Vec::new();
        match v.clone() {
            Act::Idle => {}
            Act::Wait { ticks } => out.push(Act::Wait { ticks: ticks + 1 }),
            Act::Pay { from, to, amount } => {
                out.push(Act::Pay { from: from + 1, to, amount });
                out.push(Act::Pay { from, to: to + 1, amount });
                out.push(Act::Pay { from, to, amount: amount + Money::from_cents(1) });
            }
            Act::Walk { to, run } => {
                out.push(Act::Walk { to: Pos { x: to.x + 1, ..to.clone() }, run });
                out.push(Act::Walk { to: Pos { y: to.y + 1, ..to.clone() }, run });
                out.push(Act::Walk { to, run: !run });
            }
            Act::Toggle { inner: _ } => {
                out.push(Act::Toggle { inner: Inner::Off });
                out.push(Act::Toggle { inner: Inner::On { level: 5 } });
            }
            Act::Bulk { ids, note } => {
                out.push(Act::Bulk { ids: vec![1, 3], note: note.clone() });
                out.push(Act::Bulk { ids: ids.clone(), note: None });
                out.push(Act::Bulk { ids, note: Some("ho".into()) });
            }
        }
        for t in out {
            assert_ne!(Checksum::of(&t), Checksum::of(v), "{t:?} vs {v:?}");
            tweaked.push(t);
        }
    }
    assert_eq!(tweaked.len(), 12, "one tweak per field");
    let mut all: Vec<Checksum> = base.iter().chain(&tweaked).map(Checksum::of).collect();
    all.sort_by_key(|c| c.0);
    all.dedup();
    assert_eq!(all.len(), base.len() + tweaked.len(), "all distinct");
}

#[test]
fn decode_rejects_bad_tags_truncation_and_trailing_bytes() {
    for tag in 6..=255u8 {
        let e = from_bytes::<Act>(&[tag]).unwrap_err();
        assert_eq!(e.at, 0);
        assert!(e.what.contains("bad Act tag"), "{e}");
    }
    for v in every_variant() {
        let b = to_bytes(&v);
        for cut in 0..b.len() {
            assert!(from_bytes::<Act>(&b[..cut]).is_err(), "{v:?} cut at {cut}");
        }
        let mut longer = b.clone();
        longer.push(0);
        assert!(from_bytes::<Act>(&longer).is_err());
    }
}

canon_enum! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum ActReordered {
        Wait { ticks: u16 },
        Idle,
        Pay { from: u32, to: u32, amount: Money },
        Walk { to: Pos, run: bool },
        Toggle { inner: Inner },
        Bulk { ids: Vec<u8>, note: Option<String> },
    }
}

canon_enum! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Act2 {
        Idle,
        Wait { ticks: u16 },
        Pay { from: u32, to: u32, amount: Money },
        Walk { to: Pos, run: bool },
        Toggle { inner: Inner },
        Bulk { ids: Vec<u8>, note: Option<String> },
    }
}

/// Reordering variants changes the schema (snapshots of the old order are
/// rejected); the same list under the same shape hashes the same apart from the name.
#[test]
fn schema_hash_sees_variant_order() {
    assert_ne!(schema_hash::<Act>(), schema_hash::<ActReordered>());
    assert_eq!(schema_of::<Act>().replacen("Act{", "", 1), schema_of::<Act2>().replacen("Act2{", "", 1));
}
