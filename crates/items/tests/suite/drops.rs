//! Drop rolls: against a direct reimplementation of the spec, statistics over
//! many seeds (integer math only), the LOOT stream, and pinned sample results.

use crate::common::{id, sample};
use game_contracts::{DropEntry, DropTable, DropTableId, ItemId};
use game_core::{Rng, StreamId, Streams};
use game_items::{roll_drops, roll_loot};

/// The spec, written out: per roll draw `x = below(sum of entry weights +
/// nothing_weight)`; walk the entries in order subtracting weights; if `x`
/// falls past them it is nothing. Quantity: `min + below(max - min + 1)`.
fn ref_roll(t: &DropTable, rng: &mut Rng) -> Vec<(ItemId, u32)> {
    let total: u64 =
        t.entries.iter().map(|e| u64::from(e.weight)).sum::<u64>() + u64::from(t.nothing_weight);
    let mut out = Vec::new();
    for _ in 0..t.rolls {
        let mut x = rng.below(total);
        let mut picked = None;
        for e in &t.entries {
            if x < u64::from(e.weight) {
                picked = Some(e);
                break;
            }
            x -= u64::from(e.weight);
        }
        if let Some(e) = picked {
            let q = e.min_qty + rng.below(u64::from(e.max_qty - e.min_qty + 1)) as u32;
            out.push((e.item.clone(), q));
        }
    }
    out
}

fn entry(name: &str, weight: u32, min_qty: u32, max_qty: u32) -> DropEntry {
    DropEntry {
        item: id(name),
        weight,
        min_qty,
        max_qty,
    }
}

fn table(rolls: u32, nothing_weight: u32, entries: Vec<DropEntry>) -> DropTable {
    DropTable {
        id: DropTableId::new("t").unwrap(),
        rolls,
        nothing_weight,
        entries,
    }
}

#[test]
fn rolls_match_spec_reference_on_random_tables() {
    let mut g = Rng::from_state(31);
    for case in 0..3_000u64 {
        let n = 1 + g.below(4) as usize;
        let entries = (0..n)
            .map(|i| {
                let min = 1 + g.below(3) as u32;
                entry(
                    ["a", "b", "c", "d"][i],
                    1 + g.below(20) as u32,
                    min,
                    min + g.below(4) as u32,
                )
            })
            .collect();
        let t = table(1 + g.below(4) as u32, g.below(30) as u32, entries);
        let mut a = Rng::for_stream(case, StreamId::LOOT);
        let mut b = a.clone();
        assert_eq!(roll_drops(&t, &mut a), ref_roll(&t, &mut b), "{t:?}");
        assert_eq!(a, b, "same number of draws consumed");
    }
}

#[test]
fn sample_tables_match_reference() {
    let data = sample();
    for t in data.drops.records.values() {
        for seed in 0..200 {
            let mut a = Rng::for_stream(seed, StreamId::LOOT);
            let mut b = a.clone();
            assert_eq!(roll_drops(t, &mut a), ref_roll(t, &mut b));
        }
    }
}

/// Each outcome's count over N rolls is within 5 standard deviations of
/// N * w / total: (count*total - N*w)^2 <= 25 * N * w * (total - w). Integers only.
#[test]
fn pick_frequencies_follow_weights() {
    let t = table(
        1,
        50,
        vec![
            entry("a", 30, 1, 2),
            entry("b", 15, 1, 1),
            entry("c", 5, 2, 4),
        ],
    );
    let total: i128 = 100;
    let n: i128 = 40_000;
    let mut counts = [0i128; 4]; // a, b, c, nothing
    let mut qty_c = [0i128; 3]; // 2, 3, 4
    for seed in 0..n as u64 {
        let got = roll_drops(&t, &mut Rng::for_stream(seed, StreamId::LOOT));
        match got.as_slice() {
            [] => counts[3] += 1,
            [(item, q)] => {
                let k = ["a", "b", "c"]
                    .iter()
                    .position(|s| item.as_str() == *s)
                    .unwrap();
                counts[k] += 1;
                if k == 2 {
                    qty_c[(*q - 2) as usize] += 1;
                }
            }
            more => panic!("one roll gave {more:?}"),
        }
    }
    for (count, w) in counts.iter().zip([30i128, 15, 5, 50]) {
        let dev = count * total - n * w;
        assert!(
            dev * dev <= 25 * n * w * (total - w),
            "count {count} for weight {w}/{total} of {n}"
        );
    }
    // Quantity uniform in 2..=4 among the c drops.
    let nc = counts[2];
    for q in qty_c {
        let dev = q * 3 - nc;
        assert!(dev * dev <= 25 * nc * 2, "qty counts {qty_c:?}");
    }
}

#[test]
fn nothing_weight_zero_always_drops_and_rolls_are_independent() {
    let t = table(3, 0, vec![entry("a", 1, 1, 1)]);
    for seed in 0..50 {
        assert_eq!(
            roll_drops(&t, &mut Rng::for_stream(seed, StreamId::LOOT)),
            vec![(id("a"), 1); 3]
        );
    }
}

#[test]
fn roll_loot_uses_the_loot_stream_only() {
    let data = sample();
    let t = &data.drops.records[&DropTableId::new("bandit_loot").unwrap()];
    let mut streams = Streams::new(9);
    let world_before = streams.get(StreamId::WORLD).clone();
    let got = roll_loot(t, &mut streams);
    assert_eq!(got, roll_drops(t, &mut Rng::for_stream(9, StreamId::LOOT)));
    assert_eq!(*streams.get(StreamId::WORLD), world_before);
    // The second call continues the same stream.
    let mut r = Rng::for_stream(9, StreamId::LOOT);
    roll_drops(t, &mut r);
    assert_eq!(roll_loot(t, &mut streams), roll_drops(t, &mut r));
}

/// Pinned: if this changes, every saved replay that rolls loot is invalid.
#[test]
fn sample_drops_golden() {
    let data = sample();
    let mut streams = Streams::new(42);
    let mut log = String::new();
    for _ in 0..4 {
        for t in data.drops.records.values() {
            let d: Vec<String> = roll_loot(t, &mut streams)
                .iter()
                .map(|(i, q)| format!("{i}x{q}"))
                .collect();
            log.push_str(&format!("{}:[{}] ", t.id, d.join(",")));
        }
    }
    assert_eq!(log.trim_end(), GOLDEN);
}
const GOLDEN: &str = concat!(
    "bandit_loot:[health_potionx1] wolf_loot:[wolf_peltx2] bandit_loot:[iron_ingotx1] wolf_loot:[wolf_peltx2] ",
    "bandit_loot:[] wolf_loot:[healing_herbx3] bandit_loot:[] wolf_loot:[wolf_peltx2]"
);
