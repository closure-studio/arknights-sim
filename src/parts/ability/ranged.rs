//! RangedAttack (cs 841170) and its projectiles: from where and to where they fly, and what waits for them.
use super::hit::BasicAttack;
use crate::engine::ability::AbilityClass;
use crate::engine::action::ActionList;
use crate::engine::projectile::{Launch, Origin};
use crate::engine::{
    Arg, BattleController, BlackboardValue, Fp, InstanceId, ObjectPtr, Routine, Step, UnitEvent,
    wait_for_fixed_seconds_fp, wait_while_for_fixed_seconds_fp,
};
use crate::entity::{
    AbilityEvent, AbilityRef, Aim, Effects, FinishReason, Finished, MountKind, ProjectileData,
    RANGED, States,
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
    /// How many more go to each target after its own, before the rest of AfterCastOnTarget (3032388).
    fn salvo(&self, _: &BattleController, _: &AbilityRef) -> i32 {
        0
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
/// 3018DAC / 3034E3C: even an attack that nothing casts gets its ordinary ranged damage node on SetData.
#[derive(Debug)]
pub(super) struct Unfired(pub BasicAttack);
impl AbilityClass for Unfired {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.0)
    }
    fn apply_way(&self, _: &BattleController, _: &AbilityRef) -> u8 {
        RANGED
    }
}
/// 30300E8.
fn shot_actions(b: &mut BattleController, a: &AbilityRef, event: u8) -> Option<ActionList> {
    if event != 0 {
        return None;
    }
    let actions = b.basic_actions(a)?;
    b.prepare_shot(a, &actions);
    Some(actions)
}
/// An attack without a projectile key: 29FD0A0 finds no prefab and 26DF718 starts nothing, but the attack is cast
/// (302D0CC). Its buffs, attachments and hits would have gone with the projectile (302C61C). Another ability can still
/// launch one in its name (3038C2C), which takes the hits along.
#[derive(Debug)]
pub(crate) struct Keyless(pub BasicAttack);
impl AbilityClass for Keyless {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.0)
    }
    fn apply_way(&self, _: &BattleController, _: &AbilityRef) -> u8 {
        RANGED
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
        shot_actions(b, a, event)
    }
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
        self.0.cast_on_target(b, a, target, &direct);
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

/// MultiRangedAttackWithSalvo: several for each target, each beside it by an offset of its own.
#[derive(Debug)]
pub(crate) struct Salvo {
    pub base: super::attack::Several,
    /// `_salvoCount` of `_useSalvo`, by the spell.
    pub counts: Vec<i32>,
    /// `_targetPosOffsets` of `_useTargetPosOffset`, by the projectile of the cast.
    pub offsets: Option<Vec<f32>>,
}
impl RangedKind for Salvo {
    /// 3032448, 3032470: a spell beyond the list, or a count below two, adds nothing.
    fn salvo(&self, b: &BattleController, a: &AbilityRef) -> i32 {
        let count = self.counts.get(b.ability(a).cast.spells as usize);
        count.map_or(0, |count| (count - 1).max(0))
    }
    fn first_places(&self) -> bool {
        self.base.first_places()
    }
    fn shot(&self, b: &BattleController, a: &AbilityRef, own: &Shooting) -> Arc<ProjectileData> {
        self.base.shot(b, a, own)
    }
    /// 30328FC: the board of the ability has the offset before the projectile copies it. Beyond the list it is 0.
    fn create(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        own: &Shooting,
        target: Aim,
    ) -> Option<InstanceId> {
        if let Some(offsets) = &self.offsets {
            let index = flying(b, a).launched;
            let offset = offsets.get(index).copied().unwrap_or(0.);
            let board = b.ability(a).board.clone();
            b.write(
                Some(&board),
                "projectile_target_pos_offset",
                BlackboardValue::Number(offset),
            );
        }
        flying(b, a).launched += 1;
        self.base.create(b, a, own, target)
    }
}

#[derive(Debug)]
pub(crate) struct Burst {
    pub base: Ranged<Plain>,
    pub projectiles: Vec<Arc<ProjectileData>>,
}

#[derive(Clone, Default)]
struct BurstState {
    cached: i32,
}

fn burst_count(b: &BattleController, a: &AbilityRef) -> Option<usize> {
    let i = b.behaviour_index::<crate::parts::behaviour::counter::Count>(a)?;
    let c = b.behaviour::<crate::parts::behaviour::counter::Count>(a, i);
    Some((c.max_count() - c.used).max(0) as usize)
}

fn discard_burst(b: &mut BattleController, a: &AbilityRef, soft: bool) {
    if let Some(i) = b.behaviour_index::<crate::parts::behaviour::counter::Count>(a) {
        b.behaviour_mut::<crate::parts::behaviour::counter::Count>(a, i)
            .discard(soft);
        crate::parts::behaviour::counter::Count::sync(b, a, i);
    }
}

impl RangedKind for Burst {
    fn create(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        own: &Shooting,
        target: Aim,
    ) -> Option<InstanceId> {
        let id = own.create(b, a, &self.shot(b, a, own), target);
        if id.is_some() {
            discard_burst(b, a, true);
        }
        id
    }

    fn shot(&self, b: &BattleController, a: &AbilityRef, _: &Shooting) -> Arc<ProjectileData> {
        let index = b
            .ability(a)
            .own
            .get::<BurstState>()
            .cached
            .saturating_sub(1) as usize;
        self.projectiles[index.min(self.projectiles.len() - 1)].clone()
    }
}

impl AbilityClass for Burst {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(BurstState::default());
    }
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef) {
        self.base.cast_start(b, a);
        let cached = burst_count(b, a).unwrap_or_default() as i32;
        b.ability_mut(a).own.get_mut::<BurstState>().cached = cached;
    }
    fn shot_actions(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        event: u8,
    ) -> Option<ActionList> {
        let list = self.base.shot_actions(b, a, event)?;
        let count = b.ability(a).own.get::<BurstState>().cached.max(1) as usize;
        let mut repeated = ActionList::default();
        for _ in 0..count {
            repeated = repeated.joined(&list);
        }
        b.prepare_shot(a, &repeated);
        Some(repeated)
    }
    fn cast_end(&self, b: &mut BattleController, a: &AbilityRef, reason: FinishReason) {
        self.base.cast_end(b, a, reason);
        if burst_count(b, a) == Some(0) {
            discard_burst(b, a, false);
        }
        b.ability_mut(a).own.get_mut::<BurstState>().cached = 0;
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
    /// m_projectileCount of a MultiRangedAttackWithSalvo.
    launched: usize,
}
fn flying<'a>(b: &'a mut BattleController, a: &AbilityRef) -> &'a mut Flying {
    b.ability_mut(a).own.get_mut()
}

/// m_projectiles.
pub(super) fn tracked<'a>(b: &'a mut BattleController, a: &AbilityRef) -> &'a mut Vec<ObjectPtr> {
    &mut flying(b, a).shots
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
            Destination::Target => return b.hit_mount(target),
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

/// CrossRangedAttack.DoCastOnTargets 3023A40, FixedPosition 27CC284.
#[derive(Debug)]
pub(super) struct Cross {
    pub base: Ranged<Plain>,
    pub eight: bool,
}
impl AbilityClass for Cross {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn cast_on_targets(&self, b: &mut BattleController, a: &AbilityRef, _: &Effects) -> bool {
        let [up, right, down, left] = crate::math::DIRECTIONS;
        let mut shoot = |direction| {
            let (x, y) = b.ability_position(b.ability_owner(a));
            self.base.shoot(b, a, Aim::Directed([x, y, -0.], direction));
        };
        for dir in [up, down, right, left] {
            shoot(dir);
        }
        if self.eight {
            for (x, _) in [right, left] {
                for (_, y) in [up, down] {
                    shoot((x, y));
                }
            }
        }
        false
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
        let more = (event == self.event && !self.actions.is_empty())
            .then(|| b.bind_shared_hits(a, &self.actions));
        let actions = match (own.flatten(), more) {
            (Some(own), Some(more)) => own.joined(&more),
            (own, more) => own.or(more)?,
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

/// RangedAttackWithDoubleConfirm: the first cast only notes where the target is.
#[derive(Debug)]
pub(crate) struct DoubleConfirm {
    pub base: Ranged<Plain>,
    /// `_checkCanUseAbilityFlag`
    pub checks: bool,
    /// `_useCachedPositionForced`
    pub forced: bool,
}
/// m_hasFirstConfirm and m_cachedPosition.
#[derive(Clone, Copy, Default)]
struct Confirmed {
    first: bool,
    at: Option<Vec2>,
}
impl AbilityClass for DoubleConfirm {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Confirmed::default());
    }
    /// 3036A40
    fn casts_at(&self, b: &BattleController, a: &AbilityRef) -> Vec2 {
        let at = b.ability(a).own.get::<Confirmed>().at;
        at.unwrap_or_else(|| self.base.casts_at(b, a))
    }
    /// 3036AD8
    fn reset(&self, b: &mut BattleController, a: &AbilityRef) {
        self.base.reset(b, a);
        *b.ability_mut(a).own.get_mut() = Confirmed::default();
    }
    /// 3036818
    fn cast_on(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        target: Option<InstanceId>,
        once: Option<Finished>,
        first: bool,
    ) -> bool {
        if self.checks && !b.unit(b.ability_owner(a)).can_attack() {
            if let Some(done) = once {
                done(b, a, FinishReason::Interrupted, false);
            }
            *b.ability_mut(a).own.get_mut() = Confirmed::default();
            return false;
        }
        if b.ability(a).own.get::<Confirmed>().first {
            let target = target.filter(|_| !self.forced);
            let cast = self.base.cast_on(b, a, target, once, first);
            *b.ability_mut(a).own.get_mut() = Confirmed::default();
            return cast;
        }
        let at = target.map(|id| b.ability_position(id));
        let own = b.ability_mut(a).own.get_mut::<Confirmed>();
        own.first = true;
        own.at = at.or(own.at);
        if let Some(done) = once {
            done(b, a, FinishReason::Normal, false);
        }
        true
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
    pub(super) fn shoot(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        target: Aim,
    ) -> Option<InstanceId> {
        let id = self.kind.create(b, a, &self.own, target)?;
        track(b, a, id);
        Some(id)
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
        shot_actions(b, a, event)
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
        // 303288C.
        own.launched = 0;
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
            for _ in 0..self.kind.salvo(b, a) {
                self.shoot(b, a, aim);
            }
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

/// FuzeSkill2RangedAttack (3027868, 30278D0, 3027EAC, 3027FB0, 30280BC, 30283CC).
#[derive(Debug)]
pub(crate) struct FuzeSkill2 {
    pub base: Arc<dyn AbilityClass>,
    pub own: Shooting,
    pub kind: super::attack::Several,
    pub offset: f32,
    pub begin_offset: f32,
}

#[derive(Clone, Default)]
struct FuzeState {
    hit_time: usize,
    targets: [Vec2; 5],
    start: [f32; 3],
    face: Vec2,
}

impl AbilityClass for FuzeSkill2 {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(self.base.as_ref())
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(FuzeState::default());
    }
    /// 3027868: allowNoTarget is always true.
    fn allows_no_target(&self, _: &BattleController, _: &AbilityRef) -> bool {
        true
    }
    /// 30278D0: collect up to 3 WALK-passable tiles 2 ahead and build 5 FixedPosition targets.
    fn cast_start(&self, b: &mut BattleController, a: &AbilityRef) {
        self.base.cast_start(b, a);
        b.ability_mut(a).own.get_mut::<FuzeState>().hit_time = 0;
        let owner = b.ability_owner(a);
        let dir = b.unit(owner).direction as usize;
        if dir >= 4 {
            return;
        }
        let owner_pos = b.root_position(owner);
        let grid = b.grid(owner);
        // 30284C4–30287B0: TARGET_GRIDPOSITION_LIST (row, col) per direction UP/RIGHT/DOWN/LEFT.
        const TARGET_OFFSETS: [[(i32, i32); 3]; 4] = [
            [(2, 1), (2, 0), (2, -1)],
            [(-1, 2), (0, 2), (1, 2)],
            [(-2, -1), (-2, 0), (-2, 1)],
            [(1, -2), (0, -2), (-1, -2)],
        ];
        // 302880C–30288D0: PROJEJCTILE_OFFSET_DIRECTION = [left, up, right, down].
        const OFFSET_DIR: [Vec2; 4] = [(-1., 0.), (0., 1.), (1., 0.), (0., -1.)];
        // 30288F8–3028970: BEGIN_OFFSET_POSITION in mapPositionV3 (x, y, z).
        const BEGIN_OFFSET: [[f32; 3]; 4] = [
            [0., 1.5, -0.2],
            [1.5, 0., -0.2],
            [0., -1.5, -0.2],
            [-1.5, 0., -0.2],
        ];
        let mut tiles = TARGET_OFFSETS[dir].into_iter().filter_map(|(dr, dc)| {
            let cell = GridPosition {
                row: grid.row + dr,
                col: grid.col + dc,
            };
            b.map()
                .passable(cell, crate::stage::map::MotionMode::Walk)
                .then(|| cell.center())
        });
        let Some(first) = tiles.next() else { return };
        let last = tiles.next_back().unwrap_or(first);
        let od = OFFSET_DIR[dir];
        let start = (first.0 + od.0 * -0.5, first.1 + od.1 * -0.5);
        let end = (last.0 + od.0 * 0.5, last.1 + od.1 * 0.5);
        let diff = (end.0 - start.0, end.1 - start.1);
        let unit = crate::math::norm(diff);
        let base = (
            start.0 + unit.0 * self.begin_offset,
            start.1 + unit.1 * self.begin_offset,
        );
        let step = (diff.0 * self.offset, diff.1 * self.offset);
        let mut targets = [(0., 0.); 5];
        for (i, slot) in targets.iter_mut().enumerate() {
            let k = i as f32;
            *slot = (base.0 + step.0 * k, base.1 + step.1 * k);
        }
        let bo = BEGIN_OFFSET[dir];
        let start_pos = [
            owner_pos[0] + bo[0],
            owner_pos[1] + bo[1],
            owner_pos[2] + bo[2],
        ];
        let face = b.unit(owner).face_to;
        let state = b.ability_mut(a).own.get_mut::<FuzeState>();
        state.targets = targets;
        state.start = start_pos;
        state.face = face;
    }
    /// 3027EAC, 3027FB0, 30280BC: fire one projectile per hit from start_pos to targets[m_hitTime].
    fn cast_on_targets(&self, b: &mut BattleController, a: &AbilityRef, _: &Effects) -> bool {
        if b.ability(a).owner.lock(b).is_none() {
            return false;
        }
        let state = b.ability(a).own.get::<FuzeState>();
        let Some(target) = state.targets.get(state.hit_time) else {
            return false;
        };
        let data = self.kind.shot(b, a, &self.own);
        b.launch(Launch {
            data: &data,
            from: Origin::Ability(a.clone()),
            start: Aim::Directed(state.start, state.face),
            target: Aim::Fixed([target.0, target.1, 0.]),
        });
        b.ability_mut(a).own.get_mut::<FuzeState>().hit_time += 1;
        true
    }
}
