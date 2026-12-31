//! The nodes with which the talent and the skills of char_1038_whitw2 reach its funnels.
use super::{Site, target};
use crate::engine::{
    BattleController,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::parts::ability::funnel::{extra, whitw2};
use crate::read::{Fields, Object, Result};

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
struct AddFunnels {
    who: Target,
    names: Vec<String>,
    count: i32,
}
pub(in crate::parts) fn add_funnels(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(AddFunnels {
        who: target(o, "_source")?,
        names: o.words("_abilityNames")?,
        count: o.int("_addCnt")?,
    }))
}
impl ActionNode for AddFunnels {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// 32FC82C
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let who = b.action_target(s, self.who);
        who.filter(|&id| b.any_unit(id).is_some())
            .is_some_and(|id| extra::add(b, id, &self.names, self.count))
    }
}

#[derive(Debug)]
struct AttachWolf {
    source: Target,
    target: Target,
    name: String,
}
pub(in crate::parts) fn attach_wolf(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(AttachWolf {
        source: target(o, "_sourceType")?,
        target: target(o, "_targetType")?,
        name: o.word("_abilityName")?.unwrap_or_default(),
    }))
}
impl ActionNode for AttachWolf {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// 3368EB4
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let unit = |who| {
            b.action_target(s, who)
                .filter(|&id| b.any_unit(id).is_some())
        };
        let (Some(source), Some(target)) = (unit(self.source), unit(self.target)) else {
            return false;
        };
        let board = b.board(board);
        let name = board.text(super::ABILITY).unwrap_or(&self.name);
        let (false, Some(index)) = (name.is_empty(), board.int("value")) else {
            return false;
        };
        b.named_ability(source, name)
            .is_some_and(|a| whitw2::attach(b, &a, target, index))
    }
}
