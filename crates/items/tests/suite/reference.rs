//! Independent check: `add`/`remove` against naive unit-by-unit versions over
//! many small random inventories.

use crate::common::{catalog, id, item};
use game_contracts::ItemId;
use game_core::Rng;
use game_items::{Catalog, InvError, Inventory, Stack};

/// Unit by unit: each unit goes to the first slot holding a non-full stack of
/// the item, else to the first empty slot. Then the weight is summed slot by slot.
fn ref_add(cat: &Catalog, inv: &Inventory, item: &ItemId, qty: u32) -> Result<Inventory, InvError> {
    if qty == 0 {
        return Err(InvError::ZeroQty);
    }
    let def = cat
        .get(item)
        .ok_or_else(|| InvError::UnknownItem(item.clone()))?;
    let mut slots = inv.slots().to_vec();
    for placed in 0..qty {
        let partial = slots
            .iter()
            .position(|s| matches!(s, Some(s) if s.item == *item && s.qty < def.stack_max));
        if let Some(i) = partial {
            slots[i].as_mut().unwrap().qty += 1;
        } else if let Some(i) = slots.iter().position(|s| s.is_none()) {
            slots[i] = Some(Stack {
                item: item.clone(),
                qty: 1,
            });
        } else {
            // Recount the free room independently of the placement loop.
            let mut room = u64::from(placed);
            let mut probe = slots.clone();
            loop {
                let p = probe
                    .iter()
                    .position(|s| matches!(s, Some(s) if s.item == *item && s.qty < def.stack_max));
                match p.or_else(|| probe.iter().position(|s| s.is_none())) {
                    Some(i) => {
                        let s = probe[i].get_or_insert(Stack {
                            item: item.clone(),
                            qty: 0,
                        });
                        s.qty += 1;
                        room += 1;
                    }
                    None => break,
                }
            }
            return Err(InvError::NoRoom {
                item: item.clone(),
                qty,
                room,
            });
        }
    }
    let mut need_g = 0u64;
    for s in slots.iter().flatten() {
        for _ in 0..s.qty {
            need_g += u64::from(cat[&s.item].weight_g);
        }
    }
    if need_g > u64::from(inv.carry_g()) {
        return Err(InvError::TooHeavy {
            need_g,
            carry_g: inv.carry_g(),
        });
    }
    Ok(Inventory::from_slots(slots, inv.carry_g()))
}

/// Unit by unit: each unit comes from the last slot holding the item.
fn ref_remove(inv: &Inventory, item: &ItemId, qty: u32) -> Result<Inventory, InvError> {
    if qty == 0 {
        return Err(InvError::ZeroQty);
    }
    let mut slots = inv.slots().to_vec();
    for taken in 0..qty {
        let Some(i) = slots
            .iter()
            .rposition(|s| matches!(s, Some(s) if s.item == *item))
        else {
            return Err(InvError::NotEnough {
                item: item.clone(),
                qty,
                have: u64::from(taken),
            });
        };
        let s = slots[i].as_mut().unwrap();
        s.qty -= 1;
        if s.qty == 0 {
            slots[i] = None;
        }
    }
    Ok(Inventory::from_slots(slots, inv.carry_g()))
}

const NAMES: [&str; 4] = ["a", "b", "c", "unknown"];

fn random_case(r: &mut Rng) -> (Catalog, Inventory) {
    let cat = catalog(&[
        item("a", 1 + r.below(4) as u32, r.below(4) as u32),
        item("b", 1 + r.below(4) as u32, r.below(4) as u32),
        item("c", 1 + r.below(2) as u32, r.below(3) as u32),
    ]);
    let n = r.below(7) as usize;
    let slots = (0..n)
        .map(|_| {
            let k = r.below(4) as usize;
            (k < 3).then(|| {
                let max = cat[&id(NAMES[k])].stack_max;
                Stack {
                    item: id(NAMES[k]),
                    qty: 1 + r.below(u64::from(max)) as u32,
                }
            })
        })
        .collect();
    (cat, Inventory::from_slots(slots, r.below(40) as u32))
}

#[test]
fn add_matches_unit_by_unit_reference() {
    let mut r = Rng::from_state(2024);
    let (mut ok, mut no_room, mut heavy) = (0, 0, 0);
    for _ in 0..20_000 {
        let (cat, inv) = random_case(&mut r);
        let what = id(NAMES[r.below(4) as usize]);
        let qty = r.below(7) as u32;
        let want = ref_add(&cat, &inv, &what, qty);
        let mut got = inv.clone();
        let res = got.add(&cat, &what, qty);
        match want {
            Ok(w) => {
                assert_eq!(res, Ok(()), "{inv:?} + {qty} {what}");
                assert_eq!(got, w, "{inv:?} + {qty} {what}");
                ok += 1;
            }
            Err(e) => {
                assert_eq!(res, Err(e.clone()), "{inv:?} + {qty} {what}");
                assert_eq!(got, inv, "failed add must not change the inventory");
                match e {
                    InvError::NoRoom { .. } => no_room += 1,
                    InvError::TooHeavy { .. } => heavy += 1,
                    _ => {}
                }
            }
        }
    }
    // The generator really exercises every outcome.
    assert!(
        ok > 2_000 && no_room > 2_000 && heavy > 500,
        "ok {ok} no_room {no_room} heavy {heavy}"
    );
}

#[test]
fn remove_matches_unit_by_unit_reference() {
    let mut r = Rng::from_state(77);
    let (mut ok, mut short) = (0, 0);
    for _ in 0..20_000 {
        let (_, inv) = random_case(&mut r);
        let what = id(NAMES[r.below(4) as usize]);
        let qty = r.below(5) as u32;
        let mut got = inv.clone();
        let res = got.remove(&what, qty);
        match ref_remove(&inv, &what, qty) {
            Ok(w) => {
                assert_eq!(res, Ok(()));
                assert_eq!(got, w, "{inv:?} - {qty} {what}");
                ok += 1;
            }
            Err(InvError::NotEnough { item, qty, .. }) => {
                let have = inv.count(&item);
                assert_eq!(res, Err(InvError::NotEnough { item, qty, have }));
                assert_eq!(got, inv);
                short += 1;
            }
            Err(e) => assert_eq!(res, Err(e)),
        }
    }
    assert!(ok > 2_000 && short > 2_000, "ok {ok} short {short}");
}

#[test]
fn random_add_remove_sequences_keep_invariants() {
    let mut r = Rng::from_state(5);
    for _ in 0..500 {
        let (cat, _) = random_case(&mut r);
        let mut inv = Inventory::new(1 + r.below(5) as usize, 10 + r.below(60) as u32);
        for _ in 0..40 {
            let what = id(NAMES[r.below(3) as usize]);
            let qty = 1 + r.below(6) as u32;
            let before = inv.count(&what);
            if r.below(2) == 0 {
                let ok = inv.add(&cat, &what, qty).is_ok();
                assert_eq!(
                    inv.count(&what),
                    if ok { before + u64::from(qty) } else { before }
                );
            } else {
                let ok = inv.remove(&what, qty).is_ok();
                assert_eq!(
                    inv.count(&what),
                    if ok { before - u64::from(qty) } else { before }
                );
            }
            inv.validate(&cat).unwrap();
        }
    }
}
