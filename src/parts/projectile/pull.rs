//! Pulling projectiles and the behaviour that pulls on hit.
use super::class::Link;
use super::selector::{Choosing, Selected, Selects};
use crate::engine::ability::BehaviourClass;
use crate::engine::projectile::{ProjectileClass, ProjectilePart};
use crate::engine::{BattleController, Forces, Fp, InstanceId, ObjectPtr, Routine, Step};
use crate::entity::{AbilityRef, Aim, PartRef, PartState, States};
use crate::math::{DIRECTIONS, Vec2, norm};
use std::sync::Arc;

/// One of them that pulls an enemy to a place, with the force that it has from afar.
#[derive(Clone, Copy)]
struct Pull {
    by: ObjectPtr,
    target: ObjectPtr,
    place: Vec2,
    force: f32,
    whole: f32,
    begun: bool,
}
impl Pull {
    /// None if it is too weak.
    fn new(
        b: &BattleController,
        forces: &Forces,
        level: i32,
        by: InstanceId,
        target: InstanceId,
        place: Vec2,
    ) -> Option<Self> {
        let level = match source_of(b, by) {
            Some(source) => b.force_level(source, target, level),
            None => level - b.unit(target).mass_level(),
        };
        let (x, y) = Self::away(b, target, place);
        let pull = Self {
            by: ObjectPtr::new(b, by),
            target: ObjectPtr::new(b, target),
            place,
            force: forces.at(level),
            whole: (x * x + y * y).sqrt(),
            begun: false,
        };
        (pull.force > 0.).then_some(pull)
    }
    fn away(b: &BattleController, target: InstanceId, place: Vec2) -> Vec2 {
        let (x, y) = b.enemy(target).map_position();
        (x - place.0, y - place.1)
    }
    /// Whether it has it there, or where the operator who has launched it can block it.
    fn has_it(
        &self,
        b: &BattleController,
        target: InstanceId,
        extra: f32,
        ignore_block: bool,
    ) -> bool {
        let (x, y) = Self::away(b, target, self.place);
        let radius = 0.05 + extra;
        x * x + y * y <= radius * radius || !ignore_block && within_block(b, self.by, target)
    }
    /// What the two coroutines do in each fixed step. False once it no longer can.
    fn go(&mut self, b: &mut BattleController, target: InstanceId, rests: bool) -> bool {
        let (x, y) = Self::away(b, target, self.place);
        // CalculatePullAttenuationFactor 2BFA990.
        let share = (x * x + y * y).sqrt() / self.whole;
        let share = if share <= 1. {
            share * share * share * share
        } else {
            1.
        };
        let force = if rests { 0. } else { self.force * share };
        let direction = norm((x, y));
        if std::mem::replace(&mut self.begun, true) {
            b.still_pull(target, self.by, direction, force)
        } else {
            b.begin_pull(target, self.by, direction, force)
        }
    }
    fn holds(&self, b: &BattleController) -> bool {
        let alive = |id: Option<InstanceId>| id.is_some_and(|id| b.alive(id));
        let by = self.by.lock(b);
        by.is_some_and(|by| alive(source_of(b, by))) && alive(self.target.lock(b))
    }
}

/// Who has launched the projectile `by`; PullCastTargets pulls by its owner itself.
fn source_of(b: &BattleController, by: InstanceId) -> Option<InstanceId> {
    if b.is_projectile(by) {
        b.shot_source(by)
    } else {
        Some(by)
    }
}

/// CheckTargetWithinBlockRange 2BFA868, shrunk.
fn within_block(b: &BattleController, by: ObjectPtr, target: InstanceId) -> bool {
    let source = by.lock(b).and_then(|by| source_of(b, by));
    let source = source.filter(|&source| !b.is_enemy(source));
    source.is_some_and(|source| b.within_block_range(source, target, 0.05))
}

/// OnProjectileStop of both (29DF3DC, 2EB6CEC), of a link that still holds an enemy.
fn let_go(b: &mut BattleController, me: InstanceId, graphic: bool) {
    let Some(own) = b.shot_mut(me).own.find_mut::<super::class::Linked>() else {
        return;
    };
    let target = own.target.filter(|_| own.attached);
    let Some(target) = target.and_then(|own| own.lock(b)).filter(|&id| b.alive(id)) else {
        return;
    };
    Link::own_mut(b, me).attached = false;
    if !b.is_enemy(target) {
        return;
    }
    if !graphic {
        let by = ObjectPtr::new(b, me);
        b.end_pull(target, by);
    }
    if let Some(source) = b.shot_source(me).filter(|&source| !b.is_enemy(source)) {
        b.search_blockee_at_once(source);
    }
}

#[derive(Debug)]
pub(crate) struct PullsTarget {
    /// `_pullSourceOffset`: how far before its owner it lets go.
    pub offset: f32,
    pub duration: f32,
    pub forces: Forces,
}
/// m_pullForceLevel and m_pullRemainingTime.
#[derive(Clone)]
struct Pulls {
    level: i32,
    left: Fp,
}
impl ProjectilePart for PullsTarget {
    fn init_state(&self, own: &mut States) {
        own.add(Pulls {
            level: 0,
            left: Fp::from(0),
        });
    }
    /// 2EB684C.
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, _: &Aim) {
        let board = b.board(Some(&b.shot(me.projectile).payload.board));
        let level = board.int("force").unwrap_or(0);
        b.shot_part_mut::<Pulls>(me).level = level;
    }
    fn tick(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        let own = b.shot_part_mut::<Pulls>(me);
        own.left = (own.left - dt).max(Fp::from(0));
    }
    /// 2EB6A54, then _DoLink 2EB7138.
    fn hit(&self, b: &mut BattleController, me: PartRef, target: InstanceId) {
        b.shot_part_mut::<Pulls>(me).left = Fp::from_float(self.duration);
        let Some(owner) = b.shot_source(me.projectile).filter(|_| b.is_enemy(target)) else {
            return;
        };
        let (u, v) = DIRECTIONS[usize::from(b.unit(owner).direction)];
        let [x, y, _] = b.root_position(owner);
        let place = (x + u * self.offset, y + v * self.offset);
        let host = Some(b.shot(me.projectile).host);
        let shot = ObjectPtr::new(b, me.projectile);
        let target = ObjectPtr::new(b, target);
        let forces = self.forces.clone();
        let mut waited = false;
        let mut pull = None;
        let routine = Routine::new(move |b: &mut BattleController| {
            if !std::mem::replace(&mut waited, true) {
                return Step::Yield;
            }
            let (Some(id), Some(whom)) = (shot.lock(b), target.lock(b)) else {
                return Step::Done;
            };
            let me = PartRef {
                projectile: id,
                ..me
            };
            let over = b.shot_part::<Pulls>(me).left <= Fp::from(0);
            let goes = match &mut pull {
                None => {
                    let level = b.shot_part::<Pulls>(me).level;
                    pull = Pull::new(b, &forces, level, id, whom, place);
                    if pull.is_none() {
                        return Step::Done;
                    }
                    true
                }
                Some(pull) => {
                    let rests = over || pull.has_it(b, whom, 0., false);
                    if rests {
                        b.stop_pull_early(whom, shot);
                    }
                    pull.go(b, whom, rests)
                }
            };
            if goes && pull.as_ref().is_some_and(|pull| pull.holds(b)) {
                return Step::Yield;
            }
            b.end_pull(whom, shot);
            Step::Done
        });
        b.start_battle_coroutine(host, routine);
    }
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        let_go(b, me.projectile, false);
    }
}

/// PullCastTargets, beside an ability: its owner pulls each enemy that a spell reaches.
#[derive(Debug)]
pub(crate) struct PullsCast {
    pub offset: f32,
    pub duration: f32,
    pub key: Arc<str>,
    pub forces: Forces,
}
/// m_pullForceLevel and m_pullRemainingTimeList.
#[derive(Clone, Default)]
struct Casts {
    level: i32,
    left: Vec<Fp>,
}
impl BehaviourClass for PullsCast {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Casts::default())
    }
    /// 3147E9C.
    fn init(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        b.behaviour_mut::<Casts>(a, i).left.clear();
    }
    /// 3147DF4: without the key it keeps the level.
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        if let Some(level) = b.board(Some(&b.ability(a).board)).int(&self.key) {
            b.behaviour_mut::<Casts>(a, i).level = level;
        }
    }
    /// 3148198.
    fn tick(&self, b: &mut BattleController, a: &AbilityRef, i: usize, dt: Fp) {
        for left in &mut b.behaviour_mut::<Casts>(a, i).left {
            *left = (*left - dt).max(Fp::from(0));
        }
    }
    /// 3147F48, then _DoLink 314860C.
    fn cast_on_target(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        i: usize,
        target: Option<InstanceId>,
    ) {
        let Some(target) = target.filter(|&id| b.is_enemy(id)) else {
            return;
        };
        let owner = b.ability_owner(a);
        let (u, v) = DIRECTIONS[usize::from(b.unit(owner).direction)];
        let [x, y, _] = b.root_position(owner);
        let place = (x + u * self.offset, y + v * self.offset);
        let by = ObjectPtr::new(b, owner);
        let target = ObjectPtr::new(b, target);
        let (a, forces) = (a.clone(), self.forces.clone());
        let duration = Fp::from_float(self.duration);
        let host = b.ability(&a).behaviours[i].host;
        let mut waited = false;
        let mut link: Option<(Pull, usize)> = None;
        let routine = Routine::new(move |b: &mut BattleController| {
            if !std::mem::replace(&mut waited, true) {
                return Step::Yield;
            }
            let (Some(owner), Some(whom)) = (by.lock(b), target.lock(b)) else {
                return Step::Done;
            };
            let goes = match &mut link {
                None => {
                    let level = b.behaviour::<Casts>(&a, i).level;
                    // 3148A74: too weak, it ends without EndPull.
                    let Some(pull) = Pull::new(b, &forces, level, owner, whom, place) else {
                        return Step::Done;
                    };
                    let left = &mut b.behaviour_mut::<Casts>(&a, i).left;
                    left.push(duration);
                    link = Some((pull, left.len() - 1));
                    true
                }
                // 31487B0: its time is over.
                Some((_, at)) if b.behaviour::<Casts>(&a, i).left[*at].at_most(Fp::from(0)) => {
                    b.stop_pull_early(whom, by);
                    false
                }
                Some((pull, _)) => {
                    let rests = pull.has_it(b, whom, 0., false);
                    if rests {
                        b.stop_pull_early(whom, by);
                    }
                    pull.go(b, whom, rests)
                }
            };
            if goes && link.as_ref().is_some_and(|(pull, _)| pull.holds(b)) {
                return Step::Yield;
            }
            b.end_pull(whom, by);
            Step::Done
        });
        b.start_battle_coroutine(Some(host), routine);
    }
}

/// VortexMultiHitBehaviour: a SelectorHitBehaviour that pulls whom it hits to the projectile, wherever that is now.
#[derive(Debug)]
pub(crate) struct Vortex {
    pub base: Selected<Swirl>,
}
#[derive(Debug)]
pub(crate) struct Swirl {
    /// `_pullDuration`
    pub duration: f32,
    pub forces: Forces,
}
/// m_pullForceLevel and m_pullRemainingTimeList.
#[derive(Clone, Default)]
struct Swirling {
    level: i32,
    left: Vec<Fp>,
}
impl Choosing for Swirl {
    fn state(&self, own: &mut States) {
        own.add(Swirling::default());
    }
    /// 2ECC274.
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim) {
        let board = b.board(Some(&b.shot(me.projectile).payload.board));
        let level = board.int("force").unwrap_or(0);
        *b.shot_part_mut(me) = Swirling {
            level,
            left: Vec::new(),
        };
    }
    /// DealHitTarget 2ECC0DC: always by force.
    fn choose(&self, b: &mut BattleController, own: &Selects, me: PartRef, at: Vec2) {
        for target in Selects::find(b, me, at) {
            if own.deal(b, me, target, true) && b.is_enemy(target) {
                self.pull(b, me, target);
            }
        }
    }
}
impl Swirl {
    /// _DoPull 2ECC5A4: the time runs out in ticks of the projectile, the pull goes by fixed steps.
    fn pull(&self, b: &mut BattleController, me: PartRef, target: InstanceId) {
        let host = b.shot(me.projectile).host;
        let place = |b: &BattleController, id| {
            let [x, y, _] = b.shot(id).position;
            (x, y)
        };
        let level = b.shot_part::<Swirling>(me).level;
        let to = place(b, me.projectile);
        let Some(mut pull) = Pull::new(b, &self.forces, level, me.projectile, target, to)
            .filter(|pull| pull.force > crate::math::EPS)
        else {
            return;
        };
        let times = &mut b.shot_part_mut::<Swirling>(me).left;
        let index = times.len();
        times.push(Fp::from_float(self.duration));
        let (shot, target) = (pull.by, pull.target);
        let mut waited = false;
        let routine = Routine::new(move |b: &mut BattleController| {
            let Some(whom) = target.lock(b) else {
                return Step::Done;
            };
            let holds = |b: &BattleController| shot.lock(b).is_some() && b.alive(whom);
            if std::mem::replace(&mut waited, true) {
                if let Some(id) = shot.lock(b) {
                    let left = b.shot_part::<Swirling>(me).left.get(index);
                    // 2ECC760.
                    if left.is_none_or(|left| left.at_most(Fp::from(0))) {
                        b.stop_pull_early(whom, shot);
                        b.end_pull(whom, shot);
                        return Step::Done;
                    }
                    pull.place = place(b, id);
                    let rests = pull.has_it(b, whom, 0., true);
                    if rests {
                        b.stop_pull_early(whom, shot);
                    }
                    if pull.go(b, whom, rests) && holds(b) {
                        return Step::Yield;
                    }
                }
            } else if holds(b) {
                return Step::Yield;
            }
            b.end_pull(whom, shot);
            Step::Done
        });
        b.start_battle_coroutine(Some(host), routine);
    }
}
impl ProjectilePart for Vortex {
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
    }
    fn init(&self, b: &mut BattleController, me: PartRef, start: &Aim, target: &Aim) {
        self.base.init(b, me, start, target);
    }
    /// 2ECBDF4: also the pulls that this very tick has begun.
    fn tick(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        self.base.tick(b, me, dt);
        for left in &mut b.shot_part_mut::<Swirling>(me).left {
            *left = (*left - dt).max(Fp::from(0));
        }
    }
    fn reached(&self, b: &mut BattleController, me: PartRef) {
        self.base.reached(b, me);
    }
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        self.base.stopped(b, me);
    }
}

/// SnsantChangeForceBehaviour.Init 2EC2220, after the projectile sets its base force.
#[derive(Debug)]
pub(crate) struct ChangeForce(pub String);

impl ProjectilePart for ChangeForce {
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, target: &Aim) {
        let shot = b.shot(me.projectile);
        let Some(a) = shot.ability.as_ref().and_then(|p| p.lock(b)) else {
            return;
        };
        let delta = b
            .board(Some(&b.ability(a).board))
            .int("delta_force")
            .unwrap_or(0);
        let (Aim::Mount(target, _) | Aim::FaceHit(target, _)) = target else {
            return;
        };
        let Some(id) = target.lock(b) else { return };
        if !crate::parts::target::selector::has_tag(b, id, &self.0) {
            return;
        }
        add_force(b, me.projectile, delta);
    }
}

/// SetPullForceLevel 29DF660 / 29D88DC writes the sum without clamping.
fn add_force(b: &mut BattleController, me: InstanceId, delta: i32) {
    let own = &mut b.shot_mut(me).own;
    if let Some(net) = own.find_mut::<Netted>() {
        net.level = net.level.wrapping_add(delta);
    } else if let Some(harpoon) = own.find_mut::<Destination>() {
        harpoon.level = harpoon.level.wrapping_add(delta);
    }
}

/// ChangeForceWhenHitTgtBehaviour: more force on a target outside the radius around the source.
#[derive(Debug)]
pub(crate) struct ChangeForceOnHit {
    pub radius: f32,
    pub delta: i32,
}
/// m_radius and m_deltaForceLevel.
#[derive(Clone, Copy, Default)]
struct Outside {
    radius: f32,
    delta: i32,
}
impl ProjectilePart for ChangeForceOnHit {
    fn init_state(&self, own: &mut States) {
        own.add(Outside::default());
    }
    /// 2E9F988.
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, _: &Aim) {
        let board = b.board(Some(&b.shot(me.projectile).payload.board));
        *b.shot_part_mut(me) = Outside {
            radius: board.number("range_radius").unwrap_or(self.radius),
            delta: board.int("delta_force").unwrap_or(self.delta),
        };
    }
    /// 2E9FACC, 2E9FB5C: the pull reads the level a fixed step after the hit.
    fn hit(&self, b: &mut BattleController, me: PartRef, target: InstanceId) {
        let Outside { radius, delta } = *b.shot_part(me);
        let Some(source) = b.shot_source(me.projectile) else {
            return;
        };
        let ([x, y, _], [u, v, _]) = (b.root_position(source), b.root_position(target));
        let (dx, dy) = (x - u, y - v);
        let unset = radius < -crate::math::EPS;
        if !unset && dx * dx + dy * dy > radius * radius {
            add_force(b, me.projectile, delta);
        }
    }
}

#[derive(Debug)]
pub(crate) struct Harpoon {
    pub base: Link,
    pub level: i32,
    pub offset: f32,
    pub ends: bool,
    pub ignores_mass: bool,
    pub highland: Option<f32>,
    pub ignores_block: bool,
    pub from_board: bool,
    pub forces: Forces,
}

#[derive(Clone, Copy, Default)]
struct Destination {
    level: i32,
    place: Vec2,
}

impl ProjectileClass for Harpoon {
    fn base(&self) -> Option<&dyn ProjectileClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Destination::default());
    }
    // 29D80CC: the destination is fixed at launch, not when the link connects.
    fn init(&self, b: &mut BattleController, me: InstanceId) {
        self.base.init(b, me);
        let shot = b.shot(me);
        let board = b.board(Some(&shot.payload.board));
        let level = board.int("force").unwrap_or(self.level);
        let place = self
            .from_board
            .then(|| board.number("col").zip(board.number("row")))
            .flatten()
            .map(|(x, y)| (Fp::from_float(x).as_float(), Fp::from_float(y).as_float()))
            .unwrap_or_else(|| {
                let Some(source) = b.shot_source(me) else {
                    return (shot.position[0], shot.position[1]);
                };
                let [x, y, _] = b.root_position(source);
                let (dx, dy) = DIRECTIONS[b.unit(source).direction as usize];
                (x + dx * self.offset, y + dy * self.offset)
            });
        *b.shot_mut(me).own.get_mut() = Destination { level, place };
    }
    fn hit(&self, b: &mut BattleController, me: InstanceId, target: InstanceId) {
        if !self.base.hits(b, me, target) {
            return;
        }
        let enemy = b.is_enemy(target);
        if enemy {
            Link::attach(b, me, target);
        }
        let host = b.shot(me).host;
        let shot = ObjectPtr::new(b, me);
        let target = ObjectPtr::new(b, target);
        let forces = self.forces.clone();
        let (highland, ignores_mass) = (self.highland, self.ignores_mass);
        let (ends, ignores_block, keeps) = (self.ends, self.ignores_block, self.base.keeps_hitting);
        let extra = if self.from_board { self.offset } else { 0. };
        let mut waited = false;
        let mut pull: Option<Pull> = None;
        let mut stopped = false;
        // 29D8C40: yield once for Link, then once after computing the force before BeginPull.
        b.start_battle_coroutine(
            Some(host),
            Routine::new(move |b| {
                if !std::mem::replace(&mut waited, true) {
                    return Step::Yield;
                }
                let Some(id) = shot.lock(b).filter(|_| enemy) else {
                    return Step::Done;
                };
                let Some(whom) = target.lock(b) else {
                    b.stop_shot(id);
                    return Step::Done;
                };
                let goes = if let Some(pull) = &mut pull {
                    let rests = pull.has_it(b, whom, extra, ignores_block);
                    if rests && !stopped {
                        stopped = b.stop_pull_early(whom, shot);
                    }
                    let goes = !(rests && ends) && pull.go(b, whom, rests);
                    if goes && keeps {
                        b.hit_with(id, whom, true);
                    }
                    goes
                } else {
                    let Destination { level, place } = *b.shot(id).own.get();
                    // 29D8E84: this override only affects lifetime, not the force against actual mass.
                    let mass = if ignores_mass {
                        0
                    } else {
                        b.unit(whom).mass_level()
                    };
                    let life = if level - mass < -1 {
                        Fp::from_float(0.5)
                    } else {
                        Link::own(b, id).duration
                    };
                    b.ensure_life(id, life, false);
                    if let Some(wait) = highland {
                        let after = b.shot(id).time + Fp::from_float(wait);
                        let listener: crate::engine::Listener = std::sync::Arc::new(move |b, _| {
                            if let Some(id) = shot.lock(b).filter(|&id| b.shot(id).time >= after) {
                                b.stop_shot(id);
                            }
                        });
                        b.unit_mut(whom).events.listen(
                            crate::engine::UnitEvent::BesideHighland,
                            false,
                            &listener,
                        );
                        Link::own_mut(b, id).listener = Some(listener);
                    }
                    if b.shot(id).only_graphic {
                        return Step::Done;
                    }
                    pull = Pull::new(b, &forces, level, id, whom, place);
                    pull.is_some_and(|p| p.force > crate::math::EPS)
                };
                if goes && pull.is_some_and(|p| p.holds(b)) {
                    return Step::Yield;
                }
                if let Some(id) = shot.lock(b) {
                    b.stop_shot(id);
                }
                Step::Done
            }),
        );
    }
    fn stopped(&self, b: &mut BattleController, me: InstanceId) {
        self.base.stopped(b, me);
        if let Some(listener) = Link::own_mut(b, me).listener.take() {
            if let Some(target) = Link::own(b, me).target.and_then(|t| t.lock(b)) {
                b.unit_mut(target)
                    .events
                    .forget(crate::engine::UnitEvent::BesideHighland, &listener);
            }
        }
        let_go(b, me, b.shot(me).only_graphic);
        b.stop_all_battle_coroutines(b.shot(me).host);
    }
}

/// How long one of the two pulls of a net lasts, and whether the net ends once it has its enemy there.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Part {
    pub time: f32,
    pub ends: bool,
}
/// It pulls its enemy to the target of the ability, and then to its owner.
#[derive(Debug)]
pub(crate) struct Net {
    pub base: Link,
    /// `_blackboardPrefix`, under which its board has another `_pullForceLevel`.
    pub prefix: String,
    pub level: i32,
    pub parts: [Part; 2],
    /// `_allowInputTargetDead`.
    pub keeps_place: bool,
    /// `_secondPullSourceOffset` and `_maxRandomOffset`.
    pub offset: f32,
    pub most_random: f32,
    pub forces: Forces,
}
#[derive(Clone, Default)]
struct Netted {
    level: i32,
    /// By the part, of which it is in the second one unless `first`.
    places: [Vec2; 2],
    first: bool,
    /// m_isPullStopped.
    rests: bool,
}
impl Net {
    fn own(b: &BattleController, me: InstanceId) -> &Netted {
        b.shot(me).own.get()
    }
    fn own_mut(b: &mut BattleController, me: InstanceId) -> &mut Netted {
        b.shot_mut(me).own.get_mut()
    }
    pub(super) fn first_pull_back_destination(
        b: &BattleController,
        me: InstanceId,
    ) -> Option<Vec2> {
        b.shot(me).own.find::<Netted>().map(|own| own.places[0])
    }
    fn linked(b: &BattleController, me: InstanceId) -> Option<InstanceId> {
        let target = Link::own(b, me).target?.lock(b);
        target.filter(|&target| b.is_enemy(target))
    }
    /// The target of the ability, as long as it is one: m_inputTarget.
    fn input(b: &BattleController, me: InstanceId) -> Option<InstanceId> {
        let ability = b.shot(me).ability.as_ref()?.lock(b)?;
        b.ability(ability).cast.input?.lock(b)
    }
    /// GetEffectFollowTarget 29E0034: the first enemy that its owner could block, or the nearest to it.
    fn leader(b: &BattleController, me: InstanceId) -> Option<InstanceId> {
        let ability = b.shot(me).ability.as_ref()?.lock(b)?;
        let [a, c, _] = b.root_position(b.shot_source(me)?);
        let mut nearest: Option<(f32, InstanceId)> = None;
        for target in &b.ability(ability).cast.targets {
            let target = target.lock(b).filter(|&id| b.is_enemy(id) && b.alive(id));
            let Some(target) = target else {
                continue;
            };
            if within_block(b, ObjectPtr::new(b, me), target) {
                return Some(target);
            }
            let (x, y) = Pull::away(b, target, (a, c));
            let away = x * x + y * y;
            if nearest.is_none_or(|(least, _)| least > away + crate::math::EPS) {
                nearest = Some((away, target));
            }
        }
        nearest.map(|(_, target)| target)
    }
    /// _DoPull 29E1BD0, `after` a fixed step in the first part.
    fn pull(&self, b: &mut BattleController, me: InstanceId, target: InstanceId, first: bool) {
        let (part, last) = (self.parts[usize::from(!first)], self.parts[1].time);
        let keeps = self.base.keeps_hitting;
        let forces = self.forces.clone();
        let host = Some(b.shot(me).host);
        let (shot, target) = (ObjectPtr::new(b, me), ObjectPtr::new(b, target));
        let mut waited = !first;
        let mut pull: Option<Pull> = None;
        let routine = Routine::new(move |b: &mut BattleController| {
            if !std::mem::replace(&mut waited, true) {
                return Step::Yield;
            }
            let (Some(id), Some(whom)) = (shot.lock(b), target.lock(b)) else {
                return Step::Done;
            };
            let goes = match &mut pull {
                None => {
                    // SetPullTime 29DFB34, without the level of its owner.
                    let level = Self::own(b, id).level;
                    let weak = level - b.unit(whom).mass_level() < -1;
                    let time = if weak { part.time * 0.5 } else { part.time };
                    b.ensure_life(id, Fp::from_float(time), false);
                    let place = Self::own(b, id).places[usize::from(!first)];
                    pull = Pull::new(b, &forces, level, id, whom, place);
                    if pull.is_none() || Self::leader(b, id).is_none() {
                        b.stop_shot(id);
                        return Step::Done;
                    }
                    true
                }
                Some(pull) => {
                    if Self::own(b, id).first != first {
                        return Step::Done;
                    }
                    let rests = pull.has_it(b, whom, 0., false);
                    if rests && !Self::own(b, id).rests {
                        Self::own_mut(b, id).rests = b.stop_pull_early(whom, shot);
                    }
                    let goes = !(rests && part.ends) && pull.go(b, whom, rests);
                    if goes && keeps {
                        b.hit_with(id, whom, true);
                    }
                    goes
                }
            };
            if goes && pull.as_ref().is_some_and(|pull| pull.holds(b)) {
                return Step::Yield;
            }
            let Some(id) = shot.lock(b) else {
                return Step::Done;
            };
            // It lives on for the others that it has if this one has died.
            if Self::leader(b, id).is_some() && target.lock(b).is_none_or(|own| !b.alive(own)) {
                Self::own_mut(b, id).first = false;
                b.ensure_life(id, Fp::from_float(last), false);
            } else {
                b.stop_shot(id);
            }
            Step::Done
        });
        b.start_battle_coroutine(host, routine);
    }
}
impl ProjectileClass for Net {
    fn base(&self) -> Option<&dyn ProjectileClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Netted::default());
    }
    /// 29DEE80.
    fn init(&self, b: &mut BattleController, me: InstanceId) {
        self.base.init(b, me);
        *Self::own_mut(b, me) = Netted::default();
        let shot = b.shot(me);
        let ability = shot.ability.as_ref().and_then(|own| own.lock(b));
        let input = Self::input(b, me);
        let Some(ability) = ability.filter(|_| self.keeps_place || input.is_some()) else {
            return;
        };
        let place = b.ability(ability).cast.point;
        let board = b.board(Some(&shot.payload.board));
        let level = match self.prefix.as_str() {
            "" => board.int("force"),
            prefix => board.project(prefix).int("force"),
        };
        let back = b.shot_source(me).map(|source| {
            let [x, y, _] = b.root_position(source);
            ((x, y), DIRECTIONS[usize::from(b.unit(source).direction)])
        });
        let back = back.map_or(place, |((x, y), (u, v))| {
            let more = b.random_imp().range_float(0., self.most_random);
            let offset = self.offset + more;
            (x + u * offset, y + v * offset)
        });
        *Self::own_mut(b, me) = Netted {
            level: level.unwrap_or(self.level),
            places: [place, back],
            first: true,
            rests: false,
        };
    }
    /// 29DFC30: the first place goes with the target of the ability.
    fn tick(&self, b: &mut BattleController, me: InstanceId, dt: Fp) {
        let own = ObjectPtr::new(b, me);
        self.base.tick(b, me, dt);
        if own.lock(b).is_none() || b.shot(me).reached || !Self::own(b, me).first {
            return;
        }
        if let Some(input) = Self::input(b, me) {
            let [x, y, _] = b.root_position(input);
            Self::own_mut(b, me).places[0] = (x, y);
        }
    }
    /// ExtraCheckToFinish 29DF6DC and StartSecondPartProjectile 29DF8C8.
    fn may_finish(&self, b: &mut BattleController, me: InstanceId) -> bool {
        if !std::mem::replace(&mut Self::own_mut(b, me).first, false) {
            return true;
        }
        if let Some(target) = Self::linked(b, me) {
            let by = ObjectPtr::new(b, me);
            b.stop_pull_early(target, by);
            // 29DF940 clears both flags with one store.
            Self::own_mut(b, me).rests = false;
            self.pull(b, me, target, false);
        }
        false
    }
    /// DoLink 29E1578, of an enemy only.
    fn hit(&self, b: &mut BattleController, me: InstanceId, target: InstanceId) {
        if self.base.hits(b, me, target) && b.is_enemy(target) {
            Link::attach(b, me, target);
            self.pull(b, me, target, true);
        }
    }
    fn stopped(&self, b: &mut BattleController, me: InstanceId) {
        self.base.stopped(b, me);
        let_go(b, me, false);
    }
}
