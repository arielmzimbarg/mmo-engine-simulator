//! Conversion between [`Record`]s and the typed contracts, with validation.

use crate::error::ContractError;
use crate::format::{Field, Known, Record, Val};
use crate::ids::*;
use crate::spec::{self, RecordSpec};
use crate::types::*;
use std::collections::BTreeSet;

/// A typed record stored in a block file.
pub trait Contract: Sized {
    type Id: Ord + Clone + std::fmt::Display;
    const SPEC: &'static RecordSpec;
    fn id(&self) -> &Self::Id;
    /// Build and validate from a structurally valid record. `known` holds every id
    /// defined in the data set, for reference checks.
    fn from_record(file: &str, rec: &Record, known: &Known) -> Result<Self, ContractError>;
    /// Fields in spec order, as canonical text.
    fn to_fields(&self) -> Vec<(&'static str, String)>;
}

fn one<'a>(file: &'a str, rec: &'a Record, key: &'a str) -> Val<'a> {
    Val::of(file, rec.one(key))
}

fn id_of<T>(file: &str, rec: &Record, new: fn(&str) -> Result<T, String>) -> Result<T, ContractError> {
    new(&rec.id).map_err(|m| ContractError::new(file, rec.line, m))
}

/// Reject a repeated id among the given fields' first parts.
fn no_duplicates<'a>(file: &str, what: &str, items: impl Iterator<Item = (&'a str, &'a Field)>) -> Result<(), ContractError> {
    let mut seen = BTreeSet::new();
    for (id, f) in items {
        if !seen.insert(id) {
            return Err(ContractError::new(file, f.line, format!("{}: {what} `{id}` listed twice", f.key)));
        }
    }
    Ok(())
}

fn first_part(f: &Field) -> &str {
    f.value.split(' ').next().unwrap_or("")
}

fn stats(file: &str, rec: &Record) -> Result<StatBlock, ContractError> {
    Ok(StatBlock {
        max_hp: one(file, rec, "max_hp").u32_in(1, u32::MAX)?,
        attack: one(file, rec, "attack").u32()?,
        defense: one(file, rec, "defense").u32()?,
        speed: one(file, rec, "speed").u32_in(1, u32::MAX)?,
        crit_chance: one(file, rec, "crit_chance").fraction()?,
    })
}

fn stats_fields(s: &StatBlock) -> [(&'static str, String); 5] {
    [
        ("max_hp", s.max_hp.to_string()),
        ("attack", s.attack.to_string()),
        ("defense", s.defense.to_string()),
        ("speed", s.speed.to_string()),
        ("crit_chance", s.crit_chance.to_string()),
    ]
}

impl Contract for Character {
    type Id = CharacterId;
    const SPEC: &'static RecordSpec = &spec::CHARACTERS;
    fn id(&self) -> &CharacterId {
        &self.id
    }
    fn from_record(file: &str, rec: &Record, _known: &Known) -> Result<Self, ContractError> {
        Ok(Character {
            id: id_of(file, rec, CharacterId::new)?,
            name: one(file, rec, "name").text()?,
            stats: stats(file, rec)?,
            carry_g: one(file, rec, "carry_g").u32()?,
            start_cents: one(file, rec, "start_cents").cents()?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        let mut v = vec![("name", self.name.clone())];
        v.extend(stats_fields(&self.stats));
        v.push(("carry_g", self.carry_g.to_string()));
        v.push(("start_cents", self.start_cents.cents().to_string()));
        v
    }
}

pub const ITEM_KINDS: [(ItemKind, &str); 5] = [
    (ItemKind::Weapon, "weapon"),
    (ItemKind::Armor, "armor"),
    (ItemKind::Consumable, "consumable"),
    (ItemKind::Material, "material"),
    (ItemKind::Tool, "tool"),
];

impl ItemKind {
    pub fn as_str(self) -> &'static str {
        ITEM_KINDS.iter().find(|(k, _)| *k == self).map(|(_, s)| *s).expect("all kinds listed")
    }
}

impl Contract for Item {
    type Id = ItemId;
    const SPEC: &'static RecordSpec = &spec::ITEMS;
    fn id(&self) -> &ItemId {
        &self.id
    }
    fn from_record(file: &str, rec: &Record, _known: &Known) -> Result<Self, ContractError> {
        let kv = one(file, rec, "kind");
        let kind = ITEM_KINDS
            .iter()
            .find(|(_, s)| *s == kv.text)
            .map(|(k, _)| *k)
            .ok_or_else(|| kv.err(format!("`{}` is not one of weapon|armor|consumable|material|tool", kv.text)))?;
        let heal = one(file, rec, "heal_hp");
        let heal_hp = heal.u32()?;
        if heal_hp > 0 && kind != ItemKind::Consumable {
            return Err(heal.err("only consumables can heal"));
        }
        Ok(Item {
            id: id_of(file, rec, ItemId::new)?,
            name: one(file, rec, "name").text()?,
            kind,
            stack_max: one(file, rec, "stack_max").u32_in(1, u32::MAX)?,
            weight_g: one(file, rec, "weight_g").u32()?,
            value_cents: one(file, rec, "value_cents").cents()?,
            attack_bonus: one(file, rec, "attack_bonus").i32()?,
            defense_bonus: one(file, rec, "defense_bonus").i32()?,
            heal_hp,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        vec![
            ("name", self.name.clone()),
            ("kind", self.kind.as_str().to_string()),
            ("stack_max", self.stack_max.to_string()),
            ("weight_g", self.weight_g.to_string()),
            ("value_cents", self.value_cents.cents().to_string()),
            ("attack_bonus", self.attack_bonus.to_string()),
            ("defense_bonus", self.defense_bonus.to_string()),
            ("heal_hp", self.heal_hp.to_string()),
        ]
    }
}

impl Contract for Enemy {
    type Id = EnemyId;
    const SPEC: &'static RecordSpec = &spec::ENEMIES;
    fn id(&self) -> &EnemyId {
        &self.id
    }
    fn from_record(file: &str, rec: &Record, known: &Known) -> Result<Self, ContractError> {
        Ok(Enemy {
            id: id_of(file, rec, EnemyId::new)?,
            name: one(file, rec, "name").text()?,
            level: one(file, rec, "level").u32_in(1, u32::MAX)?,
            stats: stats(file, rec)?,
            xp: one(file, rec, "xp").u32()?,
            drops: one(file, rec, "drops").reference(DropTableId::new, &known.drops, "drop table")?,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        let mut v = vec![("name", self.name.clone()), ("level", self.level.to_string())];
        v.extend(stats_fields(&self.stats));
        v.push(("xp", self.xp.to_string()));
        v.push(("drops", self.drops.to_string()));
        v
    }
}

impl Contract for DropTable {
    type Id = DropTableId;
    const SPEC: &'static RecordSpec = &spec::DROPS;
    fn id(&self) -> &DropTableId {
        &self.id
    }
    fn from_record(file: &str, rec: &Record, known: &Known) -> Result<Self, ContractError> {
        let mut entries = Vec::new();
        for f in rec.many("entry") {
            let p = Val::of(file, f).parts(&["item", "weight", "min_qty", "max_qty"])?;
            let min_qty = p[2].u32_in(1, u32::MAX)?;
            entries.push(DropEntry {
                item: p[0].reference(ItemId::new, &known.items, "item")?,
                weight: p[1].u32_in(1, u32::MAX)?,
                min_qty,
                max_qty: p[3].u32_in(min_qty, u32::MAX)?,
            });
        }
        no_duplicates(file, "item", rec.many("entry").map(|f| (first_part(f), f)))?;
        Ok(DropTable {
            id: id_of(file, rec, DropTableId::new)?,
            rolls: one(file, rec, "rolls").u32_in(1, u32::MAX)?,
            nothing_weight: one(file, rec, "nothing_weight").u32()?,
            entries,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        let mut v = vec![("rolls", self.rolls.to_string()), ("nothing_weight", self.nothing_weight.to_string())];
        for e in &self.entries {
            v.push(("entry", format!("{} {} {} {}", e.item, e.weight, e.min_qty, e.max_qty)));
        }
        v
    }
}

fn ingredient(file: &str, f: &Field, known: &Known) -> Result<Ingredient, ContractError> {
    let p = Val::of(file, f).parts(&["item", "qty"])?;
    Ok(Ingredient { item: p[0].reference(ItemId::new, &known.items, "item")?, qty: p[1].u32_in(1, u32::MAX)? })
}

impl Contract for Recipe {
    type Id = RecipeId;
    const SPEC: &'static RecordSpec = &spec::RECIPES;
    fn id(&self) -> &RecipeId {
        &self.id
    }
    fn from_record(file: &str, rec: &Record, known: &Known) -> Result<Self, ContractError> {
        let output = ingredient(file, rec.one("output"), known)?;
        let mut inputs = Vec::new();
        for f in rec.many("input") {
            let i = ingredient(file, f, known)?;
            if i.item == output.item {
                return Err(ContractError::new(file, f.line, format!("input: `{}` is also the output", i.item)));
            }
            inputs.push(i);
        }
        no_duplicates(file, "item", rec.many("input").map(|f| (first_part(f), f)))?;
        Ok(Recipe {
            id: id_of(file, rec, RecipeId::new)?,
            output,
            ticks: one(file, rec, "ticks").u32_in(1, u32::MAX)?,
            inputs,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        let mut v = vec![
            ("output", format!("{} {}", self.output.item, self.output.qty)),
            ("ticks", self.ticks.to_string()),
        ];
        for i in &self.inputs {
            v.push(("input", format!("{} {}", i.item, i.qty)));
        }
        v
    }
}

impl Contract for Region {
    type Id = RegionId;
    const SPEC: &'static RecordSpec = &spec::REGIONS;
    fn id(&self) -> &RegionId {
        &self.id
    }
    fn from_record(file: &str, rec: &Record, known: &Known) -> Result<Self, ContractError> {
        let mut links = Vec::new();
        for f in rec.many("link") {
            let p = Val::of(file, f).parts(&["region", "travel_ticks"])?;
            let to = p[0].reference(RegionId::new, &known.regions, "region")?;
            if to.as_str() == rec.id {
                return Err(p[0].err("a region cannot link to itself"));
            }
            links.push(RegionLink { to, travel_ticks: p[1].u32_in(1, u32::MAX)? });
        }
        no_duplicates(file, "region", rec.many("link").map(|f| (first_part(f), f)))?;
        let mut spawns = Vec::new();
        for f in rec.many("spawn") {
            let p = Val::of(file, f).parts(&["enemy", "weight"])?;
            spawns.push(Spawn {
                enemy: p[0].reference(EnemyId::new, &known.enemies, "enemy")?,
                weight: p[1].u32_in(1, u32::MAX)?,
            });
        }
        no_duplicates(file, "enemy", rec.many("spawn").map(|f| (first_part(f), f)))?;
        Ok(Region {
            id: id_of(file, rec, RegionId::new)?,
            name: one(file, rec, "name").text()?,
            tax_rate: one(file, rec, "tax_rate").fraction()?,
            danger: one(file, rec, "danger").u32_in(0, 10)?,
            links,
            spawns,
        })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        let mut v = vec![
            ("name", self.name.clone()),
            ("tax_rate", self.tax_rate.to_string()),
            ("danger", self.danger.to_string()),
        ];
        for l in &self.links {
            v.push(("link", format!("{} {}", l.to, l.travel_ticks)));
        }
        for s in &self.spawns {
            v.push(("spawn", format!("{} {}", s.enemy, s.weight)));
        }
        v
    }
}

impl Contract for RegionPrices {
    type Id = RegionId;
    const SPEC: &'static RecordSpec = &spec::PRICES;
    fn id(&self) -> &RegionId {
        &self.region
    }
    fn from_record(file: &str, rec: &Record, known: &Known) -> Result<Self, ContractError> {
        let region = id_of(file, rec, RegionId::new)?;
        if !known.regions.contains(&rec.id) {
            return Err(ContractError::new(file, rec.line, format!("unknown region `{}`", rec.id)));
        }
        let mut prices = Vec::new();
        for f in rec.many("price") {
            let p = Val::of(file, f).parts(&["item", "base_cents", "floor_cents", "ceiling_cents"])?;
            let (base, floor, ceiling) = (p[1].cents()?, p[2].cents()?, p[3].cents()?);
            if !(floor <= base && base <= ceiling) {
                return Err(Val::of(file, f).err(format!(
                    "need floor <= base <= ceiling, got floor {} base {} ceiling {}",
                    floor.cents(),
                    base.cents(),
                    ceiling.cents()
                )));
            }
            prices.push(PriceEntry {
                item: p[0].reference(ItemId::new, &known.items, "item")?,
                base_cents: base,
                floor_cents: floor,
                ceiling_cents: ceiling,
            });
        }
        no_duplicates(file, "item", rec.many("price").map(|f| (first_part(f), f)))?;
        Ok(RegionPrices { region, prices })
    }
    fn to_fields(&self) -> Vec<(&'static str, String)> {
        self.prices
            .iter()
            .map(|p| {
                let s = format!("{} {} {} {}", p.item, p.base_cents.cents(), p.floor_cents.cents(), p.ceiling_cents.cents());
                ("price", s)
            })
            .collect()
    }
}
