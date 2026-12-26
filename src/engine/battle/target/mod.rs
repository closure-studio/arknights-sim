//! Whom a unit can target (chapters 20 and 21 of P5_BATTLE_FRAMEWORK.md).
use super::BattleController;
use crate::engine::{Flag, Fp, InstanceId, ObjectPtr};
use crate::entity::{AbilityId, Spared};
use crate::stage::Among;
use std::sync::Arc;

mod options;
mod range;
mod selector;
mod sort;
mod tiles;
mod trigger;
mod validator;
pub(crate) use options::{OptionsData, TargetOptions};
pub(crate) use range::{
    Ask, MOST, Range, RangeClass, RangeData, RangeOptions, RangeRef, RangeRow, RangeTable, Shape,
    turned_up,
};
pub(crate) use selector::{Given, Selector, SelectorClass, SelectorData, SelectorRef};
pub(crate) use sort::{Sort, Weights};
pub(crate) use tiles::{HitRangeProvider, OnTiles, TileFilter};
pub(crate) use trigger::{Trigger, TriggerClass, TriggerData, TriggerRef};
pub(crate) use validator::{Validator, ValidatorClass};

impl BattleController {
    /// Makes what the unit `id` finds its targets with, and resets it as UnitMode.OnInit does for every mode
    /// (2BCA558). What two abilities share they share here too.
    pub(crate) fn set_up_searches(&mut self, id: InstanceId) {
        let owner = ObjectPtr::new(self, id);
        let searches = Arc::clone(&self.unit(id).searches);
        let ranges = searches.ranges.iter().cloned();
        let ranges: Vec<_> = ranges.map(|data| self.make_range(data, owner)).collect();
        let mut selectors = Vec::new();
        for data in &searches.selectors {
            let range = data.range.map(|range| ranges[range.0].clone());
            selectors.push(self.make_selector(data.clone(), range, owner));
        }
        let mut triggers: Vec<TriggerRef> = Vec::new();
        for data in &searches.triggers {
            let selector = data.selector.map(|selector| selectors[selector.0].clone());
            // Loading puts the children of a group before it.
            let children = data.children.iter().map(|child| triggers[child.0].clone());
            let children = children.collect();
            triggers.push(self.make_trigger(data.class.clone(), selector, children, owner));
        }
        let unit = self.unit_mut(id);
        (unit.ranges, unit.selectors, unit.triggers) = (ranges, selectors, triggers);
        for (trigger, targeting) in &searches.resets {
            let trigger = self.unit(id).triggers[trigger.0].clone();
            self.reset_trigger(&trigger, targeting);
        }
        for ability in 0..self.unit(id).abilities.len() {
            self.reset_ability_selector(id, AbilityId(ability));
        }
        if !self.is_enemy(id) {
            self.reset_auras(id);
        }
        if let Some(range) = self.hit_range_id(id) {
            self.register_hit_range(id, range);
        }
    }

    /// Ability.Reset 268AD48, as it attaches: its selector is its own then, whoever has reset it before.
    pub(crate) fn reset_ability_selector(&mut self, id: InstanceId, ability: AbilityId) {
        let unit = self.unit(id);
        if let Some((selector, targeting)) = unit.abilities[ability.0].selects.clone() {
            let selector = unit.selectors[selector.0].clone();
            self.reset_selector(&selector, &targeting, None);
        }
    }

    /// The auras of the current mode of the operator `id` reset their ranges as they attach (3071C40, 2AB32FC).
    pub(crate) fn reset_auras(&mut self, id: InstanceId) {
        let run = Arc::clone(&self.running_game().run);
        let mode = self.unit(id).mode;
        let talents = run.squad[self.character(id).card].talents.iter();
        for aura in talents
            .filter(|t| t.mode == Some(mode))
            .filter_map(|t| t.aura.as_ref())
        {
            if let Among::Others(range, targeting) = &aura.among {
                let range = self.unit(id).ranges[range.0].clone();
                self.reset_range(&range, &targeting.range, &targeting.board);
            }
        }
    }

    /// OnAbilityRangeForwardExtend: a new value goes to the abilities of the current mode and those beside the
    /// modes (27C3D1C), and to the trigger of the attack (2BD09AC). Another mode gets it as it comes.
    pub(crate) fn extend_ranges(&mut self, id: InstanceId, extend: Fp) {
        let unit = self.unit(id);
        let slots = unit.slots();
        let selects = unit.attached();
        let selects = selects.filter_map(|own| Some(unit.abilities[own.0].selects.as_ref()?.0));
        let selectors: Vec<_> = selects.map(|own| unit.selectors[own.0].clone()).collect();
        let triggers = slots.attack.map(|(_, own)| own).into_iter();
        let triggers = triggers.chain(unit.searches.follows.iter().copied());
        let triggers: Vec<_> = triggers.map(|own| unit.triggers[own.0].clone()).collect();
        for selector in selectors {
            self.extend_selector(&selector, extend);
        }
        for trigger in triggers {
            self.extend_trigger(&trigger, extend);
        }
    }

    /// isStillMotionTargetFreeWithImmuneFlag 27B55F0 for a source that `walks`. An operator compares its block
    /// mode, which is WALK (2B67C98).
    pub(crate) fn is_motion_target_free(
        &self,
        id: InstanceId,
        spared: Spared,
        walks: bool,
    ) -> bool {
        let flags = &self.unit(id).attributes.flags;
        flags.has_beside(Flag::MotionTargetFree, spared) && self.on_ground(id) != walks
    }
    /// Whether Entity.changeableMotionMode is WALK, as that of an operator is.
    pub(crate) fn on_ground(&self, id: InstanceId) -> bool {
        !self.is_enemy(id) || self.enemy(id).ground
    }
    /// CharacterData.profession of an operator.
    pub(crate) fn profession(&self, id: InstanceId) -> i32 {
        let game = self.game().expect("units exist only in a game");
        game.run.squad[self.character(id).card].profession
    }
    /// Entity.hatred: that of an enemy is computed anew (2B7A124), an operator's was with its last change
    /// (2B5AC0C).
    pub(crate) fn hatred(&self, id: InstanceId) -> Fp {
        if self.is_enemy(id) {
            let game = self.game().expect("units exist only in a game");
            self.enemy(id).hatred(game.stage())
        } else {
            self.character(id).hatred()
        }
    }
}
