//! Summon nodes choose the origin and destination. The scheduler owns timing and registration.
use super::{Site, one_of, optional_key, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::scheduler::{
    MAIN,
    summon::{Delayed, FixedSpawn, Grant, Path, delayed},
};
use crate::engine::{BattleController as B, Fp};
use crate::entity::BuffData;
use crate::read::{Fields, Object, Result, Rule::Data, Unused};
use crate::stage::map::MotionMode;
use std::sync::Arc;

type Part = Result<Box<dyn ActionNode>>;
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
        b.spawn_fixed(MAIN, &key, p);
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
            b.start_battle_coroutine(None, delayed(MAIN, p));
        };
        let trace = || snap.projectile.and_then(|id| b.shot_target(id));
        match self.dest {
            Destination::Runtime(wait) => {
                let tile = if self.projectile {
                    trace().map(|id| b.grid(id))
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
