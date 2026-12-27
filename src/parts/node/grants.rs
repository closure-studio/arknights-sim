//! Buff grants whose recipient list is fixed before the first nested OnBuffStart.
use super::buff::{derived, new_buff};
use super::{Site, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType as Target, Snapshot};
use crate::engine::{BattleController, Blackboard, BuffId, InstanceId};
use crate::entity::{AbilityPtr, BuffData};
use crate::read::{Object, Result};
use std::sync::Arc;

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
struct Grant {
    data: Arc<BuffData>,
    ends: Option<bool>,
}
impl Grant {
    fn read(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Result<Self> {
        let buff = n.get("_buff")?.object()?;
        Ok(Self {
            data: new_buff(n, buff, None, site)?,
            ends: derived(n)?,
        })
    }
    fn give(
        &self,
        b: &mut BattleController,
        to: InstanceId,
        source: Option<InstanceId>,
        board: &Blackboard,
        ability: Option<&AbilityPtr>,
        parent: Option<BuffId>,
    ) {
        let child = b.create_buff(
            (to, source),
            &self.data,
            self.data.join(board),
            ability,
            None,
        );
        if let (Some(child), Some(parent), Some(ends)) = (child, parent, self.ends) {
            b.derive(child, parent, ends);
        }
    }
}

/// CreateBuffToBlockee.Execute 31BA6D0.
#[derive(Debug)]
struct Blockees {
    owner: Target,
    both: bool,
    grant: Grant,
}
pub(in crate::parts) fn blockees(n: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Blockees {
        owner: target(n, "_buffOwner")?,
        both: n.bool("_considerEnemyAsBlocker")?,
        grant: Grant::read(n, site)?,
    }))
}
impl ActionNode for Blockees {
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
        let Some(owner) = b.action_target(s, self.owner) else {
            return false;
        };
        let mut targets = Vec::new();
        if b.is_enemy(owner) {
            targets.extend(b.blocker(owner));
        }
        if self.both || b.is_character(owner) {
            targets.extend(b.blocked_by(owner));
        }
        if targets.is_empty() {
            return false;
        }
        let copy = b.board(board).clone();
        for id in targets {
            let ability = s.ability.as_ref().map(|a| AbilityPtr::new(b, a));
            self.grant
                .give(b, id, Some(owner), &copy, ability.as_ref(), s.buff);
        }
        true
    }
}
