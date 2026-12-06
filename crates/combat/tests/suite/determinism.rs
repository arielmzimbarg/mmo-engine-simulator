//! Determinism: same seed => same fight, bit for bit; snapshots resume exactly.

use crate::common::{fighter, stats};
use game_combat::{Fight, Fighter, run_fight};
use game_core::canon::{from_bytes, to_bytes};
use game_core::hash::Checksum;
use game_core::{Rng, StreamId, Streams};

fn sides() -> (Fighter, Fighter) {
    (fighter(1, &stats(60, 9, 3, 4, 2_000)), fighter(2, &stats(70, 8, 2, 4, 3_500)))
}

#[test]
fn same_seed_same_fight() {
    for seed in [0, 1, 42, u64::MAX] {
        let (a, b) = sides();
        let mut x = Fight::from_seed(seed, a.clone(), b.clone());
        let mut y = Fight::from_seed(seed, a, b);
        x.run();
        y.run();
        assert_eq!(x, y);
        assert_eq!(Checksum::of(&x), Checksum::of(&y));
    }
}

#[test]
fn different_seeds_give_different_fights() {
    let mut distinct = std::collections::BTreeSet::new();
    for seed in 0..20 {
        let (a, b) = sides();
        let mut f = Fight::from_seed(seed, a, b);
        f.run();
        distinct.insert(Checksum::of(&f).0);
    }
    assert!(distinct.len() > 15, "only {} distinct fights", distinct.len());
}

#[test]
fn from_seed_uses_the_combat_stream() {
    let (a, b) = sides();
    let f = Fight::from_seed(9, a, b);
    assert_eq!(f.rng, Rng::for_stream(9, StreamId::COMBAT));
    assert_eq!(&f.rng, Streams::new(9).get(StreamId::COMBAT));
}

#[test]
fn snapshot_mid_fight_resumes_identically() {
    let (a, b) = sides();
    let mut f = Fight::from_seed(5, a, b);
    let mut checks = Vec::new();
    while !f.is_over() {
        let bytes = to_bytes(&f);
        let restored: Fight = from_bytes(&bytes).unwrap();
        assert_eq!(restored, f);
        let mut resumed = restored;
        resumed.run();
        checks.push(Checksum::of(&resumed));
        f.play_round();
    }
    assert!(checks.len() > 3);
    assert!(checks.iter().all(|c| *c == Checksum::of(&f)));
}

#[test]
fn golden_checksum() {
    // Pinned: changes only if the rules, the state layout or the stream change.
    let (a, b) = sides();
    let r = run_fight(a, b, Rng::for_stream(42, StreamId::COMBAT));
    let got = (r.winner.map(|e| e.0), r.rounds, r.events.len(), Checksum::of(&r.fight).to_string());
    assert_eq!(got, (Some(1), 9, 19, "2f6a251513c05d83".to_string()));
}
