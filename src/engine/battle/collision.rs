//! OnCollisionEnter2D of the units: whose solid colliders have begun to touch (chapter 18 of
//! P5_BATTLE_FRAMEWORK.md). How the tiles stop an enemy is for `crate::entity::Solid`.
use super::BattleController;
use crate::engine::InstanceId;

impl BattleController {
    /// The callbacks of Physics2D.Simulate, to both.
    pub(in crate::engine) fn enter_collisions(&mut self) {
        let solids: Vec<_> = self
            .enemies()
            .filter_map(|(id, enemy)| {
                Some((
                    id,
                    enemy.body.solid?,
                    enemy.body.dynamic,
                    enemy.map_position(),
                ))
            })
            .collect();
        let mut pairs = Vec::new();
        for (i, (one, own, moves, at)) in solids.iter().enumerate() {
            for (other, solid, dynamic, there) in &solids[i + 1..] {
                let meets = (*moves || *dynamic) && own.meets(solid.layer);
                if meets && own.touches(*at, solid, *there) {
                    pairs.push((*one, *other));
                }
            }
        }
        let uids = |battle: &Self, (a, b): (InstanceId, InstanceId)| {
            (battle.instance_uid(a), battle.instance_uid(b))
        };
        let now = pairs.iter().map(|&pair| uids(self, pair)).collect();
        let before = match self.game() {
            Some(_) => std::mem::replace(&mut self.running_game().collisions, now),
            None => return,
        };
        pairs.retain(|&pair| !before.contains(&uids(self, pair)));
        for (one, other) in pairs {
            self.collision_enter(one, other);
            self.collision_enter(other, one);
        }
    }
}
