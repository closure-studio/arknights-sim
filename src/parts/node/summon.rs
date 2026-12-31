//! Summon nodes choose the origin and destination. The scheduler owns timing and registration.
use super::{Site, one_of, optional_key, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::scheduler::summon::{
    Delayed, FixedSpawn, Grant, Path, RouteSpawn, RuntimeSpawn,
};
use crate::engine::{
    BattleController as B, Fp, OptionsData, Spawn, SpawnResult, TargetOptions, Weights,
};
use crate::entity::BuffData;
use crate::read::{Fields, Object, Result, Rule::Data, Unused};
use crate::stage::GridPosition;
use crate::stage::map::MotionMode;
use std::sync::Arc;

mod spawn_token_on_range_tile;
mod spawn_token_on_target_tile;
mod spawn_token_on_tile_by_blackboard;
mod summon_enemies_on_attack_range;
pub(in crate::parts) use spawn_token_on_range_tile::read as spawn_range;
pub(in crate::parts) use spawn_token_on_target_tile::{
    conditional as conditional_token, read as spawn_token,
};
pub(in crate::parts) use spawn_token_on_tile_by_blackboard::read as spawn_by_board;
pub(in crate::parts) use summon_enemies_on_attack_range::read as attack_range;

type Part = Result<Box<dyn ActionNode>>;
/// The name under which this `_tokenToSpawn` has its trust: exports differ.
fn favor(o: &Object<'_>) -> &'static str {
    match o.field.value["_tokenToSpawn"]["inst"].get("favorPoint") {
        Some(_) => "favorPoint",
        None => "favorBattlePhase",
    }
}
#[derive(Debug)]
struct Follow {
    source: ActionTargetType,
    key: String,
    count: i32,
    one: bool,
    delay: f32,
    random: Option<f32>,
    bound: f32,
    ignore: bool,
    managed: bool,
    harmful_only: bool,
    harmless: Option<bool>,
    dont_block: bool,
    stop: bool,
    mask: u8,
    skip: bool,
    origin: Origin,
    offset: (f32, f32),
    keys: Option<(String, String)>,
    each: bool,
    buff: Option<Arc<BuffData>>,
    additional: Option<(ActionTargetType, Vec<Arc<BuffData>>)>,
}
#[derive(Debug)]
enum Origin {
    Map,
    Target(ActionTargetType),
    Distance,
    Root,
    Nearest(u8, bool),
}
pub(in crate::parts) fn follow(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
    with_buff: bool,
) -> Part {
    use crate::parts::target::options::MOTIONS;
    let (enable, field, additional) = if with_buff {
        let source = target(o, "_buffSource")?;
        let mut buffs = Vec::new();
        let rows = o.get("_additionalBuff")?;
        if !rows.value.is_null() {
            for row in rows.items()? {
                buffs.push(super::buff::new_buff(o, row.object()?, source, site)?);
            }
        }
        (
            "_addNoSourceBuffImmediately",
            "_noSourceBuff",
            Some((source, buffs)),
        )
    } else {
        ("_addBuffToEnemy", "_buffToEnemy", None)
    };
    let grant = o.get(field)?;
    let buff = if o.bool(enable)? && !grant.value.is_null() {
        Some(super::buff::new_buff(
            o,
            grant.object()?,
            ActionTargetType::Source,
            site,
        )?)
    } else {
        None
    };
    let mut offset = o.get("_offset")?.object()?;
    let xy = (offset.float("x")?, offset.float("y")?);
    offset.close();
    let keys = (
        optional_key(o, "_offsetXKey")?.unwrap_or_default(),
        optional_key(o, "_offsetYKey")?.unwrap_or_default(),
    );
    let dest = target(o, "_targetType")?;
    let use_target = o.bool("_useTargetPosition")?;
    let root = o.bool("_spawnOnHostRootTile")?;
    let pass = o.mask("_passableMask", MOTIONS)? as u8;
    let outside = o.bool("_trySummonOutsideWhenInObstacle")?;
    let dist = !with_buff && o.bool("_spawnOnMyRouteWithDistance")?;
    let origin = if !o.bool("_useMapPosition")? {
        if root {
            Origin::Root
        } else {
            Origin::Nearest(pass, outside)
        }
    } else if use_target {
        Origin::Target(dest)
    } else if dist {
        Origin::Distance
    } else {
        Origin::Map
    };
    Ok(Box::new(Follow {
        source: target(o, "_source")?,
        key: optional_key(o, "_enemyKey")?.unwrap_or_default(),
        count: o.int("_summonCount")?,
        one: o.bool("_onlySummonOneInTheSamePlace")?,
        delay: o.float("_delayTime")?,
        random: o
            .bool("_useRandomDelay")?
            .then_some(o.float("_randomDelayRange")?),
        bound: o.float("_randomOffsetBound")?,
        ignore: !with_buff || o.bool("_ignoreOffset")?,
        managed: o.bool("_managedByScheduler")?,
        harmful_only: o.bool("_managedBySchedulerIfHarmful")?,
        harmless: o
            .bool("_useLocalUnharmfulFlag")?
            .then_some(o.bool("_unharmful")?),
        dont_block: o.bool("_dontBlockWave")?,
        stop: o.bool("_stopSummonIfHostDead")?,
        mask: o.mask("_checkMotionMode", MOTIONS)? as u8,
        skip: o.bool("_skipCheckPoint")?,
        origin,
        offset: xy,
        keys: o.bool("_useOffsetInBB")?.then_some(keys),
        each: o.bool("_useOffsetForEach")?,
        buff,
        additional,
    }))
}

/// 32AE398 and 32AF100 build the same delayed request, but only the former edits it in the loop.
impl ActionNode for Follow {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snap: &mut Snapshot,
    ) -> bool {
        let Some(host) = b
            .action_target(snap, self.source)
            .filter(|&id| b.is_enemy(id))
        else {
            return false;
        };
        let callback: Option<crate::engine::scheduler::summon::Spawned> =
            if let Some((source, buffs)) = &self.additional {
                let Some(source) = b.action_target(snap, *source) else {
                    return false;
                };
                let buffs = buffs.clone();
                let board = board.cloned();
                Some(Arc::new(move |b, id| {
                    for data in &buffs {
                        let given = crate::entity::AbilityBuff {
                            data: data.clone(),
                            board: b.board(board.as_ref()).clone().into(),
                        };
                        b.new_buff(id, Some(source), &given, None);
                    }
                }))
            } else {
                None
            };
        let bb = b.board(board);
        let count = bb.int("cnt").unwrap_or(self.count);
        let key = bb.text("enemy_key").unwrap_or(&self.key).into();
        let delay = b.fp(board, "delay", self.delay);
        let bound = b.fp(board, "offset_bound", self.bound);
        let harmless = self.harmless.unwrap_or(b.enemy(host).unharmful);
        let [x, y, z] = b.root_position(host);
        let mut index = None;
        let mut pos = (x, y);
        let mut delta = self.offset;
        if !self.one {
            pos = match self.origin {
                Origin::Map => pos,
                Origin::Target(t) => {
                    let Some(id) = b.action_target(snap, t) else {
                        return false;
                    };
                    let [x, y, _] = b.root_position(id);
                    (x, y)
                }
                Origin::Root => {
                    let Some(p) = b.root_tile(host) else {
                        return false;
                    };
                    p.center()
                }
                Origin::Nearest(mask, outside) => {
                    nearest(b, [x, y, z], mask, outside).map_or(pos, |p| p.center())
                }
                Origin::Distance => {
                    if let Some(dist) = bb.number("dist") {
                        let at = b.main_cursor(host);
                        let saved = b.cursor(at).index;
                        let predicted = b.predict_position(at, dist, true, false);
                        index = Some(b.cursor(at).index);
                        b.cursor_mut(at).index = saved;
                        predicted
                    } else {
                        pos
                    }
                }
            };
            if let Some((kx, ky)) = &self.keys {
                let bb = b.board(board);
                delta = (
                    bb.number(kx).unwrap_or(delta.0),
                    bb.number(ky).unwrap_or(delta.1),
                );
            }
        }
        let grant = self.buff.as_ref().map(|data| Grant {
            data: data.clone(),
            board: board.map(|bb| b.copy_board(bb)),
        });
        let mut p = Delayed {
            host,
            key,
            delay,
            position: (x, y),
            offset: (!self.ignore).then_some(bound),
            path: Path::Follow {
                mask: self.mask,
                skip: self.skip,
                index,
                callback,
            },
            stop_on_death: self.stop,
            harmless,
            managed: self.managed && !(self.harmful_only && harmless),
            dont_block_wave: self.dont_block,
            grant,
        };
        if self.one {
            b.delay_summon(b.current_sid(), p);
            return true;
        }
        let scale = if self.each {
            -((count.wrapping_add(1) / 2) as f32)
        } else {
            1.
        };
        pos = (pos.0 + scale * delta.0, pos.1 + scale * delta.1);
        for _ in 0..count {
            let delay = self
                .random
                .map(|end| Fp::from_float(b.random_imp().range_float(0., end)))
                .unwrap_or(delay);
            // 32AF9CC copies the original 104 bytes, including position and delay, even after a draw.
            if self.additional.is_none() {
                if self.each {
                    pos = (pos.0 + delta.0, pos.1 + delta.1);
                }
                p.position = pos;
                p.delay = delay;
                p.offset = Some(bound);
            }
            b.delay_summon(b.current_sid(), p.clone());
        }
        true
    }
}

/// 2AAE29C: row order breaks ties; an obstacle incurs a map-sized penalty.
pub(super) fn nearest(b: &B, [x, y, z]: [f32; 3], mask: u8, outside: bool) -> Option<GridPosition> {
    b.all_tiles()
        .filter(|&p| mask & !b.tile(p).passable == 0)
        .min_by_key(|&p| {
            let [a, c, d] = b.tile_point(p);
            let sq = (a - x) * (a - x) + (c - y) * (c - y) + (d - z) * (d - z);
            (outside && b.tile(p).obstacle_like(0), Fp::from_float(sq))
        })
}

fn runtime_mode(o: &mut Object<'_>) -> Result<MotionMode> {
    one_of(
        o,
        "_motionMode",
        &[("WALK", MotionMode::Walk), ("FLY", MotionMode::Fly)],
        Data("require a MotionMode"),
    )
}

#[derive(Debug)]
struct RandomRuntime {
    source: ActionTargetType,
    no_source: bool,
    keys: Vec<String>,
    mode: MotionMode,
    wait: f32,
    offset: f32,
    spawn: RouteSpawn,
}

pub(in crate::parts) fn random_runtime(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Part {
    Ok(Box::new(RandomRuntime {
        source: target(o, "_source")?,
        no_source: o.bool("_noSource")?,
        keys: o.words("_randomEnemys")?,
        mode: runtime_mode(o)?,
        wait: o.float("_waitTime")?,
        offset: o.float("_offset")?,
        spawn: RouteSpawn {
            harmless: o.bool("_unharmful")?,
            always_killed: o.bool("_alwaysCountAsKilled")?,
            summon: true,
            ..Default::default()
        },
    }))
}

impl ActionNode for RandomRuntime {
    fn allowed_source(&self) -> SourceType {
        ALL
    }

    // 32B0ACC / 32B0D30: validate first, then Uniform on battle RNG, not the map stream.
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let source = b
            .action_target(s, self.source)
            .filter(|&id| b.any_unit(id).is_some());
        if source.is_none() && !self.no_source {
            return false;
        }
        let Some(start) = s.tile else { return false };
        let Some(key) = b.random_imp().uniform(&self.keys).filter(|k| !k.is_empty()) else {
            return false;
        };
        let host = source.filter(|_| !self.no_source);
        let request = RuntimeSpawn {
            host,
            start,
            end: host.map_or(GridPosition { row: 0, col: 0 }, |id| b.grid(id)),
            mode: self.mode,
            wait: self.wait,
            offset: self.offset,
            avoid_highland: false,
            custom: None,
            grant: None,
            spawn: self.spawn.clone(),
        };
        b.spawn_runtime(b.current_sid(), key, request);
        true
    }
}

#[derive(Debug)]
struct Runtime {
    source: ActionTargetType,
    target: ActionTargetType,
    host: Option<ActionTargetType>,
    key: String,
    mode: MotionMode,
    spawn: RouteSpawn,
    wait: f32,
    offset: f32,
    snapshot: bool,
    start_keys: Option<(String, String)>,
    nearest: bool,
    shift: Option<(i32, i32)>,
    source_end: bool,
    end_keys: Option<(String, String)>,
    avoid: bool,
    zero: bool,
    force: bool,
    buff_source: ActionTargetType,
    buffs: Vec<Arc<BuffData>>,
}

pub(in crate::parts) fn runtime(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Part {
    if o.bool("_useRandomEnemy")? {
        return Err(o.reject("_useRandomEnemy", Data("require a single enemy key")));
    }
    let mode = runtime_mode(o)?;
    let mut keys = |via, row, col| -> Result<_> {
        if !o.bool(via)? {
            o.ignore(Unused::Native, &[row, col]);
            return Ok(None);
        }
        Ok(optional_key(o, row)?.zip(optional_key(o, col)?))
    };
    let start_keys = keys("_sourceTileViaBb", "_sourceRowKey", "_sourceColKey")?;
    let end_keys = keys("_targetTileViaBb", "_targetRowKey", "_targetColKey")?;
    let host = if o.bool("_useSpecialHost")? {
        Some(target(o, "_host")?)
    } else {
        o.ignore(Unused::Native, &["_host"]);
        None
    };
    let shift = if o.bool("_changeSpawnCertainPos")? {
        Some((
            o.int("_spawnCertainOffsetX")?,
            o.int("_spawnCertainOffsetY")?,
        ))
    } else {
        o.ignore(
            Unused::Native,
            &["_spawnCertainOffsetX", "_spawnCertainOffsetY"],
        );
        None
    };
    let buff_source = target(o, "_addBuffsSource")?;
    let mut buffs = Vec::new();
    for row in o.get("_buffs")?.items()? {
        buffs.push(super::buff::new_buff(o, row.object()?, buff_source, site)?);
    }
    Ok(Box::new(Runtime {
        source: target(o, "_source")?,
        target: target(o, "_target")?,
        host,
        key: optional_key(o, "_enemyKey")?.unwrap_or_default(),
        mode,
        spawn: RouteSpawn {
            harmless: o.bool("_unharmful")?,
            always_killed: o.bool("_alwaysCountAsKilled")?,
            summon: true,
            ..RouteSpawn::default()
        },
        wait: o.float("_waitTime")?,
        offset: o.float("_spawnOffset")?,
        snapshot: o.bool("_selectTileInSnapshot")?,
        start_keys,
        nearest: o.bool("_summonOnNearestPassableTile")?,
        shift,
        source_end: o.bool("_useSourceEndPosition")?,
        end_keys,
        avoid: o.bool("_avoidHighland")?,
        zero: o.bool("_noEndPosition")?,
        force: o.bool("_force")?,
        buff_source,
        buffs,
    }))
}
impl ActionNode for Runtime {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// 32AFDD0: resolve both units even with a fixed destination; restore the gate before granting buffs.
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(source) = b.action_target(s, self.source) else {
            return false;
        };
        let bb = b.board(board);
        let grid = |(row, col): &(String, String)| GridPosition {
            row: bb.int(row).unwrap_or(0),
            col: bb.int(col).unwrap_or(0),
        };
        let mut start = if let Some(tile) = s.tile.filter(|_| self.snapshot) {
            tile
        } else if let Some(keys) = &self.start_keys {
            grid(keys)
        } else if self.nearest {
            let Some(tile) = nearest(b, b.root_position(source), self.mode.bit(), false) else {
                return false;
            };
            tile
        } else {
            b.grid(source)
        };
        if let Some((x, y)) = self.shift {
            start.row = start.row.wrapping_add(x);
            start.col = start.col.wrapping_add(y);
        }
        let Some(target) = b.action_target(s, self.target) else {
            return false;
        };
        let end = if self.source_end {
            if !b.is_enemy(source) {
                return false;
            }
            b.cursor(b.main_cursor(source)).data.end
        } else if let Some(keys) = &self.end_keys {
            grid(keys)
        } else if self.zero {
            GridPosition { row: 0, col: 0 }
        } else {
            b.grid(target)
        };
        let host = match self.host {
            Some(which) => b.action_target(s, which),
            None => Some(source),
        };
        if host.is_none() {
            return false;
        }
        let key = bb.text("enemy_key").unwrap_or(&self.key).to_owned();
        let request = RuntimeSpawn {
            host,
            start,
            end,
            mode: self.mode,
            wait: self.wait,
            offset: bb.number("offset_bound").unwrap_or(self.offset),
            avoid_highland: self.avoid,
            custom: None,
            grant: None,
            spawn: self.spawn.clone(),
        };
        let sid = b.current_sid();
        let allowed = b.scheduler(sid).allow_summon;
        if self.force {
            b.scheduler_mut(sid).allow_summon = true;
        }
        let result = b.spawn_runtime(sid, &key, request);
        if self.force {
            b.scheduler_mut(sid).allow_summon = allowed;
        }
        let Some(id) = result else {
            return false;
        };
        let from = b.action_target(s, self.buff_source).or(s.source);
        let ability = s
            .ability
            .as_ref()
            .map(|a| crate::entity::AbilityPtr::new(b, a));
        for data in &self.buffs {
            b.new_buff_from_boards(
                id,
                from,
                data,
                board.expect("runtime summon board"),
                None,
                ability.as_ref(),
            );
        }
        true
    }
}

#[derive(Debug)]
struct NearestEnd {
    source: ActionTargetType,
    key: String,
    count: i32,
    mode: MotionMode,
    snapshot: bool,
    passable: bool,
    avoid: bool,
    ignore_miss: bool,
    no_checkpoint: bool,
    spawn: RouteSpawn,
    wait: f32,
    offset: f32,
    from_source: bool,
    buffs: Vec<Arc<BuffData>>,
}

pub(in crate::parts) fn nearest_end(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Part {
    if o.bool("_autoMotionMode")? {
        return Err(o.reject("_autoMotionMode", Data("require explicit motion mode")));
    }
    let passable = o.bool("_summonOnNearestPassableTile")?;
    if passable {
        if o.bool("_limitTilesInRange")? {
            return Err(o.reject(
                "_limitTilesInRange",
                Data("require unrestricted nearest tile"),
            ));
        }
    } else {
        o.ignore(Unused::Native, &["_limitTilesInRange"]);
    }
    o.ignore(Unused::Native, &["_rangeId"]);
    let source = target(o, "_source")?;
    let mut buffs = Vec::new();
    for row in o.get("_buffs")?.items()? {
        buffs.push(super::buff::new_buff(o, row.object()?, None, site)?);
    }
    Ok(Box::new(NearestEnd {
        source,
        key: optional_key(o, "_enemyKey")?.unwrap_or_default(),
        count: o.int("_summonCount")?,
        mode: one_of(
            o,
            "_motionMode",
            &[("WALK", MotionMode::Walk), ("FLY", MotionMode::Fly)],
            Data("require a MotionMode"),
        )?,
        snapshot: o.bool("_useSnapshotTile")?,
        passable,
        avoid: o.bool("_avoidObstacleLike")?,
        ignore_miss: o.bool("_ignoreMissEndPoint")?,
        no_checkpoint: o.bool("_noCheckPoint")?,
        spawn: RouteSpawn {
            harmless: o.bool("_unharmful")?,
            always_killed: o.bool("_alwaysCountAsKilled")?,
            managed: o.bool("_managedByScheduler")?,
            summon: true,
            ..Default::default()
        },
        wait: o.float("_waitTime")?,
        offset: o.float("_spawnOffset")?,
        from_source: o.bool("_useSourceAsBuffSource")?,
        buffs,
    }))
}

impl ActionNode for NearestEnd {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 32B1724 / 2971D40: choose one endpoint, then spend a runtime spawn per attempt.
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(source) = b
            .action_target(s, self.source)
            .filter(|&id| b.any_unit(id).is_some())
        else {
            return false;
        };
        let bb = b.board(board);
        let count = bb.int("cnt").unwrap_or(self.count);
        let key = bb.text("enemy_key").unwrap_or(&self.key).to_owned();
        if key.is_empty() {
            return false;
        }
        let (mut start, point) = if self.snapshot {
            let Some(tile) = s.tile else { return false };
            (tile, b.tile_point(tile))
        } else {
            (b.grid(source), b.root_position(source))
        };
        if self.passable {
            let Some(tile) = nearest(b, point, self.mode.bit(), false) else {
                return false;
            };
            start = tile;
        }
        let end = match b.nearest_endpoint(start, false, self.mode, self.avoid) {
            Some((end, _)) => end,
            None if self.ignore_miss => start,
            None => return false,
        };
        let bb = b.board(board);
        let offset = bb.number("offset_bound").unwrap_or(self.offset);
        let mut spawn = self.spawn.clone();
        spawn.harmless = bb.truth("is_unharmful").unwrap_or(spawn.harmless);
        for _ in 0..count {
            let request = RuntimeSpawn {
                host: Some(source),
                start,
                end,
                mode: self.mode,
                wait: self.wait,
                offset,
                avoid_highland: false,
                custom: self.no_checkpoint.then(Vec::new),
                grant: None,
                spawn: spawn.clone(),
            };
            let Some(id) = b.spawn_runtime(b.current_sid(), &key, request) else {
                continue;
            };
            // 32B1D58: grant only after the scheduler's spawn callback.
            for buff in &self.buffs {
                let from = if self.from_source {
                    Some(source)
                } else {
                    s.source
                };
                let ability = s
                    .ability
                    .as_ref()
                    .map(|a| crate::entity::AbilityPtr::new(b, a));
                b.create_buff(
                    (id, from),
                    buff,
                    buff.join(b.board(board)),
                    ability.as_ref(),
                    None,
                );
            }
        }
        true
    }
}

#[derive(Debug)]
struct Fixed {
    source: ActionTargetType,
    key: String,
    mode: MotionMode,
    harmless: bool,
    killed: bool,
    offset: f32,
    count: i32,
    angles: (f32, f32),
}
pub(in crate::parts) fn fixed(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Part {
    o.ignore(Unused::Native, &["_delayTime", "_waveNum"]);
    Ok(Box::new(Fixed {
        source: target(o, "_source")?,
        key: optional_key(o, "_enemyKey")?.unwrap_or_default(),
        mode: one_of(
            o,
            "_motionMode",
            &[("WALK", MotionMode::Walk), ("FLY", MotionMode::Fly)],
            Data("require WALK or FLY"),
        )?,
        harmless: o.bool("_unharmful")?,
        killed: o.bool("_alwaysCountAsKilled")?,
        offset: o.float("_spawnOffset")?,
        count: o.int("_summonCount")?,
        angles: (o.float("_startAngle")?, o.float("_endAngle")?),
    }))
}
/// 32B22B0.
impl ActionNode for Fixed {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snap: &mut Snapshot,
    ) -> bool {
        let Some(host) = b
            .action_target(snap, self.source)
            .filter(|&id| b.is_enemy(id))
        else {
            return false;
        };
        let bb = b.board(board);
        let key = bb.text("enemy_key").unwrap_or(&self.key).to_owned();
        if key.is_empty() {
            return false;
        }
        let p = FixedSpawn {
            host,
            mode: self.mode,
            harmless: self.harmless,
            always_killed: self.killed,
            offset: bb.number("offset_bound").unwrap_or(self.offset),
            count: bb.int("cnt").unwrap_or(self.count),
            angles: (
                bb.number("start_angle").unwrap_or(self.angles.0),
                bb.number("end_angle").unwrap_or(self.angles.1),
            ),
        };
        b.spawn_fixed(b.current_sid(), &key, p);
        true
    }
}
#[derive(Debug)]
enum Destination {
    Runtime(f32),
    Host {
        count: i32,
        bound: Fp,
        mask: u8,
        snapshot: bool,
        exclude: bool,
    },
}
#[derive(Debug)]
struct Tile {
    source: ActionTargetType,
    key: String,
    projectile: bool,
    dest: Destination,
    delay: Fp,
    harmless: bool,
    managed: bool,
    buff: Option<Arc<BuffData>>,
}
pub(in crate::parts) fn tile(o: &mut Object<'_>, site: &mut Site<'_, '_>, runtime: bool) -> Part {
    let dest = if runtime {
        o.ignore(
            Unused::Native,
            &[
                "_alwaysCountAsKilled",
                "_checkMotionMode",
                "_excludeRootTile",
            ],
        );
        Destination::Runtime(o.float("_waitTime")?)
    } else {
        let mut fp = o.get("_randomOffsetBound")?.object()?;
        let bound = Fp::from_raw(fp.get("_serializedValue")?.i64()?);
        fp.close();
        Destination::Host {
            count: o.int("_summonCount")?,
            bound,
            mask: o.mask("_checkMotionMode", crate::parts::target::options::MOTIONS)? as u8,
            snapshot: o.bool("_selectTileInSnapshot")?,
            exclude: o.bool("_excludeRootTile")?,
        }
    };
    let grant = o.get("_buffToEnemy")?;
    let buff = if o.bool("_addBuffToEnemy")? && !grant.value.is_null() {
        Some(super::buff::new_buff(
            o,
            grant.object()?,
            ActionTargetType::Source,
            site,
        )?)
    } else {
        None
    };
    Ok(Box::new(Tile {
        dest,
        source: target(o, "_source")?,
        key: optional_key(o, "_enemyKey")?.unwrap_or_default(),
        projectile: o.bool("_useProjectileTraceTargetMapPos")?,
        delay: Fp::from_float(o.float("_delayTime")?),
        harmless: o.bool("_unharmful")?,
        managed: o.bool("_managedByScheduler")?,
        buff,
    }))
}
/// 32B281C/32B32A8. A snapshot schedules one birth; only the selector iterates the count.
impl ActionNode for Tile {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snap: &mut Snapshot,
    ) -> bool {
        let Some(host) = b
            .action_target(snap, self.source)
            .filter(|&id| b.is_enemy(id))
        else {
            return false;
        };
        let key: Arc<str> = b.board(board).text("enemy_key").unwrap_or(&self.key).into();
        let grant = self.buff.as_ref().map(|data| Grant {
            data: data.clone(),
            board: board.map(|bb| b.copy_board(bb)),
        });
        let start = |b: &mut B, path, position, offset, delay| {
            let p = Delayed {
                host,
                key: key.clone(),
                path,
                position,
                offset,
                delay,
                stop_on_death: false,
                harmless: self.harmless,
                managed: self.managed,
                dont_block_wave: true,
                grant: grant.clone(),
            };
            b.delay_summon(b.current_sid(), p);
        };
        let trace = || snap.projectile.and_then(|id| b.shot_target(id));
        match self.dest {
            Destination::Runtime(wait) => {
                let tile = if self.projectile {
                    trace().map(|id| b.grid(id)).or_else(|| {
                        snap.projectile.map(|id| {
                            let [x, y, _] = b.shot(id).position;
                            crate::stage::GridPosition::from_vector_position(x, y)
                        })
                    })
                } else {
                    snap.tile
                };
                let Some(tile) = tile else { return false };
                let path = Path::Runtime {
                    start: tile,
                    end: tile,
                    mode: b.enemy(host).motion(),
                    wait,
                };
                start(b, path, tile.center(), None, self.delay);
            }
            Destination::Host {
                count,
                bound,
                mask,
                snapshot,
                exclude,
            } => {
                let count = b.board(board).int("cnt").unwrap_or(count);
                let offset = Some(
                    b.board(board)
                        .number("offset_bound")
                        .map(Fp::from_float)
                        .unwrap_or(bound),
                );
                let path = Path::Parameters { mask };
                if snapshot {
                    let position = if self.projectile {
                        let Some(shot) = snap.projectile else {
                            return false;
                        };
                        if let Some(id) = trace() {
                            let [x, y, _] = b.root_position(id);
                            (x, y)
                        } else {
                            let [x, y, _] = b.shot(shot).position;
                            (x, y)
                        }
                    } else {
                        let Some(tile) = snap.tile else { return false };
                        tile.center()
                    };
                    start(b, path, position, offset, self.delay);
                } else {
                    let Some(selector) = snap.ability.as_ref().and_then(|a| b.ability_selector(a))
                    else {
                        return false;
                    };
                    let tiles = b.find_tiles(&selector);
                    if tiles.is_empty() {
                        return false;
                    }
                    for tile in tiles {
                        if exclude && b.root_tile(host) == Some(tile) {
                            continue;
                        }
                        for _ in 0..count {
                            start(b, path.clone(), tile.center(), offset, Fp::from(0));
                        }
                    }
                }
            }
        }
        true
    }
}

/// SpawnTokenInCharacterRangeById 336E958.
#[derive(Debug)]
struct InCharacterRange {
    host: ActionTargetType,
    target: ActionTargetType,
    token: String,
    count: usize,
    options: Arc<OptionsData>,
    limit: bool,
    extra: bool,
}

pub(in crate::parts) fn in_character_range(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Part {
    use crate::parts::target::options::{MOTIONS, SIDES};
    let motion = o.mask("_targetMotion", MOTIONS)?;
    let options = OptionsData {
        side: o.mask("_targetSide", SIDES)? as u8,
        any_side: false,
        motion: (motion & 1 != 0, motion & 2 != 0),
        category: o.mask("_targetCategory", super::card::CATEGORIES)?,
        advanced: true,
        excluded_buffs: vec![],
        unit_types: None,
        ignore_target_free: false,
        only_some: false,
        spared: crate::entity::Spared::NONE,
        ignore_motion: false,
        ignore_ally_free: false,
        ignore_heal_free: false,
        excluded_flag: None,
        contained_flag: None,
        professions: 0,
        purpose: 0,
    };
    Ok(Box::new(InCharacterRange {
        host: target(o, "_hostType")?,
        target: target(o, "_targetType")?,
        token: optional_key(o, "_tokenId")?.unwrap_or_default(),
        count: o
            .int("_maxTileCnt")?
            .try_into()
            .map_err(|_| o.reject("_maxTileCnt", Data("require a nonnegative tile count")))?,
        options: Arc::new(options),
        limit: o.bool("_checkTokenMaxDeployCnt")?,
        extra: o.bool("_checkExtraBuildableCheckers")?,
    }))
}

impl ActionNode for InCharacterRange {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(host) = b
            .action_target(s, self.host)
            .filter(|&id| b.is_character(id) && !b.character_data(id).is_token())
        else {
            return false;
        };
        let Some(target) = b
            .action_target(s, self.target)
            .filter(|&id| b.is_character(id))
        else {
            return false;
        };
        let Some(card) = b
            .related_card(host, true)
            .filter(|&c| !self.token.is_empty() && b.card_data(c).member.character == self.token)
        else {
            return false;
        };
        if self.limit && b.max_deployed(card) {
            return true;
        }
        // 336EDDC: the default mode's own range, not the current attack or display selector.
        let unit = b.unit(target);
        let Some(range) = unit.modes[unit.default_mode].general_range.id.as_deref() else {
            return true;
        };
        let center = b.grid(target);
        let mut tiles = b.footprint(range, center, unit.direction);
        // 336F7E0 checks as manual without checking the host; 336F0C8 spawns freely, not manually.
        let free = Spawn {
            free: true,
            ..Spawn::default()
        };
        let manual = Spawn {
            manual: true,
            ..free
        };
        tiles.retain(|&at| b.on_map(at) && b.can_deploy(card, at, manual));
        let options = TargetOptions::bind(self.options.clone(), b, host);
        let mut occupied = 0;
        for i in 0..tiles.len() {
            if b.enemies_on(tiles[i])
                .iter()
                .any(|&id| options.verify(b, id))
            {
                tiles.swap(i, occupied);
                occupied += 1;
            }
        }
        // 336FC70 weighs every enemy on an admitted tile, not just the admitting one.
        let rank = |tiles: &mut [GridPosition], weight: &dyn Fn(GridPosition) -> Fp| {
            tiles.sort_by(|&a, &c| {
                Weights::compare(weight(a), weight(c), Fp::EN3)
                    .then_with(|| b.tile_uid(a).cmp(&b.tile_uid(c)))
            });
        };
        rank(&mut tiles[..occupied], &|at| {
            b.enemies_on(at)
                .iter()
                .map(|&id| -b.hatred(id))
                .max()
                .unwrap()
        });
        if occupied < self.count.min(tiles.len()) {
            // 336F7A4 skips the first remaining tile only after a nonempty first pass.
            let start = if occupied == 0 { 0 } else { occupied + 1 };
            rank(&mut tiles[start..], &|at| {
                let d = at.row.abs_diff(center.row) + at.col.abs_diff(center.col);
                Fp::from_float(-1. / d.max(1) as f32)
            });
        }
        for at in tiles.into_iter().take(self.count) {
            if self.extra && !b.extra_buildable(at, None) {
                continue;
            }
            b.spawn_card(card, at, 3, free);
            if self.limit && b.max_deployed(card) {
                break;
            }
        }
        true
    }
}

/// SpawnTokenByIdUseAbilitySelector 336DE2C.
#[derive(Debug)]
struct OnFoundTiles {
    source: ActionTargetType,
    /// The host of the source has the card, not the source itself.
    via_host: bool,
    token: String,
    /// The ability whose selector finds the tiles, and whether the source has it, not whoever has the card.
    ability: String,
    own_ability: bool,
    elsewhere: bool,
    force: bool,
    over_traps: bool,
    limit: bool,
    keep_state: bool,
    fails: bool,
    buff: Option<Arc<BuffData>>,
}
pub(in crate::parts) fn on_found_tiles(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Part {
    // 336DF28: Execute asks for the source only.
    o.ignore(Unused::Native, &["_targetType"]);
    let buff = if o.bool("_addBuff")? {
        let new = o.get("_buffToToken")?.object()?;
        Some(super::buff::new_buff(o, new, None, site)?)
    } else {
        o.ignore(Unused::Native, &["_buffToToken"]);
        None
    };
    let force = o.bool("_force")?;
    let over_traps = if force {
        o.ignore(Unused::Native, &["_spawnOnOverlapBuildableTrap"]);
        false
    } else {
        o.bool("_spawnOnOverlapBuildableTrap")?
    };
    Ok(Box::new(OnFoundTiles {
        source: target(o, "_sourceType")?,
        via_host: o.bool("_useHostAsSpawnTokenHost")?,
        token: o.string("_tokenId")?.into(),
        ability: optional_key(o, "_abilityName")?.unwrap_or_default(),
        own_ability: o.bool("_useSourceAbility")?,
        elsewhere: o.bool("_exceptSourceRootTile")?,
        force,
        over_traps,
        limit: o.bool("_checkTokenMaxDeployCnt")?,
        keep_state: o.bool("_dontUpdateCardRespawnState")?,
        fails: o.bool("_returnIfCreateToken")?,
        buff,
    }))
}
impl ActionNode for OnFoundTiles {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let source = b.action_target(s, self.source);
        let Some(source) = source.filter(|&id| b.is_character(id)) else {
            return false;
        };
        let host = if self.via_host {
            b.fetch_host(source)
        } else {
            Some(source)
        };
        let Some(host) = host else { return false };
        let card = b.related_card(host, true);
        let Some(c) = card.filter(|&c| b.card_data(c).member.character == self.token) else {
            return false;
        };
        if self.limit && b.max_deployed(c) {
            return !self.fails;
        }
        let name = b.board(board).text(super::ABILITY).unwrap_or(&self.ability);
        if name.is_empty() {
            return false;
        }
        let owner = if self.own_ability { source } else { host };
        let Some(ability) = b.named_ability(owner, name) else {
            return !self.fails;
        };
        // 336E1F4: a selector of units is none here.
        let selector = b.ability_selector(&ability);
        let Some(selector) = selector.filter(|own| b.selector(own).class.is_tile_selector()) else {
            return false;
        };
        let mut spawned = false;
        for at in b.find_tiles(&selector) {
            if self.elsewhere && b.root_tile(source) == Some(at) {
                continue;
            }
            // 336E5A4.
            let trap = |id| {
                let tags = b.character_data(id).token.as_ref().map(|t| &t.filter_tags);
                tags.is_some_and(|tags| tags.iter().any(|tag| tag == "is_overlap_buildable_trap"))
            };
            if !self.force && !b.bottom(at).is_none_or(|id| self.over_traps && trap(id)) {
                continue;
            }
            let p = Spawn {
                free: true,
                keep_state: self.keep_state,
                ..Spawn::default()
            };
            let SpawnResult::Succeeded(Some(id)) = b.spawn_card(c, at, 3, p) else {
                continue;
            };
            spawned = true;
            if let Some(data) = &self.buff {
                let board = board.expect("the board of a buff that spawns");
                b.new_buff_from_boards(id, None, data, board, None, None);
            }
            if self.limit && b.max_deployed(c) {
                return true;
            }
        }
        spawned || !self.fails
    }
}
