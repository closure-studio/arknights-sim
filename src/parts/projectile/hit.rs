//! HitBehaviour (cs 578408) and two of its classes: whom the colliders of a projectile meet, or have around them
//! when it arrives or stops.
use crate::engine::projectile::{ProjectilePart, Scaling, Touch};
use crate::engine::{
    BattleController, Blackboard, Fp, InstanceId, OptionsData, PeriodicTicker, RangeData,
    RangeOptions, RangeRef, Shape, TargetOptions,
};
use crate::entity::{Aim, PartRef, States};
use crate::stage::map::MotionMode;
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

mod cooldown;
pub(super) use cooldown::Cooldown;

/// The fields of HitBehaviour. `_goThroughWall` is read as set: every shipped one is.
#[derive(Clone, Debug)]
pub(crate) struct Hit {
    pub options: Arc<OptionsData>,
    pub around: Around,
    pub on_reach: bool,
    pub on_stop: bool,
    pub own_purpose: bool,
    pub ignores_scale: bool,
    pub merges_motion: bool,
    /// `_canFlyThroughTheDeathArea`.
    pub passes_border: bool,
    pub takes_camouflaged: bool,
    pub only_trace: bool,
    pub except_trace: bool,
    pub except_source: bool,
    pub except_fliers: bool,
    pub only_marks: bool,
    pub ignores_leaving: bool,
    pub checks_range: bool,
}
#[derive(Clone, Default)]
struct Hitting {
    range: Option<RangeRef>,
    options: Option<TargetOptions>,
    /// currentFoundTargetNum.
    found: usize,
}
impl Hit {
    fn options(b: &BattleController, me: PartRef) -> TargetOptions {
        let own = &b.shot_part::<Hitting>(me).options;
        own.clone().expect("Init has bound it")
    }
    fn found(b: &BattleController, me: PartRef) -> usize {
        b.shot_part::<Hitting>(me).found
    }
    /// 2EAAE0C.
    fn init(&self, b: &mut BattleController, me: PartRef) {
        let shot = b.shot(me.projectile);
        let mut data = OptionsData::clone(&self.options);
        if !self.own_purpose {
            let ability = shot.ability.as_ref().and_then(|own| own.lock(b));
            data.purpose = ability.map_or(0, |a| b.ability(a).purpose);
        }
        if let Some(target) = b.shot_target(me.projectile).filter(|_| self.merges_motion) {
            match b.on_ground(target) {
                true => data.motion.0 = true,
                false => data.motion.1 = true,
            }
        }
        let options = b.shot_options(me.projectile, Arc::new(data));
        let range = b.shot_part::<Hitting>(me).range.clone();
        let range = self.around.reset(b, me, range, self.ignores_scale);
        *b.shot_part_mut(me) = Hitting {
            range,
            options: Some(options),
            found: 0,
        };
        if self.only_marks || !self.on_reach && !self.on_stop {
            b.watch_part(me, b.shot_part::<Hitting>(me).range.clone());
        }
    }
    /// 2EABCD0.
    pub(super) fn deal(&self, b: &mut BattleController, me: PartRef, target: InstanceId) {
        let id = me.projectile;
        let trace = b.shot_target(id) == Some(target);
        let flies = || b.is_character(target) && b.block_mode(target) == MotionMode::Fly;
        let refuses = !self.takes_camouflaged && b.is_camouflaged(target)
            || self.except_source && b.shot_source(id) == Some(target)
            || self.only_trace && !trace
            || self.except_fliers && flies()
            || self.except_trace && trace;
        if refuses {
            return;
        }
        if self.checks_range {
            let (x, y) = b.shot(id).source_at;
            let from = crate::stage::GridPosition::from_vector_position(x, y);
            if !b.in_hit_range(target, b.shot_source(id), from) {
                return;
            }
        }
        b.hit_with(id, target, false);
    }
}

/// What a class of HitBehaviour does otherwise.
pub(crate) trait Dealing:
    Debug + Send + Sync + UnwindSafe + RefUnwindSafe + 'static
{
    fn state(&self, _: &mut States) {}
    fn init(&self, _: &mut BattleController, _: PartRef) {}
    fn tick(&self, _: &mut BattleController, _: &Hit, _: PartRef) {}
    /// Whether it asks for those who stay too.
    fn stays(&self) -> bool {
        false
    }
    fn deal(&self, b: &mut BattleController, hit: &Hit, me: PartRef, target: InstanceId) {
        hit.deal(b, me, target);
    }
}
/// HitBehaviour itself.
#[derive(Debug)]
pub(crate) struct Plain;
impl Dealing for Plain {}

#[derive(Debug)]
pub(crate) struct Hits<K> {
    pub hit: Hit,
    pub kind: K,
}
impl<K: Dealing> Hits<K> {
    /// 2EAB344 and 2EAB7F4: those around it at once.
    fn hit_around(&self, b: &mut BattleController, me: PartRef) {
        let (options, shapes) = (Hit::options(b, me), self.colliders(b, me));
        let found = b.find_around(me.projectile, &shapes, &options);
        b.shot_part_mut::<Hitting>(me).found = found.len();
        b.shot_selects(me.projectile, found.len());
        for target in found {
            self.kind.deal(b, &self.hit, me, target);
        }
    }
    fn enter(&self, b: &mut BattleController, me: PartRef, target: InstanceId) {
        if !b.alive(target) || !Hit::options(b, me).verify_any_side(b, target) {
            return;
        }
        if self.hit.only_marks {
            b.reach(me.projectile);
        } else {
            self.kind.deal(b, &self.hit, me, target);
        }
    }
}
impl<K: Dealing> ProjectilePart for Hits<K> {
    fn init_state(&self, own: &mut States) {
        own.add(Hitting::default());
        self.kind.state(own);
    }
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, _: &Aim) {
        self.hit.init(b, me);
        self.kind.init(b, me);
    }
    fn tick(&self, b: &mut BattleController, me: PartRef, _: Fp) {
        self.kind.tick(b, &self.hit, me);
    }
    fn reached(&self, b: &mut BattleController, me: PartRef) {
        if self.hit.on_reach {
            self.hit_around(b, me);
        }
    }
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        if self.hit.on_stop && !b.shot(me.projectile).eliminated {
            self.hit_around(b, me);
        }
    }
    fn colliders(&self, b: &BattleController, me: PartRef) -> Vec<Shape> {
        self.hit
            .around
            .shapes(b, b.shot_part::<Hitting>(me).range.as_ref())
    }
    /// 2EAC564, 2EAC870, 2EAF588.
    fn touch(&self, b: &mut BattleController, me: PartRef, what: Touch) {
        let quiet = self.hit.on_reach || self.hit.on_stop;
        let (id, weight) = match what {
            Touch::Border => {
                if !self.hit.passes_border {
                    b.stop_at_border(me);
                }
                return;
            }
            Touch::Enter(id) => (id, 1000),
            Touch::Exit(id) if !quiet => (id, 2000),
            Touch::Stay(id) if self.kind.stays() => (id, 0),
            Touch::Exit(_) | Touch::Stay(_) => return,
        };
        if b.unit(id).in_layer_mask(Hit::options(b, me).side_mask) {
            b.queue_touch(me, what, id, weight);
        }
    }
    /// 2EAC150, 2EAC3CC, 2EAF394.
    fn touched(&self, b: &mut BattleController, me: PartRef, what: Touch) {
        match what {
            Touch::Enter(id) | Touch::Stay(id) => self.enter(b, me, id),
            Touch::Exit(id) if !self.hit.ignores_leaving => b.hit_target_left(me.projectile, id),
            Touch::Exit(_) | Touch::Border => {}
        }
    }
}

/// ScaleableHitBehaviour (cs 994135): another scale of the hit for each target.
#[derive(Debug)]
pub(crate) struct Scaled {
    /// `_applyExtraAtkScale` with `_atkScale` and `_atkScaleKey`, and whether each hit reads it anew.
    pub extra: Option<(f32, String, bool)>,
    /// `_checkValidViaBBKey`.
    pub valid_key: Option<String>,
    /// The entries for the target that it flies to, and for everyone else.
    pub trace: Option<String>,
    pub others: Option<String>,
    /// `_compareTargetNumType` as whether it holds for less, equal and greater, and the entry.
    pub number: Option<([bool; 3], String)>,
}
#[derive(Clone, Default)]
struct Scales {
    extra: f32,
    trace: f32,
    others: f32,
    number: (i32, f32),
    valid: bool,
}
fn read(board: &Blackboard, key: Option<&String>) -> f32 {
    key.and_then(|key| board.number(key)).unwrap_or(1.)
}
impl Dealing for Scaled {
    fn state(&self, own: &mut States) {
        own.add(Scales::default());
    }
    /// 2EBB3E8.
    fn init(&self, b: &mut BattleController, me: PartRef) {
        let board = b.board(Some(&b.shot(me.projectile).payload.board));
        let extra = self.extra.as_ref();
        let extra = extra.map_or(1., |(own, key, _)| board.number(key).unwrap_or(*own));
        let valid = self.valid_key.as_ref();
        let valid = valid.is_none_or(|key| board.truth(key).unwrap_or(false));
        *b.shot_part_mut(me) = Scales {
            extra,
            trace: read(board, self.trace.as_ref()),
            others: read(board, self.others.as_ref()),
            number: (
                board.int("cnt").unwrap_or(0),
                read(board, self.number.as_ref().map(|(_, key)| key)),
            ),
            valid,
        };
    }
    /// 2EBB688, 2EBB73C.
    fn deal(&self, b: &mut BattleController, hit: &Hit, me: PartRef, target: InstanceId) {
        let mut own = b.shot_part::<Scales>(me).clone();
        if !own.valid {
            return;
        }
        let mut scale = Fp::from(1);
        let mut merge =
            |by: f32| scale = crate::parts::ability::hit::merge_scale(scale, Fp::from_float(by));
        let trace = b.shot_target(me.projectile) == Some(target);
        if self.trace.is_some() && trace {
            merge(own.trace);
        }
        if self.others.is_some() && !trace {
            merge(own.others);
        }
        if let Some((absent, key, again)) = &self.extra {
            if *again {
                let board = b.board(Some(&b.shot(me.projectile).payload.board));
                own.extra = board.number(key).unwrap_or(*absent);
            }
            merge(own.extra);
        }
        if let Some((holds, _)) = self.number {
            let found = Hit::found(b, me) as i32;
            if holds[(found.cmp(&own.number.0) as i8 + 1) as usize] {
                merge(own.number.1);
            }
        }
        b.scale_damage(me.projectile, scale, Scaling::default());
        hit.deal(b, me, target);
    }
}

/// LaserHitBehaviour: 2EAD238. It and any sibling HitBehaviour listen to the same box.
#[derive(Debug)]
pub(super) struct Laser {
    pub base: Hits<Plain>,
    pub width: f32,
    pub start: bool,
    pub refresh: bool,
}

impl Laser {
    // 2EAD554: losing the source leaves even the previous size in place.
    fn resize(&self, b: &mut BattleController, me: PartRef) {
        let id = me.projectile;
        let Some(source) = b.shot_source(id) else {
            return;
        };
        let [x, y, z] = b.root_position(source);
        if self.refresh {
            b.shot_mut(id).start_at = (x, y);
        }
        let length = if self.start {
            let shot = b.shot(id);
            let dx = shot.position[0] - shot.start_at.0;
            let dy = shot.position[1] - shot.start_at.1;
            (dx * dx + dy * dy).sqrt()
        } else {
            let (ax, ay) = b.stage().map.anchor();
            let [u, v, w] = b.shot_world_position(id);
            let (dx, dy, dz) = (u - (x + ax), v - (y + ay), w - z);
            (dx * dx + dy * dy + dz * dz).sqrt()
        };
        b.set_shot_box(me, (0., -0.5 * length), (self.width, length), true);
    }
}

impl ProjectilePart for Laser {
    fn base(&self) -> Option<&dyn ProjectilePart> {
        Some(&self.base)
    }
    fn init(&self, b: &mut BattleController, me: PartRef, start: &Aim, target: &Aim) {
        self.base.init(b, me, start, target);
        b.set_shot_box(me, (0., 0.), (self.width, 0.), false);
    }
    // 2EAD910: resize once on reach (periodic interval > 0 is refused at load time).
    fn reached(&self, b: &mut BattleController, me: PartRef) {
        self.resize(b, me);
    }
}

/// MultiHitBehaviour (cs 689541) also hits those who stay.
#[derive(Debug)]
pub(crate) struct Multi {
    /// `_hitAfterReached`.
    pub once_reached: bool,
    /// Same-object query shapes, or the live range loaded on that object.
    pub wake: Option<Vec<Shape>>,
}
impl Dealing for Multi {
    fn state(&self, own: &mut States) {
        own.add(PeriodicTicker::waiting(10)); // 2EAF8C8
    }
    fn init(&self, b: &mut BattleController, me: PartRef) {
        b.shot_part_mut::<PeriodicTicker>(me).restart();
    }
    /// 2EAF27C–2A4, 2EAF37C: this query wakes targets without counting or hitting them.
    fn tick(&self, b: &mut BattleController, hit: &Hit, me: PartRef) {
        if !b.shot_part_mut::<PeriodicTicker>(me).due() {
            return;
        }
        let live;
        let custom = b.shot_box(me).map(<[_]>::to_vec);
        let shapes = match custom.as_deref().or(self.wake.as_deref()) {
            Some(own) => own,
            None => {
                live = hit
                    .around
                    .shapes(b, b.shot_part::<Hitting>(me).range.as_ref());
                &live
            }
        };
        for target in b.find_around(me.projectile, shapes, &Hit::options(b, me)) {
            b.wake_sleeping_root(target);
        }
    }
    fn stays(&self) -> bool {
        true
    }
    fn deal(&self, b: &mut BattleController, hit: &Hit, me: PartRef, target: InstanceId) {
        if !self.once_reached || b.shot(me.projectile).reached {
            hit.deal(b, me, target);
        }
    }
}

/// `_rangeToLoad`, or without one the colliders of the part.
#[derive(Clone, Debug)]
pub(crate) struct Around {
    pub range: Option<RangeData>,
    pub own: Vec<Shape>,
}
impl Around {
    /// _InitRangeFromProjectile 2E9A060: a range for the size that the board gives, `projectile_range` and
    /// `range_scale`.
    pub(crate) fn reset(
        &self,
        b: &mut BattleController,
        me: PartRef,
        made: Option<RangeRef>,
        ignores_scale: bool,
    ) -> Option<RangeRef> {
        let data: &RangeData = self.range.as_ref()?;
        let board = b.shot(me.projectile).payload.board.clone();
        let board = b.board(Some(&board)).clone();
        let range = b.shot_range(me.projectile, data, made);
        // 2EAB110 and 2E9A1B0: `projectile_range` as a text names the range.
        let options = RangeOptions {
            id: board.text("projectile_range").map(Arc::from),
            radius: size(&board, ignores_scale),
        };
        b.reset_range(&range, &options, &board);
        Some(range)
    }
    pub(crate) fn shapes(&self, b: &BattleController, range: Option<&RangeRef>) -> Vec<Shape> {
        range.map_or_else(|| self.own.clone(), |range| b.range_shapes(range))
    }
}
/// The factor of a collider that a board gives.
pub(crate) fn size(board: &Blackboard, ignores_scale: bool) -> f32 {
    let own = board.number("projectile_range").unwrap_or(1.);
    let scale = board.number("range_scale").filter(|_| !ignores_scale);
    own * scale.unwrap_or(1.)
}
