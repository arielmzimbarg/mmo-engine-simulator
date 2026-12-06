//! Event log files: one [`EventRecord`] per line.
//!
//! ```text
//! contracts 0 events
//!
//! 3 moved entity=1 from=millbrook to=ashford
//! 5 damage attacker=1 target=900 amount=12 crit=false
//! ```
//!
//! `<tick> <kind> key=value ...` with keys in spec order; ticks never decrease.

use crate::dataset::DataSet;
use crate::error::ContractError;
use crate::format::{Val, parse_header, split_lines};
use crate::ids::*;
use crate::spec::{EVENT_SPECS, EVENTS_KIND};
use crate::types::{EventRecord, GameEvent};
use crate::CONTRACTS_VERSION;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EventLog {
    pub comments: Vec<String>,
    pub events: Vec<EventRecord>,
}

/// Kind and fields (spec order, canonical text) of an event.
pub fn event_fields(e: &GameEvent) -> (&'static str, Vec<(&'static str, String)>) {
    let ent = |x: &EntityId| x.0.to_string();
    match e {
        GameEvent::Moved { entity, from, to } => {
            ("moved", vec![("entity", ent(entity)), ("from", from.to_string()), ("to", to.to_string())])
        }
        GameEvent::Damage { attacker, target, amount, crit } => (
            "damage",
            vec![
                ("attacker", ent(attacker)),
                ("target", ent(target)),
                ("amount", amount.to_string()),
                ("crit", crit.to_string()),
            ],
        ),
        GameEvent::Defeated { entity, by } => ("defeated", vec![("entity", ent(entity)), ("by", ent(by))]),
        GameEvent::ItemDropped { region, source, item, qty } => (
            "item_dropped",
            vec![
                ("region", region.to_string()),
                ("source", ent(source)),
                ("item", item.to_string()),
                ("qty", qty.to_string()),
            ],
        ),
        GameEvent::ItemCrafted { crafter, recipe, qty } => (
            "item_crafted",
            vec![("crafter", ent(crafter)), ("recipe", recipe.to_string()), ("qty", qty.to_string())],
        ),
        GameEvent::Trade { region, seller, buyer, item, qty, unit_cents, tax_cents } => (
            "trade",
            vec![
                ("region", region.to_string()),
                ("seller", ent(seller)),
                ("buyer", ent(buyer)),
                ("item", item.to_string()),
                ("qty", qty.to_string()),
                ("unit_cents", unit_cents.cents().to_string()),
                ("tax_cents", tax_cents.cents().to_string()),
            ],
        ),
    }
}

pub fn write_events(log: &EventLog) -> String {
    let mut s = String::new();
    for c in &log.comments {
        s.push_str(c);
        s.push('\n');
    }
    s.push_str(&format!("contracts {CONTRACTS_VERSION} {EVENTS_KIND}\n"));
    if !log.events.is_empty() {
        s.push('\n');
    }
    for r in &log.events {
        let (kind, fields) = event_fields(&r.event);
        s.push_str(&format!("{} {kind}", r.tick));
        for (k, v) in fields {
            s.push_str(&format!(" {k}={v}"));
        }
        s.push('\n');
    }
    s
}

/// Parse and validate an event log against a loaded data set.
pub fn parse_events(file: &str, text: &str, data: &DataSet) -> Result<EventLog, ContractError> {
    let lines = split_lines(file, text)?;
    let (comments, header) = parse_header(file, &lines, EVENTS_KIND)?;
    let mut events: Vec<EventRecord> = Vec::new();
    if header + 1 < lines.len() {
        if !lines[header + 1].is_empty() {
            return Err(ContractError::new(file, header + 2, "expected a blank line after the header"));
        }
        if header + 2 == lines.len() {
            return Err(ContractError::new(file, header + 2, "blank line at end of file"));
        }
    }
    let known = data.known();
    for (i, line) in lines.iter().enumerate().skip(header + 2) {
        let n = i + 1;
        let e = |m: String| ContractError::new(file, n, m);
        if line.is_empty() {
            return Err(e("blank lines are not allowed between events".into()));
        }
        if line.starts_with('#') {
            return Err(e("comments are only allowed at the top of the file".into()));
        }
        let toks: Vec<&str> = line.split(' ').collect();
        let tick = Val { file, line: n, what: "tick", text: toks[0] }.u64()?;
        if let Some(prev) = events.last()
            && tick < prev.tick {
                return Err(e(format!("tick {tick} is before the previous event's tick {}", prev.tick)));
            }
        let kind = toks.get(1).copied().unwrap_or("");
        let Some(spec) = EVENT_SPECS.iter().find(|s| s.kind == kind) else {
            let all: Vec<&str> = EVENT_SPECS.iter().map(|s| s.kind).collect();
            return Err(e(format!("unknown event kind `{kind}` (allowed: {})", all.join(", "))));
        };
        let rest = &toks[2..];
        let mut vals = Vec::new();
        for (k, fs) in spec.fields.iter().enumerate() {
            let Some(tok) = rest.get(k) else {
                return Err(e(format!("{kind}: missing `{}=`", fs.key)));
            };
            let Some(v) = tok.strip_prefix(fs.key).and_then(|r| r.strip_prefix('=')) else {
                return Err(e(format!("{kind}: expected `{}=...` as field {}, found `{tok}`", fs.key, k + 1)));
            };
            vals.push(Val { file, line: n, what: fs.key, text: v });
        }
        if rest.len() > spec.fields.len() {
            return Err(e(format!("{kind}: unexpected extra field `{}`", rest[spec.fields.len()])));
        }
        let ent = |v: &Val| v.u64().map(EntityId);
        let event = match kind {
            "moved" => {
                let from = vals[1].reference(RegionId::new, &known.regions, "region")?;
                let to = vals[2].reference(RegionId::new, &known.regions, "region")?;
                let linked = data.regions.records.get(&from).is_some_and(|r| r.links.iter().any(|l| l.to == to));
                if !linked {
                    return Err(vals[2].err(format!("`{to}` is not linked to `{from}`")));
                }
                GameEvent::Moved { entity: ent(&vals[0])?, from, to }
            }
            "damage" => GameEvent::Damage {
                attacker: ent(&vals[0])?,
                target: ent(&vals[1])?,
                amount: vals[2].u32()?,
                crit: vals[3].bool()?,
            },
            "defeated" => GameEvent::Defeated { entity: ent(&vals[0])?, by: ent(&vals[1])? },
            "item_dropped" => GameEvent::ItemDropped {
                region: vals[0].reference(RegionId::new, &known.regions, "region")?,
                source: ent(&vals[1])?,
                item: vals[2].reference(ItemId::new, &known.items, "item")?,
                qty: vals[3].u32_in(1, u32::MAX)?,
            },
            "item_crafted" => GameEvent::ItemCrafted {
                crafter: ent(&vals[0])?,
                recipe: vals[1].reference(RecipeId::new, &known.recipes, "recipe")?,
                qty: vals[2].u32_in(1, u32::MAX)?,
            },
            "trade" => {
                let (seller, buyer) = (ent(&vals[1])?, ent(&vals[2])?);
                if seller == buyer {
                    return Err(vals[2].err("buyer and seller are the same entity"));
                }
                let qty = vals[4].u32_in(1, u32::MAX)?;
                let unit_cents = vals[5].cents()?;
                let tax_cents = vals[6].cents()?;
                let total = unit_cents.checked_times(qty as i64).ok_or_else(|| vals[5].err("total overflows"))?;
                if tax_cents > total {
                    return Err(vals[6].err(format!("tax {} exceeds trade total {}", tax_cents.cents(), total.cents())));
                }
                GameEvent::Trade {
                    region: vals[0].reference(RegionId::new, &known.regions, "region")?,
                    seller,
                    buyer,
                    item: vals[3].reference(ItemId::new, &known.items, "item")?,
                    qty,
                    unit_cents,
                    tax_cents,
                }
            }
            _ => unreachable!("kind validated against EVENT_SPECS"),
        };
        events.push(EventRecord { tick, event });
    }
    Ok(EventLog { comments, events })
}
