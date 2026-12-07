//! Helpers shared by the combat tests.

use game_combat::{Fight, Fighter};
use game_contracts::{EntityId, Item, ItemId, ItemKind, StatBlock};
use game_core::{Fixed, Money, Rng, StreamId};

pub fn stats(max_hp: u32, attack: u32, defense: u32, speed: u32, crit_raw: i64) -> StatBlock {
    StatBlock { max_hp, attack, defense, speed, crit_chance: Fixed::from_raw(crit_raw) }
}

pub fn fighter(id: u64, s: &StatBlock) -> Fighter {
    Fighter::new(EntityId(id), s)
}

/// A `Wild` fighter: the first version's behaviour (attacks a random
/// opponent, never flees or defends at equal levels).
pub fn wild_fighter(id: u64, s: &StatBlock) -> Fighter {
    fighter(id, s).with_tactics(game_combat::Tactics::Wild)
}

pub fn rng(seed: u64) -> Rng {
    Rng::for_stream(seed, StreamId::COMBAT)
}

/// A 1-vs-1 fight: `a` is the only player, `b` the only enemy.
pub fn duel(a: Fighter, b: Fighter, seed: u64) -> Fight {
    Fight::new(vec![a], vec![b], rng(seed))
}

pub fn item_id(s: &str) -> ItemId {
    ItemId::new(s).unwrap()
}

/// A contract item record.
pub fn item(id: &str, kind: ItemKind, heal_hp: u32) -> Item {
    Item {
        id: item_id(id),
        name: id.to_string(),
        kind,
        stack_max: 20,
        weight_g: 250,
        value_cents: Money::from_cents(100),
        attack_bonus: 0,
        defense_bonus: 0,
        heal_hp,
    }
}

/// The sample `health_potion`: a consumable healing 30 hp.
pub fn potion() -> Item {
    item("health_potion", ItemKind::Consumable, 30)
}

/// Random orders for a round, drawn from `g` (a test-side generator, not the
/// fight's stream): each active player gets, with equal odds, no order or one
/// of the five actions, with random targets (sometimes `None`). Orders the
/// fight would reject are dropped, so the result is always valid.
pub fn random_orders(fight: &Fight, g: &mut Rng) -> Vec<game_combat::Order> {
    random_orders_for(fight, g, false)
}

/// [`random_orders`], for the enemies too if `enemies_too`.
pub fn random_orders_for(fight: &Fight, g: &mut Rng, enemies_too: bool) -> Vec<game_combat::Order> {
    use game_combat::{Action, Order, Skill};
    let pick = |g: &mut Rng, team: &[Fighter]| -> Option<EntityId> {
        let active: Vec<EntityId> = team.iter().filter(|f| f.is_active()).map(|f| f.id).collect();
        match g.below(active.len() as u64 + 1) as usize {
            0 => None,
            n => Some(active[n - 1]),
        }
    };
    let mut orders = Vec::new();
    let mut actors: Vec<(&Fighter, &[Fighter], &[Fighter])> =
        fight.players.iter().map(|p| (p, &fight.players[..], &fight.enemies[..])).collect();
    if enemies_too {
        actors.extend(fight.enemies.iter().map(|e| (e, &fight.enemies[..], &fight.players[..])));
    }
    for (p, allies, opponents) in actors.into_iter().filter(|(p, ..)| p.is_active()) {
        let action = match g.below(6) {
            0 => continue,
            1 => Action::Attack { target: pick(g, opponents) },
            2 => Action::Defend,
            3 => match p.items.keys().next() {
                Some(item) => Action::UseItem { item: item.clone(), target: pick(g, allies) },
                None => Action::Defend,
            },
            4 => Action::Flee,
            _ => {
                if g.below(2) == 0 {
                    Action::UseSkill { skill: Skill::PowerStrike, target: pick(g, opponents) }
                } else {
                    Action::UseSkill { skill: Skill::Sweep, target: None }
                }
            }
        };
        let order = Order::new(p.id, action);
        if fight.check(&order).is_ok() {
            orders.push(order);
        }
    }
    orders
}

/// A 3-vs-5 fight: players with potions and skills, a mixed pack of enemies
/// worth 86 xp in total. Everyone has `Wild` tactics (the pre-AI behaviour),
/// so this fight plays exactly as it did before tactics existed.
pub fn team_fight(seed: u64) -> Fight {
    use game_combat::Skill;
    let players = vec![
        fighter(1, &stats(90, 12, 6, 8, 750)).with_item(&potion(), 2).with_skill(Skill::PowerStrike),
        fighter(2, &stats(60, 9, 3, 9, 1_000)).with_skill(Skill::Sweep),
        fighter(3, &stats(70, 7, 5, 8, 500)).with_item(&potion(), 3),
    ];
    let enemies = vec![
        fighter(101, &stats(45, 9, 4, 10, 1_000)).with_xp(30),
        fighter(102, &stats(22, 6, 1, 14, 500)).with_xp(12),
        fighter(103, &stats(22, 6, 1, 14, 500)).with_xp(12),
        fighter(104, &stats(30, 7, 2, 8, 0)).with_xp(20),
        fighter(105, &stats(22, 6, 1, 9, 500)).with_xp(12),
    ];
    Fight::new(wild(players), wild(enemies), rng(seed))
}

/// Every fighter with `Wild` tactics.
pub fn wild(team: Vec<Fighter>) -> Vec<Fighter> {
    team.into_iter().map(|f| f.with_tactics(game_combat::Tactics::Wild)).collect()
}

/// Play `fight` to the end with [`random_orders`] from `g`.
pub fn play_out(fight: &mut Fight, g: &mut Rng) {
    while !fight.is_over() {
        let orders = random_orders(fight, g);
        fight.play_round(&orders).unwrap();
    }
}

/// Items with effects, for fights with ailments. `id`s are distinct.
pub mod kit {
    use super::{item, potion};
    use game_combat::{Ailment, Infliction, ItemEffect};
    use game_contracts::{ItemId, ItemKind};
    use game_core::Fixed;

    /// Heals 30 (the sample `health_potion`).
    pub fn potion_effect() -> (ItemId, ItemEffect) {
        let p = potion();
        (p.id.clone(), ItemEffect::from_item(&p))
    }
    /// Cures poison, heals nothing.
    pub fn antidote() -> (ItemId, ItemEffect) {
        let a = item("antidote", ItemKind::Consumable, 0);
        (a.id.clone(), ItemEffect::from_item(&a).curing(Ailment::Poison))
    }
    /// Heals 5, cures stun and sleep.
    pub fn smelling_salts() -> (ItemId, ItemEffect) {
        let s = item("smelling_salts", ItemKind::Consumable, 5);
        (s.id.clone(), ItemEffect::from_item(&s).curing(Ailment::Stun).curing(Ailment::Sleep))
    }
    /// Offensive: 70% to poison for 3 turns, 4 hp a turn.
    pub fn poison_bomb() -> (ItemId, ItemEffect) {
        let b = item("poison_bomb", ItemKind::Consumable, 0);
        let inf = Infliction { ailment: Ailment::Poison, chance: Fixed::from_raw(7_000), turns: 3, power: 4 };
        (b.id.clone(), ItemEffect::from_item(&b).inflicting(inf))
    }
    /// Offensive: 50% to put to sleep for 2 turns.
    pub fn sleep_powder() -> (ItemId, ItemEffect) {
        let s = item("sleep_powder", ItemKind::Consumable, 0);
        let inf = Infliction { ailment: Ailment::Sleep, chance: Fixed::from_raw(5_000), turns: 2, power: 0 };
        (s.id.clone(), ItemEffect::from_item(&s).inflicting(inf))
    }
    /// Offensive: 60% to stun for 1 turn.
    pub fn stun_grenade() -> (ItemId, ItemEffect) {
        let s = item("stun_grenade", ItemKind::Consumable, 0);
        let inf = Infliction { ailment: Ailment::Stun, chance: Fixed::from_raw(6_000), turns: 1, power: 0 };
        (s.id.clone(), ItemEffect::from_item(&s).inflicting(inf))
    }
    /// Offensive: 60% to silence for 2 turns.
    pub fn silence_dart() -> (ItemId, ItemEffect) {
        let s = item("silence_dart", ItemKind::Consumable, 0);
        let inf = Infliction { ailment: Ailment::Silence, chance: Fixed::from_raw(6_000), turns: 2, power: 0 };
        (s.id.clone(), ItemEffect::from_item(&s).inflicting(inf))
    }
    /// Cures silence, heals 2.
    pub fn echo_herb() -> (ItemId, ItemEffect) {
        let e = item("echo_herb", ItemKind::Consumable, 2);
        (e.id.clone(), ItemEffect::from_item(&e).curing(Ailment::Silence))
    }
    /// All of the above (the first six are the pre-silence kit).
    pub fn all() -> Vec<(ItemId, ItemEffect)> {
        vec![
            potion_effect(),
            antidote(),
            smelling_salts(),
            poison_bomb(),
            sleep_powder(),
            stun_grenade(),
            silence_dart(),
            echo_herb(),
        ]
    }
}

/// Random valid orders using everything a fighter has: every skill it knows
/// (targets by reach) and every item it carries (offensive items at
/// opponents, the others at allies); targets sometimes `None`. Orders the
/// fight would reject are dropped. Players always; enemies too if `enemies_too`.
pub fn rich_orders(fight: &Fight, g: &mut Rng, enemies_too: bool) -> Vec<game_combat::Order> {
    use game_combat::{Action, Order, Reach};
    let pick = |g: &mut Rng, team: &[Fighter]| -> Option<EntityId> {
        let active: Vec<EntityId> = team.iter().filter(|f| f.is_active()).map(|f| f.id).collect();
        match g.below(active.len() as u64 + 1) as usize {
            0 => None,
            n => Some(active[n - 1]),
        }
    };
    let mut actors: Vec<(&Fighter, &[Fighter], &[Fighter])> =
        fight.players.iter().map(|p| (p, &fight.players[..], &fight.enemies[..])).collect();
    if enemies_too {
        actors.extend(fight.enemies.iter().map(|e| (e, &fight.enemies[..], &fight.players[..])));
    }
    let mut orders = Vec::new();
    for (p, allies, opponents) in actors.into_iter().filter(|(p, ..)| p.is_active()) {
        let action = match g.below(8) {
            0 => continue,
            1 => Action::Attack { target: pick(g, opponents) },
            2 => Action::Defend,
            3 | 4 if !p.items.is_empty() => {
                let (id, stock) = p.items.iter().nth(g.below(p.items.len() as u64) as usize).unwrap();
                let target = if stock.effect.is_offensive() { pick(g, opponents) } else { pick(g, allies) };
                Action::UseItem { item: id.clone(), target }
            }
            5 if g.below(2) == 0 => Action::Flee,
            6 | 7 if !p.skills.is_empty() => {
                let skill = *p.skills.keys().nth(g.below(p.skills.len() as u64) as usize).unwrap();
                let target = match skill.reach() {
                    Reach::OneOpponent => pick(g, opponents),
                    Reach::OneAlly => pick(g, allies),
                    Reach::AllOpponents => None,
                };
                Action::UseSkill { skill, target }
            }
            _ => Action::Attack { target: None },
        };
        let order = Order::new(p.id, action);
        if fight.check(&order).is_ok() {
            orders.push(order);
        }
    }
    orders
}

/// A 3-vs-5 fight with the first seven skills, the first six kit items and
/// some resistances, everyone `Wild`: exactly the fight pinned before
/// silence and tactics existed.
pub fn ailment_fight(seed: u64) -> Fight {
    use game_combat::{Ailment, Skill};
    let all_skills = |f: Fighter| Skill::ALL[..7].iter().fold(f, |f, s| f.with_skill(*s));
    let all_items = |f: Fighter| kit::all()[..6].iter().cloned().fold(f, |f, (id, e)| f.with_item_effect(id, e, 2));
    let players = vec![
        all_items(all_skills(fighter(1, &stats(120, 12, 6, 8, 750)))),
        all_skills(fighter(2, &stats(80, 9, 3, 9, 1_000))).with_resistance(Ailment::Sleep, Fixed::from_raw(5_000)),
        all_items(fighter(3, &stats(90, 7, 5, 7, 500))).with_resistance(Ailment::Poison, Fixed::ONE),
    ];
    let enemies = vec![
        all_skills(fighter(101, &stats(60, 9, 4, 10, 1_000))).with_xp(30),
        fighter(102, &stats(30, 6, 1, 14, 500)).with_xp(12).with_resistance(Ailment::Stun, Fixed::from_raw(2_500)),
        fighter(103, &stats(30, 6, 1, 14, 500)).with_xp(12),
        all_items(fighter(104, &stats(40, 7, 2, 8, 0))).with_xp(20),
        fighter(105, &stats(30, 6, 1, 9, 500)).with_xp(12).with_resistance(Ailment::Sleep, Fixed::ONE),
    ];
    Fight::new(wild(players), wild(enemies), rng(seed))
}

/// An AI-only fight: an auto-battling party (Normal) against a pack with one
/// enemy of each level: a Hard caster (Silence, Mend), a Normal (Lullaby,
/// ShieldBash), an Easy grunt and a Wild beast.
pub fn ai_fight(seed: u64) -> Fight {
    use game_combat::{Skill, Tactics};
    let players = vec![
        fighter(1, &stats(140, 14, 6, 8, 750)).with_skill(Skill::PowerStrike).with_skill(Skill::Sweep),
        fighter(2, &stats(90, 7, 3, 9, 500)).with_skill(Skill::Mend).with_skill(Skill::Purify).with_item(&potion(), 2),
        fighter(3, &stats(100, 11, 4, 7, 500)).with_skill(Skill::VenomStrike).with_skill(Skill::Lullaby),
    ];
    let enemies = vec![
        fighter(101, &stats(80, 10, 3, 10, 1_000))
            .with_tactics(Tactics::Hard)
            .with_skill(Skill::Silence)
            .with_skill(Skill::Mend)
            .with_xp(40),
        fighter(102, &stats(70, 11, 3, 6, 500))
            .with_tactics(Tactics::Normal)
            .with_skill(Skill::Lullaby)
            .with_skill(Skill::ShieldBash)
            .with_xp(25),
        fighter(103, &stats(60, 9, 2, 5, 500)).with_tactics(Tactics::Easy).with_xp(10),
        fighter(104, &stats(50, 8, 1, 12, 500)).with_tactics(Tactics::Wild).with_xp(10),
    ];
    Fight::new(players, enemies, rng(seed))
}

/// The `data/sample` data set, through the strict contracts loader.
pub fn sample_data() -> game_contracts::dataset::DataSet {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/sample");
    let files = ["characters.txt", "drops.txt", "enemies.txt", "items.txt", "prices.txt", "recipes.txt", "regions.txt"];
    let texts: std::collections::BTreeMap<&str, String> =
        files.iter().map(|f| (*f, std::fs::read_to_string(dir.join(f)).unwrap())).collect();
    game_contracts::dataset::DataSet::from_texts(&texts).unwrap()
}
