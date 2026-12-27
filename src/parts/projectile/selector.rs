//! SelectorHitBehaviour (cs 1004966) and those of its classes that keep its clock: a projectile that looks for its
//! targets itself. A bounce is in `bounce`.
use crate::engine::action::ActionList;
use crate::engine::projectile::{Launch, Origin, ProjectilePart};
use crate::engine::{BattleController, Fp, InstanceId, RangeOptions, Search, SelectorRef};
use crate::entity::{Aim, MountKind, PartRef, ProjectileData, ProjectileEvent, States};
use crate::math::Vec2;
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
    fn find(b: &mut BattleController, me: PartRef, at: Vec2) -> Vec<InstanceId> {
        let found = b.find_targets_at(&Self::selector(b, me), at, None);
        let found = found.unwrap_or_default();
        b.shot_selects(me.projectile, found.len());
        found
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
    fn init(&self, _: &mut BattleController, _: PartRef) {}
    fn triggered(&self, _: &mut BattleController, _: &Selects, _: PartRef) {}
    /// DoSelectTargetToHit, here 2EBD0C0.
    fn choose(&self, b: &mut BattleController, own: &Selects, me: PartRef, at: Vec2) {
        for target in Selects::find(b, me, at) {
            own.deal(b, me, target, false);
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
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, _: &Aim) {
        self.own.init(b, me);
        self.kind.init(b, me);
    }
    fn triggered(&self, b: &mut BattleController, me: PartRef) {
        self.kind.triggered(b, &self.own, me);
    }
    /// 2EBE74C.
    fn tick(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        let own = &self.own;
        if own.on_reach || own.on_stop || !own.passing && !b.shot(me.projectile).reached {
            return;
        }
        let Some((_, left)) = &mut b.shot_part_mut::<Selecting>(me).timer else {
            return;
        };
        let zero = Fp::from(0);
        *left = *left - dt;
        let due = match own.tolerant {
            true => left.at_most(zero),
            false => *left <= zero,
        };
        if !due {
            return;
        }
        *left = zero;
        if !b.shot_part::<Selecting>(me).used_up() {
            self.choose(b, me);
            b.shot_part_mut::<Selecting>(me).count += 1;
        }
        let state = b.shot_part_mut::<Selecting>(me);
        if state.used_up() {
            state.timer = None;
            if own.stops_when_used {
                b.stop_shot(me.projectile);
            }
        } else if let Some((period, left)) = &mut state.timer {
            *left = *period;
        }
    }
    fn reached(&self, b: &mut BattleController, me: PartRef) {
        if self.own.on_reach {
            self.choose(b, me);
        }
    }
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        if self.own.on_stop && !b.shot(me.projectile).eliminated {
            self.choose(b, me);
        }
    }
}

/// WangStoneHitBehaviour 2ECD5D8, 2ECE284. Explosion selection is made after the trigger actions.
#[derive(Debug)]
pub(crate) struct Stone {
    pub root: bool,
    pub explode: [Option<Search>; 3],
}
#[derive(Default, Clone)]
struct StoneState {
    targets: [Option<SelectorRef>; 3],
    target: Option<crate::engine::ObjectPtr>,
}
impl Choosing for Stone {
    fn state(&self, s: &mut States) {
        s.add(StoneState::default());
    }
    fn init(&self, b: &mut BattleController, me: PartRef) {
        let targets = std::array::from_fn(|i| {
            self.explode[i]
                .as_ref()
                .map(|search| b.reset_shot_selector(me.projectile, None, search))
        });
        *b.shot_part_mut(me) = StoneState {
            targets,
            target: None,
        };
    }
    fn choose(&self, b: &mut BattleController, _: &Selects, me: PartRef, at: Vec2) {
        let g = GridPosition::from_vector_position(at.0, at.1);
        if let Some(id) = Selects::find(b, me, at)
            .into_iter()
            .find(|&id| !self.root || b.root_tile(id) == Some(g))
        {
            b.shot_part_mut::<StoneState>(me).target = Some(crate::engine::ObjectPtr::new(b, id));
            b.trigger_shot(me.projectile);
        }
    }
    fn triggered(&self, b: &mut BattleController, own: &Selects, me: PartRef) {
        let p = b.shot(me.projectile);
        if p.stopped {
            return;
        }
        let bb = b.board(Some(&p.payload.board));
        let [x, y, _] = p.position;
        let i = match (bb.truth("is_row"), bb.truth("is_col")) {
            (Some(true), Some(true)) => 2,
            (_, Some(true)) => 1,
            _ => 0,
        };
        let state = b.shot_part::<StoneState>(me);
        let Some(selector) = state.targets[i].clone() else {
            return;
        };
        let first = state.target.and_then(|t| t.lock(b));
        let mut found = b
            .find_targets_at(&selector, (x, y), None)
            .unwrap_or_default();
        if let Some(id) = first.filter(|id| !found.contains(id)) {
            found.push(id);
        }
        for id in found {
            own.deal(b, me, id, false);
        }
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
                    b.mark_grid(g, *mask, Fp::from(-1));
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
        if let Some(r) = b
            .shot_part::<Marked>(me)
            .range
            .as_ref()
            .filter(|_| b.env_board(env).is_some())
        {
            let p = b.shot(me.projectile);
            let [x, y, _] = p.position;
            let t = b.fp(Some(&p.payload.board), time, 0.);
            for g in b.find_tiles_in_range(r, (x, y)) {
                b.mark_grid(g, *value, t);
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
    fn init(&self, b: &mut BattleController, me: PartRef) {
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
            let target = b.aim_at(target, MountKind::HIT);
            let child = b.launch(Launch {
                data: &self.0,
                from: Origin::Projectile(id),
                start: Aim::None,
                target,
            });
            b.register_actions(child, ProjectileEvent::HitObject, &actions, false, false);
        }
    }
}
