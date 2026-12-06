//! Inventory: fill/remove order, all-or-nothing, errors, encoding.

use crate::common::{catalog, id, item, sample};
use game_core::canon::{from_bytes, to_bytes};
use game_items::{InvError, Inventory, Stack};

fn st(name: &str, qty: u32) -> Option<Stack> {
    Some(Stack {
        item: id(name),
        qty,
    })
}

#[test]
fn add_tops_up_existing_stacks_in_slot_order_then_empty_slots() {
    let cat = catalog(&[item("ore", 5, 1), item("herb", 9, 1)]);
    let mut inv = Inventory::from_slots(
        vec![None, st("ore", 4), st("herb", 1), st("ore", 2), None, None],
        1000,
    );
    inv.add(&cat, &id("ore"), 10).unwrap();
    // 1 into slot 1, 3 into slot 3, then 5 into slot 0 and 1 into slot 4.
    assert_eq!(
        inv.slots(),
        &[
            st("ore", 5),
            st("ore", 5),
            st("herb", 1),
            st("ore", 5),
            st("ore", 1),
            None
        ]
    );
    assert_eq!(inv.count(&id("ore")), 16);
    inv.validate(&cat).unwrap();
}

#[test]
fn add_never_exceeds_stack_max() {
    let cat = catalog(&[item("ore", 3, 1)]);
    let mut inv = Inventory::new(3, 1000);
    inv.add(&cat, &id("ore"), 7).unwrap();
    assert_eq!(inv.slots(), &[st("ore", 3), st("ore", 3), st("ore", 1)]);
    assert!(matches!(
        inv.add(&cat, &id("ore"), 3),
        Err(InvError::NoRoom { room: 2, .. })
    ));
}

#[test]
fn add_is_all_or_nothing_on_slots() {
    let cat = catalog(&[item("ore", 5, 1), item("herb", 9, 1)]);
    let mut inv = Inventory::from_slots(vec![st("ore", 3), st("herb", 9), None], 1000);
    let before = inv.clone();
    let e = inv.add(&cat, &id("ore"), 8).unwrap_err();
    assert_eq!(
        e,
        InvError::NoRoom {
            item: id("ore"),
            qty: 8,
            room: 7
        }
    );
    assert_eq!(inv, before);
    inv.add(&cat, &id("ore"), 7).unwrap();
    assert_eq!(inv.slots(), &[st("ore", 5), st("herb", 9), st("ore", 5)]);
}

#[test]
fn add_is_all_or_nothing_on_weight() {
    let cat = catalog(&[item("ore", 50, 300)]);
    let mut inv = Inventory::new(4, 1000);
    inv.add(&cat, &id("ore"), 3).unwrap();
    assert_eq!(inv.total_weight_g(&cat), 900);
    let before = inv.clone();
    assert_eq!(
        inv.add(&cat, &id("ore"), 1),
        Err(InvError::TooHeavy {
            need_g: 1200,
            carry_g: 1000
        })
    );
    assert_eq!(inv, before);
    // Exactly at the limit is allowed.
    let cat = catalog(&[item("ore", 50, 250)]);
    let mut inv = Inventory::new(1, 1000);
    inv.add(&cat, &id("ore"), 4).unwrap();
    assert_eq!(inv.total_weight_g(&cat), 1000);
}

#[test]
fn slot_room_is_checked_before_weight() {
    let cat = catalog(&[item("ore", 1, 1000)]);
    let mut inv = Inventory::new(1, 10);
    assert!(matches!(
        inv.add(&cat, &id("ore"), 2),
        Err(InvError::NoRoom { .. })
    ));
}

#[test]
fn zero_and_unknown_are_errors() {
    let cat = catalog(&[item("ore", 5, 1)]);
    let mut inv = Inventory::new(2, 100);
    assert_eq!(inv.add(&cat, &id("ore"), 0), Err(InvError::ZeroQty));
    assert_eq!(
        inv.add(&cat, &id("gold"), 1),
        Err(InvError::UnknownItem(id("gold")))
    );
    assert_eq!(inv.remove(&id("ore"), 0), Err(InvError::ZeroQty));
    assert_eq!(inv, Inventory::new(2, 100));
}

#[test]
fn remove_takes_from_the_highest_slot_first() {
    let mut inv = Inventory::from_slots(
        vec![st("ore", 5), st("herb", 2), st("ore", 5), st("ore", 2)],
        1000,
    );
    inv.remove(&id("ore"), 4).unwrap();
    assert_eq!(
        inv.slots(),
        &[st("ore", 5), st("herb", 2), st("ore", 3), None]
    );
    inv.remove(&id("ore"), 3).unwrap();
    assert_eq!(inv.slots(), &[st("ore", 5), st("herb", 2), None, None]);
}

#[test]
fn remove_is_all_or_nothing() {
    let mut inv = Inventory::from_slots(vec![st("ore", 5), st("ore", 2)], 1000);
    let before = inv.clone();
    assert_eq!(
        inv.remove(&id("ore"), 8),
        Err(InvError::NotEnough {
            item: id("ore"),
            qty: 8,
            have: 7
        })
    );
    assert_eq!(
        inv.remove(&id("herb"), 1),
        Err(InvError::NotEnough {
            item: id("herb"),
            qty: 1,
            have: 0
        })
    );
    assert_eq!(inv, before);
    inv.remove(&id("ore"), 7).unwrap();
    assert_eq!(inv, Inventory::new(2, 1000));
}

#[test]
fn validate_rejects_broken_inventories() {
    let cat = catalog(&[item("ore", 5, 10)]);
    assert!(
        Inventory::from_slots(vec![st("ore", 6)], 1000)
            .validate(&cat)
            .is_err()
    );
    assert!(
        Inventory::from_slots(vec![st("ore", 0)], 1000)
            .validate(&cat)
            .is_err()
    );
    assert!(
        Inventory::from_slots(vec![st("gold", 1)], 1000)
            .validate(&cat)
            .is_err()
    );
    assert!(
        Inventory::from_slots(vec![st("ore", 5)], 49)
            .validate(&cat)
            .is_err()
    );
    assert!(
        Inventory::from_slots(vec![st("ore", 5)], 50)
            .validate(&cat)
            .is_ok()
    );
}

#[test]
fn canonical_encoding_round_trips() {
    let inv = Inventory::from_slots(vec![st("ore", 5), None, st("herb", 2)], 12_000);
    let bytes = to_bytes(&inv);
    assert_eq!(from_bytes::<Inventory>(&bytes).unwrap(), inv);
    assert_eq!(
        game_core::canon::schema_of::<Inventory>(),
        "Inventory{slots:Vec<Option<Stack{item:ItemId;qty:u32;}>>;carry_g:u32;}"
    );
}

#[test]
fn sample_character_carries_sample_items() {
    let data = sample();
    let cat = &data.items.records;
    let ch = data
        .characters
        .records
        .values()
        .next()
        .expect("a sample character");
    let mut inv = Inventory::new(8, ch.carry_g);
    for it in cat.values() {
        // Add as many as fit by weight, but at most one stack.
        let by_weight = if it.weight_g == 0 {
            it.stack_max
        } else {
            ((u64::from(ch.carry_g) - inv.total_weight_g(cat)) / u64::from(it.weight_g)) as u32
        };
        let n = by_weight.min(it.stack_max);
        if n > 0 {
            inv.add(cat, &it.id, n).unwrap();
        }
    }
    inv.validate(cat).unwrap();
    assert!(inv.total_weight_g(cat) <= u64::from(ch.carry_g));
}
