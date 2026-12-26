//! Battle and wave control nodes. Registration, not the action executor, selects a class.
use super::{Site, one_of, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{BattleController as B, GameResult, scheduler::MAIN};
use crate::read::{Object, Result, Rule::Data};
use std::sync::Arc;

#[derive(Debug)]
enum Control {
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
}
use Control::*;
type Part = Result<Box<dyn ActionNode>>;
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
        match *self {
            Finish(result) => b.finish_game(result, false, None),
            // 3350180: the script node of the same name does not have this gate.
            Win => {
                if b.mode.kind() != 3 {
                    return false;
                }
                b.finish_game(GameResult::Win, false, None);
            }
            Block(ref key, add) => b.scheduler_mut(MAIN).block_finish(key, add),
            Mark(t) => {
                if let Some(id) = enemy(b, t) {
                    b.mark_enemy_killed(MAIN, id, true);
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
                if all || policy == Some(true) {
                    b.scheduler_mut(MAIN).track_all(n);
                } else if let Some(id) = enemy(b, source).filter(|_| track) {
                    b.scheduler_mut(MAIN).track_next(id, n);
                }
                let sc = b.scheduler_mut(MAIN);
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
                    b.scheduler_mut(MAIN).release(id, remove);
                    if next || specific {
                        let n = after(b, delta);
                        if next {
                            b.scheduler_mut(MAIN).track_next(id, n);
                        } else {
                            b.scheduler_mut(MAIN).track_specific(id, n);
                        }
                    }
                }
            }
            Later(t, n) => {
                if let Some(id) = enemy(b, t) {
                    b.scheduler_mut(MAIN).track_next(id, n.max(1));
                }
            }
        }
        true
    }
}
