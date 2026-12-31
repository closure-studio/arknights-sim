use super::{Site, target};
use crate::engine::{
    BattleController,
    BlackboardValue::Number,
    Reason,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::read::{Object, Result, every};
use crate::stage::{GridPosition as Grid, level::grid};

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
enum Action {
    Projectile(String, String, bool),
    Reach(Target, String, String, bool),
    Clear(Target),
    Overlap(Target, bool, Tiles),
}

#[derive(Debug)]
enum Tiles {
    Offsets(Vec<Grid>),
    Root,
    ExceptRoot,
    None,
}

pub(in crate::parts) fn projectile(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Projectile(
        o.string("_rowKey")?.into(),
        o.string("_colKey")?.into(),
        o.bool("_useSourceManagedProjectile")?,
    )))
}

pub(in crate::parts) fn reach(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Reach(
        target(o, "_targetEnemyType")?,
        o.string("_rowKey")?.into(),
        o.string("_colKey")?.into(),
        o.bool("_avoidObstacleLike")?,
    )))
}

pub(in crate::parts) fn clear(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Clear(target(o, "_targetType")?)))
}

pub(in crate::parts) fn overlap(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let tiles = if o.bool("_useOffset")? {
        o.ignore(
            crate::read::Unused::Native,
            &["_onlyRootTile", "_allTilesExceptRootTile"],
        );
        Tiles::Offsets(every(o.get("_offsets")?.indexed()?.map(grid))?)
    } else {
        o.ignore(crate::read::Unused::Native, &["_offsets"]);
        if o.bool("_onlyRootTile")? {
            o.ignore(crate::read::Unused::Native, &["_allTilesExceptRootTile"]);
            Tiles::Root
        } else if o.bool("_allTilesExceptRootTile")? {
            Tiles::ExceptRoot
        } else {
            Tiles::None
        }
    };
    Ok(Box::new(Action::Overlap(
        target(o, "_sourceType")?,
        o.bool("_isEnable")?,
        tiles,
    )))
}

impl ActionNode for Action {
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
            // 31A6AB4: an expired first entry replaces the snapshot too.
            Self::Projectile(row, col, managed) => {
                let mut shot = s.projectile;
                if let Some(ptr) = s
                    .source
                    .filter(|_| *managed)
                    .and_then(|id| b.managed_shots(id).first().copied())
                {
                    shot = ptr.lock(b);
                }
                let (Some(p), Some(_)) = (shot, board) else {
                    return false;
                };
                let [x, y, _] = b.shot(p).position;
                let at = Grid::from_vector_position(x, y);
                b.write(board, row, Number(at.row as f32));
                b.write(board, col, Number(at.col as f32));
            }
            // 32F7F10 / 29697C8: the requested tile is the start, not the goal.
            Self::Reach(who, row, col, avoid) => {
                let Some(id) = b.action_target(s, *who).filter(|&id| b.is_enemy(id)) else {
                    return false;
                };
                let bb = b.board(board);
                let Some((col, row)) = bb.int(col).zip(bb.int(row)) else {
                    return false;
                };
                let at = Grid { row, col };
                return b.map().contains(at)
                    && b.stage()
                        .reachable(b.enemy(id).motion(), at, b.grid(id), *avoid);
            }
            // 33593AC / 27B94BC
            Self::Clear(who) => {
                let Some(id) = b.action_target(s, *who).filter(|&id| b.is_character(id)) else {
                    return false;
                };
                if let Some(other) = b
                    .root_tile(id)
                    .and_then(|g| b.bottom(g))
                    .filter(|&x| x != id)
                {
                    b.finish_me(other, Reason::Other);
                }
            }
            // 32C12A8 / 2993824: invalid offsets stop without undoing previous writes.
            Self::Overlap(who, enable, tiles) => {
                let Some(root) = b.action_target(s, *who).and_then(|id| b.root_tile(id)) else {
                    return false;
                };
                match tiles {
                    Tiles::Offsets(offsets) => {
                        for d in offsets {
                            let at = Grid {
                                row: root.row.wrapping_add(d.row),
                                col: root.col.wrapping_add(d.col),
                            };
                            if !b.map().contains(at) {
                                return false;
                            }
                            b.tile_mut(at).overlap = *enable;
                        }
                    }
                    Tiles::Root => b.tile_mut(root).overlap = *enable,
                    Tiles::ExceptRoot => {
                        for col in 0..b.map().width as i32 {
                            for row in 0..b.map().height as i32 {
                                let at = Grid { row, col };
                                if at != root {
                                    b.tile_mut(at).overlap = *enable;
                                }
                            }
                        }
                    }
                    Tiles::None => return false,
                }
            }
        }
        true
    }
}
