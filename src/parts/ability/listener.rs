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
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct Conveyor {
    facing: bool,
    invert: bool,
    direction: usize,
    speed: f32,
    check: Option<Validator>,
}
type Read = fn(&mut dyn Fields, Option<Validator>) -> Result<Conveyor>;
pub(crate) const LISTENERS: &[(&str, Read)] = &[("ConveyorEnemyTileListener", |r, check| {
    let direction = r.whole("_direction")? as usize;
    if direction >= 4 {
        return Err(r.reject("_direction", Data("require one of four directions")));
    }
    Ok(Conveyor {
        facing: r.truth("_useCasterFacing")?,
        invert: r.truth("_invert")?,
        direction,
        speed: r.real("_speed")?,
        check,
    })
})];
struct Belt {
    a: AbilityRef,
    index: usize,
    check: Option<Validator>,
}
impl TileHandler for Belt {
    fn carry(&self, b: &mut B, id: Id, g: Grid, sum: &mut Vec2) {
        let state = &b.ability(&self.a).own.get::<Live>().belts[self.index];
        let Some((x, y)) = state.velocity else { return };
        if state.applied.contains(&g)
            && self
                .check
                .as_ref()
                .is_none_or(|v| b.validator_takes(v, &self.a, id, false))
        {
            sum.0 += x;
            sum.1 += y;
        }
    }
}
#[derive(Clone)]
struct Locked {
    handler: Handler,
    applied: Vec<Grid>,
    speed: f32,
    velocity: Option<Vec2>,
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
    belts: Vec<Locked>,
    casts: Vec<Cast>,
    callback: Option<Listener>,
    duration: Fp,
    max: i32,
}
#[derive(Debug)]
pub(crate) struct Setting {
    pub count: i32,
    pub key: String,
    pub start: String,
    pub end: String,
}
#[derive(Debug)]
pub(crate) struct Attach {
    pub base: Animated,
    pub listeners: Vec<Conveyor>,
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
fn removed(b: &mut B, a: &AbilityRef, g: Grid) {
    for i in 0..b.ability(a).own.get::<Live>().belts.len() {
        if b.listens(g, &b.ability(a).own.get::<Live>().belts[i].handler) {
            continue;
        }
        let state = &mut b.ability_mut(a).own.get_mut::<Live>().belts[i];
        if let Some(at) = state.applied.iter().position(|&tile| tile == g) {
            state.applied.remove(at);
            let velocity = state.velocity.unwrap();
            change(b, g, velocity, true);
        }
    }
}
fn clear(b: &mut B, a: &AbilityRef, expired: bool) {
    let now = b.fixed_play_time();
    let state = b.ability_mut(a).own.get_mut::<Live>();
    let casts = std::mem::take(&mut state.casts);
    let listeners: Vec<_> = state
        .belts
        .iter()
        .map(|belt| belt.handler.clone())
        .collect();
    for cast in casts {
        if expired && cast.until > now {
            b.ability_mut(a).own.get_mut::<Live>().casts.push(cast);
            continue;
        }
        for h in &listeners {
            b.tile_handler(cast.g, h, false);
        }
        if let Some((key, end)) = cast.effect {
            b.release_tile_effect(cast.g, &key, a);
            if !end.is_empty() {
                let index = b.game().unwrap().run.effects.clone().unwrap();
                index.create(b, &end, b.ability(a).owner.lock(b), None, false);
            }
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
        let board = b.ability(a).board.clone();
        let mut belts = vec![];
        for (index, part) in self.listeners.iter().enumerate() {
            if let Some(v) = &part.check {
                b.set_validator(a, v);
            }
            let speed = b
                .board(Some(&board))
                .number("conveyor_speed")
                .unwrap_or(part.speed);
            let handler = Arc::new(Belt {
                a: a.clone(),
                index,
                check: part.check.clone(),
            });
            belts.push(Locked {
                handler,
                applied: vec![],
                speed,
                velocity: None,
            });
        }
        let board = b.board(Some(&board));
        let duration = if self.duration_key.is_empty() {
            self.duration
        } else {
            board.number(&self.duration_key).unwrap_or(self.duration)
        };
        let max = board.int("max_cast_cnt").unwrap_or(100000);
        let me = a.clone();
        let callback: Listener = Arc::new(move |b, (_, arg)| {
            if let Arg::Grid(g) = arg {
                removed(b, &me, g);
            }
        });
        b.events
            .listen(BattleEvent::TileListenerRemoved, false, &callback);
        *b.ability_mut(a).own.get_mut() = Live {
            belts,
            casts: vec![],
            callback: Some(callback),
            duration: Fp::from_float(duration),
            max,
        };
    }
    fn reset(&self, b: &mut B, a: &AbilityRef) {
        self.base.reset(b, a);
        clear(b, a, false);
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
        let state = b.ability(a).own.get::<Live>();
        if state.duration > Fp::from(0) && !state.casts.is_empty() {
            clear(b, a, true);
        }
    }
    fn cast_end(&self, b: &mut B, a: &AbilityRef, reason: FinishReason) {
        self.base.cast_end(b, a, reason);
        if self.clear {
            clear(b, a, false);
        }
    }
    fn detached(&self, b: &mut B, a: &AbilityRef) {
        self.base.detached(b, a);
        let state = b.ability_mut(a).own.get_mut::<Live>();
        let callback = state.callback.take();
        let mut removed = vec![];
        for belt in &mut state.belts {
            for g in belt.applied.drain(..) {
                removed.push((g, belt.velocity.unwrap()));
            }
            belt.velocity = None;
        }
        if let Some(cb) = callback {
            b.events.forget(BattleEvent::TileListenerRemoved, &cb);
        }
        for (g, v) in removed {
            change(b, g, v, true);
        }
        clear(b, a, false);
    }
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
    fn attach_tile(&self, b: &mut B, a: &AbilityRef, g: Grid) {
        if let Some(s) = b.ability_selector(a) {
            let s = b.selector(&s);
            if !s.class.validates_tile(b, s, g) {
                return;
            }
        }
        let owner = b.ability_owner(a);
        let dir = b.unit(owner).direction as usize;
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
        for (i, part) in self.listeners.iter().enumerate() {
            let belt = &mut b.ability_mut(a).own.get_mut::<Live>().belts[i];
            let handler = belt.handler.clone();
            let v = *belt.velocity.get_or_insert_with(|| {
                let (x, y) = DIRECTIONS[if part.facing { dir } else { part.direction }];
                let speed = if part.invert { -belt.speed } else { belt.speed };
                (x * speed, y * speed)
            });
            let apply = !is_zero(v) && !belt.applied.contains(&g);
            if apply {
                belt.applied.push(g);
            }
            if new {
                b.tile_handler(g, &handler, true);
            }
            if apply {
                change(b, g, v, false);
            }
        }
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
        let cast = b
            .ability_mut(a)
            .own
            .get_mut::<Live>()
            .casts
            .iter_mut()
            .find(|c| c.g == g)
            .unwrap();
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
