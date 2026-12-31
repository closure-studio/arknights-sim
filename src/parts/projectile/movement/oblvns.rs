//! MovementSwitchControllerOblvns: a [`Group`] that flies on until it finds somebody, traces them, and can slide on
//! past them.
use super::grouped::Group;
use super::*;
use crate::engine::{PrecisePeriodicTimer, Search, SelectorRef};
use crate::parts::projectile::selector::shared;

/// MoveState, by which it also chooses the movement.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum State {
    #[default]
    None,
    Tracing,
    Straight,
    Slide,
}

#[derive(Debug)]
pub(crate) struct Seeking {
    pub group: Group,
    pub search: Option<Search>,
    /// `_traceThoughAndHitPassby`.
    pub through: bool,
    pub pass_key: String,
    pub pass: f32,
    /// `_switchToTracingTime` of one with `_useSwitchToTracingTime`.
    pub straight: Option<f32>,
    pub period: f32,
}

#[derive(Clone, Default)]
pub(super) struct Control {
    pub state: State,
    /// m_hitPassbyStartTime.
    since: Fp,
    passed: Fp,
    pass: Fp,
    timer: Option<PrecisePeriodicTimer>,
    selector: Option<SelectorRef>,
    target: Option<ObjectPtr>,
    pub hits: Vec<ObjectPtr>,
}

impl Seeking {
    fn enter(&self, b: &mut BattleController, me: PartRef, state: State, inherit: bool) {
        Group::seeking(b, me).state = state;
        self.group.switch(b, me, state as usize, inherit);
    }
    /// _InNotTraceTime 2EEA0C0.
    fn too_early(&self, b: &mut BattleController, me: PartRef) -> bool {
        let passed = Group::seeking(b, me).passed;
        self.straight
            .is_some_and(|time| passed.below(Fp::from_float(time)))
    }
    /// _TryEliminateSelfIfSourceNotValid 2EE9ADC.
    fn abandoned(&self, b: &mut BattleController, me: PartRef) -> bool {
        let id = me.projectile;
        let gone = b.shot_target(id).is_none() && !b.shot_source(id).is_some_and(|s| b.alive(s));
        if gone {
            b.stop_shot(id);
        }
        gone
    }
    /// _SwithToSlideIfNecessary 2EE9C18.
    fn slides(&self, b: &mut BattleController, me: PartRef) -> bool {
        let slides = self.through && b.shot(me.projectile).reached;
        if slides {
            Group::seeking(b, me).since = b.user_fixed_play_time().0;
            self.enter(b, me, State::Slide, true);
        }
        slides
    }
    /// _ValidateHitTarget 2EEA3CC, which every search of this selector asks. A search takes only the living.
    fn exclude(b: &mut BattleController, me: PartRef) {
        let own = Group::seeking(b, me);
        let (Some(selector), hits) = (own.selector.clone(), own.hits.clone()) else {
            return;
        };
        b.clear_excluded(&selector);
        for id in hits
            .iter()
            .filter_map(|hit| hit.lock(b))
            .collect::<Vec<_>>()
        {
            b.exclude_target(&selector, id);
        }
    }
    /// _GetNextTraceTarget 2EE9D00: the closest of those that the selector leaves.
    fn next(b: &mut BattleController, me: PartRef) -> Option<InstanceId> {
        if let Some(target) = b.shot_target(me.projectile) {
            return Some(target);
        }
        let selector = Group::seeking(b, me).selector.clone()?;
        let [x, y, _] = b.shot(me.projectile).position;
        let mut found = b.find_targets_at(&selector, (x, y), None)?;
        // 2EEA7DC.
        let far = |id: &InstanceId| {
            let [u, v, _] = b.root_position(*id);
            (u - x) * (u - x) + (v - y) * (v - y)
        };
        found.sort_by(|l, r| far(l).total_cmp(&far(r)));
        found.first().copied()
    }
    /// _TryTraceAndSwitchToMove 2EE98BC.
    fn seek(&self, b: &mut BattleController, me: PartRef) {
        if self.abandoned(b, me) || self.slides(b, me) {
            return;
        }
        let Some(target) = Self::next(b, me).filter(|&id| b.alive(id)) else {
            return;
        };
        let ptr = ObjectPtr::new(b, target);
        Group::seeking(b, me).target = Some(ptr);
        let mount = b.hit_mount(target);
        if self.too_early(b, me) {
            return;
        }
        self.enter(b, me, State::Tracing, false);
        Group::seeking(b, me).hits.push(ptr);
        Self::exclude(b, me);
        b.trace_target(me.projectile, &mount);
        Group::aim(b, me, mount);
    }
    /// _KeepMoveIfTargetValid 2EEA1BC.
    fn keep(&self, b: &mut BattleController, me: PartRef) {
        if self.slides(b, me) {
            return;
        }
        let target = Group::seeking(b, me).target.and_then(|ptr| ptr.lock(b));
        if !target.is_some_and(|id| b.alive(id)) || self.too_early(b, me) {
            self.enter(b, me, State::Straight, true);
        }
    }
    /// _HitPassByByTimerAndStopAfterDelay 2EEA280.
    fn slide(&self, b: &mut BattleController, me: PartRef) {
        if self.abandoned(b, me) {
            return;
        }
        let now = b.user_fixed_play_time().0;
        let own = Group::seeking(b, me);
        if (now - own.since).above(own.pass) {
            own.state = State::None;
            b.stop_shot(me.projectile);
        }
    }
    /// 2EE9634.
    fn update(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        let reached = b.shot(me.projectile).reached;
        let own = Group::seeking(b, me);
        if own.state == State::None {
            return;
        }
        own.passed = own.passed + dt;
        if !reached {
            let Some(timer) = &mut own.timer else {
                return;
            };
            timer.update(dt);
            if !timer.next() {
                return;
            }
        }
        match own.state {
            State::None => {}
            State::Tracing => self.keep(b, me),
            State::Straight => self.seek(b, me),
            State::Slide => self.slide(b, me),
        }
    }
}

impl ProjectilePart for Seeking {
    fn init_state(&self, own: &mut States) {
        self.group.init_state(own);
    }
    fn adjustable(&self) -> Option<bool> {
        self.group.adjustable()
    }
    /// 2EE9178.
    fn init(&self, b: &mut BattleController, me: PartRef, start: &Aim, target: &Aim) {
        let id = me.projectile;
        self.group.init(b, me, start, target);
        // Another part of the projectile can search with the same selector, and then by this check too.
        let made = Group::seeking(b, me).selector.take();
        let selector = self.search.as_ref().map(|search| {
            let made = shared(b, id, search).or(made);
            b.reset_shot_selector(id, made, search)
        });
        let board = b.board(Some(&b.shot(id).payload.board));
        let pass = Fp::from_float(board.number(&self.pass_key).unwrap_or(self.pass));
        let mut timer = PrecisePeriodicTimer::new(Fp::from_float(self.period));
        timer.make_ready();
        let target = match *target {
            Aim::Unit(ptr) | Aim::Mount(ptr, _) | Aim::FaceHit(ptr, _) => Some(ptr),
            Aim::None | Aim::Tile(_) | Aim::Shot(_) | Aim::Fixed(_) | Aim::Directed(..) => None,
        };
        let target = target.filter(|_| self.straight.is_none());
        *Group::seeking(b, me) = Control {
            since: Fp::from(-1),
            pass,
            timer: Some(timer),
            selector,
            target,
            ..Control::default()
        };
        Self::exclude(b, me);
        if let Some(target) = target.and_then(|ptr| ptr.lock(b)) {
            let mount = b.hit_mount(target);
            Group::aim(b, me, mount);
        }
        let state = if target.is_some() {
            State::Tracing
        } else {
            State::Straight
        };
        self.enter(b, me, state, false);
    }
    fn born(&self, b: &mut BattleController, me: PartRef) {
        self.group.born(b, me);
        let state = Group::seeking(b, me).state;
        self.group.select(b, me, state as usize);
    }
    fn tick(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        self.update(b, me, dt);
        // StopProjectile of the controller has already returned it.
        if b.instance_uid(me.projectile) != 0 {
            self.group.current(b, me).tick(b, me, dt);
        }
    }
    fn hit(&self, b: &mut BattleController, me: PartRef, target: InstanceId) {
        self.group.hit(b, me, target);
    }
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        self.group.stopped(b, me);
    }
}
