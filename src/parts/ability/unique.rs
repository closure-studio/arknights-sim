//! GloballUniqueBuffAbility: one unit at a time has its buff, the first that its selector finds.
use crate::engine::ability::{AbilityClass, Animated, BuffList};
use crate::engine::{BattleController, BuffId, Fp, ObjectPtr};
use crate::entity::{AbilityRef, BuffData, States, TargetSource};
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct Unique {
    pub base: Animated,
    pub buff: Arc<BuffData>,
    /// `_interruptible`
    pub interruptible: bool,
    /// `_removeBuffsIfNoValidTarget`
    pub clears: bool,
}
#[derive(Clone, Default)]
struct Held {
    checking: bool,
    target: Option<ObjectPtr>,
    buff: Option<BuffId>,
}
impl Unique {
    /// 3091184
    fn update(&self, b: &mut BattleController, a: &AbilityRef) {
        let Some(selector) = b.ability_selector(a) else {
            return;
        };
        let found = b.find_targets(&selector).unwrap_or_default();
        let Some(&next) = found.first() else {
            if self.clears {
                self.remove(b, a);
            }
            return;
        };
        let last = b.ability(a).own.get::<Held>().target;
        if let Some(last) = last.and_then(|last| last.lock(b)) {
            if last == next {
                return;
            }
            self.remove(b, a);
        }
        // 30916FC
        let target = Some(ObjectPtr::new(b, next));
        b.ability_mut(a).own.get_mut::<Held>().target = target;
        if let Some(buff) = b.give_ability_buff(a, next, &self.buff) {
            b.ability_mut(a).own.get_mut::<Held>().buff = Some(buff);
        }
    }
    /// 3090E7C: it knows the last target until the next one, unless it `clears`.
    fn remove(&self, b: &mut BattleController, a: &AbilityRef) {
        let held = b.ability_mut(a).own.get_mut::<Held>();
        let (target, buff) = (held.target, held.buff.take());
        if self.clears {
            held.target = None;
        }
        let target = target.and_then(|target| target.lock(b));
        if let Some(buff) = buff.filter(|_| target.is_some_and(|id| b.alive(id))) {
            b.remove_buff(buff);
        }
    }
}
impl AbilityClass for Unique {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Held::default());
    }
    fn target_source(&self, _: &BattleController, _: &AbilityRef) -> TargetSource {
        TargetSource::Owner
    }
    fn always_include(&self, _: &BattleController, _: &AbilityRef) -> bool {
        false
    }
    fn active_buffs(&self, _: &BattleController, _: &AbilityRef) -> BuffList {
        Arc::default()
    }
    /// 3090D1C
    fn reset(&self, b: &mut BattleController, a: &AbilityRef) {
        self.base.reset(b, a);
        *b.ability_mut(a).own.get_mut() = Held::default();
    }
    /// 3090C98
    fn spell_start(&self, b: &mut BattleController, a: &AbilityRef) -> bool {
        let started = self.base.spell_start(b, a);
        if started {
            b.ability_mut(a).own.get_mut::<Held>().checking = true;
        }
        started
    }
    /// 30910E0
    fn tick_ability(&self, b: &mut BattleController, a: &AbilityRef, dt: Fp) {
        self.base.tick_ability(b, a, dt);
        if b.ability(a).own.get::<Held>().checking {
            self.update(b, a);
        }
    }
    /// 3090DFC
    fn interrupt_ability(&self, b: &mut BattleController, a: &AbilityRef) -> bool {
        if self.interruptible {
            self.remove(b, a);
            b.ability_mut(a).own.get_mut::<Held>().checking = false;
        }
        self.base.interrupt_ability(b, a)
    }
    /// 309106C
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        self.base.detached(b, a);
        self.remove(b, a);
    }
}
