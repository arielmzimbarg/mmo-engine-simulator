//! Travel behaviour on the sample map, case by case.

use crate::common::{e, r, spawn, travel, world};
use game_core::Checksum;
use game_world::{Journey, Rejection, WorldEvent};

#[test]
fn sample_map_is_loaded_two_way() {
    let w = world();
    assert_eq!(w.regions.len(), 3);
    assert_eq!(w.travel_ticks(&r("ashford"), &r("millbrook")), Some(6));
    assert_eq!(w.travel_ticks(&r("millbrook"), &r("ashford")), Some(6));
    assert_eq!(w.travel_ticks(&r("millbrook"), &r("wolfwood")), Some(3));
    assert_eq!(w.travel_ticks(&r("ashford"), &r("ashford")), None);
}

#[test]
fn travel_arrives_after_exactly_travel_ticks() {
    let mut w = world();
    w.step(&[spawn(1, "millbrook"), travel(1, "wolfwood")]); // tick 1, 3 ticks
    assert_eq!(w.entities[&e(1)].journey, Some(Journey { to: r("wolfwood"), arrive_tick: 4 }));
    for t in 2..=3 {
        w.step(&[]);
        assert_eq!(w.tick, t);
        assert_eq!(w.entities[&e(1)].region, r("millbrook"), "still at origin at tick {t}");
        assert!(w.events().is_empty());
    }
    w.step(&[]);
    assert_eq!(w.entities[&e(1)].region, r("wolfwood"));
    assert_eq!(w.entities[&e(1)].journey, None);
    assert_eq!(w.events().len(), 1);
    assert_eq!(w.events()[0].tick, 4);
    assert_eq!(w.events()[0].event, WorldEvent::Moved { entity: e(1), from: r("millbrook"), to: r("wolfwood") });
}

#[test]
fn arrival_then_leave_in_same_tick() {
    let mut w = world();
    w.step(&[spawn(1, "millbrook"), travel(1, "wolfwood")]);
    w.step(&[]);
    w.step(&[]);
    // Tick 4: arrives at wolfwood first, then the travel to ashford is accepted.
    w.step(&[travel(1, "ashford")]);
    assert_eq!(w.entities[&e(1)].region, r("wolfwood"));
    assert_eq!(w.entities[&e(1)].journey, Some(Journey { to: r("ashford"), arrive_tick: 8 }));
}

#[test]
fn invalid_actions_are_rejected_and_change_nothing() {
    let mut w = world();
    w.step(&[spawn(1, "millbrook")]);
    let cases = [
        (spawn(1, "ashford"), Rejection::EntityExists),
        (spawn(2, "nowhere"), Rejection::UnknownRegion),
        (travel(9, "ashford"), Rejection::UnknownEntity),
        (travel(1, "millbrook"), Rejection::NotLinked),
        (travel(1, "nowhere"), Rejection::NotLinked),
    ];
    for (a, why) in &cases {
        let before = w.clone();
        assert_eq!(w.apply(a), Err(*why), "{a:?}");
        assert_eq!(w, before, "{a:?} changed state");
    }
    assert_eq!(w.apply(&travel(1, "ashford")), Ok(()));
    let before = w.clone();
    assert_eq!(w.apply(&travel(1, "wolfwood")), Err(Rejection::NotIdle));
    assert_eq!(w, before);
}

#[test]
fn ignored_actions_do_not_affect_the_checksum() {
    let mut a = world();
    let mut b = world();
    a.step(&[spawn(1, "ashford"), travel(1, "wolfwood")]);
    b.step(&[travel(1, "wolfwood"), spawn(1, "ashford"), spawn(1, "millbrook"), travel(1, "wolfwood"), travel(1, "millbrook")]);
    assert_eq!(Checksum::of(&a), Checksum::of(&b));
}

#[test]
fn simultaneous_arrivals_are_logged_in_entity_order() {
    let mut w = world();
    w.step(&[spawn(5, "ashford"), spawn(2, "millbrook"), travel(5, "millbrook"), travel(2, "ashford")]);
    for _ in 0..6 {
        w.step(&[]);
    }
    let ids: Vec<u64> = w.events().iter().map(|ev| match &ev.event {
        WorldEvent::Moved { entity, .. } => entity.0,
        other => panic!("unexpected {other:?}"),
    }).collect();
    assert_eq!(ids, [2, 5]);
    assert!(w.events().iter().all(|ev| ev.tick == 7));
}
