//! Independent check of the full rules: a plain reference implementation,
//! written from the module docs (`fight`, `skills`, `ailments`, `tactics`,
//! `xp`) without using any of the crate's code (only its constants and data
//! types), compared round by round with real fights: teams, every action,
//! every skill and ailment, items with effects, resistances, the tactics of
//! fighters without orders, the end of the fight.
//!
//! Also a reference for order validation (`Fight::check` / `play_round`
//! rejections), fed with random orders that are often invalid.

use crate::common::{fighter, kit, rich_orders, stats};
use game_combat::{
    AREA_MIN_TARGETS, Action, Affinity, Affliction, Ailment, AilmentsAfterFight, CombatEvent, DefeatedPlayers,
    Element, FLEE_LEVEL_GAP, Fight, Fighter, GUARD_DIVISOR, HEAL_BELOW_PERCENT, INTERRUPT_SKILLS, ItemEffect,
    LULLABY_SLEEP_CHANCE, LULLABY_SLEEP_TURNS, MAX_ROUNDS, MEND_HEAL_PERCENT, Order, Outcome, PANIC_BELOW_PERCENT,
    POWER_STRIKE_MULTIPLIER, RESISTANT_DAMAGE_PERCENT, REVIVE_HP, Rejection, RoundError, SHIELD_BASH_DIVISOR,
    SHIELD_BASH_STUN_CHANCE, SHIELD_BASH_STUN_TURNS, SILENCE_CHANCE, SILENCE_TURNS, SWEEP_DIVISOR, Side, Skill,
    TOP_DAMAGE_BONUS_PERCENT, Tactics, VENOM_STRIKE_POISON_CHANCE, VENOM_STRIKE_POISON_PERCENT,
    VENOM_STRIKE_POISON_TURNS, WEAK_DAMAGE_PERCENT,
};
use game_contracts::{DropEntry, DropTable, DropTableId, EntityId, ItemId};
use game_core::{Fixed, Rng, StreamId};
use std::collections::BTreeMap;

const AILMENTS: [Ailment; 4] = [Ailment::Poison, Ailment::Stun, Ailment::Sleep, Ailment::Silence];

fn cooldown(skill: Skill) -> u32 {
    use game_combat::*;
    match skill {
        Skill::PowerStrike => POWER_STRIKE_COOLDOWN,
        Skill::Sweep => SWEEP_COOLDOWN,
        Skill::VenomStrike => VENOM_STRIKE_COOLDOWN,
        Skill::ShieldBash => SHIELD_BASH_COOLDOWN,
        Skill::Lullaby => LULLABY_COOLDOWN,
        Skill::Purify => PURIFY_COOLDOWN,
        Skill::Mend => MEND_COOLDOWN,
        Skill::Silence => SILENCE_COOLDOWN,
    }
}

/// One fighter, as plain numbers. `side` 0 = players, 1 = enemies.
#[derive(Clone, Debug, PartialEq)]
struct RefFighter {
    id: u64,
    side: usize,
    hp: i64,
    max_hp: i64,
    attack: i64,
    defense: i64,
    speed: i64,
    crit: i64,
    guard: bool,
    fled: bool,
    /// item -> (effect, qty)
    items: BTreeMap<ItemId, (ItemEffect, i64)>,
    /// skill -> first round usable
    skills: BTreeMap<Skill, u32>,
    xp: i64,
    dealt: i64,
    earned: i64,
    /// ailment -> (turns, power, source id)
    ail: BTreeMap<Ailment, (i64, i64, u64)>,
    /// ailment -> resistance, raw (0..=10000)
    resist: BTreeMap<Ailment, i64>,
    tactics: Tactics,
    level: i64,
    element: Element,
    affinities: BTreeMap<Element, Affinity>,
    jolted: i64,
}

impl RefFighter {
    fn from(f: &Fighter, side: usize) -> RefFighter {
        RefFighter {
            id: f.id.0,
            side,
            hp: f.hp as i64,
            max_hp: f.stats.max_hp as i64,
            attack: f.stats.attack as i64,
            defense: f.stats.defense as i64,
            speed: f.stats.speed as i64,
            crit: f.stats.crit_chance.raw(),
            guard: f.guarding,
            fled: f.fled,
            items: f.items.iter().map(|(k, c)| (k.clone(), (c.effect.clone(), c.qty as i64))).collect(),
            skills: f.skills.clone(),
            xp: f.xp as i64,
            dealt: f.damage_dealt as i64,
            earned: f.xp_earned as i64,
            ail: f.ailments.iter().map(|(a, x)| (*a, (x.turns as i64, x.power as i64, x.source.0))).collect(),
            resist: f.resist.iter().map(|(a, r)| (*a, r.raw())).collect(),
            tactics: f.tactics,
            level: f.level as i64,
            element: f.element,
            affinities: f.affinities.clone(),
            jolted: f.jolted as i64,
        }
    }

    fn active(&self) -> bool {
        self.hp > 0 && !self.fled
    }

    fn has(&self, a: Ailment) -> bool {
        self.ail.contains_key(&a)
    }

    /// Not already afflicted, and not immune.
    fn can_get(&self, a: Ailment) -> bool {
        !self.has(a) && self.resist.get(&a).copied().unwrap_or(0) < 10_000
    }
}

/// How a hit scales `max(1, attack - defense)`.
#[derive(Clone, Copy)]
enum Scale {
    Times(i64),
    Over(i64),
}

struct TeamRef {
    all: Vec<RefFighter>,
    rng: Rng,
    round: u32,
    events: Vec<CombatEvent>,
    outcome: Outcome,
    revive: bool,
    keep_ailments: bool,
    /// How often the tactics retreated, panicked, braced (coverage).
    fired: std::cell::Cell<[u32; 3]>,
}

fn side_of(n: usize) -> Side {
    if n == 0 { Side::Players } else { Side::Enemies }
}

impl TeamRef {
    fn new(fight: &Fight) -> TeamRef {
        let mut all: Vec<RefFighter> = fight.players.iter().map(|f| RefFighter::from(f, 0)).collect();
        all.extend(fight.enemies.iter().map(|f| RefFighter::from(f, 1)));
        let (rng, round) = (fight.rng.clone(), fight.round);
        let revive = fight.defeated_players == DefeatedPlayers::Revive;
        let keep_ailments = fight.ailments_after_fight == AilmentsAfterFight::Keep;
        let fired = std::cell::Cell::new([0; 3]);
        TeamRef { all, rng, round, events: Vec::new(), outcome: Outcome::Ongoing, revive, keep_ailments, fired }
    }

    fn index(&self, id: EntityId) -> Option<usize> {
        self.all.iter().position(|f| f.id == id.0)
    }

    fn eid(&self, i: usize) -> EntityId {
        EntityId(self.all[i].id)
    }

    /// Active opponents of fighter `me`, in roster order.
    fn foes(&self, me: usize) -> Vec<usize> {
        (0..self.all.len()).filter(|&j| self.all[j].side != self.all[me].side && self.all[j].active()).collect()
    }

    fn pick_foe(&mut self, me: usize, target: Option<EntityId>) -> usize {
        if let Some(j) = target.and_then(|t| self.index(t))
            && self.all[j].active()
        {
            return j;
        }
        let foes = self.foes(me);
        if foes.len() == 1 { foes[0] } else { foes[self.rng.below(foes.len() as u64) as usize] }
    }

    /// Active allies of fighter `me` (itself included), in roster order.
    fn friends(&self, me: usize) -> Vec<usize> {
        (0..self.all.len()).filter(|&j| self.all[j].side == self.all[me].side && self.all[j].active()).collect()
    }

    fn pick_friend(&self, me: usize, target: Option<EntityId>) -> usize {
        match target.and_then(|t| self.index(t)) {
            Some(j) if self.all[j].active() => j,
            _ => me,
        }
    }

    fn end_ail(&mut self, i: usize, a: Ailment) {
        if self.all[i].ail.remove(&a).is_some() {
            self.events.push(CombatEvent::AilmentEnded { entity: self.eid(i), ailment: a });
        }
    }

    fn tick(&mut self, i: usize, a: Ailment) {
        let e = self.all[i].ail.get_mut(&a).unwrap();
        e.0 -= 1;
        if e.0 == 0 {
            self.end_ail(i, a);
        }
    }

    fn hit(&mut self, me: usize, t: usize, scale: Scale) {
        let crit = (self.rng.below(10_000) as i64) < self.all[me].crit;
        let mut dmg = (self.all[me].attack - self.all[t].defense).max(1);
        dmg = match scale {
            Scale::Times(n) => dmg * n,
            Scale::Over(n) => (dmg / n).max(1),
        };
        if crit {
            dmg *= 2;
        }
        let element = self.all[me].element;
        let affinity = self.all[t].affinities.get(&element).copied();
        match affinity {
            Some(Affinity::Weak) => dmg = (dmg * WEAK_DAMAGE_PERCENT as i64 / 100).max(1),
            Some(Affinity::Resistant) => dmg = (dmg * RESISTANT_DAMAGE_PERCENT as i64 / 100).max(1),
            None => {}
        }
        if self.all[t].guard {
            dmg = (dmg / GUARD_DIVISOR as i64).max(1);
        }
        self.all[me].dealt += dmg.min(self.all[t].hp);
        self.all[t].hp = (self.all[t].hp - dmg).max(0);
        if self.all[t].hp > 0 && (crit || affinity == Some(Affinity::Weak)) {
            self.all[t].jolted = self.all[t].jolted.max(dmg);
        }
        if let Some(affinity) = affinity {
            let (attacker, target) = (self.eid(me), self.eid(t));
            self.events.push(CombatEvent::AffinityHit { attacker, target, element, affinity });
        }
        self.events.push(CombatEvent::Damage { attacker: self.eid(me), target: self.eid(t), amount: dmg as u32, crit });
        if self.all[t].hp == 0 {
            self.events.push(CombatEvent::Defeated { entity: self.eid(t), by: self.eid(me) });
        } else {
            self.end_ail(t, Ailment::Sleep);
        }
    }

    fn try_ail(&mut self, me: usize, t: usize, a: Ailment, chance: i64, turns: i64, power: i64) {
        let r = self.all[t].resist.get(&a).copied().unwrap_or(0);
        let p = (chance * (10_000 - r) + 5_000) / 10_000;
        let landed = (self.rng.below(10_000) as i64) < p;
        let (src, tgt) = (self.eid(me), self.eid(t));
        if !landed {
            self.events.push(CombatEvent::AilmentResisted { source: src, target: tgt, ailment: a });
            return;
        }
        let now = match self.all[t].ail.get(&a) {
            Some(&(old_t, old_p, _)) => (old_t.max(turns), old_p.max(power), src.0),
            None => (turns, power, src.0),
        };
        self.all[t].ail.insert(a, now);
        self.events.push(CombatEvent::AilmentApplied { source: src, target: tgt, ailment: a, turns: now.0 as u32 });
    }

    fn round(&mut self, orders: &[Order]) {
        self.round += 1;
        let mut waiting: Vec<usize> = (0..self.all.len()).filter(|&i| self.all[i].active()).collect();
        let mut order = Vec::new();
        while !waiting.is_empty() {
            let top = waiting.iter().map(|&i| self.all[i].speed).max().unwrap();
            let mut tied: Vec<usize> = waiting.iter().copied().filter(|&i| self.all[i].speed == top).collect();
            waiting.retain(|&i| self.all[i].speed != top);
            while !tied.is_empty() {
                let k = if tied.len() >= 2 { self.rng.below(tied.len() as u64) as usize } else { 0 };
                order.push(tied.remove(k));
            }
        }
        for me in order {
            if !self.all[me].active() {
                continue;
            }
            self.all[me].guard = false;
            self.turn(me, orders);
            for side in 0..2 {
                let team: Vec<&RefFighter> = self.all.iter().filter(|f| f.side == side).collect();
                if team.iter().all(|f| !f.active()) {
                    self.outcome = if team.iter().all(|f| f.hp == 0) {
                        Outcome::Won { side: side_of(1 - side) }
                    } else {
                        Outcome::Fled { side: side_of(side) }
                    };
                    self.end();
                    return;
                }
            }
        }
        if self.round == MAX_ROUNDS {
            self.outcome = Outcome::Draw;
            self.end();
        }
    }

    fn turn(&mut self, me: usize, orders: &[Order]) {
        self.turn_body(me, orders);
        // End of the turn: silence wears down; jolts are forgotten.
        if self.all[me].active() && self.all[me].has(Ailment::Silence) {
            self.tick(me, Ailment::Silence);
        }
        self.all[me].jolted = 0;
    }

    fn turn_body(&mut self, me: usize, orders: &[Order]) {
        let id = self.eid(me);
        // Poison, then stun/sleep.
        if let Some(&(_, power, src)) = self.all[me].ail.get(&Ailment::Poison) {
            let removed = power.min(self.all[me].hp);
            self.all[me].hp -= removed;
            if let Some(s) = self.index(EntityId(src)) {
                self.all[s].dealt += removed;
            }
            self.events.push(CombatEvent::PoisonDamage { source: EntityId(src), target: id, amount: power as u32 });
            if self.all[me].hp == 0 {
                self.events.push(CombatEvent::Defeated { entity: id, by: EntityId(src) });
                return;
            }
            self.tick(me, Ailment::Poison);
        }
        if self.all[me].ail.contains_key(&Ailment::Stun) || self.all[me].ail.contains_key(&Ailment::Sleep) {
            self.events.push(CombatEvent::TurnLost { entity: id });
            for a in [Ailment::Stun, Ailment::Sleep] {
                if self.all[me].ail.contains_key(&a) {
                    self.tick(me, a);
                }
            }
            return;
        }
        let action = orders.iter().find(|o| o.actor == id).map(|o| o.action.clone());
        let action = action.unwrap_or_else(|| self.ai(me));
        match action {
            Action::Attack { target } => {
                let t = self.pick_foe(me, target);
                self.hit(me, t, Scale::Times(1));
            }
            Action::Defend => {
                self.all[me].guard = true;
                self.events.push(CombatEvent::Defended { entity: id });
            }
            Action::UseItem { item, target } => {
                let (effect, qty) = self.all[me].items[&item].clone();
                if qty == 1 {
                    self.all[me].items.remove(&item);
                } else {
                    self.all[me].items.insert(item.clone(), (effect.clone(), qty - 1));
                }
                if let Some(inf) = &effect.inflicts {
                    let t = self.pick_foe(me, target);
                    self.events.push(CombatEvent::ItemUsed { user: id, target: self.eid(t), item, healed: 0 });
                    self.try_ail(me, t, inf.ailment, inf.chance.raw(), inf.turns as i64, inf.power as i64);
                } else {
                    let t = self.pick_friend(me, target);
                    let healed = (effect.heal_hp as i64).min(self.all[t].max_hp - self.all[t].hp);
                    self.all[t].hp += healed;
                    let tgt = self.eid(t);
                    self.events.push(CombatEvent::ItemUsed { user: id, target: tgt, item, healed: healed as u32 });
                    for a in AILMENTS {
                        if effect.cures.contains(&a) {
                            self.end_ail(t, a);
                        }
                    }
                }
            }
            Action::Flee => {
                let s = self.all[me].speed.max(1);
                let o = self.foes(me).iter().map(|&j| self.all[j].speed.max(1)).max().unwrap();
                let escaped = (self.rng.below((s + o) as u64) as i64) < s;
                self.all[me].fled = escaped;
                self.events.push(CombatEvent::FleeAttempted { entity: id, escaped });
            }
            Action::UseSkill { skill, .. } if self.all[me].has(Ailment::Silence) => {
                self.events.push(CombatEvent::SkillBlocked { entity: id, skill });
            }
            Action::UseSkill { skill, target } => {
                self.all[me].skills.insert(skill, self.round + cooldown(skill));
                self.events.push(CombatEvent::SkillUsed { user: id, skill });
                match skill {
                    Skill::PowerStrike => {
                        let t = self.pick_foe(me, target);
                        self.hit(me, t, Scale::Times(POWER_STRIKE_MULTIPLIER as i64));
                    }
                    Skill::Sweep => {
                        for t in self.foes(me) {
                            self.hit(me, t, Scale::Over(SWEEP_DIVISOR as i64));
                        }
                    }
                    Skill::VenomStrike => {
                        let t = self.pick_foe(me, target);
                        self.hit(me, t, Scale::Times(1));
                        if self.all[t].active() {
                            let power = (self.all[me].attack * VENOM_STRIKE_POISON_PERCENT as i64 / 100).max(1);
                            let (chance, turns) = (VENOM_STRIKE_POISON_CHANCE.raw(), VENOM_STRIKE_POISON_TURNS as i64);
                            self.try_ail(me, t, Ailment::Poison, chance, turns, power);
                        }
                    }
                    Skill::ShieldBash => {
                        let t = self.pick_foe(me, target);
                        self.hit(me, t, Scale::Over(SHIELD_BASH_DIVISOR as i64));
                        if self.all[t].active() {
                            let (chance, turns) = (SHIELD_BASH_STUN_CHANCE.raw(), SHIELD_BASH_STUN_TURNS as i64);
                            self.try_ail(me, t, Ailment::Stun, chance, turns, 0);
                        }
                    }
                    Skill::Lullaby => {
                        for t in self.foes(me) {
                            let (chance, turns) = (LULLABY_SLEEP_CHANCE.raw(), LULLABY_SLEEP_TURNS as i64);
                            self.try_ail(me, t, Ailment::Sleep, chance, turns, 0);
                        }
                    }
                    Skill::Purify => {
                        let t = self.pick_friend(me, target);
                        for a in AILMENTS {
                            self.end_ail(t, a);
                        }
                    }
                    Skill::Silence => {
                        let t = self.pick_foe(me, target);
                        self.try_ail(me, t, Ailment::Silence, SILENCE_CHANCE.raw(), SILENCE_TURNS as i64, 0);
                    }
                    Skill::Mend => {
                        let t = self.pick_friend(me, target);
                        let amount = (self.all[t].max_hp * MEND_HEAL_PERCENT as i64 / 100).max(1);
                        let healed = amount.min(self.all[t].max_hp - self.all[t].hp);
                        self.all[t].hp += healed;
                        let tgt = self.eid(t);
                        self.events.push(CombatEvent::Healed { healer: id, target: tgt, amount: healed as u32 });
                    }
                }
            }
        }
    }

    /// XP (not on a draw), revival, ailments cleared.
    fn end(&mut self) {
        let alive: Vec<usize> =
            (0..self.all.len()).filter(|&i| self.all[i].side == 0 && self.all[i].active()).collect();
        if self.outcome != Outcome::Draw && !alive.is_empty() {
            let pool: i64 = self.all.iter().filter(|f| f.side == 1 && f.hp == 0).map(|f| f.xp).sum();
            let most = alive.iter().map(|&i| self.all[i].dealt).max().unwrap();
            let bonus = if most > 0 { pool * TOP_DAMAGE_BONUS_PERCENT as i64 / 100 } else { 0 };
            let n = alive.len() as i64;
            for (k, &i) in alive.iter().enumerate() {
                self.all[i].earned = (pool - bonus) / n + i64::from((k as i64) < (pool - bonus) % n);
            }
            let best: Vec<usize> = alive.iter().copied().filter(|&i| self.all[i].dealt == most).collect();
            let m = best.len() as i64;
            for (k, &i) in best.iter().enumerate() {
                self.all[i].earned += bonus / m + i64::from((k as i64) < bonus % m);
            }
            for &i in &alive {
                if self.all[i].earned > 0 {
                    let e = CombatEvent::XpAwarded { entity: self.eid(i), xp: self.all[i].earned as u64 };
                    self.events.push(e);
                }
            }
        }
        if self.revive {
            for i in 0..self.all.len() {
                if self.all[i].side == 0 && self.all[i].hp == 0 {
                    self.all[i].hp = REVIVE_HP as i64;
                    self.events.push(CombatEvent::Revived { entity: self.eid(i), hp: REVIVE_HP });
                }
            }
        }
        if !self.keep_ailments {
            for f in &mut self.all {
                f.ail.clear();
            }
        }
    }

    // --- tactics, from the docs ---

    /// `me` can use `s` in a turn of round `now`.
    fn ready(&self, me: usize, s: Skill, now: u32) -> bool {
        !self.all[me].has(Ailment::Silence) && self.all[me].skills.get(&s).is_some_and(|&r| r <= now)
    }

    /// Jolted and at or below the panic threshold.
    fn fire(&self, rule: usize) {
        let mut n = self.fired.get();
        n[rule] += 1;
        self.fired.set(n);
    }

    fn panics(&self, me: usize) -> bool {
        let f = &self.all[me];
        f.jolted > 0 && f.hp * 100 <= f.max_hp * PANIC_BELOW_PERCENT as i64
    }

    fn ai(&self, me: usize) -> Action {
        let foes = self.foes(me);
        let top = foes.iter().map(|&t| self.all[t].level).max().unwrap();
        if top >= self.all[me].level + FLEE_LEVEL_GAP as i64 {
            self.fire(0);
            return Action::Flee;
        }
        if self.all[me].tactics == Tactics::Easy && self.panics(me) {
            self.fire(1);
            return Action::Flee;
        }
        match self.all[me].tactics {
            Tactics::Wild => Action::Attack { target: None },
            Tactics::Easy => {
                let mut best = foes[0];
                for &t in &foes {
                    if self.all[t].hp < self.all[best].hp {
                        best = t;
                    }
                }
                Action::Attack { target: Some(self.eid(best)) }
            }
            Tactics::Normal => self.ai_plan(me, false, self.round, false),
            Tactics::Hard => self.ai_plan(me, true, self.round, false),
        }
    }

    /// The plan of `me` for a turn in round `now`; `predicting`: no rule 7.
    fn ai_plan(&self, me: usize, hard: bool, now: u32, predicting: bool) -> Action {
        let ready = |m: usize, s: Skill| self.ready(m, s, now);
        let f = &self.all[me];
        let use_skill = |skill: Skill, t: Option<usize>| Action::UseSkill { skill, target: t.map(|t| self.eid(t)) };
        let use_item = |item: &ItemId, t: usize| Action::UseItem { item: item.clone(), target: Some(self.eid(t)) };
        let foes = self.foes(me);
        // 1. Heal: the ally with the lowest hp share, at or below the threshold.
        let mut low: Option<usize> = None;
        for a in self.friends(me) {
            let x = &self.all[a];
            if x.hp < x.max_hp && x.hp * 100 <= x.max_hp * HEAL_BELOW_PERCENT as i64 {
                let better = match low {
                    None => true,
                    Some(b) => x.hp * self.all[b].max_hp < self.all[b].hp * x.max_hp,
                };
                if better {
                    low = Some(a);
                }
            }
        }
        if let Some(a) = low {
            if ready(me, Skill::Mend) {
                return use_skill(Skill::Mend, Some(a));
            }
            let mut best: Option<(&ItemId, u32)> = None;
            for (id, (e, _)) in &f.items {
                if e.inflicts.is_none() && e.heal_hp > 0 && best.is_none_or(|(_, h)| e.heal_hp > h) {
                    best = Some((id, e.heal_hp));
                }
            }
            if let Some((id, _)) = best {
                return use_item(id, a);
            }
        }
        // 3. Panic (Normal), 4. Brace.
        if !hard && self.panics(me) {
            if !predicting {
                self.fire(1);
            }
            return Action::Flee;
        }
        if f.jolted > 0 && f.jolted >= f.hp {
            if !predicting {
                self.fire(2);
            }
            return Action::Defend;
        }
        // 5. Free an ally (Hard): those losing turns, then silenced casters.
        if hard {
            for level in [3, 2] {
                for a in self.friends(me) {
                    let x = &self.all[a];
                    let relevant: Vec<Ailment> = if x.has(Ailment::Stun) || x.has(Ailment::Sleep) {
                        if level != 3 {
                            continue;
                        }
                        [Ailment::Stun, Ailment::Sleep].into_iter().filter(|y| x.has(*y)).collect()
                    } else if x.has(Ailment::Silence) && !x.skills.is_empty() {
                        if level != 2 {
                            continue;
                        }
                        vec![Ailment::Silence]
                    } else {
                        continue;
                    };
                    if ready(me, Skill::Purify) {
                        return use_skill(Skill::Purify, Some(a));
                    }
                    let mut best: Option<(&ItemId, usize)> = None;
                    for (id, (e, _)) in &f.items {
                        let n = relevant.iter().filter(|y| e.cures.contains(y)).count();
                        if e.inflicts.is_none() && n > 0 && best.is_none_or(|(_, m)| n > m) {
                            best = Some((id, n));
                        }
                    }
                    if let Some((id, _)) = best {
                        return use_item(id, a);
                    }
                }
            }
        }
        // 3. Lullaby, 4. Sweep.
        let sleepy = foes.iter().filter(|&&t| self.all[t].can_get(Ailment::Sleep)).count();
        if ready(me, Skill::Lullaby) && sleepy >= AREA_MIN_TARGETS {
            return use_skill(Skill::Lullaby, None);
        }
        let any_asleep = foes.iter().any(|&t| self.all[t].has(Ailment::Sleep));
        if ready(me, Skill::Sweep) && foes.len() >= AREA_MIN_TARGETS && !(hard && any_asleep) {
            return use_skill(Skill::Sweep, None);
        }
        // 5. Target: smallest key.
        let dmg = |t: usize| {
            let mut d = (f.attack - self.all[t].defense).max(1);
            match self.all[t].affinities.get(&f.element) {
                Some(Affinity::Weak) => d = (d * WEAK_DAMAGE_PERCENT as i64 / 100).max(1),
                Some(Affinity::Resistant) => d = (d * RESISTANT_DAMAGE_PERCENT as i64 / 100).max(1),
                None => {}
            }
            if self.all[t].guard { (d / GUARD_DIVISOR as i64).max(1) } else { d }
        };
        let key = |t: usize| -> [i64; 6] {
            let x = &self.all[t];
            let hits = (x.hp + dmg(t) - 1) / dmg(t);
            if hard {
                let wakes = i64::from(x.has(Ailment::Sleep) && dmg(t) < x.hp);
                let healer = x.skills.contains_key(&Skill::Mend) || x.skills.contains_key(&Skill::Purify);
                let not_healer = i64::from(!healer);
                [wakes, hits, not_healer, -dmg(t), x.hp, t as i64]
            } else {
                [hits, -dmg(t), x.hp, t as i64, 0, 0]
            }
        };
        let t = *foes.iter().min_by_key(|&&t| key(t)).unwrap();
        let x = &self.all[t];
        // 6. Finish (Hard).
        if hard && dmg(t) >= x.hp {
            return Action::Attack { target: Some(self.eid(t)) };
        }
        // 7. Interrupt: the target's own plan for the next round is a skill worth silencing.
        if !predicting && ready(me, Skill::Silence) && x.can_get(Ailment::Silence) {
            let theirs = match x.tactics {
                Tactics::Normal => Some(self.ai_plan(t, false, now + 1, true)),
                Tactics::Hard => Some(self.ai_plan(t, true, now + 1, true)),
                Tactics::Wild | Tactics::Easy => None,
            };
            if let Some(Action::UseSkill { skill, .. }) = theirs
                && INTERRUPT_SKILLS.contains(&skill)
            {
                return use_skill(Skill::Silence, Some(t));
            }
        }
        // 8. Ailments, 9. PowerStrike, 10. Attack.
        if ready(me, Skill::ShieldBash) && x.can_get(Ailment::Stun) {
            return use_skill(Skill::ShieldBash, Some(t));
        }
        if ready(me, Skill::VenomStrike) && x.can_get(Ailment::Poison) {
            return use_skill(Skill::VenomStrike, Some(t));
        }
        for (id, (e, _)) in &f.items {
            if let Some(inf) = &e.inflicts
                && x.can_get(inf.ailment)
            {
                return use_item(id, t);
            }
        }
        if ready(me, Skill::PowerStrike) {
            return use_skill(Skill::PowerStrike, Some(t));
        }
        Action::Attack { target: Some(self.eid(t)) }
    }

    // --- order validation, from the docs ---

    fn target_ok(&self, target: Option<EntityId>, want_side: usize) -> Result<(), Rejection> {
        let Some(t) = target else { return Ok(()) };
        let j = self.index(t).ok_or(Rejection::UnknownTarget)?;
        if self.all[j].side != want_side {
            return Err(Rejection::WrongSide);
        }
        if !self.all[j].active() {
            return Err(Rejection::TargetNotActive);
        }
        Ok(())
    }

    fn order_ok(&self, o: &Order) -> Result<(), Rejection> {
        let me = self.index(o.actor).ok_or(Rejection::UnknownActor)?;
        let f = &self.all[me];
        if !f.active() {
            return Err(Rejection::ActorNotActive);
        }
        let (own, other) = (f.side, 1 - f.side);
        match &o.action {
            Action::Attack { target } => self.target_ok(*target, other),
            Action::Defend | Action::Flee => Ok(()),
            Action::UseItem { item, target } => {
                let (effect, _) = f.items.get(item).ok_or(Rejection::NoSuchItem)?;
                self.target_ok(*target, if effect.inflicts.is_some() { other } else { own })
            }
            Action::UseSkill { skill, target } => {
                let ready_round = *f.skills.get(skill).ok_or(Rejection::UnknownSkill)?;
                if f.has(Ailment::Silence) {
                    return Err(Rejection::Silenced);
                }
                if ready_round > self.round + 1 {
                    return Err(Rejection::SkillNotReady { ready_round });
                }
                match skill {
                    Skill::PowerStrike | Skill::VenomStrike | Skill::ShieldBash | Skill::Silence => {
                        self.target_ok(*target, other)
                    }
                    Skill::Purify | Skill::Mend => self.target_ok(*target, own),
                    Skill::Sweep | Skill::Lullaby => match target {
                        Some(_) => Err(Rejection::SkillTakesNoTarget),
                        None => Ok(()),
                    },
                }
            }
        }
    }

    fn round_ok(&self, orders: &[Order]) -> Result<(), RoundError> {
        for (index, o) in orders.iter().enumerate() {
            if orders[..index].iter().any(|p| p.actor == o.actor) {
                return Err(RoundError::BadOrder { index, reason: Rejection::DuplicateOrder });
            }
            self.order_ok(o).map_err(|reason| RoundError::BadOrder { index, reason })?;
        }
        Ok(())
    }
}

// --- loot, from docs/contracts.md (drops.txt) ---

/// The random drop tables the random enemies may carry: valid per the
/// contract (rolls >= 1, entry weights >= 1), with about 40% of the entries
/// at a fixed quantity (min == max, whose quantity is still drawn) and one
/// table that can never drop nothing (nothing_weight 0).
fn drop_tables() -> BTreeMap<DropTableId, DropTable> {
    let mut g = Rng::from_state(0x1007);
    let items = ["wolf_pelt", "iron_ore", "iron_ingot", "health_potion", "healing_herb"];
    (0..6)
        .map(|n| {
            let entries = (0..1 + g.below(4) as usize)
                .map(|k| {
                    let min = 1 + g.below(3) as u32;
                    let weight = 1 + g.below(50) as u32;
                    let max_qty = if g.below(5) < 2 { min } else { min + 1 + g.below(2) as u32 };
                    DropEntry { item: ItemId::new(items[k]).unwrap(), weight, min_qty: min, max_qty }
                })
                .collect();
            let nothing_weight = if n == 0 { 0 } else { g.below(60) as u32 };
            let id = DropTableId::new(&format!("table_{n}")).unwrap();
            (id.clone(), DropTable { id, rolls: 1 + g.below(3) as u32, nothing_weight, entries })
        })
        .collect()
}

/// The contract's roll: `rolls` times, one pick over [entries, nothing] with
/// chance weight / (sum of weights + nothing_weight) (no draw if that sum is
/// 0); a picked entry then draws its quantity in min..=max.
fn ref_roll(t: &DropTable, rng: &mut Rng) -> Vec<(ItemId, u32)> {
    let total: u64 = t.entries.iter().map(|e| u64::from(e.weight)).sum::<u64>() + u64::from(t.nothing_weight);
    let mut out = Vec::new();
    for _ in 0..t.rolls {
        if total == 0 {
            continue;
        }
        let mut r = rng.below(total);
        let picked = t.entries.iter().find(|e| {
            if r < u64::from(e.weight) {
                return true;
            }
            r -= u64::from(e.weight);
            false
        });
        if let Some(e) = picked {
            let qty = rng.range_inclusive(i64::from(e.min_qty), i64::from(e.max_qty));
            out.push((e.item.clone(), qty as u32));
        }
    }
    out
}

impl TeamRef {
    /// Every defeated enemy's drops, in the order they fell (its own events).
    fn drops(
        &self,
        fight: &Fight,
        tables: &BTreeMap<DropTableId, DropTable>,
        loot: &mut Rng,
    ) -> Vec<(u64, Vec<(ItemId, u32)>)> {
        let fallen: Vec<u64> = self
            .events
            .iter()
            .filter_map(|e| match e {
                CombatEvent::Defeated { entity, .. } if self.index(*entity).is_some_and(|i| self.all[i].side == 1) => {
                    Some(entity.0)
                }
                _ => None,
            })
            .collect();
        fallen
            .into_iter()
            .map(|id| {
                let table = fight.fighter(EntityId(id)).unwrap().drop_table.clone();
                (id, table.map(|t| ref_roll(&tables[&t], loot)).unwrap_or_default())
            })
            .collect()
    }
}

/// Small random stats with enough hp for ailments to matter.
fn random_stats(g: &mut Rng) -> game_contracts::StatBlock {
    const CRITS: [i64; 4] = [0, 1_000, 5_000, 10_000];
    stats(
        5 + g.below(50) as u32,
        g.below(13) as u32,
        g.below(8) as u32,
        1 + g.below(4) as u32,
        CRITS[g.below(4) as usize],
    )
}

/// A random team: skills, items, resistances; enemies get xp and fewer tools.
fn random_team(g: &mut Rng, first_id: u64, max: u64, side: Side) -> Vec<Fighter> {
    const RESISTS: [i64; 5] = [0, 0, 2_500, 5_000, 10_000];
    (0..1 + g.below(max))
        .map(|n| {
            let mut f = fighter(first_id + n, &random_stats(g));
            let tools = side == Side::Players || g.below(3) == 0;
            if side == Side::Enemies {
                f = f.with_xp(g.below(50) as u32);
                let n = g.below(8);
                if n < 6 {
                    f = f.with_drop_table(DropTableId::new(&format!("table_{n}")).unwrap());
                }
            }
            if tools {
                for skill in Skill::ALL {
                    if g.below(3) == 0 {
                        f = f.with_skill(skill);
                    }
                }
                for (id, effect) in kit::all() {
                    if g.below(3) == 0 {
                        f = f.with_item_effect(id, effect, 1 + g.below(2) as u32);
                    }
                }
            }
            for a in AILMENTS {
                f = f.with_resistance(a, Fixed::from_raw(RESISTS[g.below(5) as usize]));
            }
            const TACTICS: [Tactics; 4] = [Tactics::Wild, Tactics::Easy, Tactics::Normal, Tactics::Hard];
            f = f.with_tactics(TACTICS[g.below(4) as usize]);
            // Levels: mostly close, sometimes far apart (retreats).
            f = f.with_level(1 + g.below(3) as u32 + if g.below(6) == 0 { 6 } else { 0 });
            const ELEMENTS: [Element; 4] = [Element::Physical, Element::Fire, Element::Ice, Element::Lightning];
            f = f.with_element(ELEMENTS[g.below(4) as usize]);
            for e in ELEMENTS {
                match g.below(4) {
                    0 => f = f.with_affinity(e, Affinity::Weak),
                    1 => f = f.with_affinity(e, Affinity::Resistant),
                    _ => {}
                }
            }
            // Sometimes an ailment carried in from an earlier fight, from a
            // fighter of this fight or from a stranger (id 999).
            if g.below(8) == 0 {
                let a = AILMENTS[g.below(4) as usize];
                let source = if g.below(2) == 0 { EntityId(999) } else { EntityId(10) };
                let power = if a == Ailment::Poison { 1 + g.below(3) as u32 } else { 0 };
                f.ailments.insert(a, Affliction { turns: 1 + g.below(3) as u32, power, source });
            }
            f
        })
        .collect()
}

fn random_fight(seed: u64, g: &mut Rng) -> Fight {
    let players = random_team(g, 10, 3, Side::Players);
    let enemies = random_team(g, 20, 5, Side::Enemies);
    let policy = if g.below(2) == 0 { DefeatedPlayers::StayDefeated } else { DefeatedPlayers::Revive };
    let after = if g.below(2) == 0 { AilmentsAfterFight::Clear } else { AilmentsAfterFight::Keep };
    Fight::new(players, enemies, game_core::Rng::for_stream(seed, StreamId::COMBAT))
        .with_defeated_players(policy)
        .with_ailments_after_fight(after)
}

/// What happened in one checked fight, to make sure the sample means something.
#[derive(Default)]
struct Seen {
    outcomes: BTreeMap<String, u32>,
    kinds: BTreeMap<&'static str, u32>,
    dropped: u32,
    /// Drops of an entry with a fixed quantity (min == max).
    fixed_drops: u32,
}

fn kind(e: &CombatEvent) -> &'static str {
    match e {
        CombatEvent::Damage { .. } => "damage",
        CombatEvent::Defeated { .. } => "defeated",
        CombatEvent::Defended { .. } => "defended",
        CombatEvent::ItemUsed { .. } => "item",
        CombatEvent::FleeAttempted { .. } => "flee",
        CombatEvent::SkillUsed { .. } => "skill",
        CombatEvent::XpAwarded { .. } => "xp",
        CombatEvent::Revived { .. } => "revived",
        CombatEvent::AilmentApplied { .. } => "ailment applied",
        CombatEvent::AilmentResisted { .. } => "ailment resisted",
        CombatEvent::AilmentEnded { .. } => "ailment ended",
        CombatEvent::PoisonDamage { .. } => "poison damage",
        CombatEvent::TurnLost { .. } => "turn lost",
        CombatEvent::Healed { .. } => "healed",
        CombatEvent::SkillBlocked { .. } => "skill blocked",
        CombatEvent::AffinityHit { .. } => "affinity hit",
    }
}

/// Plays one random fight with random orders against the reference, round by round.
fn check_fight(seed: u64, g: &mut Rng, enemies_too: bool, seen: &mut Seen) {
    let mut fight = random_fight(seed, g);
    let mut r = TeamRef::new(&fight);
    let ctx = format!("seed {seed}, players {:?}, enemies {:?}", fight.players, fight.enemies);
    while !fight.is_over() {
        let orders = rich_orders(&fight, g, enemies_too);
        fight.play_round(&orders).unwrap();
        r.round(&orders);
        assert_eq!(fight.events, r.events, "events differ in round {}: {ctx}", fight.round);
        assert_eq!(fight.rng, r.rng, "stream position differs in round {}: {ctx}", fight.round);
        let now = TeamRef::new(&fight);
        for (got, want) in now.all.iter().zip(&r.all) {
            assert_eq!(got, want, "fighter {} differs after round {}: {ctx}", got.id, fight.round);
        }
    }
    assert_eq!((&fight.outcome, fight.round), (&r.outcome, r.round), "outcome or rounds differ: {ctx}");
    // Loot: the same drops, in the same order, and the same LOOT position.
    let tables = drop_tables();
    let (mut loot, mut ref_loot) = (Rng::for_stream(seed, StreamId::LOOT), Rng::for_stream(seed, StreamId::LOOT));
    let got: Vec<(u64, Vec<(ItemId, u32)>)> =
        fight.roll_drops(&mut loot, &tables).into_iter().map(|d| (d.enemy.0, d.items)).collect();
    assert_eq!(got, r.drops(&fight, &tables, &mut ref_loot), "drops differ: {ctx}");
    assert_eq!(loot, ref_loot, "LOOT position differs: {ctx}");
    seen.dropped += got.iter().map(|(_, items)| items.len() as u32).sum::<u32>();
    for (enemy, items) in &got {
        let Some(table) = fight.fighter(EntityId(*enemy)).unwrap().drop_table.clone() else { continue };
        let fixed = |item: &ItemId| tables[&table].entries.iter().any(|e| e.item == *item && e.min_qty == e.max_qty);
        seen.fixed_drops += items.iter().filter(|(item, _)| fixed(item)).count() as u32;
    }
    *seen.outcomes.entry(format!("{:?}", fight.outcome)).or_default() += 1;
    for e in &fight.events {
        *seen.kinds.entry(kind(e)).or_default() += 1;
    }
}

#[test]
fn team_fights_match_reference() {
    let mut g = Rng::from_state(0x7ea3);
    let mut seen = Seen::default();
    for seed in 0..3_000u64 {
        check_fight(seed, &mut g, seed % 3 == 0, &mut seen);
    }
    // Every ending and every kind of event shows up often enough to mean something.
    for o in ["Won { side: Players }", "Won { side: Enemies }", "Fled { side: Players }", "Fled { side: Enemies }"] {
        assert!(seen.outcomes.get(o).copied().unwrap_or(0) > 50, "{o}: outcomes {:?}", seen.outcomes);
    }
    assert_eq!(seen.kinds.len(), 16, "kinds seen: {:?}", seen.kinds);
    assert!(seen.dropped > 500, "only {} items dropped", seen.dropped);
    assert!(seen.fixed_drops > 100, "only {} fixed-quantity drops", seen.fixed_drops);
    // `SkillBlocked` is the rarest: an order given before a silence landed
    // mid-round (the tactics themselves never pick a skill while silenced).
    for (kind, n) in &seen.kinds {
        let least = if *kind == "skill blocked" { 20 } else { 50 };
        assert!(*n > least, "only {n} `{kind}`: kinds seen: {:?}", seen.kinds);
    }
}

#[test]
fn team_fights_without_orders_match_reference() {
    // Everyone attacks a random opponent: many target picks, no other actions.
    let mut g = Rng::from_state(0xa77);
    let mut fired = [0; 3];
    for seed in 0..1_000u64 {
        let mut fight = random_fight(seed, &mut g);
        let mut r = TeamRef::new(&fight);
        fight.run();
        while r.outcome == Outcome::Ongoing {
            r.round(&[]);
        }
        assert_eq!((&fight.events, &fight.rng, &fight.outcome), (&r.events, &r.rng, &r.outcome), "seed {seed}");
        for (total, n) in fired.iter_mut().zip(r.fired.get()) {
            *total += n;
        }
    }
    // The reactions were exercised: retreats, panics, braces.
    assert!(fired.iter().all(|&n| n > 50), "retreat, panic, brace fired {fired:?} times");
}

#[test]
fn drawn_team_fights_match_reference() {
    // Fights that reach the round cap: sturdy fighters who cannot hurt each
    // other much, plus a fragile enemy worth xp that dies early. Draws must
    // give no xp; revival and the clearing of ailments still happen.
    let mut draws = 0;
    for seed in 0..40u64 {
        let mut g = Rng::from_state(seed);
        let players = vec![
            fighter(10, &stats(100_000, 1, 0, 3, 0)).with_skill(Skill::Lullaby).with_skill(Skill::VenomStrike),
            fighter(11, &stats(3, 1, 0, 1, 0)),
        ];
        let enemies = vec![
            fighter(20, &stats(100_000, 1, 0, 2, 0)).with_xp(40).with_skill(Skill::ShieldBash),
            fighter(21, &stats(1, 0, 0, 4, 0)).with_xp(15),
        ];
        let policy = if seed % 2 == 0 { DefeatedPlayers::Revive } else { DefeatedPlayers::StayDefeated };
        let rng = Rng::for_stream(seed, StreamId::COMBAT);
        let mut fight = Fight::new(players, enemies, rng).with_defeated_players(policy);
        let mut r = TeamRef::new(&fight);
        while !fight.is_over() {
            let orders = rich_orders(&fight, &mut g, true)
                .into_iter()
                .filter(|o| !matches!(o.action, Action::Flee))
                .collect::<Vec<_>>();
            fight.play_round(&orders).unwrap();
            r.round(&orders);
        }
        assert_eq!(fight.events, r.events, "seed {seed}");
        assert_eq!(TeamRef::new(&fight).all, r.all, "seed {seed}");
        if fight.outcome == Outcome::Draw {
            draws += 1;
            assert!(fight.players.iter().all(|p| p.xp_earned == 0), "seed {seed}");
            assert!(fight.enemies[1].is_defeated(), "seed {seed}: the fragile enemy fell, and still no xp");
        }
    }
    assert!(draws >= 30, "only {draws} draws");
}

#[test]
fn order_checks_match_reference() {
    // Random orders, mostly invalid: unknown or fallen actors, wrong sides,
    // items not carried, skills not known or cooling down. `Fight::check` and
    // `play_round` must agree with the reference on every one.
    let mut g = Rng::from_state(0xc4ec);
    let ids = |f: &Fight| -> Vec<EntityId> { f.players.iter().chain(&f.enemies).map(|x| x.id).collect() };
    let item_ids: Vec<ItemId> = kit::all().into_iter().map(|(id, _)| id).collect();
    let (mut checked, mut at_boundary, mut cooling) = (0u32, 0u32, 0u32);
    for seed in 0..1_000u64 {
        let mut fight = random_fight(seed, &mut g);
        while !fight.is_over() {
            let r = TeamRef::new(&fight);
            let mut everyone = ids(&fight);
            everyone.push(EntityId(999));
            let any = |g: &mut Rng, v: &[EntityId]| v[g.below(v.len() as u64) as usize];
            let target = |g: &mut Rng| if g.below(4) == 0 { None } else { Some(any(g, &everyone)) };
            let mut batch = Vec::new();
            for _ in 0..12 {
                let actor = any(&mut g, &everyone);
                let action = match g.below(5) {
                    0 => Action::Attack { target: target(&mut g) },
                    1 => Action::Defend,
                    2 => Action::Flee,
                    3 => Action::UseItem {
                        item: item_ids[g.below(item_ids.len() as u64) as usize].clone(),
                        target: target(&mut g),
                    },
                    _ => {
                        // Half the time a skill the actor knows, so cooldowns are hit often.
                        let known: Vec<Skill> =
                            fight.fighter(actor).map(|f| f.skills.keys().copied().collect()).unwrap_or_default();
                        let skill = if !known.is_empty() && g.below(2) == 0 {
                            known[g.below(known.len() as u64) as usize]
                        } else {
                            Skill::ALL[g.below(Skill::ALL.len() as u64) as usize]
                        };
                        Action::UseSkill { skill, target: target(&mut g) }
                    }
                };
                let order = Order::new(actor, action);
                assert_eq!(fight.check(&order), r.order_ok(&order), "seed {seed} round {}: {order:?}", fight.round);
                checked += 1;
                if let Action::UseSkill { skill, .. } = &order.action
                    && let Some(f) = fight.fighter(actor)
                    && let Some(&ready) = f.skills.get(skill)
                {
                    at_boundary += u32::from(ready == fight.round + 1 && f.is_active());
                    cooling += u32::from(ready > fight.round + 1 && f.is_active());
                }
                batch.push(order);
            }
            // A batch of three, possibly with duplicates: same verdict, and a
            // rejected round changes nothing.
            let three = &batch[..3];
            let before = fight.clone();
            let mut probe = fight.clone();
            let verdict = probe.play_round(three);
            assert_eq!(verdict, r.round_ok(three), "seed {seed} round {}: {three:?}", fight.round);
            if verdict.is_err() {
                assert_eq!(probe, before);
            }
            let orders = rich_orders(&fight, &mut g, true);
            fight.play_round(&orders).unwrap();
        }
    }
    assert!(checked > 50_000, "only {checked} orders checked");
    assert!(at_boundary > 100, "only {at_boundary} skill orders exactly at the end of a cooldown");
    assert!(cooling > 100, "only {cooling} skill orders during a cooldown");
}

