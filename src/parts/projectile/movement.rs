//! BasicMovement (cs 267334) and those of its classes that fly by themselves. Its virtual methods only call each
//! other, so they are here and not in the engine.
use crate::engine::projectile::ProjectilePart;
use crate::engine::{
    Arg, BattleController, CoroutineId, Fp, InstanceId, Listener, ObjectPtr, UnitEvent,
};
use crate::entity::{Aim, MountKind, PartRef, States};
use crate::math::{DIRECTIONS, EPS};
use crate::stage::GridPosition;
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

mod aglna2;
pub(super) mod angle;
pub(crate) mod course;
mod curves;
pub(crate) use aglna2::{Aglna2, SwitchAnimation};
use course::{Course, Curves};
pub(super) use curves::{BouncedCurve, Brigid};
pub(in crate::parts) mod clemnt;
pub(super) mod edges;
pub(super) mod farthest;
pub(super) mod grid;
pub(crate) mod grouped;
pub(super) mod hover;
pub(in crate::parts) mod narant;
pub(crate) mod oblvns;
pub(super) mod offset;
pub(in crate::parts) mod orbit;
pub(super) mod rebound;
pub(super) mod sector;
mod start;
pub(super) mod wall;
pub(crate) mod whitw2;
pub(super) use orbit::Orbit;
pub(super) use start::{Amiya, Bombd};

type Vec3 = [f32; 3];

/// How it takes its first direction, _InitDirectionByStart 29DC240: the first that is set counts.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Heading {
    Source(Option<Spread>),
    AwayFromSource,
    /// From the source to the target; `true` turns it to the side of the source.
    ToTarget(Spread, bool),
    TargetFace,
    StartToTarget,
    StartFace,
}
/// By which angle: any one up to that of the board, or this part of the way from one end to the other.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Spread {
    Random,
    Ratio { ratio: f32, angle: f32 },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reset {
    /// `_resetToTracetargetMapPosV3`.
    Target,
    /// Only its x and y.
    Plane,
}
/// How its body turns to its direction, RotateToCertainDirection 29DE250. Its y axis is what points there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Turn {
    /// `_freezeRotationXY`, FaceTo2d 2BFE8A8: in the plane.
    Flat,
    /// `_freezeRotationZ`, FaceTo3dUpwardMajor 2BFE90C: out of the plane, about an axis in it.
    Rising,
    /// Neither, FaceToWithCameraForward 2BFEA1C: where its x axis is only a camera knows.
    Camera,
    /// `_exactMatchCameraForward`, FaceTo3dForwardMajor 2BFE994: its z axis is that of the camera, and its y axis what
    /// is left of the direction across that.
    Exact,
}
/// The fields of BasicMovement.
#[derive(Clone, Debug)]
pub(crate) struct Flight {
    pub heading: Heading,
    /// `_useSourceToTargetRandomArcAngleStart` or `_useSourceToTargetArcAngleWithRatio`, also if another heading
    /// comes before them: whoever traces a target does not turn to it at the start (2ED19E8).
    pub keeps_heading: bool,
    pub flat: bool,
    pub turns: Option<Turn>,
    /// `_forceReachedWhenTimeup`.
    pub reaches_at_end: bool,
    /// `_forceResetToTargetPosWhenReached`, `_resetToTargetPosWhenReached`.
    pub reset_always: bool,
    pub reset_without_target: bool,
    pub reset: Reset,
    /// `_handleWithIBuildableTarget`.
    pub keeps_place: bool,
    /// `_fixOnProjectileReached`.
    pub checks_when_reached: bool,
    pub only_in_time: f32,
}

/// BasicMovement in a battle.
#[derive(Clone, Default)]
pub(crate) struct Motion {
    pub origin: Vec3,
    pub direction: Vec3,
    pub target: Vec3,
    pub reached: bool,
    /// m_targetMountPoint and m_startMountPoint, which are not set for a fixed place.
    mount: Option<Aim>,
    start: Option<Aim>,
    /// m_cachedTargetMapPos.
    place: Option<Vec3>,
}

/// projectileDirection 29E2DF8: zero for one that does not move by itself.
pub(in crate::parts) fn heading(b: &BattleController, id: InstanceId) -> crate::math::Vec2 {
    let shot = b.shot(id);
    let own = shot
        .movement
        .and_then(|i| shot.parts[i].own.find::<Motion>());
    own.map_or((0., 0.), |own| (own.direction[0], own.direction[1]))
}

/// What a call of a virtual method knows: the class at its top, and the common fields.
#[derive(Clone, Copy)]
pub(crate) struct Call<'a> {
    top: &'a dyn Moving,
    flight: &'a Flight,
    pub me: PartRef,
}

pub(crate) trait Moving: Debug + Send + Sync + UnwindSafe + RefUnwindSafe + 'static {
    fn state(&self, _: &mut States) {}
    /// v15 movementAdjustable.
    fn adjustable(&self) -> bool {
        true
    }
    /// What Init does before the common part of it.
    fn reset(&self, _: &mut BattleController, _: Call<'_>) {}
    /// v18 OnInit.
    fn set_up(
        &self,
        b: &mut BattleController,
        c: Call<'_>,
        start: &Aim,
        target: &Aim,
    ) -> Result<(), ()> {
        c.set_up(b, start, target).map(|_| ())
    }
    fn born(&self, _: &mut BattleController, _: Call<'_>) {}
    /// What Init does after the common part of it.
    fn ready(&self, _: &mut BattleController, _: Call<'_>) {}
    /// v21 OnInitPose.
    fn pose(&self, b: &mut BattleController, c: Call<'_>) {
        self.tick(b, c, Fp::from(0));
    }
    fn tick(&self, b: &mut BattleController, c: Call<'_>, _: Fp) {
        c.turn(b);
    }
    // 2ED2060: AdvancedMovement._TryCommitPosition.
    fn commit(&self, b: &mut BattleController, c: Call<'_>, next: Vec3) -> bool {
        c.place(b, next);
        true
    }
    /// v20 DoCheckReached. ParacurveMovement has one of its own beside it, so this one does nothing there.
    fn check(&self, _: &mut BattleController, _: Call<'_>) {}
    /// v24 GetTraceTargetMapPosition.
    fn trace_point(&self, b: &BattleController, c: Call<'_>) -> Option<Vec3> {
        c.trace_point(b)
    }
    /// v23 DoCheckReachedInternal.
    fn arrives(&self, b: &mut BattleController, c: Call<'_>) -> bool {
        c.arrives(b)
    }
    /// v22 DealReached.
    fn arrive(&self, b: &mut BattleController, c: Call<'_>) {
        c.arrive(b);
    }
    fn stopped(&self, b: &mut BattleController, c: Call<'_>) {
        c.stopped(b);
    }
    fn follows_logic(&self) -> bool {
        false
    }
    fn end_bounce(&self, _: &mut BattleController, _: Call<'_>) -> bool {
        false
    }
    /// Whether it is a BouncedAdvancedMovement.
    fn bounces(&self) -> bool {
        false
    }
}

/// A movement as a part.
#[derive(Debug)]
pub(crate) struct Movement<K> {
    pub flight: Flight,
    pub kind: K,
}
impl<K: Moving> Movement<K> {
    fn call(&self, me: PartRef) -> Call<'_> {
        Call {
            top: &self.kind,
            flight: &self.flight,
            me,
        }
    }
}
impl<K: Moving> ProjectilePart for Movement<K> {
    fn init_state(&self, own: &mut States) {
        own.add(Motion::default());
        self.kind.state(own);
    }
    fn adjustable(&self) -> Option<bool> {
        Some(self.kind.adjustable())
    }
    /// 29DBA54. The scales of the last flight went with its stop.
    fn init(&self, b: &mut BattleController, me: PartRef, start: &Aim, target: &Aim) {
        let c = self.call(me);
        self.kind.reset(b, c);
        if self.kind.set_up(b, c, start, target).is_err() {
            return;
        }
        self.kind.pose(b, c);
        b.shot_mut(me.projectile).movement = Some(me.index);
        self.kind.ready(b, c);
    }
    fn born(&self, b: &mut BattleController, me: PartRef) {
        self.kind.born(b, self.call(me));
    }
    fn bounces(&self) -> bool {
        self.kind.bounces()
    }
    fn follows_logic(&self) -> bool {
        self.kind.follows_logic()
    }
    /// OnLogicProjectileAttached 2ED9160. Both movements must support the bounce protocol.
    fn logic_attached(&self, b: &mut BattleController, me: PartRef, logic: InstanceId) {
        if !self.kind.follows_logic() {
            return;
        }
        let Some(index) = b.shot(logic).movement else {
            return;
        };
        if !b.shot(logic).parts[index].class.bounces() {
            return;
        }
        let ptr = ObjectPtr::new(b, logic);
        let last = b.shot(logic).position;
        let start = b.shot(me.projectile).position;
        b.shot_mut(me.projectile).logic = ptr;
        let state = b.shot_part_mut::<Bounce>(me);
        state.offset = std::array::from_fn(|i| start[i] - last[i]);
        state.last = last;
        state.travelled = 0.;
        state.weight = 0.;
        self.sync(b, me, logic);
    }
    fn tick(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        let logic = b.shot(me.projectile).logic;
        if logic != ObjectPtr::NULL {
            if logic.lock(b).is_none_or(|id| b.shot(id).stopped) {
                b.stop_shot(me.projectile);
            }
            return;
        }
        self.kind.tick(b, self.call(me), dt);
        if !self.kind.bounces() {
            return;
        }
        let graphic = b
            .shot(me.projectile)
            .graphic
            .lock(b)
            .filter(|&g| b.shot(g).logic.lock(b) == Some(me.projectile));
        if let Some((graphic, index)) = graphic.and_then(|g| Some((g, b.shot(g).movement?))) {
            self.sync(
                b,
                PartRef {
                    projectile: graphic,
                    index,
                },
                me.projectile,
            );
        }
    }
    /// ChangeTraceTarget 2ED9840 or, without a target, EndBounce 2ED99D4.
    fn retarget(&self, b: &mut BattleController, me: PartRef, target: Option<InstanceId>) {
        if !self.kind.bounces() {
            return;
        }
        let Some(target) = target else {
            b.shot_part_mut::<Motion>(me).reached = true;
            b.shot_mut(me.projectile).reached = true;
            let returns = self.kind.end_bounce(b, self.call(me));
            b.shot_part_mut::<Bounce>(me).returns = returns;
            return;
        };
        let own = b.shot_part_mut::<Bounce>(me);
        (own.first, own.waits) = (true, true);
        let mount = b.hit_mount(target);
        b.trace_target(me.projectile, &mount);
        let uid = b.next_unique_id();
        let shot = b.shot_mut(me.projectile);
        shot.parts[me.index].uid = uid;
        let here = Aim::Fixed(shot.position);
        self.init(b, me, &here, &mount);
        let delay = b.shot_part::<Bounce>(me).delay;
        if delay > EPS {
            b.shot_part_mut::<Moved>(me).wait = delay;
        }
    }
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        self.kind.stopped(b, self.call(me));
    }
    /// 29DD724.
    fn reached(&self, b: &mut BattleController, me: PartRef) {
        if self.flight.checks_when_reached && !b.shot_part::<Motion>(me).reached {
            b.shot_part_mut::<Motion>(me).reached = true;
            self.kind.check(b, self.call(me));
        }
    }
}

fn face(b: &BattleController, aim: &Aim) -> (f32, f32) {
    match *aim {
        Aim::Unit(ptr) | Aim::Mount(ptr, _) | Aim::FaceHit(ptr, _) => {
            ptr.lock(b).map_or((0., 0.), |id| b.unit(id).face_to)
        }
        Aim::Directed(_, face) => face,
        Aim::None | Aim::Tile(_) | Aim::Shot(_) | Aim::Fixed(_) => (0., 0.),
    }
}

pub(in crate::parts) fn difference(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn length([x, y, z]: Vec3) -> f32 {
    (z * z + (x * x + y * y)).sqrt()
}
/// Vector3.normalized with its length.
pub(in crate::parts) fn normalized(v: Vec3) -> (Vec3, f32) {
    let long = length(v);
    if long <= EPS {
        ([0.; 3], long)
    } else {
        (v.map(|v| v / long), long)
    }
}
/// CheckDistance 0.1 in the plane.
fn near_flat(a: Vec3, b: Vec3) -> bool {
    let (x, y) = (a[0] - b[0], a[1] - b[1]);
    x * x + y * y <= 0.1 * 0.1
}
fn near(a: Vec3, b: Vec3) -> bool {
    let [x, y, z] = difference(a, b);
    z * z + (x * x + y * y) <= 0.1 * 0.1
}
/// ChangeStateWithHighlandBehaviour 2EA0058. Movement and hit selection can already have run this tick.
#[derive(Debug)]
pub(super) struct Highland {
    pub turn: bool,
    pub clear: bool,
    pub distance: f32,
    pub eps: f32,
    pub highland: bool,
    pub edge: bool,
    pub kinds: i32,
}

/// 2EA0034, 2EA0F98: GetComponent<BasicMovement> on the same object, not a child.
fn beside(b: &BattleController, me: PartRef) -> Option<PartRef> {
    let shot = b.shot(me.projectile);
    let nodes = &shot.data.shape_nodes;
    let mut parts = shot.parts.iter().enumerate();
    parts
        .find(|(i, part)| nodes[*i] == nodes[me.index] && part.class.adjustable().is_some())
        .map(|(index, _)| PartRef { index, ..me })
}
/// The tile before a projectile that flies along an axis.
struct Ahead {
    /// Of [`DIRECTIONS`].
    direction: Option<usize>,
    distance: f32,
    here: GridPosition,
    next: GridPosition,
}
impl Ahead {
    fn of(b: &BattleController, movement: PartRef) -> Self {
        let [dx, dy, _] = normalized(b.shot_part::<Motion>(movement).direction).0;
        let [x, y, _] = b.shot(movement.projectile).position;
        let direction = DIRECTIONS
            .iter()
            .position(|&(u, v)| (dx - u) * (dx - u) + (dy - v) * (dy - v) < EPS * EPS);
        // 2EA0714, 2EA12B8: Repeat(position + 0.5, 1), complemented only for up/right.
        let fraction = |p: f32| (p + 0.5) - (p + 0.5).floor();
        let distance = match direction {
            Some(0) => 1. - fraction(y),
            Some(1) => 1. - fraction(x),
            Some(2) => fraction(y),
            Some(3) => fraction(x),
            _ => 100000.,
        };
        let here = GridPosition::from_vector_position(x, y);
        // 2EA0958, 2EA15D8 truncate the sum, not the projectile position.
        let (u, v) = here.center();
        let next = GridPosition {
            row: (v + dy) as i32,
            col: (u + dx) as i32,
        };
        Self {
            direction,
            distance,
            here,
            next,
        }
    }
}
impl ProjectilePart for Highland {
    fn init_state(&self, own: &mut States) {
        own.add(None::<PartRef>);
    }

    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, _: &Aim) {
        *b.shot_part_mut::<Option<PartRef>>(me) = beside(b, me);
    }

    fn tick(&self, b: &mut BattleController, me: PartRef, _: Fp) {
        let Some(movement) = *b.shot_part::<Option<PartRef>>(me) else {
            return;
        };
        let Ahead {
            direction,
            distance,
            next,
            ..
        } = Ahead::of(b, movement);
        if !(distance > self.eps && distance <= self.distance) {
            return;
        }
        let hit = if b.stage().map.contains(next) {
            let tile = b.tile(next);
            self.highland && tile.highland || tile.kinds & self.kinds != 0
        } else {
            self.edge
        };
        if !hit {
            return;
        }
        if let Some(i) = direction.filter(|_| self.turn) {
            let (x, y) = DIRECTIONS[(i + 1) % 4];
            b.shot_part_mut::<Motion>(movement).direction = [x, y, 0.];
        }
        if self.clear {
            b.shot_mut(me.projectile).hits.clear();
        }
    }
}

/// SmoothLerpDirection 29DE0B4: a direction within a right angle of the old one is taken at once.
fn smooth(old: Vec3, new: Vec3, by: Fp, always: bool) -> Vec3 {
    let dot = old[2] * new[2] + (old[0] * new[0] + old[1] * new[1]);
    if dot >= -EPS && !always {
        return new;
    }
    let by = by.as_float().clamp(0., 1.);
    [0, 1, 2].map(|i| old[i] + (new[i] - old[i]) * by)
}
/// LitePhysicsUtil.Rotate 2AACB98 about (0, 0, -1).
fn turned(v: Vec3, angle: Fp) -> Vec3 {
    let (sin, cos) = orbit::half_angle(angle.as_float());
    orbit::rotate_z((-sin, cos), v)
}

impl Call<'_> {
    fn own<'b>(&self, b: &'b BattleController) -> &'b Motion {
        b.shot_part(self.me)
    }
    fn own_mut<'b>(&self, b: &'b mut BattleController) -> &'b mut Motion {
        b.shot_part_mut(self.me)
    }
    fn position(&self, b: &BattleController) -> Vec3 {
        b.shot(self.me.projectile).position
    }
    fn place(&self, b: &mut BattleController, at: Vec3) {
        b.shot_mut(self.me.projectile).position = at.map(crate::math::round4);
        b.moved_colliders(self.me.projectile);
    }
    fn number(&self, b: &BattleController, key: &str, absent: f32) -> f32 {
        let board = &b.shot(self.me.projectile).payload.board;
        b.board(Some(board)).number(key).unwrap_or(absent)
    }
    fn stop(&self, b: &mut BattleController) {
        b.stop_shot(self.me.projectile);
    }
    fn target(&self, b: &BattleController) -> Option<InstanceId> {
        b.shot_target(self.me.projectile)
    }

    /// OnInit 29DBBA4.
    fn set_up(
        &self,
        b: &mut BattleController,
        start: &Aim,
        target: &Aim,
    ) -> Result<Option<Vec3>, ()> {
        let origin = b.aim_point(start)?.unwrap_or_default();
        let at = b.aim_point(target)?;
        self.own_mut(b).origin = origin;
        self.own_mut(b).start =
            matches!(start, Aim::Mount(..) | Aim::FaceHit(..)).then_some(*start);
        let direction = self.heading(b, start, target, at.unwrap_or_default());
        let place = match (target, self.flight.keeps_place) {
            (Aim::Unit(ptr) | Aim::Mount(ptr, _) | Aim::FaceHit(ptr, _), true) => {
                let operator = ptr.lock(b).is_some_and(|id| !b.is_enemy(id));
                at.filter(|_| operator)
            }
            _ => None,
        };
        let own = self.own_mut(b);
        (own.direction, own.reached, own.place) = (direction, false, place);
        if let Some(at) = at {
            own.target = at;
            if self.flight.flat {
                let ([x, y, _], _) = normalized(difference(at, origin));
                own.direction = [x, y, 0.];
            }
        }
        let moves = matches!(
            target,
            Aim::Mount(..) | Aim::FaceHit(..) | Aim::Unit(_) | Aim::Shot(_)
        );
        own.mount = moves.then_some(*target);
        Ok(at)
    }

    fn heading(&self, b: &mut BattleController, start: &Aim, target: &Aim, to: Vec3) -> Vec3 {
        let id = self.me.projectile;
        let source = b.shot_source(id);
        let from = source.map_or([0.; 3], |id| b.root_position(id));
        let heading = |aim| {
            let (x, y) = face(b, aim);
            [x, y, 0.]
        };
        match self.flight.heading {
            Heading::Source(spread) => {
                let (x, y) =
                    source.map_or((0., 0.), |id| DIRECTIONS[usize::from(b.unit(id).direction)]);
                match spread {
                    None => [x, y, 0.],
                    Some(spread) => turned([x, y, 0.], self.angle(b, spread)),
                }
            }
            Heading::AwayFromSource => difference(self.own(b).origin, from),
            Heading::ToTarget(spread, by_face) => {
                let mut angle = self.angle(b, spread);
                let (direction, _) = normalized(difference(to, from));
                let source = source.filter(|_| by_face).map(|id| b.unit(id));
                if source.is_some_and(|unit| {
                    // UP looking left, or DOWN looking right (29DCA54-5C).
                    let face = crate::entity::parse_direction(unit.face_to, 0.); // 27AF994
                    face == 0 && unit.left || face == 2 && !unit.left
                }) {
                    angle = Fp::from(0) - angle;
                }
                turned(direction, angle)
            }
            Heading::TargetFace => heading(target),
            Heading::StartToTarget => normalized(difference(to, self.own(b).origin)).0,
            // 29DCE20/29DD148: a mount is not its entity. Only XY passes to direction.
            Heading::StartFace if self.flight.turns.is_some() => b
                .mount_face(start)
                .map_or_else(|| heading(start), |[x, y, _]| [x, y, 0.]),
            Heading::StartFace => heading(start),
        }
    }
    fn angle(&self, b: &mut BattleController, spread: Spread) -> Fp {
        match spread {
            Spread::Random => {
                let most = Fp::from_float(self.number(b, "angle", 0.));
                b.random_imp().range_fp(Fp::from(0) - most, most)
            }
            Spread::Ratio { ratio, angle } => {
                let most = Fp::from_float(self.number(b, "angle", angle));
                most * Fp::from(2) * Fp::from_float(ratio) - most
            }
        }
    }

    /// GetTraceTargetMapPosition 29DDD5C: where its target is as long as it is there.
    fn trace_point(&self, b: &BattleController) -> Option<Vec3> {
        let own = self.own(b);
        let now = b.aim_point(&own.mount.unwrap_or(Aim::None)).ok()?;
        Some(now.unwrap_or(own.target))
    }

    /// DoUpdateRotation 29DD5B8, whose result only a collider reads.
    fn turn(&self, b: &mut BattleController) {
        let [x, y, z] = self.own(b).direction;
        let long = length([x, y, z]);
        let Some(turn) = self.flight.turns.filter(|_| long > EPS) else {
            return;
        };
        let (s, c) = crate::entity::Graphic::CAMERA_X;
        let (fy, fz) = (-2. * s * c, 1. - 2. * s * s);
        let ([x, y, z], long) = match turn {
            Turn::Exact => {
                let along = y * fy + z * fz;
                let own = [x, y - along * fy, z - along * fz];
                let long = length(own);
                // LookRotation takes another axis then.
                if long <= EPS {
                    return;
                }
                (own, long)
            }
            _ => ([x, y, z], long),
        };
        let flat = length([x, y, 0.]);
        let ((x, y), tilt) = match turn {
            Turn::Flat if flat > 0. => ((x / flat, y / flat), 1.),
            // The angle of (0, 0) is zero.
            Turn::Flat => ((1., 0.), 1.),
            Turn::Rising | Turn::Camera | Turn::Exact if flat > 0. => {
                ((x / flat, y / flat), flat / long)
            }
            // LookRotation of nothing turns nothing.
            Turn::Rising => ((0., 1.), 1.),
            Turn::Camera | Turn::Exact => ((0., 1.), 0.),
        };
        // 2BFEB20 / 2BFE978: local X is the normalized cross of flight and camera forward.
        let across = if matches!(turn, Turn::Camera | Turn::Exact) {
            let [u, v, _] =
                normalized([y * tilt * fz - z / long * fy, -x * tilt * fz, x * tilt * fy]).0;
            (u * y - v * x, u * x + v * y)
        } else {
            (1., 0.)
        };
        let shot = b.shot_mut(self.me.projectile);
        (shot.facing, shot.tilt, shot.across) = ((y, -x), tilt, across);
        b.moved_colliders(self.me.projectile);
    }

    /// CheckReached 29DDAFC.
    fn reaches(&self, b: &mut BattleController) -> bool {
        if self.own(b).reached {
            return true;
        }
        b.shot(self.me.projectile).ready && self.top.arrives(b, *self)
    }
    fn arrives(&self, b: &mut BattleController) -> bool {
        let limit = self.flight.only_in_time;
        let arrived = if limit > 0. {
            b.shot(self.me.projectile).time >= Fp::from_float(limit)
        } else {
            near(self.own(b).target, self.position(b))
        };
        if arrived {
            self.top.arrive(b, *self);
        }
        arrived
    }
    /// DealReached 29DD904, once in a flight.
    fn arrive(&self, b: &mut BattleController) {
        if self.own(b).reached {
            return;
        }
        // 29DD998: before it is moved and before Reached.
        b.clear_when_reached(self.me.projectile);
        let target = self.target(b);
        let at =
            if self.flight.reset_always || (target.is_none() && self.flight.reset_without_target) {
                let Some(point) = self.top.trace_point(b, *self) else {
                    return;
                };
                Some(point)
            } else if let Some(target) = target {
                let [x, y, z] = b.root_position(target);
                Some(match self.flight.reset {
                    Reset::Target => [x, y, z],
                    Reset::Plane => [x, y, self.position(b)[2]],
                })
            } else {
                self.own(b).place
            };
        self.own_mut(b).reached = true;
        if let Some(at) = at {
            self.place(b, at);
        }
        b.reach(self.me.projectile);
    }
    /// 29DD628.
    fn stopped(&self, b: &mut BattleController) {
        if self.flight.reaches_at_end && !b.shot(self.me.projectile).eliminated {
            self.top.arrive(b, *self);
        }
        b.shot_mut(self.me.projectile).scales.clear();
    }
}

/// HarpoonMovement 2EE2258, 2EE2428. Its own speed changes, not its time scale.
#[derive(Debug)]
pub(crate) struct Harpoon {
    pub speed: f32,
    pub acceleration: f32,
    pub stay: bool,
}
impl Moving for Harpoon {
    fn adjustable(&self) -> bool {
        false
    }
    fn state(&self, own: &mut States) {
        own.add(self.speed);
    }
    fn set_up(
        &self,
        b: &mut BattleController,
        c: Call<'_>,
        start: &Aim,
        target: &Aim,
    ) -> Result<(), ()> {
        c.set_up(b, start, target)?;
        *b.shot_part_mut(c.me) = self.speed;
        let own = c.own_mut(b);
        own.direction = normalized(difference(own.target, own.origin)).0;
        Ok(())
    }
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        c.turn(b);
        let dt = dt.as_float();
        *b.shot_part_mut::<f32>(c.me) += self.acceleration * dt;
        let Some(target) = c.trace_point(b) else {
            return;
        };
        if c.own(b).reached {
            if c.target(b).is_some() {
                c.place(b, target);
            }
            return;
        }
        let here = c.position(b);
        let delta = difference(target, here);
        let (direction, distance) = normalized(delta);
        let own = c.own_mut(b);
        own.target = target;
        own.direction = direction;
        let limit = Fp::from_float(c.flight.only_in_time);
        let time = b.shot(c.me.projectile).time;
        let speed = b.shot_part_mut::<f32>(c.me);
        if limit > Fp::default() && time < limit {
            *speed = distance / (limit - time).as_float();
        }
        let step = dt * *speed;
        let [x, y, z] = delta;
        let next = if z * z + (x * x + y * y) <= step * step {
            target
        } else {
            std::array::from_fn(|i| here[i] + *speed * (dt * direction[i]))
        };
        c.place(b, next);
        // 2EE296C: reach can synchronously hit and attach a lasso before the stop decision.
        if c.reaches(b) && !self.stay {
            let shot = b.shot(c.me.projectile);
            if !shot.stopped && shot.count == 0 {
                c.stop(b);
            }
        }
    }
}

/// NetCatcherMovement 2EEE2A0, 2EEE308, 2EEE4B4, 2EEE698, 2EEE9EC.
#[derive(Debug)]
pub(crate) struct NetCatcher {
    pub speed: f32,
    pub acceleration: f32,
}
impl NetCatcher {
    fn adsorption_pos(b: &BattleController, c: Call<'_>) -> Option<Vec3> {
        super::pull::Net::first_pull_back_destination(b, c.me.projectile)
            .map(|(x, y)| [x, y, 0.])
            .or_else(|| c.trace_point(b))
    }
}
impl Moving for NetCatcher {
    fn state(&self, own: &mut States) {
        own.add(self.speed);
    }
    fn set_up(
        &self,
        b: &mut BattleController,
        c: Call<'_>,
        start: &Aim,
        target: &Aim,
    ) -> Result<(), ()> {
        c.set_up(b, start, target)?;
        *b.shot_part_mut(c.me) = self.speed;
        if let Some(pos) = Self::adsorption_pos(b, c) {
            let own = c.own_mut(b);
            own.target = pos;
            own.direction = normalized(difference(pos, own.origin)).0;
        }
        Ok(())
    }
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        c.turn(b);
        let dt = dt.as_float();
        *b.shot_part_mut::<f32>(c.me) += self.acceleration * dt;
        if c.own(b).reached {
            if c.target(b).is_some() {
                if let Some(pos) = Self::adsorption_pos(b, c) {
                    c.place(b, pos);
                }
            }
            return;
        }
        let Some(target) = Self::adsorption_pos(b, c) else {
            return;
        };
        let here = c.position(b);
        let delta = difference(target, here);
        let (direction, _) = normalized(delta);
        let own = c.own_mut(b);
        own.target = target;
        own.direction = direction;
        let speed = *b.shot_part::<f32>(c.me);
        let step = dt * speed;
        let [x, y, z] = delta;
        let next = if z * z + (x * x + y * y) <= step * step {
            target
        } else {
            std::array::from_fn(|i| here[i] + speed * (dt * direction[i]))
        };
        c.place(b, next);
        if c.reaches(b) {
            let shot = b.shot(c.me.projectile);
            if !shot.stopped && shot.count == 0 {
                c.stop(b);
            }
        }
    }
}

/// `_moveType` of AdvancedMovement. The others from FUNC_WAVE on compute their way from a function and are missing
/// parts.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum MoveType {
    None,
    Trace,
    TraceInLifetime,
    Line,
    Direction,
    Distance,
    /// FUNC_ANGLE_AND_TIME.
    Angle(angle::Wave),
    /// FUNC_CURVE_AND_X_LENGTH.
    Along(Arc<Curves>),
    /// FUNC_TURN_AND_WAVE_TO_TARGET.
    ToTarget(Arc<Curves>),
}
#[derive(Clone, Debug)]
pub(crate) struct Advanced {
    pub way: MoveType,
    pub speed: f32,
    pub speed_key: Option<Arc<str>>,
    pub distance: f32,
    pub comes_back: bool,
    pub back_scale: f32,
    pub delay_to_start: f32,
    pub delay_after: f32,
    pub untrace: bool,
    pub once: bool,
    pub sharp: bool,
    pub inertia: bool,
    pub turn_speed: f32,
    pub dynamic: Option<(f32, f32)>,
    pub force_mount: bool,
    pub turns_early: bool,
    /// `_fixProjectileHasReached`.
    pub stops_when_reached: bool,
}
#[derive(Clone, Default)]
struct Moved {
    speed: f32,
    /// m_delayToStart and m_delayAfterReached.
    wait: f32,
    after: Fp,
    turn: Fp,
    aims: bool,
    back: bool,
    waited: bool,
    ending: Option<CoroutineId>,
    /// movementCalculator, of a way by a function.
    wave: Option<angle::Own>,
    course: Course,
}
impl Advanced {
    fn own(b: &mut BattleController, me: PartRef) -> &mut Moved {
        b.shot_part_mut(me)
    }
    /// CheckStartTick 2ED0D14.
    fn starts(&self, b: &mut BattleController, c: Call<'_>, dt: f32) -> bool {
        let shot = b.shot(c.me.projectile);
        if c.own(b).reached || shot.reached && self.stops_when_reached {
            return false;
        }
        let own = Self::own(b, c.me);
        if own.wait > EPS {
            own.wait -= dt;
            return false;
        }
        true
    }
    /// _UpdateDynamicSpeed 2ED0E94.
    fn hurry(&self, b: &mut BattleController, me: PartRef, dt: f32) {
        let Some((by, last)) = self.dynamic else {
            return;
        };
        let speed = b.shot_part::<Moved>(me).speed;
        if (last - speed) * by <= EPS || (last - speed).abs() <= EPS {
            return;
        }
        let next = by * dt + speed;
        let over = if by > EPS {
            next >= last - EPS
        } else {
            next <= last + EPS
        };
        Self::own(b, me).speed = if over { last } else { next };
    }

    /// MovementCalculator.Init 2ED3DEC of a movement by a function, and before it the target of one that has one
    /// (2ED1B70, 2ED27E8).
    fn plot(&self, b: &mut BattleController, c: Call<'_>, from: Vec3) -> Option<()> {
        let course = match &self.way {
            MoveType::Along(curves) => Course::along(curves, from, c.own(b).direction),
            MoveType::ToTarget(curves) => {
                let target = c.top.trace_point(b, c)?;
                c.own_mut(b).target = target;
                let side = b.dice(0.5);
                Course::to_target(curves, from, c.own(b).direction, target, side)
            }
            _ => return Some(()),
        };
        Self::own(b, c.me).course = course;
        Some(())
    }
    /// SetUnReached 2ED2668.
    fn unreach(b: &mut BattleController, me: PartRef) {
        let own = Self::own(b, me);
        own.waited = false;
        if let Some(ending) = own.ending.take() {
            b.stop_battle_coroutine(ending);
        }
        b.shot_part_mut::<Motion>(me).reached = false;
        b.shot_mut(me.projectile).reached = false;
    }

    /// The next position of OnTick 2ED036C.
    fn next(&self, b: &mut BattleController, c: Call<'_>, tick: Fp) -> Option<Vec3> {
        let dt = tick.as_float();
        let position = c.position(b);
        let direction = c.own(b).direction;
        Some(match &self.way {
            MoveType::None => position,
            MoveType::Along(curves) | MoveType::ToTarget(curves) => {
                let course = &mut Self::own(b, c.me).course;
                match self.way {
                    MoveType::Along(_) => course.go_along(curves, dt),
                    _ => course.go_to_target(curves, dt),
                }
                let (at, direction) = (course.at, course.direction());
                c.own_mut(b).direction = direction;
                // 2ED0560: any step at all.
                Self::own(b, c.me).speed = if dt <= 0. {
                    0.
                } else {
                    length(difference(at, position)) / dt
                };
                at
            }
            MoveType::Line | MoveType::Distance => {
                let ratio = b.shot(c.me.projectile).time_ratio();
                let own = c.own(b);
                [0, 1, 2].map(|i| own.origin[i] + (own.target[i] - own.origin[i]) * ratio)
            }
            MoveType::Angle(wave) => {
                let own = Self::own(b, c.me);
                let (next, direction) = wave.next(own.wave.as_mut()?, tick);
                own.speed = if dt <= 0. {
                    0.
                } else {
                    length(difference(next, position)) / dt
                };
                c.own_mut(b).direction = direction;
                next
            }
            MoveType::Direction => {
                self.hurry(b, c.me, dt);
                let speed = b.shot_part::<Moved>(c.me).speed;
                [0, 1, 2].map(|i| position[i] + dt * direction[i] * speed)
            }
            MoveType::Trace | MoveType::TraceInLifetime => {
                let target = c.top.trace_point(b, c)?;
                c.own_mut(b).target = target;
                let (mut to, long) = normalized(difference(target, position));
                if matches!(self.way, MoveType::TraceInLifetime) {
                    c.own_mut(b).direction = to;
                    let shot = b.shot(c.me.projectile);
                    let by = long / (shot.life - shot.time).as_float();
                    return Some([0, 1, 2].map(|i| position[i] + by * (dt * to[i])));
                }
                if self.inertia {
                    let turn = b.shot_part::<Moved>(c.me).turn * Fp::from_float(dt);
                    to = smooth(direction, to, turn, true);
                }
                c.own_mut(b).direction = to;
                self.hurry(b, c.me, dt);
                let time = b.shot(c.me.projectile).time;
                let limit = Fp::from_float(c.flight.only_in_time);
                if c.flight.only_in_time > 0. && time < limit {
                    Self::own(b, c.me).speed = long / (limit - time).as_float();
                }
                let speed = b.shot_part::<Moved>(c.me).speed;
                if long <= dt * speed {
                    target
                } else {
                    [0, 1, 2].map(|i| position[i] + speed * (dt * to[i]))
                }
            }
        })
    }

    /// _ScheduleDeferredStop 2ED14C8, after which it goes back once.
    fn end_later(&self, b: &mut BattleController, c: Call<'_>, top: impl Moving + Clone) {
        let own = Self::own(b, c.me);
        let (after, before) = (own.after, own.ending.take());
        if let Some(before) = before {
            b.stop_battle_coroutine(before);
        }
        let (me, kind, flight) = (c.me, self.clone(), c.flight.clone());
        let ending = b.shot_after(me.projectile, after.as_float(), move |b, _| {
            kind.ends(
                b,
                Call {
                    top: &top,
                    flight: &flight,
                    me,
                },
            );
        });
        Self::own(b, me).ending = Some(ending);
    }
    fn ends(&self, b: &mut BattleController, c: Call<'_>) {
        if self.comes_back && !b.shot_part::<Moved>(c.me).back {
            self.go_back(b, c);
        } else {
            c.stop(b);
        }
    }
    /// Comeback 2ED2110.
    fn go_back(&self, b: &mut BattleController, c: Call<'_>) {
        let own = c.own(b);
        let Ok(home) = b.aim_point(&own.start.unwrap_or(Aim::None)) else {
            return;
        };
        let known = home.is_some();
        let home = home.unwrap_or(own.origin);
        Self::own(b, c.me).back = true;
        let source = b.shot_source(c.me.projectile);
        match source {
            Some(source) => {
                let mount = b.hit_mount(source);
                c.own_mut(b).mount = Some(mount);
            }
            None => c.stop(b),
        }
        let here = c.position(b);
        let scale = c.number(b, "speed_scale", self.back_scale);
        Self::own(b, c.me).speed *= scale;
        let target = match c.own(b).mount {
            Some(mount) if known || self.force_mount => mount,
            _ => Aim::Fixed(home),
        };
        if c.top.set_up(b, c, &Aim::Fixed(here), &target).is_err() {
            return;
        }
        c.top.tick(b, c, Fp::from(0));
        let life = b.shot(c.me.projectile).life;
        b.ensure_life(c.me.projectile, life, true);
    }
}
impl Moving for Advanced {
    fn state(&self, own: &mut States) {
        own.add(Moved::default());
    }
    /// 2ECFE88.
    fn reset(&self, b: &mut BattleController, c: Call<'_>) {
        let key = self.speed_key.as_deref();
        let speed = key.map_or(self.speed, |key| c.number(b, key, self.speed));
        *Self::own(b, c.me) = Moved {
            speed,
            wait: self.delay_to_start,
            ..Moved::default()
        };
    }
    /// 2ED17A8.
    fn set_up(
        &self,
        b: &mut BattleController,
        c: Call<'_>,
        start: &Aim,
        target: &Aim,
    ) -> Result<(), ()> {
        c.set_up(b, start, target)?;
        let after = Fp::from_float(c.number(b, "projectile_delay_time", self.delay_after));
        let turn = Fp::from_float(c.number(b, "projectile_turn_speed", self.turn_speed));
        let own = Self::own(b, c.me);
        own.after = if own.back { Fp::from(0) } else { after };
        own.turn = turn;
        own.aims = !matches!(
            self.way,
            MoveType::None | MoveType::Direction | MoveType::Angle(_) | MoveType::Along(_)
        );
        match self.way {
            // 2ED19E0: the point of the class itself, which can lie beside the target.
            MoveType::Trace | MoveType::TraceInLifetime => {
                let point = c.top.trace_point(b, c).ok_or(())?;
                let own = c.own_mut(b);
                own.target = point;
                if !c.flight.keeps_heading {
                    own.direction = normalized(difference(own.target, own.origin)).0;
                }
            }
            MoveType::Distance => {
                let own = c.own_mut(b);
                own.target = [0, 1, 2].map(|i| own.origin[i] + own.direction[i] * self.distance);
            }
            MoveType::Angle(_) => {
                let motion = c.own(b);
                let (origin, direction) = (motion.origin, motion.direction);
                let drawn = b.random_imp().next();
                let own = Self::own(b, c.me);
                let speed = Fp::from_float(own.speed);
                own.wave = Some(angle::Own::start(speed, origin, direction, drawn));
            }
            MoveType::Along(_) | MoveType::ToTarget(_) => {
                let from = c.own(b).origin;
                self.plot(b, c, from).ok_or(())?;
            }
            MoveType::None | MoveType::Line | MoveType::Direction => {}
        }
        Ok(())
    }
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        let step = dt.as_float();
        if !self.starts(b, c, step) {
            if self.turns_early {
                c.turn(b);
            }
            return;
        }
        let before = c.own(b).direction;
        let Some(next) = self.next(b, c, dt) else {
            return;
        };
        // 2ED0C68: a failed commit skips smoothing, turning and the arrival check.
        if !c.top.commit(b, c, next) {
            return;
        }
        if !self.sharp {
            let own = c.own_mut(b);
            own.direction = smooth(before, own.direction, dt, false);
        }
        c.turn(b);
        c.top.check(b, c);
    }
    /// 2ED1388: the hit inside CheckReached may already have recycled the projectile.
    fn check(&self, b: &mut BattleController, c: Call<'_>) {
        if !c.reaches(b) || b.instance_uid(c.me.projectile) == 0 {
            return;
        }
        let after = b.shot_part::<Moved>(c.me).after;
        if !after.above(Fp::from(0)) {
            c.stop(b);
            return;
        }
        b.ensure_life(c.me.projectile, after, self.untrace);
        if !self.once || !std::mem::replace(&mut Self::own(b, c.me).waited, true) {
            self.end_later(b, c, self.clone());
        }
    }
    /// 2ED1ECC.
    fn arrives(&self, b: &mut BattleController, c: Call<'_>) -> bool {
        let (target, at) = (c.own(b).target, c.position(b));
        // 2ED1FAC: a wave also comes in the plane.
        let there =
            near(target, at) || matches!(self.way, MoveType::ToTarget(_)) && near_flat(target, at);
        let arrived = b.shot_part::<Moved>(c.me).aims && there;
        if arrived {
            c.top.arrive(b, c);
        }
        arrived
    }
}

#[derive(Debug)]
pub(crate) struct Scan(pub Advanced);
impl Moving for Scan {
    fn state(&self, own: &mut States) {
        self.0.state(own);
    }
    fn reset(&self, b: &mut BattleController, c: Call<'_>) {
        self.0.reset(b, c);
    }
    // 2EF2314 runs after AdvancedMovement (normal map bounds 29650B8/29654B8).
    fn set_up(
        &self,
        b: &mut BattleController,
        c: Call<'_>,
        start: &Aim,
        target: &Aim,
    ) -> Result<(), ()> {
        self.0.set_up(b, c, start, target)?;
        let map = &b.stage().map;
        let y = map.height as f32 * 0.5 - 0.5;
        let origin = [-0.5, y, 0.];
        let target = [map.width as f32 - 0.5, y, 0.];
        let own = c.own_mut(b);
        own.origin = origin;
        own.target = target;
        own.direction = normalized(difference(target, origin)).0;
        c.place(b, origin);
        Ok(())
    }
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        self.0.tick(b, c, dt);
    }
    fn check(&self, b: &mut BattleController, c: Call<'_>) {
        self.0.check(b, c);
    }
    fn arrives(&self, b: &mut BattleController, c: Call<'_>) -> bool {
        self.0.arrives(b, c)
    }
}

/// TokenRelayAdvancedMovement 2EF4C44, 2EF4D0C, 2EF5094, 2EF512C.
#[derive(Debug)]
pub(crate) struct TokenRelay {
    pub base: Advanced,
    pub token_height: f32,
}
#[derive(Clone, Default)]
struct RelayState {
    flying_to_token: bool,
    token_position: Vec3,
}
impl Moving for TokenRelay {
    fn state(&self, own: &mut States) {
        self.base.state(own);
        own.add(RelayState::default());
    }
    fn reset(&self, b: &mut BattleController, c: Call<'_>) {
        // 2EF4D0C, 2EF5654: capture first alive token position before base.Init.
        let captured = b
            .shot_source(c.me.projectile)
            .filter(|&src| b.is_character(src))
            .and_then(|src| b.token_or_host(src).find(|&tok| b.alive(tok)))
            .map(|tok| {
                let mut pos = b.root_position(tok);
                if let Some(at) = b.root_tile(tok) {
                    pos[2] = b.tile_point(at)[2];
                }
                pos[2] -= self.token_height;
                pos
            });
        *b.shot_part_mut(c.me) = match captured {
            Some(pos) => RelayState {
                flying_to_token: true,
                token_position: pos,
            },
            None => RelayState::default(),
        };
        self.base.reset(b, c);
    }
    fn set_up(
        &self,
        b: &mut BattleController,
        c: Call<'_>,
        start: &Aim,
        target: &Aim,
    ) -> Result<(), ()> {
        self.base.set_up(b, c, start, target)
    }
    fn trace_point(&self, b: &BattleController, c: Call<'_>) -> Option<Vec3> {
        let own = b.shot_part::<RelayState>(c.me);
        if own.flying_to_token && matches!(self.base.way, MoveType::Trace) {
            Some(own.token_position)
        } else {
            c.trace_point(b)
        }
    }
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        self.base.tick(b, c, dt);
    }
    fn check(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.check(b, c);
    }
    fn arrives(&self, b: &mut BattleController, c: Call<'_>) -> bool {
        let own = b.shot_part::<RelayState>(c.me);
        if own.flying_to_token && matches!(self.base.way, MoveType::Trace) {
            if near(c.own(b).target, c.position(b)) {
                let pos = own.token_position;
                c.place(b, pos);
                b.shot_part_mut::<RelayState>(c.me).flying_to_token = false;
            }
            return false;
        }
        self.base.arrives(b, c)
    }
    fn arrive(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.arrive(b, c);
    }
    fn stopped(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.stopped(b, c);
    }
}

/// Thorn2S2AdvancedMovement: once it is there, it drifts on for a while, away from its source.
#[derive(Debug)]
pub(crate) struct Thorn2S2 {
    pub base: Advanced,
    pub speed: f32,
}
#[derive(Clone, Default)]
struct Drift {
    speed: Fp,
    time: Fp,
    /// m_cachedOwnerPos.
    source: Vec3,
    direction: Vec3,
    /// m_moveTimer, while it is valid.
    left: Option<Fp>,
}
impl Moving for Thorn2S2 {
    fn state(&self, own: &mut States) {
        self.base.state(own);
        own.add(Drift::default());
    }
    fn reset(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.reset(b, c);
    }
    fn set_up(
        &self,
        b: &mut BattleController,
        c: Call<'_>,
        start: &Aim,
        target: &Aim,
    ) -> Result<(), ()> {
        self.base.set_up(b, c, start, target)
    }
    /// The end of Init 2EF3B90, behind that of the base.
    fn ready(&self, b: &mut BattleController, c: Call<'_>) {
        let speed = Fp::from_float(c.number(b, "projectile_move_speed", self.speed));
        let time = Fp::from_float(c.number(b, "remaining_time", 0.));
        // 2EF3D88: the tile below the source, not the source itself.
        let tile = b
            .shot_source(c.me.projectile)
            .and_then(|id| b.root_tile(id));
        let source = tile.map_or(c.position(b), |tile| b.tile_point(tile));
        let own = b.shot_part_mut::<Drift>(c.me);
        (own.speed, own.time, own.source) = (speed, time, source);
    }
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        self.base.tick(b, c, dt);
        // 2EF4088: the time runs before it is there as well.
        let own = b.shot_part_mut::<Drift>(c.me);
        let Some(left) = own.left.map(|left| left - dt) else {
            return;
        };
        own.left = Some(left).filter(|left| *left > Fp::from(0));
        if own.left.is_none() {
            return;
        }
        let (direction, speed) = (own.direction, own.speed.as_float());
        if b.shot(c.me.projectile).reached {
            let mut at = c.position(b);
            for (at, way) in at.iter_mut().zip(direction) {
                *at += way * dt.as_float() * speed;
            }
            c.place(b, at);
            let at = c.position(b);
            c.own_mut(b).target = at;
        }
    }
    fn commit(&self, b: &mut BattleController, c: Call<'_>, next: Vec3) -> bool {
        self.base.commit(b, c, next)
    }
    fn check(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.check(b, c);
    }
    fn arrives(&self, b: &mut BattleController, c: Call<'_>) -> bool {
        self.base.arrives(b, c)
    }
    /// 2EF3DC4.
    fn arrive(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.arrive(b, c);
        let motion = c.own(b);
        let from = if matches!(self.base.way, MoveType::Line | MoveType::Distance) {
            motion.origin
        } else {
            b.shot_part::<Drift>(c.me).source
        };
        let mut direction = normalized(difference(motion.target, from)).0;
        direction[2] = 0.;
        let own = b.shot_part_mut::<Drift>(c.me);
        own.direction = direction;
        own.left = Some(own.time).filter(|time| time.above(Fp::from(0)));
    }
    /// 2EF4008.
    fn stopped(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.stopped(b, c);
        b.shot_part_mut::<Drift>(c.me).left = None;
    }
}

/// ParacurveMovement (cs 762474).
#[derive(Clone, Debug)]
pub(crate) struct Paracurve {
    pub speed: f32,
    pub raise: f32,
    /// `_noRaiseHeightThreshold`: up to this distance it stays flat.
    pub threshold: f32,
    pub delay: Option<f32>,
    pub once: bool,
    pub comes_back: bool,
    pub back_scale: f32,
    pub inverse: bool,
    pub random_inverse: bool,
    pub random_raise: Option<(f32, f32)>,
}
#[derive(Clone, Default)]
struct Curve {
    speed: f32,
    gravity: f32,
    velocity: f32,
    top: bool,
    inverse: bool,
    after: f32,
    waited: bool,
    back: bool,
}
impl Paracurve {
    fn own(b: &mut BattleController, me: PartRef) -> &mut Curve {
        b.shot_part_mut(me)
    }
    // 2EEDFB0 / 2EDAE24: the height of a place is its z, turned round.
    fn gravity(t: f32, raise: f32, oz: f32, tz: f32) -> f32 {
        if t < 0.05 {
            return 0.;
        }
        let drop = (raise - oz + tz).max(0.);
        2. * (raise + drop + 2. * (raise * drop).sqrt()) / (t * t)
    }
    /// 2EEEF04 / 2EDB02C. Only the ordinary curve retimes its descent each step.
    fn next(b: &mut BattleController, c: Call<'_>, dt: f32, resets: bool) -> Option<Vec3> {
        let bounce = c.top.bounces();
        let end = c.top.trace_point(b, c)?;
        c.own_mut(b).target = end;
        let [px, py, pz] = c.position(b);
        let own = b.shot_part_mut::<Curve>(c.me);
        let far = |x: f32, y: f32| {
            let (dx, dy) = (end[0] - x, end[1] - y);
            (dx * dx + dy * dy).sqrt()
        };
        let long = far(px, py);
        let step = |end: f32, at: f32| {
            if long <= dt * own.speed {
                end
            } else if long > EPS {
                at + ((end - at) / long * dt) * own.speed
            } else {
                at
            }
        };
        let (x, y) = (step(end[0], px), step(end[1], py));
        own.top |= if own.inverse {
            own.velocity >= 0.
        } else {
            own.velocity <= 0.
        };
        let dz = own.velocity * dt;
        // 2EDB284 compares signed distances, unlike 2EEEF04.
        let clamp = if bounce {
            end[2] - pz <= dz
        } else {
            (end[2] - pz).abs() <= dz.abs()
        };
        let z = if own.top && clamp { end[2] } else { pz - dz };
        if own.top && !bounce {
            let t = (far(x, y) / own.speed).max(0.01);
            own.gravity = 2. * (end[2] - z + t * own.velocity) / (t * t);
        }
        let before = c.own(b).direction;
        let way = [x - px, y - py, z - pz];
        // MapUtil.IsAlmostZero 0.01.
        let mut to = if length(way) <= 0.01 {
            [0.; 3]
        } else {
            normalized(way).0
        };
        if !resets {
            to = smooth(before, to, Fp::from_float(dt), false);
        }
        c.own_mut(b).direction = to;
        Some([x, y, z])
    }
    /// The step of a curve to `target` before anybody rounds it.
    #[cfg(test)]
    pub fn step_to(b: &mut BattleController, me: PartRef, target: Vec3, flight: &Flight) -> Vec3 {
        let own = b.shot_part_mut::<Motion>(me);
        (own.mount, own.target) = (None, target);
        // It reads nothing of the prefab.
        let kind = Self {
            speed: 0.,
            raise: 0.,
            threshold: 0.,
            delay: None,
            once: false,
            comes_back: false,
            back_scale: 0.,
            inverse: false,
            random_inverse: false,
            random_raise: None,
        };
        let c = Call {
            top: &kind,
            flight,
            me,
        };
        Self::next(b, c, b.delta_play_time(), false).unwrap()
    }
    /// 2EEF47C, before the virtual DoCheckReached.
    fn advance(b: &mut BattleController, c: Call<'_>, dt: Fp) -> bool {
        if c.own(b).reached {
            return false;
        }
        let step = dt.as_float();
        let Some(next) = Self::next(b, c, step, false) else {
            return false;
        };
        c.place(b, next);
        let own = Self::own(b, c.me);
        own.velocity -= step * own.gravity;
        c.turn(b);
        true
    }
    /// 2EEF5CC, in a slot of its own.
    fn check(&self, b: &mut BattleController, c: Call<'_>, top: impl Moving + Clone) {
        if !c.reaches(b) {
            return;
        }
        let after = b.shot_part::<Curve>(c.me).after;
        if after <= EPS {
            c.stop(b);
            return;
        }
        b.ensure_life(c.me.projectile, Fp::from_float(after), true);
        if self.once && std::mem::replace(&mut Self::own(b, c.me).waited, true) {
            return;
        }
        let (me, kind, flight) = (c.me, self.clone(), c.flight.clone());
        b.shot_after(me.projectile, after, move |b, _| {
            let (top, flight): (&dyn Moving, _) = (&top, &flight);
            let c = Call { top, flight, me };
            if kind.comes_back && !b.shot_part::<Curve>(me).back {
                kind.go_back(b, c);
            } else {
                c.stop(b);
            }
        });
    }
    /// Comeback 2EEF830.
    fn go_back(&self, b: &mut BattleController, c: Call<'_>) {
        let own = c.own(b);
        let Ok(home) = b.aim_point(&own.start.unwrap_or(Aim::None)) else {
            return;
        };
        let known = home.is_some();
        let home = home.unwrap_or(own.origin);
        Self::own(b, c.me).back = true;
        match b.shot_source(c.me.projectile) {
            Some(source) => {
                let mount = b.hit_mount(source);
                c.own_mut(b).mount = Some(mount);
            }
            None => c.stop(b),
        }
        let here = c.position(b);
        let scale = c.number(b, "speed_scale", self.back_scale);
        Self::own(b, c.me).speed *= scale;
        let target = match c.own(b).mount {
            Some(mount) if known => mount,
            _ => Aim::Fixed(home),
        };
        if c.top.set_up(b, c, &Aim::Fixed(here), &target).is_err() {
            return;
        }
        c.top.tick(b, c, Fp::from(0));
        let life = b.shot(c.me.projectile).life;
        b.ensure_life(c.me.projectile, life, true);
    }
}
impl Moving for Paracurve {
    fn state(&self, own: &mut States) {
        own.add(Curve::default());
    }
    fn reset(&self, b: &mut BattleController, c: Call<'_>) {
        let own = Self::own(b, c.me);
        (own.back, own.speed) = (false, self.speed);
    }
    /// 2EEDAC4, with the places as they are before they are rounded.
    fn set_up(
        &self,
        b: &mut BattleController,
        c: Call<'_>,
        start: &Aim,
        target: &Aim,
    ) -> Result<(), ()> {
        c.set_up(b, start, target)?;
        let inverse = match self.random_inverse {
            true => b.dice(0.5),
            false => self.inverse,
        };
        let own = c.own(b);
        let ([ox, oy, oz], [tx, ty, tz]) = (own.origin, own.target);
        let (dx, dy) = (tx - ox, ty - oy);
        let distance = (dx * dx + dy * dy).sqrt();
        c.own_mut(b).direction = normalized([dx, dy, tz - oz]).0;
        let raise = match self.random_raise {
            Some((least, most)) => b.random_imp().range_float(least, most),
            None => self.raise,
        };
        let raise = if distance > self.threshold + EPS {
            raise
        } else {
            0.
        };
        let after = self
            .delay
            .map_or(0., |delay| c.number(b, "projectile_delay_time", delay));
        let own = Self::own(b, c.me);
        let t = distance / own.speed;
        let gravity = Self::gravity(t, raise, oz, tz);
        let velocity = (2. * raise * gravity).sqrt();
        (own.gravity, own.velocity) = if inverse {
            (-gravity, velocity - t * gravity)
        } else {
            (gravity, velocity)
        };
        (own.inverse, own.top) = (inverse, false);
        (own.after, own.waited) = (after, false);
        Ok(())
    }
    /// 2EEEE84: it only looks where it will fly.
    fn pose(&self, b: &mut BattleController, c: Call<'_>) {
        Self::next(b, c, 0.033, true);
        c.turn(b);
    }
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        if Self::advance(b, c, dt) {
            self.check(b, c, self.clone());
        }
    }
    /// 2EEFCD8: only in the plane.
    fn arrives(&self, b: &mut BattleController, c: Call<'_>) -> bool {
        let arrived = near_flat(c.own(b).target, c.position(b));
        if arrived {
            c.top.arrive(b, c);
        }
        arrived
    }
}

/// AttachToTarget (cs 218441).
#[derive(Clone, Debug)]
pub(crate) struct AttachTo {
    pub keeps: bool,
    pub mount: Option<MountKind>,
    pub flat_mount: bool,
    pub checks: bool,
    pub delay: Option<(f32, f32)>,
    pub once: bool,
    pub delay_to_start: f32,
    pub at_once: bool,
    pub ends_with_target: bool,
    pub ends_when_gone: bool,
    pub follows: bool,
    pub looks_from_source: bool,
}
#[derive(Clone, Default)]
struct Attached {
    mount: Option<Aim>,
    after: Fp,
    wait: f32,
    waited: bool,
    heard: Option<(ObjectPtr, Listener)>,
}
impl AttachTo {
    fn own(b: &mut BattleController, me: PartRef) -> &mut Attached {
        b.shot_part_mut(me)
    }
    fn mount_place(&self, b: &BattleController, me: PartRef) -> Result<Option<Vec3>, ()> {
        let mount = b.shot_part::<Attached>(me).mount.unwrap_or(Aim::None);
        Ok(b.aim_point(&mount)?
            .map(|[x, y, z]| [x, y, if self.flat_mount { 0. } else { z }]))
    }
    /// _KeepUpdateRotation 2ED80A0.
    fn look(&self, b: &mut BattleController, c: Call<'_>) {
        let source = b
            .shot_source(c.me.projectile)
            .filter(|_| self.looks_from_source);
        if let Some(source) = source {
            let from = b.root_position(source);
            c.own_mut(b).direction = normalized(difference(c.position(b), from)).0;
        }
    }
}
impl Moving for AttachTo {
    fn state(&self, own: &mut States) {
        own.add(Attached::default());
    }
    /// 2ED7974 of cs 218500.
    fn adjustable(&self) -> bool {
        false
    }
    /// 2ED8244.
    fn set_up(
        &self,
        b: &mut BattleController,
        c: Call<'_>,
        start: &Aim,
        target: &Aim,
    ) -> Result<(), ()> {
        let at = c.set_up(b, start, target)?;
        let traced = c.target(b);
        let mount = self.mount.zip(traced);
        let mount = mount.map(|(kind, target)| b.aim_at(target, kind));
        let after = self.delay.map_or(Fp::from(0), |(delay, more)| {
            let delay = Fp::from_float(c.number(b, "projectile_delay_time", delay));
            delay + Fp::from_float(more)
        });
        *Self::own(b, c.me) = Attached {
            mount,
            after,
            wait: self.delay_to_start,
            ..Attached::default()
        };
        if let Some(at) = self.mount_place(b, c.me)?.or(at) {
            c.place(b, at);
        }
        self.look(b, c);
        if let Some(target) = traced.filter(|_| self.ends_when_gone) {
            let own = ObjectPtr::new(b, c.me.projectile);
            // _OnBeforeAppearOrDisappear 2ED86DC: before it disappears.
            let listener: Listener = Arc::new(move |b, (_, arg)| {
                let flies = |b: &BattleController, id| b.borned(id) && !b.shot(id).stopped;
                let id = own.lock(b).filter(|&id| flies(b, id));
                if let (Some(id), Arg::On(true)) = (id, arg) {
                    b.stop_shot(id);
                }
            });
            let events = &mut b.unit_mut(target).events;
            events.listen(UnitEvent::BeforeAppearOrDisappear, false, &listener);
            let target = ObjectPtr::new(b, target);
            Self::own(b, c.me).heard = Some((target, listener));
        }
        Ok(())
    }
    /// 2ED79D8.
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        let reached = c.own(b).reached;
        let own = Self::own(b, c.me);
        if own.wait > EPS {
            if !reached {
                own.wait -= dt.as_float();
            }
            return;
        }
        c.turn(b);
        if self.keeps {
            let traced = c.target(b).map(|target| b.root_position(target));
            let Ok(mount) = self.mount_place(b, c.me) else {
                return;
            };
            if let Some(at) = mount.or(traced) {
                c.place(b, at);
            }
            self.look(b, c);
        }
        let id = c.me.projectile;
        if self.checks && c.reaches(b) {
            let after = b.shot_part::<Attached>(c.me).after;
            if after.above(Fp::from(0)) {
                b.ensure_life(id, after, false);
                let waited = std::mem::replace(&mut Self::own(b, c.me).waited, true);
                if !(self.once && waited) {
                    b.shot_after(id, after.as_float(), |b, id| b.stop_shot(id));
                }
            }
        }
        let target = c.target(b);
        if self.ends_with_target && !target.is_some_and(|target| b.alive(target)) {
            c.stop(b);
        }
        let gone = |b: &BattleController, id: InstanceId| b.unit(id).disappeared;
        let known = b.borned(id) && b.instance_uid(id) != 0;
        if self.ends_when_gone && known && target.is_some_and(|target| gone(b, target)) {
            c.stop(b);
        }
        if let Some(target) = target.filter(|&id| self.follows && b.alive(id) && !gone(b, id)) {
            let [x, y, _] = b.root_position(target);
            c.place(b, [x, y, 0.]);
        }
    }
    /// 2ED87E8.
    fn arrives(&self, b: &mut BattleController, c: Call<'_>) -> bool {
        if self.at_once {
            c.top.arrive(b, c);
            return true;
        }
        c.arrives(b)
    }
    fn stopped(&self, b: &mut BattleController, c: Call<'_>) {
        c.stopped(b);
        if let Some((target, listener)) = Self::own(b, c.me).heard.take() {
            if let Some(target) = target.lock(b) {
                let events = &mut b.unit_mut(target).events;
                events.forget(UnitEvent::BeforeAppearOrDisappear, &listener);
            }
        }
    }
}

/// _UpdateLogicPose 2EDA408 fades the spawn offset monotonically with the distance flown.
impl<K: Moving> Movement<K> {
    fn sync(&self, b: &mut BattleController, me: PartRef, logic: InstanceId) {
        let diff = |a: Vec3, b: Vec3| std::array::from_fn(|i| a[i] - b[i]);
        let at = b.shot(logic).position;
        let reached = b.shot(logic).reached;
        let index = b.shot(logic).movement.unwrap();
        let motion = b.shot_part::<Motion>(PartRef {
            projectile: logic,
            index,
        });
        let direction = motion.direction;
        let left = normalized(diff(motion.target, at)).1;
        let state = b.shot_part_mut::<Bounce>(me);
        state.travelled += normalized(diff(state.last, at)).1;
        state.last = at;
        let total = state.travelled + left;
        if reached || total <= EPS {
            state.weight = 1.;
        } else {
            state.weight = state.weight.max(state.travelled / total);
        }
        let w = state.weight;
        let pos = std::array::from_fn(|i| at[i] + state.offset[i] * (1. - w));
        let (step, len) = normalized(diff(pos, b.shot(me.projectile).position));
        let own = b.shot_part_mut::<Motion>(me);
        if len > EPS {
            own.direction = step;
        }
        let (heading, len) = normalized(direction);
        if len > EPS {
            let (facing, len) = normalized(std::array::from_fn(|i| {
                own.direction[i] + w * (heading[i] - own.direction[i])
            }));
            if len > EPS {
                own.direction = facing;
            }
        }
        let call = self.call(me);
        call.place(b, pos);
        call.turn(b);
    }
}

/// BouncedAdvancedMovement (cs 287161).
#[derive(Clone, Debug)]
pub(crate) struct Bounced {
    pub follow: bool,
    pub base: Advanced,
    pub later_speed: f32,
    pub delay: f32,
}
#[derive(Clone, Default)]
struct Bounce {
    last: Vec3,
    offset: Vec3,
    weight: f32,
    travelled: f32,
    /// m_firstReachFlag, m_checkReachInNextTick.
    first: bool,
    waits: bool,
    origin_speed: f32,
    delay: f32,
    returns: bool,
}

pub(super) fn returns_after_bounce(b: &BattleController, id: InstanceId) -> bool {
    let shot = b.shot(id);
    shot.movement
        .and_then(|i| shot.parts[i].own.find::<Bounce>())
        .is_some_and(|own| own.returns)
}
impl Moving for Bounced {
    fn follows_logic(&self) -> bool {
        self.follow
    }
    fn state(&self, own: &mut States) {
        self.base.state(own);
        own.add(Bounce::default());
    }
    fn reset(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.reset(b, c);
    }
    /// 2ED9CC4.
    fn set_up(
        &self,
        b: &mut BattleController,
        c: Call<'_>,
        start: &Aim,
        target: &Aim,
    ) -> Result<(), ()> {
        if !b.shot_part::<Moved>(c.me).back {
            if b.shot_part::<Bounce>(c.me).first {
                b.shot_part_mut::<Moved>(c.me).speed = self.later_speed;
            } else {
                b.shot_part_mut::<Bounce>(c.me).origin_speed = b.shot_part::<Moved>(c.me).speed;
            }
        }
        self.base.set_up(b, c, start, target)?;
        let delay = c.number(b, "delay", self.delay);
        b.shot_part_mut::<Bounce>(c.me).delay = delay;
        Ok(())
    }
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        self.base.tick(b, c, dt);
        b.shot_part_mut::<Bounce>(c.me).waits = false;
    }
    /// 2ED9BF0: it asks whether it is there, and does not stop.
    fn check(&self, b: &mut BattleController, c: Call<'_>) {
        if !b.shot_part::<Bounce>(c.me).waits {
            c.reaches(b);
        }
    }
    fn arrives(&self, b: &mut BattleController, c: Call<'_>) -> bool {
        self.base.arrives(b, c)
    }
    /// 2ED96D8: every bounce is an arrival, of which the parts hear each time.
    fn arrive(&self, b: &mut BattleController, c: Call<'_>) {
        if c.target(b).is_some() || c.flight.reset_without_target {
            let Some(at) = c.trace_point(b) else { return };
            c.place(b, at);
        }
        b.deal_reached(c.me.projectile);
    }
    fn stopped(&self, b: &mut BattleController, c: Call<'_>) {
        b.shot_part_mut::<Bounce>(c.me).first = false;
        c.stopped(b);
    }
    fn bounces(&self) -> bool {
        true
    }
}

#[test]
fn r3_w3_aigis_spread_at_zero_ratio_rotates_about_negative_z() {
    let [x, y, _] = turned([0.8, 0.6, 0.], Fp::from(-40));
    assert_eq!((x.to_bits(), y.to_bits()), (0x3e689d6a, 0x3f794eae));
}

#[test]
fn advanced_arrival_delays_only_a_still_active_projectile() {
    use crate::engine::{
        FIXED_DELTA_TIME_FP, edited_neighbours,
        projectile::{Launch, Origin},
    };
    use crate::stage::prefab::shipped::Shipped;

    let shipped = Shipped::open();
    let (b, owner, target) = edited_neighbours(|_| {});
    let attack = b.unit(owner).modes[b.unit(owner).mode]
        .attack
        .clone()
        .unwrap();
    for (key, delay) in [
        ("projectile_chr_kroos2_s1", 0.),
        ("projectile_chr_kroos2", 0.3),
    ] {
        let data = shipped.projectile(key).unwrap();
        for alive in [false, true] {
            let mut b = b.clone();
            let [x, y, z] = b.root_position(target);
            let id = b
                .launch(Launch {
                    data: &data,
                    from: Origin::Ability(attack.clone()),
                    start: Aim::Fixed([x - 0.5, y, z]),
                    target: Aim::Unit(ObjectPtr::new(&b, target)),
                })
                .unwrap();
            if !alive {
                b.unit_mut(target).hp = Fp::from(0);
            }
            b.common_tick_shot(id, FIXED_DELTA_TIME_FP);
            let shot = b.shot(id);
            assert!(shot.reached);
            assert_eq!(shot.count, i32::from(alive));
            let waits = !alive && delay > 0.;
            assert_eq!(b.instance_uid(id) != 0, waits);
            if waits {
                assert_eq!(shot.time, shot.life - Fp::from_float(delay));
                assert!(shot.trace.is_none());
            } else {
                assert_eq!(shot.time, FIXED_DELTA_TIME_FP, "{key}, alive={alive}");
            }
        }
    }
}
