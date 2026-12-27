//! What moves an enemy at once: a blink, a transport, a fall and forces (chapter 18 of P5_BATTLE_FRAMEWORK.md).
use super::{BattleController, BuffEvent, Reason};
use crate::engine::context::Layer;
use crate::engine::{Arg, EnemyState, Flag, Fp, InstanceId, ObjectPtr, UnitEvent};
use crate::math::{Vec2, is_zero, norm};
use crate::stage::GridPosition;
use crate::stage::map::MotionMode;
use crate::stage::route::RouteRef;

/// How a blink goes on: how long the enemy is hidden, and whether its clips take their whole time instead of a
/// quarter of a second each.
#[derive(Clone, Copy, Debug, Default)]
pub struct BlinkTime {
    pub hidden: f32,
    pub whole_clips: bool,
}

impl BattleController {
    /// Enemy.Blink 2B825EC along its way. Without a `time` it is there at once. `false` where it cannot stand.
    pub fn blink(
        &mut self,
        id: InstanceId,
        distance: f32,
        time: Option<BlinkTime>,
        skip_disappear: bool,
    ) -> bool {
        let distance = distance.max(0.01);
        let at = self.move_cursor(id);
        let to = self.predict_position(at, distance, false, skip_disappear);
        let grid = GridPosition::from_vector_position(to.0, to.1);
        if !self.map().passable(grid, self.enemy(id).path) {
            return false;
        }
        self.leave_combat(id);
        let direction = self.towards(id, to);
        if !is_zero(direction) {
            self.face_to(id, direction, false, false);
        }
        let Some(time) = time else {
            // BlinkWithoutSwitchToBlinkState 2B829FC, which asks again which way it goes (2B82AC0).
            let at = self.move_cursor(id);
            let to = self.predict_position(at, distance, true, skip_disappear);
            self.jump(id, to);
            return true;
        };
        let blink = &mut self.enemy_mut(id).blink;
        (blink.distance, blink.direct) = (distance, false);
        blink.time = time;
        self.request_state(id, EnemyState::Blink as i32);
        true
    }
    /// BlinkWithDirection 2B82BA4, to any place.
    pub fn blink_to(&mut self, id: InstanceId, to: Vec2, direction: Vec2, time: BlinkTime) {
        self.leave_combat(id);
        if !is_zero(direction) {
            self.face_to(id, direction, false, false);
        }
        let blink = &mut self.enemy_mut(id).blink;
        (blink.place, blink.time) = (to, time);
        self.request_state(id, EnemyState::Blink as i32);
    }
    /// Blink 2B82DA4 to a tile, in the time of the last one unless it is there `at_once`.
    pub fn blink_to_tile(&mut self, id: InstanceId, tile: GridPosition, at_once: bool) -> bool {
        if !self.map().passable(tile, self.enemy(id).path) {
            return false;
        }
        self.leave_combat(id);
        if at_once {
            self.jump(id, tile.center());
        } else {
            let blink = &mut self.enemy_mut(id).blink;
            (blink.direct, blink.tile) = (true, tile);
            self.request_state(id, EnemyState::Blink as i32);
        }
        true
    }
    /// ForceSetPositionByWorldCoords 2B83268, to any place.
    pub fn force_position(&mut self, id: InstanceId, to: Vec2) {
        self.leave_combat(id);
        self.jump(id, to);
    }
    /// 2B9B5C0-B794, in its last blink: a place at (0, 0) is none, and a tile goes before both.
    pub(crate) fn land(&mut self, id: InstanceId) {
        let blink = self.enemy(id).blink;
        let mut to = blink.place;
        if is_zero(to) {
            to = self.predict_position(self.main_cursor(id), blink.distance, true, false);
        }
        self.jump(
            id,
            if blink.direct {
                blink.tile.center()
            } else {
                to
            },
        );
    }
    pub(crate) fn transport_position(&mut self, id: InstanceId) -> (RouteRef, usize, Vec2, Vec2) {
        let cursor = self.cursor(self.main_cursor(id));
        let route = cursor.route.clone();
        let mut index = cursor.index;
        let mut pos = self.enemy(id).map_position();
        if self.unit(id).disappeared {
            let at = self.move_cursor(id);
            let c = self.cursor_mut(at);
            let mut i = c.index;
            while let Some(p) = c.points.get(i) {
                if p.data.kind == crate::stage::route::CheckpointData::APPEAR_AT_POS {
                    index = i;
                    pos = c.target(i);
                    break;
                }
                let next = c.peek(i);
                if next <= i {
                    break;
                }
                i = next;
            }
        }
        (route, index, pos, self.unit(id).face_to)
    }
    /// TransportInternal 2B83B00: onto another way, at its point `index`.
    pub(crate) fn transport(
        &mut self,
        id: InstanceId,
        (route, index): (RouteRef, usize),
        to: Vec2,
        direction: Vec2,
    ) {
        self.leave_combat(id);
        self.reassign_route(id, route, index);
        self.set_position(id, to);
        self.face_to(id, direction, false, false);
        self.update_current_tile(id, true);
    }
    /// isInCombat 2B7BBE8.
    fn leave_combat(&mut self, id: InstanceId) {
        if self.in_combat(id) {
            self.release_block(id);
        }
    }
    fn jump(&mut self, id: InstanceId, to: Vec2) {
        let direction = self.towards(id, to);
        self.set_position(id, to);
        if !is_zero(direction) {
            self.face_to(id, direction, false, false);
        }
    }
    /// Enemy.FallDown 2B81DDC into the hole at `tile`, for those that move by `mode`. It is over also if its
    /// state does not let it fall.
    pub(crate) fn common_fall_down(
        &mut self,
        id: InstanceId,
        tile: GridPosition,
        mode: MotionMode,
    ) -> bool {
        let enemy = self.enemy(id);
        let falls = (enemy.prefab.falls_reborn || self.alive(id))
            && self.alive_or_reborn(id)
            && enemy.motion() == mode
            && enemy.registered == Some(tile);
        if falls {
            self.raise(BuffEvent::BeforeFalldown, id, Layer::default());
            self.request_state(id, EnemyState::FallDown as i32);
            self.finish_me(id, Reason::Falldown);
        }
        falls
    }
    /// Whether the mode has the enemy `id` where it is now (2B983D8).
    pub(crate) fn is_place_valid(&self, id: InstanceId) -> bool {
        self.mode.is_grid_valid(self, self.grid(id))
    }
    /// CheckReadyToFallDown 2B820FC: a pushed one falls only once it lies still or somebody pulls it.
    pub fn ready_to_fall(&self, id: InstanceId) -> bool {
        let enemy = self.enemy(id);
        let slides = enemy.state() == Some(EnemyState::Unbalance)
            && enemy.forced.pulls.is_empty()
            && !is_zero(enemy.forced.velocity);
        self.alive(id) && !slides && enemy.state() != Some(EnemyState::FallDown)
    }

    /// Enemy.KnockBack 2B80F48.
    pub(crate) fn common_knock_back(
        &mut self,
        id: InstanceId,
        direction: Vec2,
        force: f32,
        turns: bool,
    ) {
        // 2B81054, 2B81064.
        if !self.alive(id) || self.unit(id).has(Flag::UnbalanceImmune) {
            return;
        }
        if !is_zero(direction) && turns {
            self.face_to(id, (-direction.0, -direction.1), false, false);
        }
        let scale = self.stage().move_multiplier.as_float();
        let enemy = self.enemy_mut(id);
        // Rigidbody2D.AddForce with Impulse leaves a kinematic body alone (libunity 57EA30).
        if enemy.body.dynamic {
            let mass = enemy.body.mass;
            let impulse = |d: f32| d * force * scale * 0.02 / mass;
            let (x, y) = enemy.forced.velocity;
            enemy.forced.velocity = (x + impulse(direction.0), y + impulse(direction.1));
        }
        self.protect_unbalance(id);
        self.request_state(id, EnemyState::Unbalance as i32);
    }
    /// UpdateUnbalanceProtectTime 2B90714.
    pub(crate) fn protect_unbalance(&mut self, id: InstanceId) {
        let until = self.fixed_play_time() + Fp::from_float(0.1);
        self.enemy_mut(id).forced.until = until;
    }
    /// _ResetPhysicsStatus 2B89E44.
    pub(crate) fn reset_physics(&mut self, id: InstanceId) {
        let only = self.only_unbalanced(id);
        let enemy = self.enemy_mut(id);
        enemy.only_unbalanced = only;
        enemy.forced = Default::default();
    }

    /// UnbalanceState._UpdateFriction 2B98500. Whether it still slides, or must for a while.
    pub(crate) fn slow_down(&mut self, id: InstanceId, dt: Fp) -> bool {
        /// Consts.GRAVITY 2686178, which is the length of Physics2D.gravity.
        const GRAVITY: f32 = 9.81;
        let now = self.fixed_play_time();
        let enemy = self.enemy_mut(id);
        let (x, y) = enemy.forced.velocity;
        // frictionFactor 2B7DC7C.
        let factor = (enemy.forced.friction + enemy.tile_friction).max(0.);
        let friction = enemy.body.mass * GRAVITY * -0.5 * factor;
        let speed = ((x * x + y * y).sqrt() + friction * dt.as_float()).max(0.);
        let (x, y) = norm((x, y));
        enemy.forced.velocity = (speed * x, speed * y);
        let until = enemy.forced.until;
        self.emit(UnitEvent::FrictionUpdated, id, Arg::Nothing);
        speed > 0.1 || now < until
    }

    /// Enemy.BeginPull 2B8129C. The force is one of this step alone (AddForce with Force).
    pub(crate) fn common_begin_pull(
        &mut self,
        id: InstanceId,
        source: ObjectPtr,
        direction: Vec2,
        force: f32,
    ) -> bool {
        if !self.alive(id) || self.unit(id).has(Flag::UnbalanceImmune) {
            return false;
        }
        // m_pullSources is a ListSet: one that pulls already is there once (71C7FF0).
        let pulls = &mut self.enemy_mut(id).forced.pulls;
        if !pulls.contains(&source) {
            pulls.push(source);
        }
        self.pull(id, direction, force);
        self.protect_unbalance(id);
        self.request_state(id, EnemyState::Unbalance as i32);
        if let Some(by) = self.puller(source) {
            let given = Layer {
                target: Some(ObjectPtr::new(self, id)),
                ..Default::default()
            };
            self.raise(BuffEvent::MakeEnemyUnbalanced, by, given);
        }
        true
    }
    /// StillPull 2B8161C.
    pub(crate) fn still_pull(
        &mut self,
        id: InstanceId,
        source: ObjectPtr,
        direction: Vec2,
        force: f32,
    ) -> bool {
        let pulled = self.alive(id)
            && !self.unit(id).has(Flag::UnbalanceImmune)
            && self.enemy(id).state() == Some(EnemyState::Unbalance)
            && !self.enemy(id).forced.disabled.contains(&source);
        if pulled {
            self.pull(id, direction, force);
        }
        pulled
    }
    /// From the direction towards the source, whose sign it turns (2B8143C, 2B817D4).
    fn pull(&mut self, id: InstanceId, (x, y): Vec2, force: f32) {
        let own = &mut self.enemy_mut(id).forced.force;
        *own = (own.0 + x * -force, own.1 + y * -force);
    }
    /// DisableCurrentStillPull 2B811C8.
    pub fn disable_pulls(&mut self, id: InstanceId) {
        let own = &mut self.enemy_mut(id).forced;
        own.disabled = own.pulls.clone();
    }
    /// _UpdatePullSources 2B98880 and _RemoveInvalidPullSources 2B8198C.
    pub(crate) fn is_pulled(&mut self, id: InstanceId) -> bool {
        let mut own = self.enemy(id).forced.clone();
        for list in [&mut own.pulls, &mut own.disabled] {
            list.retain(|source| source.lock(self).is_some());
        }
        let forced = &mut self.enemy_mut(id).forced;
        (forced.pulls, forced.disabled) = (own.pulls, own.disabled);
        !forced.pulls.is_empty()
    }
    /// TryEarlyStopPull 2B817E4: only the last one that pulls can stop it.
    pub(crate) fn stop_pull_early(&mut self, id: InstanceId, source: ObjectPtr) -> bool {
        self.is_pulled(id);
        let forced = &mut self.enemy_mut(id).forced;
        let stops = forced.pulls == [source];
        if stops {
            forced.velocity = (0., 0.);
        }
        stops
    }
    /// EndPull 2B81B2C.
    pub(crate) fn common_end_pull(&mut self, id: InstanceId, source: ObjectPtr) {
        let forced = &mut self.enemy_mut(id).forced;
        // List.Remove takes the first one.
        for list in [&mut forced.pulls, &mut forced.disabled] {
            if let Some(at) = list.iter().position(|&own| own == source) {
                list.remove(at);
            }
        }
        let unpulled = forced.pulls.is_empty();
        if unpulled && self.enemy(id).state() == Some(EnemyState::Unbalance) {
            self.tick_state(id, Fp::from(0));
        }
        if let Some(by) = self.puller(source).filter(|_| self.is_shot(source)) {
            let given = Layer {
                target: Some(ObjectPtr::new(self, id)),
                ..Default::default()
            };
            self.raise(BuffEvent::EndPulling, by, given);
        }
    }
    /// Who pulls by `source`: itself, or whoever has launched it (2B814F0-15E0).
    fn puller(&self, source: ObjectPtr) -> Option<InstanceId> {
        let own = source.lock(self)?;
        match self.is_shot(source) {
            true => self.shot(own).source.lock(self),
            false => (!self.is_enemy(own)).then_some(own),
        }
    }
    fn is_shot(&self, source: ObjectPtr) -> bool {
        source.lock(self).is_some_and(|own| self.is_projectile(own))
    }
}
