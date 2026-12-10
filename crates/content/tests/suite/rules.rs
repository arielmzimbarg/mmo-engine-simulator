//! The documented generation rules hold on every generated record.

use crate::common::{SEEDS, SIZES};
use game_content::enemies::{MAX_LEVEL, stats_for_level};
use game_content::generate;
use game_content::regions::{MAX_SPAWNS, MAX_TAX_RAW, MAX_TRAVEL_TICKS};
use game_core::Fixed;

#[test]
fn level_rule_by_hand() {
    let (s, xp) = stats_for_level(1);
    assert_eq!((s.max_hp, s.attack, s.defense, s.speed, s.crit_chance, xp), (18, 4, 1, 8, Fixed::from_raw(400), 5));
    let (s, xp) = stats_for_level(10);
    assert_eq!((s.max_hp, s.attack, s.defense, s.speed, s.crit_chance, xp), (90, 22, 10, 13, Fixed::from_raw(1300), 500));
}

#[test]
fn records_follow_the_rules() {
    for params in &SIZES {
        for seed in SEEDS {
            let data = generate(seed, params);
            assert_eq!(data.enemies.records.len(), params.enemies as usize);
            for e in data.enemies.records.values() {
                assert!((1..=MAX_LEVEL).contains(&e.level));
                assert_eq!((e.stats.clone(), e.xp), stats_for_level(e.level));
                assert!(data.drops.records.contains_key(&e.drops));
            }
            for r in data.regions.records.values() {
                assert!(r.tax_rate >= Fixed::ZERO && r.tax_rate.raw() <= MAX_TAX_RAW);
                assert!(r.danger <= 10);
                assert_eq!(r.spawns.is_empty(), r.danger == 0, "{}: spawns iff dangerous", r.id);
                assert!(r.spawns.len() <= MAX_SPAWNS);
                assert!(r.links.iter().all(|l| (1..=MAX_TRAVEL_TICKS).contains(&l.travel_ticks)));
                assert!(data.prices.records.contains_key(&r.id), "{}: no prices", r.id);
            }
            assert_eq!(data.regions.records.values().next().map(|r| r.danger), Some(0), "region_0 is safe");
        }
    }
}
