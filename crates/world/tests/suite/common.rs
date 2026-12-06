//! Shared helpers: the sample world, ids, and a random action script.

use game_contracts::{EntityId, RegionId};
use game_core::Sim;
use game_world::{WorldAction, WorldState};

pub fn r(s: &str) -> RegionId {
    RegionId::new(s).unwrap()
}

pub fn e(n: u64) -> EntityId {
    EntityId(n)
}

/// The sample map (ashford-millbrook 6, ashford-wolfwood 4, millbrook-wolfwood 3).
pub fn world() -> WorldState {
    <WorldState as Sim>::new(7)
}

pub fn spawn(n: u64, region: &str) -> WorldAction {
    WorldAction::Spawn { entity: e(n), region: r(region) }
}

pub fn travel(n: u64, to: &str) -> WorldAction {
    WorldAction::Travel { entity: e(n), to: r(to) }
}

/// Tiny test-only generator (xorshift64*), independent of game-core's streams.
pub struct Gen(u64);

impl Gen {
    pub fn new(seed: u64) -> Gen {
        Gen(seed | 1)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) % n
    }
}

/// `ticks` lists of 0..=3 random actions over entities 1..=6 and the three sample
/// regions plus an unknown one, so many actions are invalid on purpose.
pub fn script(seed: u64, ticks: usize) -> Vec<Vec<WorldAction>> {
    const REGIONS: [&str; 4] = ["ashford", "millbrook", "wolfwood", "nowhere"];
    let mut g = Gen::new(seed);
    (0..ticks)
        .map(|_| {
            (0..g.below(4))
                .map(|_| {
                    let ent = 1 + g.below(6);
                    let reg = REGIONS[g.below(4) as usize];
                    if g.below(4) == 0 { spawn(ent, reg) } else { travel(ent, reg) }
                })
                .collect()
        })
        .collect()
}
