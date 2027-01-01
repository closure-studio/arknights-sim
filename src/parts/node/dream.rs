//! Actions used by dream enemies.
use super::{Site, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{BattleController, By};
use crate::read::{Fields, Object, Result};

pub(in crate::parts) fn assign_all(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(AssignAll {
        target: target(o, "_targetType")?,
        source: target(o, "_sourceType")?,
        buff: o.word("_buffKey")?.unwrap_or_default().into(),
        filter_source: o.bool("_filterBuffSource")?,
        snapshot: o.bool("_writeToSnapshotBuffBlackboard")?,
        execute: o.bool("_writeToExecuteBlackboard")?,
    }))
}

#[derive(Debug)]
struct AssignAll {
    target: ActionTargetType,
    source: ActionTargetType,
    buff: String,
    filter_source: bool,
    snapshot: bool,
    execute: bool,
}
impl ActionNode for AssignAll {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.target) else {
            return false;
        };
        if self.buff.is_empty() {
            return false;
        }
        let by = if self.filter_source {
            let Some(source) = b.action_target(s, self.source) else {
                return false;
            };
            By::Only(Some(source))
        } else {
            By::Anyone
        };
        let Some(found) = b.enabled_buffs(id, &self.buff, by).next() else {
            return false;
        };
        let Some(from) = b.unit(id).buffs.board(found.uid).cloned() else {
            return false;
        };
        if self.snapshot {
            if let Some(buff) = s.buff {
                if let Some(to) = b.unit(buff.target).buffs.board(buff.uid).cloned() {
                    b.extend_board(&to, &b.board(Some(&from)).clone());
                }
            }
        }
        if self.execute {
            if let Some(to) = board {
                b.extend_board(to, &b.board(Some(&from)).clone());
            }
        }
        true
    }
}
