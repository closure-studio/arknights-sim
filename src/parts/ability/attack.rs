//! Direct, projectile and repeated basic attacks.
use super::hit::BasicAttack;
use crate::engine::ability::{AbilityClass, BuffList};
use crate::engine::action::ActionList;
use crate::engine::{
    BattleController, Fp, InstanceId, Listener, Routine, Step, UnitEvent, wait_for_fixed_seconds,
    wait_while_for_fixed_seconds_fp,
};
use crate::entity::{
    AbilityEvent, AbilityRef, Assignment, Effects, FinishReason, MELEE, RANGED, Shot, States,
    TriggerId,
};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(crate) struct MeleeAttack {
    pub base: BasicAttack,
    pub input_first: bool,
}
impl AbilityClass for MeleeAttack {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn apply_way(&self, _: &BattleController, _: &AbilityRef) -> u8 {
        MELEE
    }
    fn event_actions(
        &self,
        b: &BattleController,
        a: &AbilityRef,
        event: AbilityEvent,
    ) -> Option<ActionList> {
        if event == AbilityEvent::SpellOn {
            b.basic_actions(a)
        } else {
            None
        }
    }
    fn buffs_apply(&self, b: &mut BattleController, a: &AbilityRef) -> bool {
        let prob = b.fp(Some(&b.ability(a).board), "buff_prob", 1.);
        !prob.below(Fp::from(1)) || b.dice(prob.as_float(), "MeleeAttack")
    }
    /// 301A8A8, after the unconditional tail replacement of 26946AC.
    fn update_targets(&self, b: &mut BattleController, a: &AbilityRef, refresh: bool) -> bool {
        let found = self.base.update_targets(b, a, refresh);
        if self.input_first {
            let cast = &mut b.ability_mut(a).cast;
            if let Some(i) = cast.targets.iter().position(|&p| Some(p) == cast.input) {
                cast.targets[..=i].rotate_right(1);
            }
        }
        found
    }
}

#[derive(Clone, Debug)]
pub(crate) struct RangedAttack {
    pub base: BasicAttack,
    pub shot: Shot,
    pub later: Vec<Shot>,
    pub cached: Option<bool>,
}
impl AbilityClass for RangedAttack {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn apply_way(&self, _: &BattleController, _: &AbilityRef) -> u8 {
        RANGED
    }
    fn cached_damage(&self, _: &BattleController, _: &AbilityRef) -> Option<bool> {
        self.cached
    }
    fn event_actions(
        &self,
        _: &BattleController,
        _: &AbilityRef,
        _: AbilityEvent,
    ) -> Option<ActionList> {
        None
    }
    fn shot_actions(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        event: u8,
    ) -> Option<ActionList> {
        if event != 0 {
            return None;
        }
        let actions = b.basic_actions(a)?;
        b.prepare_shot(a, &actions);
        Some(actions)
    }
    fn cast_on_target(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        target: Option<InstanceId>,
        _: &Effects,
    ) {
        self.base.cast_on_target(b, a, target, &Effects::default());
        if let Some(id) = target {
            // 303158C: after the first spell, clamp to the final configured projectile.
            let index = (b.ability(a).cast.spells as usize).min(self.later.len());
            let shot = if index == 0 {
                &self.shot
            } else {
                &self.later[index - 1]
            };
            b.launch_ability(a, id, shot);
        }
    }
    fn cast_end(&self, b: &mut BattleController, a: &AbilityRef, reason: FinishReason) {
        self.base.cast_end(b, a, reason);
        b.clear_shots(a);
    }
}

#[derive(Debug)]
pub(crate) enum Refresh {
    Current,
    Trigger(TriggerId),
}
#[derive(Debug)]
pub(crate) struct MultiAttack {
    pub refresh_target: Option<Refresh>,
    pub base: Arc<dyn AbilityClass>,
    pub additional: i32,
    pub delta: f32,
    pub events: bool,
    pub first_actions: bool,
    pub first_buffs: bool,
    pub last_buffs: bool,
    pub single_after_first: bool,
    pub refresh_times: bool,
    pub refresh_check: bool,
    pub wait_attack: bool,
    pub min_post: Fp,
}
#[derive(Clone, Default)]
struct Sequence {
    extra: i32,
    interval: f32,
    received: i32,
    consumed: i32,
    fed: bool,
}
impl MultiAttack {
    fn read(&self, b: &mut BattleController, a: &AbilityRef) {
        let board = b.board(Some(&b.ability(a).board));
        let extra = board
            .int("times")
            .map_or(self.additional, |n| n.saturating_sub(1).max(0));
        let interval = board.number("hit_interval").unwrap_or(self.delta);
        let own = b.ability_mut(a).own.get_mut::<Sequence>();
        (own.extra, own.interval) = (extra, interval);
    }
    fn refresh(&self, b: &mut BattleController, a: &AbilityRef) {
        if let Some(n) = b.board(Some(&b.ability(a).board)).int("times") {
            b.ability_mut(a).own.get_mut::<Sequence>().extra = n.saturating_sub(1).max(0);
        }
    }
    /// MultiEventListener 2C04878: a burst before the next resume must not lose events.
    fn next_event(&self, b: &BattleController, a: &AbilityRef) -> Routine {
        let me = a.clone();
        let limit = b.ability(a).cast.duration;
        let mut start = true;
        Routine::new(move |b| {
            if std::mem::take(&mut start) {
                let a = me.clone();
                return Step::Child(wait_while_for_fixed_seconds_fp(
                    move |b| {
                        let state = b.ability(&a).own.get::<Sequence>();
                        state.received <= state.consumed
                    },
                    limit,
                ));
            }
            b.ability_mut(&me).own.get_mut::<Sequence>().consumed += 1;
            Step::Done
        })
    }
}
impl AbilityClass for MultiAttack {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(self.base.as_ref())
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Sequence::default());
    }
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        self.base.set_data(b, a, owner, data);
        self.read(b, a);
    }
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef) {
        if self.refresh_times {
            self.refresh(b, a);
        }
        b.ability_mut(a).own.get_mut::<Sequence>().fed = false;
        if self.events {
            let id = b.ability_owner(a);
            let state = b.ability_mut(a).own.get_mut::<Sequence>();
            (state.received, state.consumed) = (0, 0);
            if !b
                .ability(a)
                .subscriptions
                .iter()
                .any(|(event, _)| *event == UnitEvent::Attack)
            {
                let me = a.clone();
                let listener: Listener = Arc::new(move |b, _| {
                    b.ability_mut(&me).own.get_mut::<Sequence>().received += 1
                });
                b.unit_mut(id)
                    .events
                    .listen(UnitEvent::Attack, false, &listener);
                b.ability_mut(a)
                    .subscriptions
                    .push((UnitEvent::Attack, listener));
            }
        }
        self.base.cast_start(b, a);
    }
    fn wait_predelay(&self, b: &mut BattleController, a: &AbilityRef) -> Routine {
        let pre = self.base.wait_predelay(b, a);
        if !self.events || !self.wait_attack {
            return pre;
        }
        let me = a.clone();
        let mut pre = Some(pre);
        Routine::new(move |b| {
            if let Some(pre) = pre.take() {
                return Step::Child(pre);
            }
            b.ability_mut(&me).own.get_mut::<Sequence>().consumed += 1;
            Step::Done
        })
    }
    fn wait_segment(&self, b: &mut BattleController, a: &AbilityRef) -> Routine {
        if self.events {
            return self.next_event(b, a);
        }
        let dt = b.ability(a).own.get::<Sequence>().interval * b.anim_scale(a);
        wait_for_fixed_seconds(dt)
    }
    fn post_delay(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        self.base.post_delay(b, a).max(self.min_post)
    }
    fn another_spell(&self, b: &mut BattleController, a: &AbilityRef, count: i32) -> bool {
        if self.refresh_check {
            self.refresh(b, a);
        }
        if let Some(refresh) = &self.refresh_target {
            let id = b.ability_owner(a);
            let trigger = match refresh {
                Refresh::Current => b.attack_trigger(id),
                Refresh::Trigger(t) => Some(b.unit(id).triggers[t.0].clone()),
            };
            if let Some(t) = trigger {
                b.search_trigger(&t, false);
                let Some(target) = b.trigger_target(&t) else {
                    return false;
                };
                b.ability_mut(a).cast.input = Some(crate::engine::ObjectPtr::new(b, target));
                b.ability_mut(a).cast.point = b.ability_position(target);
            }
        }
        if b.ability(a).own.get::<Sequence>().extra < count {
            return false;
        }
        if self.single_after_first && count > 0 {
            let alive = b.input_target(a).is_some_and(|id| b.alive(id));
            let cast = &mut b.ability_mut(a).cast;
            cast.targets.clear();
            if alive {
                cast.targets.extend(cast.input);
            }
            return alive;
        }
        true
    }
    fn active_buffs(&self, b: &BattleController, a: &AbilityRef) -> BuffList {
        let own = b.ability(a);
        if (self.first_buffs && own.cast.spells != 0)
            || (self.last_buffs && own.cast.spells != own.own.get::<Sequence>().extra)
        {
            return Arc::default();
        }
        self.base.active_buffs(b, a)
    }
    fn shot_actions(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        event: u8,
    ) -> Option<ActionList> {
        if self.first_actions
            && std::mem::replace(&mut b.ability_mut(a).own.get_mut::<Sequence>().fed, true)
        {
            return None;
        }
        self.base.shot_actions(b, a, event)
    }
}

impl BattleController {
    /// 29E44B4. A handout shares the board and nodes. Merely querying the ability for its purpose
    /// must never run the projectile preprocessor.
    pub(crate) fn launch_ability(&mut self, a: &AbilityRef, id: InstanceId, shot: &Shot) {
        let buffs = self.active_buffs(a);
        let attachments = self.attachments(a);
        let actions = self.shot_actions(a, 0);
        let effects = Effects {
            buffs,
            attachments,
            actions,
        };
        self.launch(a, id, shot, effects);
    }
}
