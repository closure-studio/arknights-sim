use super::BattleController;
use crate::engine::{EnemyState, Flag, InstanceId};
use crate::math::{EPS, Vec2, is_zero, nds};

/// `pushForces` of data/excel/gamedata_const.json, and its `pushForceZeroIndex`. Loading a skill that
/// pushes requires these values there.
pub(crate) const FORCES: [f32; 7] = [0., 100., 200., 400., 450., 530., 580.];
pub(crate) const ZERO_INDEX: i32 = 3;

impl BattleController {
    /// Nodes.Knockback 327A3D8 without `_useSourceDirection`: `source` pushes the enemy `target` straight
    /// away from itself, wherever it looks. `force` is the level that the buff gives, and a mass level three
    /// above the sum moves nothing. Returns what the node does: whether there is any force (327A750).
    pub(crate) fn push(&mut self, source: InstanceId, target: InstanceId, force: i32) -> bool {
        // BattleFormula.CalculatePushForce 2735E20.
        let level = force + self.unit(source).force_level() - self.unit(target).mass_level();
        let force = FORCES[(ZERO_INDEX + level).clamp(0, FORCES.len() as i32 - 1) as usize];
        if force <= EPS {
            return false;
        }
        // 327A5E4-F8, of any unit.
        let [from, to] = [source, target].map(|id| self.root_position(id));
        self.knock_back(target, nds((to[0] - from[0], to[1] - from[1])), force);
        true
    }

    /// Enemy.KnockBack 2B80F48.
    pub(super) fn knock_back(&mut self, target: InstanceId, direction: Vec2, force: f32) {
        // 2B81054, 2B81064.
        if !self.alive(target) || self.unit(target).has(Flag::UnbalanceImmune) {
            return;
        }
        if !is_zero(direction) {
            self.face_to(target, (-direction.0, -direction.1), false, false);
        }
        let now = self.fixed_play_time();
        self.enemy_mut(target).push(direction, force, now);
        self.request_state(target, EnemyState::Unbalance as i32);
    }
}
