use crate::engine::{CoroutineHost, Fp, InstanceId, PlayerSide};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Panel(pub [i64; Panel::LEN]);

impl Panel {
    pub const LEN: usize = 38;
    pub(crate) const COST: usize = 4;
    pub(crate) const RESPAWN: usize = 21;

    pub(crate) fn block(self) -> i32 {
        Fp::from_raw(self.0[5]).as_int()
    }
    pub(crate) fn cost(&self) -> i32 {
        Fp::from_raw(self.0[Self::COST]).as_int()
    }
    pub(crate) fn respawn(&self) -> Fp {
        Fp::from_raw(self.0[Self::RESPAWN])
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Attack {
    pub cap: f32,
    pub clip: f32,
    pub event: f32,
    pub ranged: bool,
}
#[derive(Clone, Copy)]
pub(crate) struct Playback {
    pub period: Fp,
    pub duration: Fp,
    pub speed: f32,
    pub event: f32,
    pub ranged: bool,
}
impl Attack {
    // AbstractAnimatedAbility 306C30C–5D8, Unit attackTime 2735DA4–5E1C.
    fn playback(self, panel: Panel) -> Playback {
        let rate = Fp::from_raw(panel.0[7]).clamp(Fp::from(10), Fp::from(600)) / Fp::from(100);
        let period = Fp::from_raw(panel.0[8]) / rate;
        let mut scale = (period.as_float() / self.clip).max(0.1);
        if self.cap >= 0. {
            scale = scale.min(self.cap);
        }
        Playback {
            period,
            duration: Fp::from_float(self.clip * scale),
            speed: 1. / scale,
            event: self.event,
            ranged: self.ranged,
        }
    }
}
#[derive(Clone, Copy)]
pub(crate) struct Cast {
    pub elapsed: f32,
    pub fired: bool,
}
#[derive(Clone)]
pub(crate) struct Unit {
    pub panel: Panel,
    pub hp: Fp,
    pub side: PlayerSide,
    pub host: CoroutineHost,
    pub playback: Option<Playback>,
    pub cast: Option<Cast>,
    pub cooldown: Fp,
    pub next_search: u32,
}

impl Unit {
    pub fn physical_damage(&mut self, atk: Fp) -> (Fp, Fp) {
        let amount = (atk - Fp::from_raw(self.panel.0[2])).max(atk * Fp::from_float(0.05));
        let before = self.hp;
        // SetHpInternal 27BDA70: MathUtil.LE(hp,0), a strict epsilon comparison.
        self.hp = before - amount;
        if self.hp < Fp::EN5 {
            self.hp = Fp::from(0);
        }
        (amount, self.hp - before)
    }
    pub fn new(
        panel: Panel,
        side: PlayerSide,
        host: CoroutineHost,
        attack: Option<Attack>,
    ) -> Self {
        Self {
            hp: Fp::from_raw(panel.0[0]),
            panel,
            side,
            host,
            playback: attack.map(|a| a.playback(panel)),
            cast: None,
            cooldown: Fp::from(0),
            next_search: 0,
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
    pub blocked: Vec<InstanceId>,
    pub search_in: u8,
    pub can_block: bool,
    pub attacking: bool,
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
        } else if self.attacking {
            2
        } else {
            1
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hp_zero_uses_strict_epsilon() {
        let mut b = crate::engine::BattleController::new(0);
        let mut u = Unit::new(
            Panel([0; Panel::LEN]),
            PlayerSide::Default,
            b.create_coroutine_host(true),
            None,
        );
        for (residue, expected) in [(42_949, 0), (42_950, 42_950)] {
            u.hp = Fp::from(1) + Fp::from_raw(residue);
            u.physical_damage(Fp::from(1));
            assert_eq!(u.hp, Fp::from_raw(expected));
        }
    }
    #[test]
    fn minimum_damage_and_overkill() {
        let mut panel = Panel([0; Panel::LEN]);
        panel.0[0] = Fp::from(10).raw_value();
        panel.0[2] = Fp::from(227).raw_value();
        let mut battle = crate::engine::BattleController::new(0);
        let mut unit = Unit::new(
            panel,
            PlayerSide::Default,
            battle.create_coroutine_host(true),
            None,
        );
        let floor = Fp::from_raw(27_917_287_840);
        assert_eq!(unit.physical_damage(Fp::from(130)), (floor, -floor));
        let remaining = unit.hp;
        assert_eq!(
            unit.physical_damage(Fp::from(400)),
            (Fp::from(173), -remaining)
        );
        assert_eq!(unit.hp, Fp::from(0));
    }
}
