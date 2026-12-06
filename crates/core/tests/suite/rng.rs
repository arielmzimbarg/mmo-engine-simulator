//! Random streams: reference vectors, independence, and reference versions.

use game_core::rng::{Rng, StreamId, Streams};
use game_core::Fixed;
use std::collections::BTreeSet;

const ALL: [StreamId; 6] = [
    StreamId::WORLD,
    StreamId::ECONOMY,
    StreamId::COMBAT,
    StreamId::LOOT,
    StreamId::CRAFTING,
    StreamId::CONTENT,
];

fn take(r: &mut Rng, n: usize) -> Vec<u64> {
    (0..n).map(|_| r.next_u64()).collect()
}

#[test]
fn splitmix64_published_vectors() {
    // Reference outputs for SplitMix64 seeded with 1234567 (Vigna's reference / Rosetta Code).
    let mut r = Rng::from_state(1_234_567);
    assert_eq!(
        take(&mut r, 5),
        [
            6_457_827_717_110_365_317,
            3_203_168_211_198_807_973,
            9_817_491_932_198_370_423,
            4_593_380_528_125_082_431,
            16_408_922_859_458_223_821,
        ]
    );
}

#[test]
fn stream_golden_values_are_stable_across_runs() {
    // Pinned: if this changes, every saved replay is invalid.
    let mut r = Rng::for_stream(42, StreamId::WORLD);
    assert_eq!(take(&mut r, 3), GOLDEN_WORLD_42);
}
const GOLDEN_WORLD_42: [u64; 3] = [18_335_948_719_869_819_817, 15_049_521_482_162_254_199, 10_762_764_788_930_206_103];

#[test]
fn drawing_from_one_stream_never_changes_another() {
    let solo: Vec<Vec<u64>> = ALL.iter().map(|&id| take(&mut Rng::for_stream(7, id), 1_000)).collect();

    // Interleave draws in a pseudo-random order, creating streams in reverse order.
    let mut streams = Streams::new(7);
    for &id in ALL.iter().rev() {
        streams.get(id);
    }
    let mut order = Rng::from_state(99);
    let mut got: Vec<Vec<u64>> = vec![Vec::new(); ALL.len()];
    let mut draws = 0;
    while got.iter().any(|g| g.len() < 1_000) {
        let i = order.below(ALL.len() as u64) as usize;
        if got[i].len() < 1_000 {
            got[i].push(streams.get(ALL[i]).next_u64());
            draws += 1;
        }
    }
    assert_eq!(draws, 6_000);
    assert_eq!(got, solo);
}

#[test]
fn streams_and_seeds_do_not_overlap_or_correlate() {
    let mut seen = BTreeSet::new();
    let mut total = 0;
    for seed in [0u64, 1, 42, u64::MAX] {
        for &id in &ALL {
            for v in take(&mut Rng::for_stream(seed, id), 1_000) {
                seen.insert(v);
                total += 1;
            }
        }
    }
    assert_eq!(seen.len(), total, "a value repeated across streams/seeds");

    // Paired outputs of different streams agree on ~half their bits.
    for w in ALL.windows(2) {
        let a = take(&mut Rng::for_stream(1, w[0]), 10_000);
        let b = take(&mut Rng::for_stream(1, w[1]), 10_000);
        let diff: u64 = a.iter().zip(&b).map(|(x, y)| (x ^ y).count_ones() as u64).sum();
        let mean = diff as i64 * 1_000 / 10_000; // in thousandths of a bit
        assert!((31_750..=32_250).contains(&mean), "{:?} vs {:?}: mean differing bits {mean}/1000", w[0], w[1]);
    }

    // Seed and stream id are not interchangeable.
    assert_ne!(Rng::for_stream(1, StreamId(2)), Rng::for_stream(2, StreamId(1)));
    let firsts: BTreeSet<u64> = (0..1_000).map(|s| Rng::for_stream(s, StreamId::WORLD).next_u64()).collect();
    assert_eq!(firsts.len(), 1_000);
}

/// Reference `below`: same rejection set, computed with u128 (2^64 mod n).
fn ref_below(r: &mut Rng, n: u64) -> u64 {
    let threshold = ((1u128 << 64) % n as u128) as u64;
    loop {
        let x = r.next_u64();
        if x >= threshold {
            return x % n;
        }
    }
}

#[test]
fn below_matches_reference_including_heavy_rejection() {
    let ns = [1u64, 2, 3, 6, 7, 10, 1_000, u32::MAX as u64, (1 << 63) + 1, u64::MAX - 1, u64::MAX];
    for &n in &ns {
        let (mut a, mut b) = (Rng::from_state(n), Rng::from_state(n));
        for _ in 0..2_000 {
            assert_eq!(a.below(n), ref_below(&mut b, n), "n={n}");
        }
        assert_eq!(a, b, "same number of draws consumed, n={n}");
    }
}

#[test]
fn below_is_uniform() {
    let mut r = Rng::for_stream(3, StreamId::COMBAT);
    let mut counts = [0i64; 6];
    for _ in 0..60_000 {
        counts[r.below(6) as usize] += 1;
    }
    // chi-square, 5 degrees of freedom; 99.99% critical value is about 25.7.
    let chi2_x1000: i64 = counts.iter().map(|&c| (c - 10_000) * (c - 10_000)).sum::<i64>() * 1_000 / 10_000;
    assert!(chi2_x1000 < 25_700, "chi2*1000 = {chi2_x1000}, counts {counts:?}");
}

#[test]
fn range_inclusive_covers_exactly_the_range() {
    let mut r = Rng::for_stream(5, StreamId::LOOT);
    let mut hit = BTreeSet::new();
    for _ in 0..2_000 {
        let v = r.range_inclusive(-3, 3);
        assert!((-3..=3).contains(&v), "{v}");
        hit.insert(v);
    }
    assert_eq!(hit.len(), 7);
    for _ in 0..100 {
        assert_eq!(r.range_inclusive(9, 9), 9);
        r.range_inclusive(i64::MIN, i64::MAX); // full range must not panic
    }
}

/// Reference weighted pick: expand into one slot per unit of weight.
fn ref_weighted(r: &mut Rng, weights: &[u32]) -> Option<usize> {
    let slots: Vec<usize> = weights.iter().enumerate().flat_map(|(i, &w)| std::iter::repeat_n(i, w as usize)).collect();
    if slots.is_empty() {
        return None;
    }
    Some(slots[r.below(slots.len() as u64) as usize])
}

#[test]
fn weighted_matches_brute_force_expansion() {
    let tables: [&[u32]; 6] = [&[1], &[0, 5], &[3, 0, 1, 6], &[1, 1, 1, 1, 1], &[0, 0], &[50, 25, 25, 0, 100]];
    let mut picks = 0;
    for (t, w) in tables.iter().enumerate() {
        let (mut a, mut b) = (Rng::from_state(t as u64), Rng::from_state(t as u64));
        for _ in 0..1_000 {
            let got = a.weighted(w);
            assert_eq!(got, ref_weighted(&mut b, w), "table {t}");
            if let Some(i) = got {
                assert!(w[i] > 0, "picked zero-weight slot");
                picks += 1;
            }
        }
    }
    assert_eq!(picks, 5_000);
}

#[test]
fn chance_matches_probability() {
    let mut r = Rng::for_stream(11, StreamId::COMBAT);
    assert!((0..1_000).all(|_| !r.chance(Fixed::ZERO)));
    assert!((0..1_000).all(|_| r.chance(Fixed::ONE)));
    let p = Fixed::parse("0.25").unwrap();
    let hits = (0..100_000).filter(|_| r.chance(p)).count();
    assert!((24_000..=26_000).contains(&hits), "{hits}");
}

#[test]
fn streams_registry_matches_direct_derivation() {
    let mut s = Streams::new(123);
    for &id in &ALL {
        assert_eq!(*s.get(id), Rng::for_stream(123, id));
    }
}
