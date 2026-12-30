//! The fear controller owns the destination list and draws the route, not the action.
use super::*;
use crate::entity::cursor::{At, Slot};
use crate::math::{Vec2, is_zero};

#[derive(Debug)]
struct Fear(Target, Option<Cone>);
#[derive(Debug)]
struct Cone {
    from: Target,
    radius: f32,
    degrees: f32,
}

pub(in crate::parts) fn add(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Fear(
        target(o, "_targetType")?,
        Some(Cone {
            from: target(o, "_sourceType")?,
            radius: o.float("_rangeRadius")?,
            degrees: o.float("_maxDegree")?,
        }),
    )))
}
pub(in crate::parts) fn remove(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Fear(target(o, "_targetType")?, None)))
}

// CheckPositionInArcUnsigned 2AAE1C0 / OldVertionVector2DotAngle 99EC4D0.
pub(in crate::parts) fn angle(a: Vec2, b: Vec2) -> f32 {
    if is_zero(a) || is_zero(b) {
        return 90.;
    }
    let length = ((a.0 * a.0 + a.1 * a.1) * (b.0 * b.0 + b.1 * b.1)).sqrt();
    let dot = (a.0 * b.0 + a.1 * b.1) / length;
    (f64::from(dot.clamp(-1., 1.)).acos() as f32).to_degrees()
}
impl ActionNode for Fear {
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
        let (Some(id), Some(own)) = (
            b.action_target(s, self.0).filter(|&id| b.is_enemy(id)),
            s.buff,
        ) else {
            return false;
        };
        // 3363664.
        let Some(cone) = &self.1 else {
            b.remove_fear(id, own);
            return true;
        };
        // 335AA08: a missing source still installs an empty list.
        let mut tiles = Vec::new();
        if let Some(from) = b.action_target(s, cone.from) {
            let at = At {
                id,
                slot: Slot::Main,
            };
            if !b.has_cursor(at) {
                return false;
            }
            let route = &b.cursor(at).route;
            let (x, y) = b.ability_position(id);
            let (u, v) = b.ability_position(from);
            let value = |key: &str, fallback| {
                board
                    .and_then(|h| b.board(Some(h)).number(key))
                    .unwrap_or(fallback)
            };
            let limit = Fp::from_float(value("max_degree", cone.degrees));
            let radius = value("range_radius", cone.radius);
            tiles = crate::parts::target::range::circle_tiles(b, (x, y), radius);
            tiles.retain(|&tile| {
                let (p, q) = tile.center();
                !Fp::from_float(angle((x - u, y - v), (p - x, q - y))).above(limit)
                    && b.route_leads(route, tile)
                    && !b.tile(tile).key.contains("tile_end")
                    && !b.tile(tile).class.is_hole()
            });
        }
        b.add_fear(id, own, &tiles);
        true
    }
}
