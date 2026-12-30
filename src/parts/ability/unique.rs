//! Unique buffs maintained by an ability's selector.
use crate::engine::ability::{AbilityClass, Animated, BuffList};
use crate::engine::{BattleController, BuffId, Fp, ObjectPtr};
use crate::entity::{AbilityRef, BuffData, FinishReason, States, TargetSource};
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

/// GlobalUniqueBuffToTargetsBySelectorAbility, 3093258: a change replaces the entire set.
#[derive(Debug)]
pub(crate) struct UniqueSet {
    pub base: Animated,
    pub buff: Arc<BuffData>,
    pub clear_on_end: bool,
}
#[derive(Clone, Default)]
struct Marks {
    checking: bool,
    targets: Vec<(ObjectPtr, BuffId)>,
}
impl UniqueSet {
    /// 3092E84
    fn remove(b: &mut BattleController, a: &AbilityRef) {
        let mut i = 0;
        while let Some(&(ptr, buff)) = b.ability(a).own.get::<Marks>().targets.get(i) {
            if ptr.lock(b).is_some() {
                b.remove_buff(buff);
            }
            i += 1;
        }
        b.ability_mut(a).own.get_mut::<Marks>().targets.clear();
    }
}
impl AbilityClass for UniqueSet {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Marks::default());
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
    /// 3092D58
    fn reset(&self, b: &mut BattleController, a: &AbilityRef) {
        self.base.reset(b, a);
        *b.ability_mut(a).own.get_mut() = Marks::default();
    }
    /// 3092CD4
    fn spell_start(&self, b: &mut BattleController, a: &AbilityRef) -> bool {
        let started = self.base.spell_start(b, a);
        if started {
            b.ability_mut(a).own.get_mut::<Marks>().checking = true;
        }
        started
    }
    /// 30931B4, 3093258, 3093C08
    fn tick_ability(&self, b: &mut BattleController, a: &AbilityRef, dt: Fp) {
        self.base.tick_ability(b, a, dt);
        if !b.ability(a).own.get::<Marks>().checking {
            return;
        }
        let Some(selector) = b.ability_selector(a) else {
            return;
        };
        let found = b.find_targets(&selector).unwrap_or_default();
        let held = &b.ability(a).own.get::<Marks>().targets;
        if held.len() == found.len()
            && held
                .iter()
                .all(|(p, _)| p.lock(b).is_some_and(|id| found.contains(&id)))
        {
            return;
        }
        Self::remove(b, a);
        for id in found {
            let ptr = ObjectPtr::new(b, id);
            if let Some(buff) = b.give_ability_buff(a, id, &self.buff) {
                let held = b.ability_mut(a).own.get_mut::<Marks>();
                held.targets.push((ptr, buff));
            }
        }
    }
    /// 309310C
    fn cast_end(&self, b: &mut BattleController, a: &AbilityRef, reason: FinishReason) {
        self.base.cast_end(b, a, reason);
        if self.clear_on_end {
            b.ability_mut(a).own.get_mut::<Marks>().checking = false;
            Self::remove(b, a);
        }
    }
    /// 3092E10
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        self.base.detached(b, a);
        Self::remove(b, a);
    }
}
