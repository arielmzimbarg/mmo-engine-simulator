//! Combat state types. All declared with `canon_struct!`/`canon_enum!`, so every
//! field is checksummed and snapshotted. The rules that change them are in
//! [`crate::fight`].

use game_contracts::{DropTableId, Enemy, EntityId, GameEvent, Item, ItemId, ItemKind, StatBlock};
use game_core::{Fixed, Rng, canon_enum, canon_struct};
use std::collections::{BTreeMap, BTreeSet};

canon_struct! {
    /// Combat stats, a field-for-field mirror of the contract [`StatBlock`].
    ///
    /// The mirror exists because `StatBlock` has no `Canon` impl, so it cannot
    /// sit inside checksummed state. Convert with `Stats::from(&stat_block)`.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Stats {
        /// Maximum hit points (points, >= 1).
        pub max_hp: u32,
        /// Attack (points).
        pub attack: u32,
        /// Defense (points).
        pub defense: u32,
        /// Speed; higher acts first (points).
        pub speed: u32,
        /// Chance of a critical hit per attack (fraction 0..=1).
        pub crit_chance: Fixed,
    }
}

impl From<&StatBlock> for Stats {
    fn from(s: &StatBlock) -> Stats {
        Stats {
            max_hp: s.max_hp,
            attack: s.attack,
            defense: s.defense,
            speed: s.speed,
            crit_chance: s.crit_chance,
        }
    }
}

canon_enum! {
    /// A special move. Effects and cooldowns are in the [`crate::fight`] docs.
    /// Append variants only (tags are positions).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub enum Skill {
        /// One opponent, base damage times [`POWER_STRIKE_MULTIPLIER`](crate::POWER_STRIKE_MULTIPLIER).
        PowerStrike,
        /// Every opponent still in the fight, base damage divided by
        /// [`SWEEP_DIVISOR`](crate::SWEEP_DIVISOR) each.
        Sweep,
        /// One opponent, normal damage, then a chance to poison it.
        VenomStrike,
        /// One opponent, base damage divided by [`SHIELD_BASH_DIVISOR`](crate::SHIELD_BASH_DIVISOR),
        /// then a chance to stun it.
        ShieldBash,
        /// No damage: a chance to put every opponent still in the fight to sleep.
        Lullaby,
        /// Cures every ailment of one ally (or itself).
        Purify,
        /// Heals one ally (or itself) by [`MEND_HEAL_PERCENT`](crate::MEND_HEAL_PERCENT)
        /// of the ally's max hp.
        Mend,
        /// No damage: a chance to silence one opponent (it cannot use skills).
        Silence,
    }
}

canon_enum! {
    /// A status effect that hinders a fighter for some of its turns. Rules in
    /// [`crate::ailments`]. Append variants only (tags are positions).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub enum Ailment {
        /// Loses `power` hit points at the start of each of its turns.
        Poison,
        /// Loses its turns; hits do not end it.
        Stun,
        /// Loses its turns; any hit wakes it up.
        Sleep,
        /// Cannot use skills (other actions are fine).
        Silence,
    }
}

impl Ailment {
    /// Every ailment, in tag order (the order cures and events follow).
    pub const ALL: [Ailment; 4] = [Ailment::Poison, Ailment::Stun, Ailment::Sleep, Ailment::Silence];
}

canon_enum! {
    /// How a fighter acts when it has no [`Order`] for the round: a difficulty
    /// level for enemies, auto-battle for players. Rules in [`crate::tactics`].
    /// Append variants only (tags are positions).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub enum Tactics {
        /// Attacks a random opponent (the behaviour of the first versions; for beasts).
        Wild,
        /// Attacks the opponent with the fewest hit points; never uses skills or items.
        Easy,
        /// Heals low allies, uses area and ailment skills and items sensibly,
        /// attacks the opponent it can defeat in the fewest hits. The default.
        Normal,
        /// Normal, plus counterplay: silences opponents about to use a skill,
        /// frees allies from ailments, finishes with plain attacks, hunts
        /// healers, and does not wake sleepers.
        Hard,
    }
}

canon_struct! {
    /// An ailment a fighter suffers from.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Affliction {
        /// The fighter's turns it still lasts (>= 1).
        pub turns: u32,
        /// Poison: hit points lost per turn. 0 for the other ailments.
        pub power: u32,
        /// Who applied it (credited with poison damage and defeats).
        pub source: EntityId,
    }
}

canon_struct! {
    /// An attempt to afflict a target: `chance` (before the target's
    /// resistance) to give it `ailment` for `turns` of its turns.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Infliction {
        pub ailment: Ailment,
        /// Chance before resistance (fraction 0..=1).
        pub chance: Fixed,
        /// The target's turns it lasts (>= 1).
        pub turns: u32,
        /// Poison: hit points lost per turn (>= 1). 0 for the other ailments.
        pub power: u32,
    }
}

canon_struct! {
    /// What one unit of a consumable does. Either **supportive** (heals and/or
    /// cures an ally) or **offensive** (inflicts an ailment on an opponent),
    /// never both.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ItemEffect {
        /// Hit points restored (points; capped at the target's max hp).
        pub heal_hp: u32,
        /// Ailments removed from the target.
        pub cures: BTreeSet<Ailment>,
        /// Ailment inflicted on the target; makes the item offensive.
        pub inflicts: Option<Infliction>,
    }
}

impl ItemEffect {
    /// The effect of a contract consumable: it heals the item's `heal_hp`.
    /// Add cures or an infliction with [`ItemEffect::curing`] and [`ItemEffect::inflicting`].
    ///
    /// Panics if `item` is not a consumable.
    pub fn from_item(item: &Item) -> ItemEffect {
        assert!(item.kind == ItemKind::Consumable, "`{}` is not a consumable", item.id);
        ItemEffect { heal_hp: item.heal_hp, cures: BTreeSet::new(), inflicts: None }
    }

    /// Also cures `ailment`.
    pub fn curing(mut self, ailment: Ailment) -> ItemEffect {
        self.cures.insert(ailment);
        self
    }

    /// Makes the item offensive: it inflicts `infliction` on an opponent.
    pub fn inflicting(mut self, infliction: Infliction) -> ItemEffect {
        self.inflicts = Some(infliction);
        self
    }

    /// Offensive items target an opponent; the others an ally.
    pub fn is_offensive(&self) -> bool {
        self.inflicts.is_some()
    }
}

canon_struct! {
    /// Units of one consumable a fighter carries into a fight.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Consumable {
        /// What one unit does.
        pub effect: ItemEffect,
        /// Units left (count, >= 1; an item used up is removed from the pouch).
        pub qty: u32,
    }
}

canon_struct! {
    /// One combatant: who it is, its stats, its current hit points, what it
    /// brought into the fight, and what it got out of it.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Fighter {
        pub id: EntityId,
        pub stats: Stats,
        /// Current hit points (points, 0..=max_hp). 0 = defeated.
        pub hp: u32,
        /// Defending: damage taken is halved until this fighter's next turn.
        pub guarding: bool,
        /// Escaped the fight: no longer acts and cannot be targeted.
        pub fled: bool,
        /// Consumables usable in combat, by item. Never holds a `qty` of 0.
        pub items: BTreeMap<ItemId, Consumable>,
        /// Known skills, each with the first round it may be used in
        /// (0 = ready from the start).
        pub skills: BTreeMap<Skill, u32>,
        /// Experience granted to the surviving players when this fighter is
        /// defeated (points; enemies only, ignored for players).
        pub xp: u32,
        /// Hit points this fighter removed in this fight (points; overkill not
        /// counted). Decides the top-damage XP bonus. Reset by `Fight::new`.
        pub damage_dealt: u64,
        /// Experience earned in this fight (points; players only), set when
        /// the fight ends. Reset by `Fight::new`.
        pub xp_earned: u64,
        /// Ailments suffered now. Kept by `Fight::new` (normally empty: ailments
        /// are cleared when a fight ends, see [`AilmentsAfterFight`]).
        pub ailments: BTreeMap<Ailment, Affliction>,
        /// Resistance to each ailment (fraction 0..=1; missing = 0, 1 = immune).
        pub resist: BTreeMap<Ailment, Fixed>,
        /// How it acts without an order ([`Tactics::Normal`] unless set).
        pub tactics: Tactics,
        /// Level (>= 1; 1 unless set). Enemies: the contract `Enemy::level`.
        /// Fighters flee opponents far above them ([`crate::tactics`]).
        pub level: u32,
        /// The element of its attacks and hitting skills ([`Element::Physical`] unless set).
        pub element: Element,
        /// How it takes hits of each element (missing = neutral).
        pub affinities: BTreeMap<Element, Affinity>,
        /// Damage of the worst critical or weakness hit it took since its
        /// last turn (0 = none); cleared at the end of each of its turns. Its
        /// tactics react to it ([`crate::tactics`]).
        pub jolted: u32,
        /// The drop table it rolls when defeated (enemies; `None` = drops
        /// nothing). The contract `Enemy::drops`; see [`crate::loot`].
        pub drop_table: Option<DropTableId>,
    }
}

impl Fighter {
    /// A fighter at full health, with no items and no skills.
    pub fn new(id: EntityId, stats: &StatBlock) -> Fighter {
        let stats = Stats::from(stats);
        Fighter {
            id,
            hp: stats.max_hp,
            stats,
            guarding: false,
            fled: false,
            items: BTreeMap::new(),
            skills: BTreeMap::new(),
            xp: 0,
            damage_dealt: 0,
            xp_earned: 0,
            ailments: BTreeMap::new(),
            resist: BTreeMap::new(),
            tactics: Tactics::Normal,
            level: 1,
            element: Element::Physical,
            affinities: BTreeMap::new(),
            jolted: 0,
            drop_table: None,
        }
    }

    /// Set the drop table it rolls when defeated.
    pub fn with_drop_table(mut self, table: DropTableId) -> Fighter {
        self.drop_table = Some(table);
        self
    }

    /// Set its level (panics if 0).
    pub fn with_level(mut self, level: u32) -> Fighter {
        assert!(level >= 1, "levels start at 1");
        self.level = level;
        self
    }

    /// Set the element of its attacks and hitting skills (e.g. a fire sword).
    pub fn with_element(mut self, element: Element) -> Fighter {
        self.element = element;
        self
    }

    /// Make it weak to, or resistant to, hits of `element`.
    pub fn with_affinity(mut self, element: Element, affinity: Affinity) -> Fighter {
        self.affinities.insert(element, affinity);
        self
    }

    /// How it takes hits of `element` (`None` = neutral).
    pub fn affinity(&self, element: Element) -> Option<Affinity> {
        self.affinities.get(&element).copied()
    }

    /// Set how it acts without an order (e.g. an enemy's difficulty).
    pub fn with_tactics(mut self, tactics: Tactics) -> Fighter {
        self.tactics = tactics;
        self
    }

    /// An enemy of type `enemy` at full health, at the type's `level`,
    /// granting the type's `xp` and rolling the type's drop table when defeated.
    pub fn from_enemy(id: EntityId, enemy: &Enemy) -> Fighter {
        Fighter::new(id, &enemy.stats).with_xp(enemy.xp).with_level(enemy.level).with_drop_table(enemy.drops.clone())
    }

    /// Set the experience granted when this fighter is defeated.
    pub fn with_xp(mut self, xp: u32) -> Fighter {
        self.xp = xp;
        self
    }

    /// Add `qty` units of a contract consumable that heals its `heal_hp`
    /// (e.g. from the character's inventory). After the fight, `items` holds
    /// what is left. For cures or ailments, use [`Fighter::with_item_effect`].
    ///
    /// Panics if `item` is not a consumable, or `qty` is 0.
    pub fn with_item(self, item: &Item, qty: u32) -> Fighter {
        self.with_item_effect(item.id.clone(), ItemEffect::from_item(item), qty)
    }

    /// Add `qty` units of item `id`, doing `effect` per unit.
    ///
    /// Panics if `qty` is 0; if the effect is both offensive and supportive;
    /// if an infliction has a chance outside 0..=1, 0 turns, or (poison) 0
    /// power; or if the fighter already carries `id` with a different effect.
    pub fn with_item_effect(mut self, id: ItemId, effect: ItemEffect, qty: u32) -> Fighter {
        assert!(qty > 0, "cannot carry 0 `{id}`");
        if let Some(inf) = &effect.inflicts {
            assert!(effect.heal_hp == 0 && effect.cures.is_empty(), "`{id}` cannot both hinder and help");
            assert_valid_infliction(inf);
        }
        let slot = self.items.entry(id.clone()).or_insert(Consumable { effect: effect.clone(), qty: 0 });
        assert!(slot.effect == effect, "`{id}` is already carried with another effect");
        slot.qty = slot.qty.checked_add(qty).expect("item count overflow");
        self
    }

    /// Set the resistance to `ailment` (fraction 0..=1; 1 = immune).
    ///
    /// Panics if `resist` is outside 0..=1.
    pub fn with_resistance(mut self, ailment: Ailment, resist: Fixed) -> Fighter {
        assert!((Fixed::ZERO..=Fixed::ONE).contains(&resist), "resistance must be in 0..=1, got {resist}");
        self.resist.insert(ailment, resist);
        self
    }

    /// Whether it suffers from `ailment`.
    pub fn has(&self, ailment: Ailment) -> bool {
        self.ailments.contains_key(&ailment)
    }

    /// Resistance to `ailment` (0 if none was set).
    pub fn resistance(&self, ailment: Ailment) -> Fixed {
        self.resist.get(&ailment).copied().unwrap_or(Fixed::ZERO)
    }

    /// Learn a skill, ready from the first round.
    pub fn with_skill(mut self, skill: Skill) -> Fighter {
        self.skills.insert(skill, 0);
        self
    }

    pub fn is_defeated(&self) -> bool {
        self.hp == 0
    }

    /// Still in the fight: not defeated and not fled. Only active fighters act
    /// or can be targeted.
    pub fn is_active(&self) -> bool {
        !self.is_defeated() && !self.fled
    }

    /// Units of `item` left.
    pub fn item_qty(&self, item: &ItemId) -> u32 {
        self.items.get(item).map_or(0, |c| c.qty)
    }
}

canon_enum! {
    /// The two sides of a fight.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub enum Side {
        Players,
        Enemies,
    }
}

canon_enum! {
    /// What happens to defeated players when the fight ends. The developer's
    /// choice, per fight ([`Fight::with_defeated_players`](crate::Fight::with_defeated_players)).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum DefeatedPlayers {
        /// They stay at 0 hp: something else must revive them. The default.
        StayDefeated,
        /// They come back with [`REVIVE_HP`](crate::REVIVE_HP) hit points,
        /// after the experience is shared (so they still earn none).
        Revive,
    }
}

/// Panics unless `inf` is usable: chance in 0..=1, turns >= 1, poison power >= 1.
pub(crate) fn assert_valid_infliction(inf: &Infliction) {
    assert!((Fixed::ZERO..=Fixed::ONE).contains(&inf.chance), "infliction chance must be in 0..=1");
    assert!(inf.turns >= 1, "an ailment lasts at least 1 turn");
    assert!(inf.ailment != Ailment::Poison || inf.power >= 1, "poison needs power >= 1");
}

canon_enum! {
    /// The element of a hit. Append variants only (tags are positions).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub enum Element {
        Physical,
        Fire,
        Ice,
        Lightning,
    }
}

canon_enum! {
    /// How a fighter takes hits of one element (neutral when none is set).
    /// Multipliers in [`crate::fight`]. Append variants only.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub enum Affinity {
        /// Takes more damage ([`WEAK_DAMAGE_PERCENT`](crate::WEAK_DAMAGE_PERCENT)); a
        /// "negative" affinity. Being hit on it jolts the fighter.
        Weak,
        /// Takes less damage ([`RESISTANT_DAMAGE_PERCENT`](crate::RESISTANT_DAMAGE_PERCENT)).
        Resistant,
    }
}

canon_enum! {
    /// What happens to ailments when a fight ends. The developer's choice, per
    /// fight ([`Fight::with_ailments_after_fight`](crate::Fight::with_ailments_after_fight)).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum AilmentsAfterFight {
        /// Every fighter's ailments are removed (no events). The default.
        Clear,
        /// Ailments stay as they are in the final state; fighters carried into
        /// the next fight bring them along (a revived player may still be
        /// poisoned, asleep...). Ticking them outside combat is up to the caller.
        Keep,
    }
}

impl Side {
    pub fn other(self) -> Side {
        match self {
            Side::Players => Side::Enemies,
            Side::Enemies => Side::Players,
        }
    }
}

canon_enum! {
    /// What a fighter does on its turn. A fighter without an [`Order`] in a
    /// round acts by its [`Tactics`].
    /// Append variants only (tags are positions).
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Action {
        /// Hit one opponent. `None`: an opponent is picked at random.
        Attack { target: Option<EntityId> },
        /// Halve damage taken until this fighter's next turn.
        Defend,
        /// Use one unit of a carried consumable. Supportive items: on an ally
        /// (`None`: on itself). Offensive items: on an opponent (`None`: a
        /// random one, as for `Attack`).
        UseItem { item: ItemId, target: Option<EntityId> },
        /// Try to leave the fight.
        Flee,
        /// Use a known skill that is off cooldown. `target`: as for `Attack`
        /// for skills on one opponent; as for a supportive item for skills on
        /// one ally; must be `None` for skills on every opponent.
        UseSkill { skill: Skill, target: Option<EntityId> },
    }
}

canon_struct! {
    /// An instruction for one fighter for one round.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Order {
        pub actor: EntityId,
        pub action: Action,
    }
}

impl Order {
    pub fn new(actor: EntityId, action: Action) -> Order {
        Order { actor, action }
    }
}

canon_enum! {
    /// Something that happened in a fight. `Damage` and `Defeated` mirror the
    /// contract [`GameEvent`] (which has no `Canon` impl), and `PoisonDamage`
    /// becomes a contract `Damage`; the others have no contract counterpart
    /// yet. Convert with [`CombatEvent::to_game_event`].
    /// Append variants only (tags are positions).
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum CombatEvent {
        /// Damage dealt (hit points, after defense, skill, crit and guard; not
        /// capped at the target's remaining hp).
        Damage { attacker: EntityId, target: EntityId, amount: u32, crit: bool },
        /// `entity` reached 0 hit points from a hit by `by`.
        Defeated { entity: EntityId, by: EntityId },
        /// `entity` defends until its next turn.
        Defended { entity: EntityId },
        /// `user` used one `item` on `target`, which regained `healed` hit
        /// points (capped at its max hp, so possibly 0).
        ItemUsed { user: EntityId, target: EntityId, item: ItemId, healed: u32 },
        /// `entity` tried to flee; `escaped` says whether it left the fight.
        FleeAttempted { entity: EntityId, escaped: bool },
        /// `user` used `skill`; its `Damage` events follow.
        SkillUsed { user: EntityId, skill: Skill },
        /// At the end of the fight, surviving player `entity` earned `xp`
        /// experience points (only emitted when `xp > 0`).
        XpAwarded { entity: EntityId, xp: u64 },
        /// At the end of the fight, defeated player `entity` came back with
        /// `hp` hit points ([`DefeatedPlayers::Revive`]).
        Revived { entity: EntityId, hp: u32 },
        /// `source` gave `target` `ailment`, which now lasts `turns` of its turns.
        AilmentApplied { source: EntityId, target: EntityId, ailment: Ailment, turns: u32 },
        /// `source` tried to give `target` `ailment`, and the roll failed.
        AilmentResisted { source: EntityId, target: EntityId, ailment: Ailment },
        /// `entity` no longer suffers from `ailment` (ran out, cured, or woken by a hit).
        AilmentEnded { entity: EntityId, ailment: Ailment },
        /// `target` lost `amount` hit points to poison from `source`, at the
        /// start of its turn. A contract `Damage` (not a crit) from `source`.
        PoisonDamage { source: EntityId, target: EntityId, amount: u32 },
        /// `entity` lost its turn (stunned or asleep).
        TurnLost { entity: EntityId },
        /// `healer` restored `amount` hit points to `target` with a skill
        /// (capped at its max hp, so possibly 0).
        Healed { healer: EntityId, target: EntityId, amount: u32 },
        /// `entity` was silenced when its turn came and could not use `skill`:
        /// the turn is lost and the skill does not go on cooldown.
        SkillBlocked { entity: EntityId, skill: Skill },
        /// The next `Damage` (from `attacker` on `target`) is of `element`,
        /// which `target` is weak to or resists.
        AffinityHit { attacker: EntityId, target: EntityId, element: Element, affinity: Affinity },
    }
}

impl CombatEvent {
    /// The contract event, for events the contracts can express (`Damage`,
    /// `Defeated`, and `PoisonDamage` as a `Damage`).
    pub fn to_game_event(&self) -> Option<GameEvent> {
        match *self {
            CombatEvent::Damage { attacker, target, amount, crit } => {
                Some(GameEvent::Damage { attacker, target, amount, crit })
            }
            CombatEvent::Defeated { entity, by } => Some(GameEvent::Defeated { entity, by }),
            CombatEvent::PoisonDamage { source, target, amount } => {
                Some(GameEvent::Damage { attacker: source, target, amount, crit: false })
            }
            CombatEvent::Defended { .. }
            | CombatEvent::ItemUsed { .. }
            | CombatEvent::FleeAttempted { .. }
            | CombatEvent::SkillUsed { .. }
            | CombatEvent::XpAwarded { .. }
            | CombatEvent::Revived { .. }
            | CombatEvent::AilmentApplied { .. }
            | CombatEvent::AilmentResisted { .. }
            | CombatEvent::AilmentEnded { .. }
            | CombatEvent::TurnLost { .. }
            | CombatEvent::Healed { .. }
            | CombatEvent::SkillBlocked { .. }
            | CombatEvent::AffinityHit { .. } => None,
        }
    }
}

canon_enum! {
    /// Where a fight stands.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Outcome {
        /// Still running.
        Ongoing,
        /// Every fighter of the other side was defeated.
        Won { side: Side },
        /// The round cap was reached with both sides still in the fight.
        Draw,
        /// `side` left the fight: none of its fighters is active and at least
        /// one of them fled (the rest were defeated).
        Fled { side: Side },
    }
}

canon_struct! {
    /// A fight between a team of players and a team of enemies. The order of
    /// each team (players first, then enemies) is the *roster order*: it breaks
    /// speed ties and orders random target picks.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Fight {
        /// 1..=[`MAX_PLAYERS`](crate::MAX_PLAYERS) fighters.
        pub players: Vec<Fighter>,
        /// 1..=[`MAX_ENEMIES`](crate::MAX_ENEMIES) fighters.
        pub enemies: Vec<Fighter>,
        /// Rounds completed so far (0 before the first round).
        pub round: u32,
        /// The COMBAT random stream (`StreamId::COMBAT`).
        pub rng: Rng,
        /// Every event emitted, in order.
        pub events: Vec<CombatEvent>,
        pub outcome: Outcome,
        /// What happens to defeated players when the fight ends.
        pub defeated_players: DefeatedPlayers,
        /// What happens to ailments when the fight ends.
        pub ailments_after_fight: AilmentsAfterFight,
        /// The stream's state when the fight took it (`rng` at the start): the
        /// check that nothing else drew from it before it is handed back
        /// ([`Fight::return_stream`](crate::Fight::return_stream)).
        pub stream_start: Rng,
    }
}
