//! Event log to readable text, one line per event.
//!
//! ```text
//! [t5] #1001 is defeated by #1.
//! [t12] Millbrook market: #1 sells 2 x Wolf Pelt to #2 at 0.65 each (tax 0.07).
//! ```
//!
//! Content ids (regions, items, recipes) show as their display names from the
//! data set, falling back to the bare id if the set does not define them.
//! Entities show as `#N`: there is no entity-name mapping yet. All naming goes
//! through the `Viewer::*_name` methods, so adding one later touches only those.

use crate::money::format_money;
use game_contracts::dataset::DataSet;
use game_contracts::events::EventLog;
use game_contracts::{EntityId, EventRecord, GameEvent, ItemId, RecipeId, RegionId};

/// Renders events against one data set.
#[derive(Clone, Copy, Debug)]
pub struct Viewer<'a> {
    data: &'a DataSet,
}

impl<'a> Viewer<'a> {
    pub fn new(data: &'a DataSet) -> Self {
        Viewer { data }
    }

    /// `#N`. (Extension point for entity names.)
    pub fn entity_name(&self, id: EntityId) -> String {
        format!("#{}", id.0)
    }

    /// The region's display name, or its id if unknown.
    pub fn region_name(&self, id: &RegionId) -> String {
        self.data.regions.records.get(id).map_or_else(|| id.to_string(), |r| r.name.clone())
    }

    /// The item's display name, or its id if unknown.
    pub fn item_name(&self, id: &ItemId) -> String {
        self.data.items.records.get(id).map_or_else(|| id.to_string(), |i| i.name.clone())
    }

    /// Recipes have no name of their own: the output item's name, or the
    /// recipe id if the recipe is unknown.
    pub fn recipe_name(&self, id: &RecipeId) -> String {
        self.data.recipes.records.get(id).map_or_else(|| id.to_string(), |r| self.item_name(&r.output.item))
    }

    /// `<qty> x <item name>`.
    fn items(&self, qty: u32, item: &ItemId) -> String {
        format!("{qty} x {}", self.item_name(item))
    }

    /// One event as a sentence, without the tick.
    pub fn event(&self, e: &GameEvent) -> String {
        match e {
            GameEvent::Moved { entity, from, to } => format!(
                "{} travels from {} to {}.",
                self.entity_name(*entity),
                self.region_name(from),
                self.region_name(to)
            ),
            GameEvent::Damage { attacker, target, amount, crit } => format!(
                "{} {} {} for {amount} damage.",
                self.entity_name(*attacker),
                if *crit { "critically hits" } else { "hits" },
                self.entity_name(*target)
            ),
            GameEvent::Defeated { entity, by } => {
                format!("{} is defeated by {}.", self.entity_name(*entity), self.entity_name(*by))
            }
            GameEvent::ItemDropped { region, source, item, qty } => format!(
                "{}: {} drops {}.",
                self.region_name(region),
                self.entity_name(*source),
                self.items(*qty, item)
            ),
            GameEvent::ItemCrafted { crafter, recipe, qty } => format!(
                "{} crafts {qty} x {} ({recipe}).",
                self.entity_name(*crafter),
                self.recipe_name(recipe)
            ),
            GameEvent::Trade { region, seller, buyer, item, qty, unit_cents, tax_cents } => format!(
                "{} market: {} sells {} to {} at {} each (tax {}).",
                self.region_name(region),
                self.entity_name(*seller),
                self.items(*qty, item),
                self.entity_name(*buyer),
                format_money(*unit_cents),
                format_money(*tax_cents)
            ),
        }
    }

    /// `[t<tick>] <event>`.
    pub fn record(&self, r: &EventRecord) -> String {
        format!("[t{}] {}", r.tick, self.event(&r.event))
    }

    /// Every event, one line each, each ending in `\n`.
    pub fn log(&self, log: &EventLog) -> String {
        log.events.iter().map(|r| self.record(r) + "\n").collect()
    }
}

/// Render a whole event log against `data`, one line per event.
pub fn render_log(data: &DataSet, log: &EventLog) -> String {
    Viewer::new(data).log(log)
}
