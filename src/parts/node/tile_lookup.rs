//! Nodes that look tiles up: CheckTileInRange, CheckCurrentTileEnemyRouteSpecificPoint and IgniteAllReedTile.
use super::envs::box_of;
use super::{Site, target};
use crate::engine::{
    BattleController,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::parts::target::range::circle_tiles;
use crate::read::{Fields, Object, Result, Unused};

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
enum Lookup {
    /// CheckTileInRange 32ECC0C.
    InRange {
        of: Target,
        range: String,
        /// None for the tiles of the range.
        radius: Option<f32>,
        keys: Vec<String>,
    },
    /// CheckCurrentTileEnemyRouteSpecificPoint 32F78FC, which knows no point but the end.
    RouteEnd(Target, bool),
    /// IgniteAllReedTile 32C0CB4.
    Reeds,
}

pub(in crate::parts) fn in_range(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let radius = if o.bool("_useCircle")? {
        Some(o.float("_radius")?)
    } else {
        o.ignore(Unused::Native, &["_radius"]);
        None
    };
    Ok(Box::new(Lookup::InRange {
        of: target(o, "_sourceType")?,
        range: o.word("_rangeId")?.unwrap_or_default(),
        radius,
        keys: o.words("_tileKeys")?,
    }))
}
pub(in crate::parts) fn route_end(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Lookup::RouteEnd(
        target(o, "_targetType")?,
        o.bool("_isCheckEndPoint")?,
    )))
}
pub(in crate::parts) fn reeds(_: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Lookup::Reeds))
}

impl ActionNode for Lookup {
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
            Self::InRange {
                of,
                range,
                radius,
                keys,
            } => {
                // 32ECD54: without a board the circle wants a range too.
                let Some(id) = b
                    .action_target(s, *of)
                    .filter(|_| board.is_some() || !range.is_empty())
                else {
                    return false;
                };
                let own = b.board(board);
                let tiles = if let Some(radius) = radius {
                    let [x, y, _] = b.root_position(id);
                    let radius = own.number("range_radius").unwrap_or(*radius);
                    circle_tiles(b, (x, y), radius)
                } else {
                    let range = own.text("range_id").unwrap_or(range);
                    box_of(b, (b.grid(id), b.unit(id).direction), range)
                };
                tiles
                    .into_iter()
                    .any(|at| keys.iter().any(|key| **key == *b.tile(at).key))
            }
            Self::RouteEnd(of, end) => {
                let Some(id) = b.action_target(s, *of).filter(|&id| b.is_enemy(id)) else {
                    return false;
                };
                let route = &b.cursor(b.main_cursor(id)).route;
                *end && b.stage().routes.get(route).data.end == b.grid(id)
            }
            Self::Reeds => {
                crate::parts::tile::live::ignite_reeds(b);
                true
            }
        }
    }
}
