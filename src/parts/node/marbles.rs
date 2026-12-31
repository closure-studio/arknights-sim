//! MarblesApplyForceWithTarget 3168D48: two enemies that meet push each other.
use super::{Site, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{BattleController, Blackboard, Forces, InstanceId};
use crate::entity::Attribute;
use crate::math::{EPS, Vec2, norm};
use crate::parts::unit::bounce::lose_speed;
use crate::read::{Object, Result};

/// collisionForceLimit and transforForceValue (269B364).
const FORCES: [(f32, i32); 4] = [(0., 0), (50., 2), (70., 2), (1000., 3)];
const MOST: i32 = 10; // 269B158, 31693EC

#[derive(Debug)]
struct Collide {
    source: ActionTargetType,
    target: ActionTargetType,
    turns: bool,
    forces: Forces,
}
pub(in crate::parts) fn collide(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Collide {
        source: target(o, "_source")?,
        target: target(o, "_target")?,
        turns: o.bool("_changeFaceByDirection")?,
        forces: site
            .t
            .forces(site.user.log, "pushForces", "pushForceZeroIndex")?,
    }))
}

fn rolls(b: &BattleController, id: InstanceId) -> bool {
    b.enemy(id).steering.class.marbles().is_some()
}
/// CalculateSourceCollisionForce 269AE34: where the hit moves `source`, and with which force.
fn collision(b: &BattleController, source: InstanceId, target: InstanceId) -> (Vec2, i32) {
    let [from, to] = [source, target].map(|id| b.enemy(id).map_position());
    let away = norm((from.0 - to.0, from.1 - to.1));
    let way = norm(if rolls(b, source) {
        b.velocity(source)
    } else {
        b.enemy(source).last_direction
    });
    let against = -(away.1 * way.1) - away.0 * way.0;
    let [own, other] = [source, target].map(|id| b.unit(id).mass_level() as f32);
    let speed = b.unit(target).get(Attribute::MoveSpeed).as_float();
    let force = (other * 0.6 * (against.abs() * speed).sqrt() + other - own) * 10.;
    let level = FORCES.iter().find(|&&(limit, _)| limit > force);
    let most = if against - 0.5 > EPS { 2 } else { MOST };
    (away, level.map_or(0, |&(_, level)| level).min(most))
}
/// The force with the entries of `delta_force` for a hit of `target` on `source` (31693A0).
fn add(
    b: &BattleController,
    board: &Blackboard,
    (source, target): (InstanceId, InstanceId),
    force: i32,
) -> i32 {
    let words = |key| board.text(key).unwrap_or_default().split('|');
    let all = words("source")
        .zip(words("target"))
        .zip(words("delta_force"));
    let own =
        all.filter(|((from, to), _)| *b.unit_key(target) == **from && *b.unit_key(source) == **to);
    own.map(|(_, by)| by.trim().parse().unwrap_or(0))
        .fold(force, |force, by: i32| (force + by).min(MOST))
}
/// _RotateDirection 316995C
fn rotate((x, y): Vec2, degrees: f32) -> Vec2 {
    let angle = (y.atan2(x) * 57.295_78 + degrees) * 0.017_453_292;
    let (sin, cos) = angle.sin_cos();
    norm((cos, sin))
}
impl ActionNode for Collide {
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
        let [source, target] = [self.source, self.target]
            .map(|of| b.action_target(s, of).filter(|&id| b.is_enemy(id)));
        let Some((source, target)) = source.zip(target) else {
            return false;
        };
        let board = b.board(board).clone();
        let angle = board.number("angle").unwrap_or(0.);
        let push = |b: &mut BattleController, id, by| {
            let (away, level) = collision(b, id, by);
            let level = add(b, &board, (id, by), level);
            let force = self.forces.at(level - b.unit(id).mass_level());
            if force > EPS {
                b.knock_back(id, rotate(away, angle), force, self.turns);
            }
            level
        };
        // 31694F4: the second one sees the first one after its push.
        let own = push(b, source, target);
        let other = push(b, target, source);
        if rolls(b, source) {
            lose_speed(b, source, own);
        } else if rolls(b, target) {
            lose_speed(b, target, other);
        }
        true
    }
}
