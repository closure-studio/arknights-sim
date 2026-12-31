//! AssignHighestBlackboardValueFromBuffs 3199918: the best of what all buffs with one key have on their boards.
use super::{Site, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{BattleController, BlackboardValue, By, Fp};
use crate::read::{Fields, Object, Result};

#[derive(Debug)]
struct Highest {
    target: ActionTargetType,
    keys: Vec<String>,
    buff: String,
    most: bool,
}
pub(in crate::parts) fn read(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Highest {
        target: target(o, "_targetType")?,
        keys: o.words("_blackboardKey")?,
        buff: o.string("_buffKey")?.into(),
        most: o.bool("_getMax")?,
    }))
}
impl ActionNode for Highest {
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
        if self.keys.is_empty() || self.buff.is_empty() {
            return false;
        }
        let boards: Vec<_> = b
            .enabled_buffs(id, &self.buff, By::Anyone)
            .map(|buff| b.unit(buff.target).buffs.board(buff.uid).cloned())
            .collect();
        // 3199A70: without such a buff the board stays as it is.
        if boards.is_empty() {
            return true;
        }
        for key in &self.keys {
            // 27592EC: the search starts from zero, whichever end it looks for.
            let best = boards.iter().fold(Fp::from(0), |best, own| {
                let value = b.fp(own.as_ref(), key, 0.);
                let keeps = if self.most {
                    value.at_most(best)
                } else {
                    best.at_most(value)
                };
                if keeps { best } else { value }
            });
            b.write(board, key, BlackboardValue::Number(best.as_float()));
        }
        true
    }
}
