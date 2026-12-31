//! Package b3 action nodes.
use super::{Site, target};
use crate::engine::{
    BattleController as Battle, BlackboardValue as Value, Fp,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::parts::target::Comparison;
use crate::read::{Object, Result};

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
enum Action {
    /// CheckTargetGridPositionRowOrColWithBB (Execute 32F5B30).
    GridAxis {
        who: Target,
        row: bool,
        key: String,
        compare: Comparison,
    },
    /// AddAttractToTargetRootTile (Execute 335A730): the source, then the target.
    AttractToRoot(Target, Target),
    /// AssignTokenCardCntToBB (Execute 31AB2D0): the key, and whether it is the most the card can stack.
    CardCount(Target, String, bool),
}

pub(in crate::parts) fn grid_axis(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::GridAxis {
        who: target(o, "_target")?,
        row: o.bool("_checkRow")?,
        key: o.string("_blackboardKey")?.into(),
        compare: Comparison::read(o, "_compareType")?,
    }))
}
pub(in crate::parts) fn attract_to_root(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::AttractToRoot(
        target(o, "_sourceType")?,
        target(o, "_targetType")?,
    )))
}
pub(in crate::parts) fn card_count(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::CardCount(
        target(o, "_targetType")?,
        o.string("_countKey")?.into(),
        o.bool("_assignMaxCount")?,
    )))
}

impl ActionNode for Action {
    // 32F5AC8, 335A6C8, 31AB268.
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        match self {
            Self::GridAxis {
                who,
                row,
                key,
                compare,
            } => b.action_target(s, *who).is_some_and(|id| {
                let at = b.grid(id);
                let own = if *row { at.row } else { at.col };
                compare.test(Fp::from(own), b.fp(board, key, 0.))
            }),
            Self::AttractToRoot(source, who) => {
                let enemy = b.action_target(s, *who).filter(|&id| b.is_enemy(id));
                let source = b.action_target(s, *source);
                let (Some(source), Some(id), Some(buff)) = (source, enemy, s.buff) else {
                    return false;
                };
                // 335A8E8: slot 52, the root tile of the source.
                let Some(tile) = b.root_tile(source) else {
                    return false;
                };
                b.attract(id, buff, tile);
                true
            }
            Self::CardCount(who, key, most) => {
                // 31AB478-31AB4B4: a token asks for its own card, another for the one that is linked.
                let own = b.action_target(s, *who).filter(|&id| b.is_character(id));
                let card = own.and_then(|id| b.related_card(id, !b.character_data(id).is_token()));
                let Some(card) = card.filter(|&c| b.card_data(c).is_token()) else {
                    return false;
                };
                let card = b.card(card);
                let count = if *most { card.max_stack } else { card.stock };
                b.write(board, key, Value::Number(count as f32));
                true
            }
        }
    }
}
