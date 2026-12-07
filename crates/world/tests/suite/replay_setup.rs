//! Replays and the world's setup (`src/sim.rs`): core replays record the setup
//! as two named fingerprints (`data`, `rules`) and refuse a different data set
//! or different rules before running, naming which; old `replay 2` / `replay 3`
//! files are refused; the fingerprints are stable. Also the data checks of
//! `from_data_with` (`rules::validate_data`).

use crate::common::{market_script, r, script};
use game_contracts::dataset::DataSet;
use game_contracts::{EntityId, RegionId};
use game_core::replay::{self, ReplayError, SetupDiff, SetupPart};
use game_core::text::{from_text, to_text};
use game_core::{Checksum, Fixed, Money, Replay, Sim};
use game_world::rules::validate_data;
use game_world::sim::{data_hash, rules_hash, sample_data, setup_parts};
use game_world::{
    MarketAccess, MarketRules, SetupError, SpawnRules, WorldAction, WorldRules, WorldSetup, WorldState,
};
use std::collections::BTreeMap;

const SEED: u64 = 20_261_206;
const TICKS: usize = 200;

/// Sample data with millbrook's tax at 10% and ashford's danger at 6, and
/// non-default rules.
fn custom() -> WorldSetup {
    let mut data = sample_data();
    data.regions.records.get_mut(&r("millbrook")).unwrap().tax_rate = Fixed::from_raw(1_000);
    data.regions.records.get_mut(&r("ashford")).unwrap().danger = 6;
    let rules = WorldRules {
        market: MarketRules {
            access: MarketAccess::InRegion,
            npc_buy_rate: Fixed::from_raw(5_500),
            npc_buy_rates: BTreeMap::from([(r("wolfwood"), Fixed::from_raw(7_000))]),
            buyback_ticks: 100,
        },
        spawn: SpawnRules { alive_per_danger: 2, ..SpawnRules::default() },
    };
    WorldSetup { data, rules }
}

/// A replay recorded with `setup` is refused for `other` with exactly these
/// parts named as different (each with both fingerprints).
fn refused_for(rep: &Replay<WorldAction>, setup: &WorldSetup, other: &WorldSetup, parts: &[&str]) {
    let recorded: Vec<(&str, u64)> = setup_parts(setup);
    let given: Vec<(&str, u64)> = setup_parts(other);
    let hash = |ps: &[(&str, u64)], name: &str| ps.iter().find(|(n, _)| *n == name).map(|(_, h)| *h);
    let want: Vec<SetupDiff> = parts
        .iter()
        .map(|name| SetupDiff { name: name.to_string(), recorded: hash(&recorded, name), given: hash(&given, name) })
        .collect();
    assert_eq!(replay::verify::<WorldState>(rep, other).unwrap_err(), ReplayError::SetupMismatch { parts: want });
}

#[test]
fn the_sample_setup_is_what_the_sample_constructors_build() {
    for seed in [0, 1, 7, SEED] {
        let sim = <WorldState as Sim>::new(seed, &WorldSetup::sample());
        assert_eq!(WorldSetup::sample().build(seed).unwrap(), sim);
        assert_eq!(WorldState::from_data(seed, &sample_data()), sim);
    }
}

#[test]
fn a_custom_setup_records_and_verifies_through_text() {
    let setup = custom();
    // Sim::new uses the whole setup: its data and its rules.
    let sim = <WorldState as Sim>::new(SEED, &setup);
    assert_eq!(sim, setup.build(SEED).unwrap());
    assert_eq!(sim.market_access, MarketAccess::InRegion);
    assert_eq!(sim.spawn_rules.alive_per_danger, 2);
    assert_eq!(sim.regions[&r("millbrook")].tax_rate, Fixed::from_raw(1_000));
    let (end, rep) = replay::record::<WorldState>(SEED, &setup, &market_script(SEED, TICKS));
    assert_eq!(
        rep.setup,
        vec![
            SetupPart { name: "data".into(), hash: data_hash(&setup.data) },
            SetupPart { name: "rules".into(), hash: rules_hash(&setup.rules) },
        ]
    );
    let text = rep.to_text();
    let lines: Vec<&str> = text.lines().take(5).collect();
    assert_eq!(lines[0], "replay 4");
    assert_eq!(
        lines[3],
        format!("setup data={:016x} rules={:016x}", data_hash(&setup.data), rules_hash(&setup.rules))
    );
    let back = Replay::<WorldAction>::from_text(&text).unwrap();
    assert_eq!(back, rep);
    assert_eq!(back.to_text(), text);
    assert_eq!(replay::verify::<WorldState>(&back, &setup).unwrap(), end);
    // The custom setup really changes the game.
    assert_ne!(end, replay::record::<WorldState>(SEED, &WorldSetup::sample(), &market_script(SEED, TICKS)).0);
}

#[test]
fn a_different_data_set_is_refused_before_running() {
    let setup = custom();
    let (_, rep) = replay::record::<WorldState>(SEED, &setup, &script(SEED, TICKS));
    // One record changed in a file the world reads.
    let mut other = setup.clone();
    other.data.regions.records.get_mut(&r("wolfwood")).unwrap().tax_rate = Fixed::from_raw(100);
    refused_for(&rep, &setup, &other, &["data"]);
    // A change in a file the world doesn't read: still another data set.
    let mut recipes = setup.clone();
    recipes.data.recipes.records.values_mut().next().unwrap().ticks += 1;
    refused_for(&rep, &setup, &recipes, &["data"]);
    // The sample data.
    refused_for(&rep, &setup, &WorldSetup { data: sample_data(), rules: setup.rules.clone() }, &["data"]);
    // Refused before anything is built: data the world can't run (danger 11)
    // gives SetupMismatch, not a panic or SetupError.
    let mut broken = setup.clone();
    broken.data.regions.records.get_mut(&r("wolfwood")).unwrap().danger = 11;
    refused_for(&rep, &setup, &broken, &["data"]);
    // Both differ: both are named, data first.
    refused_for(&rep, &setup, &WorldSetup::sample(), &["data", "rules"]);
    let e = replay::verify::<WorldState>(&rep, &WorldSetup::sample()).unwrap_err().to_string();
    assert!(e.starts_with("the setup differs from the replay's: data (replay "), "{e}");
    assert!(e.contains("), rules (replay "), "{e}");
    // Comments are not part of the data: adding one changes nothing.
    let mut commented = setup.clone();
    commented.data.regions.comments.push("# a new comment".into());
    assert_eq!(setup_parts(&commented), setup_parts(&setup));
    assert!(replay::verify::<WorldState>(&rep, &commented).is_ok());
}

/// A named change to some rules.
type RulesChange = Box<dyn Fn(&mut WorldRules)>;

#[test]
fn different_rules_are_refused_before_running() {
    let setup = custom();
    let (_, rep) = replay::record::<WorldState>(SEED, &setup, &script(SEED, TICKS));
    let changes: Vec<(&str, RulesChange)> = vec![
        ("access", Box::new(|r| r.market.access = MarketAccess::AtMarket)),
        ("npc_buy_rate", Box::new(|r| r.market.npc_buy_rate = Fixed::from_raw(5_501))),
        ("npc_buy_rates", Box::new(|r| r.market.npc_buy_rates.clear())),
        ("buyback_ticks", Box::new(|r| r.market.buyback_ticks = 101)),
        ("alive_per_danger", Box::new(|r| r.spawn.alive_per_danger = 1)),
        ("chance_per_danger", Box::new(|r| r.spawn.chance_per_danger = Fixed::from_raw(501))),
        ("level_bonus_per_danger", Box::new(|r| r.spawn.level_bonus_per_danger = Fixed::ZERO)),
        ("drop_rate_per_level", Box::new(|r| r.spawn.drop_rate_per_level = Fixed::ZERO)),
    ];
    for (what, change) in changes {
        let mut other = setup.clone();
        change(&mut other.rules);
        assert_ne!(rules_hash(&other.rules), rules_hash(&setup.rules), "{what}");
        refused_for(&rep, &setup, &other, &["rules"]);
    }
    // The default rules with the custom data.
    refused_for(&rep, &setup, &WorldSetup { data: setup.data.clone(), rules: WorldRules::default() }, &["rules"]);
}

#[test]
fn tampering_is_still_reported_at_the_right_tick() {
    let setup = custom();
    let (_, rep) = replay::record::<WorldState>(SEED, &setup, &market_script(SEED, TICKS));
    let mut bad = rep.clone();
    bad.ticks[99].actions.push(WorldAction::Spawn { entity: EntityId(99), region: RegionId::new("ashford").unwrap() });
    assert!(matches!(replay::verify::<WorldState>(&bad, &setup), Err(ReplayError::Divergence { tick: 100, .. })));
    let mut start = rep.clone();
    start.start = Checksum::of(&0u8);
    assert!(matches!(replay::verify::<WorldState>(&start, &setup), Err(ReplayError::Divergence { tick: 0, .. })));
    let mut schema = rep.clone();
    schema.schema ^= 1;
    assert!(matches!(replay::verify::<WorldState>(&schema, &setup), Err(ReplayError::SchemaMismatch { .. })));
}

/// Old files are refused with an error that says why, instead of being guessed
/// to be the sample setup: `replay 2` had no `setup` line, `replay 3` one
/// unnamed fingerprint.
#[test]
fn old_replay_files_are_refused_with_a_clear_error() {
    let (_, rep) = replay::record::<WorldState>(SEED, &WorldSetup::sample(), &script(SEED, 5));
    let text = rep.to_text();
    let v2: String = text
        .replacen("replay 4\n", "replay 2\n", 1)
        .lines()
        .filter(|l| !l.starts_with("setup "))
        .map(|l| format!("{l}\n"))
        .collect();
    assert!(v2.starts_with("replay 2\nseed "));
    let e = Replay::<WorldAction>::from_text(&v2).unwrap_err();
    assert_eq!(e.line, 1);
    assert_eq!(
        e.message,
        "`replay 2` files do not record the setup they were made with, so they can't be verified; \
         record the game again (current format: `replay 4`)"
    );
    let v3: String = text
        .replacen("replay 4\n", "replay 3\n", 1)
        .lines()
        .map(|l| if l.starts_with("setup ") { "setup 0123456789abcdef\n".to_string() } else { format!("{l}\n") })
        .collect();
    let e = Replay::<WorldAction>::from_text(&v3).unwrap_err();
    assert_eq!(e.line, 1);
    assert_eq!(
        e.message,
        "`replay 3` files record the setup as one unnamed fingerprint, which can't say what differs; \
         record the game again (current format: `replay 4`)"
    );
}

#[test]
#[should_panic(expected = "invalid world setup: InvalidData")]
fn sim_new_panics_on_an_invalid_setup_and_build_says_why() {
    let mut setup = WorldSetup::sample();
    setup.data.regions.records.get_mut(&r("wolfwood")).unwrap().danger = 11;
    assert_eq!(
        setup.build(1).unwrap_err(),
        SetupError::InvalidData { what: "region `wolfwood`: danger 11 is above 10".into() }
    );
    let _ = <WorldState as Sim>::new(1, &setup);
}

#[test]
fn rules_have_a_canonical_one_line_text() {
    let text = to_text(&WorldRules::default());
    assert_eq!(
        text,
        "{market={access=AtMarket npc_buy_rate=0.6 npc_buy_rates={} buyback_ticks=1440} spawn={alive_per_danger=1 \
         chance_per_danger=0.05 level_bonus_per_danger=0.5 drop_rate_per_level=0.1}}"
    );
    assert_eq!(from_text::<WorldRules>(&text).unwrap(), WorldRules::default());
    let custom = custom().rules;
    assert_eq!(from_text::<WorldRules>(&to_text(&custom)).unwrap(), custom);
    assert!(to_text(&custom).contains("npc_buy_rates={wolfwood=0.7}"));
}

/// Pinned: the sample data set's fingerprint and the default rules'. The first
/// changes whenever a record in data/sample changes, the second whenever a
/// default rule (or the rules' layout) changes; then every replay recorded with
/// the sample setup is refused, naming that part.
const SAMPLE_DATA_HASH: &str = "08d3147989ae01d3";
const DEFAULT_RULES_HASH: &str = "35bce2a97397739b";

#[test]
fn fingerprints_are_stable_and_ignore_comments_and_formatting() {
    let data = sample_data();
    assert_eq!(format!("{:016x}", data_hash(&data)), SAMPLE_DATA_HASH);
    assert_eq!(format!("{:016x}", rules_hash(&WorldRules::default())), DEFAULT_RULES_HASH);
    // Writing the files out and loading them back gives the same hash.
    let owned: BTreeMap<&str, String> = data.to_texts().into_iter().collect();
    assert_eq!(data_hash(&DataSet::from_texts(&owned).unwrap()), data_hash(&data));
    // Without any comments: the same hash.
    let mut bare = data.clone();
    bare.items.comments.clear();
    bare.regions.comments.clear();
    assert_eq!(data_hash(&bare), data_hash(&data));
    // Every file counts.
    let mut d = data.clone();
    d.characters.records.values_mut().next().unwrap().carry_g += 1;
    assert_ne!(data_hash(&d), data_hash(&data));
    let mut d = data.clone();
    d.drops.records.values_mut().next().unwrap().nothing_weight += 1;
    assert_ne!(data_hash(&d), data_hash(&data));
    // The setup parts are exactly data then rules; each changes only with its half.
    let sample = WorldSetup::sample();
    assert_eq!(
        setup_parts(&sample),
        vec![("data", data_hash(&sample.data)), ("rules", rules_hash(&WorldRules::default()))]
    );
    let mut other_rules = sample.clone();
    other_rules.rules.spawn.alive_per_danger = 2;
    assert_eq!(setup_parts(&other_rules)[0], setup_parts(&sample)[0]);
    assert_ne!(setup_parts(&other_rules)[1], setup_parts(&sample)[1]);
    let mut other_data = sample.clone();
    other_data.data = d;
    assert_ne!(setup_parts(&other_data)[0], setup_parts(&sample)[0]);
    assert_eq!(setup_parts(&other_data)[1], setup_parts(&sample)[1]);
    assert_eq!(<WorldState as Sim>::setup_parts(&sample), setup_parts(&sample));
}

#[test]
fn from_data_with_refuses_data_the_world_cannot_run() {
    assert_eq!(validate_data(&sample_data()), Ok(()));
    let rules = WorldRules::default();
    let check = |change: &dyn Fn(&mut DataSet), want: &str| {
        let mut data = sample_data();
        change(&mut data);
        match WorldState::from_data_with(7, &data, &rules) {
            Err(SetupError::InvalidData { what }) => assert_eq!(what, want),
            other => panic!("expected InvalidData({want}), got {other:?}"),
        }
    };
    check(
        &|d| d.regions.records.get_mut(&r("ashford")).unwrap().links[0].to = r("nowhere"),
        "region `ashford`: link to unknown region `nowhere`",
    );
    check(
        &|d| d.regions.records.get_mut(&r("ashford")).unwrap().links[0].travel_ticks = 0,
        "region `ashford`: link to `millbrook` has travel_ticks 0",
    );
    check(
        &|d| d.regions.records.get_mut(&r("millbrook")).unwrap().tax_rate = Fixed::from_raw(10_001),
        "region `millbrook`: tax_rate 1.0001 is outside 0..=1",
    );
    check(
        &|d| d.regions.records.get_mut(&r("millbrook")).unwrap().tax_rate = -Fixed::from_raw(1),
        "region `millbrook`: tax_rate -0.0001 is outside 0..=1",
    );
    check(&|d| d.regions.records.get_mut(&r("wolfwood")).unwrap().danger = 11, "region `wolfwood`: danger 11 is above 10");
    check(
        &|d| {
            d.regions.records.get_mut(&r("wolfwood")).unwrap().spawns[0].enemy =
                game_contracts::EnemyId::new("dragon").unwrap()
        },
        "region `wolfwood`: spawn of unknown enemy `dragon`",
    );
    check(
        &|d| d.regions.records.get_mut(&r("ashford")).unwrap().spawns[1].weight = 0,
        "region `ashford`: spawn `wolf` has weight 0",
    );
    // A floor above the base price would make a trader (whose offer is capped at
    // its base price) buy below the floor.
    check(
        &|d| {
            let p = d.prices.records.get_mut(&r("millbrook")).unwrap();
            p.prices.iter_mut().find(|e| e.item.as_str() == "wolf_pelt").unwrap().floor_cents = Money::from_cents(80);
        },
        "prices `millbrook`: `wolf_pelt` floor_cents 80 is above base_cents 70",
    );
    // Data is checked before rules.
    let mut data = sample_data();
    data.regions.records.get_mut(&r("wolfwood")).unwrap().danger = 11;
    let bad_rules =
        WorldRules { spawn: SpawnRules { alive_per_danger: 101, ..SpawnRules::default() }, ..WorldRules::default() };
    assert!(matches!(WorldState::from_data_with(7, &data, &bad_rules), Err(SetupError::InvalidData { .. })));
    // The edges are allowed: danger 10, tax 0 and 1.
    let mut data = sample_data();
    data.regions.records.get_mut(&r("wolfwood")).unwrap().danger = 10;
    data.regions.records.get_mut(&r("ashford")).unwrap().tax_rate = Fixed::ONE;
    assert!(WorldState::from_data_with(7, &data, &rules).is_ok());
}
