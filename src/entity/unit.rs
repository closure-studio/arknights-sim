use super::ability::{Ability, AbilityId, Attack, Mode, Search};
use crate::engine::{Fp, InstanceId, PlayerSide};
use crate::math::Vec2;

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

/// What a unit needs to be found and hit.
#[derive(Clone, Copy)]
pub(crate) struct Body {
    pub radius: f32,
    pub hit: [f32; 3],
}
/// What the prefab configures for combat.
#[derive(Clone)]
pub(crate) struct Combat {
    pub body: Body,
    /// One per distinct path ID; `mode` refers to them by index.
    pub abilities: Vec<Attack>,
    pub mode: Mode,
    /// The side its graphic faces until it is turned.
    pub left: bool,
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
    pub abilities: Vec<Ability>,
    pub mode: Mode,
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
        let (body, abilities, mode, left) = match combat {
            Some(c) => (Some(c.body), c.abilities, c.mode, c.left),
            None => Default::default(),
        };
        let abilities = abilities.into_iter();
        Self {
            hp: Fp::from_raw(panel.0[Panel::HP]),
            panel,
            player_side,
            side,
            body,
            abilities: abilities.map(|a| Ability::new(a, panel)).collect(),
            mode,
            left,
            back: false,
        }
    }
    /// SingleSpineAnimator.OnFaceChanged (26B4C28, 26F2E00) compares the direction as given. Every
    /// caller passes a unit vector or one longer than 0.2, so a mostly horizontal one always turns.
    pub fn face(&mut self, (x, _): Vec2) {
        if x.abs() > 0.05 {
            self.left = x < 0.;
        }
    }
    /// The Attack slot, if its ability is ready and its trigger is due to search.
    pub fn poll_attack(&mut self, frame: u32) -> Option<(AbilityId, Search)> {
        let (ability, trigger) = self.mode.attack.as_mut()?;
        (self.abilities[ability.0].ready() && trigger.due(frame))
            .then_some((*ability, trigger.search))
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

    /// Set for good when the BORN state ends (2B70F14).
    pub fn located(&self) -> bool {
        self.born_remaining <= Fp::from(0)
    }
    pub fn state(&self) -> i32 {
        if !self.located() {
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
