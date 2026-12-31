//! SelectorHitBehaviour (cs 1004966) and those of its classes that keep its clock: a projectile that looks for its
//! targets itself. A bounce is in `bounce`.
pub(crate) mod shpkg;
pub(crate) mod stone;
pub(in crate::parts) mod yato;

use crate::engine::action::ActionList;
use crate::engine::projectile::{Launch, Origin, ProjectilePart};
use crate::engine::{
    BattleController, Checks, Fp, InstanceId, RangeOptions, Search, SelectorRef, Validator,
};
use crate::entity::{Aim, PartRef, ProjectileData, ProjectileEvent, States};
use crate::math::Vec2;
use crate::parts::ability::hit::merge_scale;
use crate::parts::projectile::hit::size;
use crate::stage::GridPosition;
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

/// The fields of SelectorHitBehaviour. What only shows is not here.
#[derive(Clone, Debug)]
pub(crate) struct Selects {
    /// None for one that needs no selector.
    pub search: Option<Search>,
    pub resets_range: bool,
    pub ignores_scale: bool,
    pub interval: f32,
    pub interval_key: String,
    pub waits_first: bool,
    pub first: f32,
    pub on_reach: bool,
    pub on_stop: bool,
    pub except_trace: bool,
    pub except_source: bool,
    /// `_hitPasserby`: also before it has arrived.
    pub passing: bool,
    /// `_ignoreSmallEps`.
    pub tolerant: bool,
    pub times: i32,
    pub times_key: String,
    pub stops_when_used: bool,
}
#[derive(Clone, Default)]
struct Selecting {
    selector: Option<SelectorRef>,
    /// PeriodicTimer: its period and what remains. None is one that is invalid.
    timer: Option<(Fp, Fp)>,
    most: i32,
    count: i32,
}
impl Selecting {
    fn used_up(&self) -> bool {
        self.most > 0 && self.count >= self.most
    }
}
/// The selector of another part of the projectile, if it is the component that this one names too.
pub(super) fn shared(b: &BattleController, id: InstanceId, search: &Search) -> Option<SelectorRef> {
    let range = search.range.as_ref()?.path;
    b.shot(id).parts.iter().find_map(|part| {
        let selector = part.own.find::<Selecting>()?.selector.as_ref()?;
        let own = b.selector(selector).range.as_ref()?;
        (b.grid_range(own).path() == range).then(|| selector.clone())
    })
}
#[cfg(test)]
pub(crate) fn range_of(
    b: &BattleController,
    projectile: InstanceId,
    index: usize,
) -> crate::engine::RangeRef {
    let own = b.shot_part::<Selecting>(PartRef { projectile, index });
    b.selector(own.selector.as_ref().unwrap())
        .range
        .clone()
        .unwrap()
}
impl Selects {
    /// 2EBBF6C.
    fn init(&self, b: &mut BattleController, me: PartRef) {
        let id = me.projectile;
        let selector = self.search.as_ref().map(|search| {
            let made = b.shot_part::<Selecting>(me).selector.clone();
            let selector = b.reset_shot_selector(id, made, search);
            if let Some(range) = b
                .selector(&selector)
                .range
                .clone()
                .filter(|_| self.resets_range)
            {
                let board = b.board(Some(&b.shot(id).payload.board)).clone();
                let options = RangeOptions {
                    id: board.text("projectile_range").map(Arc::from),
                    radius: size(&board, self.ignores_scale),
                };
                b.reset_range(&range, &options, &board);
            }
            selector
        });
        let board = b.board(Some(&b.shot(id).payload.board));
        let period = Fp::from_float(board.number(&self.interval_key).unwrap_or(self.interval));
        let key = Some(&self.times_key).filter(|key| !key.is_empty());
        let most = key.and_then(|key| board.int(key)).unwrap_or(self.times);
        let zero = Fp::from(0);
        let first = match (self.waits_first, self.first > 0.) {
            (false, _) => zero,
            (true, false) => period,
            (true, true) => Fp::from_float(self.first).min(period),
        };
        *b.shot_part_mut(me) = Selecting {
            timer: Some((period, first)).filter(|_| selector.is_some() && period > zero),
            selector,
            most,
            count: 0,
        };
    }
    pub(crate) fn selector(b: &BattleController, me: PartRef) -> SelectorRef {
        let own = &b.shot_part::<Selecting>(me).selector;
        own.clone().expect("loading asks for its selector")
    }
    /// _FindTargets_DISPOSE 2EBCC3C.
    pub(super) fn find(b: &mut BattleController, me: PartRef, at: Vec2) -> Vec<InstanceId> {
        let found = b.find_targets_at(&Self::selector(b, me), at, None);
        let found = found.unwrap_or_default();
        b.shot_selects(me.projectile, found.len());
        found
    }
    /// Whether its timer has run out in this tick.
    fn due(&self, b: &mut BattleController, me: PartRef, dt: Fp) -> bool {
        let Some((_, left)) = &mut b.shot_part_mut::<Selecting>(me).timer else {
            return false;
        };
        let zero = Fp::from(0);
        *left = *left - dt;
        let due = match self.tolerant {
            true => left.at_most(zero),
            false => *left <= zero,
        };
        if due {
            *left = zero;
        }
        due
    }
    /// What 2EBE74C does after the search.
    fn next(&self, b: &mut BattleController, me: PartRef) {
        let state = b.shot_part_mut::<Selecting>(me);
        if state.used_up() {
            state.timer = None;
            if self.stops_when_used {
                b.stop_shot(me.projectile);
            }
        } else if let Some((period, left)) = &mut state.timer {
            *left = *period;
        }
    }
    /// 2EBED34.
    pub(crate) fn deal(
        &self,
        b: &mut BattleController,
        me: PartRef,
        target: InstanceId,
        force: bool,
    ) -> bool {
        let id = me.projectile;
        let refuses = self.except_source && b.shot_source(id) == Some(target)
            || self.except_trace && b.shot_target(id) == Some(target);
        !refuses && b.hit_with(id, target, force)
    }
}

/// What a class of SelectorHitBehaviour does otherwise.
pub(crate) trait Choosing:
    Debug + Send + Sync + UnwindSafe + RefUnwindSafe + 'static
{
    fn state(&self, _: &mut States) {}
    fn init(&self, _: &mut BattleController, _: PartRef, _: &Aim) {}
    fn force(&self) -> bool {
        false
    }
    /// OnProjectileReached, after that of SelectorHitBehaviour.
    fn reached(&self, _: &mut BattleController, _: PartRef) {}
    /// DoSelectTargetToHit, here 2EBD0C0.
    fn choose(&self, b: &mut BattleController, own: &Selects, me: PartRef, at: Vec2) {
        for target in Selects::find(b, me, at) {
            own.deal(b, me, target, self.force());
        }
    }
}
#[derive(Debug)]
pub(crate) struct Force(pub bool);
impl Choosing for Force {
    fn force(&self) -> bool {
        self.0
    }
}
/// ChainLightningHitBehaviour 2E9E228: the per-jump factor is sampled once per flight.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Chain {
    pub factor: f32,
    pub prefix: bool,
}
#[derive(Debug)]
pub(crate) struct ValidatedChain {
    pub base: Chain,
    pub free: Option<Validator>,
    pub boost: Option<Validator>,
}
#[derive(Clone, Default)]
struct Hops {
    factor: Fp,
    boost: Fp,
    bonus: i32,
    checks: Checks,
}
impl Hops {
    // 2E9F4E0 / 2E9F5DC
    fn takes(b: &mut BattleController, me: PartRef, v: &Option<Validator>, id: InstanceId) -> bool {
        let Some(v) = v else { return false };
        let mut checks = std::mem::take(&mut b.shot_part_mut::<Self>(me).checks);
        let ok = !checks.is_empty() && b.shot_validates(me.projectile, (v, &mut checks), id, false);
        b.shot_part_mut::<Self>(me).checks = checks;
        ok
    }
}
impl Choosing for Chain {
    fn state(&self, own: &mut States) {
        own.add(Hops::default());
    }
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim) {
        let key = if self.prefix {
            "chain.atk_scale"
        } else {
            "atk_scale"
        };
        let board = &b.shot(me.projectile).payload.board;
        *b.shot_part_mut(me) = Hops {
            factor: b.fp(Some(board), key, self.factor),
            ..Default::default()
        };
    }
    fn choose(&self, b: &mut BattleController, own: &Selects, me: PartRef, at: Vec2) {
        Hops::hit(b, own, me, at, &None, &None);
    }
}
impl Choosing for ValidatedChain {
    fn state(&self, own: &mut States) {
        self.base.state(own);
    }
    fn init(&self, b: &mut BattleController, me: PartRef, target: &Aim) {
        self.base.init(b, me, target);
        let (boost, bonus) = if self.base.prefix {
            ("chain.atk_scale_2", "chain.extra_cnt")
        } else {
            ("atk_scale_2", "extra_cnt")
        };
        let board = b.board(Some(&b.shot(me.projectile).payload.board));
        let mut checks = Checks::new();
        if b.shot_source(me.projectile).is_some() {
            for v in self.free.iter().chain(&self.boost) {
                v.set_data(board, &mut checks);
            }
        }
        let boost = Fp::from_float(board.number(boost).unwrap_or(1.));
        let bonus = board.int(bonus).unwrap_or(0);
        let hops = b.shot_part_mut::<Hops>(me);
        (hops.boost, hops.bonus, hops.checks) = (boost, bonus, checks);
    }
    fn choose(&self, b: &mut BattleController, own: &Selects, me: PartRef, at: Vec2) {
        Hops::hit(b, own, me, at, &self.free, &self.boost);
    }
}
impl Hops {
    /// 2E9E90C, 2E9ED50: update damage before each hit, with no flight between hops.
    fn hit(
        b: &mut BattleController,
        own: &Selects,
        me: PartRef,
        at: Vec2,
        jump: &Option<Validator>,
        boost: &Option<Validator>,
    ) {
        let targets = Selects::find(b, me, at);
        let mut scale = Fp::from(1);
        let mut free = 0;
        for (i, &target) in targets.iter().enumerate() {
            if Hops::takes(b, me, boost, target) {
                scale = merge_scale(scale, b.shot_part::<Hops>(me).boost);
            }
            if i != 0 {
                // 2E9EFEC / 2E9F04C: decay checks the target we jumped from.
                if free > 0 {
                    free -= 1;
                } else if !Hops::takes(b, me, jump, targets[i - 1]) {
                    scale = merge_scale(scale, b.shot_part::<Hops>(me).factor);
                }
            }
            let how = crate::engine::projectile::Scaling {
                element: true,
                ..Default::default()
            };
            b.scale_damage(me.projectile, scale, how);
            own.deal(b, me, target, false);
            // 2E9F2F8: the hit itself can change the target's buffs.
            if Hops::takes(b, me, jump, target) {
                free = b.shot_part::<Hops>(me).bonus.wrapping_add(1);
            }
        }
    }
}

#[derive(Debug)]
pub(crate) struct Ray {
    pub mark: String,
    pub buffs: crate::engine::ability::BuffList,
}
impl ProjectilePart for Ray {
    /// 2EB8230: both enumerators stop after one MoveNext (2EB84C4, 2EB85A4).
    fn reached(&self, b: &mut BattleController, me: PartRef) {
        let id = me.projectile;
        let Some(source) = b.shot_source(id).filter(|&s| b.is_character(s)) else {
            return;
        };
        let Some(token) = b.token_or_host(source).next() else {
            return;
        };
        let shot = b.shot(id);
        if let Some(target) = b.shot_target(id).filter(|&t| b.alive(t)) {
            if b.enabled_buffs(target, &self.mark, crate::engine::By::Anyone)
                .next()
                .is_none()
            {
                return;
            }
        } else {
            let u = b.unit(token);
            let [x, y, _] = shot.position;
            if !b.alive(token)
                || !u
                    .modes
                    .get(u.mode)
                    .and_then(|m| m.attack.as_ref())
                    .and_then(|a| b.ability_selector(a))
                    .is_some_and(|s| b.selector_contains(&s, (x, y), false))
            {
                return;
            }
        }
        let (board, by) = (shot.payload.board.clone(), shot.ability.clone());
        for buff in self.buffs.iter() {
            b.new_buff_from_boards(token, Some(source), buff, &board, None, by.as_ref());
        }
    }
}

#[derive(Debug)]
pub(crate) struct Scan {
    pub search: Option<Search>,
    pub interval: f32,
}
#[derive(Clone, Default)]
struct Scanning {
    selector: Option<SelectorRef>,
    timer: Option<crate::engine::PeriodicTimer>,
    hits: Vec<crate::engine::ObjectPtr>,
    limit: i32,
}
impl ProjectilePart for Scan {
    fn init_state(&self, own: &mut States) {
        own.add(Scanning::default());
    }
    // 2EBDA2C, 3E6EC4C: an immediate first search, with a new hit list for each launch.
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, _: &Aim) {
        let id = me.projectile;
        let selector = self.search.as_ref().map(|search| {
            let made = b.shot_part::<Scanning>(me).selector.clone();
            b.reset_shot_selector(id, made, search)
        });
        let period = b.fp(Some(&b.shot(id).payload.board), "interval", self.interval);
        let timer = period
            .above(Fp::default())
            .then(|| crate::engine::PeriodicTimer::new(period));
        *b.shot_part_mut(me) = Scanning {
            selector,
            timer,
            hits: Vec::new(),
            limit: b.shot(id).limit,
        };
    }
    // 2EBDCE4, 2EBDE5C, 2EBE27C: remember the allocation before hit callbacks, even on failure.
    fn tick(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        let id = me.projectile;
        if b.shot(id).reached {
            return;
        }
        let state = b.shot_part_mut::<Scanning>(me);
        let Some(selector) = state.selector.clone() else {
            return;
        };
        if !state.timer.as_mut().is_some_and(|t| t.update(dt)) {
            return;
        }
        let [x, y, _] = b.shot(id).position;
        let found = b
            .find_targets_at(&selector, (x, y), None)
            .unwrap_or_default();
        for target in found {
            let ptr = crate::engine::ObjectPtr::new(b, target);
            let state = b.shot_part_mut::<Scanning>(me);
            if !state.hits.contains(&ptr) && (state.hits.len() as i32) < state.limit {
                state.hits.push(ptr);
                b.hit_with(id, target, false);
            }
        }
        if let Some(timer) = &mut b.shot_part_mut::<Scanning>(me).timer {
            timer.restart();
        }
    }
}

/// SelectorHitBehaviour itself.
#[derive(Debug)]
pub(crate) struct Plain;
impl Choosing for Plain {}

#[derive(Debug)]
pub(crate) struct Selected<K> {
    pub own: Selects,
    pub kind: K,
}
impl<K: Choosing> Selected<K> {
    fn choose(&self, b: &mut BattleController, me: PartRef) {
        let [x, y, _] = b.shot(me.projectile).position;
        self.kind.choose(b, &self.own, me, (x, y));
    }
}
impl<K: Choosing> ProjectilePart for Selected<K> {
    fn init_state(&self, own: &mut States) {
        own.add(Selecting::default());
        self.kind.state(own);
    }
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, target: &Aim) {
        self.own.init(b, me);
        self.kind.init(b, me, target);
    }
    /// 2EBE74C.
    fn tick(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        let own = &self.own;
        if own.on_reach || own.on_stop || !own.passing && !b.shot(me.projectile).reached {
            return;
        }
        if !own.due(b, me, dt) {
            return;
        }
        if !b.shot_part::<Selecting>(me).used_up() {
            self.choose(b, me);
            b.shot_part_mut::<Selecting>(me).count += 1;
        }
        own.next(b, me);
    }
    fn reached(&self, b: &mut BattleController, me: PartRef) {
        if self.own.on_reach {
            self.choose(b, me);
        }
        self.kind.reached(b, me);
    }
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        if self.own.on_stop && !b.shot(me.projectile).eliminated {
            self.choose(b, me);
        }
    }
}

/// DistanceSelectorHitBehaviour: one search per tick for each further interval that it has come from its source.
#[derive(Debug)]
pub(crate) struct ByDistance {
    pub base: Selected<Plain>,
    /// `_distanceInterval` and `_distanceMax`.
    pub interval: Fp,
    pub most: Fp,
}
/// Init writes the board into the serialized fields, so the next flight without a value has that of the last one.
#[derive(Clone, Default)]
struct Travelled {
    interval: Fp,
    most: Fp,
    /// m_selectCount.
    count: i32,
}
impl ProjectilePart for ByDistance {
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Travelled {
            interval: self.interval,
            most: self.most,
            count: 0,
        });
    }
    /// 2EA4624.
    fn init(&self, b: &mut BattleController, me: PartRef, start: &Aim, target: &Aim) {
        self.base.init(b, me, start, target);
        let board = b.shot(me.projectile).payload.board.clone();
        let board = b.board(Some(&board));
        let (interval, most) = (board.number("dist_interval"), board.number("max_dist"));
        let own = b.shot_part_mut::<Travelled>(me);
        own.interval = interval.map_or(own.interval, Fp::from_float);
        own.most = most.map_or(own.most, Fp::from_float);
        own.count = 0;
    }
    /// 2EA47D0, instead of the clock of its base. Both comparisons are exact.
    fn tick(&self, b: &mut BattleController, me: PartRef, _: Fp) {
        let shot = b.shot(me.projectile);
        let [x, y, _] = shot.position;
        let (dx, dy) = (x - shot.source_at.0, y - shot.source_at.1);
        let distance = Fp::from_float((dx * dx + dy * dy).sqrt());
        let own = b.shot_part::<Travelled>(me);
        if distance >= own.most {
            b.stop_shot(me.projectile);
            return;
        }
        if distance < own.interval * Fp::from(own.count + 1) {
            return;
        }
        self.base.choose(b, me);
        b.shot_part_mut::<Travelled>(me).count += 1;
    }
    fn reached(&self, b: &mut BattleController, me: PartRef) {
        self.base.reached(b, me);
    }
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        self.base.stopped(b, me);
    }
}

#[derive(Debug)]
pub(crate) enum Marker {
    Target(i32),
    Area {
        env: String,
        range: Option<crate::engine::RangeData>,
        key: String,
        time: String,
        value: i32,
    },
}
#[derive(Clone, Default)]
struct Marked {
    tile: Option<GridPosition>,
    range: Option<crate::engine::RangeRef>,
}
impl ProjectilePart for Marker {
    fn init_state(&self, s: &mut States) {
        s.add(Marked::default());
    }
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, target: &Aim) {
        let mut state = Marked::default();
        match self {
            Self::Target(mask) => match *target {
                Aim::Tile(g) if b.on_map(g) && !b.tile_marked(g, *mask) => {
                    b.mark_grid(g, *mask);
                    state.tile = Some(g);
                }
                _ => {}
            },
            Self::Area {
                range: Some(data),
                key,
                ..
            } => {
                let range = b.shot_range(me.projectile, data, None);
                let board = b.board(Some(&b.shot(me.projectile).payload.board)).clone();
                b.reset_range(
                    &range,
                    &RangeOptions {
                        id: Some(key.as_str().into()),
                        radius: 0.,
                    },
                    &board,
                );
                state.range = Some(range);
            }
            _ => {}
        }
        *b.shot_part_mut(me) = state;
    }
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        if let (Self::Target(mask), Some(g)) = (self, b.shot_part_mut::<Marked>(me).tile.take()) {
            b.unmark_grid(g, *mask);
        }
    }
    fn reached(&self, b: &mut BattleController, me: PartRef) {
        let Self::Area {
            env, time, value, ..
        } = self
        else {
            return;
        };
        if let Some(r) = b.shot_part::<Marked>(me).range.as_ref() {
            let p = b.shot(me.projectile);
            let [x, y, _] = p.position;
            let t = b.fp(Some(&p.payload.board), time, 0.);
            for g in b.find_tiles_in_range(r, (x, y)) {
                b.mark_environment_tile(env, g, *value, t);
            }
        }
    }
}
/// TileSelectorHitBehaviour 2ECA464: tiles for the actions of HIT_TILE, or with `true` the one below it alone.
#[derive(Debug)]
pub(crate) struct Tiles(pub bool);
impl Choosing for Tiles {
    fn choose(&self, b: &mut BattleController, _: &Selects, me: PartRef, at: Vec2) {
        let tiles = if self.0 {
            let tile = GridPosition::from_vector_position(at.0, at.1);
            Vec::from_iter(b.on_map(tile).then_some(tile))
        } else {
            b.find_tiles_at(&Selects::selector(b, me), at)
        };
        for tile in tiles {
            b.run_shot_actions_on(me.projectile, ProjectileEvent::HitTile, tile);
        }
    }
}

/// SubProjectileToTileBeforeReachBehaviour 2EC7A68: another projectile to each tile that it comes to.
#[derive(Debug)]
pub(crate) struct OnNewTiles(pub Arc<ProjectileData>);
/// m_emittedTiles.
#[derive(Clone, Default)]
struct Emitted(Vec<GridPosition>);
impl ProjectilePart for OnNewTiles {
    fn init_state(&self, own: &mut States) {
        own.add(Emitted::default());
    }
    /// 2EC7998.
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, _: &Aim) {
        b.shot_part_mut::<Emitted>(me).0.clear();
    }
    fn tick(&self, b: &mut BattleController, me: PartRef, _: Fp) {
        let shot = b.shot(me.projectile);
        if shot.reached {
            return;
        }
        let [x, y, _] = shot.position;
        let at = GridPosition::from_vector_position(x, y);
        let seen = &mut b.shot_part_mut::<Emitted>(me).0;
        if seen.contains(&at) {
            return;
        }
        seen.push(at);
        if b.on_map(at) {
            b.launch(Launch {
                data: &self.0,
                from: Origin::Projectile(me.projectile),
                start: Aim::None,
                target: Aim::Tile(at),
            });
        }
    }
}

/// ScatteredProjectileHitBehaviour 2EBC940: another projectile for each target but the one that it flies to, with
/// `atk_scale_2` for the hit of an attack.
#[derive(Debug)]
pub(crate) struct Scattered(pub Arc<ProjectileData>);
#[derive(Clone, Default)]
struct Scatter {
    actions: ActionList,
    most: i32,
}
impl Choosing for Scattered {
    fn state(&self, own: &mut States) {
        own.add(Scatter::default());
    }
    /// 2EBBBE8.
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim) {
        let shot = b.shot(me.projectile);
        let mut actions = shot.payload.actions[ProjectileEvent::HitObject as usize].clone();
        let ability = shot.ability.as_ref().and_then(|own| own.lock(b)).cloned();
        let board = b.board(Some(&shot.payload.board));
        let scale = Fp::from_float(board.number("atk_scale_2").unwrap_or(0.));
        let most = board.int("max_target").unwrap_or(1) - 1;
        if let Some(a) = ability {
            actions = b.split_shot(&a, &actions, scale);
        }
        *b.shot_part_mut(me) = Scatter { actions, most };
    }
    fn choose(&self, b: &mut BattleController, _: &Selects, me: PartRef, at: Vec2) {
        let id = me.projectile;
        let trace = b.shot_target(id);
        let Scatter { actions, most } = b.shot_part::<Scatter>(me).clone();
        let found = Selects::find(b, me, at).into_iter();
        let found: Vec<_> = found.filter(|&target| Some(target) != trace).collect();
        for target in found.into_iter().take(most.max(0) as usize) {
            let target = b.hit_mount(target);
            let Some(child) = b.launch(Launch {
                data: &self.0,
                from: Origin::Projectile(id),
                start: Aim::None,
                target,
            }) else {
                return;
            };
            b.register_actions(child, ProjectileEvent::HitObject, &actions, false, false);
        }
    }
}
