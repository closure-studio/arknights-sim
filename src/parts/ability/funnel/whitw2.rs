//! Whitw2Skill3FunnelRangedAttack (cs 1228640): the wolves that leave their owner in a ring, and those that they
//! leave on the enemies that they reach.
use super::super::group::children;
use super::super::ranged::{self, Plain, Ranged};
use super::extra;
use crate::engine::ability::AbilityClass;
use crate::engine::projectile::{Launch, Origin};
use crate::engine::{BattleController, InstanceId};
use crate::entity::{AbilityRef, Aim, Assignment, Effects, MountKind, ProjectileData, States};
use crate::math::DIRECTIONS;
use crate::parts::projectile::movement::orbit::{half_angle, rotate_z};
use crate::parts::projectile::movement::{difference, normalized};
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct Wolves {
    pub base: Ranged<Plain>,
    pub shots: Arc<Shots>,
    pub extra: bool,
    pub radius: f32,
    pub clears: bool,
}
/// `_cruiseProjectileKeys` and `_funnelProjectileKeys`, one for each child.
#[derive(Debug, Default)]
pub(crate) struct Shots {
    pub cruise: Vec<Arc<ProjectileData>>,
    pub attached: Vec<Arc<ProjectileData>>,
}
#[derive(Clone, Default)]
struct Pack {
    /// m_activeCnt and m_alreadyAttackCnt.
    active: i32,
    sent: i32,
    /// `cnt` + 1 of the assignment.
    given: i32,
    radius: f32,
    /// m_projectileStartPos.
    starts: Vec<[f32; 3]>,
    storage: Option<AbilityRef>,
    shots: Arc<Shots>,
}
fn pack<'a>(b: &'a mut BattleController, a: &AbilityRef) -> &'a mut Pack {
    b.ability_mut(a).own.get_mut()
}

/// UpdateActiveCntIfAdded 303892C, which does not ask how many children there are.
fn count(b: &mut BattleController, a: &AbilityRef) {
    let more = extra::count(b, b.ability(a).own.get::<Pack>().storage.as_ref(), a);
    let own = pack(b, a);
    own.active = own.given.wrapping_add(more);
}
fn launch(
    b: &mut BattleController,
    a: &AbilityRef,
    data: &Arc<ProjectileData>,
    (index, start, target): (usize, Aim, Aim),
) {
    let child = b.ability(a).children[index].0.clone();
    let Some(id) = b.launch(Launch {
        data,
        from: Origin::Ability(child),
        start,
        target,
    }) else {
        return;
    };
    ranged::track(b, a, id);
    if let Some(graphic) = b.shot(id).graphic.lock(b) {
        ranged::track(b, a, graphic);
    }
}
/// _CalculateProjectilesStartPos 3038FEC.
fn place(b: &mut BattleController, a: &AbilityRef, target: InstanceId) {
    let Pack {
        active,
        sent,
        radius,
        ..
    } = *b.ability(a).own.get::<Pack>();
    let Some(tile) = b.root_tile(target) else {
        return;
    };
    let ([x, y, z], (dx, dy)) = (b.tile_point(tile), b.stage().map.anchor());
    let center = [x + dx, y + dy, z];
    let (u, v) = DIRECTIONS[usize::from(b.unit(target).direction)];
    let edge = [center[0] + u * radius, center[1] + v * radius, center[2]];
    let (way, length) = normalized(difference(edge, center));
    let new = active - sent;
    for i in 0..new {
        let turn = half_angle(360. / new as f32 * i as f32);
        let way = rotate_z(turn, way);
        let at = [0, 1, 2].map(|i| center[i] + length * way[i]);
        let at = [at[0] - dx, at[1] - dy, at[2]];
        pack(b, a).starts.push(at);
    }
}
/// _DoPlayAttack 3038C2C: only those that have not been sent yet.
fn send(b: &mut BattleController, a: &AbilityRef, target: InstanceId) {
    place(b, a, target);
    let own = pack(b, a);
    for i in own.sent.max(0) as usize..own.active.max(0) as usize {
        let own = b.ability(a).own.get::<Pack>();
        // 3039448: beyond the lists there is an exception, and nothing after it is done.
        let Some((data, &start)) = own.shots.cruise.get(i).zip(own.starts.get(i)) else {
            return;
        };
        let data = data.clone();
        let to = b.aim_at(target, MountKind(0));
        launch(b, a, &data, (i, Aim::Fixed(start), to));
    }
    let own = pack(b, a);
    own.sent = own.active;
}
/// RuntimeApplyAttack 3039A64.
pub(super) fn join(b: &mut BattleController, a: &AbilityRef, target: InstanceId) {
    if b.ability(a).own.find::<Pack>().is_none() {
        return;
    }
    count(b, a);
    if pack(b, a).sent >= 1 {
        send(b, a, target);
    }
}
/// AttachFunnelProjectileToTarget 3039BB8. False for an ability of another class (33691B8).
pub(in crate::parts) fn attach(
    b: &mut BattleController,
    a: &AbilityRef,
    target: InstanceId,
    index: i32,
) -> bool {
    let Some(own) = b.ability(a).own.find::<Pack>() else {
        return false;
    };
    // 3039CE4: beyond the list there is only a line in the log.
    let data = usize::try_from(index)
        .ok()
        .and_then(|index| Some((index, own.shots.attached.get(index)?.clone())));
    if let Some((index, data)) = data {
        let owner = b.ability_owner(a);
        let (start, to) = (b.aim_at(owner, MountKind(2)), b.hit_mount(target));
        launch(b, a, &data, (index, start, to));
    }
    true
}

impl AbilityClass for Wolves {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Pack {
            shots: self.shots.clone(),
            ..Pack::default()
        });
    }
    /// 30384CC: the count comes from the board of the ability here.
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        self.base.set_data(b, a, owner, data);
        let board = b.board(Some(&b.ability(a).board));
        let active = board.int("cnt").unwrap_or(0).wrapping_add(1);
        let radius = board.number("range_radius").unwrap_or(self.radius);
        let given = data.board.int("cnt").unwrap_or(0).wrapping_add(1);
        let own = pack(b, a);
        (own.active, own.radius, own.given) = (active, radius, given);
        for child in children(b, a) {
            b.give_ability(&child, owner, data);
        }
    }
    /// 303864C
    fn attach(&self, b: &mut BattleController, a: &AbilityRef, owner: InstanceId, dummy: bool) {
        self.base.attach(b, a, owner, dummy);
        for child in children(b, a) {
            b.attach_ability(&child, owner, dummy);
        }
        if self.extra && b.is_character(owner) && pack(b, a).storage.is_none() {
            pack(b, a).storage = extra::storage(b, owner, false);
        }
        count(b, a);
    }
    /// 3039980
    fn reset(&self, b: &mut BattleController, a: &AbilityRef) {
        self.base.reset(b, a);
        let own = pack(b, a);
        own.starts.clear();
        own.sent = 0;
    }
    /// 3038A54
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef) {
        pack(b, a).starts.clear();
        self.base.cast_start(b, a);
    }
    /// 3038B88
    fn cast_on_target(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        target: Option<InstanceId>,
        _: &Effects,
    ) {
        if let Some(target) = target {
            send(b, a, target);
        }
    }
    /// 30395A8
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        self.base.detached(b, a);
        if self.clears {
            b.clear_shots(a);
        }
        pack(b, a).sent = 0;
        for child in children(b, a) {
            b.detach_ability(&child);
        }
        pack(b, a).storage = None;
    }
}
