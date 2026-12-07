//! Loot: defeated enemies roll their drop tables on the game's LOOT stream
//! when the fight is handed back (`Fight::finish`); fled enemies drop nothing.

use crate::common::{fighter, item_id, sample_data, stats};
use game_combat::{Action, EnemyDrops, Fight, Fighter, Order, Outcome, Side, roll_drop_table, run_fight_in};
use game_contracts::{DropEntry, DropTable, DropTableId, EntityId, GameEvent, RegionId};
use game_core::{Rng, StreamId, Streams};
use std::collections::BTreeMap;

const P: EntityId = EntityId(1);

fn table_id(s: &str) -> DropTableId {
    DropTableId::new(s).unwrap()
}

/// Three tables: `sure` always drops 2 wolf pelts; `coin` drops an iron ore
/// half the time, 1..=3 of them; `pair` rolls twice over two items.
fn tables() -> BTreeMap<DropTableId, DropTable> {
    let entry = |item: &str, weight, min_qty, max_qty| DropEntry { item: item_id(item), weight, min_qty, max_qty };
    let t = |id: &str, rolls, nothing_weight, entries| DropTable { id: table_id(id), rolls, nothing_weight, entries };
    [
        t("sure", 1, 0, vec![entry("wolf_pelt", 1, 2, 2)]),
        t("coin", 1, 1, vec![entry("iron_ore", 1, 1, 3)]),
        t("pair", 2, 5, vec![entry("iron_ingot", 10, 1, 2), entry("health_potion", 5, 1, 1)]),
    ]
    .into_iter()
    .map(|t| (t.id.clone(), t))
    .collect()
}

fn enemy(id: u64, hp: u32, speed: u32, table: Option<&str>) -> Fighter {
    let f = fighter(id, &stats(hp, 0, 0, speed, 0));
    match table {
        Some(t) => f.with_drop_table(table_id(t)),
        None => f,
    }
}

fn attack(actor: EntityId, target: u64) -> Order {
    Order::new(actor, Action::Attack { target: Some(EntityId(target)) })
}

#[test]
fn every_defeated_enemy_rolls_its_table_in_the_order_they_fell() {
    // P (fast, one-shots anything) kills 23, then 21, then 22.
    let mut streams = Streams::new(5);
    let p = fighter(1, &stats(1_000, 100, 0, 9, 0));
    let enemies = vec![enemy(21, 10, 1, Some("coin")), enemy(22, 10, 1, Some("pair")), enemy(23, 10, 1, Some("sure"))];
    let mut f = Fight::begin(vec![p], enemies, &mut streams);
    for target in [23, 21, 22] {
        f.play_round(&[attack(P, target)]).unwrap();
    }
    assert_eq!(f.outcome, Outcome::Won { side: Side::Players });
    assert_eq!(f.defeated_enemies(), vec![EntityId(23), EntityId(21), EntityId(22)]);
    // The same rolls by hand, in that order, on the game's LOOT stream.
    let t = tables();
    let mut loot = streams.get(StreamId::LOOT).clone();
    let want: Vec<EnemyDrops> = [(23, "sure"), (21, "coin"), (22, "pair")]
        .into_iter()
        .map(|(id, table)| EnemyDrops {
            enemy: EntityId(id),
            table: Some(table_id(table)),
            items: roll_drop_table(&t[&table_id(table)], &mut loot),
        })
        .collect();
    let r = f.finish(&mut streams, &t);
    assert_eq!(r.drops, want);
    assert_eq!(r.drops[0].items, vec![(item_id("wolf_pelt"), 2)], "the sure table");
    assert_eq!(streams.get(StreamId::LOOT), &loot, "the game's LOOT stream moved by exactly those rolls");
}

#[test]
fn fled_enemies_drop_nothing_but_those_who_fell_before_do() {
    // Enemy 21 (sure table) is killed; enemy 22 (sure table, very fast) flees.
    let mut escapes = 0;
    for seed in 0..20 {
        let mut streams = Streams::new(seed);
        let p = fighter(1, &stats(1_000, 100, 0, 5, 0));
        let enemies = vec![enemy(21, 10, 1, Some("sure")), enemy(22, 1_000, 1_000, Some("sure"))];
        let mut f = Fight::begin(vec![p], enemies, &mut streams);
        f.play_round(&[attack(P, 21), Order::new(EntityId(22), Action::Flee)]).unwrap();
        if !f.is_over() {
            continue; // 22 failed to flee this time
        }
        assert_eq!(f.outcome, Outcome::Fled { side: Side::Enemies });
        let r = f.finish(&mut streams, &tables());
        assert_eq!(r.drops.iter().map(|d| d.enemy).collect::<Vec<_>>(), vec![EntityId(21)], "seed {seed}");
        escapes += 1;
    }
    assert!(escapes > 15, "only {escapes} escapes");
}

#[test]
fn the_fallen_drop_whatever_the_outcome_and_survivors_do_not() {
    // The players kill enemy 21, then lose to enemy 22: 21 still drops, 22
    // (standing) does not. Same when the player flees after the kill.
    let t = tables();
    let mut streams = Streams::new(1);
    let p = fighter(1, &stats(5, 100, 0, 9, 0));
    let strong = fighter(22, &stats(1_000, 50, 0, 2, 0)).with_drop_table(table_id("sure"));
    let enemies = vec![enemy(21, 10, 1, Some("sure")), strong];
    let r = {
        let mut f = Fight::begin(vec![p], enemies, &mut streams);
        f.play_round(&[attack(P, 21), attack(EntityId(22), 1)]).unwrap();
        assert_eq!(f.outcome, Outcome::Won { side: Side::Enemies });
        f.finish(&mut streams, &t)
    };
    assert_eq!(r.drops.len(), 1);
    assert_eq!(r.drops[0].enemy, EntityId(21));
    let mut fled = 0;
    for seed in 0..20 {
        let mut streams = Streams::new(seed);
        let p = fighter(1, &stats(1_000, 100, 0, 1_000, 0));
        let enemies = vec![enemy(21, 10, 1, Some("sure")), enemy(22, 1_000, 1, Some("sure"))];
        let mut f = Fight::begin(vec![p], enemies, &mut streams);
        f.play_round(&[attack(P, 21)]).unwrap();
        f.play_round(&[Order::new(P, Action::Flee)]).unwrap();
        if f.outcome == (Outcome::Fled { side: Side::Players }) {
            let r = f.finish(&mut streams, &t);
            assert_eq!(r.drops.iter().map(|d| d.enemy).collect::<Vec<_>>(), vec![EntityId(21)]);
            fled += 1;
        }
    }
    assert!(fled > 15, "only {fled} escapes");
}

#[test]
fn enemies_without_a_table_are_listed_with_nothing_and_players_never_drop() {
    let mut streams = Streams::new(2);
    let p = fighter(1, &stats(1_000, 100, 0, 9, 0)).with_drop_table(table_id("sure")); // ignored: a player
    let q = fighter(3, &stats(1, 0, 0, 1, 0));
    let enemies = vec![enemy(21, 10, 5, None), fighter(22, &stats(1_000, 5, 0, 8, 0))];
    let mut f = Fight::begin(vec![p, q], enemies, &mut streams);
    let loot_before = streams.get(StreamId::LOOT).clone();
    // Enemy 22 kills player 3; P kills enemy 21, then 22.
    f.play_round(&[attack(EntityId(22), 3), attack(P, 21)]).unwrap();
    while !f.is_over() {
        f.play_round(&[attack(P, 22)]).unwrap();
    }
    assert!(f.players[1].is_defeated());
    let r = f.finish(&mut streams, &tables());
    assert_eq!(
        r.drops,
        vec![
            EnemyDrops { enemy: EntityId(21), table: None, items: vec![] },
            EnemyDrops { enemy: EntityId(22), table: None, items: vec![] },
        ]
    );
    assert_eq!(streams.get(StreamId::LOOT), &loot_before, "no table, no draw");
}

#[test]
fn loot_draws_only_from_the_loot_stream() {
    let mut streams = Streams::new(3);
    streams.get(StreamId::WORLD).next_u64();
    let (world, economy) = (streams.get(StreamId::WORLD).clone(), streams.get(StreamId::ECONOMY).clone());
    let p = fighter(1, &stats(1_000, 100, 0, 9, 3_000));
    let r = run_fight_in(vec![p], vec![enemy(21, 10, 1, Some("pair"))], &mut streams, &tables());
    assert_eq!(streams.get(StreamId::COMBAT), &r.rng, "COMBAT: where the fight left it");
    assert_ne!(streams.get(StreamId::LOOT), &Rng::for_stream(3, StreamId::LOOT), "LOOT: rolled");
    assert_eq!(streams.get(StreamId::WORLD), &world);
    assert_eq!(streams.get(StreamId::ECONOMY), &economy);
}

#[test]
fn drops_continue_the_loot_stream_across_fights() {
    let t = tables();
    let mut streams = Streams::new(4);
    let one = || (vec![fighter(1, &stats(1_000, 100, 0, 9, 0))], vec![enemy(21, 10, 1, Some("pair"))]);
    let (p, e) = one();
    let first = run_fight_in(p, e, &mut streams, &t);
    let mut loot = streams.get(StreamId::LOOT).clone();
    let (p, e) = one();
    let second = run_fight_in(p, e, &mut streams, &t);
    assert_eq!(second.drops[0].items, roll_drop_table(&t[&table_id("pair")], &mut loot));
    let _ = first;
}

#[test]
fn a_missing_table_is_refused_before_anything_changes() {
    let mut streams = Streams::new(6);
    let p = fighter(1, &stats(1_000, 100, 0, 9, 0));
    let mut f = Fight::begin(vec![p], vec![enemy(21, 10, 1, Some("no_such_table"))], &mut streams);
    f.run();
    let before = streams.clone();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f.finish(&mut streams, &tables())));
    let msg = r.expect_err("must panic");
    let msg = msg.downcast_ref::<String>().cloned().unwrap_or_default();
    assert!(msg.contains("drop table `no_such_table` of enemy 21 not found"), "{msg}");
    assert_eq!(streams, before, "neither COMBAT nor LOOT moved");
}

#[test]
fn drops_are_rolled_once_at_the_end() {
    let mut streams = Streams::new(7);
    let p = fighter(1, &stats(1_000, 100, 0, 9, 0));
    let enemies = vec![enemy(21, 10, 1, Some("sure")), enemy(22, 10, 1, Some("sure"))];
    let mut f = Fight::begin(vec![p], enemies, &mut streams);
    f.play_round(&[attack(P, 21)]).unwrap();
    let early = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        f.roll_drops(&mut Rng::from_state(0), &tables())
    }));
    assert!(early.is_err(), "not before the end");
    f.run();
    assert!(f.clone().into_result().drops.is_empty(), "into_result has no LOOT stream: no drops");
    assert_eq!(f.finish(&mut streams, &tables()).drops.len(), 2);
}

#[test]
fn sample_tables_drop_what_they_list_at_their_rates() {
    // The sample wolf (wolf_loot: 1 roll; wolf_pelt 70, healing_herb 10,
    // nothing 20; pelts 1..=2, herbs 1..=3), killed 2000 times.
    let data = sample_data();
    let wolf = &data.enemies.records[&game_contracts::EnemyId::new("wolf").unwrap()];
    let (mut pelts, mut herbs, mut nothing) = (0, 0, 0);
    for seed in 0..2_000u64 {
        let mut streams = Streams::new(seed);
        let p = fighter(1, &stats(1_000, 100, 0, 99, 0));
        let w = Fighter::from_enemy(EntityId(21), wolf);
        let r = run_fight_in(vec![p], vec![w], &mut streams, &data.drops.records);
        let d = &r.drops[0];
        assert_eq!(d.table, Some(table_id("wolf_loot")));
        match d.items.as_slice() {
            [] => nothing += 1,
            [(item, qty)] if *item == item_id("wolf_pelt") => {
                assert!((1..=2).contains(qty));
                pelts += 1
            }
            [(item, qty)] if *item == item_id("healing_herb") => {
                assert!((1..=3).contains(qty));
                herbs += 1
            }
            other => panic!("seed {seed}: {other:?}"),
        }
    }
    assert!((1_300..=1_500).contains(&pelts), "pelts {pelts}/2000 at 70%");
    assert!((140..=260).contains(&herbs), "herbs {herbs}/2000 at 10%");
    assert!((320..=480).contains(&nothing), "nothing {nothing}/2000 at 20%");
}

#[test]
fn the_same_game_drops_the_same_items() {
    let run = |seed| {
        let mut streams = Streams::new(seed);
        let p = fighter(1, &stats(1_000, 100, 0, 9, 0));
        let enemies =
            vec![enemy(21, 10, 1, Some("pair")), enemy(22, 10, 1, Some("coin")), enemy(23, 10, 1, Some("pair"))];
        run_fight_in(vec![p], enemies, &mut streams, &tables()).drops
    };
    assert_eq!(run(8), run(8));
    let distinct: std::collections::BTreeSet<String> = (0..20).map(|s| format!("{:?}", run(s))).collect();
    assert!(distinct.len() > 10, "only {} distinct drop lists", distinct.len());
}

#[test]
fn drops_become_contract_item_dropped_events() {
    let d = EnemyDrops {
        enemy: EntityId(21),
        table: Some(table_id("pair")),
        items: vec![(item_id("iron_ingot"), 2), (item_id("iron_ingot"), 1)],
    };
    let region = RegionId::new("wolfwood").unwrap();
    assert_eq!(
        d.item_dropped_events(&region),
        vec![
            GameEvent::ItemDropped {
                region: region.clone(),
                source: EntityId(21),
                item: item_id("iron_ingot"),
                qty: 2,
            },
            GameEvent::ItemDropped { region, source: EntityId(21), item: item_id("iron_ingot"), qty: 1 },
        ]
    );
}

#[test]
fn a_fixed_quantity_is_still_drawn() {
    // One roll, one entry (weight 1, quantity 2..=2), nothing weight 0: the
    // pick is one draw (below(1)) and the quantity one more (range 2..=2), so
    // LOOT moves by exactly two raw draws, as game_items::roll_drops does.
    let entry = DropEntry { item: item_id("wolf_pelt"), weight: 1, min_qty: 2, max_qty: 2 };
    let table = DropTable { id: table_id("fixed"), rolls: 1, nothing_weight: 0, entries: vec![entry] };
    for seed in 0..20 {
        let mut loot = Rng::for_stream(seed, StreamId::LOOT);
        let mut two_draws = loot.clone();
        two_draws.next_u64();
        two_draws.next_u64();
        assert_eq!(roll_drop_table(&table, &mut loot), vec![(item_id("wolf_pelt"), 2)]);
        assert_eq!(loot, two_draws, "seed {seed}");
    }
}

#[test]
fn run_fight_in_with_a_missing_table_changes_nothing() {
    // The one-call path: a missing table is refused before the COMBAT stream
    // is handed back or LOOT is touched.
    let mut streams = Streams::new(9);
    // `Streams::get` creates a stream on first use (without drawing), and
    // `Fight::begin` reads COMBAT; create it first so the comparison is only
    // about draws.
    streams.get(StreamId::COMBAT);
    let before = streams.clone();
    let p = fighter(1, &stats(1_000, 100, 0, 9, 0));
    let enemies = vec![enemy(21, 10, 1, Some("sure")), enemy(22, 10, 1, Some("no_such_table"))];
    let t = tables();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_fight_in(vec![p], enemies, &mut streams, &t)));
    assert!(r.is_err());
    assert_eq!(streams, before);
}

#[test]
fn a_table_is_rolled_rolls_times() {
    // nothing_weight 0: every roll drops, so `rolls` rolls give `rolls` stacks.
    for rolls in 0..5 {
        let entry = DropEntry { item: item_id("iron_ore"), weight: 3, min_qty: 1, max_qty: 4 };
        let table = DropTable { id: table_id("many"), rolls, nothing_weight: 0, entries: vec![entry] };
        let items = roll_drop_table(&table, &mut Rng::for_stream(u64::from(rolls), StreamId::LOOT));
        assert_eq!(items.len(), rolls as usize);
        assert!(items.iter().all(|(_, qty)| (1..=4).contains(qty)));
    }
}
