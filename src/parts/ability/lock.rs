//! LockTargetAbility (cs 647700): a buff on everybody that its selector finds, looked for again and again.
use super::passive::Passive;
use crate::engine::ability::AbilityClass;
use crate::engine::{BattleController, Fp, ObjectPtr, PeriodicTimer};
use crate::entity::{AbilityRef, Assignment, BuffData, States};
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct LockTarget {
    pub buff: Arc<BuffData>,
    pub interval: Fp,
    /// `_lineEffect`, or nothing.
    pub line: String,
}
#[derive(Clone, Default)]
struct Locked {
    timer: Option<PeriodicTimer>,
    /// m_targetsLock.
    targets: Vec<ObjectPtr>,
}
impl LockTarget {
    /// Entity.RemoveBuffsByBuffSource, also of a source that is gone.
    fn release(&self, b: &mut BattleController, a: &AbilityRef, target: ObjectPtr) {
        if let Some(id) = target.lock(b) {
            let owner = b.ability(a).owner.lock(b);
            b.remove_buffs_of(id, owner, Some(&self.buff.key), true);
        }
    }
    /// _UpdateTargets 3081540.
    fn update(&self, b: &mut BattleController, a: &AbilityRef) {
        let Some(selector) = b.ability_selector(a) else {
            return;
        };
        let mut found = Vec::new();
        for id in b.find_targets(&selector).unwrap_or_default() {
            if !b.alive(id) {
                continue;
            }
            let ptr = ObjectPtr::new(b, id);
            if !b.ability(a).own.get::<Locked>().targets.contains(&ptr) {
                b.give_ability_buff(a, id, &self.buff);
                b.ability_mut(a).own.get_mut::<Locked>().targets.push(ptr);
            }
            found.push(ptr);
        }
        // 3081A08: from the last one to the first.
        for i in (0..b.ability(a).own.get::<Locked>().targets.len()).rev() {
            let ptr = b.ability(a).own.get::<Locked>().targets[i];
            if ptr.lock(b).is_some() && found.contains(&ptr) {
                continue;
            }
            self.release(b, a, ptr);
            b.ability_mut(a).own.get_mut::<Locked>().targets.remove(i);
        }
    }
}
impl AbilityClass for LockTarget {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn init_state(&self, own: &mut States) {
        Passive.init_state(own);
        own.add(Locked::default());
    }
    /// 3080F18: the first update is ready.
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: crate::engine::InstanceId,
        data: &Assignment,
    ) {
        Passive.set_data(b, a, owner, data);
        *b.ability_mut(a).own.get_mut() = Locked {
            timer: Some(PeriodicTimer::new(self.interval)),
            targets: Vec::new(),
        };
    }
    /// 3081050. The line between them is only seen.
    fn tick_ability(&self, b: &mut BattleController, a: &AbilityRef, dt: Fp) {
        Passive.tick_ability(b, a, dt);
        let own = b.ability_mut(a).own.get_mut::<Locked>();
        let timer = own.timer.as_mut().expect("it has its data");
        if timer.update(dt) {
            timer.restart();
            self.update(b, a);
        }
    }
    /// DoAttach 3081DD0.
    fn attached(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.attached(b, a);
        if !self.line.is_empty() {
            let owner = b.ability_owner(a);
            let index = b.game().unwrap().run.effects.clone().unwrap();
            index.create(b, &self.line, Some(owner), Some(owner), false);
        }
    }
    /// 3081F60.
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.detached(b, a);
        let own = b.ability_mut(a).own.get_mut::<Locked>();
        for target in std::mem::take(&mut own.targets) {
            self.release(b, a, target);
        }
    }
}
