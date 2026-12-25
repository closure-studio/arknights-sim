use super::BattleController;
use crate::engine::context::Layer;
use crate::engine::{BuffEvent, InstanceId};
use crate::math::{EPS, Vec2, nds};

/// `pushForces` of data/excel/gamedata_const.json, and its `pushForceZeroIndex`. Loading a skill that
/// pushes requires these values there.
pub(crate) const FORCES: [f32; 7] = [0., 100., 200., 400., 450., 530., 580.];
pub(crate) const ZERO_INDEX: i32 = 3;

impl BattleController {
    /// Nodes.Knockback 327A3D8 without `_useSourceDirection`: `source` pushes `target` straight away
    /// from itself, wherever it looks. `force` is the level that the buff gives, and a mass level three
    /// above the sum moves nothing. Returns what the node does: whether there is any force (327A750).
    pub(super) fn push(&mut self, source: InstanceId, target: InstanceId, force: i32) -> bool {
        // BattleFormula.CalculatePushForce 2735E20.
        let level = force + self.unit(source).force_level() - self.unit(target).mass_level();
        let force = FORCES[(ZERO_INDEX + level).clamp(0, FORCES.len() as i32 - 1) as usize];
        if force <= EPS {
            return false;
        }
        let from = self.character(source).tile.center();
        let to = self.enemy(target).map_position();
        self.knock_back(target, nds((to.0 - from.0, to.1 - from.1)), force);
        true
    }

    /// Enemy.KnockBack 2B80F48.
    pub(super) fn knock_back(&mut self, target: InstanceId, direction: Vec2, force: f32) {
        // 2B81054. No buff here can give the flag UNBALANCE_IMMUNE, which 2B81064 asks for.
        if !self.valid_target(target) {
            return;
        }
        let now = self.fixed_play_time();
        let (_, enemy, mut tweens) = self.stage_and_enemy(target);
        let Some(change) = enemy.push(direction, force, now, &mut tweens) else {
            return;
        };
        // As the exits of ATTACK and COMBAT do (2B92DB4-E2C, 2B95448-CC).
        self.interrupt(target);
        self.change_state(target, change);
        // UnbalanceState.OnEnter 2B9783C: ReleaseBlock, then the modifier with BLOCK_FREE, whose flag
        // all buffs hear of (26FE1F0, 276CFB8). Its event 276DF94 finishes some for an action only.
        self.release(target);
        self.raise(BuffEvent::AbnormalFlagDirty, target, Layer::default());
    }
}
