//! What TargetOptions asks of a target.
use super::buff_tests::{buff, flagged};
use super::side_tests::four;
use super::*;
use crate::engine::{Flag, InstanceId, OptionsData, TargetOptions};
use crate::entity::{BattleSide, Spared};

pub(super) fn asks(side: u8, motion: (bool, bool)) -> Arc<OptionsData> {
    Arc::new(OptionsData {
        side,
        any_side: false,
        motion,
        category: OptionsData::DEFAULT,
        advanced: true,
        excluded_buffs: Vec::new(),
        unit_types: None,
        ignore_target_free: false,
        only_some: false,
        spared: Spared::NONE,
        ignore_motion: false,
        ignore_ally_free: false,
        ignore_heal_free: false,
        excluded_flag: None,
        contained_flag: None,
        professions: 0,
        purpose: OptionsData::DAMAGE,
    })
}
