//! WangStoneHitBehaviour 2ECCEB0–2ECE284: a stone waits until the manager sets it off, and then until somebody
//! comes to it.
use super::*;
use crate::engine::ObjectPtr;
use crate::parts::env::stone::main_skill;

/// `_explodeSelector`, `_extraExplodeSelector` and `_combineExplodeSelector` in this order.
#[derive(Debug)]
pub(crate) struct StoneHit {
    pub own: Selects,
    pub bursts: [Option<Search>; 3],
    /// `_checkTargetRootTile`
    pub on_root: bool,
}
#[derive(Clone, Default)]
struct Waiting {
    /// m_isTriggered.
    on: bool,
    kind: usize,
    bursts: [Option<SelectorRef>; 3],
    /// Which of them m_selectorToUse is. Init leaves that of the last flight.
    using: usize,
    /// m_triggerTargetPtr.
    target: Option<ObjectPtr>,
}
impl StoneHit {
    pub(crate) fn has(b: &BattleController, id: InstanceId) -> bool {
        let mut parts = b.shot(id).parts.iter();
        parts.any(|part| part.own.find::<Waiting>().is_some())
    }
    /// SetStoneTriggered 2ECD404.
    pub(crate) fn set_off(b: &mut BattleController, id: InstanceId) {
        let mut parts = b.shot_mut(id).parts.iter_mut();
        if let Some(own) = parts.find_map(|part| part.own.find_mut::<Waiting>()) {
            own.on = true;
        }
    }
    fn at(b: &BattleController, me: PartRef) -> Vec2 {
        let [x, y, _] = b.shot(me.projectile).position;
        (x, y)
    }
}
impl ProjectilePart for StoneHit {
    fn init_state(&self, own: &mut States) {
        own.add(Selecting::default());
        own.add(Waiting::default());
    }
    /// 2ECCEB0
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, _: &Aim) {
        self.own.init(b, me);
        let id = me.projectile;
        let by = b.shot(id).ability.as_ref().and_then(|a| a.lock(b));
        let owner = by.and_then(|a| b.ability(a).owner.lock(b));
        let owner = owner.filter(|&id| b.is_character(id));
        let kind = owner.and_then(|id| main_skill(b, id)).unwrap_or(0);
        let mut bursts = b.shot_part::<Waiting>(me).bursts.clone();
        for (made, search) in bursts.iter_mut().zip(&self.bursts) {
            *made = search
                .as_ref()
                .map(|search| b.reset_shot_selector(id, made.take(), search));
        }
        let own = b.shot_part_mut::<Waiting>(me);
        (own.on, own.kind, own.bursts) = (false, kind, bursts);
    }
    /// The clock of 2EBE74C stands until the stone is set off (2ECCD34).
    fn tick(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        if !b.shot_part::<Waiting>(me).on
            || !self.own.passing && !b.shot(me.projectile).reached
            || !self.own.due(b, me, dt)
        {
            return;
        }
        // DoOnTimerUpdated 2ECD5D8
        if !b.shot_part::<Selecting>(me).used_up() {
            let at = Self::at(b, me);
            let found = b.find_targets_at(&Selects::selector(b, me), at, None);
            let tile = GridPosition::from_vector_position(at.0, at.1);
            let mut found = found.unwrap_or_default().into_iter();
            let target = if self.on_root {
                let here = |id: &InstanceId| b.on_map(tile) && b.root_tile(*id) == Some(tile);
                found.find(here)
            } else {
                found.next()
            };
            if let Some(target) = target {
                let target = ObjectPtr::new(b, target);
                b.shot_part_mut::<Waiting>(me).target = Some(target);
                b.shot_part_mut::<Selecting>(me).count += 1;
                b.trigger_shot(me.projectile);
            }
        }
        self.own.next(b, me);
    }
    /// 2ECE284, after the manager has written the lines of the stone on its board.
    fn triggered(&self, b: &mut BattleController, me: PartRef) {
        let id = me.projectile;
        if b.shot(id).stopped {
            return;
        }
        let board = b.board(Some(&b.shot(id).payload.board));
        if let Some((row, col)) = board.truth("is_row").zip(board.truth("is_col")) {
            b.shot_part_mut::<Waiting>(me).using = match (row, col) {
                (true, true) => 2,
                (_, true) => 1,
                _ => 0,
            };
        }
        // DoSelectTargetToHit 2ECDC08, with get_explodeSelector 2ECCDB4.
        let own = b.shot_part::<Waiting>(me);
        let burst = own.bursts[own.using].as_ref().or(own.bursts[0].as_ref());
        let burst = burst.cloned();
        let target = own.target.and_then(|target| target.lock(b));
        let burst = burst.unwrap_or_else(|| Selects::selector(b, me));
        let found = b.find_targets_at(&burst, Self::at(b, me), None);
        let mut found = found.unwrap_or_default();
        // Who has set it off is hit even if it is not among so many.
        if let Some(target) = target.filter(|&target| b.alive(target)) {
            if !found.contains(&target) {
                found.pop();
                found.push(target);
            }
        }
        for target in found {
            self.own.deal(b, me, target, false);
        }
    }
    /// 2ECE144
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        let (x, y) = Self::at(b, me);
        let at = GridPosition::from_vector_position(x, y);
        b.clear_stone(b.shot_part::<Waiting>(me).kind, at);
    }
}
