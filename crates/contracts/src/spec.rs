//! Field specs for every contract file: key order, value format, count, units.
//!
//! This table is the single source for parsing order, writing order, the
//! reference tables in `docs/contracts.md` (checked by a test) and the contract
//! fingerprint (pinned per version by a test).

use crate::CONTRACTS_VERSION;
use game_core::hash::Fnv64;

#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Count {
    /// Exactly once.
    One,
    /// Zero or more times, consecutive.
    Many,
    /// One or more times, consecutive.
    AtLeastOne,
}

impl Count {
    pub fn label(self) -> &'static str {
        match self {
            Count::One => "1",
            Count::Many => "0+",
            Count::AtLeastOne => "1+",
        }
    }
    pub fn required(self) -> bool {
        !matches!(self, Count::Many)
    }
    pub fn repeats(self) -> bool {
        !matches!(self, Count::One)
    }
}

#[derive(Copy, Clone, Debug)]
pub struct FieldSpec {
    pub key: &'static str,
    /// Value format, e.g. `u32 >= 1` or `<item_id> <qty>`.
    pub value: &'static str,
    pub count: Count,
    /// Meaning and unit.
    pub doc: &'static str,
}

/// A block file: `[id]` headers followed by `key = value` lines.
#[derive(Copy, Clone, Debug)]
pub struct RecordSpec {
    /// Kind named in the file header, e.g. `items`.
    pub kind: &'static str,
    pub file: &'static str,
    pub id_doc: &'static str,
    pub doc: &'static str,
    pub fields: &'static [FieldSpec],
}

/// One event kind in `events.txt`: `<tick> <kind> key=value ...`, keys in this order.
#[derive(Copy, Clone, Debug)]
pub struct EventSpec {
    pub kind: &'static str,
    pub doc: &'static str,
    pub fields: &'static [FieldSpec],
}

const fn f(key: &'static str, value: &'static str, count: Count, doc: &'static str) -> FieldSpec {
    FieldSpec { key, value, count, doc }
}
use Count::{AtLeastOne, Many, One};

pub const STATS_FIELDS_DOC: &str = "max_hp, attack, defense, speed, crit_chance";

pub const CHARACTERS: RecordSpec = RecordSpec {
    kind: "characters",
    file: "characters.txt",
    id_doc: "character archetype id",
    doc: "Playable character archetypes: starting stats for a new character.",
    fields: &[
        f("name", "text", One, "display name"),
        f("max_hp", "u32 >= 1", One, "maximum hit points (points)"),
        f("attack", "u32", One, "attack (points)"),
        f("defense", "u32", One, "defense (points)"),
        f("speed", "u32 >= 1", One, "turn order, higher acts first (points)"),
        f("crit_chance", "fixed 0..=1", One, "critical hit chance per attack (fraction)"),
        f("carry_g", "u32", One, "carry capacity (grams)"),
        f("start_cents", "cents >= 0", One, "starting money (cents)"),
    ],
};

pub const ITEMS: RecordSpec = RecordSpec {
    kind: "items",
    file: "items.txt",
    id_doc: "item id",
    doc: "Everything that can sit in an inventory.",
    fields: &[
        f("name", "text", One, "display name"),
        f("kind", "weapon|armor|consumable|material|tool", One, "item category"),
        f("stack_max", "u32 >= 1", One, "most units per inventory slot (count)"),
        f("weight_g", "u32", One, "weight of one unit (grams)"),
        f("value_cents", "cents >= 0", One, "reference value of one unit, not a market price (cents)"),
        f("attack_bonus", "i32", One, "attack while equipped (points)"),
        f("defense_bonus", "i32", One, "defense while equipped (points)"),
        f("heal_hp", "u32", One, "hit points restored when consumed; 0 unless consumable (points)"),
    ],
};

pub const ENEMIES: RecordSpec = RecordSpec {
    kind: "enemies",
    file: "enemies.txt",
    id_doc: "enemy type id",
    doc: "Enemy types.",
    fields: &[
        f("name", "text", One, "display name"),
        f("level", "u32 >= 1", One, "level"),
        f("max_hp", "u32 >= 1", One, "maximum hit points (points)"),
        f("attack", "u32", One, "attack (points)"),
        f("defense", "u32", One, "defense (points)"),
        f("speed", "u32 >= 1", One, "turn order, higher acts first (points)"),
        f("crit_chance", "fixed 0..=1", One, "critical hit chance per attack (fraction)"),
        f("xp", "u32", One, "experience granted when defeated (points)"),
        f("drops", "drop_table_id", One, "drop table rolled when defeated"),
    ],
};

pub const DROPS: RecordSpec = RecordSpec {
    kind: "drops",
    file: "drops.txt",
    id_doc: "drop table id",
    doc: "Drop tables. Each of `rolls` rolls picks one entry or nothing, by weight. Entry order matters.",
    fields: &[
        f("rolls", "u32 >= 1", One, "independent rolls (count)"),
        f("nothing_weight", "u32", One, "relative weight of dropping nothing on a roll"),
        f(
            "entry",
            "<item_id> <weight >= 1> <min_qty >= 1> <max_qty >= min_qty>",
            AtLeastOne,
            "item, relative weight, quantity range (count); no item twice",
        ),
    ],
};

pub const RECIPES: RecordSpec = RecordSpec {
    kind: "recipes",
    file: "recipes.txt",
    id_doc: "recipe id",
    doc: "Crafting recipes.",
    fields: &[
        f("output", "<item_id> <qty >= 1>", One, "what one craft produces (count)"),
        f("ticks", "u32 >= 1", One, "time for one craft (ticks)"),
        f(
            "input",
            "<item_id> <qty >= 1>",
            AtLeastOne,
            "consumed per craft (count); no item twice; never the output item",
        ),
    ],
};

pub const REGIONS: RecordSpec = RecordSpec {
    kind: "regions",
    file: "regions.txt",
    id_doc: "region id",
    doc: "Places on the map. Links are two-way: both regions list each other with the same travel time.",
    fields: &[
        f("name", "text", One, "display name"),
        f("tax_rate", "fixed 0..=1", One, "tax on each trade's value, paid by the seller (fraction)"),
        f("danger", "u32 0..=10", One, "danger level"),
        f("link", "<region_id> <travel_ticks >= 1>", Many, "travel link (ticks); no region twice, not itself"),
        f("spawn", "<enemy_id> <weight >= 1>", Many, "enemy that can appear, relative weight; no enemy twice"),
    ],
};

pub const PRICES: RecordSpec = RecordSpec {
    kind: "prices",
    file: "prices.txt",
    id_doc: "region id (must exist in regions.txt)",
    doc: "NPC price bands per region. Players set market prices; these bound NPC traders.",
    fields: &[f(
        "price",
        "<item_id> <base_cents> <floor_cents> <ceiling_cents>",
        AtLeastOne,
        "price band for one unit (cents); 0 <= floor <= base <= ceiling; no item twice",
    )],
};

/// All block-file specs, in load order (each file only references earlier ones,
/// except regions, which reference each other).
pub const RECORD_SPECS: [&RecordSpec; 7] = [&ITEMS, &DROPS, &ENEMIES, &CHARACTERS, &RECIPES, &REGIONS, &PRICES];

pub const EVENTS_FILE: &str = "events.txt";
pub const EVENTS_KIND: &str = "events";

pub const EVENT_SPECS: [EventSpec; 6] = [
    EventSpec {
        kind: "moved",
        doc: "an entity finished travelling between linked regions",
        fields: &[
            f("entity", "entity_id", One, "who moved"),
            f("from", "region_id", One, "origin"),
            f("to", "region_id", One, "destination (linked to origin)"),
        ],
    },
    EventSpec {
        kind: "damage",
        doc: "damage dealt after defense",
        fields: &[
            f("attacker", "entity_id", One, "who hit"),
            f("target", "entity_id", One, "who was hit"),
            f("amount", "u32", One, "hit points lost (points)"),
            f("crit", "true|false", One, "critical hit"),
        ],
    },
    EventSpec {
        kind: "defeated",
        doc: "an entity reached 0 hit points",
        fields: &[f("entity", "entity_id", One, "who fell"), f("by", "entity_id", One, "who dealt the last hit")],
    },
    EventSpec {
        kind: "item_dropped",
        doc: "items dropped into a region",
        fields: &[
            f("region", "region_id", One, "where"),
            f("source", "entity_id", One, "who dropped them (e.g. a defeated enemy)"),
            f("item", "item_id", One, "what"),
            f("qty", "u32 >= 1", One, "how many (count)"),
        ],
    },
    EventSpec {
        kind: "item_crafted",
        doc: "a craft finished",
        fields: &[
            f("crafter", "entity_id", One, "who crafted"),
            f("recipe", "recipe_id", One, "recipe used"),
            f("qty", "u32 >= 1", One, "output items created (count)"),
        ],
    },
    EventSpec {
        kind: "trade",
        doc: "a completed trade; buyer pays unit_cents * qty, seller receives that minus tax_cents",
        fields: &[
            f("region", "region_id", One, "market region"),
            f("seller", "entity_id", One, "seller"),
            f("buyer", "entity_id", One, "buyer (not the seller)"),
            f("item", "item_id", One, "item traded"),
            f("qty", "u32 >= 1", One, "units (count)"),
            f("unit_cents", "cents >= 0", One, "price per unit (cents)"),
            f("tax_cents", "cents 0..=unit_cents*qty", One, "tax paid by the seller (cents)"),
        ],
    },
];

fn hash_fields(h: &mut Fnv64, fields: &[FieldSpec]) {
    for fs in fields {
        for s in [fs.key, fs.value, fs.count.label(), fs.doc] {
            h.write(s.as_bytes());
            h.write(&[0]);
        }
    }
    h.write(&[1]);
}

/// FNV-1a 64 over every spec (kinds, files, keys, value formats, counts, docs).
/// A test pins this per [`CONTRACTS_VERSION`]: change any contract and the test
/// fails until the version is bumped and the new fingerprint pinned.
pub fn fingerprint() -> u64 {
    let mut h = Fnv64::new();
    h.write(&CONTRACTS_VERSION.to_le_bytes());
    for spec in RECORD_SPECS {
        for s in [spec.kind, spec.file, spec.id_doc, spec.doc] {
            h.write(s.as_bytes());
            h.write(&[0]);
        }
        hash_fields(&mut h, spec.fields);
    }
    h.write(EVENTS_FILE.as_bytes());
    for ev in &EVENT_SPECS {
        h.write(ev.kind.as_bytes());
        h.write(&[0]);
        h.write(ev.doc.as_bytes());
        h.write(&[0]);
        hash_fields(&mut h, ev.fields);
    }
    h.finish()
}
