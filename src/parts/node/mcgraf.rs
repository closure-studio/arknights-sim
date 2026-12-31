//! Where the token of char_4230_mcnist lands when its projectile arrives.
use super::Site;
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::Snapshot;
use crate::engine::{BattleController, BlackboardValue::Number};
use crate::parts::target::tile::{BLACKLIST, Options};
use crate::read::{Object, Result};
use crate::stage::GridPosition;

/// AssignMcgrafTile 335B1B4: the first free tile from where the projectile arrived to the tile of the board.
#[derive(Debug)]
struct Assign(Options);
pub(in crate::parts) fn assign(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let mut options = o.get("_options")?.object()?;
    let read = Options::read(&mut options)?;
    options.close();
    Ok(Box::new(Assign(read)))
}
impl Assign {
    /// _TryAssignTile 335B490.
    fn takes(&self, b: &BattleController, at: GridPosition) -> bool {
        if !b.on_map(at) {
            return false;
        }
        let tile = b.tile(at);
        !tile.obstacle_like(0)
            && !BLACKLIST.contains(&&*tile.key)
            && self.0.verify(tile)
            && b.bottom(at).is_none()
    }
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
        let Some(from) = s.tile else {
            return false;
        };
        let own = b.board(board);
        let (Some(row), Some(col)) = (own.int("row"), own.int("col")) else {
            return false;
        };
        let (rows, cols) = (row - from.row, col - from.col);
        // 335B314, 335B318: only along a line.
        if rows != 0 && cols != 0 {
            return false;
        }
        let mut line = (0..=rows.abs().max(cols.abs())).map(|i| GridPosition {
            row: from.row + rows.signum() * i,
            col: from.col + cols.signum() * i,
        });
        let Some(at) = line.find(|&at| self.takes(b, at)) else {
            return false;
        };
        b.write(board, "row", Number(at.row as f32));
        b.write(board, "col", Number(at.col as f32));
        true
    }
}
