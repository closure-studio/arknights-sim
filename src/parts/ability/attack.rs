//! Direct and repeated basic attacks.
use crate::engine::ability::{AbilityClass, BasicAttack, BuffList};
use crate::engine::action::ActionList;
use crate::engine::{
    BattleController, Fp, InstanceId, Listener, Routine, Step, UnitEvent,
    wait_for_fixed_seconds_fp, wait_while_for_fixed_seconds_fp,
};
use crate::entity::{AbilityEvent, AbilityRef, Assignment, Effects, MELEE, States};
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

#[derive(Debug)]
pub(crate) struct MultiAttack {
    pub base: Arc<dyn AbilityClass>,
    pub additional: i32,
    pub delta: f32,
    pub events: bool,
    pub first_actions: bool,
    pub first_buffs: bool,
    pub last_buffs: bool,
    pub single_after_first: bool,
    pub refresh_times: bool,
    pub min_post: Fp,
}
#[derive(Clone, Default)]
struct Sequence {
    extra: i32,
    interval: f32,
    received: i32,
    consumed: i32,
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
            self.read(b, a);
        }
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
        if self.events {
            self.next_event(b, a)
        } else {
            self.base.wait_predelay(b, a)
        }
    }
    fn wait_segment(&self, b: &mut BattleController, a: &AbilityRef) -> Routine {
        if self.events {
            return self.next_event(b, a);
        }
        let dt = b.ability(a).own.get::<Sequence>().interval * b.anim_scale(a);
        wait_for_fixed_seconds_fp(Fp::from_float(dt))
    }
    fn post_delay(&self, b: &BattleController, a: &AbilityRef) -> Fp {
        self.base.post_delay(b, a).max(self.min_post)
    }
    fn another_spell(&self, b: &mut BattleController, a: &AbilityRef, count: i32) -> bool {
        b.ability(a).own.get::<Sequence>().extra >= count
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
        if self.first_actions && b.ability(a).cast.spells != 0 {
            return None;
        }
        self.base.shot_actions(b, a, event)
    }
    fn cast_on_targets(&self, b: &mut BattleController, a: &AbilityRef, effects: &Effects) -> bool {
        if self.single_after_first && b.ability(a).cast.spells > 0 {
            let cast = &mut b.ability_mut(a).cast;
            cast.targets.clear();
            cast.targets.extend(cast.input);
        }
        self.base.cast_on_targets(b, a, effects)
    }
}
