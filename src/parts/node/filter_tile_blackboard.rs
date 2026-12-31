//! FilterTileBlackboard 32D566C: a value that the tile has.
use super::live::action_tile;
use super::{Site, optional_key, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{BattleController, Fp};
use crate::parts::target::Comparison;
use crate::read::{Object, Result, Unused};

#[derive(Debug)]
struct Filter {
    root: bool,
    old: bool,
    target: ActionTargetType,
    key: Option<String>,
    value: i32,
    other: Option<String>,
    compare: Comparison,
}

pub(in crate::parts) fn read(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let root = node.bool("_useTargetRoottile")?;
    let old = if root {
        node.ignore(Unused::Native, &["_useTargetOldTile"]);
        false
    } else {
        node.bool("_useTargetOldTile")?
    };
    Ok(Box::new(Filter {
        root,
        old,
        target: target(node, "_targetType")?,
        key: optional_key(node, "_blackboardKey")?,
        value: node.int("_valueToCompare")?,
        other: optional_key(node, "_anotherKeyToCompare")?,
        compare: Comparison::read(node, "_condType")?,
    }))
}

impl ActionNode for Filter {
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
        let at = action_tile(b, s, self.target, self.root, self.old);
        let Some((at, key)) = at.zip(self.key.as_ref()) else {
            return false;
        };
        // 2996268.
        let has = b.tile_board(at).and_then(|tile| tile.number(key));
        let has = Fp::from_float(has.unwrap_or(0.));
        let value = self.value as f32;
        let value = self
            .other
            .as_ref()
            .map_or(Fp::from(self.value), |other| b.fp(board, other, value));
        self.compare.test(has, value)
    }
}
