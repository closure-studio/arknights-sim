use super::{Site, flag, target};
use crate::engine::{
    BattleController, Flag,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::entity::FLAGS;
use crate::read::{Fields, Object, Result, Rule::Data};

#[cfg(test)]
mod tests;

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
enum Condition {
    Dice(String),
    Flag(Target, Flag, bool),
    AnyFlag(Target, Vec<i32>),
}

pub(in crate::parts) fn dice(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Condition::Dice(o.string("_probKey")?.into())))
}

pub(in crate::parts) fn abnormal(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    if o.word("_abnormalFlagKey")?.is_some() {
        return Err(o.reject("_abnormalFlagKey", Data("require a literal abnormal flag")));
    }
    Ok(Box::new(Condition::Flag(
        target(o, "_targetType")?,
        flag(o)?,
        o.bool("_isUnset")?,
    )))
}

pub(in crate::parts) fn flags(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let names = FLAGS.each_ref().map(|row| (row.name, row.flag as i32));
    Ok(Box::new(Condition::AnyFlag(
        target(o, "_targetType")?,
        o.members("_abnormalFlags", &names, Data("require abnormal flags"))?,
    )))
}

impl ActionNode for Condition {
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
        match self {
            // 32859B4, 29CEA88, 3B38F08.
            Self::Dice(key) => b.dice(b.fp(board, key, 0.).as_float(), "Dice"),
            // 32CE9E4: not Unit.stunned(), which also tests STUNNED_NO_AMPLIFY_DAMAGE.
            Self::Flag(who, flag, unset) => b
                .action_target(s, *who)
                .is_some_and(|id| b.unit(id).has(*flag) != *unset),
            // 32CEC5C.
            Self::AnyFlag(who, flags) => b.action_target(s, *who).is_some_and(|id| {
                flags
                    .iter()
                    .any(|&i| b.unit(id).has(FLAGS[i as usize].flag))
            }),
        }
    }
}
