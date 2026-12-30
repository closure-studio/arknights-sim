//! ReloadAnimatedAbility (30FB5C0–30FBD48): hunter reload animation whose cooldown comes from
//! raw baseAttackTime + trait BB `reload_interval` at 100 ASPD.
use crate::engine::{
    Attribute, BattleController, Fp, InstanceId,
    ability::{AbilityClass, Animated},
};
use crate::entity::{AbilityRef, Assignment, SpeedTiming, States};
use crate::parts::node::calculation::trait_ability;

#[derive(Debug)]
pub(crate) struct ReloadAnimated {
    pub base: Animated,
}

#[derive(Clone, Default)]
struct ReloadState {
    trait_ability: Option<AbilityRef>,
    cooldown: Fp,
    default_bat: Fp,
}

impl ReloadAnimated {
    /// 30FB5C0 + 30FB840: lazily cache traitOrTraitAsTalentAbility and compute cooldown at 100 ASPD.
    fn calculate_cooldown(b: &mut BattleController, a: &AbilityRef) -> Fp {
        let cached = b.ability(a).own.get::<ReloadState>().trait_ability.clone();
        let ta = cached.or_else(|| {
            let ta = b
                .ability(a)
                .owner
                .lock(b)
                .and_then(|id| trait_ability(b, id));
            b.ability_mut(a).own.get_mut::<ReloadState>().trait_ability = ta.clone();
            ta
        });
        let delta = ta
            .as_ref()
            .and_then(|ta| {
                let bb = b.board(Some(&b.ability(ta).board));
                (!bb.entries().is_empty())
                    .then(|| Fp::from_float(bb.number("reload_interval").unwrap_or(0.)))
            })
            .unwrap_or(Fp::from(0));
        let base = b.ability(a).own.get::<ReloadState>().default_bat + delta;
        // 2735CE4 at 100 ASPD: speed.clamp(10, 600) / 100 == 1.
        base
    }
}

impl AbilityClass for ReloadAnimated {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(ReloadState::default());
    }
    /// 30FB748.
    fn cooldown(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        b.ability(a).own.get::<ReloadState>().cooldown
    }
    /// 30FB9FC.
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        self.base.set_data(b, a, owner, data);
        let raw_bat = b
            .unit(owner)
            .attributes
            .raw
            .get(Attribute::BaseAttackTime)
            .as_float();
        b.ability_mut(a).own.get_mut::<ReloadState>().default_bat = Fp::from_float(raw_bat);
        let cd = Self::calculate_cooldown(b, a);
        b.ability_mut(a).own.get_mut::<ReloadState>().cooldown = cd;
    }
    /// 30FB7B0.
    fn attach(&self, b: &mut BattleController, a: &AbilityRef, id: InstanceId, dummy: bool) {
        let cd = Self::calculate_cooldown(b, a);
        b.ability_mut(a).own.get_mut::<ReloadState>().cooldown = cd;
        self.base.attach(b, a, id, dummy);
    }
    /// 30FBBB8.
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef) {
        let cd = Self::calculate_cooldown(b, a);
        b.ability_mut(a).own.get_mut::<ReloadState>().cooldown = cd;
        self.base.cast_start(b, a);
    }
    /// 30FBC30: force playback speed recomputation when cached duration differs from cooldown.
    fn update_speed(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        when: SpeedTiming,
    ) -> Option<f32> {
        let cd = Self::calculate_cooldown(b, a);
        b.ability_mut(a).own.get_mut::<ReloadState>().cooldown = cd;
        let when = if b.duration(a) != cd {
            SpeedTiming::Force
        } else {
            when
        };
        self.base.update_speed(b, a, when)
    }
}
