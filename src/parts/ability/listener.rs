use crate::engine::{
    Arg, BattleController as B, BattleEvent,
    BlackboardValue::Number,
    Fp, InstanceId as Id, Listener, Validator,
    ability::{AbilityClass, Animated},
};
use crate::entity::{AbilityRef, Assignment, FinishReason, Finished, States};
use crate::math::{DIRECTIONS, Vec2, is_zero};
use crate::parts::tile::{Handler, TileHandler};
use crate::read::{Fields, Result, Rule::Data};
use crate::stage::GridPosition as Grid;
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

pub(crate) mod gift;
pub(crate) mod lease;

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
    let mut casts = b.ability(a).own.get::<Live>().casts.iter();
    casts.find(|cast| cast.g == g).map(|cast| cast.count)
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
    g: Grid,
    count: i32,
    until: Fp,
    effect: Option<(String, String)>,
}
#[derive(Clone, Default)]
struct Live {
    parts: Vec<Own>,
    casts: Vec<Cast>,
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
fn release(b: &mut B, a: &AbilityRef, cast: Cast) {
    let Some((key, end)) = cast.effect else {
        return;
    };
    b.release_tile_effect(cast.g, &key, a);
    if !end.is_empty() {
        let index = b.game().unwrap().run.effects.clone().unwrap();
        index.create(b, &end, b.ability(a).owner.lock(b), None, false);
    }
}
/// RemoveTileListener 3042EE4: the tile counts as cast on until nobody listens to it.
fn remove(b: &mut B, a: &AbilityRef, g: Grid) {
    if casted_times(b, a, g).is_none() {
        return;
    }
    unhear(b, a, g);
    let casts = &mut b.ability_mut(a).own.get_mut::<Live>().casts;
    if let Some(at) = casts.iter().position(|cast| cast.g == g) {
        let cast = casts.remove(at);
        release(b, a, cast);
    }
}
/// _ClearListeners 3041930 and _ClearEffects 3041BB8.
fn clear(b: &mut B, a: &AbilityRef) {
    let casts = &b.ability(a).own.get::<Live>().casts;
    for g in casts.iter().map(|cast| cast.g).collect::<Vec<_>>() {
        unhear(b, a, g);
    }
    for cast in std::mem::take(&mut b.ability_mut(a).own.get_mut::<Live>().casts) {
        release(b, a, cast);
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
            parts,
            casts: vec![],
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
            let over = live.casts.iter().filter(|cast| cast.until <= now);
            for g in over.map(|cast| cast.g).collect::<Vec<_>>() {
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
        let (new, n) = if let Some(row) = live.casts.iter_mut().find(|c| c.g == g) {
            row.until = until;
            row.count = (row.count + 1).min(live.max);
            (false, row.count)
        } else {
            live.casts.push(Cast {
                g,
                count: 1,
                until,
                effect: None,
            });
            (true, 1)
        };
        if new {
            for (i, part) in self.listeners.iter().enumerate() {
                let handler = b.ability(a).own.get::<Live>().parts[i].handler.clone();
                b.tile_handler(g, &handler, true);
                part.refreshed(b, (a, i), g);
            }
        }
        for (i, part) in self.listeners.iter().enumerate() {
            part.casted(b, (a, i), g);
        }
        self.show(b, a, g, n);
        new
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
        let mut casts = b.ability_mut(a).own.get_mut::<Live>().casts.iter_mut();
        let Some(cast) = casts.find(|c| c.g == g) else {
            return;
        };
        let old = cast.effect.replace((key.into(), setting.end.clone()));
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
