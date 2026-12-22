use crate::engine::{CoroutineId, Fp, InstanceId, PlayerSide};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Panel(pub [i64; Panel::LEN]);

impl Panel {
    pub const LEN: usize = 38;
    pub(crate) const HP: usize = 0;
    pub(crate) const ATK: usize = 1;
    pub(crate) const DEF: usize = 2;
    pub(crate) const RES: usize = 3;
    pub(crate) const COST: usize = 4;
    pub(crate) const BLOCK: usize = 5;
    pub(crate) const MOVE_SPEED: usize = 6;
    pub(crate) const ATTACK_SPEED: usize = 7;
    pub(crate) const BASE_ATTACK_TIME: usize = 8;
    pub(crate) const HP_RECOVERY_PER_SEC: usize = 13;
    pub(crate) const SP_RECOVERY_PER_SEC: usize = 14;
    pub(crate) const MAX_DEPLOY_COUNT: usize = 16;
    pub(crate) const TAUNT: usize = 20;
    pub(crate) const RESPAWN: usize = 21;

    pub(crate) const MASS_LEVEL: usize = 23;
    pub(crate) const BASE_FORCE_LEVEL: usize = 24;
    pub(crate) const ONE_MINUS_STATUS_RESISTANCE: usize = 26;
    pub(crate) const MAX_EP: usize = 28;
    pub(crate) const SP_RECOVER_RATIO: usize = 30;
    pub(crate) const EP_DAMAGE_RESISTANCE: usize = 31;
    pub(crate) const EP_RESISTANCE: usize = 32;
    pub(crate) const DAMAGE_HITRATE_PHYSICAL: usize = 33;
    pub(crate) const DAMAGE_HITRATE_MAGICAL: usize = 34;
    pub(crate) const EP_BREAK_RECOVER_SPEED: usize = 35;
    pub(crate) const SLOW_DOWN: usize = 36;
    pub(crate) const BLOCK_RADIUS_SCALE: usize = 37;

    pub(crate) fn block(self) -> i32 {
        Fp::from_raw(self.0[Self::BLOCK]).as_int()
    }
    pub(crate) fn cost(&self) -> i32 {
        Fp::from_raw(self.0[Self::COST]).as_int()
    }
    pub(crate) fn respawn(&self) -> Fp {
        Fp::from_raw(self.0[Self::RESPAWN])
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Shot {
    pub key: &'static str,
    pub speed: f32,
    pub arts: bool,
    pub tracks_height: bool,
    pub muzzle: [[f32; 3]; 2],
}
/// What a unit needs to be found and hit.
#[derive(Clone, Copy)]
pub(crate) struct Body {
    pub radius: f32,
    pub hit: [f32; 3],
}
#[derive(Clone, Copy)]
pub(crate) struct Combat {
    pub body: Body,
    /// `None` for a unit whose ability does nothing.
    pub attack: Option<Attack>,
    /// Enemies search from MOVE only with an Attack slot: AttackWrapper.get_isValid 2B9DF58.
    pub searches: bool,
}
#[derive(Clone, Copy)]
pub(crate) struct Attack {
    pub cap: f32,
    pub clip: f32,
    pub event: f32,
    pub aerial: bool,
    pub shot: Option<Shot>,
}
#[derive(Clone, Copy)]
pub(crate) struct Playback {
    pub period: Fp,
    pub duration: Fp,
    pub speed: f32,
    pub event: f32,
    pub aerial: bool,
    pub shot: Option<Shot>,
}
impl Attack {
    // AbstractAnimatedAbility 306C30C–5D8, Unit attackTime 2735DA4–5E1C.
    fn playback(self, panel: Panel) -> Playback {
        let rate = Fp::from_raw(panel.0[Panel::ATTACK_SPEED]).clamp(Fp::from(10), Fp::from(600))
            / Fp::from(100);
        let period = Fp::from_raw(panel.0[Panel::BASE_ATTACK_TIME]) / rate;
        let mut scale = (period.as_float() / self.clip).max(0.1);
        if self.cap >= 0. {
            scale = scale.min(self.cap);
        }
        Playback {
            period,
            duration: Fp::from_float(self.clip * scale),
            speed: 1. / scale,
            event: self.event,
            aerial: self.aerial,
            shot: self.shot,
        }
    }
}
#[derive(Clone, Copy)]
pub(crate) struct Cast {
    pub routine: CoroutineId,
    pub elapsed: f32,
    pub fired: bool,
}
/// BObject.sideType: one side, never a selector or block mask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BattleSide {
    Ally,
    Enemy,
    Neutral,
}
impl BattleSide {
    /// The opposite-side selector `_targetSide = 2`: ConvertSideType 2BF7634, table 9ED6DB0.
    pub fn opposes(self, target: Self) -> bool {
        match self {
            Self::Ally | Self::Neutral => target == Self::Enemy,
            Self::Enemy => target != Self::Enemy,
        }
    }
}
#[derive(Clone)]
pub(crate) struct Unit {
    pub panel: Panel,
    pub hp: Fp,
    pub player_side: PlayerSide,
    pub side: BattleSide,
    /// `None` without a squad.
    pub body: Option<Body>,
    pub playback: Option<Playback>,
    pub cast: Option<Cast>,
    pub cooldown: Fp,
    pub next_search: u32,
    pub left: bool,
    pub back: bool,
}

impl Unit {
    pub(crate) const FINISHED: i32 = -1;

    pub fn damage(&mut self, atk: Fp, arts: bool) -> (Fp, Fp) {
        let reduced = if arts {
            atk * (Fp::from(100) - Fp::from_raw(self.panel.0[Panel::RES])) * Fp::from_float(0.01)
        } else {
            atk - Fp::from_raw(self.panel.0[Panel::DEF])
        };
        let amount = reduced.max(atk * Fp::from_float(0.05));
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
        player_side: PlayerSide,
        side: BattleSide,
        combat: Option<Combat>,
    ) -> Self {
        Self {
            hp: Fp::from_raw(panel.0[Panel::HP]),
            panel,
            player_side,
            side,
            body: combat.map(|c| c.body),
            playback: combat.and_then(|c| c.attack).map(|a| a.playback(panel)),
            cast: None,
            cooldown: Fp::from(0),
            next_search: 0,
            left: false,
            back: false,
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
    pub height: f32,
    pub attacking: bool,
}

impl Character {
    pub(crate) const DEAD: i32 = 6;

    pub fn tick(&mut self, dt: Fp) -> Option<(i32, i32)> {
        let from = self.state();
        if self.born_remaining > Fp::from(0) {
            self.born_remaining = self.born_remaining - dt;
        }
        let to = self.state();
        (from != to).then_some((from, to))
    }
    /// The state change after a target search found `attacking`.
    pub fn engage(&mut self, attacking: bool) -> Option<(i32, i32)> {
        let from = self.state();
        self.attacking = attacking;
        if !attacking {
            self.unit.back = self.direction == 0;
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
    fn opposite_side_matches_the_native_table() {
        use BattleSide::{Ally, Enemy, Neutral};
        for (source, opposed) in [
            (Ally, [false, true, false]),
            (Enemy, [true, false, true]),
            (Neutral, [false, true, false]),
        ] {
            assert_eq!(
                [Ally, Enemy, Neutral].map(|target| source.opposes(target)),
                opposed,
                "{source:?}"
            );
        }
    }
    #[test]
    fn hp_zero_uses_strict_epsilon() {
        let mut u = Unit::new(
            Panel([0; Panel::LEN]),
            PlayerSide::Default,
            BattleSide::Enemy,
            None,
        );
        for (residue, expected) in [(42_949, 0), (42_950, 42_950)] {
            u.hp = Fp::from(1) + Fp::from_raw(residue);
            u.damage(Fp::from(1), false);
            assert_eq!(u.hp, Fp::from_raw(expected));
        }
    }
    #[test]
    fn arts_applies_resistance_before_the_binary32_percent_factor() {
        let mut panel = Panel([0; Panel::LEN]);
        panel.0[Panel::HP] = Fp::from(1200).raw_value();
        panel.0[Panel::RES] = Fp::from(30).raw_value();
        let mut unit = Unit::new(panel, PlayerSide::Default, BattleSide::Enemy, None);
        unit.damage(Fp::from(500), true);
        assert_eq!(unit.hp.raw_value(), 3_650_722_235_200);
    }
    #[test]
    fn minimum_damage_and_overkill() {
        let mut panel = Panel([0; Panel::LEN]);
        panel.0[Panel::HP] = Fp::from(10).raw_value();
        panel.0[Panel::DEF] = Fp::from(227).raw_value();
        let mut unit = Unit::new(panel, PlayerSide::Default, BattleSide::Enemy, None);
        let floor = Fp::from_raw(27_917_287_840);
        assert_eq!(unit.damage(Fp::from(130), false), (floor, -floor));
        let remaining = unit.hp;
        assert_eq!(
            unit.damage(Fp::from(400), false),
            (Fp::from(173), -remaining)
        );
        assert_eq!(unit.hp, Fp::from(0));
    }
}
