//! CastTile 2988E88 and UniformRandomTrigger 2EF5A60.
use super::TileClass;
use crate::engine::{
    Ask, BattleController as B, BoardRef, CoroutineHost, Fp, InstanceId as Id, ObjectPtr,
    OptionsData, RangeData, RangeOptions, RangeRef, Routine, Step, TargetOptions,
    action::ActionList, wait_for_fixed_seconds,
};
use crate::entity::BattleSide;
use crate::math::EPS;
use crate::parts::effect::Index;
use crate::read::{Fields, Result, Rule::Data};
use crate::stage::GridPosition as Grid;
use std::sync::Arc;

pub(crate) const CAST: &str = "Torappu.Battle.CastTile";
pub(crate) const CREEP: &str = "Torappu.Battle.Tiles.CreepTile";
pub(crate) const BUTTON: &str = "Torappu.Battle.GravityButtonTile";
pub(crate) const UNIFORM: &str = "Torappu.Battle.Tiles.UniformRandomTrigger";

#[derive(Debug)]
struct Uniform {
    interval: f32,
    pre: f32,
    warning: Option<(String, Arc<Index>)>,
}
#[derive(Clone, Copy)]
struct Timer {
    host: CoroutineHost,
    min: f32,
    max: f32,
}

pub(crate) fn uniform(
    r: &mut dyn Fields,
    index: impl FnOnce() -> Result<Arc<Index>>,
) -> Result<Arc<dyn TileClass>> {
    let pre = r.real("_preDelay")?;
    let warning = if pre < -EPS {
        r.ignore(crate::read::Unused::Native, &["_preDelayEffect"]);
        None
    } else if let Some(key) = r.word("_preDelayEffect")? {
        let index = index()?;
        if !index.knows(&key) {
            return Err(r.reject(
                "_preDelayEffect",
                Data("require an effect or explicit null in effects/index.json"),
            ));
        }
        Some((key, index))
    } else {
        None
    };
    Ok(Arc::new(Uniform {
        interval: r.real("_defaultInterval")?,
        pre,
        warning,
    }))
}
impl TileClass for Uniform {
    fn init(&self, b: &mut B, g: Grid) {
        let bb = &b.tile(g).board;
        let min = bb.number("cd_min").unwrap_or(self.interval);
        let max = bb.number("cd_max").unwrap_or(self.interval).max(min);
        let host = b.create_coroutine_host(true);
        b.cell_state(g).add(Timer { host, min, max });
    }
    fn start(&self, b: &mut B, g: Grid) {
        let Timer { host, min, max } = *b.cell(g).get::<Timer>();
        let pre = self.pre;
        let warning = self.warning.clone();
        let mut started = false;
        let mut last = None;
        // 2EF61E4: the second wait is separate, even when it lasts zero seconds.
        let run = Routine::new(move |b| {
            let wait_after_warning = |b: &mut B, time| {
                if let Some((key, index)) = &warning {
                    index.create(b, key, None, None, false);
                }
                Step::Child(wait_for_fixed_seconds(time))
            };
            if let Some(time) = last.take() {
                return wait_after_warning(b, time);
            }
            if started && !b.trigger_tile(g) && b.tile(g).conditions != 16 {
                b.tile(g).class.clone().idle_trigger(b, g);
            }
            if b.game().is_none_or(|game| game.result().is_some()) {
                return Step::Done;
            }
            started = true;
            let time = b.random_imp().range_float(min, max);
            if pre >= -EPS {
                let tail = pre.min(time);
                if time - tail > EPS {
                    last = Some(tail);
                    return Step::Child(wait_for_fixed_seconds(time - tail));
                }
                return wait_after_warning(b, tail);
            }
            Step::Child(wait_for_fixed_seconds(time))
        });
        b.start_battle_coroutine(Some(host), run);
    }
    fn end(&self, b: &mut B, g: Grid) {
        b.stop_all_battle_coroutines(b.cell(g).get::<Timer>().host);
    }
}

/// Tile actions are decoded before the level supplies squad and template context.
pub(crate) fn action_list(field: crate::read::Field<'_>, key: &str) -> Result<ActionList> {
    let mut list = Vec::new();
    if !field.value.is_null() {
        for entry in field.indexed()? {
            let mut n = entry.object()?;
            let class = n.get("$type")?;
            list.push(
                match (key, crate::parts::node::node_name(class.string()?)) {
                    ("_actions", "NoSourceDamage") => {
                        crate::parts::node::damage::no_source_damage(&mut n)?
                    }
                    ("_actionsOnGameStart" | "_actionsOnGameOver", "LogExtraBattleInfoForTile") => {
                        crate::parts::node::log::tile(&mut n)?
                    }
                    _ => return Err(class.reject(Data("unsupported action for this tile event"))),
                },
            );
            n.close();
        }
    }
    Ok(ActionList::new(list))
}

#[derive(Debug)]
pub(crate) struct RunActionsForTile {
    pub start: ActionList,
    pub over: ActionList,
}
/// 2985898 / 2985A58: scope the tile, not a unit, and run with SourceType.NONE.
fn run(b: &mut B, g: Grid, actions: &ActionList) {
    if actions.is_empty() {
        return;
    }
    b.within(
        |layer| layer.tile = Some(g),
        |b| {
            let board = b.boards.insert(b.tile(g).board.clone());
            let mut s = b.snapshot();
            b.run_actions(actions, Some(&board), 0, &mut s);
        },
    );
}
impl TileClass for RunActionsForTile {
    fn start(&self, b: &mut B, g: Grid) {
        run(b, g, &self.start);
    }
    fn end(&self, b: &mut B, g: Grid) {
        run(b, g, &self.over);
    }
}

#[derive(Debug)]
pub(crate) struct Creep {
    pub stop: Arc<OptionsData>,
    pub range: RangeData,
    pub normal: usize,
    pub active: usize,
    pub protect: f32,
}
#[derive(Clone)]
struct Spreading {
    stop: TargetOptions,
    range: RangeRef,
    block: i32,
    protect: Fp,
    since: Fp,
}
impl TileClass for Creep {
    // 2EF677C: the board's mode overrides DynamicBuffTile's initial mode.
    fn init(&self, b: &mut B, g: Grid) {
        let tile = b.tile(g);
        let side = tile.terrain.as_ref().unwrap().side;
        let stop = TargetOptions::bind_from(self.stop.clone(), b, side, ObjectPtr::NULL);
        let bb = tile.board.clone();
        let mode = bb.int("mode").map_or(self.normal, |v| v as usize);
        let range = b.make_free_range(self.range.clone());
        b.cell_state(g).add(Spreading {
            stop,
            range: range.clone(),
            block: bb.int("block_volume").unwrap_or(0),
            protect: Fp::from_float(bb.number("cooldown").unwrap_or(self.protect)),
            since: Fp::default(),
        });
        b.switch_tile(g, mode);
        b.reset_range(
            &range,
            &RangeOptions {
                id: None,
                radius: 0.,
            },
            &bb,
        );
    }
    // 2EF6E04: refreshing the same mode does not restart protection.
    fn switched(&self, b: &mut B, g: Grid, mode: usize) {
        if mode == self.active {
            b.cell_state(g).get_mut::<Spreading>().since = b.fixed_play_time();
        }
    }
    fn triggerable(&self, _: &B, _: Grid, _: i32) -> bool {
        true // 2EF6778: unlimited; 2EF7110 checks spread inside OnTrigger.
    }
    fn trigger(&self, b: &mut B, g: Grid, _: i32) {
        let s = b.cell(g).get::<Spreading>();
        if b.tile_mode(g) != Some(self.active)
            || b.bottom(g).is_some_and(|id| {
                s.stop.verify(b, id) && (s.block <= 0 || b.block_cnt(id) >= s.block)
            })
            || (b.fixed_play_time() - s.since).at_most(s.protect)
        {
            return;
        }
        // 2EF71C8, 2EF77FC: validate the whole list before switching any tile.
        let mut tiles = b.find_tiles_in_range(&s.range, g.center());
        tiles.retain(|&at| {
            b.cell(at).find::<Spreading>().is_some() && b.tile_mode(at) == Some(self.normal)
        });
        for at in tiles {
            b.switch_tile(at, self.active);
        }
    }
}

#[derive(Debug)]
pub(crate) struct Cast {
    pub options: Arc<OptionsData>,
    pub side: Option<BattleSide>,
    pub extra: RangeData,
    pub combat: bool,
    pub max: i32,
    pub actions: ActionList,
    pub cast: String,
    pub hit: String,
    pub index: Arc<Index>,
}
#[derive(Clone)]
struct Casting {
    options: TargetOptions,
    extra: RangeRef,
    board: BoardRef,
    max: i32,
}
impl Cast {
    fn apply(&self, b: &mut B, g: Grid, state: &Casting, id: Id) {
        if !state.options.verify(b, id) {
            return;
        }
        let target = ObjectPtr::new(b, id);
        b.within(
            |layer| {
                layer.tile = Some(g);
                layer.target = Some(target);
            },
            |b| {
                let mut s = b.snapshot();
                b.run_actions(&self.actions, Some(&state.board), 0, &mut s);
            },
        );
        self.index.create(b, &self.hit, None, Some(id), false);
    }
}
impl TileClass for Cast {
    fn init(&self, b: &mut B, g: Grid) {
        let options = TargetOptions::bind_from(self.options.clone(), b, self.side, ObjectPtr::NULL);
        let bb = b.tile(g).board.clone();
        let max = bb.int("max_cnt").unwrap_or(self.max);
        let extra = b.make_free_range(self.extra.clone());
        b.reset_range(
            &extra,
            &RangeOptions {
                id: bb.text("range_id").map(Into::into),
                radius: bb.number("range_radius").unwrap_or(-1.),
            },
            &bb,
        );
        let board = b.boards.insert(bb);
        b.cell_state(g).add(Casting {
            options,
            extra,
            board,
            max,
        });
    }
    fn triggerable(&self, b: &B, g: Grid, n: i32) -> bool {
        let max = b.cell(g).get::<Casting>().max;
        max < 0 || n < max
    }
    fn trigger(&self, b: &mut B, g: Grid, _: i32) {
        let state = b.cell(g).get::<Casting>().clone();
        if let Some(id) = b.bottom(g) {
            self.apply(b, g, &state, id);
        }
        if state.options.admits(BattleSide::Enemy) {
            // 2989374 takes the list before damage can remove any of its occupants.
            let enemies = b.enemies_on(g).to_vec();
            for id in enemies {
                self.apply(b, g, &state, id);
            }
        }
        // 2989FE4: only additional enemies need to be fighting.
        let ask = Ask {
            options: &state.options,
            by: None,
        };
        if let Some(targets) = b.find_in_range(&state.extra, g.center(), &ask) {
            for id in targets {
                if b.is_enemy(id) {
                    if b.enemies_on(g).contains(&id) || self.combat && !b.in_combat(id) {
                        continue;
                    }
                } else if b.bottom(g) == Some(id) {
                    continue;
                }
                self.apply(b, g, &state, id);
            }
        }
        self.index.create(b, &self.cast, None, None, false);
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Button {
    pub mass: i32,
    pub block: i32,
    pub block_key: String,
    pub direction: String,
    pub signal: String,
    pub effects: Vec<(i32, String)>,
    pub index: Arc<Index>,
}
#[derive(Clone, Copy)]
struct Switch {
    direction: i32,
    block: i32,
}
impl Button {
    // GravityButtonTile.gractrl 298EC84.
    fn controller(b: &B) -> Option<Id> {
        b.bottom(Grid { row: 0, col: 0 })
    }
    fn show(&self, b: &mut B, g: Grid) {
        let direction = b.cell(g).get::<Switch>().direction;
        for (dir, key) in &self.effects {
            if *dir != direction || b.has_tile_effect(g, key) {
                continue;
            }
            if let Some(effect) = self.index.create(b, key, None, None, false) {
                b.hold_tile_effect(g, key.clone(), effect);
            }
        }
    }
    fn set_signal(&self, b: &mut B, id: Id, dir: i32) {
        Arc::make_mut(&mut b.skill_mut(id).board).put(
            &self.signal,
            crate::engine::BlackboardValue::Number(dir as f32),
        );
    }
    // 298F7BC never clears another button's signal.
    fn release(&self, b: &mut B, g: Grid) {
        let Some(id) = Self::controller(b).filter(|&id| b.has_skill(id)) else {
            return;
        };
        let direction = b.cell(g).get::<Switch>().direction;
        // 29905DC: releasing the signal does not turn the controller.
        if i32::from(b.unit(id).direction) != direction {
            for (dir, key) in &self.effects {
                if *dir == direction {
                    b.finish_tile_effect(g, key, true);
                }
            }
        }
        if direction != -1 && b.skill(id).board.int(&self.signal) == Some(direction) {
            self.set_signal(b, id, -1);
        }
    }
}
impl TileClass for Button {
    fn init(&self, b: &mut B, g: Grid) {
        let bb = &b.tile(g).board;
        let switch = Switch {
            direction: bb.int(&self.direction).unwrap_or(0),
            block: bb.int(&self.block_key).unwrap_or(self.block),
        };
        b.cell_state(g).add(switch);
        let button = self.clone();
        let ready: crate::engine::Listener = Arc::new(move |b, _| {
            if Self::controller(b)
                .is_some_and(|id| i32::from(b.unit(id).direction) == switch.direction)
            {
                button.show(b, g);
            }
        });
        b.events
            .listen(crate::engine::BattleEvent::GameReady, false, &ready);
    }
    fn triggerable(&self, b: &B, g: Grid, _: i32) -> bool {
        b.bottom(g).is_some() || b.enemies_on(g).iter().any(|&id| b.on_ground(id))
    }
    fn idle_trigger(&self, b: &mut B, g: Grid) {
        self.release(b, g);
    }
    fn trigger(&self, b: &mut B, g: Grid, _: i32) {
        use crate::engine::Fp;
        use crate::entity::Attribute;
        let Switch { direction, block } = *b.cell(g).get::<Switch>();
        // 2990654: one live walker must meet the threshold by itself.
        let enough = b.bottom(g).is_some_and(|id| {
            b.alive(id) && b.unit(id).get(Attribute::BlockCnt) >= Fp::from(block)
        }) || b.enemies_on(g).iter().any(|&id| {
            b.alive(id)
                && b.on_ground(id)
                && b.unit(id).get(Attribute::MassLevel) >= Fp::from(self.mass)
        });
        if !enough {
            self.release(b, g);
            return;
        }
        let Some(id) = Self::controller(b).filter(|&id| b.has_skill(id)) else {
            return;
        };
        if b.skill(id).board.int(&self.signal).unwrap_or(-1) != -1 || !(0..4).contains(&direction) {
            return;
        }
        self.set_signal(b, id, direction);
        if b.unit(id).direction != direction as u8 {
            b.set_body_direction(id, direction as u8, false);
            let data = b.tile(g).terrain.as_ref().unwrap().groups[0][0].clone();
            b.remove_buff_by_key(id, &data.key);
            b.create_buff((id, None), &data, data.join(&b.tile(g).board), None, None);
        }
        self.show(b, g);
    }
    fn accepts_switch(&self, _: &B, _: Grid, _: Id) -> bool {
        false
    }
}
