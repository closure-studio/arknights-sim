//! TraceTargetAbility (cs 1126876) and what it has from BaseTraceTargetAbility (cs 265258): an enemy leaves its route
//! for a place from which it can attack whom it has chosen, or for a tile alone.
use super::passive::Passive;
use crate::engine::ability::{AbilityClass, BuffList, Channel};
use crate::engine::{
    Arg, BattleController, BattleEvent, Fp, InstanceId, Listener, ObjectPtr, RangeOptions,
    SelectorRef,
};
use crate::entity::cursor::At;
use crate::entity::{
    AbilityRef, Assignment, Finished, SelectorId, States, TargetSource, Targeting,
};
use crate::math::Vec2;
use crate::stage::GridPosition;
use std::sync::Arc;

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
/// hasTraceTarget 30BC78C.
fn has_target(b: &BattleController, a: &AbilityRef) -> bool {
    target(b, a).is_some_and(|id| b.alive(id)) && own(b, a).tile.is_some()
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

    /// RegisterTraceTile 30B7610.
    fn register_tile(&self, b: &mut BattleController, a: &AbilityRef, tile: GridPosition) -> bool {
        let at = cursor(b, a);
        let mode = b.enemy(at.id).motion();
        if own(b, a).tile != Some(tile) || b.cursor(at).data.mode != mode {
            let route = b.trace_route(tile, mode, false);
            // CheckReachable 2983090 of the tile itself.
            if !self.forced && !b.route_leads(&route, tile) {
                return false;
            }
            own_mut(b, a).tile = Some(tile);
            b.change_route(at, route);
            b.reset_reached_offset(at, self.random);
        }
        if !self.forced && !b.trace_leads(at) {
            return false;
        }
        if b.cursor(at).marked {
            b.reset_reached_offset(at, self.random);
        }
        true
    }
    /// CanTargetBeTraced 3104BA8.
    fn can_trace(&self, b: &mut BattleController, a: &AbilityRef, id: InstanceId) -> bool {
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
        if self.enemies || b.is_enemy(id) {
            return self.enemies && b.is_enemy(id);
        }
        b.blockable(id, owner) && b.has_block_room(id, owner)
    }
    /// UpdateTraceTargetRoute 310444C.
    fn lead_to(&self, b: &mut BattleController, a: &AbilityRef, id: InstanceId) -> bool {
        if !self.can_trace(b, a, id) {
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
    /// IsTraceTileReachable 3105B44.
    fn tile_leads(&self, b: &mut BattleController, a: &AbilityRef) -> bool {
        let owner = b.ability_owner(a);
        if !b.uses_trace_cursor(owner) {
            return false;
        }
        let at = cursor(b, a);
        let Some(tile) = own(b, a).tile else {
            return false;
        };
        let own = b.cursor(at);
        own.data.mode == b.enemy(owner).motion()
            && b.route_leads(&own.route, tile)
            && b.trace_leads(at)
    }
    /// CheckCurrentTraceTarget 3105D70.
    fn still_fits(&self, b: &mut BattleController, a: &AbilityRef) -> bool {
        let Some(id) = target(b, a) else {
            return false;
        };
        if !self.can_trace(b, a, id) || !self.tile_leads(b, a) {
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
        if takes_tiles(b, a) && !self.tile_leads(b, a) {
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
        } else if target(b, a) == Some(id) && !self.can_trace(b, a, id) {
            self.register(b, a, None);
        }
    }
}

impl AbilityClass for TraceTarget {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn init_state(&self, own: &mut States) {
        own.add(Tracing {
            on: true,
            targets: self.targets,
            tiles: self.tiles,
            target: None,
            tile: None,
            tile_radius: 0.,
            host: None,
            given: false,
            listeners: Vec::new(),
        });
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
        Passive.detached(b, a);
        if let Some(owner) = b.ability(a).owner.lock(b) {
            b.enemy_mut(owner).tracer = None;
        }
        for (event, listener) in std::mem::take(&mut own_mut(b, a).listeners) {
            b.events.forget(event, &listener);
        }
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
