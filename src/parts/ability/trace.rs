//! TraceTargetAbility (cs 1126876) and what it has from BaseTraceTargetAbility (cs 265258): an enemy leaves its route
//! for a place from which it can attack whom it has chosen, or for a tile alone. SimpleTraceTargetAbility (cs 1023650)
//! only follows whom it is cast on.
use super::passive::Passive;
use crate::engine::ability::{AbilityClass, BuffList, Channel};
use crate::engine::{
    Arg, BattleController, BattleEvent, Fp, InstanceId, Listener, ObjectPtr, RangeOptions, Routine,
    SelectorRef, wait_for_fixed_seconds,
};
use crate::entity::cursor::At;
use crate::entity::{
    AbilityRef, Assignment, Effects, Finished, SelectorId, States, TargetSource, Targeting,
};
use crate::math::{DIRECTIONS, Vec2, within};
use crate::stage::GridPosition;
use crate::stage::map::FOUR;
use std::sync::Arc;

mod priority;
pub(super) use priority::Priority;

#[derive(Clone, Debug)]
pub(crate) struct TraceTarget {
    /// `_searchCoolDown`: it does not search by itself unless this is above 0.
    pub period: Fp,
    /// `_enableTraceTarget` and `_enableForceTraceTile`, with which it begins.
    pub targets: bool,
    pub tiles: bool,
    /// `_traceRandomOffset`: how far beside the place it can go.
    pub random: Vec2,
    /// `_forceTraceTarget`: it does not ask whether it can reach the tile.
    pub forced: bool,
    /// `_priorTraceHeightType`: whether it prefers somebody on the highland, or on the lowland.
    pub prior: Option<bool>,
    /// `_traceTileSelector`: the places around whom it has chosen.
    pub places: Option<SelectorId>,
    /// `_useHostTarget`: it takes whom its host would attack.
    pub by_host: bool,
    /// `_minTargetSeletorRange` and `_minTileSeletorRange`.
    pub least_target: f32,
    pub least_tile: f32,
    /// `_traceEnemy`: whom it cannot attack must be an enemy, not somebody who can block it.
    pub enemies: bool,
    /// `_updateTwiceIfTraceTargetIsNull`.
    pub twice: bool,
    pub reached: BuffList,
}
#[derive(Clone)]
struct Tracing {
    /// m_enableTrace, m_enableTraceTarget and m_enableTraceTile.
    on: bool,
    targets: bool,
    tiles: bool,
    // Only TraceTargetAbility participates in AdvancedSelectorInSandbox's CanTargetBeTraced.
    trace_enemy: Option<bool>,
    target: Option<ObjectPtr>,
    tile: Option<GridPosition>,
    /// m_tileSelectorRange.
    tile_radius: f32,
    /// m_host.
    host: Option<ObjectPtr>,
    /// isTriggered: it has given its `_reachedBuffs` for this target.
    given: bool,
    listeners: Vec<(BattleEvent, Listener)>,
}
impl Tracing {
    fn new(targets: bool, tiles: bool) -> Self {
        Self {
            on: true,
            targets,
            tiles,
            trace_enemy: None,
            target: None,
            tile: None,
            tile_radius: 0.,
            host: None,
            given: false,
            listeners: Vec::new(),
        }
    }
}

fn own<'b>(b: &'b BattleController, a: &AbilityRef) -> &'b Tracing {
    b.ability(a).own.get()
}
fn own_mut<'b>(b: &'b mut BattleController, a: &AbilityRef) -> &'b mut Tracing {
    b.ability_mut(a).own.get_mut()
}
/// traceTarget, as long as it is one.
fn target(b: &BattleController, a: &AbilityRef) -> Option<InstanceId> {
    own(b, a).target?.lock(b)
}
/// Enemy.traceTarget 2B7DB74 / BaseTraceTargetAbility.traceTarget 30BC548.
pub(in crate::parts) fn current(b: &BattleController, owner: InstanceId) -> Option<InstanceId> {
    let a = b.enemy(owner).tracer.as_ref()?;
    if b.ability(a).own.find::<Followed>().is_some() {
        SimpleTrace::target(b, a)
    } else {
        target(b, a)
    }
}
/// hasTraceTarget 30BC78C.
pub(in crate::parts) fn has_target(b: &BattleController, a: &AbilityRef) -> bool {
    target(b, a).is_some_and(|id| b.alive(id)) && own(b, a).tile.is_some()
}
/// The setters of BaseTraceTargetAbility.
#[derive(Clone, Copy, Debug)]
pub(in crate::parts) enum Switch {
    /// SetEnableTrace 30B8080.
    Whole,
    /// SetEnableTraceTarget 30BCB40.
    Targets,
    /// SetEnableTraceTile 30BCBC0.
    Tiles,
}
pub(in crate::parts) fn enable(b: &mut BattleController, a: &AbilityRef, what: Switch, on: bool) {
    let own = own_mut(b, a);
    *match what {
        Switch::Whole => &mut own.on,
        Switch::Targets => &mut own.targets,
        Switch::Tiles => &mut own.tiles,
    } = on;
}
/// MarkTraceReached 30BCA40.
pub(in crate::parts) fn mark_reached(b: &mut BattleController, a: &AbilityRef) {
    let at = cursor(b, a);
    b.cursor_mut(at).marked = true;
}
#[cfg(test)]
pub(in crate::parts) fn follow(b: &mut BattleController, a: &AbilityRef, id: InstanceId) {
    own_mut(b, a).target = Some(ObjectPtr::new(b, id));
}
/// enableTraceTarget 3102FD8.
fn traces(b: &BattleController, a: &AbilityRef) -> bool {
    let (own, owner) = (own(b, a), b.ability(a).owner.lock(b));
    own.targets && owner.is_some_and(|id| b.unit(id).can_attack()) && own.on
}
/// enableForceTraceTile 30B6B48.
fn takes_tiles(b: &BattleController, a: &AbilityRef) -> bool {
    let own = own(b, a);
    own.tiles && own.on
}
/// tracePositionCursor 30BC634.
fn cursor(b: &mut BattleController, a: &AbilityRef) -> At {
    let id = b.ability_owner(a);
    b.trace_cursor_of(id)
}
/// RegisterTraceTile 30B7610: with `forced` it does not ask whether it can reach the tile.
fn register_tile(
    b: &mut BattleController,
    a: &AbilityRef,
    tile: GridPosition,
    random: Vec2,
    forced: bool,
) -> bool {
    let at = cursor(b, a);
    let mode = b.enemy(at.id).motion();
    if own(b, a).tile != Some(tile) || b.cursor(at).data.mode != mode {
        let route = b.trace_route(tile, mode, false);
        // CheckReachable 2983090 of the tile itself.
        if !forced && !b.route_leads(&route, tile) {
            return false;
        }
        own_mut(b, a).tile = Some(tile);
        b.change_route(at, route);
        b.reset_reached_offset(at, random);
    }
    if !forced && !b.trace_leads(at) {
        return false;
    }
    if b.cursor(at).marked {
        b.reset_reached_offset(at, random);
    }
    true
}
/// The selector `selector` takes `id` by itself (_SelectorVerifyTarget 31059BC).
fn takes(b: &mut BattleController, selector: &SelectorRef, id: InstanceId) -> bool {
    let class = b.selector(selector).class.clone();
    class.verify_target(b, selector, &mut vec![id])
}
/// _CanUseAttack 3105750.
fn attacks(b: &mut BattleController, a: &AbilityRef, id: InstanceId) -> bool {
    let owner = b.ability_owner(a);
    if b.raw_channel(owner, Channel::Attack).is_none() {
        return false;
    }
    let selector = b.mode_selector(owner);
    selector.is_some_and(|selector| takes(b, &selector, id))
}
/// Enemy.CheckTargetInAttackRange 2B8E2A4.
fn in_reach(b: &BattleController, owner: InstanceId, id: InstanceId) -> bool {
    let selector = b.mode_selector(owner);
    selector.is_some_and(|selector| b.selector_holds(&selector, id))
}

impl TraceTarget {
    fn places(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        id: InstanceId,
    ) -> Vec<GridPosition> {
        let Some(key) = self.places else {
            return Vec::new();
        };
        let selector = b.unit(b.ability_owner(a)).selectors[key.0].clone();
        let [x, y, _] = b.root_position(id);
        b.find_tiles_at(&selector, (x, y))
    }

    fn register_tile(&self, b: &mut BattleController, a: &AbilityRef, tile: GridPosition) -> bool {
        register_tile(b, a, tile, self.random, self.forced)
    }
    /// CanTargetBeTraced 3104BA8.
    pub(in crate::parts) fn can_trace(
        b: &mut BattleController,
        a: &AbilityRef,
        id: InstanceId,
    ) -> bool {
        let Some(enemies) = b
            .ability(a)
            .own
            .find::<Tracing>()
            .and_then(|own| own.trace_enemy)
        else {
            return true; // 2B1DA94: other classes do not filter.
        };
        if !b.alive(id) || !traces(b, a) {
            return false;
        }
        if attacks(b, a, id) {
            return true;
        }
        let owner = b.ability_owner(a);
        let Some(combat) = b.raw_channel(owner, Channel::Combat) else {
            return false;
        };
        if let Some(selector) = b.ability_selector(&combat) {
            if !takes(b, &selector, id) {
                return false;
            }
        }
        if enemies || b.is_enemy(id) {
            return enemies && b.is_enemy(id);
        }
        b.blockable(id, owner) && b.has_block_room(id, owner)
    }
    /// UpdateTraceTargetRoute 310444C.
    fn lead_to(&self, b: &mut BattleController, a: &AbilityRef, id: InstanceId) -> bool {
        if !Self::can_trace(b, a, id) {
            return false;
        }
        let owner = b.ability_owner(a);
        if !attacks(b, a, id) {
            let tile = b.root_tile(id);
            return b.raw_channel(owner, Channel::Combat).is_some()
                && tile.is_some_and(|tile| self.register_tile(b, a, tile));
        }
        if in_reach(b, owner, id) {
            let tile = b.root_tile(owner);
            if tile.is_some_and(|tile| self.register_tile(b, a, tile)) {
                let at = cursor(b, a);
                b.cursor_mut(at).marked = true;
                return true;
            }
        }
        let places = self.places(b, a, id);
        places
            .into_iter()
            .any(|tile| self.register_tile(b, a, tile))
    }
    /// RegisterTraceTarget 3103F70.
    fn register(&self, b: &mut BattleController, a: &AbilityRef, id: Option<InstanceId>) -> bool {
        let Some(id) = id else {
            own_mut(b, a).target = None;
            return false;
        };
        let again = self.twice && own(b, a).target.is_none();
        if self.lead_to(b, a, id) {
            own_mut(b, a).target = Some(ObjectPtr::new(b, id));
            if again {
                self.lead_to(b, a, id);
            }
        }
        own(b, a).target.is_some()
    }
}
/// IsTraceTileReachable 3105B44, 30EE3D0.
fn tile_leads(b: &mut BattleController, a: &AbilityRef) -> bool {
    let owner = b.ability_owner(a);
    if !b.uses_trace_cursor(owner) {
        return false;
    }
    let at = cursor(b, a);
    let Some(tile) = own(b, a).tile else {
        return false;
    };
    let own = b.cursor(at);
    own.data.mode == b.enemy(owner).motion() && b.route_leads(&own.route, tile) && b.trace_leads(at)
}
impl TraceTarget {
    /// CheckCurrentTraceTarget 3105D70.
    fn still_fits(&self, b: &mut BattleController, a: &AbilityRef) -> bool {
        let Some(id) = target(b, a) else {
            return false;
        };
        if !Self::can_trace(b, a, id) || !tile_leads(b, a) {
            return false;
        }
        let owner = b.ability_owner(a);
        let tile = own(b, a).tile.expect("it leads there");
        if !attacks(b, a, id) {
            return b.raw_channel(owner, Channel::Combat).is_some()
                && b.root_tile(id) == Some(tile);
        }
        let at = cursor(b, a);
        if in_reach(b, owner, id) {
            b.cursor_mut(at).marked = true;
            return true;
        }
        !b.is_at_exit(at) && self.places(b, a, id).contains(&tile)
    }
    /// SearchTraceTarget 3106058.
    fn search(&self, b: &mut BattleController, a: &AbilityRef) -> Option<InstanceId> {
        if let Some(host) = self.host(b, a).filter(|_| self.by_host) {
            let attack = b.raw_channel(host, Channel::Attack);
            if let Some(selector) = attack.and_then(|attack| b.ability_selector(&attack)) {
                let found = b.find_targets(&selector).unwrap_or_default();
                let found: Vec<_> = found.iter().map(|&id| ObjectPtr::new(b, id)).collect();
                b.ability_mut(a).cast.targets = found;
                if let Some(first) = b.ability(a).cast.targets.first() {
                    return first.lock(b);
                }
            }
        }
        let found = b.update_targets(a, false);
        let first = b.ability(a).cast.targets.first().filter(|_| found);
        first.and_then(|first| first.lock(b))
    }
    /// host 31030C8.
    fn host(&self, b: &mut BattleController, a: &AbilityRef) -> Option<InstanceId> {
        if let Some(host) = own(b, a).host.and_then(|host| host.lock(b)) {
            return Some(host);
        }
        let uid = b.enemy(b.ability_owner(a)).host_uid;
        let mut all = b.tables().of_type(false).iter().copied();
        let host = all.find(|&id| b.instance_uid(id) == uid)?;
        own_mut(b, a).host = Some(ObjectPtr::new(b, host));
        Some(host)
    }
    /// UpdateTraceTarget 3103BE4.
    fn update(&self, b: &mut BattleController, a: &AbilityRef) -> bool {
        if takes_tiles(b, a) && !tile_leads(b, a) {
            own_mut(b, a).tile = None;
            return false;
        }
        if !traces(b, a) {
            self.register(b, a, None);
            return false;
        }
        if has_target(b, a) && !self.still_fits(b, a) {
            self.register(b, a, None);
        }
        if !has_target(b, a) {
            let found = self.search(b, a);
            self.register(b, a, found);
        }
        own(b, a).target.is_some()
    }

    /// _OnCharacterLocate 3104144.
    fn on_locate(&self, b: &mut BattleController, a: &AbilityRef, id: InstanceId) {
        if !traces(b, a) {
            return;
        }
        let Some(selector) = b.ability_selector(a) else {
            return;
        };
        if let Some(prior) = self.prior.filter(|_| has_target(b, a)) {
            let now = target(b, a).expect("it has one");
            let high = |b: &BattleController, id| {
                b.root_tile(id).is_some_and(|tile| b.map().highland(tile))
            };
            if high(b, now) != prior
                && high(b, id) == prior
                && b.selector_holds(&selector, id)
                && self.lead_to(b, a, id)
            {
                self.register(b, a, Some(id));
            }
        }
        self.try_new(b, a, &selector, id);
    }
    fn try_new(&self, b: &mut BattleController, a: &AbilityRef, by: &SelectorRef, id: InstanceId) {
        if !has_target(b, a) && b.selector_holds(by, id) && self.lead_to(b, a, id) {
            self.register(b, a, Some(id));
        }
    }
    /// _OnCharacterFinish 31047C8.
    fn on_leave(&self, b: &mut BattleController, a: &AbilityRef, id: InstanceId) {
        if traces(b, a) && own(b, a).target == Some(ObjectPtr::new(b, id)) {
            self.register(b, a, None);
        }
    }
    /// _OnCharacterChanged 3104950.
    fn on_reborn(&self, b: &mut BattleController, a: &AbilityRef, id: InstanceId) {
        if !traces(b, a) {
            return;
        }
        if !has_target(b, a) {
            if let Some(selector) = b.ability_selector(a) {
                self.try_new(b, a, &selector, id);
            }
        } else if target(b, a) == Some(id) && !Self::can_trace(b, a, id) {
            self.register(b, a, None);
        }
    }
}

fn detach_tracer(b: &mut BattleController, a: &AbilityRef) {
    Passive.detached(b, a);
    if let Some(owner) = b.ability(a).owner.lock(b) {
        b.enemy_mut(owner).tracer = None;
    }
    for (event, listener) in std::mem::take(&mut own_mut(b, a).listeners) {
        b.events.forget(event, &listener);
    }
}

impl AbilityClass for TraceTarget {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn init_state(&self, own: &mut States) {
        own.add(Tracing::new(self.targets, self.tiles));
    }
    fn cooldown(&self, _: &BattleController, _: &AbilityRef) -> Fp {
        self.period
    }
    fn target_source(&self, _: &BattleController, _: &AbilityRef) -> TargetSource {
        TargetSource::Owner
    }
    fn allows_no_target(&self, _: &BattleController, _: &AbilityRef) -> bool {
        false
    }
    /// usingTraceCursor 31031E4.
    fn trace_cursor(&self, b: &BattleController, a: &AbilityRef) -> Option<bool> {
        let own = own(b, a);
        let uses = || has_target(b, a) && traces(b, a) || takes_tiles(b, a) && own.tile.is_some();
        own.on.then(uses)
    }

    /// DoSetData 30BC964 and 3105018.
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        Passive.set_data(b, a, owner, data);
        if let Some(key) = self.places {
            let selector = b.unit(owner).selectors[key.0].clone();
            b.read_selector_board(&selector, &data.board);
        }
        let prefab = &b.enemy(owner).data;
        let board = b.board(Some(&b.ability(a).board));
        let range = self.least_tile.max(prefab.range_radius);
        let tile_radius = board.number("range_radius").unwrap_or(range);
        let range = self.least_target.max(prefab.view_radius);
        let radius = board.number("view_radius").unwrap_or(range);
        b.ability_mut(a).range.radius = radius;
        let on = own(b, a).on;
        let own = own_mut(b, a);
        *own = Tracing {
            on,
            targets: self.targets,
            tiles: self.tiles,
            trace_enemy: Some(self.enemies),
            target: None,
            tile: None,
            tile_radius,
            host: None,
            given: own.given,
            listeners: std::mem::take(&mut own.listeners),
        };
    }
    /// 310532C: the selector of the tiles has a radius of its own.
    fn reset(&self, b: &mut BattleController, a: &AbilityRef) {
        if let Some(key) = self.places {
            let selector = b.unit(b.ability_owner(a)).selectors[key.0].clone();
            let own = b.targeting(a);
            let range = RangeOptions {
                radius: self::own(b, a).tile_radius,
                ..own.range
            };
            b.reset_selector(&selector, &Targeting { range, ..own }, None);
        }
        own_mut(b, a).given = false;
        Passive.reset(b, a);
    }

    /// 31032FC.
    fn attached(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.attached(b, a);
        let owner = b.ability_owner(a);
        b.enemy_mut(owner).tracer = Some(a.clone());
        type On = fn(&TraceTarget, &mut BattleController, &AbilityRef, InstanceId);
        let heard: [(BattleEvent, On); 3] = [
            (BattleEvent::CharacterLocate, Self::on_locate),
            (BattleEvent::RallypointReborn, Self::on_reborn),
            (BattleEvent::UnitFinish, Self::on_leave),
        ];
        for (event, act) in heard {
            let (class, me) = (self.clone(), a.clone());
            let listener: Listener =
                Arc::new(move |b: &mut BattleController, (id, _): (_, Arg)| {
                    act(&class, b, &me, id.expect("it has a unit"));
                });
            b.events.listen(event, false, &listener);
            own_mut(b, a).listeners.push((event, listener));
        }
    }
    /// 31034F8.
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        detach_tracer(b, a);
    }

    /// 3103DF0.
    fn cast_on(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        target: Option<InstanceId>,
        _: Option<Finished>,
        _: bool,
    ) -> bool {
        traces(b, a) && self.register(b, a, target)
    }
    /// 31036F4: a tile by chance, or else somebody.
    fn cast_direct(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        _: Option<Finished>,
        _: bool,
    ) -> bool {
        let owner = b.ability(a).owner.lock(b);
        let Some(owner) = owner.filter(|&owner| b.alive(owner)) else {
            return false;
        };
        if takes_tiles(b, a) {
            let mut tiles = self.places(b, a, owner);
            let count = tiles.len();
            b.random_imp().shuffle(&mut tiles, count);
            if tiles.into_iter().any(|tile| self.register_tile(b, a, tile)) {
                own_mut(b, a).given = false;
                return true;
            }
        }
        if traces(b, a) && self.update(b, a) {
            own_mut(b, a).given = false;
        }
        true
    }

    /// 31054B8, then CheckReached 31055C0.
    fn tick_ability(&self, b: &mut BattleController, a: &AbilityRef, dt: Fp) {
        Passive.tick_ability(b, a, dt);
        let timer = b.ability(a).cooldown;
        if timer.period.above(Fp::from(0)) && timer.ready() {
            self.update(b, a);
            b.ability_mut(a).cooldown.restart();
        }
        let at = cursor(b, a);
        if !b.is_at_exit(at) || own(b, a).given {
            return;
        }
        for data in self.reached.iter() {
            own_mut(b, a).given = true;
            b.give_ability_buff(a, at.id, data);
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct SimpleTrace {
    /// `_searchCoolDown`.
    pub period: Fp,
    pub targets: bool,
    pub random: Vec2,
    pub forced: bool,
    /// `_updateDistSqrEps`: how far the target goes before it looks for the way again.
    pub eps: Fp,
    /// `_stopAffectIfInSqrEps`: it lets the target go as near as that.
    pub stops_near: bool,
    /// `_findNearbyReachableTile`: beside a target that it cannot reach will do.
    pub nearby: bool,
    /// `_disableWhenReached`, `_reachedThreshold` and `_buffsWhenReachedTarget`.
    pub reached: Option<(f32, BuffList)>,
    /// `_dontUpdateTargetOnTick`.
    pub still: bool,
}
#[derive(Clone, Copy)]
struct Followed {
    /// m_lastMapPosition: where the target was when it found the way.
    last: Vec2,
    /// m_tracePositionCursor: it has asked for the cursor of its enemy.
    cursor: bool,
    /// Which object the target is.
    object: u32,
}
fn distance(a: Vec2, b: Vec2) -> Fp {
    let [x, y] = [(a.0, b.0), (a.1, b.1)].map(|(a, b)| Fp::from_float(a) - Fp::from_float(b));
    x * x + y * y
}

impl SimpleTrace {
    /// 30FF848.
    fn traces(b: &BattleController, a: &AbilityRef) -> bool {
        let own = own(b, a);
        own.targets && own.on
    }
    /// m_traceTarget is an object itself (3100194, 30BC548). One that comes back out of its pool is still the target.
    fn target(b: &BattleController, a: &AbilityRef) -> Option<InstanceId> {
        let target = own(b, a).target?;
        let id = target
            .lock(b)
            .or_else(|| b.unit_of(b.ability(a).own.get::<Followed>().object));
        id.filter(|&id| b.alive(id))
    }
    /// _CleanTraceTarget 30FFCB4.
    fn clean(b: &mut BattleController, a: &AbilityRef) {
        let own = own_mut(b, a);
        (own.tile, own.target, own.targets) = (None, None, false);
        let followed = b.ability_mut(a).own.get_mut::<Followed>();
        let held = std::mem::take(&mut followed.cursor);
        if held && b.ability(a).owner.lock(b).is_some() {
            let at = cursor(b, a);
            b.cursor_mut(at).marked = true;
        }
    }
    /// _TryUpdateTraceTargetRoute 30FFE38. The offset is no draw (297CDA0), but a new way draws another one.
    fn lead_to(&self, b: &mut BattleController, a: &AbilityRef, id: InstanceId) -> bool {
        let owner = b.ability_owner(a);
        let Some(mut tile) = b.root_tile(id) else {
            return false;
        };
        let (grid, [x, y, _]) = (b.grid(id), b.root_position(id));
        let center = grid.center();
        let mut offset = (x - center.0, y - center.1);
        let (mode, start) = (b.enemy(owner).motion(), b.grid(owner));
        let far = |to| b.stage().path_distance(mode, to, start, 0);
        if self.nearby && far(tile).is_none() {
            let mut least = i32::MAX;
            for (way, (row, col)) in DIRECTIONS.into_iter().zip(FOUR) {
                let beside = GridPosition {
                    row: grid.row + row,
                    col: grid.col + col,
                };
                let there = b.map().contains(beside).then(|| far(beside)).flatten();
                if let Some(distance) = there.filter(|&distance| distance < least) {
                    (least, tile) = (distance, beside);
                    offset = (way.0 * -0.25, way.1 * -0.25);
                }
            }
        }
        b.ability_mut(a).own.get_mut::<Followed>().cursor = true;
        let at = cursor(b, a);
        b.set_reached_offset(at, offset);
        let leads = register_tile(b, a, tile, self.random, self.forced);
        if leads {
            own_mut(b, a).target = Some(ObjectPtr::new(b, id));
            let object = b.unit(id).object;
            b.ability_mut(a).own.get_mut::<Followed>().object = object;
        }
        leads
    }
    /// _UpdateTraceTarget 3100320.
    fn update(&self, b: &mut BattleController, a: &AbilityRef) {
        let Some(id) = Self::target(b, a) else {
            return Self::clean(b, a);
        };
        let place = |b: &BattleController, id| {
            let [x, y, _] = b.root_position(id);
            (x, y)
        };
        let at = place(b, id);
        if distance(at, b.ability(a).own.get::<Followed>().last).above(self.eps) {
            if !self.lead_to(b, a, id) {
                return Self::clean(b, a);
            }
            b.ability_mut(a).own.get_mut::<Followed>().last = at;
        }
        let owner = b.ability_owner(a);
        if self.stops_near && distance(place(b, owner), at).at_most(self.eps) {
            b.stop_affect(a);
        }
    }
    /// _CheckReached 310070C.
    fn check_reached(&self, b: &mut BattleController, a: &AbilityRef) {
        let owner = b.ability_owner(a);
        let (Some((near, buffs)), Some(tile)) = (&self.reached, own(b, a).tile) else {
            return;
        };
        if within(tile.center(), b.enemy(owner).map_position(), *near) {
            for data in buffs.iter() {
                b.give_ability_buff(a, owner, data);
            }
            Self::clean(b, a);
        }
    }
}

impl AbilityClass for SimpleTrace {
    fn init_state(&self, own: &mut States) {
        own.add(Tracing::new(self.targets, false));
        own.add(Followed {
            last: (-1., -1.),
            cursor: false,
            object: 0,
        });
    }
    fn cooldown(&self, _: &BattleController, _: &AbilityRef) -> Fp {
        self.period
    }
    fn target_source(&self, _: &BattleController, _: &AbilityRef) -> TargetSource {
        TargetSource::Owner
    }
    /// 30FF9F8: neither the cooldown nor whom it follows keeps it from another cast.
    fn ready(&self, b: &BattleController, a: &AbilityRef) -> bool {
        b.ability(a).attached
    }
    /// 30FF934.
    fn affecting(&self, b: &BattleController, a: &AbilityRef) -> bool {
        Self::traces(b, a) && Self::target(b, a).is_some() && own(b, a).tile.is_some()
    }
    /// 30BC408.
    fn trace_cursor(&self, b: &BattleController, a: &AbilityRef) -> Option<bool> {
        let own = own(b, a);
        own.on.then_some(own.tile.is_some())
    }

    /// 30BC964.
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        b.common_set_ability_data(a, owner, data);
        let own = own_mut(b, a);
        (own.tile, own.target, own.targets) = (None, None, self.targets);
        b.ability_mut(a).own.get_mut::<Followed>().cursor = false;
    }
    /// 30FFA64.
    fn attached(&self, b: &mut BattleController, a: &AbilityRef) {
        b.standard_attached(a);
        let owner = b.ability_owner(a);
        b.enemy_mut(owner).tracer = Some(a.clone());
        b.ability_mut(a).own.get_mut::<Followed>().last = (-1., -1.);
    }
    /// 30FFB14.
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        b.stop_affect(a);
        b.standard_detached(a);
        if let Some(owner) = b.ability(a).owner.lock(b) {
            b.enemy_mut(owner).tracer = None;
        }
    }
    /// 30FFBAC: it does not end a cast.
    fn stop_affect(&self, b: &mut BattleController, a: &AbilityRef) {
        if b.affecting(a) {
            b.behaviours(a, |b, class, i| class.stop_affect(b, a, i));
        }
        Self::clean(b, a);
    }

    /// 30BCC8C and 30BCD78: one step each.
    fn wait_predelay(&self, _: &mut BattleController, _: &AbilityRef) -> Routine {
        wait_for_fixed_seconds(0.)
    }
    fn wait_postdelay(&self, _: &mut BattleController, _: &AbilityRef) -> Routine {
        wait_for_fixed_seconds(0.)
    }
    /// 30FFD68.
    fn cast_on_target(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        target: Option<InstanceId>,
        _: &Effects,
    ) {
        if target.is_some_and(|id| self.lead_to(b, a, id)) {
            own_mut(b, a).targets = true;
        } else {
            Self::clean(b, a);
        }
    }
    /// 31001D8.
    fn tick_ability(&self, b: &mut BattleController, a: &AbilityRef, dt: Fp) {
        b.standard_tick(a, dt);
        let timer = b.ability(a).cooldown;
        let due = timer.period.above(Fp::from(0)) && timer.ready();
        if !self.still && Self::traces(b, a) && due {
            self.update(b, a);
            self.check_reached(b, a);
            b.ability_mut(a).cooldown.restart();
        }
    }
}
