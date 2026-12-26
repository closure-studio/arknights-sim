//! Nodes that change what the player has: the cost, the places for operators and the life points.
use super::{Site, optional_key, target};
use crate::engine::BattleController;
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::read::{Object, Result, Unused};

#[derive(Clone, Copy, Debug)]
enum Asset {
    Cost,
    MaxCost {
        /// `_ensureCurCostNotExceedMax`, which only a node that takes something has (31D59E4-FC).
        ensures: bool,
    },
    CharacterLimit(bool),
    LifePoint(bool),
    TempLifePoint,
}

/// Adds an entry of the board to an `asset`, or takes it away. Its source is a unit, or nobody.
#[derive(Debug)]
struct ModifyAsset {
    asset: Asset,
    source: ActionTargetType,
    key: Option<String>,
    minus: bool,
}

/// ModifyCost 31D48D8.
pub(in crate::parts) fn modify_cost(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    // Whether the number shows.
    let shows = &["_forceToDisplayNumber", "_forceToDisplayNegativeNumber"];
    node.ignore(Unused::Battle, shows);
    let (source, key) = (
        target(node, "_sourceType"),
        optional_key(node, "_blackboardKey"),
    );
    Ok(Box::new(ModifyAsset {
        asset: Asset::Cost,
        source: source?,
        key: key?,
        minus: false,
    }))
}

/// ModifyMaxCost 31D5890.
pub(in crate::parts) fn modify_max_cost(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (source, minus) = (target(node, "_sourceType"), node.bool("_isMinus"));
    let ensures = node.bool("_ensureCurCostNotExceedMax");
    let (source, minus, ensures) = (source?, minus?, ensures?);
    Ok(Box::new(ModifyAsset {
        asset: Asset::MaxCost {
            ensures: minus && ensures,
        },
        source,
        key: Some("max_cost".into()),
        minus,
    }))
}

/// ModifyCharacterLimit 31D5D70.
pub(in crate::parts) fn modify_character_limit(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let by_source = node.bool("_getPlayerSideSource");
    let (source, key, minus) = (
        target(node, "_sourceType"),
        optional_key(node, "_blackboardKey"),
        node.bool("_isMins"),
    );
    Ok(Box::new(ModifyAsset {
        asset: Asset::CharacterLimit(by_source?),
        source: source?,
        key: key?,
        minus: minus?,
    }))
}

/// ModifyLifePoint 31D615C.
pub(in crate::parts) fn modify_life_point(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let exit = node.bool("_isReachExit");
    let (source, key, minus) = (
        target(node, "_sourceType"),
        optional_key(node, "_blackboardKey"),
        node.bool("_isSub"),
    );
    Ok(Box::new(ModifyAsset {
        asset: Asset::LifePoint(exit?),
        source: source?,
        key: key?,
        minus: minus?,
    }))
}

/// AddTempLifePoint 31D6478.
pub(in crate::parts) fn add_temp_life_point(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(ModifyAsset {
        asset: Asset::TempLifePoint,
        source: target(node, "_sourceType")?,
        key: Some("life_point".into()),
        minus: false,
    }))
}

impl ActionNode for ModifyAsset {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let source = battle.action_target(snapshot, self.source);
        let key = self.key.as_ref();
        let written = key.and_then(|key| battle.board(board).int(key));
        let amount = written.unwrap_or(0);
        let change = if self.minus { -amount } else { amount };
        match self.asset {
            Asset::Cost => battle.modify_cost(source, change),
            Asset::MaxCost { ensures } => battle.modify_max_cost(source, change, ensures),
            // 31D5E48.
            Asset::CharacterLimit(_) if key.is_none() => return false,
            Asset::CharacterLimit(from_source) => {
                return battle.modify_character_limit(source, change, from_source);
            }
            Asset::LifePoint(exit) => {
                use crate::engine::PlayerSide as Side;
                if battle.mode.remote_cooperation() {
                    return battle.modify_life_point(source, amount, Side::SideA, exit)
                        && battle.modify_life_point(source, amount, Side::SideB, exit);
                }
                return battle.modify_life_point(source, change, Side::Default, exit);
            }
            Asset::TempLifePoint => return battle.add_temp_life_point(source, change),
        }
        true
    }
}
