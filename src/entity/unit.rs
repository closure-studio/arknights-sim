use crate::engine::{CoroutineHost, Fp, PlayerSide};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Panel(pub [i64; Panel::LEN]);

impl Panel {
    pub const LEN: usize = 38;
    pub(crate) const COST: usize = 4;
    pub(crate) const RESPAWN: usize = 21;

    pub(crate) fn cost(&self) -> i32 {
        Fp::from_raw(self.0[Self::COST]).as_int()
    }
    pub(crate) fn respawn(&self) -> Fp {
        Fp::from_raw(self.0[Self::RESPAWN])
    }
}

#[derive(Clone)]
pub(crate) struct Unit {
    pub panel: Panel,
    pub hp: Fp,
    pub side: PlayerSide,
    pub host: CoroutineHost,
}

impl Unit {
    pub fn new(panel: Panel, side: PlayerSide, host: CoroutineHost) -> Self {
        Self {
            hp: Fp::from_raw(panel.0[0]),
            panel,
            side,
            host,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Character {
    pub unit: Unit,
    pub card: usize,
    pub tile: crate::stage::GridPosition,
    pub direction: u8,
    pub born_remaining: Fp,
}

impl Character {
    pub fn tick(&mut self, dt: Fp) -> Option<(i32, i32)> {
        let from = self.state();
        if self.born_remaining > Fp::from(0) {
            self.born_remaining = self.born_remaining - dt;
        }
        let to = self.state();
        (from != to).then_some((from, to))
    }

    pub fn state(&self) -> i32 {
        if self.born_remaining > Fp::from(0) {
            7
        } else {
            1
        }
    }
}
