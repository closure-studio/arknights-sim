//! AphrisMeleeAttack: its path turns at allies, and each spell hits those behind one more turn.
use super::attack::MeleeAttack;
use crate::engine::ability::AbilityClass;
use crate::engine::{BattleController, InstanceId, ObjectPtr, Routine, wait_for_fixed_seconds};
use crate::entity::{AbilityRef, Assignment, Effects, FinishReason, States};
use crate::parts::target::range::{aphris_path, aphris_place, aphris_turns};

#[derive(Debug)]
pub(crate) struct Aphris {
    pub base: MeleeAttack,
    pub interval: f32,
}
#[derive(Clone, Default)]
struct Groups {
    interval: f32,
    /// m_maxGroupIndex, which stays after the cast.
    last: i32,
    /// m_targetGroupMap
    of: Vec<(ObjectPtr, i32)>,
    hit: Vec<ObjectPtr>,
}
fn groups<'a>(b: &'a mut BattleController, a: &AbilityRef) -> &'a mut Groups {
    b.ability_mut(a).own.get_mut()
}
fn clear(b: &mut BattleController, a: &AbilityRef) {
    let own = groups(b, a);
    own.of.clear();
    own.hit.clear();
}
impl AbilityClass for Aphris {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Groups::default());
    }
    /// 30B8A34
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        self.base.set_data(b, a, owner, data);
        let interval = b.board(Some(&b.ability(a).board)).number("hit_interval");
        groups(b, a).interval = interval.unwrap_or(self.interval);
    }
    /// 30B8B30
    fn update_targets(&self, b: &mut BattleController, a: &AbilityRef, refresh: bool) -> bool {
        let found = self.base.update_targets(b, a, refresh);
        clear(b, a);
        if groups(b, a).interval <= 0. {
            return found;
        }
        let Some(range) = aphris_path(b, a) else {
            return found;
        };
        let mut of: Vec<(ObjectPtr, i32)> = Vec::new();
        for &ptr in &b.ability(a).cast.targets {
            let place = ptr.lock(b).and_then(|id| aphris_place(b, &range, id));
            if let Some((_, (turns, _))) = place {
                of.push((ptr, turns));
            }
        }
        let last = aphris_turns(b, &range);
        let own = groups(b, a);
        (own.last, own.of) = (last, of);
        found
    }
    /// 30B8ED4
    fn another_spell(&self, b: &mut BattleController, a: &AbilityRef, count: i32) -> bool {
        let own = groups(b, a);
        own.interval > 0. && own.last >= count
    }
    /// 30B9638
    fn wait_segment(&self, b: &mut BattleController, a: &AbilityRef) -> Routine {
        wait_for_fixed_seconds(groups(b, a).interval)
    }
    /// 30B9040
    fn cast_on_targets(&self, b: &mut BattleController, a: &AbilityRef, effects: &Effects) -> bool {
        let own = groups(b, a);
        if own.interval <= 0. || own.of.is_empty() {
            return self.base.cast_on_targets(b, a, effects);
        }
        let last = own.last;
        // 30B9198: also a spell that finds nobody behind its turn counts.
        let mut any = b.ability(a).cast.spells <= last;
        for i in 0.. {
            let Some(&ptr) = b.ability(a).cast.targets.get(i) else {
                break;
            };
            let Some(target) = ptr.lock(b).filter(|&id| b.alive(id)) else {
                continue;
            };
            let spells = b.ability(a).cast.spells;
            let own = groups(b, a);
            let group = own.of.iter().find(|(p, _)| *p == ptr).map_or(0, |g| g.1);
            if own.hit.contains(&ptr) || group != spells {
                continue;
            }
            own.hit.push(ptr);
            b.cast_on_target(a, Some(target), effects);
            if let Some(selector) = b.ability_selector(a) {
                b.selector_cast_on(&selector, target);
            }
            any = true;
            // CheckFinished 30B9398.
            if !b.ability(a).cast.active {
                break;
            }
            if !b.owner_can_spell(a) {
                b.finish_cast(a, FinishReason::OwnerDead, false);
                break;
            }
        }
        any
    }
    /// 30B93F4
    fn cast_end(&self, b: &mut BattleController, a: &AbilityRef, reason: FinishReason) {
        self.base.cast_end(b, a, reason);
        clear(b, a);
    }
}
