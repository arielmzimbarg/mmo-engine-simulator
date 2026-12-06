//! Event rendering: a hand-written golden for the sample log, and every
//! `GameEvent` variant rendered from a hand-built event.

use crate::common::{sample_data, sample_events};
use game_client::{Viewer, render_log};
use game_contracts::dataset::DataSet;
use game_contracts::events::event_fields;
use game_contracts::spec::EVENT_SPECS;
use game_contracts::{EntityId, GameEvent, ItemId, RecipeId, RegionId};
use game_core::Money;
use std::collections::BTreeSet;

/// Written by hand from `data/sample/events.txt` and the sample names.
const SAMPLE_GOLDEN: &str = "\
[t1] #1 travels from Millbrook to Wolfwood.
[t4] #1 hits #1001 for 11 damage.
[t4] #1001 hits #1 for 5 damage.
[t5] #1 critically hits #1001 for 17 damage.
[t5] #1001 is defeated by #1.
[t5] Wolfwood: #1001 drops 2 x Wolf Pelt.
[t9] #1 travels from Wolfwood to Millbrook.
[t12] Millbrook market: #1 sells 2 x Wolf Pelt to #2 at 0.65 each (tax 0.07).
[t20] #2 crafts 1 x Health Potion (brew_health_potion).
";

#[test]
fn sample_log_golden() {
    let data = sample_data();
    let log = sample_events(&data);
    assert_eq!(render_log(&data, &log), SAMPLE_GOLDEN);
}

#[test]
fn sample_log_covers_every_event_kind() {
    let data = sample_data();
    let kinds: BTreeSet<&str> = sample_events(&data).events.iter().map(|r| event_fields(&r.event).0).collect();
    let all: BTreeSet<&str> = EVENT_SPECS.iter().map(|s| s.kind).collect();
    assert_eq!(kinds, all);
}

fn region(s: &str) -> RegionId {
    RegionId::new(s).unwrap()
}
fn item(s: &str) -> ItemId {
    ItemId::new(s).unwrap()
}
fn recipe(s: &str) -> RecipeId {
    RecipeId::new(s).unwrap()
}

/// One event of each variant with its expected line (sample names). The match
/// is exhaustive: a new variant does not compile until a case is added here.
fn every_variant() -> Vec<(GameEvent, &'static str)> {
    let cases = vec![
        (
            GameEvent::Moved { entity: EntityId(7), from: region("ashford"), to: region("millbrook") },
            "#7 travels from Ashford Mines to Millbrook.",
        ),
        (
            GameEvent::Damage { attacker: EntityId(0), target: EntityId(u64::MAX), amount: 0, crit: false },
            "#0 hits #18446744073709551615 for 0 damage.",
        ),
        (
            GameEvent::Damage { attacker: EntityId(3), target: EntityId(4), amount: 250, crit: true },
            "#3 critically hits #4 for 250 damage.",
        ),
        (GameEvent::Defeated { entity: EntityId(9), by: EntityId(8) }, "#9 is defeated by #8."),
        (
            GameEvent::ItemDropped { region: region("ashford"), source: EntityId(5), item: item("iron_ore"), qty: 3 },
            "Ashford Mines: #5 drops 3 x Iron Ore.",
        ),
        (
            GameEvent::ItemCrafted { crafter: EntityId(2), recipe: recipe("forge_iron_sword"), qty: 2 },
            "#2 crafts 2 x Iron Sword (forge_iron_sword).",
        ),
        (
            GameEvent::Trade {
                region: region("ashford"),
                seller: EntityId(1),
                buyer: EntityId(2),
                item: item("iron_sword"),
                qty: 1,
                unit_cents: Money::from_cents(123_456),
                tax_cents: Money::from_cents(5),
            },
            "Ashford Mines market: #1 sells 1 x Iron Sword to #2 at 1,234.56 each (tax 0.05).",
        ),
    ];
    for (e, _) in &cases {
        match e {
            GameEvent::Moved { .. }
            | GameEvent::Damage { .. }
            | GameEvent::Defeated { .. }
            | GameEvent::ItemDropped { .. }
            | GameEvent::ItemCrafted { .. }
            | GameEvent::Trade { .. } => {}
        }
    }
    cases
}

#[test]
fn every_variant_renders() {
    let data = sample_data();
    let v = Viewer::new(&data);
    let cases = every_variant();
    let kinds: BTreeSet<&str> = cases.iter().map(|(e, _)| event_fields(e).0).collect();
    assert_eq!(kinds.len(), EVENT_SPECS.len(), "a case per event kind");
    for (e, want) in &cases {
        assert_eq!(v.event(e), *want);
    }
}

/// Ids the data set does not define fall back to the bare id.
#[test]
fn unknown_ids_show_raw() {
    let empty = DataSet::default();
    let v = Viewer::new(&empty);
    let e = GameEvent::Trade {
        region: region("nowhere"),
        seller: EntityId(1),
        buyer: EntityId(2),
        item: item("mystery"),
        qty: 4,
        unit_cents: Money::from_cents(100),
        tax_cents: Money::ZERO,
    };
    assert_eq!(v.event(&e), "nowhere market: #1 sells 4 x mystery to #2 at 1.00 each (tax 0.00).");
    let c = GameEvent::ItemCrafted { crafter: EntityId(1), recipe: recipe("lost_recipe"), qty: 1 };
    assert_eq!(v.event(&c), "#1 crafts 1 x lost_recipe (lost_recipe).");
}
