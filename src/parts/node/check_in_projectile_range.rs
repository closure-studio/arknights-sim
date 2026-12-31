//! CheckInProjectileRange 32816E0: whether a marked projectile that the target manages reaches its tile.
use super::{Site, target};
use crate::engine::BattleController;
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::read::{Object, Result};
use crate::stage::GridPosition;

#[derive(Debug)]
struct InProjectileRange {
    target: ActionTargetType,
    tag: String,
    range: String,
    direction: String,
}
pub(in crate::parts) fn read(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(InProjectileRange {
        target: target(o, "_targetType")?,
        tag: o.string("_tagKey")?.into(),
        range: o.string("_rangeKey")?.into(),
        direction: o.string("_dirKey")?.into(),
    }))
}
impl ActionNode for InProjectileRange {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.operator(s, self.target) else {
            return false;
        };
        let shots = b.managed_shots(id).clone();
        // 2AABC50: the tile below the unit, and no other for one that is not an enemy.
        let at = b.grid(id);
        // 32818B0: the newest first.
        shots.iter().rev().any(|ptr| {
            let Some(shot) = ptr.lock(b) else {
                return false;
            };
            let shot = b.shot(shot);
            let board = b.board(Some(&shot.payload.board));
            if board.truth(&self.tag) != Some(true) {
                return false;
            }
            let range = board.text(&self.range).unwrap_or("0-1");
            let direction = board.int(&self.direction).unwrap_or(0);
            let [x, y, _] = shot.position;
            // 2AAC71C: an unknown range reaches nobody.
            (0..4).contains(&direction)
                && b.game()
                    .is_some_and(|game| game.run.ranges.contains_key(range))
                && b.footprint(
                    range,
                    GridPosition::from_vector_position(x, y),
                    direction as u8,
                )
                .contains(&at)
        })
    }
}
