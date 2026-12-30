//! RangedAttack (cs 841170) and its projectiles: from where and to where they fly, and what waits for them.
use super::hit::BasicAttack;
use crate::engine::ability::AbilityClass;
use crate::engine::action::ActionList;
use crate::engine::projectile::{Launch, Origin};
use crate::engine::{
    Arg, BattleController, Fp, InstanceId, ObjectPtr, Routine, Step, UnitEvent,
    wait_for_fixed_seconds_fp, wait_while_for_fixed_seconds_fp,
};
use crate::entity::{
    AbilityEvent, AbilityRef, Aim, Effects, FinishReason, MountKind, ProjectileData, RANGED, States,
};
use crate::math::Vec2;
use crate::parts::node::hit::DamageKind;
use crate::stage::GridPosition;
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

/// ProjectileDestinationType. All but the first are places, so nobody is traced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Destination {
    Target,
    Input,
    TargetPlace,
    TargetTile,
    /// Where the target is, at the height of its tile.
    OverTile,
}
/// Where one flies to when no target is left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Lost {
    Nowhere,
    Tile,
    Point,
}
/// Entity.MountPointGroup (cs 490846).
#[derive(Clone, Debug)]
pub(crate) struct MountGroup {
    pub random: bool,
    pub points: Vec<MountKind>,
}
impl MountGroup {
    /// GetNextMountPoint 27C8628: the caller owns the cursor, including across casts.
    pub(crate) fn next(&self, b: &mut BattleController, turn: &mut usize) -> MountKind {
        match self.points.as_slice() {
            [] => MountKind(0),
            [only] => *only,
            points if self.random => {
                *turn = b.random_imp().range_int(0, points.len() as i32) as usize;
                points[*turn]
            }
            points => {
                let point = points[*turn];
                *turn = (*turn + 1) % points.len();
                point
            }
        }
    }
}
#[derive(Clone, Debug)]
pub(crate) struct Shooting {
    pub shot: Arc<ProjectileData>,
    pub mount: MountKind,
    pub group: Option<MountGroup>,
    pub to: Destination,
    pub lost: Lost,
    /// `_useCachedAtkOnly` with `_transferSource`.
    pub cached: Option<bool>,
    pub waits: bool,
    /// `_notClearProjectileWhenCastEnd`.
    pub keeps: bool,
    pub tells_end: bool,
    /// `_waitForAnimEndWhenProjectileInvalid` with `_minPostDelayWhenProjectileInvalid`.
    pub anim_end: Option<f32>,
    pub tells_start: bool,
}

/// The virtual methods that only the classes of RangedAttack have (slots 119 to 122).
pub(crate) trait RangedKind:
    Debug + Send + Sync + UnwindSafe + RefUnwindSafe + 'static
{
    fn waits(&self, _: &BattleController, _: &AbilityRef, own: &Shooting) -> bool {
        own.waits
    }
    fn to_point(&self, _: &BattleController, _: &AbilityRef, own: &Shooting) -> bool {
        own.lost == Lost::Point
    }
    fn create(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        own: &Shooting,
        target: Aim,
    ) -> Option<InstanceId> {
        own.create(b, a, &self.shot(b, a, own), target)
    }
    /// Whether the spells after the first fly to where the targets of the first were as it was cast.
    fn first_places(&self) -> bool {
        false
    }
    /// GetProjectileKey.
    fn shot(&self, _: &BattleController, _: &AbilityRef, own: &Shooting) -> Arc<ProjectileData> {
        own.shot.clone()
    }
}
#[derive(Debug)]
pub(crate) struct Plain;
impl RangedKind for Plain {}
/// 30366A0. The end of a cast reads the field instead (302CF4C).
#[derive(Debug)]
pub(crate) struct Waiting;
impl RangedKind for Waiting {
    fn waits(&self, _: &BattleController, _: &AbilityRef, _: &Shooting) -> bool {
        true
    }
}

#[derive(Debug)]
pub(crate) struct Ranged<K, D = crate::entity::DamageType> {
    pub base: BasicAttack<D>,
    pub own: Shooting,
    pub kind: K,
}
#[derive(Clone, Default)]
struct Flying {
    /// m_projectiles.
    shots: Vec<ObjectPtr>,
    /// m_mountPointsCache, m_mountPointIndex.
    mounts: Vec<MountKind>,
    next: usize,
    /// MountPointGroup.m_index, which outlives a cast.
    turn: usize,
    /// m_locationsFirstSpellCastTo.
    first: Vec<Vec2>,
}
fn flying<'a>(b: &'a mut BattleController, a: &AbilityRef) -> &'a mut Flying {
    b.ability_mut(a).own.get_mut()
}

pub(super) fn track(b: &mut BattleController, a: &AbilityRef, id: InstanceId) {
    let shot = ObjectPtr::new(b, id);
    flying(b, a).shots.push(shot);
}

impl Shooting {
    /// _GetMountPoint 303577C.
    fn mount(&self, b: &mut BattleController, a: &AbilityRef) -> MountKind {
        let own = flying(b, a);
        let Some(&mount) = own.mounts.get(own.next) else {
            return self.mount;
        };
        own.next += 1;
        mount
    }
    /// 302D0CC.
    pub fn create(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        data: &Arc<ProjectileData>,
        target: Aim,
    ) -> Option<InstanceId> {
        let owner = b.ability_owner(a);
        let mount = self.mount(b, a);
        let id = b.launch(Launch {
            data,
            from: Origin::Ability(a.clone()),
            start: b.aim_at(owner, mount),
            target,
        })?;
        if self.tells_start {
            let own = ObjectPtr::new(b, id);
            b.emit(UnitEvent::ProjectileCreated, owner, Arg::Projectile(own));
        }
        Some(id)
    }
    /// 302C718.
    fn aim(&self, b: &BattleController, a: &AbilityRef, target: InstanceId) -> Aim {
        let place = b.root_position(target);
        let tile = || {
            b.root_tile(target)
                .map_or([0.; 3], |tile| b.tile_point(tile))
        };
        Aim::Fixed(match self.to {
            Destination::Target => return b.aim_at(target, MountKind::HIT),
            Destination::Input => {
                let (x, y) = b.ability(a).cast.point;
                [x, y, 0.]
            }
            Destination::TargetPlace => place,
            Destination::TargetTile => tile(),
            Destination::OverTile => [place[0], place[1], tile()[2]],
        })
    }
    /// RebuildMountPointCacheIfNeeded 30350B0: one for each target. One point needs no draw.
    fn mounts(&self, b: &mut BattleController, a: &AbilityRef) {
        let Some(group) = &self.group else {
            return;
        };
        let count = b.ability(a).cast.targets.len();
        let mut turn = flying(b, a).turn;
        let mounts = (0..count).map(|_| group.next(b, &mut turn)).collect();
        let own = flying(b, a);
        (own.mounts, own.next, own.turn) = (mounts, 0, turn);
    }
}

/// NoTargetRangedAttack fires a volley even when none of the cast targets survived.
#[derive(Debug)]
pub(super) struct NoTarget {
    pub base: Ranged<super::attack::Several>,
    pub from_board: bool,
    pub sector: bool,
    pub angle: f32,
    pub count: i32,
    pub start: f32,
    pub end: f32,
    pub spacing: f32,
}
#[derive(Clone, Copy, Default)]
struct Volley {
    count: usize,
    angle: f32,
    step: f32,
    offset: f32,
    spacing: f32,
}
impl AbilityClass for NoTarget {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Volley::default());
    }
    // 3033220. TryGetInt / TryGetFloat write zero on failure (4352414, 4351CBC).
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &crate::entity::Assignment,
    ) {
        self.base.set_data(b, a, owner, data);
        let board = b.board(Some(&b.ability(a).board));
        let number = |key, value| {
            if self.from_board {
                board.number(key).unwrap_or_default()
            } else {
                value
            }
        };
        let n = if self.from_board {
            board.int("projectileNum").unwrap_or_default()
        } else {
            self.count
        };
        let count = n.max(0) as usize;
        let mut volley = Volley {
            count,
            angle: self.angle,
            ..Volley::default()
        };
        if self.sector {
            let start = number("startAngle", self.start);
            let end = number("endAngle", self.end);
            volley.angle += start;
            if count > 1 {
                volley.step = (end - start) / (count - 1) as f32;
            }
        } else {
            volley.spacing = number("perOffset", self.spacing);
            volley.offset = (count as f32 - 1.) * volley.spacing * 0.5;
        }
        *b.ability_mut(a).own.get_mut() = volley;
    }
    // 3033540: rotate by spell index in the shared list, not necessarily the newest shot.
    fn cast_on_targets(&self, b: &mut BattleController, a: &AbilityRef, _: &Effects) -> bool {
        use crate::parts::projectile::movement::orbit::{half_angle, rotate_z};
        let v = *b.ability(a).own.get::<Volley>();
        for i in 0..v.count {
            let (x, y) = b.ability(a).cast.point;
            let Some(id) = self
                .base
                .kind
                .create(b, a, &self.base.own, Aim::Fixed([x, y, 0.]))
            else {
                continue;
            };
            track(b, a, id);
            let graphic = b.shot(id).graphic;
            if graphic != ObjectPtr::NULL {
                flying(b, a).shots.push(graphic);
            }
            let index = b.ability(a).cast.spells as usize * v.count + i;
            let Some(ptr) = flying(b, a).shots.get(index).copied() else {
                continue;
            };
            let Some(id) = ptr.lock(b) else { continue };
            let q = half_angle(v.angle + v.step * i as f32);
            let shot = b.shot_mut(id);
            let (x, y) = shot.facing;
            let [x, y, _] = rotate_z(q, [x, y, 0.]);
            shot.facing = (x, y);
            if !self.sector {
                let offset = v.offset - i as f32 * v.spacing;
                shot.position[0] -= y * offset;
                shot.position[1] += x * offset;
            }
            b.moved_colliders(id);
        }
        b.ability(a)
            .cast
            .targets
            .iter()
            .any(|p| p.lock(b).is_some_and(|id| b.alive(id)))
    }
}

/// RangedAttackWithExtraActions and ProjectileToTileWithExtraActionsAbility.
#[derive(Debug)]
pub(crate) struct WithActions<T> {
    pub base: T,
    /// `_actionEvent`, of the projectile.
    pub event: u8,
    pub actions: ActionList,
    /// `_overwriteAbilityActions`
    pub alone: bool,
}
impl<T: AbilityClass + 'static> AbilityClass for WithActions<T> {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    /// 3036BCC / 30573F4
    fn shot_actions(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        event: u8,
    ) -> Option<ActionList> {
        let own = (event == 0 && !self.alone).then(|| b.basic_actions(a));
        let more = (event == self.event && !self.actions.is_empty()).then_some(&self.actions);
        let actions = match (own.flatten(), more) {
            (Some(own), Some(more)) => own.joined(more),
            (own, more) => own.or_else(|| more.cloned())?,
        };
        b.prepare_shot(a, &actions);
        Some(actions)
    }
    /// AbilityStandard.GeneratePurposeMask 2694E6C only asks about the object hit.
    fn purpose(&self, b: &BattleController, a: &AbilityRef) -> u8 {
        if b.ability(a).class.targets_tiles() {
            if self.alone {
                return self.actions.purpose();
            }
            if self.event != 0 {
                return self.base.purpose(b, a);
            }
        }
        self.base.purpose(b, a) | self.actions.purpose()
    }
}

/// RangedAttackWithControllProjectile takes its projectiles along when it goes.
#[derive(Debug)]
pub(crate) struct Controlled(pub Ranged<Waiting>);
impl AbilityClass for Controlled {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.0)
    }
    /// 3036708
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        self.0.detached(b, a);
        b.clear_shots(a);
    }
}

impl<K: RangedKind, D: DamageKind> Ranged<K, D> {
    pub(super) fn take_shots(&self, b: &mut BattleController, a: &AbilityRef) -> Vec<ObjectPtr> {
        std::mem::take(&mut flying(b, a).shots)
    }
    pub(super) fn forget_shots(&self, b: &mut BattleController, a: &AbilityRef) {
        flying(b, a).shots.clear();
    }
    pub(super) fn shoot(&self, b: &mut BattleController, a: &AbilityRef, target: Aim) {
        let Some(id) = self.kind.create(b, a, &self.own, target) else {
            return;
        };
        track(b, a, id);
    }
    fn to_first_places(&self, b: &BattleController, a: &AbilityRef) -> bool {
        self.kind.first_places() && b.ability(a).cast.spells >= 1
    }
}
impl<K: RangedKind, D: DamageKind> AbilityClass for Ranged<K, D> {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Flying::default());
    }
    fn apply_way(&self, _: &BattleController, _: &AbilityRef) -> u8 {
        RANGED
    }
    fn cached_damage(&self, _: &BattleController, _: &AbilityRef) -> Option<bool> {
        self.own.cached
    }
    fn event_actions(
        &self,
        _: &BattleController,
        _: &AbilityRef,
        _: AbilityEvent,
    ) -> Option<ActionList> {
        None
    }
    /// 30300E8.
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
    /// 3031248.
    fn reset(&self, b: &mut BattleController, a: &AbilityRef) {
        self.base.reset(b, a);
        let own = flying(b, a);
        own.shots.clear();
        own.mounts.clear();
    }
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef) {
        self.base.cast_start(b, a);
        let own = flying(b, a);
        own.shots.clear();
        // 3030DB8.
        own.first.clear();
    }
    /// 3030BF4, 3030B3C.
    fn update_targets(&self, b: &mut BattleController, a: &AbilityRef, refresh: bool) -> bool {
        let found = self.base.update_targets(b, a, refresh);
        self.own.mounts(b, a);
        found || self.to_first_places(b, a)
    }
    /// 302DF04: without a target it can still shoot, and still answers that there was none.
    fn cast_on_targets(&self, b: &mut BattleController, a: &AbilityRef, effects: &Effects) -> bool {
        // 30301AC.
        if self.to_first_places(b, a) {
            let places = flying(b, a).first.clone();
            for &(x, y) in &places {
                self.shoot(b, a, Aim::Fixed([x, y, 0.]));
            }
            return !places.is_empty();
        }
        if self.base.cast_on_targets(b, a, effects) {
            return true;
        }
        if !b.allows_no_target(a) {
            return false;
        }
        let (x, y) = b.ability(a).cast.point;
        if self.own.lost == Lost::Tile {
            let (x, y) = GridPosition::from_vector_position(x, y).center();
            self.shoot(b, a, Aim::Fixed([x, y, 0.]));
        } else if self.kind.to_point(b, a, &self.own) {
            self.shoot(b, a, Aim::Fixed([x, y, 0.]));
        }
        false
    }
    /// 302C61C: buffs and attachments go with the projectile.
    fn cast_on_target(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        target: Option<InstanceId>,
        effects: &Effects,
    ) {
        let direct = Effects {
            actions: effects.actions.clone(),
            ..Effects::default()
        };
        self.base.cast_on_target(b, a, target, &direct);
        if let Some(target) = target {
            let aim = self.own.aim(b, a, target);
            self.shoot(b, a, aim);
            // 30305DC.
            if self.kind.first_places() && b.ability(a).cast.spells == 0 {
                let place = b.ability_position(target);
                flying(b, a).first.push(place);
            }
        }
    }
    /// 3035C50.
    fn wait_postdelay(&self, b: &mut BattleController, a: &AbilityRef) -> Routine {
        if !self.kind.waits(b, a, &self.own) {
            return self.base.wait_postdelay(b, a);
        }
        let stop = self.base.base.base.break_on_death;
        let (tells, anim_end, me) = (self.own.tells_end, self.own.anim_end, a.clone());
        let mut step = 0;
        Routine::new(move |b| {
            step += 1;
            let a = me.clone();
            match step {
                1 => Step::Child(wait_while_for_fixed_seconds_fp(
                    move |b| {
                        let shots = flying(b, &a).shots.clone();
                        shots.iter().any(|shot| shot.lock(b).is_some())
                    },
                    Fp::from(3600),
                )),
                2 => {
                    flying(b, &a).shots.clear();
                    if tells {
                        let owner = b.ability_owner(&a);
                        b.emit(UnitEvent::AttackFinished, owner, Arg::Ability(a.clone()));
                    }
                    let cast = &b.ability(&a).cast;
                    let rest = cast.duration - (b.fixed_play_time() - cast.started);
                    // 305127C uses a fixed wait even when the animation ends earlier.
                    let rest = if b.ability(&a).class.targets_tiles() {
                        rest.max(Fp::from_float(anim_end.unwrap_or_default()))
                    } else {
                        rest
                    };
                    match anim_end.filter(|_| !b.ability(&a).class.targets_tiles()) {
                        Some(least) => {
                            let limit = rest.max(Fp::from_float(least));
                            let end = UnitEvent::AnimationEnd;
                            Step::Child(b.wait_ability_event(&a, end, limit, stop))
                        }
                        None if rest.above(Fp::from(0)) => {
                            Step::Child(wait_for_fixed_seconds_fp(rest))
                        }
                        None => Step::Done,
                    }
                }
                _ => Step::Done,
            }
        })
    }
    /// 302CF4C.
    fn cast_end(&self, b: &mut BattleController, a: &AbilityRef, reason: FinishReason) {
        self.base.cast_end(b, a, reason);
        if self.own.waits && !self.own.keeps {
            b.clear_shots(a);
        }
        flying(b, a).mounts.clear();
    }
    /// ClearProjectile 3035480.
    fn clear_shots(&self, b: &mut BattleController, a: &AbilityRef) {
        let mut at = 0;
        while let Some(&shot) = flying(b, a).shots.get(at) {
            b.stop_shots(&[shot]);
            at += 1;
        }
        flying(b, a).shots.clear();
    }
    /// 3035A80.
    fn attack_time_changed(&self, b: &mut BattleController, a: &AbilityRef, value: Fp) {
        self.base.attack_time_changed(b, a, value);
        let mut at = 0;
        while let Some(&shot) = flying(b, a).shots.get(at) {
            if let Some(id) = shot.lock(b) {
                b.shot_time_changed(id, value);
            }
            at += 1;
        }
    }
}
