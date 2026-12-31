use crate::engine::{
    Arg, BattleController as B, BattleEvent,
    BlackboardValue::Number,
    Fp, InstanceId as Id, Listener, Validator,
    ability::{AbilityClass, Animated},
};
use crate::entity::{AbilityRef, Assignment, Dictionary, FinishReason, Finished, States};
use crate::math::{DIRECTIONS, Vec2, is_zero};
use crate::parts::tile::{Handler, TileHandler};
use crate::read::{Fields, Result, Rule::Data};
use crate::stage::GridPosition as Grid;
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

pub(crate) mod gift;
pub(crate) mod kingdom;
pub(crate) mod lease;
pub(crate) mod snow;

/// AttachableTileListener: a component that its ability `a` puts on each of its tiles, as the one at `i`.
pub(crate) trait Part: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
    /// `_targetValidator`
    fn check(&self) -> Option<&Validator>;
    fn state(&self, b: &mut B, a: &AbilityRef) -> States;
    /// OnRefresh
    fn refreshed(&self, _: &mut B, _: (&AbilityRef, usize), _: Grid) {}
    /// OnCasted
    fn casted(&self, _: &mut B, _: (&AbilityRef, usize), _: Grid) {}
    /// ON_TILE_LISTENER_REMOVED of a tile that it is no longer on.
    fn removed(&self, _: &mut B, _: (&AbilityRef, usize), _: Grid) {}
    fn detached(&self, _: &mut B, _: (&AbilityRef, usize)) {}
    fn crossing(&self, _: &mut B, _: (&AbilityRef, usize), _: Id, _entered: bool) {}
    /// OnLocatedCharacterUpdate
    fn located(&self, _: &mut B, _: (&AbilityRef, usize), _: Id) {}
    fn carry(&self, _: &mut B, _: (&AbilityRef, usize), _: Id, _: Grid, _: &mut Vec2) {}
}
/// What a tile knows of it.
struct Heard {
    part: Arc<dyn Part>,
    a: AbilityRef,
    index: usize,
}
impl TileHandler for Heard {
    fn changed(&self, b: &mut B, _: Grid, id: Id, entered: bool) {
        // 29877A0 hands out no character when one leaves.
        if entered {
            self.part.located(b, (&self.a, self.index), id);
        }
    }
    fn crossing(&self, b: &mut B, _: Grid, id: Id, entered: bool) {
        self.part.crossing(b, (&self.a, self.index), id, entered);
    }
    fn carry(&self, b: &mut B, id: Id, g: Grid, sum: &mut Vec2) {
        self.part.carry(b, (&self.a, self.index), id, g, sum);
    }
}
#[derive(Clone)]
struct Own {
    handler: Handler,
    state: States,
}
fn own<'b, T: 'static>(b: &'b B, (a, i): (&AbilityRef, usize)) -> &'b T {
    b.ability(a).own.get::<Live>().parts[i].state.get()
}
fn own_mut<'b, T: 'static>(b: &'b mut B, (a, i): (&AbilityRef, usize)) -> &'b mut T {
    let live = b.ability_mut(a).own.get_mut::<Live>();
    live.parts[i].state.get_mut()
}
/// GetTileCastedTimes 3043E6C
fn casted_times(b: &B, a: &AbilityRef, g: Grid) -> Option<i32> {
    let casts = &b.ability(a).own.get::<Live>().casts;
    casts.get(&g).map(|cast| cast.count)
}

#[derive(Debug)]
struct Conveyor {
    facing: bool,
    invert: bool,
    direction: usize,
    speed: f32,
    check: Option<Validator>,
}
type Read = fn(&mut dyn Fields, Option<Validator>) -> Result<Arc<dyn Part>>;
pub(crate) const LISTENERS: &[(&str, Read)] = &[("ConveyorEnemyTileListener", |r, check| {
    let direction = r.whole("_direction")? as usize;
    if direction >= 4 {
        return Err(r.reject("_direction", Data("require one of four directions")));
    }
    Ok(Arc::new(Conveyor {
        facing: r.truth("_useCasterFacing")?,
        invert: r.truth("_invert")?,
        direction,
        speed: r.real("_speed")?,
        check,
    }))
})];
#[derive(Clone)]
struct Belt {
    applied: Vec<Grid>,
    speed: f32,
    velocity: Option<Vec2>,
}
impl Part for Conveyor {
    fn check(&self) -> Option<&Validator> {
        self.check.as_ref()
    }
    fn state(&self, b: &mut B, a: &AbilityRef) -> States {
        let board = b.board(Some(&b.ability(a).board));
        let mut own = States::default();
        own.add(Belt {
            applied: vec![],
            speed: board.number("conveyor_speed").unwrap_or(self.speed),
            velocity: None,
        });
        own
    }
    fn casted(&self, b: &mut B, me: (&AbilityRef, usize), g: Grid) {
        let facing = b.unit(b.ability_owner(me.0)).direction as usize;
        let belt = own_mut::<Belt>(b, me);
        let speed = if self.invert { -belt.speed } else { belt.speed };
        let v = *belt.velocity.get_or_insert_with(|| {
            let (x, y) = DIRECTIONS[if self.facing { facing } else { self.direction }];
            (x * speed, y * speed)
        });
        if !is_zero(v) && !belt.applied.contains(&g) {
            belt.applied.push(g);
            change(b, g, v, false);
        }
    }
    fn removed(&self, b: &mut B, me: (&AbilityRef, usize), g: Grid) {
        let belt = own_mut::<Belt>(b, me);
        if let Some(at) = belt.applied.iter().position(|&tile| tile == g) {
            belt.applied.remove(at);
            let velocity = belt.velocity.unwrap();
            change(b, g, velocity, true);
        }
    }
    fn detached(&self, b: &mut B, me: (&AbilityRef, usize)) {
        let belt = own_mut::<Belt>(b, me);
        let applied = std::mem::take(&mut belt.applied);
        if let Some(velocity) = belt.velocity.take() {
            for g in applied {
                change(b, g, velocity, true);
            }
        }
    }
    fn carry(&self, b: &mut B, me: (&AbilityRef, usize), id: Id, g: Grid, sum: &mut Vec2) {
        let belt = own::<Belt>(b, me);
        let Some((x, y)) = belt.velocity else { return };
        if belt.applied.contains(&g)
            && self
                .check
                .as_ref()
                .is_none_or(|v| b.validator_takes(v, me.0, id, false))
        {
            sum.0 += x;
            sum.1 += y;
        }
    }
}

#[derive(Clone)]
struct Cast {
    count: i32,
    until: Fp,
}
#[derive(Clone, Default)]
struct Live {
    class: Option<Arc<Attach>>,
    parts: Vec<Own>,
    /// m_tileCastedStatus, and m_tileTimers with the same keys in the same order.
    casts: Dictionary<Grid, Cast>,
    /// m_castedTileEffect: its key and that of the one as it ends. SyncStatusFromOtherAbility leaves them.
    effects: Dictionary<Grid, (String, String)>,
    /// ON_TILE_LISTENER_REMOVED, from the data on.
    callback: Option<Listener>,
    /// Those of DoAttach.
    reborn: Vec<(BattleEvent, Listener)>,
    duration: Fp,
    max: i32,
}
#[derive(Clone, Debug)]
pub(crate) struct Setting {
    pub count: i32,
    pub key: String,
    pub start: String,
    pub end: String,
}
#[derive(Clone, Debug)]
pub(crate) struct Attach {
    pub base: Animated,
    pub listeners: Vec<Arc<dyn Part>>,
    pub duration: f32,
    pub duration_key: String,
    pub fixed_target: bool,
    pub fixed_direct: bool,
    pub clear: bool,
    pub settings: Vec<Setting>,
    pub guard: bool,
}
fn change(b: &mut B, g: Grid, (x, y): Vec2, remove: bool) {
    let board = &mut b.tile_mut(g).board;
    let vx = board.number("conveyor_velocity_x").unwrap_or(0.);
    let vy = board.number("conveyor_velocity_y").unwrap_or(0.);
    let mut v = if remove {
        (vx - x, vy - y)
    } else {
        (vx + x, vy + y)
    };
    if remove && is_zero(v) {
        v = (0., 0.);
    }
    board.put("conveyor_velocity_x", Number(v.0));
    board.put("conveyor_velocity_y", Number(v.1));
}
/// Takes the listeners off a tile, of which each asks whom it has left there.
fn unhear(b: &mut B, a: &AbilityRef, g: Grid) {
    for i in 0..b.ability(a).own.get::<Live>().parts.len() {
        let handler = b.ability(a).own.get::<Live>().parts[i].handler.clone();
        b.tile_handler(g, &handler, false);
    }
}
fn release(b: &mut B, a: &AbilityRef, g: Grid, (key, end): (String, String)) {
    b.release_tile_effect(g, &key, a);
    if !end.is_empty() {
        let index = b.game().unwrap().run.effects.clone().unwrap();
        index.create(b, &end, b.ability(a).owner.lock(b), None, false);
    }
}
/// RemoveTileListener 3042EE4: the tile counts as cast on until nobody listens to it.
fn remove(b: &mut B, a: &AbilityRef, g: Grid) {
    if casted_times(b, a, g).is_some() {
        unhear(b, a, g);
        b.ability_mut(a).own.get_mut::<Live>().casts.remove(&g);
    }
    let effects = &mut b.ability_mut(a).own.get_mut::<Live>().effects;
    if let Some(effect) = effects.remove(&g) {
        release(b, a, g, effect);
    }
}
/// The tiles that it is on, in the order of the dictionary.
fn tiles(b: &B, a: &AbilityRef) -> Vec<Grid> {
    let casts = &b.ability(a).own.get::<Live>().casts;
    casts.iter().map(|&(g, _)| g).collect()
}
/// _ClearListeners 3041930
fn clear_listeners(b: &mut B, a: &AbilityRef) {
    for g in tiles(b, a) {
        unhear(b, a, g);
    }
    b.ability_mut(a).own.get_mut::<Live>().casts.clear();
}
/// _ClearListeners 3041930 and _ClearEffects 3041BB8.
fn clear(b: &mut B, a: &AbilityRef) {
    clear_listeners(b, a);
    let effects = std::mem::take(&mut b.ability_mut(a).own.get_mut::<Live>().effects);
    for (g, effect) in effects.iter() {
        release(b, a, *g, effect.clone());
    }
}
/// TryFindFirstAttachedAbility of AttachListenerToTileAbility.
pub(in crate::parts) fn named(b: &B, id: Id, name: &str) -> Option<AbilityRef> {
    let mut all = b.unit(id).attached.iter();
    all.find(|a| *b.ability(a).meta.name == *name && b.ability(a).own.find::<Live>().is_some())
        .cloned()
}
/// AttachToTile 30423F4, asked for by a node. Whether the tile is a new one.
pub(in crate::parts) fn attach_to(b: &mut B, a: &AbilityRef, g: Grid) -> bool {
    let class = b.ability(a).own.get::<Live>().class.clone();
    class.expect("it has its data").attach_tile(b, a, g)
}
/// What ManageAttachListenerAbility asks for: GetTileCastedTimes 3043E6C, -1 for a tile that it is not on.
pub(in crate::parts) fn times(b: &B, a: &AbilityRef, g: Option<Grid>) -> i32 {
    g.and_then(|g| casted_times(b, a, g)).unwrap_or(-1)
}
pub(in crate::parts) fn leave(b: &mut B, a: &AbilityRef, g: Grid) {
    remove(b, a, g);
}
/// SyncStatusFromOtherAbility 3044710: no OnRefresh, and no effect comes or goes.
pub(in crate::parts) fn sync(b: &mut B, a: &AbilityRef, from: &AbilityRef) {
    clear_listeners(b, a);
    let until = b.fixed_play_time() + b.ability(a).own.get::<Live>().duration;
    for g in tiles(b, from) {
        let count = casted_times(b, from, g).unwrap_or(0);
        let live = b.ability_mut(a).own.get_mut::<Live>();
        live.casts.set(g, Cast { count, until });
        for i in 0..live.parts.len() {
            let handler = b.ability(a).own.get::<Live>().parts[i].handler.clone();
            b.tile_handler(g, &handler, true);
        }
    }
}
/// RefreshTileStatus 30444F8
pub(in crate::parts) fn refresh(b: &mut B, a: &AbilityRef) {
    let class = b.ability(a).own.get::<Live>().class.clone();
    let class = class.expect("it has its data");
    for g in tiles(b, a) {
        for (i, part) in class.listeners.iter().enumerate() {
            part.refreshed(b, (a, i), g);
        }
    }
}
impl AbilityClass for Attach {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Live::default());
    }
    fn set_data(&self, b: &mut B, a: &AbilityRef, owner: Id, data: &Assignment) {
        self.base.set_data(b, a, owner, data);
        let mut parts = vec![];
        for (index, part) in self.listeners.iter().enumerate() {
            if let Some(v) = part.check() {
                b.set_validator(a, v);
            }
            parts.push(Own {
                handler: Arc::new(Heard {
                    part: part.clone(),
                    a: a.clone(),
                    index,
                }),
                state: part.state(b, a),
            });
        }
        let board = b.board(Some(&b.ability(a).board));
        let duration = if self.duration_key.is_empty() {
            self.duration
        } else {
            board.number(&self.duration_key).unwrap_or(self.duration)
        };
        let max = board.int("max_cast_cnt").unwrap_or(100000);
        let (me, listeners) = (a.clone(), self.listeners.clone());
        let callback: Listener = Arc::new(move |b, (_, arg)| {
            let Arg::Grid(g) = arg else { return };
            for (i, part) in listeners.iter().enumerate() {
                let handler = &b.ability(&me).own.get::<Live>().parts[i].handler;
                if !b.listens(g, handler) {
                    part.removed(b, (&me, i), g);
                }
            }
        });
        b.events
            .listen(BattleEvent::TileListenerRemoved, false, &callback);
        let live = b.ability_mut(a).own.get_mut::<Live>();
        *live = Live {
            class: Some(Arc::new(self.clone())),
            parts,
            casts: Dictionary::default(),
            effects: Dictionary::default(),
            callback: Some(callback),
            reborn: std::mem::take(&mut live.reborn),
            duration: Fp::from_float(duration),
            max,
        };
    }
    /// 3041540, 3043878, 3046564 and 3043A00.
    fn attach(&self, b: &mut B, a: &AbilityRef, owner: Id, dummy: bool) {
        self.base.attach(b, a, owner, dummy);
        type On = fn(&dyn Part, &mut B, (&AbilityRef, usize), Id);
        let heard: [(BattleEvent, On); 2] = [
            (BattleEvent::UnitReborn, |part, b, me, id| {
                part.crossing(b, me, id, false);
                part.crossing(b, me, id, true);
            }),
            (BattleEvent::RallypointReborn, |part, b, me, id| {
                let at = b.root_tile(id);
                if let Some(g) = at.filter(|&g| casted_times(b, me.0, g).is_some()) {
                    part.refreshed(b, me, g);
                }
            }),
        ];
        for (event, act) in heard {
            let (me, listeners) = (a.clone(), self.listeners.clone());
            let listener: Listener = Arc::new(move |b, (id, _)| {
                for (i, part) in listeners.iter().enumerate() {
                    act(part.as_ref(), b, (&me, i), id.expect("it has a unit"));
                }
            });
            b.events.listen(event, false, &listener);
            let live = b.ability_mut(a).own.get_mut::<Live>();
            live.reborn.push((event, listener));
        }
    }
    fn detach(&self, b: &mut B, a: &AbilityRef) {
        self.base.detach(b, a);
        let live = b.ability_mut(a).own.get_mut::<Live>();
        for (event, listener) in std::mem::take(&mut live.reborn) {
            b.events.forget(event, &listener);
        }
    }
    fn reset(&self, b: &mut B, a: &AbilityRef) {
        self.base.reset(b, a);
        clear(b, a);
    }
    fn ready(&self, _: &B, _: &AbilityRef) -> bool {
        true
    }
    fn cast_on(
        &self,
        b: &mut B,
        a: &AbilityRef,
        target: Option<Id>,
        once: Option<Finished>,
        first: bool,
    ) -> bool {
        if self.fixed_target && !self.base.cast_on(b, a, target, once, first) {
            return false;
        }
        if let Some(id) = target {
            self.apply(b, a, id);
        }
        true
    }
    fn cast_direct(&self, b: &mut B, a: &AbilityRef, once: Option<Finished>, first: bool) -> bool {
        if !self.fixed_direct || !self.base.cast_direct(b, a, once, first) {
            return false;
        }
        self.apply(b, a, b.ability_owner(a));
        true
    }
    fn tick_ability(&self, b: &mut B, a: &AbilityRef, dt: Fp) {
        self.base.tick_ability(b, a, dt);
        let (now, live) = (b.fixed_play_time(), b.ability(a).own.get::<Live>());
        if live.duration > Fp::from(0) {
            let over = live.casts.iter().filter(|(_, cast)| cast.until <= now);
            for g in over.map(|&(g, _)| g).collect::<Vec<_>>() {
                remove(b, a, g);
            }
        }
    }
    fn cast_end(&self, b: &mut B, a: &AbilityRef, reason: FinishReason) {
        self.base.cast_end(b, a, reason);
        if self.clear {
            clear(b, a);
        }
    }
    /// 3042034
    fn detached(&self, b: &mut B, a: &AbilityRef) {
        self.base.detached(b, a);
        let live = b.ability_mut(a).own.get_mut::<Live>();
        if let Some(cb) = live.callback.take() {
            b.events.forget(BattleEvent::TileListenerRemoved, &cb);
        }
        for (i, part) in self.listeners.iter().enumerate() {
            part.detached(b, (a, i));
        }
        clear(b, a);
    }
}
/// ValidateTile of its selector.
fn selects(b: &B, a: &AbilityRef, g: Grid) -> bool {
    b.ability_selector(a).is_none_or(|s| {
        let s = b.selector(&s);
        s.class.validates_tile(b, s, g)
    })
}
impl Attach {
    fn apply(&self, b: &mut B, a: &AbilityRef, id: Id) {
        // 3042300/3042A24 attach during the cast request, not the later spell.
        if let Some(s) = b.ability_selector(a) {
            for g in b.find_tiles_at(&s, b.ability_position(id)) {
                self.attach_tile(b, a, g);
            }
        }
    }
    /// AttachToTile 30423F4. Whether the tile is a new one.
    fn attach_tile(&self, b: &mut B, a: &AbilityRef, g: Grid) -> bool {
        if !selects(b, a, g) {
            return false;
        }
        let now = b.fixed_play_time();
        let live = b.ability_mut(a).own.get_mut::<Live>();
        let until = now + live.duration;
        let (new, n) = if let Some(row) = live.casts.get_mut(&g) {
            row.until = until;
            row.count = (row.count + 1).min(live.max);
            (false, row.count)
        } else {
            live.casts.set(g, Cast { count: 1, until });
            (true, 1)
        };
        if new {
            self.listen(b, a, g);
        }
        self.casted(b, a, g, n);
        new
    }
    /// The listeners of a tile that it was not on.
    fn listen(&self, b: &mut B, a: &AbilityRef, g: Grid) {
        for (i, part) in self.listeners.iter().enumerate() {
            let handler = b.ability(a).own.get::<Live>().parts[i].handler.clone();
            b.tile_handler(g, &handler, true);
            part.refreshed(b, (a, i), g);
        }
    }
    fn casted(&self, b: &mut B, a: &AbilityRef, g: Grid, n: i32) {
        for (i, part) in self.listeners.iter().enumerate() {
            part.casted(b, (a, i), g);
        }
        self.show(b, a, g, n);
    }
    /// _HoldCastedEffectOnTile 30432C8, for a tile that was cast on `n` times.
    fn show(&self, b: &mut B, a: &AbilityRef, g: Grid, n: i32) {
        let owner = b.ability_owner(a);
        let Some(setting) = self
            .settings
            .iter()
            .rev()
            .find(|s| s.count == n)
            .filter(|s| !s.key.is_empty())
        else {
            return;
        };
        let index = b.game().unwrap().run.effects.clone().unwrap();
        let key = index.replaced(b, &setting.key, Some(owner));
        // A buff that a listener gives can have ended all this.
        if casted_times(b, a, g).is_none() {
            return;
        }
        let effects = &mut b.ability_mut(a).own.get_mut::<Live>().effects;
        let old = effects.get(&g).cloned();
        effects.set(g, (key.into(), setting.end.clone()));
        let same = old.as_ref().is_some_and(|(k, _)| k == key);
        if let Some((old, _)) = old.filter(|_| !same) {
            b.release_tile_effect(g, &old, a);
        }
        b.share_tile_effect(g, key, a, same && !self.guard);
        if (!same || !self.guard) && !setting.start.is_empty() {
            index.create(b, &setting.start, Some(owner), None, false);
        }
    }
}
