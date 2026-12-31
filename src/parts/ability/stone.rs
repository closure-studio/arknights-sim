//! WangVisualStoneCtrlAbility (cs 1225534), which lets the stones of 望 come one after another, and its child
//! WangVisualStoneMarkAbility (cs 1225596), whose projectiles hold their cells until a token takes them.
use super::group::child_data;
use super::ranged::{WithActions, track, tracked};
use super::tile;
use crate::engine::ability::{AbilityClass, Animated};
use crate::engine::action::ActionList;
use crate::engine::{BattleController as B, BlackboardValue, InstanceId, ObjectPtr};
use crate::entity::{AbilityPtr, AbilityRef, Aim, Assignment, Effects, Finished, States};
use crate::parts::behaviour::counter::Count;
use crate::parts::env::stone::{Request, main_skill};
use crate::parts::skill::counter;
use crate::stage::GridPosition as Grid;
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct Control {
    pub base: Animated,
    /// `_envSystemId`, which it loads as it is attached (310CC80).
    pub env: String,
    /// `_extraBuildCnt`
    pub extra: i32,
}
/// m_remainingBuildCnt.
#[derive(Clone, Default)]
struct Remaining(i32);

pub(crate) enum Build {
    Done,
    /// The child still casts.
    Busy,
    Refused,
}
fn child(b: &B, a: &AbilityRef) -> AbilityRef {
    b.ability(a).children[0].0.clone()
}
fn kind(b: &B, a: &AbilityRef) -> Option<usize> {
    let owner = b.ability(a).owner.lock(b)?;
    main_skill(b, owner)
}
fn spend(b: &mut B, a: &AbilityRef, count: i32) {
    let own = b.ability_mut(a).own.get_mut::<Remaining>();
    own.0 = (own.0 - count).max(0);
}
/// The cell on its board.
fn place(b: &B, a: &AbilityRef) -> Option<Grid> {
    let board = b.board(Some(&b.ability(a).board));
    let (row, col) = board.int("row").zip(board.int("col"))?;
    Some(Grid { row, col }).filter(|&at| b.on_map(at))
}
impl AbilityClass for Control {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Remaining::default());
    }
    /// 310CFA0
    fn set_data(&self, b: &mut B, a: &AbilityRef, id: InstanceId, data: &Assignment) {
        self.base.set_data(b, a, id, data);
        b.give_ability(&child(b, a), id, &child_data(data, 0));
        b.ability_mut(a).own.get_mut::<Remaining>().0 = 0;
    }
    /// 310CB60
    fn attach(&self, b: &mut B, a: &AbilityRef, id: InstanceId, dummy: bool) {
        self.base.attach(b, a, id, dummy);
        b.ensure_environment(&self.env);
        b.attach_ability(&child(b, a), id, dummy);
        b.ability_mut(a).own.get_mut::<Remaining>().0 = 0;
    }
    /// 310CF0C
    fn detached(&self, b: &mut B, a: &AbilityRef) {
        self.base.detached(b, a);
        b.ability_mut(a).own.get_mut::<Remaining>().0 = 0;
        b.detach_ability(&child(b, a));
    }
    /// 310D0F0
    fn cast_direct(&self, b: &mut B, a: &AbilityRef, once: Option<Finished>, first: bool) -> bool {
        let cast = self.base.cast_direct(b, a, once, first);
        let at = place(b, a).zip(kind(b, a));
        let Some((at, kind)) = at.filter(|_| cast) else {
            fail(b, &child(b, a));
            return false;
        };
        b.ability_mut(a).own.get_mut::<Remaining>().0 += self.extra + 1;
        b.queue_stone(kind, at, a, self.extra);
        true
    }
}
/// BuildStone 310D968.
pub(crate) fn build(b: &mut B, a: &AbilityRef, request: &Request) -> Build {
    let mark = child(b, a);
    if b.ability(&mark).cast.active {
        return Build::Busy;
    }
    // GetComponentInChildren 310CCF8.
    let progress = counter(b, a);
    if let Some((by, i)) = progress.as_ref().filter(|_| !request.free) {
        let count = b.behaviour::<Count>(by, *i);
        let left = count.max_count() - count.used;
        let owner = b.ability(a).owner.lock(b);
        if left < 1 || owner.is_some_and(|id| !b.skill_affecting(id)) {
            spend(b, a, request.extra + 1);
            return Build::Refused;
        }
    }
    let board = b.ability(&mark).board.clone();
    for (key, value) in [("row", request.center.row), ("col", request.center.col)] {
        b.write(Some(&board), key, BlackboardValue::Number(value as f32));
    }
    let own = AbilityPtr::new(b, a);
    // _OnSubAbilityFinished 310DDA4
    let done: Finished = Arc::new(move |b, _, _, _| {
        if let Some(a) = own.lock(b).cloned() {
            spend(b, &a, 1);
        }
    });
    let cast = b.cast_direct(&mark, Some(done), true);
    // NotCountTimes 3121454
    if let Some((by, i)) = progress.filter(|(by, _)| request.free && b.affecting(by)) {
        b.behaviour_mut::<Count>(&by, i).skip_next = true;
    }
    if cast { Build::Done } else { Build::Refused }
}
/// RemoveBuildRequest 310DCDC.
pub(crate) fn remove_request(b: &mut B, a: &AbilityRef, request: &Request) {
    spend(b, a, i32::from(request.free) + request.extra);
}
/// hasRemainingBuildCnt 310CAF0.
pub(in crate::parts) fn is_building(b: &B, a: &AbilityRef) -> bool {
    b.ability(a).own.get::<Remaining>().0 > 0
}
/// ClearAllPendingRequests 310D4E0.
pub(in crate::parts) fn clear_requests(b: &mut B, a: &AbilityRef) {
    let mark = child(b, a);
    let counted = counter(b, a).is_some_and(|(by, i)| !b.behaviour::<Count>(&by, i).skip_next);
    if counted && b.affecting(&mark) {
        b.interrupt_ability(&mark);
    }
    if let Some(kind) = kind(b, a) {
        b.forget_stones(kind, a);
    }
    b.ability_mut(a).own.get_mut::<Remaining>().0 = 0;
}

#[derive(Debug)]
pub(crate) struct Mark {
    pub base: WithActions<tile::Projectile>,
    /// `_actionsOnMarkFailed`
    pub failed: ActionList,
}
#[derive(Clone)]
struct Marking {
    failed: ActionList,
    /// m_maxStoneCnt and m_stoneCnt.
    most: i32,
    count: i32,
}
/// RunFailedActions 310D2E4: on its owner.
fn fail(b: &mut B, a: &AbilityRef) {
    let Some(owner) = b.ability(a).owner.lock(b) else {
        return;
    };
    let failed = b.ability(a).own.get::<Marking>().failed.clone();
    let owner = ObjectPtr::new(b, owner);
    b.within(
        |top| {
            top.ability = Some(a.clone());
            top.target = Some(owner);
            top.source = Some(owner);
        },
        |b| b.run_ability_actions(a, &failed),
    );
}
fn cell(b: &B, shot: InstanceId) -> Grid {
    let [x, y, _] = b.shot(shot).position;
    Grid::from_vector_position(x, y)
}
/// RemoveStoneMark 310D6AC: `overlapped` by a unit that has come to the cell.
pub(crate) fn remove_stone(b: &mut B, a: &AbilityRef, at: Grid, overlapped: bool) {
    let mut shots = tracked(b, a).clone();
    shots.retain(|shot| shot.lock(b).is_some_and(|id| cell(b, id) == at));
    for shot in shots {
        b.stop_shots(&[shot]);
        tracked(b, a).retain(|&own| own != shot);
    }
    if overlapped {
        fail(b, a);
    }
}
impl AbilityClass for Mark {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Marking {
            failed: self.failed.clone(),
            most: 1,
            count: 0,
        });
    }
    /// 310DFD8
    fn attached(&self, b: &mut B, a: &AbilityRef) {
        self.base.attached(b, a);
        let most = b.board(Some(&b.ability(a).board)).int("max_cnt");
        b.ability_mut(a).own.get_mut::<Marking>().most = most.unwrap_or(1);
    }
    /// 310E16C
    fn detached(&self, b: &mut B, a: &AbilityRef) {
        let kind = kind(b, a);
        for shot in tracked(b, a).clone() {
            if let Some(id) = shot.lock(b) {
                if let Some(kind) = kind {
                    b.clear_stone(kind, cell(b, id));
                }
                b.stop_shots(&[shot]);
            }
        }
        tracked(b, a).clear();
        self.base.detached(b, a);
    }
    /// 310E410
    fn spell_start(&self, b: &mut B, a: &AbilityRef) -> bool {
        b.ability_mut(a).own.get_mut::<Marking>().count = 0;
        self.base.spell_start(b, a)
    }
    /// 310E480
    fn no_target(&self, b: &mut B, a: &AbilityRef, effects: &Effects) -> bool {
        let result = self.base.no_target(b, a, effects);
        loop {
            let own = b.ability_mut(a).own.get_mut::<Marking>();
            own.count += 1;
            if own.count >= own.most {
                return result;
            }
            fail(b, a);
        }
    }
    /// CreateProjectileOnTile 310E558
    fn cast_on_tile(&self, b: &mut B, a: &AbilityRef, at: Grid, _: &Effects) {
        let Some(kind) = kind(b, a).filter(|&kind| b.mark_stone(kind, at, a)) else {
            fail(b, a);
            return;
        };
        b.ability_mut(a).own.get_mut::<Marking>().count += 1;
        let Some(id) = self.base.base.base.shoot(b, a, Aim::Tile(at)) else {
            return;
        };
        let mut shots = vec![ObjectPtr::new(b, id)];
        if let Some(shown) = b.shot(id).graphic.lock(b) {
            track(b, a, shown);
            shots.push(ObjectPtr::new(b, shown));
        }
        b.show_stone(kind, at, shots);
    }
}
