//! Test-only simulation exercising every core piece. Not a game feature.

use game_core::canon::{Canon, DecodeError, Reader};
use game_core::{Fixed, Money, Rng, Sim, StreamId, Streams, canon_struct};
use std::collections::BTreeMap;

canon_struct! {
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ToySim {
        pub tick: u64,
        pub streams: Streams,
        pub balances: BTreeMap<u32, Money>,
        pub price: Fixed,
        pub log: Vec<(u64, u32)>,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToyAction {
    Transfer { from: u32, to: u32, amount: Money },
    Shock(u32),
}

// Hand-written enum impl: exhaustive match, every field bound (CLAUDE.md rule).
impl Canon for ToyAction {
    fn encode(&self, out: &mut Vec<u8>) {
        match self {
            ToyAction::Transfer { from, to, amount } => {
                0u8.encode(out);
                from.encode(out);
                to.encode(out);
                amount.encode(out);
            }
            ToyAction::Shock(n) => {
                1u8.encode(out);
                n.encode(out);
            }
        }
    }
    fn decode(r: &mut Reader<'_>) -> Result<Self, DecodeError> {
        let at = r.pos();
        match u8::decode(r)? {
            0 => Ok(ToyAction::Transfer {
                from: u32::decode(r)?,
                to: u32::decode(r)?,
                amount: Money::decode(r)?,
            }),
            1 => Ok(ToyAction::Shock(u32::decode(r)?)),
            t => Err(DecodeError { at, what: format!("bad ToyAction tag {t}") }),
        }
    }
    fn schema(out: &mut String) {
        out.push_str("ToyAction{Transfer{from:u32;to:u32;amount:Money;}Shock(u32)}");
    }
}

pub const ACCOUNTS: u32 = 5;

impl Sim for ToySim {
    type Action = ToyAction;

    fn new(seed: u64) -> Self {
        ToySim {
            tick: 0,
            streams: Streams::new(seed),
            balances: (0..ACCOUNTS).map(|a| (a, Money::from_cents(100_000))).collect(),
            price: Fixed::ONE,
            log: Vec::new(),
        }
    }

    fn tick(&mut self, actions: &[ToyAction]) {
        self.tick += 1;
        for a in actions {
            match a {
                ToyAction::Transfer { from, to, amount } => {
                    let have = self.balances[from];
                    if have >= *amount {
                        *self.balances.get_mut(from).unwrap() = have - *amount;
                        *self.balances.get_mut(to).unwrap() = self.balances[to] + *amount;
                    }
                }
                ToyAction::Shock(n) => {
                    let w = self.streams.get(StreamId::WORLD);
                    for _ in 0..*n {
                        let pct = w.range_inclusive(9_000, 11_000);
                        self.price = self.price * Fixed::from_ratio(pct, 10_000).unwrap();
                    }
                }
            }
        }
        // Every tick: market drift (economy), a random fee split (combat), a loot roll.
        let drift = self.streams.get(StreamId::ECONOMY).range_inclusive(9_950, 10_050);
        self.price = (self.price * Fixed::from_ratio(drift, 10_000).unwrap())
            .clamp(Fixed::from_ratio(1, 100).unwrap(), Fixed::from_int(100));
        let payer = self.streams.get(StreamId::COMBAT).below(ACCOUNTS as u64) as u32;
        let fee = Money::from_cents(1_000).mul_fixed(self.price).unwrap();
        if self.balances[&payer] >= fee {
            *self.balances.get_mut(&payer).unwrap() = self.balances[&payer] - fee;
            for (i, part) in fee.split(ACCOUNTS - 1).into_iter().enumerate() {
                let to = (payer + 1 + i as u32) % ACCOUNTS;
                *self.balances.get_mut(&to).unwrap() = self.balances[&to] + part;
            }
        }
        let roll = self.streams.get(StreamId::LOOT).weighted(&[60, 30, 9, 1]).unwrap() as u32;
        self.log.push((self.tick, roll));
    }
}

impl ToySim {
    pub fn total_money(&self) -> i64 {
        self.balances.values().map(|m| m.cents()).sum()
    }
}

/// Deterministic test inputs: `ticks` action lists, generated from a test-only rng.
pub fn inputs(ticks: usize, gen_seed: u64) -> Vec<Vec<ToyAction>> {
    let mut g = Rng::from_state(gen_seed);
    (0..ticks)
        .map(|_| {
            (0..g.below(4))
                .map(|_| match g.below(3) {
                    0 => ToyAction::Shock(g.below(3) as u32 + 1),
                    _ => ToyAction::Transfer {
                        from: g.below(ACCOUNTS as u64) as u32,
                        to: g.below(ACCOUNTS as u64) as u32,
                        amount: Money::from_cents(g.below(50_000) as i64),
                    },
                })
                .collect()
        })
        .collect()
}
