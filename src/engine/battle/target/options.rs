//! TargetOptions (cs 1090240): whether one can be a target at all, whatever else is asked of it.
use super::super::BattleController;
use crate::engine::{By, Flag, InstanceId, ObjectPtr};
use crate::entity::{BattleSide, Spared};
use std::sync::Arc;

/// What the data say. The sides are relative to whoever searches.
#[derive(Clone, Debug)]
pub(crate) struct OptionsData {
    /// SideType, by bits.
    pub side: u8,
    /// `ignoreTargetSide`: whichever side it is on.
    pub any_side: bool,
    /// MotionMask: whether it takes a unit that walks, and one that flies.
    pub motion: (bool, bool),
    /// EntityCategory, by bits.
    pub category: i32,
    /// `enableAdvancedOptions`. Without it nothing below is asked (2B255AC).
    pub advanced: bool,
    /// The keys of buffs that no target has.
    pub excluded_buffs: Vec<String>,
    /// UnitTypeMask, if `checkUnitType`.
    pub unit_types: Option<i32>,
    pub ignore_target_free: bool,
    /// `onlyIgnoreSomeOfTargetFreeCase`, which counts beside the one before.
    pub only_some: bool,
    /// `abnormalFlag` and `abnormalCombo`: what that ignores.
    pub spared: Spared,
    pub ignore_motion: bool,
    pub ignore_ally_free: bool,
    pub ignore_heal_free: bool,
    /// The flag that no target has, and the one that each has.
    pub excluded_flag: Option<Flag>,
    pub contained_flag: Option<Flag>,
    /// ProfessionCategory, by bits, or zero for every one.
    pub professions: i32,
    /// ActionPurposeMask. A selector gets that of its ability instead.
    pub purpose: u8,
}

impl OptionsData {
    /// Of EntityCategory. Every unit but a token is one (2BC58F8).
    pub const DEFAULT: i32 = 1;
    /// Of ActionPurposeMask.
    pub const DAMAGE: u8 = 1;
    pub const HEAL: u8 = 1 << 1;

    /// TargetValidator.VerifyOnlyMotionAndCategory (2B53DB0 → 2BF7D88).
    pub(crate) fn motion_and_category(&self, battle: &BattleController, id: InstanceId) -> bool {
        let moves = if battle.on_ground(id) {
            self.motion.0
        } else {
            self.motion.1
        };
        let category = if battle.is_enemy(id) {
            Self::DEFAULT
        } else {
            battle.character(id).category
        };
        moves && self.category & category != 0
    }
}

/// The same for one who searches. A change of its side, or of its motion once it is gone, does not reach it.
#[derive(Clone, Debug)]
pub(crate) struct TargetOptions {
    pub data: Arc<OptionsData>,
    /// m_targetSideMask.
    sides: u8,
    /// m_sourceSide.
    from: Option<BattleSide>,
    source: ObjectPtr,
    /// SourceSnapshot.sourceMotionMode.
    walks: bool,
}

impl TargetOptions {
    /// Init 2B2513C. No level has layers, so m_mapLayer stays DEFAULT, which asks for none (2B2558C).
    pub fn bind(data: Arc<OptionsData>, battle: &BattleController, source: InstanceId) -> Self {
        let from = battle.unit(source).side;
        Self::bind_from(data, battle, from, ObjectPtr::new(battle, source))
    }
    /// 2BF76A8: with NONE the target mask is absolute, even when there is no source object on either path.
    pub fn bind_from(
        data: Arc<OptionsData>,
        battle: &BattleController,
        from: impl Into<Option<BattleSide>>,
        source: ObjectPtr,
    ) -> Self {
        let from = from.into();
        Self {
            sides: match data.any_side {
                true => BattleSide::ALL,
                false => from.map_or(data.side, |side| side.convert(data.side)),
            },
            from,
            source,
            walks: source.lock(battle).is_some_and(|id| battle.on_ground(id)),
            data,
        }
    }

    /// _TryGetSourceMotionMode 2B25980.
    fn source_walks(&self, battle: &BattleController) -> bool {
        let live = self.source.lock(battle);
        let live = live.filter(|&source| battle.alive_or_dying(source));
        live.map_or(self.walks, |source| battle.on_ground(source))
    }

    /// The sides of m_targetSideMask, in the order of the tables of the units.
    pub fn sides(&self) -> impl Iterator<Item = BattleSide> + use<> {
        let mask = self.sides;
        let sides = [BattleSide::Ally, BattleSide::Enemy, BattleSide::Neutral];
        sides.into_iter().filter(move |side| mask & side.bit() != 0)
    }

    /// Whether m_targetSideMask has the side.
    pub fn admits(&self, side: BattleSide) -> bool {
        self.sides & side.bit() != 0
    }

    /// VerifyTarget 2B18F14.
    pub fn verify(&self, battle: &BattleController, target: InstanceId) -> bool {
        self.admits(battle.unit(target).side) && self.verify_any_side(battle, target)
    }

    /// BlockedBaseSelector.ValidateTargetFree 2ABDE5C.
    pub fn still_free(&self, battle: &BattleController, id: InstanceId) -> bool {
        let unit = battle.unit(id);
        match (self.data.ignore_target_free, self.data.only_some) {
            (false, _) => !unit.invincible(),
            (true, true) => !unit.is_target_free(self.data.spared),
            (true, false) => true,
        }
    }

    /// BattleUtil.VerifyTarget 2BF7D88 and _VerifyAdvanced 2B25538.
    pub(crate) fn verify_any_side(&self, battle: &BattleController, id: InstanceId) -> bool {
        let data = &*self.data;
        if !data.motion_and_category(battle, id) {
            return false;
        }
        if !data.advanced {
            return true;
        }
        let unit = battle.unit(id);
        let has = |key: &String| {
            let mut buffs = battle.enabled_buffs(id, key, By::Anyone);
            !key.is_empty() && buffs.next().is_some()
        };
        let kind = match battle.is_enemy(id) {
            true => 2,
            false if battle.character_data(id).is_token() => 4,
            false => 1,
        };
        if data.excluded_buffs.iter().any(has) || data.unit_types.is_some_and(|t| t & kind == 0) {
            return false;
        }
        // 2B25638 skips only the source-dependent checks for NONE.
        if let Some(from) = self.from {
            let same = unit.side == from;
            let hidden = |spared| {
                unit.is_target_free(spared)
                    || !data.ignore_motion
                        && battle.is_motion_target_free(id, spared, self.source_walks(battle))
            };
            let free = match (data.ignore_target_free, data.only_some) {
                (false, _) => !same && hidden(Spared::NONE),
                // It asks its own side too (2B256D0).
                (true, true) => hidden(data.spared),
                (true, false) => false,
            };
            let lacks = |flag: Option<Flag>| flag.is_some_and(|flag| !unit.has(flag));
            if free
                || !data.ignore_ally_free && same && unit.has(Flag::AllyTargetFree)
                || data.excluded_flag.is_some_and(|flag| unit.has(flag))
                || lacks(data.contained_flag)
            {
                return false;
            }
        }
        // 2B257AC-5830.
        let heals = data.purpose & OptionsData::HEAL != 0 && !data.ignore_heal_free;
        if heals && unit.has(Flag::HealFree) {
            return false;
        }
        // 2B2584C-58E8. Nothing gives a card an extraProfession, which some callers ask for beside it.
        data.professions == 0
            || match battle.is_enemy(id) {
                true => unit.side != BattleSide::Ally,
                false => battle.profession(id) & !data.professions == 0,
            }
    }
}
