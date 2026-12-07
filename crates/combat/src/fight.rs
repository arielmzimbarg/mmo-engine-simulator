//! The rules of a team fight: 1..=3 players against 1..=5 enemies.
//!
//! Every random draw comes from the fight's COMBAT stream (`StreamId::COMBAT`),
//! in the order listed under "Draw order" below.
//!
//! **Roster order.** All players in the order given to [`Fight::new`], then all
//! enemies in the order given. It breaks speed ties and numbers the candidates
//! of a random target pick.
//!
//! **Active.** A fighter is active while it has hp > 0 and has not fled. Only
//! active fighters take turns or can be targeted. (Stunned or sleeping
//! fighters are active: they can be targeted, they just lose their turns.)
//!
//! A fight is played in rounds. In each round:
//!
//! 1. **Orders.** The caller may give each active fighter (of either side) one
//!    [`Order`]. All orders are checked first (see [`Fight::check`]); if any is
//!    invalid the round is not played and nothing changes, not even the stream.
//!    A fighter without an order acts by its [`Tactics`](crate::Tactics) (see
//!    [`crate::tactics`]): the enemies' AI, or auto-battle for players. It
//!    decides when its turn comes, and the decision draws nothing.
//! 2. **Turn order.** The fighters active at the start of the round, sorted by
//!    `speed`, highest first. Each group of `k >= 2` fighters with equal speed
//!    is shuffled with `k - 1` draws: going through the group's positions in
//!    turn, `rng.below(m)` (with `m` the number of fighters not yet placed)
//!    picks which of them, counted in roster order, takes the position. Groups
//!    are shuffled from the fastest to the slowest. (For two fighters: one
//!    draw `below(2)`, `0` meaning roster order.)
//! 3. **Turns.** Each fighter in turn order that is still active takes its
//!    turn: first its guard (from `Defend`) ends, then its ailments act (see
//!    [`crate::ailments`]: poison may defeat it, stun or sleep may cost the
//!    turn), then it does its action (its order, or what its tactics decide);
//!    at the end of the turn a silence wears down:
//!    - `Attack { target }`: hits the target. If the target is `None`, or is no
//!      longer active, a new one is picked from the active opponents: the only
//!      one, else `rng.below(n)` over the `n` of them in roster order.
//!    - `Defend`: until its next turn, every hit on it deals
//!      `max(1, damage / GUARD_DIVISOR)` (after the crit). Emits `Defended`.
//!    - `UseItem { item, target }`: one unit of `item` is used up; emits
//!      `ItemUsed`. A **supportive** item acts on the target (itself if
//!      `None`, or if the chosen ally is no longer active): it regains the
//!      item's `heal_hp` (capped at its `max_hp`), then the item's `cures` end.
//!      An **offensive** item picks its target as `Attack` does and tries its
//!      infliction on it.
//!    - `Flee`: one draw `rng.below(s + o) < s` escapes, with `s` the fleeing
//!      fighter's speed and `o` the highest speed among the active opponents
//!      (speeds below 1 count as 1). Emits `FleeAttempted`; on success the
//!      fighter is no longer active.
//!    - `UseSkill { skill, target }`: if the fighter was silenced since the
//!      round began, the skill is blocked (`SkillBlocked`, the turn is lost).
//!      Otherwise emits `SkillUsed`; the skill may be used
//!      again from round `r + cooldown` (used in round `r`). What each skill
//!      does, and to whom, is in [`crate::skills`]. Targets are picked as for
//!      `Attack` (one opponent), as for supportive items (one ally), or are
//!      every opponent active when the skill starts, in roster order.
//!
//!    A **hit** makes one crit draw `rng.chance(crit_chance)`, always made, even
//!    when `crit_chance` is 0 or 1. Its damage, step by step:
//!    `base_damage = max(1, attack - defense)`; attacks deal it, skills scale
//!    it; a crit doubles it (saturating); the **affinity** of the target for
//!    the attacker's `element` scales it: weak `* WEAK_DAMAGE_PERCENT / 100`,
//!    resistant `* RESISTANT_DAMAGE_PERCENT / 100` (at least 1, saturating),
//!    neutral unchanged ([`affinity_damage`]); a defending target divides it
//!    ([`guarded_damage`]). A weak or resistant hit first emits `AffinityHit`.
//!    The hit emits `Damage` and lowers the target's hp (saturating at 0);
//!    at 0 hp it also emits `Defeated`, else a sleeping target wakes up, and
//!    a crit or a hit on a weakness **jolts** it: its `jolted` becomes the
//!    larger of itself and this hit's damage (its tactics react to that, see
//!    [`crate::tactics`]; cleared at the end of each of its turns). The hit
//!    points actually removed (not the overkill) add to the attacker's
//!    `damage_dealt`.
//!
//!    After each turn the fight ends as soon as one side has no active
//!    fighter: [`Outcome::Won`] for the other side if all of them are
//!    defeated, else [`Outcome::Fled`] for that side. The remaining turns of
//!    the round are not played.
//! 4. **Round cap.** After [`MAX_ROUNDS`] rounds with both sides still in the
//!    fight, it ends as [`Outcome::Draw`].
//!
//! **End of the fight.** In the round that ends the fight:
//! 1. **Experience**, unless the fight is a draw (a draw gives no XP), is
//!    shared among the surviving players as described in [`crate::xp`]: each
//!    survivor's `xp_earned` is set, and each one with a share above 0 gets an
//!    `XpAwarded` event, in roster order.
//! 2. **Defeated players**, with [`DefeatedPlayers::Revive`], come back with
//!    [`REVIVE_HP`] hit points, in roster order, each with a `Revived` event
//!    (whatever the outcome, a full party wipe included; where they wake up
//!    is the caller's business). With [`DefeatedPlayers::StayDefeated`] (the
//!    default) they stay at 0 hp.
//! 3. **Ailments** of every fighter are removed (no events), unless the
//!    developer chose [`AilmentsAfterFight::Keep`] for this fight.
//!
//! **Loot** is rolled after that, on the game's LOOT stream, when the fight is
//! handed back ([`Fight::finish`]): every enemy defeated during the fight rolls
//! its drop table, in defeat order; enemies that fled drop nothing. Rules in
//! [`crate::loot`]; the drops are in [`FightResult::drops`].
//!
//! None of these steps draws from the stream.
//!
//! **The COMBAT stream across fights.** A fight draws from its own copy of
//! the stream (`rng`), so a snapshot of the fight is complete on its own. To
//! continue a game's COMBAT stream from one fight to the next, take it with
//! [`Fight::begin`] and hand it back with [`Fight::return_stream`] (or
//! [`Fight::finish`], or [`run_fight_in`]): the next fight then starts where
//! this one stopped. Handing it back checks that nothing else drew from the
//! game's COMBAT stream meanwhile (e.g. a second fight begun from the same
//! `Streams`), which would make draws repeat, and panics if something did.
//!
//! **Placeholder numbers** are named constants, to be tuned: [`GUARD_DIVISOR`],
//! [`REVIVE_HP`], the skill numbers in [`crate::skills`], the tactics numbers
//! in [`crate::tactics`], and [`crate::xp::TOP_DAMAGE_BONUS_PERCENT`].
//!
//! **Draw order** per round: the turn-order tie draws, then per turn in turn
//! order:
//! - `Attack`, and hitting skills on one opponent: [target pick], crit, then
//!   for `VenomStrike`/`ShieldBash` the ailment draw if the target is still
//!   active; `Silence`: [target pick], ailment draw;
//! - `Sweep`: one crit per target; `Lullaby`: one ailment draw per target;
//! - offensive item: [target pick], ailment draw;
//! - `Flee`: one draw;
//! - `Defend`, supportive items, `Purify`, `Mend`, lost or blocked turns,
//!   poison, tactics decisions: none. (A `[target pick]` is only made for
//!   `target: None` or a target that fell: orders and `Wild` tactics.)
//!
//! In a 1-vs-1 fight without orders between `Wild` fighters of equal level
//! without skills or items, this is exactly the first version of the rules:
//! one tie draw when speeds are equal, then each fighter attacks.

use crate::skills::{
    Reach, lullaby_sleep, mend_amount, shield_bash_stun, silence_skill, skill_damage, venom_strike_poison,
};
use crate::state::{
    Action, Affinity, Ailment, AilmentsAfterFight, CombatEvent, DefeatedPlayers, Fight, Fighter, Order, Outcome, Side,
    Skill,
};
use crate::xp::split_xp;
use crate::loot::EnemyDrops;
use game_contracts::{DropTable, DropTableId, EntityId, GameEvent};
use game_core::{Rng, StreamId, Streams};
use std::collections::BTreeMap;
use std::fmt;

/// Rounds after which a fight with both sides still in it ends in a draw.
/// Every hit deals at least 1 damage, so a fight without orders between
/// fighters without skills or items, where one side has at most `MAX_ROUNDS`
/// hit points in total, ends with a winner before the cap.
pub const MAX_ROUNDS: u32 = 1_000;

/// Most fighters on the players' side.
pub const MAX_PLAYERS: usize = 3;

/// Most fighters on the enemies' side.
pub const MAX_ENEMIES: usize = 5;

/// A defending fighter takes damage divided by this (at least 1). Placeholder value.
pub const GUARD_DIVISOR: u32 = 2;

/// Hit points of a defeated player revived at the end of a fight
/// ([`DefeatedPlayers::Revive`]). Placeholder value.
pub const REVIVE_HP: u32 = 1;

/// A hit on a weakness deals this percentage of its damage. Placeholder value.
pub const WEAK_DAMAGE_PERCENT: u32 = 150;

/// A hit on a resistance deals this percentage of its damage (at least 1). Placeholder value.
pub const RESISTANT_DAMAGE_PERCENT: u32 = 50;

// Tuning guards: a placeholder set to a value the rules cannot work with
// fails the build instead of the fight.
const _: () = {
    assert!(GUARD_DIVISOR >= 2, "GUARD_DIVISOR must be >= 2, or defending does nothing");
    assert!(REVIVE_HP >= 1, "REVIVE_HP must be >= 1, or revived players are still defeated");
    assert!(WEAK_DAMAGE_PERCENT > 100, "WEAK_DAMAGE_PERCENT must be > 100, or a weakness is none");
    assert!(RESISTANT_DAMAGE_PERCENT < 100, "RESISTANT_DAMAGE_PERCENT must be < 100");
};

/// Damage of one attack before randomness: `max(1, attack - defense)`.
pub fn base_damage(attack: u32, defense: u32) -> u32 {
    attack.saturating_sub(defense).max(1)
}

/// Damage of one attack: base damage, doubled on a crit.
pub fn attack_damage(attack: u32, defense: u32, crit: bool) -> u32 {
    let base = base_damage(attack, defense);
    if crit { base.saturating_mul(2) } else { base }
}

/// Which side acts first this round. Draws from `rng` only on a speed tie.
///
/// The two-fighter case of [`turn_order`]: `turn_order(&[a_speed, b_speed])`
/// starts with `a` exactly when this returns true, with the same draws.
pub fn a_acts_first(a_speed: u32, b_speed: u32, rng: &mut Rng) -> bool {
    match a_speed.cmp(&b_speed) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => rng.below(2) == 0,
    }
}

/// Turn order of fighters with these speeds, given in roster order: indices
/// into `speeds`, fastest first, speed ties shuffled as in the module docs.
/// Draws from `rng` only for ties.
pub fn turn_order(speeds: &[u32], rng: &mut Rng) -> Vec<usize> {
    let mut order: Vec<usize> = (0..speeds.len()).collect();
    // Stable: equal speeds stay in roster order until shuffled.
    order.sort_by(|&i, &j| speeds[j].cmp(&speeds[i]));
    let mut start = 0;
    while start < order.len() {
        let speed = speeds[order[start]];
        let end = start + order[start..].iter().take_while(|&&i| speeds[i] == speed).count();
        for pos in start..end - 1 {
            let pick = pos + rng.below((end - pos) as u64) as usize;
            let chosen = order.remove(pick);
            order.insert(pos, chosen);
        }
        start = end;
    }
    order
}

/// `damage` scaled by an affinity: weak `* WEAK_DAMAGE_PERCENT / 100`,
/// resistant `* RESISTANT_DAMAGE_PERCENT / 100` (both at least 1, saturating),
/// neutral (`None`) unchanged.
pub fn affinity_damage(damage: u32, affinity: Option<Affinity>) -> u32 {
    let percent = match affinity {
        None => return damage,
        Some(Affinity::Weak) => WEAK_DAMAGE_PERCENT,
        Some(Affinity::Resistant) => RESISTANT_DAMAGE_PERCENT,
    };
    let scaled = (u64::from(damage) * u64::from(percent) / 100).max(1);
    u32::try_from(scaled).unwrap_or(u32::MAX)
}

/// Damage taken by a defending fighter: `max(1, damage / GUARD_DIVISOR)`.
pub fn guarded_damage(damage: u32) -> u32 {
    (damage / GUARD_DIVISOR).max(1)
}

/// Why an [`Order`] is invalid. Not state: never stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejection {
    /// The actor is not in this fight.
    UnknownActor,
    /// The actor is defeated or has fled.
    ActorNotActive,
    /// A second order for the same actor in one round.
    DuplicateOrder,
    /// The target is not in this fight.
    UnknownTarget,
    /// The target is on the wrong side: an ally for `Attack`, offensive items
    /// and skills on opponents; an opponent for supportive items and skills on allies.
    WrongSide,
    /// The target is defeated or has fled.
    TargetNotActive,
    /// The actor carries none of this item.
    NoSuchItem,
    /// The actor does not know this skill.
    UnknownSkill,
    /// The skill is cooling down until `ready_round`.
    SkillNotReady { ready_round: u32 },
    /// A target was given for a skill that affects every opponent.
    SkillTakesNoTarget,
    /// The actor is silenced: it cannot use skills.
    Silenced,
}

impl fmt::Display for Rejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Rejection::UnknownActor => write!(f, "the actor is not in this fight"),
            Rejection::ActorNotActive => write!(f, "the actor is defeated or has fled"),
            Rejection::DuplicateOrder => write!(f, "the actor already has an order this round"),
            Rejection::UnknownTarget => write!(f, "the target is not in this fight"),
            Rejection::WrongSide => write!(f, "the target is on the wrong side"),
            Rejection::TargetNotActive => write!(f, "the target is defeated or has fled"),
            Rejection::NoSuchItem => write!(f, "the actor carries none of this item"),
            Rejection::UnknownSkill => write!(f, "the actor does not know this skill"),
            Rejection::SkillNotReady { ready_round } => {
                write!(f, "the skill is cooling down until round {ready_round}")
            }
            Rejection::SkillTakesNoTarget => write!(f, "this skill affects every opponent and takes no target"),
            Rejection::Silenced => write!(f, "the actor is silenced and cannot use skills"),
        }
    }
}

/// Why [`Fight::play_round`] did not play a round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoundError {
    /// The fight is already over.
    FightOver,
    /// `orders[index]` is invalid.
    BadOrder { index: usize, reason: Rejection },
}

impl fmt::Display for RoundError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RoundError::FightOver => write!(f, "the fight is over"),
            RoundError::BadOrder { index, reason } => write!(f, "order {index}: {reason}"),
        }
    }
}

impl std::error::Error for RoundError {}

/// What a hit does, for its damage.
#[derive(Clone, Copy)]
enum Blow {
    Attack,
    Skill(Skill),
}

impl Fight {
    /// A new fight between `players` and `enemies`, drawing from `rng`, which
    /// must be the COMBAT stream (`streams.get(StreamId::COMBAT)`).
    ///
    /// Panics unless there are 1..=[`MAX_PLAYERS`] players and
    /// 1..=[`MAX_ENEMIES`] enemies, all ids are distinct, and every fighter is
    /// active (hp > 0, not fled).
    ///
    /// Fighters may come from an earlier fight: hp, items, resistances,
    /// tactics, skill cooldowns and ailments carry over (ailments are normally
    /// cleared when a fight ends, see [`AilmentsAfterFight`]), while the guard,
    /// `damage_dealt` and `xp_earned` start afresh.
    ///
    /// By default defeated players stay defeated and ailments are cleared when
    /// the fight ends; see [`Fight::with_defeated_players`] and
    /// [`Fight::with_ailments_after_fight`].
    pub fn new(mut players: Vec<Fighter>, mut enemies: Vec<Fighter>, rng: Rng) -> Fight {
        assert!(
            (1..=MAX_PLAYERS).contains(&players.len()),
            "a fight needs 1..={MAX_PLAYERS} players, got {}",
            players.len()
        );
        assert!(
            (1..=MAX_ENEMIES).contains(&enemies.len()),
            "a fight needs 1..={MAX_ENEMIES} enemies, got {}",
            enemies.len()
        );
        let all: Vec<&Fighter> = players.iter().chain(&enemies).collect();
        for (n, f) in all.iter().enumerate() {
            assert!(
                all[..n].iter().all(|g| g.id != f.id),
                "a fighter cannot fight itself or appear twice ({:?})",
                f.id
            );
            assert!(f.is_active(), "fighters must start with hp > 0 and not fled ({:?})", f.id);
        }
        for f in players.iter_mut().chain(&mut enemies) {
            f.guarding = false;
            f.damage_dealt = 0;
            f.xp_earned = 0;
            f.jolted = 0;
        }
        Fight {
            players,
            enemies,
            round: 0,
            stream_start: rng.clone(),
            rng,
            events: Vec::new(),
            outcome: Outcome::Ongoing,
            defeated_players: DefeatedPlayers::StayDefeated,
            ailments_after_fight: AilmentsAfterFight::Clear,
        }
    }

    /// Choose what happens to ailments when the fight ends.
    ///
    /// Panics if the fight has already ended (it would have no effect).
    pub fn with_ailments_after_fight(mut self, policy: AilmentsAfterFight) -> Fight {
        assert!(!self.is_over(), "the fight is over: choose before it ends");
        self.ailments_after_fight = policy;
        self
    }

    /// Choose what happens to defeated players when the fight ends.
    ///
    /// Panics if the fight has already ended (it would have no effect).
    pub fn with_defeated_players(mut self, policy: DefeatedPlayers) -> Fight {
        assert!(!self.is_over(), "the fight is over: choose before it ends");
        self.defeated_players = policy;
        self
    }

    /// A new fight using the COMBAT stream of a fresh game with global `seed`.
    pub fn from_seed(seed: u64, players: Vec<Fighter>, enemies: Vec<Fighter>) -> Fight {
        let rng = Streams::new(seed).get(StreamId::COMBAT).clone();
        Fight::new(players, enemies, rng)
    }

    /// A new fight drawing from the game's COMBAT stream where it stands now.
    /// Hand the stream back with [`Fight::return_stream`] when the fight is
    /// over, so the next fight continues it. Panics as [`Fight::new`].
    pub fn begin(players: Vec<Fighter>, enemies: Vec<Fighter>, streams: &mut Streams) -> Fight {
        let rng = streams.get(StreamId::COMBAT).clone();
        Fight::new(players, enemies, rng)
    }

    /// Hand the stream back: the game's COMBAT stream continues from where
    /// this fight stopped.
    ///
    /// Panics if the fight is not over, or if the game's COMBAT stream is no
    /// longer where this fight took it (something else drew from it, e.g.
    /// another fight begun from the same `Streams`, or this fight was already
    /// handed back): writing back would make those draws repeat.
    pub fn return_stream(&self, streams: &mut Streams) {
        assert!(self.is_over(), "hand the stream back when the fight is over");
        let stream = streams.get(StreamId::COMBAT);
        assert!(
            *stream == self.stream_start,
            "the COMBAT stream moved while this fight held it (another fight or draw, or returned twice): \
             handing it back would repeat draws"
        );
        *stream = self.rng.clone();
    }

    /// The end of a fight begun with [`Fight::begin`]: hands the COMBAT
    /// stream back ([`Fight::return_stream`]), rolls the defeated enemies'
    /// drop tables on the game's LOOT stream ([`Fight::roll_drops`]), and
    /// returns the result with its drops.
    ///
    /// Panics as `return_stream`, or if a defeated enemy's drop table is not
    /// in `tables` (e.g. `DataSet::drops.records`). Both are checked before
    /// anything changes.
    pub fn finish(self, streams: &mut Streams, tables: &BTreeMap<DropTableId, DropTable>) -> FightResult {
        self.check_drop_tables(tables);
        self.return_stream(streams);
        let drops = self.roll_drops(streams.get(StreamId::LOOT), tables);
        FightResult { drops, ..self.into_result() }
    }

    pub fn is_over(&self) -> bool {
        self.outcome != Outcome::Ongoing
    }

    /// The winning side, once the fight is won.
    pub fn winner(&self) -> Option<Side> {
        match self.outcome {
            Outcome::Won { side } => Some(side),
            _ => None,
        }
    }

    /// The fighters of one side, in roster order.
    pub fn team(&self, side: Side) -> &[Fighter] {
        match side {
            Side::Players => &self.players,
            Side::Enemies => &self.enemies,
        }
    }

    pub(crate) fn team_mut(&mut self, side: Side) -> &mut Vec<Fighter> {
        match side {
            Side::Players => &mut self.players,
            Side::Enemies => &mut self.enemies,
        }
    }

    /// The side and team index of fighter `id`.
    pub(crate) fn locate(&self, id: EntityId) -> Option<(Side, usize)> {
        [Side::Players, Side::Enemies]
            .into_iter()
            .find_map(|side| self.team(side).iter().position(|f| f.id == id).map(|i| (side, i)))
    }

    /// Fighter `id`, if it is in this fight.
    pub fn fighter(&self, id: EntityId) -> Option<&Fighter> {
        self.locate(id).map(|(side, i)| &self.team(side)[i])
    }

    /// The side of fighter `id`, if it is in this fight.
    pub fn side_of(&self, id: EntityId) -> Option<Side> {
        self.locate(id).map(|(side, _)| side)
    }

    /// The contract events (`Damage`, `Defeated`, poison as `Damage`); the
    /// others have no contract form.
    pub fn game_events(&self) -> Vec<GameEvent> {
        self.events.iter().filter_map(CombatEvent::to_game_event).collect()
    }

    /// Whether `order` is valid for the next round, on its own. Does not check
    /// for duplicate orders or whether the fight is over ([`Fight::play_round`] does).
    ///
    /// Checked in this order: the actor (in the fight, active); then for an
    /// item: carried, then the target; for a skill: known, not silenced,
    /// cooldown over, then the target.
    pub fn check(&self, order: &Order) -> Result<(), Rejection> {
        let (side, i) = self.locate(order.actor).ok_or(Rejection::UnknownActor)?;
        let actor = &self.team(side)[i];
        if !actor.is_active() {
            return Err(Rejection::ActorNotActive);
        }
        match &order.action {
            Action::Attack { target } => self.check_target(*target, side.other()),
            Action::Defend | Action::Flee => Ok(()),
            Action::UseItem { item, target } => {
                let stock = actor.items.get(item).ok_or(Rejection::NoSuchItem)?;
                let want = if stock.effect.is_offensive() { side.other() } else { side };
                self.check_target(*target, want)
            }
            Action::UseSkill { skill, target } => {
                let ready_round = *actor.skills.get(skill).ok_or(Rejection::UnknownSkill)?;
                if actor.has(Ailment::Silence) {
                    return Err(Rejection::Silenced);
                }
                if ready_round > self.round + 1 {
                    return Err(Rejection::SkillNotReady { ready_round });
                }
                match skill.reach() {
                    Reach::OneOpponent => self.check_target(*target, side.other()),
                    Reach::OneAlly => self.check_target(*target, side),
                    Reach::AllOpponents if target.is_some() => Err(Rejection::SkillTakesNoTarget),
                    Reach::AllOpponents => Ok(()),
                }
            }
        }
    }

    /// A chosen target must be an active fighter of side `want`.
    fn check_target(&self, target: Option<EntityId>, want: Side) -> Result<(), Rejection> {
        let Some(target) = target else { return Ok(()) };
        let (side, i) = self.locate(target).ok_or(Rejection::UnknownTarget)?;
        if side != want {
            return Err(Rejection::WrongSide);
        }
        if !self.team(side)[i].is_active() {
            return Err(Rejection::TargetNotActive);
        }
        Ok(())
    }

    /// Play one round with these orders (see the module docs). On error
    /// nothing changes.
    pub fn play_round(&mut self, orders: &[Order]) -> Result<(), RoundError> {
        if self.is_over() {
            return Err(RoundError::FightOver);
        }
        for (index, order) in orders.iter().enumerate() {
            let bad = |reason| RoundError::BadOrder { index, reason };
            if orders[..index].iter().any(|o| o.actor == order.actor) {
                return Err(bad(Rejection::DuplicateOrder));
            }
            self.check(order).map_err(bad)?;
        }

        self.round += 1;
        let roster: Vec<(Side, usize)> = [Side::Players, Side::Enemies]
            .into_iter()
            .flat_map(|side| {
                let team = self.team(side);
                (0..team.len()).filter(move |&i| team[i].is_active()).map(move |i| (side, i))
            })
            .collect();
        let speeds: Vec<u32> = roster.iter().map(|&(side, i)| self.team(side)[i].stats.speed).collect();
        for k in turn_order(&speeds, &mut self.rng) {
            let (side, i) = roster[k];
            let actor = &self.team(side)[i];
            if !actor.is_active() {
                continue;
            }
            let order = orders.iter().find(|o| o.actor == actor.id).map(|o| o.action.clone());
            self.take_turn(side, i, order);
            self.outcome = self.standing();
            if self.is_over() {
                break;
            }
        }
        if !self.is_over() && self.round >= MAX_ROUNDS {
            self.outcome = Outcome::Draw;
        }
        if self.is_over() {
            self.settle();
        }
        Ok(())
    }

    /// The end of the fight: experience, revival, ailments (see the module docs).
    fn settle(&mut self) {
        if self.outcome != Outcome::Draw {
            self.share_xp();
        }
        if self.defeated_players == DefeatedPlayers::Revive {
            for p in self.players.iter_mut().filter(|p| p.is_defeated()) {
                p.hp = REVIVE_HP;
                self.events.push(CombatEvent::Revived { entity: p.id, hp: REVIVE_HP });
            }
        }
        self.ailments_at_the_end();
    }

    /// The XP of the defeated enemies, shared among the surviving players.
    fn share_xp(&mut self) {
        let pool: u64 = self.enemies.iter().filter(|e| e.is_defeated()).map(|e| u64::from(e.xp)).sum();
        let survivors: Vec<usize> = (0..self.players.len()).filter(|&i| self.players[i].is_active()).collect();
        let damage: Vec<u64> = survivors.iter().map(|&i| self.players[i].damage_dealt).collect();
        for (&i, xp) in survivors.iter().zip(split_xp(pool, &damage)) {
            let p = &mut self.players[i];
            p.xp_earned = xp;
            if xp > 0 {
                self.events.push(CombatEvent::XpAwarded { entity: p.id, xp });
            }
        }
    }

    /// Experience earned in this fight by every player, by id (0 for the
    /// defeated, the fled, everyone after a draw, and everyone while the fight
    /// is still on).
    pub fn xp_earned(&self) -> BTreeMap<EntityId, u64> {
        self.players.iter().map(|p| (p.id, p.xp_earned)).collect()
    }

    /// The result of this fight, once it is over (see [`FightResult`]),
    /// without drops: those need the game's LOOT stream ([`Fight::finish`]).
    pub fn into_result(self) -> FightResult {
        FightResult {
            winner: self.winner(),
            rounds: self.round,
            events: self.game_events(),
            xp: self.xp_earned(),
            rng: self.rng.clone(),
            drops: Vec::new(),
            fight: self,
        }
    }

    /// Play rounds without orders (everyone follows its tactics) until the fight is over.
    pub fn run(&mut self) {
        while !self.is_over() {
            self.play_round(&[]).expect("a round without orders is always valid");
        }
    }

    /// The outcome if the fight stopped now (see "After each turn" in the module docs).
    fn standing(&self) -> Outcome {
        for side in [Side::Players, Side::Enemies] {
            let team = self.team(side);
            if !team.iter().any(Fighter::is_active) {
                return if team.iter().all(Fighter::is_defeated) {
                    Outcome::Won { side: side.other() }
                } else {
                    Outcome::Fled { side }
                };
            }
        }
        Outcome::Ongoing
    }

    /// Fighter `team(side)[i]` takes its turn: guard ends, ailments act, then
    /// its order (checked at the start of the round) or what its tactics
    /// decide, then the end of the turn.
    fn take_turn(&mut self, side: Side, i: usize, order: Option<Action>) {
        self.team_mut(side)[i].guarding = false;
        if self.start_turn(side, i) {
            let action = order.unwrap_or_else(|| self.decide_for(side, i, self.round));
            self.act(side, i, &action);
        }
        self.end_turn(side, i);
        self.team_mut(side)[i].jolted = 0;
    }

    /// Fighter `team(side)[i]` does `action`.
    fn act(&mut self, side: Side, i: usize, action: &Action) {
        let round = self.round;
        let actor = &mut self.team_mut(side)[i];
        let id = actor.id;
        match action {
            Action::Attack { target } => {
                let t = self.pick_opponent(side, *target);
                self.hit(side, i, t, Blow::Attack);
            }
            Action::Defend => {
                actor.guarding = true;
                self.events.push(CombatEvent::Defended { entity: id });
            }
            Action::UseItem { item, target } => {
                let effect = {
                    let stock = actor.items.get_mut(item).expect("checked: item carried");
                    stock.qty -= 1;
                    let effect = stock.effect.clone();
                    if stock.qty == 0 {
                        actor.items.remove(item);
                    }
                    effect
                };
                if let Some(inf) = &effect.inflicts {
                    let t = self.pick_opponent(side, *target);
                    let target = self.team(side.other())[t].id;
                    self.events.push(CombatEvent::ItemUsed { user: id, target, item: item.clone(), healed: 0 });
                    self.inflict(id, side.other(), t, inf);
                } else {
                    let t = self.pick_ally(side, i, *target);
                    let healed = self.heal(side, t, effect.heal_hp);
                    let target = self.team(side)[t].id;
                    self.events.push(CombatEvent::ItemUsed { user: id, target, item: item.clone(), healed });
                    self.cure(side, t, effect.cures.iter().copied());
                }
            }
            Action::Flee => {
                let s = u64::from(actor.stats.speed.max(1));
                let o = self
                    .team(side.other())
                    .iter()
                    .filter(|f| f.is_active())
                    .map(|f| u64::from(f.stats.speed.max(1)))
                    .max()
                    .expect("the fight is not over, so an opponent is active");
                let escaped = self.rng.below(s + o) < s;
                self.team_mut(side)[i].fled = escaped;
                self.events.push(CombatEvent::FleeAttempted { entity: id, escaped });
            }
            Action::UseSkill { skill, .. } if actor.has(Ailment::Silence) => {
                self.events.push(CombatEvent::SkillBlocked { entity: id, skill: *skill });
            }
            Action::UseSkill { skill, target } => {
                let ready = round.saturating_add(skill.cooldown());
                actor.skills.insert(*skill, ready);
                self.events.push(CombatEvent::SkillUsed { user: id, skill: *skill });
                self.use_skill(side, i, *skill, *target);
            }
        }
    }

    /// What `skill` does, used by `team(side)[i]` (see [`crate::skills`]).
    fn use_skill(&mut self, side: Side, i: usize, skill: Skill, target: Option<EntityId>) {
        let actor = &self.team(side)[i];
        let (id, attack) = (actor.id, actor.stats.attack);
        match skill.reach() {
            Reach::OneOpponent => {
                let t = self.pick_opponent(side, target);
                if skill.hits() {
                    self.hit(side, i, t, Blow::Skill(skill));
                }
                let inflicts = match skill {
                    Skill::VenomStrike => Some(venom_strike_poison(attack)),
                    Skill::ShieldBash => Some(shield_bash_stun()),
                    Skill::Silence => Some(silence_skill()),
                    _ => None,
                };
                if let Some(inf) = inflicts
                    && self.team(side.other())[t].is_active()
                {
                    self.inflict(id, side.other(), t, &inf);
                }
            }
            Reach::AllOpponents => {
                let targets: Vec<usize> =
                    (0..self.team(side.other()).len()).filter(|&t| self.team(side.other())[t].is_active()).collect();
                for t in targets {
                    match skill {
                        Skill::Lullaby => self.inflict(id, side.other(), t, &lullaby_sleep()),
                        _ => self.hit(side, i, t, Blow::Skill(skill)),
                    }
                }
            }
            Reach::OneAlly => {
                let t = self.pick_ally(side, i, target);
                match skill {
                    Skill::Mend => {
                        let amount = self.heal(side, t, mend_amount(self.team(side)[t].stats.max_hp));
                        let target = self.team(side)[t].id;
                        self.events.push(CombatEvent::Healed { healer: id, target, amount });
                    }
                    _ => self.cure(side, t, Ailment::ALL),
                }
            }
        }
    }

    /// The index, in the actor's own team, of the ally a supportive action by
    /// `team(side)[i]` aims at: `target` if still active, else the actor itself.
    fn pick_ally(&self, side: Side, i: usize, target: Option<EntityId>) -> usize {
        let team = self.team(side);
        target.and_then(|t| team.iter().position(|f| f.id == t && f.is_active())).unwrap_or(i)
    }

    /// `team(side)[t]` regains up to `amount` hit points, capped at its max
    /// hp. Returns the hit points restored.
    fn heal(&mut self, side: Side, t: usize, amount: u32) -> u32 {
        let target = &mut self.team_mut(side)[t];
        let healed = amount.min(target.stats.max_hp.saturating_sub(target.hp));
        target.hp += healed;
        healed
    }

    /// The index, in the opposing team, of the fighter hit by a side-`side`
    /// actor aiming at `target`: the target if it is still active, else a
    /// random active opponent (a draw only if there are several).
    fn pick_opponent(&mut self, side: Side, target: Option<EntityId>) -> usize {
        let opponents = match side {
            Side::Players => &self.enemies,
            Side::Enemies => &self.players,
        };
        if let Some(t) = target.and_then(|t| opponents.iter().position(|f| f.id == t && f.is_active())) {
            return t;
        }
        let active: Vec<usize> = (0..opponents.len()).filter(|&t| opponents[t].is_active()).collect();
        match active.len() {
            0 => unreachable!("the fight is not over, so an opponent is active"),
            1 => active[0],
            n => active[self.rng.below(n as u64) as usize],
        }
    }

    /// One hit by `team(side)[i]` on `team(side.other())[t]`; a sleeping
    /// target that survives wakes up.
    fn hit(&mut self, side: Side, i: usize, t: usize, blow: Blow) {
        let attacker = &self.team(side)[i];
        let (by, attack, element) = (attacker.id, attacker.stats.attack, attacker.element);
        let crit = self.rng.chance(attacker.stats.crit_chance);
        let target = &mut self.team_mut(side.other())[t];
        let (defense, affinity) = (target.stats.defense, target.affinity(element));
        let mut amount = match blow {
            Blow::Attack => attack_damage(attack, defense, crit),
            Blow::Skill(skill) => skill_damage(skill, attack, defense, crit),
        };
        amount = affinity_damage(amount, affinity);
        if target.guarding {
            amount = guarded_damage(amount);
        }
        let removed = amount.min(target.hp);
        target.hp -= removed;
        let (entity, defeated) = (target.id, target.is_defeated());
        if !defeated && (crit || affinity == Some(Affinity::Weak)) {
            target.jolted = target.jolted.max(amount);
        }
        let attacker = &mut self.team_mut(side)[i];
        attacker.damage_dealt = attacker.damage_dealt.saturating_add(u64::from(removed));
        if let Some(affinity) = affinity {
            self.events.push(CombatEvent::AffinityHit { attacker: by, target: entity, element, affinity });
        }
        self.events.push(CombatEvent::Damage { attacker: by, target: entity, amount, crit });
        if defeated {
            self.events.push(CombatEvent::Defeated { entity, by });
        } else {
            self.end_ailment(side.other(), t, Ailment::Sleep);
        }
    }
}

/// The result of a whole fight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FightResult {
    /// `None` unless a side won (a draw, or a side fled).
    pub winner: Option<Side>,
    /// Rounds played.
    pub rounds: u32,
    /// The contract events (`Damage`, `Defeated`).
    pub events: Vec<GameEvent>,
    /// Experience earned by every player, by id (0 for a player who was
    /// defeated or fled). See [`crate::xp`].
    pub xp: BTreeMap<EntityId, u64>,
    /// The COMBAT stream where the fight left it: the next fight continues
    /// from here (see "The COMBAT stream across fights" in the module docs).
    pub rng: Rng,
    /// What each defeated enemy dropped, in defeat order ([`crate::loot`]).
    /// Filled by [`Fight::finish`] / [`run_fight_in`]; empty from
    /// [`Fight::into_result`] and [`run_fight`], which have no LOOT stream.
    pub drops: Vec<EnemyDrops>,
    /// The final state (fighters, outcome, every combat event).
    pub fight: Fight,
}

/// Run a fight without orders (everyone attacks) to completion, drawing from
/// `rng` (the COMBAT stream). Defeated players stay defeated; for the other
/// choice, build the fight with [`Fight::with_defeated_players`], then
/// [`Fight::run`] and [`Fight::into_result`].
pub fn run_fight(players: Vec<Fighter>, enemies: Vec<Fighter>, rng: Rng) -> FightResult {
    let mut fight = Fight::new(players, enemies, rng);
    fight.run();
    fight.into_result()
}

/// Run a fight without orders to completion in a game: [`Fight::begin`] on
/// its COMBAT stream, [`Fight::run`], then [`Fight::finish`] (stream handed
/// back, drops rolled on its LOOT stream from `tables`).
pub fn run_fight_in(
    players: Vec<Fighter>,
    enemies: Vec<Fighter>,
    streams: &mut Streams,
    tables: &BTreeMap<DropTableId, DropTable>,
) -> FightResult {
    let mut fight = Fight::begin(players, enemies, streams);
    fight.run();
    fight.finish(streams, tables)
}
