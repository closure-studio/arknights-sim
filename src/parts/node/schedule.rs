//! Battle and wave control nodes. Registration, not the action executor, selects a class.
use super::{Site, one_of, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{BattleController as B, GameResult};
use crate::read::{Object, Result, Rule::Data};
use std::sync::Arc;

#[derive(Debug)]
enum Control {
    Activate(String, String),
    Finish(GameResult),
    Win,
    Block(Arc<str>, bool),
    Mark(ActionTargetType),
    Wave {
        source: ActionTargetType,
        all: bool,
        track: bool,
        delta: i32,
        skip: bool,
    },
    Release {
        source: ActionTargetType,
        remove: bool,
        next: bool,
        specific: bool,
        delta: i32,
    },
    Later(ActionTargetType, i32),
    Next(String, bool, i32),
    Random(bool, bool),
    Skip(bool),
    Route(ActionTargetType, String, String, bool),
}
use Control::*;
type Part = Result<Box<dyn ActionNode>>;
pub(in crate::parts) fn activate(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Part {
    Ok(Box::new(Activate(
        o.string("_instAlias")?.into(),
        o.string("_hiddenCardKey")?.into(),
    )))
}
pub(in crate::parts) fn finish(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Part {
    Ok(Box::new(Finish(one_of(
        o,
        "_gameResult",
        &[("WIN", GameResult::Win), ("LOSE", GameResult::Lose)],
        Data("require WIN or LOSE"),
    )?)))
}
pub(in crate::parts) fn win(_: &mut Object<'_>, _: &mut Site<'_, '_>) -> Part {
    Ok(Box::new(Win))
}
pub(in crate::parts) fn block(o: &mut Object<'_>, add: bool) -> Part {
    Ok(Box::new(Block(o.string("_blockerKey")?.into(), add)))
}
pub(in crate::parts) fn mark(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Part {
    Ok(Box::new(Mark(target(o, "_targetType")?)))
}
pub(in crate::parts) fn wave(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Part {
    Ok(Box::new(Wave {
        source: target(o, "_sourceType")?,
        all: o.bool("_trackAllManagedEnemiesAtNextWave")?,
        track: o.bool("_trackSourceAtNextWave")?,
        delta: o.int("_trackSourceAtWaveDelta")?,
        skip: o.bool("_finishAndSkip")?,
    }))
}
pub(in crate::parts) fn release(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Part {
    Ok(Box::new(Release {
        source: target(o, "_sourceType")?,
        remove: o.bool("_removeWaveCache")?,
        next: o.bool("_trackEnemyAtNextWave")?,
        specific: o.bool("_trackEnemyAtSpecificWave")?,
        delta: o.int("_trackEnemyAtWaveDelta")?,
    }))
}
pub(in crate::parts) fn later(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Part {
    Ok(Box::new(Later(
        target(o, "_sourceType")?,
        o.int("_nextWaveStride")?,
    )))
}
pub(in crate::parts) fn next(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Part {
    Ok(Box::new(Next(
        o.string("_branchId")?.into(),
        o.bool("_isLoop")?,
        o.int("_maxValidEnemyCount")?,
    )))
}
pub(in crate::parts) fn random(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Part {
    Ok(Box::new(Random(
        o.bool("_notRepeatInOneLoop")?,
        o.bool("_blockGameFinish")?,
    )))
}
pub(in crate::parts) fn skip(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Part {
    Ok(Box::new(Skip(o.bool("_skipBranchWave")?)))
}
pub(in crate::parts) fn route(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Part {
    Ok(Box::new(Route(
        target(o, "_target")?,
        o.string("_branchKey")?.into(),
        o.string("_indexKey")?.into(),
        o.bool("_addIntoExtraRuntimeRouteStartPointAsKey")?,
    )))
}
#[derive(Debug)]
struct BranchSpawn {
    spawn: crate::engine::scheduler::summon::RouteSpawn,
    branch: Option<String>,
    replace: String,
    all: bool,
    host: bool,
    buff: Option<Arc<crate::entity::BuffData>>,
}
pub(in crate::parts) fn summon(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
    survival: bool,
) -> Part {
    o.ignore(crate::read::Unused::Battle, &["_disableBornTweenColor"]);
    let raw = o.get("_buffToEnemy")?;
    let buff = if raw.value["buffKey"].as_str().is_some_and(|k| !k.is_empty()) {
        Some(super::buff::new_buff(
            o,
            raw.object()?,
            ActionTargetType::Source,
            site,
        )?)
    } else {
        None
    };
    Ok(Box::new(BranchSpawn {
        spawn: crate::engine::scheduler::summon::RouteSpawn {
            harmless: o.bool("_unharmful")?,
            always_killed: o.bool("_alwaysCountAsKilled")?,
            managed: o.bool("_managedByScheduler")?,
            summon: true,
            dont_block_wave: true,
        },
        branch: if survival {
            o.ignore(crate::read::Unused::Native, &["_target"]);
            None
        } else {
            Some(super::optional_key(o, "_defaultBranchId")?.unwrap_or_default())
        },
        replace: super::optional_key(o, "_overrideEnemyKey")?.unwrap_or_default(),
        all: o.bool("_summonAllRoute")?,
        host: o.bool("_setHostUid")?,
        buff,
    }))
}
/// 32ADC7C, 32ADDFC. The loop picks a phase per index, not all actions of one phase.
impl ActionNode for BranchSpawn {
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
        let bb = b.board(board);
        let key = bb
            .text("branch_id")
            .or(self.branch.as_deref())
            .unwrap_or_default()
            .to_owned();
        let index = bb.int("action_index").unwrap_or(0);
        let replace = bb.text("enemy_key").unwrap_or(&self.replace).to_owned();
        let attach = |b: &mut B, id| {
            if let Some(source) = snap.source.filter(|_| self.host) {
                b.enemy_mut(id).host_uid = b.instance_uid(source);
            }
            if let Some((data, parent)) = self.buff.as_ref().zip(snap.buff) {
                let given = crate::entity::AbilityBuff {
                    data: data.clone(),
                    board: b.board(board).clone().into(),
                };
                let source = b.action_target(snap, ActionTargetType::BuffSource);
                let ability = b.buff_ability(parent);
                b.new_buff(id, source, &given, ability.as_ref());
            }
        };
        // 32A12D4: Survival uses one phase and a shared serial, not one pick per index.
        if self.all && self.branch.is_none() {
            let Some(ids) =
                b.spawn_branch_phase(b.current_sid(), &key, Some(&replace), &self.spawn)
            else {
                return false;
            };
            for &id in &ids {
                attach(b, id);
            }
            return !ids.is_empty();
        }
        let spawn = |b: &mut B, i| {
            let Some(id) = b.spawn_branch_route(
                b.current_sid(),
                &key,
                i,
                crate::engine::scheduler::Pick::Next(true),
                Some(&replace),
                &self.spawn,
            ) else {
                return false;
            };
            attach(b, id);
            true
        };
        if self.all {
            for i in 0..index {
                spawn(b, i);
            }
        }
        // 32ADDCC: only the last call determines the result.
        spawn(b, index)
    }
}

impl ActionNode for Control {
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
        let enemy = |b: &B, t| b.action_target(snap, t).filter(|&id| b.is_enemy(id));
        let after = |b: &B, default| {
            b.board(board)
                .int("after_wave_cnt")
                .unwrap_or(default)
                .wrapping_add(1)
        };
        use crate::engine::scheduler::Pick;
        match *self {
            // 336299C: exceeding the cap succeeds without picking.
            Next(ref default, loops, cap) => {
                let key = b
                    .board(board)
                    .text("branch_id")
                    .unwrap_or(default)
                    .to_owned();
                if key.is_empty() || b.game().is_none() {
                    return false;
                }
                return (cap >= 0 && b.tables().of_type(true).len() >= cap as usize)
                    || b.start_branch(b.current_sid(), &key, Pick::Next(loops), false);
            }
            Random(once, block) => {
                let Some(key) = b.board(board).text("branch_id").map(str::to_owned) else {
                    return false;
                };
                return b.game().is_some()
                    && b.start_branch(b.current_sid(), &key, Pick::Random(once), block);
            }
            Skip(skip) => b.scheduler_mut(b.current_sid()).skip_branch = skip,
            // 3362538: duplicate the data even for a transient route.
            Route(t, ref key, ref index, cache) => {
                let Some(id) = enemy(b, t) else { return false };
                let key = b.board(board).text(key).unwrap_or_default().to_owned();
                let index = b.board(board).int(index).unwrap_or_default();
                let Some((r, _)) = b.branch_route(b.current_sid(), &key, index) else {
                    b.spawn_error(&key);
                    return false;
                };
                let data = (*b.stage().routes.get(&r).data).clone();
                let route = if cache {
                    b.runtime_extra_route(data.start, data)
                } else {
                    b.generate_route(data)
                };
                b.reassign_route(id, route, 0);
            }
            Activate(ref default, ref reason) => {
                let alias = b.board(board).text("alias").unwrap_or(default).to_owned();
                return !alias.is_empty() && b.activate_predefined(&alias, reason);
            }
            Finish(result) => b.finish_game(result, false, None),
            // 3350180: the script node of the same name does not have this gate.
            Win => {
                if b.mode.kind() != 3 {
                    return false;
                }
                b.finish_game(GameResult::Win, false, None);
            }
            Block(ref key, add) => b.scheduler_mut(b.current_sid()).block_finish(key, add),
            Mark(t) => {
                if let Some(id) = enemy(b, t) {
                    b.mark_enemy_killed(b.current_sid(), id, true);
                    b.enemy_mut(id).unharmful = true;
                }
            }
            Wave {
                source,
                all,
                track,
                delta,
                skip,
            } => {
                let policy = b.mode.finish_wave_policy(b);
                if policy == Some(false) {
                    return true;
                }
                let n = after(b, delta);
                let sid = b.current_sid();
                if all || policy == Some(true) {
                    b.scheduler_mut(sid).track_all(n);
                } else if let Some(id) = enemy(b, source).filter(|_| track) {
                    b.scheduler_mut(sid).track_next(id, n);
                }
                let sc = b.scheduler_mut(sid);
                sc.finish_current_wave(false);
                if skip {
                    sc.skip_current_wave();
                }
            }
            Release {
                source,
                remove,
                next,
                specific,
                delta,
            } => {
                if let Some(id) = enemy(b, source) {
                    let sid = b.current_sid();
                    b.scheduler_mut(sid).release(id, remove);
                    if next || specific {
                        let n = after(b, delta);
                        if next {
                            b.scheduler_mut(sid).track_next(id, n);
                        } else {
                            b.scheduler_mut(sid).track_specific(id, n);
                        }
                    }
                }
            }
            Later(t, n) => {
                if let Some(id) = enemy(b, t) {
                    b.scheduler_mut(b.current_sid()).track_next(id, n.max(1));
                }
            }
        }
        true
    }
}
