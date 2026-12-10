//! Shared test helpers: small catalogs and the sample data set.

use game_contracts::dataset::DataSet;
use game_contracts::{Item, ItemId, ItemKind};
use game_core::Money;
use game_items::Catalog;
use std::path::PathBuf;

pub fn id(s: &str) -> ItemId {
    ItemId::new(s).unwrap()
}

pub fn item(name: &str, stack_max: u32, weight_g: u32) -> Item {
    Item {
        id: id(name),
        name: name.to_string(),
        kind: ItemKind::Material,
        stack_max,
        weight_g,
        value_cents: Money::from_cents(0),
        attack_bonus: 0,
        defense_bonus: 0,
        heal_hp: 0,
    }
}

pub fn catalog(items: &[Item]) -> Catalog {
    items.iter().map(|i| (i.id.clone(), i.clone())).collect()
}

pub fn sample() -> DataSet {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/sample");
    DataSet::load_dir(&dir).unwrap_or_else(|e| panic!("sample data: {e:?}"))
}
