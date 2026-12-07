//! Robustness: hostile and extreme input. The rule under test everywhere: an
//! action is accepted or rejected but never panics, a rejection changes nothing,
//! and money and items stay conserved. Parsers refuse bad input without
//! panicking. Failures here are findings (see docs/stress-report.md).

use crate::common::*;
use game_contracts::{EntityId, RegionId};
use game_core::replay::{self, Replay};
use game_core::{Checksum, Money, Sim, Snapshot};
use game_world::spawn::ENEMY_ID_BASE;
use game_world::trader::NPC_ID_BASE;
use game_world::{Listing, WorldAction, WorldRules, WorldSetup, WorldState};

/// Entity ids that hit every boundary: players, the last player id, reserved
/// enemy and trader ids, and the extremes.
fn any_entity(g: &mut Gen) -> EntityId {
    EntityId(match g.below(8) {
        0 => 0,
        1 => u64::MAX,
        2 => ENEMY_ID_BASE - 1,
        3 => ENEMY_ID_BASE + g.below(50),
        4 => NPC_ID_BASE + g.below(3),
        _ => 1 + g.below(12),
    })
}

/// One random action with extreme values, of any kind.
fn hostile_action(g: &mut Gen) -> WorldAction {
    let entity = any_entity(g);
    let region = r(REGIONS[g.below(4) as usize]);
    let item = it(ITEMS[g.below(ITEMS.len() as u64) as usize]);
    let id = match g.below(4) {
        0 => 0,
        1 => u64::MAX,
        _ => 1 + g.below(40),
    };
    match g.below(12) {
        0 => WorldAction::Spawn { entity, region },
        1 => WorldAction::Travel { entity, to: region },
        2 => WorldAction::Deposit { entity, cents: Money::from_cents(g.cents()) },
        3 => WorldAction::Grant { entity, item, qty: g.qty() },
        4 => WorldAction::List { entity, region, item, qty: g.qty(), unit_cents: Money::from_cents(g.cents()) },
        5 => WorldAction::Cancel { entity, listing: id },
        6 => WorldAction::Buy { entity, listing: id, qty: g.qty() },
        7 => WorldAction::SellToTrader { entity, region, item, qty: g.qty() },
        8 => WorldAction::Despawn { enemy: entity },
        9 => WorldAction::BuyFromTrader { entity, region, item, qty: g.qty() },
        10 => WorldAction::BuyBack { entity, buyback: id, qty: g.qty() },
        _ => WorldAction::Spawn { entity: EntityId(1 + g.below(12)), region },
    }
}

/// Thousands of random actions with extreme values on many seeds: none may
/// panic, a rejected one must leave the state unchanged, and money and items
/// stay conserved (checked with i128 books).
#[test]
#[ignore = "stress: run with crates/world/stress.sh"]
fn hostile_actions_never_panic_and_keep_the_books() {
    let b = Budget::secs("hostile_actions", 60);
    let (mut applied, mut accepted, mut seeds) = (0u64, 0u64, 0u64);
    let mut panics: Vec<String> = Vec::new();
    'seeds: for seed in 1..=10_000u64 {
        if !b.left() {
            break;
        }
        seeds += 1;
        let mut g = Gen::new(seed);
        let mut w = sample(seed);
        let mut books = Books::default();
        for t in 0..200u64 {
            // No actions in the step itself, so its events hold no trades; the
            // tick's trades are all read once, after the actions below.
            w.step(&[]);
            let actions: Vec<WorldAction> = (0..4).map(|_| hostile_action(&mut g)).collect();
            for a in &actions {
                let before = w.clone();
                applied += 1;
                match no_panic(|| w.apply(a)) {
                    Ok(Ok(())) => {
                        accepted += 1;
                        books.action_accepted(a);
                    }
                    Ok(Err(why)) => assert_eq!(w, before, "seed {seed} tick {t}: rejected {a:?} ({why:?}) changed the state"),
                    Err(msg) => {
                        panics.push(format!("seed {seed} tick {t}: {a:?} panicked: {msg}"));
                        continue 'seeds;
                    }
                }
            }
            books.events(&w);
            if let Err(msg) = no_panic(|| books.check(&w, &format!("seed {seed} tick {t}"))) {
                panic!("{msg}");
            }
        }
    }
    metric("hostile_actions", "seeds", seeds);
    metric("hostile_actions", "actions", applied);
    metric("hostile_actions", "accepted", accepted);
    metric("hostile_actions", "panics", panics.len());
    for p in panics.iter().take(5) {
        eprintln!("FINDING hostile_actions {p}");
    }
    assert!(panics.is_empty(), "{} actions panicked; first: {}", panics.len(), panics[0]);
}

/// Counters and ids at their limits. Each case must be accepted or rejected
/// without panicking.
#[test]
#[ignore = "stress: run with crates/world/stress.sh"]
fn counters_and_ticks_at_their_limits() {
    let mut findings: Vec<String> = Vec::new();
    let base = || {
        let mut w = sample(1);
        w.step(&[
            WorldAction::Spawn { entity: EntityId(1), region: r("millbrook") },
            WorldAction::Spawn { entity: EntityId(2), region: r("millbrook") },
            WorldAction::Grant { entity: EntityId(1), item: it("wolf_pelt"), qty: 10 },
            WorldAction::Deposit { entity: EntityId(2), cents: Money::from_cents(10_000) },
        ]);
        w
    };
    let mut case = |name: &str, f: &dyn Fn() -> String| match no_panic(f) {
        Ok(result) => eprintln!("CASE {name}: {result}"),
        Err(msg) => {
            eprintln!("FINDING counters_and_ticks_at_their_limits {name}: panicked: {msg}");
            findings.push(format!("{name}: {msg}"));
        }
    };
    case("travel when the tick is near u64::MAX", &|| {
        let mut w = base();
        w.tick = u64::MAX - 2;
        format!("{:?}", w.apply(&WorldAction::Travel { entity: EntityId(1), to: r("wolfwood") }))
    });
    case("step when the tick is u64::MAX", &|| {
        let mut w = base();
        w.tick = u64::MAX;
        w.step(&[]);
        "stepped".into()
    });
    case("list when next_listing is u64::MAX", &|| {
        let mut w = base();
        w.next_listing = u64::MAX;
        let a = WorldAction::List {
            entity: EntityId(1),
            region: r("millbrook"),
            item: it("wolf_pelt"),
            qty: 1,
            unit_cents: Money::from_cents(50),
        };
        format!("{:?}", w.apply(&a))
    });
    case("sell to a trader when next_buyback is u64::MAX", &|| {
        let mut w = base();
        w.next_buyback = u64::MAX;
        let a = WorldAction::SellToTrader { entity: EntityId(1), region: r("millbrook"), item: it("wolf_pelt"), qty: 1 };
        format!("{:?}", w.apply(&a))
    });
    case("sell to a trader when the tick is near u64::MAX (buyback expiry)", &|| {
        let mut w = base();
        w.tick = u64::MAX - 1;
        let a = WorldAction::SellToTrader { entity: EntityId(1), region: r("millbrook"), item: it("wolf_pelt"), qty: 1 };
        format!("{:?} expires {:?}", w.apply(&a), w.buybacks.values().next().map(|b| b.expires))
    });
    case("spawn step when the enemy id range is used up", &|| {
        let mut w = sample(1);
        w.next_enemy = NPC_ID_BASE - ENEMY_ID_BASE;
        for _ in 0..200 {
            w.step(&[]);
        }
        format!("{} enemies", w.enemies.len())
    });
    case("region treasury at i64::MAX, then a taxed sale there", &|| {
        let mut w = base();
        w.regions.get_mut(&r("millbrook")).unwrap().treasury = Money::from_cents(i64::MAX);
        let a = WorldAction::SellToTrader { entity: EntityId(1), region: r("millbrook"), item: it("wolf_pelt"), qty: 1 };
        format!("{:?}", w.apply(&a))
    });
    metric("limits", "findings", findings.len());
    assert!(findings.is_empty(), "{} cases panicked: {findings:?}", findings.len());
}

/// A state whose internal consistency is broken (all fields are public, and a
/// snapshot restores whatever bytes have a valid checksum): the next action or
/// tick must be rejected or handled, not panic.
#[test]
#[ignore = "stress: run with crates/world/stress.sh"]
fn inconsistent_states_do_not_crash_the_next_tick() {
    let mut findings: Vec<String> = Vec::new();
    let base = || {
        let mut w = sample(1);
        w.step(&[
            WorldAction::Spawn { entity: EntityId(1), region: r("millbrook") },
            WorldAction::Spawn { entity: EntityId(2), region: r("millbrook") },
            WorldAction::Grant { entity: EntityId(1), item: it("wolf_pelt"), qty: 10 },
            WorldAction::Deposit { entity: EntityId(2), cents: Money::from_cents(10_000) },
            WorldAction::List {
                entity: EntityId(1),
                region: r("millbrook"),
                item: it("wolf_pelt"),
                qty: 2,
                unit_cents: Money::from_cents(50),
            },
            WorldAction::SellToTrader { entity: EntityId(1), region: r("millbrook"), item: it("wolf_pelt"), qty: 1 },
        ]);
        w
    };
    // Each broken state goes through a snapshot, as a restored save would.
    let mut case = |name: &str, broken: WorldState, next: Vec<WorldAction>| {
        let restored: WorldState = Snapshot::take(&broken).restore().unwrap();
        match no_panic(move || {
            let mut w = restored;
            w.step(&next);
        }) {
            Ok(()) => eprintln!("CASE {name}: no panic"),
            Err(msg) => {
                eprintln!("FINDING inconsistent_states {name}: panicked: {msg}");
                findings.push(format!("{name}: {msg}"));
            }
        }
    };
    let mut w = base();
    w.listings.insert(
        99,
        Listing { seller: EntityId(1), region: RegionId::new("nowhere").unwrap(), item: it("wolf_pelt"), qty: 1, unit_cents: Money::from_cents(5) },
    );
    w.entities.get_mut(&EntityId(2)).unwrap().region = RegionId::new("nowhere").unwrap();
    case("a listing and a buyer in a region not on the map, then Buy", w, vec![WorldAction::Buy { entity: EntityId(2), listing: 99, qty: 1 }]);
    let mut w = base();
    w.listings.insert(
        99,
        Listing { seller: EntityId(77), region: r("millbrook"), item: it("wolf_pelt"), qty: 1, unit_cents: Money::from_cents(5) },
    );
    case("a listing whose seller doesn't exist, then Buy", w, vec![WorldAction::Buy { entity: EntityId(2), listing: 99, qty: 1 }]);
    let mut w = base();
    w.spawn_rules.chance_per_danger = game_core::Fixed::from_int(1_000_000);
    case("spawn rules outside their range, then a tick", w, vec![]);
    let mut w = base();
    let kind = w.regions[&r("wolfwood")].spawns[0].enemy.clone();
    w.bestiary.remove(&kind);
    w.spawn_rules.chance_per_danger = game_core::Fixed::ONE;
    case("a spawn list naming an enemy missing from the bestiary, then ticks", w, vec![]);
    let mut w = base();
    w.buybacks.values_mut().next().unwrap().region = RegionId::new("nowhere").unwrap();
    let e1 = w.entities.get_mut(&EntityId(1)).unwrap();
    e1.region = RegionId::new("nowhere").unwrap();
    e1.wallet = Money::from_cents(10_000); // enough to pay, so the region lookup is reached
    case("a buyback in a region not on the map, then BuyBack", w, vec![WorldAction::BuyBack { entity: EntityId(1), buyback: 1, qty: 1 }]);
    metric("inconsistent_states", "findings", findings.len());
    assert!(findings.is_empty(), "{} cases panicked: {findings:?}", findings.len());
}

/// Every single-character deletion, duplication or replacement in a busy world
/// replay's text: parsing never panics, and a replay that still parses can be
/// verified (accepted or refused) without panicking.
#[test]
#[ignore = "stress: run with crates/world/stress.sh"]
fn mutated_replay_text_never_panics() {
    let b = Budget::secs("replay_text_fuzz", 45);
    let mut g = Gen::new(7);
    let (mut lists, mut sells) = (0, 0);
    let inputs: Vec<Vec<WorldAction>> = (1..=40u64)
        .map(|t| if t == 1 { spawn_players(6) } else { busy_tick(&mut g, 6, t, &mut lists, &mut sells, 4) })
        .collect();
    let setup = WorldSetup::sample();
    let (_, rep) = replay::record::<WorldState>(3, &setup, &inputs);
    let text = rep.to_text();
    let chars: Vec<char> = text.chars().collect();
    let alphabet: Vec<char> = "0123456789abcdefxyz_ ={}[]()-\"\n".chars().collect();
    let (mut tried, mut parsed, mut verified, mut accepted) = (0u64, 0u64, 0u64, 0u64);
    let mut findings = Vec::new();
    let mut i = 0;
    while i < chars.len() && b.left() {
        for kind in 0..3 {
            let mut m = chars.clone();
            match kind {
                0 => {
                    m.remove(i);
                }
                1 => m.insert(i, chars[i]),
                _ => m[i] = alphabet[g.below(alphabet.len() as u64) as usize],
            }
            let t: String = m.into_iter().collect();
            tried += 1;
            match no_panic(|| Replay::<WorldAction>::from_text(&t)) {
                Err(msg) => findings.push(format!("parse of mutation {kind} at char {i} panicked: {msg}")),
                Ok(Err(_)) => {}
                Ok(Ok(r)) => {
                    parsed += 1;
                    match no_panic(|| replay::verify::<WorldState>(&r, &setup)) {
                        Err(_) => findings.push(format!("verify of mutation {kind} at char {i} panicked")),
                        Ok(result) => {
                            verified += 1;
                            if result.is_ok() && r != rep {
                                // A changed replay that still verifies.
                                accepted += 1;
                                if accepted <= 3 {
                                    let line = t.lines().nth(t[..t.char_indices().nth(i).map_or(t.len(), |c| c.0)].matches('\n').count());
                                    eprintln!("NOTE replay_text_fuzz a changed replay still verifies; changed line: {line:?}");
                                }
                            }
                        }
                    }
                }
            }
        }
        i += 1;
    }
    metric("replay_text_fuzz", "chars", chars.len());
    metric("replay_text_fuzz", "chars_covered", i);
    metric("replay_text_fuzz", "mutations", tried);
    metric("replay_text_fuzz", "still_parsed", parsed);
    metric("replay_text_fuzz", "verified_without_panic", verified);
    metric("replay_text_fuzz", "changed_but_still_verified", accepted);
    for f in findings.iter().take(5) {
        eprintln!("FINDING replay_text_fuzz {f}");
    }
    assert!(findings.is_empty(), "{} mutations panicked; first: {}", findings.len(), findings[0]);
}

/// Snapshots of a busy world with bytes flipped, cut or added: restoring never
/// panics (it is refused). Also a snapshot cut to every length.
#[test]
#[ignore = "stress: run with crates/world/stress.sh"]
fn corrupted_snapshots_are_refused_without_panicking() {
    let b = Budget::secs("snapshot_fuzz", 30);
    let mut g = Gen::new(11);
    let mut w = sample(11);
    let (mut lists, mut sells) = (0, 0);
    for t in 1..=200u64 {
        let a = if t == 1 { spawn_players(20) } else { busy_tick(&mut g, 20, t, &mut lists, &mut sells, 6) };
        w.step(&a);
    }
    let bytes = Snapshot::take(&w).as_bytes().to_vec();
    let (mut tried, mut restored) = (0u64, 0u64);
    let mut findings = Vec::new();
    let mut try_bytes = |m: Vec<u8>, what: String| {
        if m == bytes {
            return; // two flips of the same bit give back the original: not a corruption
        }
        tried += 1;
        match no_panic(|| Snapshot::from_bytes(m).restore::<WorldState>()) {
            Err(msg) => findings.push(format!("{what}: panicked: {msg}")),
            Ok(Ok(_)) => restored += 1,
            Ok(Err(_)) => {}
        }
    };
    for cut in 0..bytes.len() {
        if !b.left() {
            break;
        }
        try_bytes(bytes[..cut].to_vec(), format!("cut to {cut} bytes"));
    }
    while b.left() {
        let mut m = bytes.clone();
        for _ in 0..1 + g.below(4) {
            let i = g.below(m.len() as u64) as usize;
            m[i] ^= 1 << g.below(8);
        }
        try_bytes(m, "bit flips".into());
        let mut m = bytes.clone();
        m.extend((0..1 + g.below(8)).map(|_| g.next() as u8));
        try_bytes(m, "extra bytes".into());
    }
    metric("snapshot_fuzz", "snapshot_bytes", bytes.len());
    metric("snapshot_fuzz", "tried", tried);
    metric("snapshot_fuzz", "restored", restored);
    for f in findings.iter().take(5) {
        eprintln!("FINDING snapshot_fuzz {f}");
    }
    assert!(findings.is_empty(), "{} corruptions panicked; first: {}", findings.len(), findings[0]);
    assert_eq!(restored, 0, "a corrupted snapshot was accepted");
}

/// A long replay of a busy game: record 20 000 ticks, write the text, parse it,
/// verify it. Reports sizes and times (verify re-runs the game and checksums the
/// whole state every tick).
#[test]
#[ignore = "stress: run with crates/world/stress.sh"]
fn a_long_replay_round_trips() {
    let b = Budget::secs("long_replay", 60);
    let mut g = Gen::new(21);
    let (mut lists, mut sells) = (0, 0);
    let ticks = 20_000u64;
    let inputs: Vec<Vec<WorldAction>> = (1..=ticks)
        .map(|t| if t == 1 { spawn_players(30) } else { busy_tick(&mut g, 30, t, &mut lists, &mut sells, 5) })
        .collect();
    let setup = WorldSetup::sample();
    let t0 = now();
    let (end, rep) = replay::record::<WorldState>(21, &setup, &inputs);
    metric("long_replay", "record_s", format!("{:.2}", now().duration_since(t0).as_secs_f64()));
    let t0 = now();
    let text = rep.to_text();
    metric("long_replay", "text_bytes", text.len());
    metric("long_replay", "to_text_ms", format!("{:.1}", 1_000.0 * now().duration_since(t0).as_secs_f64()));
    let t0 = now();
    let back = Replay::<WorldAction>::from_text(&text).unwrap();
    metric("long_replay", "from_text_ms", format!("{:.1}", 1_000.0 * now().duration_since(t0).as_secs_f64()));
    assert_eq!(back, rep);
    assert!(b.left(), "out of time before verifying");
    let t0 = now();
    let again = replay::verify::<WorldState>(&back, &setup).unwrap();
    metric("long_replay", "verify_s", format!("{:.2}", now().duration_since(t0).as_secs_f64()));
    assert_eq!(Checksum::of(&again), Checksum::of(&end));
    metric("long_replay", "final_state_bytes", game_core::canon::to_bytes(&end).len());
    // Same data but other rules: refused before running.
    let mut other = WorldSetup::sample();
    other.rules = WorldRules { market: game_world::MarketRules { buyback_ticks: 1, ..Default::default() }, ..Default::default() };
    assert!(matches!(replay::verify::<WorldState>(&back, &other), Err(replay::ReplayError::SetupMismatch { .. })));
    let _ = <WorldState as Sim>::setup_parts(&setup);
}
