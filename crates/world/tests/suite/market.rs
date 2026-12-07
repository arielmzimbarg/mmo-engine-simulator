//! Auction-house behaviour on the sample map, case by case; the fee and the
//! minimum price; market rules (access, NPC rates).
//! Sample tax rates: ashford 0.02, millbrook 0.05, wolfwood 0 (no fee).
//! `world()` is the sample map with spawning off (see `common::world`).

use crate::common::{
    buy, cancel, cents, deposit, e, grant, it, list, market_script, r, sell, spawn, travel, world, world_with_market,
};
use game_contracts::{EntityId, GameEvent};
use game_core::fixed::SCALE;
use game_core::{Checksum, Fixed, Money, Sim};
use game_world::market::{DEFAULT_NPC_BUY_RATE, fee, min_unit_price};
use game_world::WorldSetup;
use game_world::sim::sample_data;
use game_world::trader::{NPC_ID_BASE, is_npc};
use game_world::{
    Listing, MarketAccess, MarketRules, Rejection, SetupError, WorldAction, WorldEvent, WorldRules, WorldState,
};
use std::collections::BTreeMap;

/// Seller 1 and buyer 2 in millbrook; 1 holds 5 wolf pelts, 2 holds 10.00.
fn millbrook_pair() -> WorldState {
    let mut w = world();
    w.step(&[spawn(1, "millbrook"), spawn(2, "millbrook"), grant(1, "wolf_pelt", 5), deposit(2, 1000)]);
    w
}

fn held(w: &WorldState, n: u64, item: &str) -> u32 {
    w.entities[&e(n)].items.get(&it(item)).copied().unwrap_or(0)
}

fn wallet(w: &WorldState, n: u64) -> Money {
    w.entities[&e(n)].wallet
}

fn treasury(w: &WorldState, region: &str) -> Money {
    w.regions[&r(region)].treasury
}

#[test]
fn regions_get_their_tax_rate_trader_and_an_empty_treasury() {
    let w = world();
    let rates: Vec<(String, Fixed, Money, EntityId, Fixed)> =
        w.regions.iter().map(|(id, n)| (id.to_string(), n.tax_rate, n.treasury, n.trader, n.npc_buy_rate)).collect();
    let sixty = Fixed::from_raw(6_000);
    assert_eq!(
        rates,
        [
            ("ashford".to_string(), Fixed::from_raw(200), Money::ZERO, EntityId(NPC_ID_BASE), sixty),
            ("millbrook".to_string(), Fixed::from_raw(500), Money::ZERO, EntityId(NPC_ID_BASE + 1), sixty),
            ("wolfwood".to_string(), Fixed::ZERO, Money::ZERO, EntityId(NPC_ID_BASE + 2), sixty),
        ]
    );
    assert_eq!(DEFAULT_NPC_BUY_RATE, sixty);
    assert_eq!(w.market_access, MarketAccess::AtMarket);
    // The catalog is every sample item with its reference value.
    let values: Vec<(String, i64)> = w.catalog.iter().map(|(i, v)| (i.to_string(), v.cents())).collect();
    let expected = [
        ("healing_herb", 15),
        ("health_potion", 120),
        ("iron_ingot", 90),
        ("iron_ore", 25),
        ("iron_sword", 750),
        ("leather_armor", 540),
        ("pickaxe", 300),
        ("wolf_pelt", 60),
    ];
    assert_eq!(values, expected.map(|(i, v)| (i.to_string(), v)));
    // NPC floors: floor_cents from prices.txt, per region (wolfwood has no record).
    let floors = |region: &str| -> Vec<(String, i64)> {
        w.regions[&r(region)].npc_floors.iter().map(|(i, f)| (i.to_string(), f.cents())).collect()
    };
    let s = |v: &[(&str, i64)]| -> Vec<(String, i64)> { v.iter().map(|(i, c)| (i.to_string(), *c)).collect() };
    assert_eq!(floors("ashford"), s(&[("health_potion", 90), ("iron_ingot", 50), ("iron_ore", 10)]));
    assert_eq!(
        floors("millbrook"),
        s(&[("health_potion", 80), ("iron_ingot", 60), ("iron_sword", 500), ("leather_armor", 350), ("wolf_pelt", 40)])
    );
    assert_eq!(floors("wolfwood"), s(&[]));
    assert_eq!(w.next_listing, 1);
}

#[test]
fn listing_moves_items_into_escrow_on_the_local_market() {
    let mut w = millbrook_pair();
    assert_eq!(w.apply(&list(1, "millbrook", "wolf_pelt", 3, 65)), Ok(()));
    assert_eq!(held(&w, 1, "wolf_pelt"), 2);
    let expected = Listing { seller: e(1), region: r("millbrook"), item: it("wolf_pelt"), qty: 3, unit_cents: cents(65) };
    assert_eq!(w.listings, BTreeMap::from([(1, expected.clone())]));
    assert_eq!(w.market(&r("millbrook")).collect::<Vec<_>>(), [(1, &expected)]);
    assert_eq!(w.market(&r("ashford")).count(), 0);
    assert_eq!(w.next_listing, 2);
    // Escrowed items can't be listed twice.
    assert_eq!(w.apply(&list(1, "millbrook", "wolf_pelt", 3, 65)), Err(Rejection::NotEnoughItems));
    // Listing everything that's left removes the holdings entry entirely.
    assert_eq!(w.apply(&list(1, "millbrook", "wolf_pelt", 2, 70)), Ok(()));
    assert!(w.entities[&e(1)].items.is_empty());
    assert!(w.events().is_empty(), "listing is not a trade");
}

#[test]
fn buyer_pays_seller_receives_total_minus_tax_and_the_region_keeps_the_tax() {
    // The same trade as data/sample/events.txt: 2 x 0.65 in millbrook (5%).
    let mut w = millbrook_pair();
    w.step(&[list(1, "millbrook", "wolf_pelt", 3, 65)]);
    w.step(&[buy(2, 1, 2)]);
    assert_eq!(wallet(&w, 2), cents(1000 - 130));
    assert_eq!(held(&w, 2, "wolf_pelt"), 2);
    // 130 * 0.05 = 6.5, rounded half away from zero = 7, paid by the seller.
    assert_eq!(wallet(&w, 1), cents(123));
    assert_eq!(treasury(&w, "millbrook"), cents(7));
    assert_eq!(w.listings[&1].qty, 1, "one unit left on sale");
    let trade = WorldEvent::Trade {
        region: r("millbrook"),
        seller: e(1),
        buyer: e(2),
        item: it("wolf_pelt"),
        qty: 2,
        unit_cents: cents(65),
        tax_cents: cents(7),
    };
    assert_eq!(w.events().len(), 1);
    assert_eq!((w.events()[0].tick, &w.events()[0].event), (3, &trade));
    assert_eq!(
        trade.to_game_event(),
        Some(GameEvent::Trade {
            region: r("millbrook"),
            seller: e(1),
            buyer: e(2),
            item: it("wolf_pelt"),
            qty: 2,
            unit_cents: cents(65),
            tax_cents: cents(7),
        })
    );
}

#[test]
fn buying_the_last_units_closes_the_listing() {
    let mut w = millbrook_pair();
    w.step(&[list(1, "millbrook", "wolf_pelt", 3, 65), buy(2, 1, 1), buy(2, 1, 2)]);
    assert!(w.listings.is_empty());
    assert_eq!(held(&w, 2, "wolf_pelt"), 3);
    // Tax per purchase: 65 * 0.05 = 3.25 -> 3, then 130 * 0.05 = 6.5 -> 7.
    assert_eq!(treasury(&w, "millbrook"), cents(10));
    assert_eq!(wallet(&w, 1), cents(195 - 10));
    assert_eq!(w.apply(&buy(2, 1, 1)), Err(Rejection::UnknownListing));
}

#[test]
fn tax_depends_on_the_region() {
    let mut w = world();
    w.step(&[
        spawn(1, "ashford"),
        spawn(2, "ashford"),
        spawn(3, "wolfwood"),
        spawn(4, "wolfwood"),
        grant(1, "iron_ingot", 10),
        grant(3, "iron_ingot", 10),
        deposit(2, 10_000),
        deposit(4, 10_000),
        list(1, "ashford", "iron_ingot", 10, 85),
        list(3, "wolfwood", "iron_ingot", 10, 85),
        buy(2, 1, 10),
        buy(4, 2, 10),
    ]);
    // ashford 2%: 850 * 0.02 = 17.
    assert_eq!((wallet(&w, 1), treasury(&w, "ashford")), (cents(833), cents(17)));
    // wolfwood's rate is 0: no fee at all.
    assert_eq!((wallet(&w, 3), treasury(&w, "wolfwood")), (cents(850), Money::ZERO));
    assert_eq!(treasury(&w, "millbrook"), Money::ZERO);
}

#[test]
fn a_buyer_may_spend_exactly_their_whole_wallet() {
    let mut w = world();
    w.step(&[spawn(1, "millbrook"), spawn(2, "millbrook"), grant(1, "wolf_pelt", 2), deposit(2, 130)]);
    w.step(&[list(1, "millbrook", "wolf_pelt", 2, 65)]);
    let before = w.clone();
    assert_eq!(w.apply(&buy(2, 1, 2)), Ok(()));
    assert_eq!(wallet(&w, 2), Money::ZERO);
    // One cent short is refused.
    let mut short = before;
    short.entities.get_mut(&e(2)).unwrap().wallet = cents(129);
    let snapshot = short.clone();
    assert_eq!(short.apply(&buy(2, 1, 2)), Err(Rejection::InsufficientFunds));
    assert_eq!(short, snapshot);
}

#[test]
fn cancel_returns_the_unsold_units() {
    let mut w = millbrook_pair();
    w.step(&[list(1, "millbrook", "wolf_pelt", 4, 65), buy(2, 1, 1)]);
    assert_eq!(held(&w, 1, "wolf_pelt"), 1);
    assert_eq!(w.apply(&cancel(1, 1)), Ok(()));
    assert_eq!(held(&w, 1, "wolf_pelt"), 4, "1 kept + 3 unsold");
    assert!(w.listings.is_empty());
    assert_eq!(w.apply(&cancel(1, 1)), Err(Rejection::UnknownListing));
    // Ids are never reused.
    assert_eq!(w.apply(&list(1, "millbrook", "wolf_pelt", 1, 65)), Ok(()));
    assert_eq!(w.listings.keys().collect::<Vec<_>>(), [&2]);
}

#[test]
fn the_seller_is_paid_while_away() {
    let mut w = millbrook_pair();
    // Tick 2: 1 lists 5 pelts at 1.00 in millbrook and leaves for wolfwood (arrives tick 5).
    w.step(&[list(1, "millbrook", "wolf_pelt", 5, 100), travel(1, "wolfwood")]);
    w.step(&[buy(2, 1, 2)]); // tick 3: 200, fee 10
    assert!(w.entities[&e(1)].journey.is_some());
    assert_eq!(wallet(&w, 1), cents(190));
    w.step(&[]);
    w.step(&[]);
    assert_eq!(w.entities[&e(1)].region, r("wolfwood"), "arrived at tick 5");
    w.step(&[buy(2, 1, 3)]); // tick 6: 300, fee 15
    assert_eq!(wallet(&w, 1), cents(500 - 25));
    // Both fees go to the region of the sale (the listing's market), not to
    // where the seller is.
    assert_eq!(treasury(&w, "millbrook"), cents(25));
    assert_eq!((treasury(&w, "wolfwood"), treasury(&w, "ashford")), (Money::ZERO, Money::ZERO));
}

/// In each region: a player there lists, cancels and buys on that region's
/// market, and the fee of the sale goes to that region's treasury only.
#[test]
fn list_cancel_and_buy_work_in_each_region() {
    // (region, fee on one sale of 3 x 100 = 300 cents)
    for (region, fee) in [("ashford", 6), ("millbrook", 15), ("wolfwood", 0)] {
        let mut w = world();
        w.step(&[spawn(1, region), spawn(2, region), grant(1, "iron_ingot", 5), deposit(2, 1_000)]);
        // List 2 lots, cancel one: the 2 units of the cancelled lot come back.
        assert_eq!(w.apply(&list(1, region, "iron_ingot", 3, 100)), Ok(()), "{region}");
        assert_eq!(w.apply(&list(1, region, "iron_ingot", 2, 100)), Ok(()), "{region}");
        assert_eq!(held(&w, 1, "iron_ingot"), 0);
        assert_eq!(w.market(&r(region)).count(), 2);
        assert_eq!(w.apply(&cancel(1, 2)), Ok(()), "{region}");
        assert_eq!(held(&w, 1, "iron_ingot"), 2);
        // Buy the other lot.
        assert_eq!(w.apply(&buy(2, 1, 3)), Ok(()), "{region}");
        assert_eq!(held(&w, 2, "iron_ingot"), 3);
        assert_eq!(wallet(&w, 2), cents(700));
        assert_eq!(wallet(&w, 1), cents(300 - fee), "{region}");
        assert!(w.listings.is_empty());
        for other in ["ashford", "millbrook", "wolfwood"] {
            let want = if other == region { cents(fee) } else { Money::ZERO };
            assert_eq!(treasury(&w, other), want, "sale in {region}: treasury of {other}");
        }
    }
}

#[test]
fn an_arrival_can_trade_in_the_same_tick() {
    let mut w = world();
    w.step(&[
        spawn(1, "wolfwood"),
        spawn(2, "millbrook"),
        grant(1, "wolf_pelt", 1),
        deposit(2, 100),
        list(1, "wolfwood", "wolf_pelt", 1, 60),
        travel(2, "wolfwood"),
    ]);
    w.step(&[]);
    w.step(&[]);
    assert_eq!(w.apply(&buy(2, 1, 1)), Err(Rejection::NotIdle), "still on the road at tick 3");
    w.step(&[buy(2, 1, 1)]); // tick 4: arrives first, then buys
    assert_eq!(held(&w, 2, "wolf_pelt"), 1);
    assert_eq!(w.events().iter().map(|ev| ev.tick).collect::<Vec<_>>(), [4, 4]);
    assert!(matches!(w.events()[0].event, WorldEvent::Moved { .. }));
    assert!(matches!(w.events()[1].event, WorldEvent::Trade { .. }));
}

/// World for the rejection table: at tick 1,
/// - 1 in millbrook with 5 pelts and 10.00, listing #1 (3 pelts at 0.65, millbrook);
/// - 2 in millbrook with 1.00;
/// - 3 in ashford with 100.00 and 2 ingots, listing #2 (1 ingot at 0.90, ashford);
/// - 4 travelling millbrook -> ashford with 100.00 and 1 potion.
fn market_world() -> WorldState {
    let mut w = world();
    w.step(&[
        spawn(1, "millbrook"),
        spawn(2, "millbrook"),
        spawn(3, "ashford"),
        spawn(4, "millbrook"),
        grant(1, "wolf_pelt", 8),
        deposit(1, 1000),
        deposit(2, 100),
        deposit(3, 10_000),
        grant(3, "iron_ingot", 3),
        deposit(4, 10_000),
        grant(4, "health_potion", 1),
        list(1, "millbrook", "wolf_pelt", 3, 65),
        list(3, "ashford", "iron_ingot", 1, 90),
        travel(4, "ashford"),
    ]);
    assert_eq!(w.listings.len(), 2);
    w
}

#[test]
fn invalid_market_actions_are_rejected_and_change_nothing() {
    let mut w = market_world();
    let cases: Vec<(WorldAction, Rejection)> = vec![
        // Listing
        (list(1, "ashford", "wolf_pelt", 1, 65), Rejection::WrongRegion),
        (list(1, "nowhere", "wolf_pelt", 1, 65), Rejection::WrongRegion),
        (list(4, "millbrook", "health_potion", 1, 65), Rejection::NotIdle),
        (list(9, "millbrook", "wolf_pelt", 1, 65), Rejection::UnknownEntity),
        (list(1, "millbrook", "wolf_pelt", 0, 65), Rejection::ZeroQty),
        (list(1, "millbrook", "wolf_pelt", 1, 1), Rejection::BelowMinPrice),
        (list(1, "millbrook", "wolf_pelt", 1, 0), Rejection::BelowMinPrice),
        (list(1, "millbrook", "wolf_pelt", 1, -5), Rejection::BelowMinPrice),
        (list(1, "millbrook", "wolf_pelt", 2, i64::MAX), Rejection::PriceTooHigh),
        (list(1, "millbrook", "wolf_pelt", 6, 65), Rejection::NotEnoughItems),
        (list(1, "millbrook", "iron_ingot", 1, 65), Rejection::NotEnoughItems),
        (list(1, "millbrook", "unobtainium", 1, 65), Rejection::NotEnoughItems),
        // Buying
        (buy(1, 1, 1), Rejection::OwnListing),
        (buy(2, 1, 4), Rejection::ExceedsListed),
        (buy(2, 1, 2), Rejection::InsufficientFunds),
        (buy(2, 1, 0), Rejection::ZeroQty),
        (buy(2, 2, 1), Rejection::WrongRegion),
        (buy(4, 1, 1), Rejection::NotIdle),
        (buy(2, 99, 1), Rejection::UnknownListing),
        (buy(9, 1, 1), Rejection::UnknownEntity),
        // Cancelling
        (cancel(2, 1), Rejection::NotSeller),
        (cancel(3, 1), Rejection::NotSeller),
        (cancel(1, 99), Rejection::UnknownListing),
        (cancel(9, 1), Rejection::UnknownEntity),
        // Funding
        (deposit(1, 0), Rejection::BadAmount),
        (deposit(1, -1), Rejection::BadAmount),
        (deposit(1, i64::MAX), Rejection::Overflow),
        (deposit(9, 1), Rejection::UnknownEntity),
        (grant(1, "unobtainium", 1), Rejection::UnknownItem),
        (grant(1, "wolf_pelt", 0), Rejection::ZeroQty),
        (grant(1, "wolf_pelt", u32::MAX), Rejection::Overflow),
        (grant(9, "wolf_pelt", 1), Rejection::UnknownEntity),
    ];
    for (a, why) in &cases {
        let before = w.clone();
        assert_eq!(w.apply(a), Err(*why), "{a:?}");
        assert_eq!(w, before, "{a:?} changed state");
    }
    // The seller can't cancel from another market: 3 walks away from ashford.
    w.step(&[travel(3, "wolfwood")]);
    let before = w.clone();
    assert_eq!(w.apply(&cancel(3, 2)), Err(Rejection::NotIdle));
    assert_eq!(w, before);
    for _ in 0..4 {
        w.step(&[]);
    }
    assert_eq!(w.entities[&e(3)].region, r("wolfwood"));
    let before = w.clone();
    assert_eq!(w.apply(&cancel(3, 2)), Err(Rejection::WrongRegion));
    assert_eq!(w, before);
}

#[test]
fn overflowing_wallets_and_counts_are_refused_before_anything_changes() {
    let mut w = market_world();
    // 3 goes to millbrook and holds u32::MAX pelts, so buying 1 more would overflow.
    w.step(&[travel(3, "millbrook")]);
    for _ in 0..6 {
        w.step(&[]);
    }
    w.entities.get_mut(&e(3)).unwrap().items.insert(it("wolf_pelt"), u32::MAX);
    let before = w.clone();
    assert_eq!(w.apply(&buy(3, 1, 1)), Err(Rejection::Overflow));
    assert_eq!(w, before);
    // A seller whose wallet can't take the proceeds.
    w.entities.get_mut(&e(3)).unwrap().items.clear();
    w.entities.get_mut(&e(1)).unwrap().wallet = Money::from_cents(i64::MAX);
    let before = w.clone();
    assert_eq!(w.apply(&buy(3, 1, 1)), Err(Rejection::Overflow));
    assert_eq!(w, before);
}

#[test]
fn rejected_market_actions_do_not_affect_the_checksum() {
    let mut a = market_world();
    let mut b = market_world();
    a.step(&[buy(2, 1, 1)]);
    b.step(&[buy(1, 1, 1), buy(2, 1, 9), list(2, "millbrook", "wolf_pelt", 1, 1), buy(2, 1, 1), cancel(2, 1), buy(2, 2, 1)]);
    assert_eq!(Checksum::of(&a), Checksum::of(&b));
}

/// Money comes only from deposits and NPC traders buying, and leaves only to NPC
/// traders selling (what the trader keeps after the fee); items come only from
/// grants and traders selling, and leave only to traders buying. Auction-house
/// trades move them around without creating or losing any. Every sale leaves its
/// seller at least 1 cent; the fee is at least 1 cent where the tax rate is
/// above 0, exactly 0 where it is 0, and 0 on buybacks.
#[test]
fn money_and_items_are_conserved_on_random_scripts() {
    let (mut trades, mut npc_sales, mut npc_buys, mut buybacks) = (0, 0, 0, 0);
    for seed in 1..=40 {
        // The real game, enemies spawning.
        let mut w = <WorldState as Sim>::new(seed, &WorldSetup::sample());
        let mut deposited = 0i64;
        let mut granted: BTreeMap<String, i64> = BTreeMap::new();
        for actions in market_script(seed, 300) {
            // Like `w.step(&actions)`, but shows whether each action was accepted.
            // One difference: here the spawn step runs before the actions instead
            // of after them. Spawning touches neither money nor items, so the
            // sums checked below are not affected.
            w.step(&[]);
            let mut buybacks_now = 0;
            for a in &actions {
                if w.apply(a).is_ok() {
                    match a {
                        WorldAction::Deposit { cents, .. } => deposited += cents.cents(),
                        WorldAction::Grant { item, qty, .. } => *granted.entry(item.to_string()).or_default() += i64::from(*qty),
                        WorldAction::BuyBack { .. } => buybacks_now += 1,
                        _ => {}
                    }
                }
            }
            let mut fee_free_from_traders = 0;
            // This tick's events (cleared by the next step), read like a game would.
            for ev in w.events() {
                if let WorldEvent::Trade { region, seller, buyer, item, qty, unit_cents, tax_cents } = &ev.event {
                    let total = unit_cents.cents() * i64::from(*qty);
                    if w.regions[region].tax_rate == Fixed::ZERO {
                        assert_eq!(tax_cents.cents(), 0, "fee in a tax-free region: {ev:?}");
                    } else if is_npc(*seller) && tax_cents.cents() == 0 {
                        fee_free_from_traders += 1; // must be a buyback, checked below
                    } else {
                        assert!(tax_cents.cents() >= 1, "fee below 1 cent: {ev:?}");
                    }
                    assert!(total - tax_cents.cents() >= 1, "seller kept less than 1 cent: {ev:?}");
                    trades += 1;
                    if is_npc(*buyer) {
                        // The trader pays from nothing and keeps the items.
                        deposited += total;
                        *granted.entry(item.to_string()).or_default() -= i64::from(*qty);
                        npc_buys += 1;
                    }
                    if is_npc(*seller) {
                        // The trader's items appear; what it keeps after the fee disappears.
                        deposited -= total - tax_cents.cents();
                        *granted.entry(item.to_string()).or_default() += i64::from(*qty);
                        npc_sales += 1;
                    }
                }
            }
            // In taxed regions the only fee-free trader sales are buybacks (wolfwood
            // is tax-free, but its trader stocks nothing and buybacks there have no fee either).
            assert!(fee_free_from_traders <= buybacks_now, "seed {seed} tick {}", w.tick);
            buybacks += buybacks_now;
            let money: i64 = w.entities.values().map(|e| e.wallet.cents()).sum::<i64>()
                + w.regions.values().map(|n| n.treasury.cents()).sum::<i64>();
            assert_eq!(money, deposited, "seed {seed} tick {}", w.tick);
            assert!(w.entities.values().all(|e| e.wallet >= Money::ZERO));
            let mut items: BTreeMap<String, i64> = BTreeMap::new();
            for e in w.entities.values() {
                assert!(e.items.values().all(|q| *q >= 1), "zero counts are never stored");
                for (i, q) in &e.items {
                    *items.entry(i.to_string()).or_default() += i64::from(*q);
                }
            }
            for l in w.listings.values() {
                assert!(l.qty >= 1);
                *items.entry(l.item.to_string()).or_default() += i64::from(l.qty);
            }
            granted.retain(|_, q| *q != 0);
            assert_eq!(items, granted, "seed {seed} tick {}", w.tick);
        }
    }
    assert!(
        trades > 100 && npc_buys > 20 && npc_sales > 20 && buybacks > 5,
        "script too weak: {trades} trades, {npc_buys} to traders, {npc_sales} by traders, {buybacks} buybacks"
    );
}

#[test]
fn taxed_sales_pay_at_least_one_cent_and_untaxed_sales_nothing() {
    // 1 unit at 10 cents in millbrook (5%): 10 * 0.05 = 0.5 rounds to 1.
    // 1 unit at 2 cents in millbrook: 0.1 rounds to 0, raised to the 1-cent minimum.
    // 1 unit at 1 cent in wolfwood (0%): no fee, the seller keeps the cent.
    let mut w = world();
    w.step(&[
        spawn(1, "millbrook"),
        spawn(2, "millbrook"),
        spawn(3, "wolfwood"),
        spawn(4, "wolfwood"),
        grant(1, "healing_herb", 2),
        grant(3, "healing_herb", 1),
        deposit(2, 100),
        deposit(4, 100),
        list(1, "millbrook", "healing_herb", 1, 10),
        list(1, "millbrook", "healing_herb", 1, 2),
        list(3, "wolfwood", "healing_herb", 1, 1),
        buy(2, 1, 1),
        buy(2, 2, 1),
        buy(4, 3, 1),
    ]);
    let fees: Vec<(String, i64, i64)> = w
        .events()
        .iter()
        .map(|ev| match &ev.event {
            WorldEvent::Trade { region, unit_cents, tax_cents, .. } => (region.to_string(), unit_cents.cents(), tax_cents.cents()),
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    assert_eq!(fees, [("millbrook".into(), 10, 1), ("millbrook".into(), 2, 1), ("wolfwood".into(), 1, 0)]);
    assert_eq!(wallet(&w, 1), cents(9 + 1));
    assert_eq!(wallet(&w, 3), cents(1));
    assert_eq!((treasury(&w, "millbrook"), treasury(&w, "wolfwood")), (cents(2), Money::ZERO));
}

#[test]
fn fee_formula_examples() {
    let rate = |raw: i64| Fixed::from_raw(raw);
    // (total cents, rate raw, expected fee cents)
    let cases = [
        (130, 500, 7),      // 6.5 -> 7 (the sample events.txt trade)
        (65, 500, 3),       // 3.25 -> 3
        (10, 500, 1),       // 0.5 -> 1
        (2, 500, 1),        // 0.1 -> 0 -> minimum 1
        (850, 200, 17),     // 17 exactly
        (850, 0, 0),        // rate 0 -> no fee at all
        (1, 0, 0),          // rate 0 -> no fee at all
        (1, 500, 1),        // 0.05 -> 0 -> minimum 1: the whole 1-cent total
        (1000, 10_000, 1000), // rate 1 takes everything
    ];
    for (total, raw, want) in cases {
        assert_eq!(fee(cents(total), rate(raw)), Some(cents(want)), "fee({total}, {raw})");
    }
}

#[test]
fn min_unit_price_examples() {
    let rate = |raw: i64| Fixed::from_raw(raw);
    // Sample regions: 2 cents where there is a tax (2 - fee 1 = 1 cent kept),
    // 1 cent in tax-free wolfwood.
    for (region, min) in [("ashford", 2), ("millbrook", 2), ("wolfwood", 1)] {
        assert_eq!(world().min_price(&r(region)), Some(cents(min)), "{region}");
    }
    assert_eq!(world().min_price(&r("nowhere")), None);
    // (rate raw, expected minimum cents)
    let cases = [
        (0, Some(1)),      // no fee: 1 cent keeps 1 cent
        (1, Some(2)),      // the smallest rate above 0 already has the 1-cent minimum fee
        (500, Some(2)),
        (7_499, Some(2)),  // fee(2) = round(1.4998) = 1
        (7_500, Some(3)),  // fee(2) = round(1.5) = 2, fee(3) = round(2.25) = 2
        (9_000, Some(6)),  // fee(5) = round(4.5) = 5 keeps 0; fee(6) = round(5.4) = 5 keeps 1
        (9_999, Some(5_001)), // fee(5000) = round(4999.5) = 5000; fee(5001) = round(5000.4999) = 5000
        (10_000, None),    // a 100% tax leaves nothing at any price
    ];
    for (raw, want) in cases {
        let got = min_unit_price(rate(raw));
        assert_eq!(got, want.map(cents), "rate {raw}");
    }
}

/// `min_unit_price` against a linear scan, for every rate 0..=1 in 1/10 000
/// steps; and the claim in the `market` docs that a price allowed for one unit
/// leaves the seller at least 1 cent for every quantity.
#[test]
fn min_unit_price_matches_a_linear_scan_and_holds_for_every_quantity() {
    let keeps = |u: i64, raw: i64| {
        // Independent: plain integers; no fee at rate 0, else at least 1 cent.
        let fee = if raw == 0 { 0 } else { ((u * raw + SCALE / 2) / SCALE).max(1) };
        u - fee >= 1
    };
    for raw in 0..SCALE {
        let scan = (1..).find(|u| keeps(*u, raw)).unwrap();
        assert_eq!(min_unit_price(Fixed::from_raw(raw)), Some(cents(scan)), "rate {raw}");
        // Every price from the minimum up, every quantity: the seller keeps >= 1 cent.
        if raw % 37 == 0 || raw > SCALE - 40 {
            for u in scan..scan + 40 {
                for q in 1..=60 {
                    let total = u * q;
                    let fee = fee(cents(total), Fixed::from_raw(raw)).unwrap().cents();
                    assert!(total - fee >= 1, "rate {raw} unit {u} qty {q}: total {total} fee {fee}");
                }
            }
        }
    }
    assert_eq!(min_unit_price(Fixed::ONE), None);
}

#[test]
fn with_in_region_access_travellers_can_trade_in_their_origin_region() {
    let rules = MarketRules { access: MarketAccess::InRegion, ..MarketRules::default() };
    let mut w = world_with_market(&rules);
    assert_eq!(w.market_access, MarketAccess::InRegion);
    w.step(&[
        spawn(1, "millbrook"),
        spawn(2, "millbrook"),
        grant(1, "wolf_pelt", 6),
        deposit(2, 1000),
        list(1, "millbrook", "wolf_pelt", 2, 65),
        travel(1, "wolfwood"),
        travel(2, "wolfwood"),
    ]);
    // Both are on the road (arriving at tick 4) and still count as in millbrook.
    assert!(w.entities[&e(1)].journey.is_some() && w.entities[&e(2)].journey.is_some());
    for a in [list(1, "millbrook", "wolf_pelt", 1, 70), buy(2, 1, 1), cancel(1, 1), sell(1, "millbrook", "wolf_pelt", 1)] {
        assert_eq!(w.apply(&a), Ok(()), "{a:?}");
    }
    // Not yet in wolfwood.
    let before = w.clone();
    assert_eq!(w.apply(&list(1, "wolfwood", "wolf_pelt", 1, 70)), Err(Rejection::WrongRegion));
    assert_eq!(w.apply(&sell(1, "wolfwood", "wolf_pelt", 1)), Err(Rejection::WrongRegion));
    assert_eq!(w, before);
    // The same actions under the default rules are refused while travelling.
    let mut d = world();
    d.step(&[spawn(1, "millbrook"), grant(1, "wolf_pelt", 6), travel(1, "wolfwood")]);
    let before = d.clone();
    assert_eq!(d.apply(&list(1, "millbrook", "wolf_pelt", 1, 70)), Err(Rejection::NotIdle));
    assert_eq!(d.apply(&sell(1, "millbrook", "wolf_pelt", 1)), Err(Rejection::NotIdle));
    assert_eq!(d, before);
}

#[test]
fn market_rules_are_validated() {
    let data = sample_data();
    let bad = |market: MarketRules| {
        WorldState::from_data_with(7, &data, &WorldRules { market, ..WorldRules::default() }).unwrap_err()
    };
    let over = Fixed::from_raw(10_001);
    assert_eq!(
        bad(MarketRules { npc_buy_rate: over, ..MarketRules::default() }),
        SetupError::NpcRateOutOfRange { region: None, rate: over }
    );
    assert_eq!(
        bad(MarketRules { npc_buy_rate: -Fixed::from_raw(1), ..MarketRules::default() }),
        SetupError::NpcRateOutOfRange { region: None, rate: -Fixed::from_raw(1) }
    );
    assert_eq!(
        bad(MarketRules { npc_buy_rates: BTreeMap::from([(r("millbrook"), over)]), ..MarketRules::default() }),
        SetupError::NpcRateOutOfRange { region: Some(r("millbrook")), rate: over }
    );
    assert_eq!(
        bad(MarketRules { npc_buy_rates: BTreeMap::from([(r("nowhere"), Fixed::ONE)]), ..MarketRules::default() }),
        SetupError::UnknownRegion(r("nowhere"))
    );
    // Bounds are inclusive; per-region rates replace the default only there.
    let rules = MarketRules {
        npc_buy_rate: Fixed::ONE,
        npc_buy_rates: BTreeMap::from([(r("wolfwood"), Fixed::ZERO), (r("millbrook"), Fixed::from_raw(7_000))]),
        ..MarketRules::default()
    };
    let w = world_with_market(&rules);
    let rates: Vec<Fixed> = w.regions.values().map(|n| n.npc_buy_rate).collect();
    assert_eq!(rates, [Fixed::ONE, Fixed::from_raw(7_000), Fixed::ZERO]);
    let default = WorldState::from_data_with(7, &data, &WorldRules::default()).unwrap();
    assert_eq!(default, <WorldState as Sim>::new(7, &WorldSetup::sample()), "default rules = Sim::new");
    assert_eq!(WorldState::from_data(7, &data), default);
}
