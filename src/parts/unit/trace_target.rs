//! Torappu.Battle.TraceTargetEnemy (cs 1127074): it goes straight to whom its ability finds, and by its route
//! without one.
use super::enemy::EnemyClass;
use crate::engine::{BattleController, InstanceId, UnitClass};
use crate::entity::cursor::{At, Slot};
use crate::math::{Vec2, is_zero, norm};
use crate::read::{Fields, Result};
use crate::stage::GridPosition;
use std::sync::Arc;

/// The abilities whose selectors it asks.
const TARGET: usize = 0;
const BALL: usize = 1;

#[derive(Debug)]
pub(super) struct TraceTarget {
    /// `_searchAroundBall`.
    around_ball: bool,
}

impl TraceTarget {
    pub fn read(d: &mut dyn Fields) -> Result<Arc<dyn UnitClass>> {
        Ok(Arc::new(Self {
            around_ball: d.truth("_searchAroundBall")?,
        }))
    }
}

/// Whom the selector of its ability `which` finds first around `at`.
fn first(
    battle: &mut BattleController,
    id: InstanceId,
    which: usize,
    at: Vec2,
) -> Option<InstanceId> {
    let unit = battle.unit(id);
    let ability = unit.parts[unit.combat.refers[which]?.0].clone();
    let selector = battle.ability(&ability).selector.clone()?;
    let input = battle.input_target(&ability);
    battle
        .find_targets_at(&selector, at, input)?
        .first()
        .copied()
}

/// _MoveToTarget 2BC14C4.
fn approach(battle: &mut BattleController, id: InstanceId, target: InstanceId, dt: f32) {
    let (x, y) = battle.enemy(id).map_position();
    let speed = battle.enemy(id).speed(battle.stage());
    let grid = GridPosition::from_vector_position(x, y);
    let (direction, away) = if !battle.map().contains(grid) {
        let (dx, dy) = battle.map().go_back(grid);
        battle.set_position(id, (x + (dx * speed) * dt, y + (dy * speed) * dt));
        battle.enemy_mut(id).hanging = is_zero((dx, dy));
        ((dx, dy), (1., 1.))
    } else {
        let [a, b, _] = battle.root_position(target);
        let main = At {
            id,
            slot: Slot::Main,
        };
        let from = battle.locator(main);
        let to = (a - from.0, b - from.1);
        let away = (a - x, b - y);
        let step = speed * dt;
        // The original compares the distance with the square of the step.
        if (to.0 * to.0 + to.1 * to.1).sqrt() <= step * step {
            battle.set_position(id, (a, b));
            let direction = norm(to);
            battle.enemy_mut(id).hanging = is_zero(direction);
            (direction, away)
        } else {
            let direction = norm(away);
            let (dx, dy) = battle.move_delta(id, direction, dt);
            battle.set_position(id, (dx + x, dy + y));
            (norm(direction), away)
        }
    };
    battle.look_where_it_goes(id, direction, away);
}

impl UnitClass for TraceTarget {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }
    fn refers(&self) -> &'static [&'static str] {
        &["_searchTargetAbility", "_searchBallAbility"]
    }

    /// 2BC0E0C.
    fn move_by_route(&self, battle: &mut BattleController, id: InstanceId, dt: f32) {
        let mut at = battle.enemy(id).map_position();
        if self.around_ball {
            let ball = first(battle, id, BALL, at);
            if let Some(ball) = ball.filter(|&ball| battle.unit(ball).class.is_football()) {
                at = battle.enemy(ball).map_position();
            }
        }
        match first(battle, id, TARGET, at) {
            Some(target) => approach(battle, id, target, dt),
            None => EnemyClass.move_by_route(battle, id, dt),
        }
    }
}
