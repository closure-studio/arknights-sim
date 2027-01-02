use super::BattleController;
use crate::engine::InstanceId;

/// `pushForces` or `pullForces` of data/gamedata/excel/gamedata_const.json with its zero index: the force of each level.
#[derive(Clone, Debug)]
pub(crate) struct Forces {
    pub levels: Vec<f32>,
    pub zero: i32,
}

impl Forces {
    /// BattleFormula.CalculatePushForce 2735E20 and CalculatePullForce 2736124, of a table that is not empty.
    pub fn at(&self, level: i32) -> f32 {
        let last = self.levels.len() as i32 - 1;
        self.levels[self.zero.saturating_add(level).clamp(0, last) as usize]
    }
}

impl BattleController {
    /// The level at which `source` moves the enemy `target` with `more`.
    pub(crate) fn force_level(&self, source: InstanceId, target: InstanceId, more: i32) -> i32 {
        more + self.unit(source).force_level() - self.unit(target).mass_level()
    }
}
