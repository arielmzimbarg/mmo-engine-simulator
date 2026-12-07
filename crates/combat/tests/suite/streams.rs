//! The COMBAT stream across fights: a fight takes the game's stream where it
//! stands (`Fight::begin`) and hands it back where it stopped
//! (`Fight::return_stream` / `finish` / `run_fight_in`), so consecutive fights
//! continue one stream instead of replaying the same draws.

use crate::common::{fighter, stats};
use game_combat::{Fight, Fighter, FightResult, run_fight, run_fight_in};
use game_core::canon::{from_bytes, to_bytes};
use game_core::{Rng, StreamId, Streams};

/// Two fighters who trade crits at 50%: every draw matters.
fn pair() -> (Vec<Fighter>, Vec<Fighter>) {
    (vec![fighter(1, &stats(40, 7, 1, 5, 5_000))], vec![fighter(2, &stats(40, 7, 1, 4, 5_000))])
}

fn fight_in(streams: &mut Streams) -> FightResult {
    let (p, e) = pair();
    run_fight_in(p, e, streams, &std::collections::BTreeMap::new()) // no drop tables
}

#[test]
fn two_fights_in_a_row_continue_the_same_stream() {
    let mut streams = Streams::new(42);
    let start = streams.get(StreamId::COMBAT).clone();
    let first = fight_in(&mut streams);
    // The game's stream is now where the first fight stopped...
    assert_eq!(streams.get(StreamId::COMBAT), &first.rng);
    assert_ne!(first.rng, start, "the fight drew from it");
    let second = fight_in(&mut streams);
    // ...and the second fight started there, and stopped further on.
    assert_eq!(second.fight.stream_start, first.rng);
    assert_eq!(streams.get(StreamId::COMBAT), &second.rng);
    // The same as playing the second fight by hand from the first one's final stream.
    let (p, e) = pair();
    let by_hand = run_fight(p, e, first.rng.clone());
    assert_eq!(by_hand.fight.events, second.fight.events);
    assert_eq!(by_hand.rng, second.rng);
}

#[test]
fn continuing_is_not_replaying() {
    // Without handing the stream back, the second fight would replay the
    // first one's draws: identical fights. Continuing gives a different one.
    let mut streams = Streams::new(7);
    let first = fight_in(&mut streams);
    let second = fight_in(&mut streams);
    let (p, e) = pair();
    let replayed = run_fight(p, e, Rng::for_stream(7, StreamId::COMBAT));
    assert_eq!(replayed.fight.events, first.fight.events, "a fresh stream replays the first fight");
    assert_ne!(second.fight.events, first.fight.events, "the continued stream does not");
}

#[test]
fn a_chain_of_fights_is_deterministic_and_reaches_the_same_place() {
    let chain = |seed| {
        let mut streams = Streams::new(seed);
        let results: Vec<FightResult> = (0..5).map(|_| fight_in(&mut streams)).collect();
        (results.iter().map(|r| r.fight.events.len()).collect::<Vec<_>>(), streams)
    };
    let (a, sa) = chain(3);
    let (b, sb) = chain(3);
    assert_eq!((a, &sa), (b, &sb));
    let (c, _) = chain(4);
    let (d, _) = chain(3);
    assert_ne!(c, d, "another seed, another chain");
}

#[test]
fn other_streams_are_untouched() {
    let mut streams = Streams::new(9);
    let loot = streams.get(StreamId::LOOT).clone();
    streams.get(StreamId::WORLD).next_u64();
    let world = streams.get(StreamId::WORLD).clone();
    fight_in(&mut streams);
    fight_in(&mut streams);
    assert_eq!(streams.get(StreamId::LOOT), &loot);
    assert_eq!(streams.get(StreamId::WORLD), &world);
}

#[test]
fn the_stream_survives_a_snapshot_of_the_game_mid_fight() {
    // The game (its streams) and a fight in progress, snapshotted together,
    // restored, and finished: the same as never stopping.
    let mut streams = Streams::new(11);
    fight_in(&mut streams);
    let (p, e) = pair();
    let mut fight = Fight::begin(p, e, &mut streams);
    fight.play_round(&[]).unwrap();
    fight.play_round(&[]).unwrap();
    let bytes = to_bytes(&(streams.clone(), fight.clone()));
    let (mut streams2, mut fight2): (Streams, Fight) = from_bytes(&bytes).unwrap();
    fight.run();
    fight.return_stream(&mut streams);
    fight2.run();
    fight2.return_stream(&mut streams2);
    assert_eq!((streams, fight), (streams2, fight2));
}

#[test]
#[should_panic(expected = "the COMBAT stream moved while this fight held it")]
fn two_fights_holding_the_stream_at_once_are_caught() {
    // Both fights start from the same stream position: handing both back
    // would make the second repeat the first one's draws.
    let mut streams = Streams::new(5);
    let (p, e) = pair();
    let mut a = Fight::begin(p.clone(), e.clone(), &mut streams);
    let mut b = Fight::begin(p, e, &mut streams);
    a.run();
    b.run();
    a.return_stream(&mut streams);
    b.return_stream(&mut streams);
}

#[test]
#[should_panic(expected = "the COMBAT stream moved while this fight held it")]
fn handing_back_twice_is_caught() {
    let mut streams = Streams::new(5);
    let (p, e) = pair();
    let mut a = Fight::begin(p, e, &mut streams);
    a.run();
    a.return_stream(&mut streams);
    a.return_stream(&mut streams);
}

#[test]
#[should_panic(expected = "hand the stream back when the fight is over")]
fn handing_back_a_running_fight_is_refused() {
    let mut streams = Streams::new(5);
    let (p, e) = pair();
    let mut a = Fight::begin(p, e, &mut streams);
    a.play_round(&[]).unwrap();
    a.return_stream(&mut streams);
}

#[test]
fn the_result_carries_the_final_stream() {
    let (p, e) = pair();
    let r = run_fight(p, e, Rng::for_stream(1, StreamId::COMBAT));
    assert_eq!(r.rng, r.fight.rng);
    assert_eq!(r.fight.stream_start, Rng::for_stream(1, StreamId::COMBAT));
    // A fight made with `from_seed` can hand its stream to a fresh game of that seed.
    let (p, e) = pair();
    let mut f = Fight::from_seed(1, p, e);
    f.run();
    let mut streams = Streams::new(1);
    f.return_stream(&mut streams);
    assert_eq!(streams.get(StreamId::COMBAT), &r.rng);
}
