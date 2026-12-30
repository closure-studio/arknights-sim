//! SummonEnemyToTileAbility: the source selector is independent of the cast's targeting.
use super::{Class, Row, visual_marker};
use crate::engine::{
    BattleController as B, BattleEvent, InstanceId, Listener, ObjectPtr, UnitEvent,
    ability::{AbilityClass, Animated, BuffList},
    scheduler::summon::{RouteSpawn, RuntimeSpawn},
};
use crate::entity::{AbilityRef, Assignment, FinishReason, SelectorId, States};
use crate::read::{Result, Rule::Data};
use crate::stage::{GridPosition as Grid, map::MotionMode};
use std::sync::Arc;

#[derive(Debug)]
struct Summon {
    base: Animated,
    source: SelectorId,
    key: String,
    mode: MotionMode,
    flags: RouteSpawn,
    wait: f32,
    offset: f32,
    zero_end: bool,
    center: bool,
    all: bool,
    random: Arc<[String]>,
    weight: Option<i32>,
    to_owner: bool,
    buffs: BuffList,
    at_start: bool,
    load: bool,
    dynamic: bool,
    finish: bool,
    clear: bool,
}

pub(in crate::parts) fn read(r: &mut Row<'_>) -> Result<Class> {
    visual_marker(r, "_summonTileEffect")?;
    // TileSelector also implements the entity overload. OnCastStart distinguishes the two.
    let source = r
        .selector("_sourceSelector", false)?
        .ok_or_else(|| r.reject("_sourceSelector", Data("require a local source selector")))?;
    let mode = match r.whole("_motionMode")? {
        0 => MotionMode::Walk,
        1 => MotionMode::Fly,
        _ => return Err(r.reject("_motionMode", Data("require WALK or FLY"))),
    };
    let key = r.text("_enemyKey")?;
    let mut pool = r.words("_randomEnemys")?;
    if r.truth("_randomEnemy")? {
        pool.push(key.clone());
    } else {
        pool.clear();
    }
    let weighted = r.truth("_customRandomWeight")?;
    let weight = r.whole("_defaultWeight")?;
    Ok(Arc::new(Summon {
        base: r.animated()?,
        source,
        key,
        mode,
        flags: RouteSpawn {
            harmless: r.truth("_unharmful")?,
            always_killed: r.truth("_alwaysCountAsKilled")?,
            summon: true,
            ..Default::default()
        },
        wait: r.real("_waitTime")?,
        offset: r.real("_offset")?,
        zero_end: r.truth("_noEndPosition")?,
        center: r.truth("_rootTileAsCenter")?,
        all: r.truth("_summonToAllTile")?,
        random: pool.into(),
        weight: weighted.then_some(weight),
        to_owner: r.truth("_onlySelectMe")?,
        buffs: r.buffs("_buffsToEnemy")?,
        at_start: r.truth("_summonOnCastStart")?,
        load: r.truth("_loadValueFromBB")?,
        dynamic: r.truth("_dynamicEnemyKey")?,
        finish: r.truth("_finishSummonedWhenOwnerFinish")?,
        clear: r.truth("_clearSummonedCacheIfFinished")?,
    }))
}

#[derive(Clone, Default)]
struct Cache {
    key: String,
    pool: Arc<[String]>,
    max: i32,
    source: Option<ObjectPtr>,
    tiles: Vec<Grid>,
    from_tiles: bool,
    children: Vec<ObjectPtr>,
    listener: Option<Listener>,
}
fn cache<'b>(b: &'b B, a: &AbilityRef) -> &'b Cache {
    b.ability(a).own.get()
}
fn cache_mut<'b>(b: &'b mut B, a: &AbilityRef) -> &'b mut Cache {
    b.ability_mut(a).own.get_mut()
}
impl Cache {
    /// 3059D58: the cap gates a whole batch, not each tile within it.
    fn room(&self) -> bool {
        self.max < 0 || self.children.len() < self.max as usize
    }
}

impl AbilityClass for Summon {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Cache::default());
    }
    /// 30591A4: the original key, not the board override, is appended to the pool.
    fn set_data(&self, b: &mut B, a: &AbilityRef, owner: InstanceId, data: &Assignment) {
        self.base.set_data(b, a, owner, data);
        let board = b.board(Some(&b.ability(a).board));
        let (key, max) = if self.load {
            (
                board.text("enemy_key").unwrap_or(&self.key),
                board.int("max_cnt").unwrap_or(-1),
            )
        } else {
            (self.key.as_str(), -1)
        };
        let key = key.to_owned();
        let state = cache_mut(b, a);
        state.key = key;
        state.max = max;
        state.pool = self.random.clone();
        if self.finish {
            // 3059788: the owner's once-listener survives detaching the ability.
            let me = a.clone();
            let finish: Listener = Arc::new(move |b, _| {
                for child in cache(b, &me).children.clone() {
                    if let Some(id) = child.lock(b) {
                        b.suicide(id, true, true);
                    }
                }
                cache_mut(b, &me).children.clear();
            });
            b.unit_mut(owner)
                .events
                .listen(UnitEvent::Finish, true, &finish);
        }
        if self.clear && cache(b, a).listener.is_none() {
            // 3059B00: release only the first matching instance, not others of the same key.
            let me = a.clone();
            let listener: Listener = Arc::new(move |b, (unit, _)| {
                let Some(id) = unit.filter(|&id| b.is_enemy(id)) else {
                    return;
                };
                let child = ObjectPtr::new(b, id);
                let children = &mut cache_mut(b, &me).children;
                if let Some(i) = children.iter().position(|&p| p == child) {
                    children.remove(i);
                }
            });
            b.events.listen(BattleEvent::UnitFinish, false, &listener);
            cache_mut(b, a).listener = Some(listener);
        }
    }
    /// 305958C
    fn reset(&self, b: &mut B, a: &AbilityRef) {
        self.base.reset(b, a);
        let state = cache_mut(b, a);
        state.source = None;
        state.tiles.clear();
        state.children.clear();
        let selector = b.unit(b.ability_owner(a)).selectors[self.source.0].clone();
        b.reset_selector(&selector, &b.targeting(a), None);
    }
    /// 30599EC
    fn detached(&self, b: &mut B, a: &AbilityRef) {
        self.base.detached(b, a);
        if let Some(listener) = cache_mut(b, a).listener.take() {
            b.events.forget(BattleEvent::UnitFinish, &listener);
        }
    }
    /// 3059CD0
    fn ready(&self, b: &B, a: &AbilityRef) -> bool {
        self.base.ready(b, a) && cache(b, a).room()
    }
    /// 3059DF0: an empty entity search leaves the previous route source in place.
    fn cast_start(&self, b: &mut B, a: &AbilityRef) {
        self.base.cast_start(b, a);
        let owner = b.ability_owner(a);
        let selector = b.unit(owner).selectors[self.source.0].clone();
        let from_tiles = b.selector(&selector).class.finds_tiles();
        cache_mut(b, a).from_tiles = from_tiles;
        if from_tiles {
            cache_mut(b, a).source = Some(b.ability(a).owner);
            let center = if self.center {
                b.grid(owner).center()
            } else {
                b.ability_position(owner)
            };
            let mut tiles = b.find_tiles_at(&selector, center);
            if !self.all {
                tiles.truncate(1);
            }
            cache_mut(b, a).tiles = tiles;
        } else {
            if let Some(source) = b.find_targets(&selector).and_then(|v| v.first().copied()) {
                cache_mut(b, a).source = Some(ObjectPtr::new(b, source));
            }
            let target = if self.to_owner {
                Some(owner)
            } else {
                b.input_target(a)
            };
            if let Some(id) = target {
                let root = b.root_tile(id);
                let tiles = &mut cache_mut(b, a).tiles;
                tiles.clear();
                tiles.extend(root);
            }
        }
        if self.at_start {
            self.summon(b, a);
        }
    }
    /// 305B3C4: dynamic replacement precedes the finish-reason gate.
    fn cast_end(&self, b: &mut B, a: &AbilityRef, reason: FinishReason) {
        self.base.cast_end(b, a, reason);
        if self.dynamic {
            let board = b.board(Some(&b.ability(a).board));
            let key = board.text("enemy_key").unwrap_or(&self.key).to_owned();
            let state = cache_mut(b, a);
            if let Some(last) = Arc::make_mut(&mut state.pool).last_mut() {
                last.clone_from(&key);
            }
            state.key = key;
        }
        if !self.at_start && reason == FinishReason::Normal {
            self.summon(b, a);
        }
    }
}

impl Summon {
    fn summon(&self, b: &mut B, a: &AbilityRef) {
        if cache(b, a).key.is_empty() {
            return;
        }
        self.batch(b, a);
        let extra = b
            .board(Some(&b.ability(a).board))
            .int("extra_cnt")
            .unwrap_or(0);
        for _ in 0..extra {
            if !cache(b, a).room() {
                break;
            }
            self.batch(b, a);
        }
    }
    /// 305AA64: use live source coordinates and the cached destination tile, reversed for tile sources.
    fn batch(&self, b: &mut B, a: &AbilityRef) {
        for tile in cache(b, a).tiles.clone() {
            let state = cache(b, a);
            let Some(source) = state.source.and_then(|ptr| ptr.lock(b)) else {
                continue;
            };
            let grid = b.grid(source);
            let (start, mut end) = if state.from_tiles {
                (tile, grid)
            } else {
                (grid, tile)
            };
            if self.zero_end {
                end = Grid { row: 0, col: 0 };
            }
            let request = RuntimeSpawn {
                host: b.ability(a).owner.lock(b),
                start,
                end,
                mode: self.mode,
                wait: self.wait,
                offset: self.offset,
                avoid_highland: false,
                custom: None,
                grant: None,
                spawn: self.flags.clone(),
            };
            let key = self.choose(b, a);
            let Some(id) = b.spawn_runtime(b.current_sid(), &key, request) else {
                continue;
            };
            for buff in self.buffs.iter() {
                b.give_ability_buff(a, id, buff);
            }
            let child = ObjectPtr::new(b, id);
            cache_mut(b, a).children.push(child);
        }
    }
    /// 305AF64 / 305B034 / 305B664: draw once per valid route, before the scheduler's map draw.
    fn choose(&self, b: &mut B, a: &AbilityRef) -> String {
        let state = cache(b, a);
        if state.pool.is_empty() {
            return state.key.clone();
        }
        let pool = state.pool.clone();
        if let Some(default) = self.weight {
            let board = b.board(Some(&b.ability(a).board));
            let weights: Vec<_> = state
                .pool
                .iter()
                .map(|key| board.int(&format!("weight@{key}")).unwrap_or(default) as f32)
                .collect();
            let index = b
                .random_imp()
                .uniform_with_weight(&weights)
                .expect("nonempty pool");
            pool[index].clone()
        } else {
            b.random_imp()
                .uniform(&pool)
                .expect("nonempty pool")
                .clone()
        }
    }
}
