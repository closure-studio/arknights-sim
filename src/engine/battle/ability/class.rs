//! Virtual calls re-enter through BattleController. A base call starts one layer lower.
use crate::engine::action::ActionList;
use crate::engine::projectile::Scaling;
use crate::engine::{
    BattleController, Blackboard, BlackboardValue, Fp, InstanceId, Routine, SelectorRef,
};
use crate::entity::{
    Ability, AbilityEvent, AbilityRef, Assignment, BuffData, Effects, FinishReason, Finished,
    HitRef, PartState, SpeedTiming, States, TargetSource, TargetTiming,
};
use crate::math::Vec2;
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

pub(crate) type BuffList = Arc<[Arc<BuffData>]>;

/// AbilityStandard.Behaviour (cs 20333). The index distinguishes two components of the same class.
pub(crate) trait BehaviourClass: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(())
    }
    fn init(&self, _: &mut BattleController, _: &AbilityRef, _: usize) {}
    fn set_data(&self, _: &mut BattleController, _: &AbilityRef, _: usize) {}
    fn cast_start(&self, _: &mut BattleController, _: &AbilityRef, _: usize) {}
    fn attack_time_changed(&self, _: &mut BattleController, _: &AbilityRef, _: usize, _: Fp) {}
    fn cast_finish(&self, _: &mut BattleController, _: &AbilityRef, _: usize, _: FinishReason) {}
    fn event(&self, _: &mut BattleController, _: &AbilityRef, _: usize, _: AbilityEvent) {}
    fn cast_on_target(
        &self,
        _: &mut BattleController,
        _: &AbilityRef,
        _: usize,
        _: Option<InstanceId>,
    ) {
    }
    /// OnProjectileEnter and OnProjectileExit of a ProjectileAuraBehaviour (slots 17, 18).
    fn projectile(
        &self,
        _: &mut BattleController,
        _: &AbilityRef,
        _: usize,
        _: InstanceId,
        _entered: bool,
    ) {
    }
    fn stop_affect(&self, _: &mut BattleController, _: &AbilityRef, _: usize) {}
    fn tick(&self, _: &mut BattleController, _: &AbilityRef, _: usize, _: Fp) {}
    fn speed(
        &self,
        _: &mut BattleController,
        _: &AbilityRef,
        _: usize,
        _: SpeedTiming,
    ) -> Option<f32> {
        None
    }
}

pub(crate) trait Inspect {
    #[cfg(test)]
    fn concrete(&self) -> &dyn std::any::Any;
}
impl<T: 'static> Inspect for T {
    #[cfg(test)]
    fn concrete(&self) -> &dyn std::any::Any {
        self
    }
}

macro_rules! steps {
    (asks { $($(#[$query:meta])* $ask:ident($($x:ident: $xt:ty),*) -> $res:ty = |$b:ident,$a:ident| $answer:expr;)+ }
     does { $($(#[$call:meta])* $step:ident($($arg:ident: $ty:ty),*) $(-> $out:ty)? = |$bc:ident,$me:ident| $common:expr;)+ }) => {
        pub(crate) trait AbilityClass: Inspect + Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
            fn base(&self) -> Option<&dyn AbilityClass> { None }
            fn targets_tiles(&self)->bool{false}
            fn init_state(&self, own: &mut States) {
                if let Some(base) = self.base() { base.init_state(own); }
            }
            $(fn $ask(&self, $b: &BattleController, $a: &AbilityRef, $($x:$xt),*) -> $res {
                match self.base() {
                    Some(base) => base.$ask($b, $a, $($x),*),
                    None => $answer,
                }
            })+
            $(fn $step(&self, $bc: &mut BattleController, $me: &AbilityRef, $($arg:$ty),*) $(-> $out)? {
                match self.base() {
                    Some(base) => base.$step($bc, $me, $($arg),*),
                    None => $common,
                }
            })+
        }
        impl BattleController {
            $($(#[$query])* pub(crate) fn $ask(&self, a: &AbilityRef, $($x:$xt),*) -> $res {
                self.ability(a).class.$ask(self, a, $($x),*)
            })+
            $($(#[$call])* pub(crate) fn $step(&mut self, a: &AbilityRef, $($arg:$ty),*) $(-> $out)? {
                let class = self.ability(a).class.clone();
                class.$step(self, a, $($arg),*)
            })+
        }
    };
}

steps! {
    asks {
        // 2688E94, 26890AC.
        ready() -> bool = |b,a| b.ability(a).attached && b.active_category(a) && b.ability(a).cooldown.ready() && !b.affecting(a);
        affecting() -> bool = |b,a| b.ability(a).cast.active;
        active_category() -> bool = |b,a| true;
        escape_time() -> Fp = |b,a| Fp::from(0);
        apply_way() -> u8 = |b,a| 0;
        ignores_palsy() -> bool = |b,a| false;
        slowed() -> bool = |b,a| false;
        sees_camouflage() -> bool = |b,a| false;
        allows_no_target() -> bool = |b,a| b.target_source(a) == TargetSource::None;
        target_source() -> TargetSource = |b,a| TargetSource::None;
        target_timing() -> TargetTiming = |b,a| TargetTiming::Start;
        always_include() -> bool = |b,a| false;
        always_trigger() -> bool = |b,a| false;
        cooldown() -> Fp = |b,a| b.ability(a).cooldown.period;
        ability_selector() -> Option<SelectorRef> = |b,a| b.ability(a).selector.clone();
        casts_at() -> Vec2 = |b,a| b.ability_position(b.ability_owner(a));
        // 2694D04, 2694DB0: the purpose of the actions, not the slot in which they occur.
        is_harmful() -> bool = |b,a| b.ability(a).meta.force_harm || b.purpose(a) & 3 != 0;
        purpose() -> u8 = |b,a| b.event_actions(a, AbilityEvent::SpellOn).map_or(0, |list| list.purpose());
        at_precast() -> bool = |b,a| b.ability(a).cast.spells == 0;
        passives() -> BuffList = |b,a| b.ability(a).meta.passive.clone();
        active_buffs() -> BuffList = |b,a| Arc::default();
        event_actions(event: AbilityEvent) -> Option<ActionList> = |b,a| None;
        pre_delay() -> Fp = |b,a| Fp::from(0);
        post_delay() -> Fp = |b,a| (b.ability(a).cast.duration - (b.fixed_play_time() - b.ability(a).cast.started)).max(Fp::from(0));
        duration() -> Fp = |b,a| b.cooldown(a);
        attack_type() -> u8 = |b,a| 0;
        dynamic_type() -> bool = |b,a| false;
        damage_node() -> Option<HitRef> = |b,a| None;
        anim_key() -> Option<Arc<str>> = |b,a| None;
        cached_damage() -> Option<bool> = |b,a| None;
        /// usingTraceCursor of a BaseTraceTargetAbility (v104) while it is on.
        trace_cursor() -> Option<bool> = |b,a| None;
        /// What an aura asks before its handler hears of a pair of colliders.
        aura_tile_eligible(target: InstanceId) -> bool = |b,a| true;
        meets(target: InstanceId, entered: bool) -> bool = |b,a| false;
    }
    does {
        set_data(owner: InstanceId, data: &Assignment) = |b,a| b.common_set_ability_data(a, owner, data);
        on_overload() = |b,a| b.ability_event(a,AbilityEvent::Overload);
        update_board(extra: &Blackboard) = |b,a| b.merge_ability_board(a, extra);
        assign_ability_board(key: &str, value: BlackboardValue) = |b,a| b.write(Some(&b.ability(a).board.clone()), key, value);
        update_selector() = |b,a| b.read_ability_selector(a);
        attach(owner: InstanceId, dummy: bool) = |b,a| b.common_attach(a, owner, dummy);
        detach() = |b,a| b.common_detach(a);
        located() = |b,a| ();
        solid_contact() = |b,a| ();
        reset() = |b,a| b.reset_ability(a);
        attached() = |b,a| b.standard_attached(a);
        detached() = |b,a| b.standard_detached(a);
        add_passives() = |b,a| b.common_add_passives(a);
        extend_updated(value: Fp) = |b,a| b.extend_selector_range(a, value);
        cast_on(target: Option<InstanceId>, once: Option<Finished>, first: bool) -> bool = |b,a| b.standard_cast_on(a, target, once, first);
        cast_direct(once: Option<Finished>, first: bool) -> bool = |b,a| b.ability(a).owner.lock(b).is_some() && b.cast_at(a, b.casts_at(a), once, first);
        interrupt_ability() -> bool = |b,a| b.finish_cast(a, FinishReason::Interrupted, false);
        finish_cast(reason: FinishReason, reset: bool) -> bool = |b,a| b.common_finish_cast(a, reason, reset);
        cast_start() = |b,a| b.standard_cast_start(a);
        cast_end(reason: FinishReason) = |b,a| b.standard_cast_end(a, reason);
        reset_cooldown(wait: bool) = |b,a| b.ability_mut(a).cooldown.reset(wait);
        update_cooldown(period: Fp, wait: bool, keep_past: bool) = |b,a| b.change_cooldown(a, period, wait, keep_past);
        clean() = |b,a| b.clean_cast(a);
        stop_affect() = |b,a| b.standard_stop_affect(a);
        tick_ability(dt: Fp) = |b,a| b.standard_tick(a, dt);
        attack_time_changed(time: Fp) = |b,a| ();
        slow_down_changed() = |b,a| ();
        update_speed(when: SpeedTiming) -> Option<f32> = |b,a| None;
        wait_predelay() -> Routine = |b,a| crate::engine::wait_for_fixed_seconds_fp(b.pre_delay(a));
        wait_segment() -> Routine = |b,a| crate::engine::wait_for_fixed_seconds(0.);
        wait_postdelay() -> Routine = |b,a| crate::engine::wait_for_fixed_seconds_fp(b.post_delay(a));
        another_spell(count: i32) -> bool = |b,a| false;
        spell_start() -> bool = |b,a| b.standard_spell_start(a);
        spell() -> bool = |b,a| b.standard_spell(a);
        no_target(effects: &Effects) -> bool = |b,a| b.standard_no_target(a, effects);
        update_targets(refresh: bool) -> bool = |b,a| b.standard_targets(a, refresh);
        cast_on_tile(at:crate::stage::GridPosition,effects:&Effects) = |b,a| ();
        cast_on_targets(effects: &Effects) -> bool = |b,a| b.standard_targets_hit(a, effects);
        cast_on_target(target: Option<InstanceId>, effects: &Effects) = |b,a| b.standard_target_hit(a, target, effects);
        apply_on_target(target: Option<InstanceId>, effects: &Effects) = |b,a| b.apply_effects(a, target, effects);
        buffs_apply() -> bool = |b,a| true;
        shot_actions(event: u8) -> Option<ActionList> = |b,a| None;
        /// 268BD18: without an owner it leaves what the nodes have.
        prepare_shot(list: &ActionList) = |b,a| if let owner @ Some(_) = b.ability(a).owner.lock(b) {
            b.preprocess_actions(list, owner)
        };
        clear_shots() = |b,a| ();
        gave_damage_or_heal() = |b,a| b.output_attack_or_heal(a);
        face() = |b,a| ();
        /// Gives new handouts another scale and answers with the one before. None for whom scales no hit.
        scale_shot(scale: Fp, how: Scaling) -> Option<Fp> = |b,a| None;
        contact(target: InstanceId, entered: bool) = |b,a| ();
    }
}

impl BattleController {
    pub(crate) fn ability(&self, a: &AbilityRef) -> &Ability {
        self.abilities.get(a)
    }
    pub(crate) fn ability_mut(&mut self, a: &AbilityRef) -> &mut Ability {
        self.abilities.get_mut(a)
    }
    pub(crate) fn ability_owner(&self, a: &AbilityRef) -> InstanceId {
        self.ability(a)
            .owner
            .lock(self)
            .expect("attached ability has its owner")
    }
    pub(crate) fn behaviour<T: 'static>(&self, a: &AbilityRef, index: usize) -> &T {
        self.ability(a).behaviours[index]
            .own
            .as_ref()
            .read()
            .downcast_ref()
            .expect("behaviour owns its state")
    }
    pub(crate) fn behaviour_mut<T: 'static>(&mut self, a: &AbilityRef, index: usize) -> &mut T {
        self.ability_mut(a).behaviours[index]
            .own
            .as_mut()
            .write()
            .downcast_mut()
            .expect("behaviour owns its state")
    }
    pub(crate) fn behaviour_index<T: 'static>(&self, a: &AbilityRef) -> Option<usize> {
        self.ability(a)
            .behaviours
            .iter()
            .position(|v| v.own.as_ref().read().is::<T>())
    }
    pub(crate) fn behaviours(
        &mut self,
        a: &AbilityRef,
        mut call: impl FnMut(&mut Self, &dyn BehaviourClass, usize),
    ) {
        for i in 0..self.ability(a).behaviours.len() {
            let class = self.ability(a).behaviours[i].class.clone();
            call(self, class.as_ref(), i);
        }
    }
}
