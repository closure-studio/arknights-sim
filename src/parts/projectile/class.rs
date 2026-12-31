//! Simple, bouncing and linked projectiles.
use crate::engine::projectile::ProjectileClass;
use crate::engine::{
    BattleController, BattleEvent, Flag, Fp, InstanceId, Listener, ObjectPtr, Routine, Step,
};
use crate::entity::States;
use std::sync::Arc;

/// LifeType (cs 642609).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LifeType {
    Immediately,
    Limited,
    Infinity,
}
impl LifeType {
    /// Misc.GetLifeValue.
    fn value<T: Default>(self, own: T, infinity: T) -> T {
        match self {
            Self::Immediately => T::default(),
            Self::Limited => own,
            Self::Infinity => infinity,
        }
    }
}
/// `_lifeTimeType`, `_lifeTime` and `_getLifeTimeFromBB`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Life {
    pub kind: LifeType,
    pub time: f32,
    pub from_board: bool,
}
impl Life {
    /// Consts.LARGE_TIME.
    const LARGE: f32 = 3600.;
    /// 29F0250, 29DACAC.
    fn get(self, b: &BattleController, me: InstanceId) -> Fp {
        Fp::from_float(if self.from_board {
            let board = b.board(Some(&b.shot(me).payload.board));
            board.number("projectile_life_time").unwrap_or(0.)
        } else {
            self.kind.value(self.time, Self::LARGE)
        })
    }
}

#[derive(Debug)]
pub(crate) struct Simple {
    pub life: Life,
    pub hits: (LifeType, i32),
    /// The entry that has the most hits instead, `_maxHitNumBBKey` with `_getMaxHitNumFromBB`.
    pub hits_key: Option<String>,
    /// `_limitedMaxHitNumToSourceBlockedCnt`: as many as the source can block, at least this many.
    pub block_limit: Option<i32>,
    pub stops_at_max: bool,
    pub stops_at_first: bool,
    pub needs_source: bool,
    pub forces_at_end: bool,
    pub forces_on_reach: bool,
    pub reaches_at_end: bool,
}
/// The most that a projectile hits which has no limit of its own.
const MOST_HITS: i32 = 128;
impl ProjectileClass for Simple {
    fn stops_at_max(&self, _: &mut BattleController, _: InstanceId) -> bool {
        self.stops_at_max
    }
    fn stops_at_first(&self, _: &mut BattleController, _: InstanceId) -> bool {
        self.stops_at_first
    }
    fn needs_source(&self, _: &mut BattleController, _: InstanceId) -> bool {
        self.needs_source
    }
    fn forces_at_end(&self, _: &mut BattleController, _: InstanceId) -> bool {
        self.forces_at_end
    }
    fn forces_on_reach(&self, _: &mut BattleController, _: InstanceId) -> bool {
        self.forces_on_reach
    }
    fn reaches_at_end(&self, _: &mut BattleController, _: InstanceId) -> bool {
        self.reaches_at_end
    }
    fn life(&self, b: &mut BattleController, me: InstanceId) -> Fp {
        self.life.get(b, me)
    }
    /// 29F03A0.
    fn limit(&self, b: &mut BattleController, me: InstanceId) -> i32 {
        let (kind, own) = self.hits;
        if let Some(key) = &self.hits_key {
            let board = b.board(Some(&b.shot(me).payload.board));
            return board.int(key).unwrap_or(own);
        }
        let most = kind.value(own, MOST_HITS);
        // LimitMaxNumToBlockCnt 2BF911C.
        match (self.block_limit, b.shot_source(me)) {
            (Some(least), Some(source)) => most.min(b.block_cnt(source).max(least)),
            _ => most,
        }
    }
}

/// 29D7CB4-29D7E94: it hits whom it has hit again and again.
#[derive(Debug)]
pub(crate) struct Bounce(pub Life);
impl ProjectileClass for Bounce {
    fn life(&self, b: &mut BattleController, me: InstanceId) -> Fp {
        self.0.get(b, me)
    }
    fn limit(&self, _: &mut BattleController, _: InstanceId) -> i32 {
        MOST_HITS
    }
    fn has_hit(&self, _: &mut BattleController, _: InstanceId, _: InstanceId) -> bool {
        false
    }
}

/// LinkProjectile (cs 643852). `_splitDamage` with a number of hits is refused where it is read.
#[derive(Debug)]
pub(crate) struct Link {
    pub life: Life,
    pub duration: f32,
    pub times: i32,
    pub silenced: bool,
    pub keeps_hitting: bool,
    pub spares_invincible: bool,
}
#[derive(Clone, Default)]
pub(crate) struct Linked {
    /// m_isAttachedToTarget, m_linkTarget.
    pub attached: bool,
    pub target: Option<ObjectPtr>,
    pub(super) duration: Fp,
    most: i32,
    count: i32,
    pub(super) listener: Option<Listener>,
}
impl Link {
    pub fn own(b: &BattleController, me: InstanceId) -> &Linked {
        b.shot(me).own.get()
    }
    pub fn own_mut(b: &mut BattleController, me: InstanceId) -> &mut Linked {
        b.shot_mut(me).own.get_mut()
    }
    /// OnHitTarget 29D9A54 up to its coroutine: whether that begins.
    pub fn hits(&self, b: &mut BattleController, me: InstanceId, target: InstanceId) -> bool {
        let count = Self::own(b, me).count;
        self.hit(b, me, target);
        let own = Self::own(b, me);
        own.count > count && !own.attached && !b.shot(me).stopped
    }
    /// The first step of DoLink 29DB334.
    pub fn attach(b: &mut BattleController, me: InstanceId, target: InstanceId) {
        let target = ObjectPtr::new(b, target);
        let own = Self::own_mut(b, me);
        (own.attached, own.target) = (true, Some(target));
    }
}
impl ProjectileClass for Link {
    fn init_state(&self, own: &mut States) {
        own.add(Linked::default());
    }
    fn needs_source(&self, _: &mut BattleController, _: InstanceId) -> bool {
        true
    }
    fn forces_on_reach(&self, _: &mut BattleController, _: InstanceId) -> bool {
        true
    }
    fn life(&self, b: &mut BattleController, me: InstanceId) -> Fp {
        self.life.get(b, me)
    }
    fn limit(&self, _: &mut BattleController, _: InstanceId) -> i32 {
        1
    }
    /// 29DAE04.
    fn keep(&self, b: &mut BattleController, me: InstanceId) -> Fp {
        let shot = b.shot(me);
        let board = b.board(Some(&shot.payload.board));
        if let Some(interval) = board.number("hit_interval") {
            return Fp::from_float(interval);
        }
        let own = Self::own(b, me);
        let time = match own.most {
            ..=-1 => return Fp::from_float(shot.data.base.keep),
            0 | 1 => own.duration + Fp::from(1),
            most => own.duration / Fp::from(most - 1) - Fp::from_float(0.01),
        };
        time.max(Fp::from(0))
    }
    /// 29D836C, and OnReset 29D8020, which the last flight's end does not wait for.
    fn init(&self, b: &mut BattleController, me: InstanceId) {
        let board = b.board(Some(&b.shot(me).payload.board));
        let duration = board.number("hit_duration").unwrap_or(self.duration);
        let most = board.int("hit_times").unwrap_or(self.times);
        *Self::own_mut(b, me) = Linked {
            duration: Fp::from_float(duration),
            most,
            ..Linked::default()
        };
    }
    /// 29DB140.
    fn tick(&self, b: &mut BattleController, me: InstanceId, dt: Fp) {
        b.common_tick_shot(me, dt);
        let quiet = |source: InstanceId| {
            let unit = b.unit(source);
            unit.has(Flag::Silenced) || unit.has(Flag::Stunned)
        };
        if self.silenced && b.shot_source(me).is_some_and(quiet) {
            b.stop_shot(me);
        }
    }
    /// 29D9A54.
    fn hit(&self, b: &mut BattleController, me: InstanceId, target: InstanceId) {
        let own = Self::own(b, me);
        let linked = own.target.and_then(|own| own.lock(b));
        let refuses = own.attached && !(self.keeps_hitting && linked == Some(target))
            || self.spares_invincible && b.unit(target).invincible()
            || own.most >= 0 && own.count >= own.most;
        if refuses {
            return;
        }
        Self::own_mut(b, me).count += 1;
        b.common_shot_hit(me, target);
    }
}

/// LaserProjectile 29D9640–9968 bypasses the link hit count and the source event.
#[derive(Debug)]
pub(crate) struct Laser {
    pub base: Link,
    pub unlimited: bool,
    pub ignore_dead: bool,
    pub immediate: bool,
}
impl ProjectileClass for Laser {
    fn base(&self) -> Option<&dyn ProjectileClass> {
        Some(&self.base)
    }
    fn limit(&self, _: &mut BattleController, _: InstanceId) -> i32 {
        128
    }
    fn has_hit(&self, b: &mut BattleController, me: InstanceId, target: InstanceId) -> bool {
        !self.unlimited && b.common_has_hit(me, target)
    }
    fn hit(&self, b: &mut BattleController, me: InstanceId, target: InstanceId) {
        if b.shot(me).stopped {
            return;
        }
        if self.immediate || Link::own(b, me).attached {
            b.dispatch_shot_hit(me, target, false);
        } else {
            b.remember_hit(me, target);
            let holds = if self.ignore_dead {
                |_: &BattleController, _: ObjectPtr| true
            } else {
                |b: &BattleController, p: ObjectPtr| p.lock(b).is_some_and(|t| b.alive(t))
            };
            Link::hold(b, me, target, false, holds);
        }
    }
}

/// LassoProjectile (cs 637045).
#[derive(Debug)]
pub(crate) struct Lasso {
    pub base: Link,
    /// `_keepWhenRallyPointLikeSwitch`.
    pub keeps_after_switch: bool,
}
impl Link {
    /// 29D9CD8 and 29DA640 resume after the fixed step yielded by 29DB334.
    fn hold(
        b: &mut BattleController,
        me: InstanceId,
        target: InstanceId,
        again: bool,
        holds: fn(&BattleController, ObjectPtr) -> bool,
    ) {
        Link::attach(b, me, target);
        let host = Some(b.shot(me).host);
        let (me, target) = (ObjectPtr::new(b, me), ObjectPtr::new(b, target));
        let mut step = 0;
        b.start_battle_coroutine(
            host,
            Routine::new(move |b| {
                // Its host is the projectile: it ends with it.
                let Some(id) = me.lock(b) else {
                    return Step::Done;
                };
                step = (step + 1).min(3);
                match step {
                    1 => return Step::Yield,
                    2 => b.ensure_life(id, Link::own(b, id).duration, false),
                    _ if again => {
                        if let Some(target) = target.lock(b) {
                            b.hit_with(id, target, true);
                        }
                    }
                    _ => {}
                }
                if me.lock(b).is_none() || b.shot(id).stopped {
                    return Step::Done;
                }
                if b.shot_source(id).is_some_and(|source| b.alive(source)) && holds(b, target) {
                    return Step::Yield;
                }
                b.stop_shot(id);
                Step::Done
            }),
        );
    }
}
impl Lasso {
    /// _ValidForLassoProjectile 29D9F90. An operator is always in its default mode, which its category says.
    fn holds(b: &BattleController, target: ObjectPtr) -> bool {
        let target = target.lock(b).filter(|&target| b.alive(target));
        target.is_some_and(|id| !b.is_enemy(id) || !b.unit(id).has(Flag::OutOfGround))
    }
}
impl ProjectileClass for Lasso {
    fn base(&self) -> Option<&dyn ProjectileClass> {
        Some(&self.base)
    }
    /// 29DA1B4. Each hit listens once more, and the pool keeps one of the same listeners.
    fn hit(&self, b: &mut BattleController, me: InstanceId, target: InstanceId) {
        if self.base.hits(b, me, target) {
            Link::hold(b, me, target, self.base.keeps_hitting, Self::holds);
        }
        if Link::own(b, me).listener.is_some() {
            return;
        }
        let (own, keeps) = (ObjectPtr::new(b, me), self.keeps_after_switch);
        let listener: Listener = Arc::new(move |b, (unit, _)| {
            let Some(id) = own.lock(b) else {
                return;
            };
            let linked = Link::own(b, id).target.and_then(|target| target.lock(b));
            if unit.is_some() && unit == linked && !keeps {
                b.stop_shot(id);
            }
        });
        b.events
            .listen(BattleEvent::RallypointlikeSwitch, false, &listener);
        Link::own_mut(b, me).listener = Some(listener);
    }
    /// 29DA300.
    fn stopped(&self, b: &mut BattleController, me: InstanceId) {
        self.base.stopped(b, me);
        if let Some(listener) = Link::own_mut(b, me).listener.take() {
            b.events
                .forget(BattleEvent::RallypointlikeSwitch, &listener);
        }
    }
}
