//! Identifiers.
//!
//! Content ids (items, enemies, ...) are slugs: 1..=32 characters, first `a-z`,
//! the rest `a-z`, `0-9` or `_`. Example: `iron_sword`. Each kind has its own
//! type so an item id can't be passed where a region id is expected.
//!
//! Runtime entities (a specific character or enemy instance in a running game)
//! use [`EntityId`], a `u64` assigned by the simulation.

use game_core::canon::{Canon, DecodeError, Reader};
use game_core::text::{Text, TextError, TextReader};
use std::fmt;

/// Longest allowed slug.
pub const MAX_ID_LEN: usize = 32;

/// Check slug rules; the error explains which rule failed.
pub fn validate_slug(s: &str) -> Result<(), String> {
    let mut chars = s.chars();
    match chars.next() {
        None => return Err("id is empty".into()),
        Some(c) if !c.is_ascii_lowercase() => {
            return Err(format!("id `{s}` must start with a lowercase letter a-z"));
        }
        _ => {}
    }
    if s.len() > MAX_ID_LEN {
        return Err(format!("id `{s}` is longer than {MAX_ID_LEN} characters"));
    }
    if let Some(c) = chars.find(|c| !(c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '_')) {
        return Err(format!("id `{s}` contains `{c}`; only a-z, 0-9 and _ are allowed"));
    }
    Ok(())
}

macro_rules! define_id {
    ($(#[$m:meta])* $name:ident) => {
        $(#[$m])*
        #[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
        pub struct $name(String);

        impl $name {
            pub fn new(s: &str) -> Result<Self, String> {
                validate_slug(s)?;
                Ok($name(s.to_string()))
            }
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl Canon for $name {
            fn encode(&self, out: &mut Vec<u8>) {
                self.0.encode(out)
            }
            fn decode(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
                let at = r.pos();
                let s = String::decode(r)?;
                $name::new(&s).map_err(|what| DecodeError { at, what })
            }
            fn schema(out: &mut String) {
                out.push_str(stringify!($name));
            }
        }

        /// Text: the bare slug, e.g. `iron_sword`.
        impl Text for $name {
            fn write_text(&self, out: &mut String) {
                out.push_str(&self.0)
            }
            fn read_text(r: &mut TextReader<'_>) -> Result<Self, TextError> {
                let (at, a) = r.atom(concat!("a ", stringify!($name)))?;
                $name::new(a).map_err(|what| r.error_at(at, what))
            }
        }
    };
}

define_id!(
    /// A playable character archetype in `characters.txt`.
    CharacterId
);
define_id!(
    /// An item in `items.txt`.
    ItemId
);
define_id!(
    /// An enemy type in `enemies.txt`.
    EnemyId
);
define_id!(
    /// A drop table in `drops.txt`.
    DropTableId
);
define_id!(
    /// A recipe in `recipes.txt`.
    RecipeId
);
define_id!(
    /// A region in `regions.txt`.
    RegionId
);

/// A runtime entity (one character or enemy instance) in a running game.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct EntityId(pub u64);

impl Canon for EntityId {
    fn encode(&self, out: &mut Vec<u8>) {
        self.0.encode(out)
    }
    fn decode(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
        Ok(EntityId(u64::decode(r)?))
    }
    fn schema(out: &mut String) {
        out.push_str("EntityId");
    }
}

impl Text for EntityId {
    fn write_text(&self, out: &mut String) {
        self.0.write_text(out)
    }
    fn read_text(r: &mut TextReader<'_>) -> Result<Self, TextError> {
        Ok(EntityId(u64::read_text(r)?))
    }
}
