//! What the path of char_4229_aphris says of a target on it.
use super::{Site, optional_key, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType as Target, Snapshot};
use crate::engine::{BattleController, BlackboardValue::Number, ability::Channel};
use crate::parts::target::range::{aphris_path, aphris_place};
use crate::read::{Object, Result};

/// AssignAphrisRangeInfoToBB 325CB88.
#[derive(Debug)]
struct Assign {
    source: Target,
    target: Target,
    index: Option<String>,
    turns: Option<String>,
    extends: Option<String>,
}
pub(in crate::parts) fn assign(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Assign {
        source: target(o, "_aphrisRangeSource")?,
        target: target(o, "_target")?,
        index: optional_key(o, "_gridIndexBbKey")?,
        turns: optional_key(o, "_dirChangeTimesBbKey")?,
        extends: optional_key(o, "_extendTimesBbKey")?,
    }))
}
impl ActionNode for Assign {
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
        let target = b.action_target(s, self.target);
        let Some(target) = target.filter(|&id| b.any_unit(id).is_some()) else {
            return false;
        };
        let attack = b.operator(s, self.source);
        let attack = attack.and_then(|id| b.channel(id, Channel::Attack));
        let Some(range) = attack.and_then(|a| aphris_path(b, &a)) else {
            return false;
        };
        // 325CD88: a target beside the path leaves the board as it is.
        if let Some((index, (turns, extends))) = aphris_place(b, &range, target) {
            for (key, value) in [
                (&self.index, index as f32),
                (&self.turns, turns as f32),
                (&self.extends, extends as f32),
            ] {
                if let Some(key) = key {
                    b.write(board, key, Number(value));
                }
            }
        }
        true
    }
}
