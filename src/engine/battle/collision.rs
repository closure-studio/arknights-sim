//! What a pushed enemy runs into besides the map, and OnCollisionEnter2D of the units (chapter 18 of
//! P5_BATTLE_FRAMEWORK.md). How it stops there is for `crate::entity::Solid`.
use super::BattleController;
use crate::engine::{InstanceId, Shape};
use crate::entity::{Obstacle, ObstacleKey, Toucher};
use crate::math::Vec2;

impl BattleController {
    /// The fixed boxes of DeathArea, solid auras whose prefab has no trigger there (AuraAbility.Awake
    /// 3071C40 leaves that as it is), and units in UNBALANCE with a kinematic body.
    /// Moving pairs are solved together in Physics2D.Simulate (58DDCC).
    pub(in crate::engine) fn obstacles(&self) -> Vec<Obstacle> {
        let pushed = |other: i32| {
            let mut enemies = self.enemies();
            enemies.any(|(_, enemy)| {
                enemy.body.dynamic && enemy.solid().is_some_and(|solid| solid.meets(other))
            })
        };
        let Some(game) = self.game() else {
            return Vec::new();
        };
        let map = &game.stage().map;
        let anchor = map.anchor();
        let world = |(x, y): Vec2| (x + anchor.0, y + anchor.1);
        let mut found = Vec::new();
        const BORDER: i32 = 13;
        if pushed(BORDER) {
            for (i, (center, size)) in map.border().into_iter().enumerate() {
                let shape = Shape::Box { center, size };
                found.push(Obstacle::of_range(
                    ObstacleKey::Border(i),
                    BORDER,
                    anchor,
                    &shape,
                ));
            }
        }
        for (id, enemy) in self.enemies() {
            let still = enemy.solid().filter(|_| !enemy.body.dynamic);
            if let Some(solid) = still.filter(|solid| pushed(solid.layer)) {
                let key = ObstacleKey::Unit(self.instance_uid(id));
                found.push(Obstacle::of_unit(key, world(enemy.map_position()), solid));
            }
        }
        for (ability, shapes, layer) in self.solid_auras() {
            let owner = self.ability(ability).owner.lock(self);
            let Some(owner) = owner.filter(|&id| self.unit_object_active(id) && pushed(layer))
            else {
                continue;
            };
            let at = world(self.ability_position(owner));
            for (i, shape) in shapes.iter().enumerate() {
                let key =
                    ObstacleKey::Aura(self.instance_uid(owner), self.ability(ability).path, i);
                found.push(Obstacle::of_range(key, layer, at, shape));
            }
        }
        found
    }

    /// The auras that watch for contacts with colliders that are no triggers: these as they lie now, and their layer.
    fn solid_auras(&self) -> impl Iterator<Item = (&crate::entity::AbilityRef, Vec<Shape>, i32)> {
        self.contacts.iter().filter_map(|watch| {
            let Toucher::Aura(ability, range) = &watch.owner else {
                return None;
            };
            let range = self.ranges.get(range);
            let (layer, direction) = (range.solid()?, self.range_direction(range));
            let shapes = range
                .mounted(direction)
                .map(|shape| shape.turned(direction));
            Some((ability, shapes.collect(), layer))
        })
    }

    /// 315B628–315B6AC. A begun manifold already has contacts; the other collider need not be a unit.
    fn notify_solid(&mut self, id: InstanceId) {
        let tree = self.unit(id).combat.tree.clone();
        for path in &tree.solid_abilities {
            let receiver = self
                .unit(id)
                .attached
                .iter()
                .find(|a| self.ability(a).path == *path);
            let Some(a) = receiver.cloned() else { continue };
            if self.ability(&a).attached
                && self.ability(&a).owner.lock(self) == Some(id)
                && self.alive(id)
            {
                self.solid_contact(&a);
            }
        }
    }

    /// The callbacks of Physics2D.Simulate, to both. The object of a tile or of an ability has no Entity.
    pub(in crate::engine) fn enter_collisions(&mut self, begun: Vec<(InstanceId, ObstacleKey)>) {
        for (one, key) in begun {
            self.notify_solid(one);
            let ObstacleKey::Unit(uid) = key else {
                continue;
            };
            let other = {
                let mut enemies = self.enemies();
                enemies.find(|&(id, _)| self.instance_uid(id) == uid)
            };
            if let Some(other) = other.map(|(id, _)| id) {
                self.notify_solid(other);
                self.collision_enter(one, other);
                self.collision_enter(other, one);
            }
        }
    }
}
