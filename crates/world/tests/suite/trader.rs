//! NPC trader behaviour on the sample map, case by case.
//! Sample values: wolf_pelt 60, healing_herb 15, iron_sword 750 (cents).
//! Default NPC rate 60%; tax ashford 0.02, millbrook 0.05, wolfwood 0.
//! NPC floors (prices.txt floor_cents): ashford health_potion 90, iron_ingot 50,
//! iron_ore 10; millbrook health_potion 80, iron_ingot 60, iron_sword 500,
//! leather_armor 350, wolf_pelt 40; wolfwood none.

use crate::common::{
    buy, buy_back, buy_npc, cents, deposit, e, grant, it, list, r, sell, spawn, travel, world, world_with_market,
};
use game_contracts::EntityId;
use game_core::{Fixed, Money};
use game_world::trader::{NPC_ID_BASE, is_npc};
use game_world::{Buyback, MarketRules, Rejection, WorldAction, WorldEvent, WorldState};
use std::collections::BTreeMap;

fn held(w: &WorldState, n: u64, item: &str) -> u32 {
    w.entities[&e(n)].items.get(&it(item)).copied().unwrap_or(0)
}

fn wallet(w: &WorldState, n: u64) -> Money {
    w.entities[&e(n)].wallet
}

#[test]
fn offers_are_a_share_of_the_reference_value_but_never_below_the_floor() {
    let w = world();
    // max(round(value * 0.6), floor); no floor where prices.txt has no entry.
    let cases = [
        ("millbrook", "healing_herb", 9),   // 15 * 0.6 = 9, no floor
        ("ashford", "iron_sword", 450),     // 750 * 0.6 = 450, no floor in ashford
        ("wolfwood", "health_potion", 72),  // 120 * 0.6 = 72, wolfwood has no prices
        ("ashford", "leather_armor", 324),  // 540 * 0.6 = 324, no floor in ashford
        ("ashford", "iron_ore", 15),        // 25 * 0.6 = 15 >= floor 10
        ("ashford", "iron_ingot", 54),      // 90 * 0.6 = 54 >= floor 50
        ("millbrook", "wolf_pelt", 40),     // 60 * 0.6 = 36 < floor 40
        ("millbrook", "iron_sword", 500),   // 750 * 0.6 = 450 < floor 500
        ("millbrook", "iron_ingot", 60),    // 90 * 0.6 = 54 < floor 60
        ("millbrook", "health_potion", 80), // 120 * 0.6 = 72 < floor 80
        ("ashford", "health_potion", 90),   // 120 * 0.6 = 72 < floor 90
        ("millbrook", "leather_armor", 350), // 540 * 0.6 = 324 < floor 350
    ];
    for (region, item, want) in cases {
        assert_eq!(w.npc_offer(&r(region), &it(item)), Some(cents(want)), "{region} {item}");
    }
    assert_eq!(w.npc_offer(&r("nowhere"), &it("wolf_pelt")), None);
    assert_eq!(w.npc_offer(&r("ashford"), &it("unobtainium")), None);
    // Per-region rates: 50% default, 70% in millbrook, 0 (no trader) in wolfwood.
    let rules = MarketRules {
        npc_buy_rate: Fixed::from_raw(5_000),
        npc_buy_rates: BTreeMap::from([(r("millbrook"), Fixed::from_raw(7_000)), (r("wolfwood"), Fixed::ZERO)]),
        ..MarketRules::default()
    };
    let w = world_with_market(&rules);
    assert_eq!(w.npc_offer(&r("millbrook"), &it("wolf_pelt")), Some(cents(42))); // 42 >= floor 40
    assert_eq!(w.npc_offer(&r("millbrook"), &it("iron_sword")), Some(cents(525))); // 525 >= floor 500
    assert_eq!(w.npc_offer(&r("ashford"), &it("wolf_pelt")), Some(cents(30))); // no floor
    assert_eq!(w.npc_offer(&r("ashford"), &it("iron_ore")), Some(cents(13))); // 12.5 -> 13 >= 10
    assert_eq!(w.npc_offer(&r("ashford"), &it("health_potion")), Some(cents(90))); // 60 < floor 90
    assert_eq!(w.npc_offer(&r("wolfwood"), &it("wolf_pelt")), Some(Money::ZERO)); // no trader
    // A rate of 0 means no trader even where there is a floor.
    let rules = MarketRules { npc_buy_rates: BTreeMap::from([(r("millbrook"), Fixed::ZERO)]), ..MarketRules::default() };
    assert_eq!(world_with_market(&rules).npc_offer(&r("millbrook"), &it("wolf_pelt")), Some(Money::ZERO));
}

#[test]
fn selling_to_the_trader_pays_the_offer_minus_the_fee() {
    let mut w = world();
    w.step(&[spawn(1, "millbrook"), grant(1, "wolf_pelt", 5)]);
    w.step(&[sell(1, "millbrook", "wolf_pelt", 2)]);
    // Offer max(36, floor 40) = 40; total 80; fee 80 * 0.05 = 4; seller keeps 76.
    assert_eq!(wallet(&w, 1), cents(76));
    assert_eq!(held(&w, 1, "wolf_pelt"), 3);
    assert_eq!(w.regions[&r("millbrook")].treasury, cents(4));
    let trader = w.regions[&r("millbrook")].trader;
    assert_eq!(trader, EntityId(NPC_ID_BASE + 1));
    assert!(is_npc(trader));
    assert_eq!(w.events().len(), 1);
    assert_eq!(w.events()[0].tick, 2);
    assert_eq!(
        w.events()[0].event,
        WorldEvent::Trade {
            region: r("millbrook"),
            seller: e(1),
            buyer: trader,
            item: it("wolf_pelt"),
            qty: 2,
            unit_cents: cents(40),
            tax_cents: cents(4),
        }
    );
}

#[test]
fn the_fee_rules_apply_to_trader_sales() {
    let mut w = world();
    w.step(&[spawn(1, "wolfwood"), spawn(2, "ashford"), grant(1, "healing_herb", 1), grant(2, "healing_herb", 1)]);
    w.step(&[sell(1, "wolfwood", "healing_herb", 1), sell(2, "ashford", "healing_herb", 1)]);
    // Offer 9 (no floors); wolfwood 0% -> no fee; ashford 9 * 0.02 = 0.18 -> 0 -> minimum 1.
    assert_eq!((wallet(&w, 1), wallet(&w, 2)), (cents(9), cents(8)));
    assert_eq!(w.regions[&r("wolfwood")].treasury, Money::ZERO);
    assert_eq!(w.regions[&r("ashford")].treasury, cents(1));
}

#[test]
fn the_trader_ignores_auction_house_prices() {
    let mut w = world();
    w.step(&[
        spawn(1, "millbrook"),
        spawn(2, "millbrook"),
        spawn(3, "millbrook"),
        grant(1, "wolf_pelt", 5),
        grant(3, "wolf_pelt", 1),
        deposit(2, 10_000),
        list(1, "millbrook", "wolf_pelt", 5, 500),
        buy(2, 1, 5),
    ]);
    let before = wallet(&w, 3);
    w.step(&[sell(3, "millbrook", "wolf_pelt", 1)]);
    // Still 40 (max(60% of 60, floor 40)), not based on the 500 the pelts just sold for.
    let last = &w.events().last().unwrap().event;
    assert!(matches!(last, WorldEvent::Trade { unit_cents, .. } if *unit_cents == cents(40)), "{last:?}");
    assert_eq!(wallet(&w, 3), before + cents(40 - 2)); // 40 * 0.05 = 2
}

#[test]
fn the_trader_creates_money_and_removes_items() {
    let mut w = world();
    w.step(&[spawn(1, "ashford"), grant(1, "iron_sword", 1)]);
    w.step(&[sell(1, "ashford", "iron_sword", 1)]);
    // 450, fee 9: 441 appears in the wallet, the sword is gone from the world.
    assert_eq!(wallet(&w, 1), cents(441));
    assert!(w.entities[&e(1)].items.is_empty());
    assert!(w.listings.is_empty());
}

#[test]
fn invalid_trader_sales_are_rejected_and_change_nothing() {
    let rules = MarketRules {
        // wolfwood has no trader (rate 0); ashford's pays 2%.
        npc_buy_rates: BTreeMap::from([(r("wolfwood"), Fixed::ZERO), (r("ashford"), Fixed::from_raw(200))]),
        ..MarketRules::default()
    };
    let mut w = world_with_market(&rules);
    w.step(&[
        spawn(1, "millbrook"),
        spawn(2, "wolfwood"),
        spawn(3, "ashford"),
        spawn(4, "millbrook"),
        grant(1, "wolf_pelt", 3),
        grant(2, "wolf_pelt", 3),
        grant(3, "iron_ore", 3),
        grant(3, "healing_herb", 3),
        grant(4, "wolf_pelt", 3),
        travel(4, "ashford"),
    ]);
    let cases: Vec<(WorldAction, Rejection)> = vec![
        (sell(9, "millbrook", "wolf_pelt", 1), Rejection::UnknownEntity),
        (sell(4, "millbrook", "wolf_pelt", 1), Rejection::NotIdle),
        (sell(1, "ashford", "wolf_pelt", 1), Rejection::WrongRegion),
        (sell(1, "nowhere", "wolf_pelt", 1), Rejection::WrongRegion),
        (sell(1, "millbrook", "wolf_pelt", 0), Rejection::ZeroQty),
        (sell(1, "millbrook", "wolf_pelt", 4), Rejection::NotEnoughItems),
        (sell(1, "millbrook", "iron_sword", 1), Rejection::NotEnoughItems),
        (sell(1, "millbrook", "unobtainium", 1), Rejection::NotEnoughItems),
        (sell(2, "wolfwood", "wolf_pelt", 1), Rejection::BelowMinPrice), // no trader: offer 0 < minimum 1
        (sell(3, "ashford", "healing_herb", 1), Rejection::BelowMinPrice), // 15 * 0.02 = 0.3 -> 0 < minimum 2
    ];
    for (a, why) in &cases {
        let before = w.clone();
        assert_eq!(w.apply(a), Err(*why), "{a:?}");
        assert_eq!(w, before, "{a:?} changed state");
    }
    assert_eq!(w.apply(&sell(1, "millbrook", "wolf_pelt", 3)), Ok(()));
    // The floor rescues a low rate: iron_ore at 2% is 25 * 0.02 = 0.5 -> 1, floor 10.
    assert_eq!(w.apply(&sell(3, "ashford", "iron_ore", 1)), Ok(()));
    let last = &w.events().last().unwrap().event;
    assert!(matches!(last, WorldEvent::Trade { unit_cents, tax_cents, .. }
        if *unit_cents == cents(10) && *tax_cents == cents(1)), "{last:?}");
}

#[test]
fn trader_ids_are_reserved() {
    let mut w = world();
    let before = w.clone();
    for id in [NPC_ID_BASE, NPC_ID_BASE + 1, u64::MAX] {
        assert_eq!(w.apply(&spawn(id, "ashford")), Err(Rejection::ReservedEntity), "{id}");
        assert_eq!(w, before);
    }
    assert!(!is_npc(EntityId(NPC_ID_BASE - 1)));
    assert!(is_npc(EntityId(NPC_ID_BASE)));
    // A trader is not an entity: it can't act.
    assert_eq!(w.apply(&deposit(NPC_ID_BASE, 100)), Err(Rejection::UnknownEntity));
}

// ---------------------------------------------------------------------------
// Selling (BuyFromTrader) and buying back (BuyBack).
// Stock (prices.txt items of kind material or consumable, at base_cents):
//   ashford   health_potion 150, iron_ingot 85, iron_ore 20
//   millbrook health_potion 120, iron_ingot 100, wolf_pelt 70
//   wolfwood  nothing (no prices.txt record)
// ---------------------------------------------------------------------------

fn stock(w: &WorldState, region: &str) -> Vec<(String, i64)> {
    w.regions[&r(region)].npc_stock.iter().map(|(i, p)| (i.to_string(), p.cents())).collect()
}

#[test]
fn traders_stock_the_basic_materials_and_potions_of_their_price_list() {
    let w = world();
    let s = |v: &[(&str, i64)]| -> Vec<(String, i64)> { v.iter().map(|(i, c)| (i.to_string(), *c)).collect() };
    assert_eq!(stock(&w, "ashford"), s(&[("health_potion", 150), ("iron_ingot", 85), ("iron_ore", 20)]));
    assert_eq!(stock(&w, "millbrook"), s(&[("health_potion", 120), ("iron_ingot", 100), ("wolf_pelt", 70)]));
    assert_eq!(stock(&w, "wolfwood"), s(&[]));
    // Weapons and armor on millbrook's price list are not sold.
    assert_eq!(w.npc_price(&r("millbrook"), &it("iron_sword")), None);
    assert_eq!(w.npc_price(&r("millbrook"), &it("leather_armor")), None);
    assert_eq!(w.npc_price(&r("millbrook"), &it("health_potion")), Some(cents(120)));
    assert_eq!(w.npc_price(&r("nowhere"), &it("health_potion")), None);
}

#[test]
fn buying_from_a_trader_pays_its_price_and_the_trader_pays_the_fee() {
    let mut w = world();
    w.step(&[spawn(1, "millbrook"), spawn(2, "ashford"), deposit(1, 1_000), deposit(2, 1_000)]);
    w.step(&[buy_npc(1, "millbrook", "health_potion", 2), buy_npc(2, "ashford", "iron_ore", 3)]);
    // millbrook: 2 x 120 = 240; the trader's fee 240 x 0.05 = 12 goes to the treasury.
    assert_eq!((wallet(&w, 1), held(&w, 1, "health_potion")), (cents(760), 2));
    assert_eq!(w.regions[&r("millbrook")].treasury, cents(12));
    // ashford: 3 x 20 = 60; fee 60 x 0.02 = 1.2 -> 1.
    assert_eq!((wallet(&w, 2), held(&w, 2, "iron_ore")), (cents(940), 3));
    assert_eq!(w.regions[&r("ashford")].treasury, cents(1));
    let trades: Vec<WorldEvent> = w.events().iter().map(|e| e.event.clone()).collect();
    assert_eq!(
        trades[0],
        WorldEvent::Trade {
            region: r("millbrook"),
            seller: EntityId(NPC_ID_BASE + 1),
            buyer: e(1),
            item: it("health_potion"),
            qty: 2,
            unit_cents: cents(120),
            tax_cents: cents(12),
        }
    );
    assert!(matches!(&trades[1], WorldEvent::Trade { seller, unit_cents, tax_cents, .. }
        if *seller == EntityId(NPC_ID_BASE) && *unit_cents == cents(20) && *tax_cents == cents(1)));
}

#[test]
fn invalid_purchases_from_traders_are_rejected_and_change_nothing() {
    let mut w = world();
    w.step(&[
        spawn(1, "millbrook"),
        spawn(2, "wolfwood"),
        spawn(4, "millbrook"),
        deposit(1, 240),
        deposit(2, 1_000),
        deposit(4, 1_000),
        travel(4, "ashford"),
    ]);
    let cases: Vec<(WorldAction, Rejection)> = vec![
        (buy_npc(9, "millbrook", "health_potion", 1), Rejection::UnknownEntity),
        (buy_npc(4, "millbrook", "health_potion", 1), Rejection::NotIdle),
        (buy_npc(1, "ashford", "health_potion", 1), Rejection::WrongRegion),
        (buy_npc(1, "millbrook", "health_potion", 0), Rejection::ZeroQty),
        (buy_npc(1, "millbrook", "iron_sword", 1), Rejection::NotForSale),
        (buy_npc(1, "millbrook", "healing_herb", 1), Rejection::NotForSale),
        (buy_npc(1, "millbrook", "unobtainium", 1), Rejection::NotForSale),
        (buy_npc(2, "wolfwood", "health_potion", 1), Rejection::NotForSale),
        (buy_npc(1, "millbrook", "health_potion", 3), Rejection::InsufficientFunds), // 360 > 240
        (buy_npc(1, "millbrook", "health_potion", u32::MAX), Rejection::InsufficientFunds),
    ];
    for (a, why) in &cases {
        let before = w.clone();
        assert_eq!(w.apply(a), Err(*why), "{a:?}");
        assert_eq!(w, before, "{a:?} changed state");
    }
    // Exactly the whole wallet is fine.
    assert_eq!(w.apply(&buy_npc(1, "millbrook", "health_potion", 2)), Ok(()));
    assert_eq!(wallet(&w, 1), Money::ZERO);
    // A count that would overflow.
    w.entities.get_mut(&e(1)).unwrap().wallet = cents(1_000);
    w.entities.get_mut(&e(1)).unwrap().items.insert(it("health_potion"), u32::MAX);
    let before = w.clone();
    assert_eq!(w.apply(&buy_npc(1, "millbrook", "health_potion", 1)), Err(Rejection::Overflow));
    assert_eq!(w, before);
}

#[test]
fn traders_never_resell_what_they_bought() {
    let mut w = world();
    w.step(&[spawn(1, "millbrook"), spawn(2, "millbrook"), grant(1, "iron_sword", 1), deposit(2, 10_000)]);
    w.step(&[sell(1, "millbrook", "iron_sword", 1)]);
    // The sword is not in the stock; only its seller could buy it back.
    assert_eq!(w.apply(&buy_npc(2, "millbrook", "iron_sword", 1)), Err(Rejection::NotForSale));
    assert_eq!(w.apply(&buy_back(2, 1, 1)), Err(Rejection::NotSeller));
    assert_eq!(w.npc_price(&r("millbrook"), &it("iron_sword")), None);
}

#[test]
fn the_seller_can_buy_back_at_the_price_the_trader_paid() {
    let mut w = world();
    w.step(&[spawn(1, "millbrook"), grant(1, "wolf_pelt", 3), deposit(1, 100)]);
    w.step(&[sell(1, "millbrook", "wolf_pelt", 3)]); // tick 2
    // 3 x 40 = 120, fee 120 x 0.05 = 6: the player gets 114 (100 + 114 = 214).
    assert_eq!(wallet(&w, 1), cents(214));
    let b = Buyback { player: e(1), region: r("millbrook"), item: it("wolf_pelt"), qty: 3, unit_cents: cents(40), expires: 2 + 1440 };
    assert_eq!(w.buybacks, BTreeMap::from([(1, b.clone())]));
    assert_eq!(w.buybacks_of(e(1)).collect::<Vec<_>>(), [(1, &b)]);
    assert_eq!(w.buybacks_of(e(2)).count(), 0);
    assert_eq!(w.next_buyback, 2);
    // Buy back 2 at 40 each, no fee: pays 80; the treasury keeps only the sale's 6.
    w.step(&[buy_back(1, 1, 2)]);
    assert_eq!((wallet(&w, 1), held(&w, 1, "wolf_pelt")), (cents(134), 2));
    assert_eq!(w.regions[&r("millbrook")].treasury, cents(6));
    assert_eq!(w.buybacks[&1].qty, 1);
    assert_eq!(
        w.events()[0].event,
        WorldEvent::Trade {
            region: r("millbrook"),
            seller: EntityId(NPC_ID_BASE + 1),
            buyer: e(1),
            item: it("wolf_pelt"),
            qty: 2,
            unit_cents: cents(40),
            tax_cents: Money::ZERO,
        }
    );
    // The last one: the buyback is gone.
    w.step(&[buy_back(1, 1, 1)]);
    assert!(w.buybacks.is_empty());
    assert_eq!(w.apply(&buy_back(1, 1, 1)), Err(Rejection::UnknownBuyback));
    // All 3 pelts back, and the round trip cost exactly the fee: 100 - 6 = 94.
    assert_eq!((wallet(&w, 1), held(&w, 1, "wolf_pelt")), (cents(94), 3));
    assert_eq!(w.regions[&r("millbrook")].treasury, cents(6));
}

#[test]
fn buybacks_expire_after_the_window() {
    let rules = MarketRules { buyback_ticks: 10, ..MarketRules::default() };
    let mut w = world_with_market(&rules);
    w.step(&[spawn(1, "millbrook"), grant(1, "wolf_pelt", 5), deposit(1, 1_000)]);
    w.step(&[sell(1, "millbrook", "wolf_pelt", 5)]); // tick 2: window ticks 2..=11
    assert_eq!(w.buybacks[&1].expires, 12);
    for _ in 3..=10 {
        w.step(&[]);
    }
    w.step(&[buy_back(1, 1, 1)]); // tick 11: the last tick inside the window
    assert_eq!(held(&w, 1, "wolf_pelt"), 1);
    // A state whose clock reached `expires` without the step (as apply() allows) refuses too.
    let mut late = w.clone();
    late.tick = 12;
    assert_eq!(late.apply(&buy_back(1, 1, 1)), Err(Rejection::UnknownBuyback));
    w.step(&[buy_back(1, 1, 1)]); // tick 12: removed at the start of the tick
    assert!(w.buybacks.is_empty());
    assert_eq!(held(&w, 1, "wolf_pelt"), 1);
    // A window of 0 means no buybacks at all.
    let mut none = world_with_market(&MarketRules { buyback_ticks: 0, ..MarketRules::default() });
    none.step(&[spawn(1, "millbrook"), grant(1, "wolf_pelt", 1)]);
    none.step(&[sell(1, "millbrook", "wolf_pelt", 1)]);
    assert!(none.buybacks.is_empty());
    assert_eq!(none.next_buyback, 1);
}

#[test]
fn invalid_buybacks_are_rejected_and_change_nothing() {
    let mut w = world();
    w.step(&[
        spawn(1, "millbrook"),
        spawn(2, "millbrook"),
        grant(1, "wolf_pelt", 4),
        grant(2, "wolf_pelt", 1),
        sell(1, "millbrook", "wolf_pelt", 3), // buyback 1: 3 at 40 (1 gets 114)
        sell(2, "millbrook", "wolf_pelt", 1), // buyback 2: 1 at 40 (2 gets 38)
    ]);
    assert_eq!((wallet(&w, 1), wallet(&w, 2)), (cents(114), cents(38)));
    let cases: Vec<(WorldAction, Rejection)> = vec![
        (buy_back(9, 1, 1), Rejection::UnknownEntity),
        (buy_back(1, 99, 1), Rejection::UnknownBuyback),
        (buy_back(1, 2, 1), Rejection::NotSeller),
        (buy_back(2, 1, 1), Rejection::NotSeller),
        (buy_back(1, 1, 0), Rejection::ZeroQty),
        (buy_back(1, 1, 4), Rejection::ExceedsListed),
        (buy_back(2, 2, 1), Rejection::InsufficientFunds), // 40 > 38
    ];
    for (a, why) in &cases {
        let before = w.clone();
        assert_eq!(w.apply(a), Err(*why), "{a:?}");
        assert_eq!(w, before, "{a:?} changed state");
    }
    // Away from that trader: travelling (NotIdle), then in wolfwood (WrongRegion).
    w.step(&[travel(1, "wolfwood")]);
    let before = w.clone();
    assert_eq!(w.apply(&buy_back(1, 1, 1)), Err(Rejection::NotIdle));
    assert_eq!(w, before);
    for _ in 0..3 {
        w.step(&[]);
    }
    assert_eq!(w.entities[&e(1)].region, r("wolfwood"));
    let before = w.clone();
    assert_eq!(w.apply(&buy_back(1, 1, 1)), Err(Rejection::WrongRegion));
    assert_eq!(w, before);
    // Back in millbrook, with a count that would overflow.
    w.step(&[travel(1, "millbrook")]);
    for _ in 0..3 {
        w.step(&[]);
    }
    w.entities.get_mut(&e(1)).unwrap().items.insert(it("wolf_pelt"), u32::MAX);
    let before = w.clone();
    assert_eq!(w.apply(&buy_back(1, 1, 1)), Err(Rejection::Overflow));
    assert_eq!(w, before);
}

/// With a high buy rate the offer could exceed the trader's own price; it is
/// capped there, so buying from a trader and selling back never gains money.
#[test]
fn traders_never_pay_more_than_they_charge() {
    let rules = MarketRules { npc_buy_rate: Fixed::ONE, buyback_ticks: 0, ..MarketRules::default() };
    let mut w = world_with_market(&rules);
    // ashford: iron_ingot value 90 x 1.0 = 90, but the trader sells it for 85.
    assert_eq!(w.npc_offer(&r("ashford"), &it("iron_ingot")), Some(cents(85)));
    // millbrook sells iron_ingot at 100, above 90: no cap needed.
    assert_eq!(w.npc_offer(&r("millbrook"), &it("iron_ingot")), Some(cents(90)));
    // Not stocked: no cap (iron_sword 750 x 1.0; floor 500 in millbrook).
    assert_eq!(w.npc_offer(&r("millbrook"), &it("iron_sword")), Some(cents(750)));
    w.step(&[spawn(1, "ashford"), deposit(1, 1_000)]);
    for _ in 0..5 {
        w.step(&[buy_npc(1, "ashford", "iron_ingot", 1), sell(1, "ashford", "iron_ingot", 1)]);
    }
    // Each loop: pay 85, get 85 - fee(85 x 0.02 = 1.7 -> 2) = 83: loses 2 each time.
    assert_eq!(wallet(&w, 1), cents(1_000 - 5 * 2));
}

/// Whenever a trader buys (rate above 0), it pays at least the item's floor:
/// every region, every catalog item with a floor, every rate from 0.0001 to 1 in
/// steps of 0.0097 plus both ends; and the price in the actual trade too.
#[test]
fn the_trader_never_buys_below_the_floor_at_any_rate() {
    let data = game_world::sim::sample_data();
    let mut checked = 0;
    let mut rates: Vec<i64> = (1..=10_000).step_by(97).collect();
    rates.extend([1, 10_000]);
    for raw in rates {
        let rules = MarketRules { npc_buy_rate: Fixed::from_raw(raw), ..MarketRules::default() };
        let w = world_with_market(&rules);
        for (region, prices) in &data.prices.records {
            for p in &prices.prices {
                let offer = w.npc_offer(region, &p.item).unwrap();
                assert!(offer >= p.floor_cents, "rate {raw}: {region} {} offers {offer:?} < floor {:?}", p.item, p.floor_cents);
                checked += 1;
            }
        }
    }
    assert!(checked > 800);
    // The trade itself pays the floor: millbrook wolf_pelt at 10% is 60 x 0.1 = 6, floor 40.
    let rules = MarketRules { npc_buy_rate: Fixed::from_raw(1_000), ..MarketRules::default() };
    let mut w = world_with_market(&rules);
    w.step(&[spawn(1, "millbrook"), grant(1, "wolf_pelt", 1)]);
    w.step(&[sell(1, "millbrook", "wolf_pelt", 1)]);
    let last = &w.events().last().unwrap().event;
    assert!(matches!(last, WorldEvent::Trade { unit_cents, .. } if *unit_cents == cents(40)), "{last:?}");
}
