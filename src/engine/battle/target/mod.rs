//! Whom a unit can target (chapters 20 and 21 of P5_BATTLE_FRAMEWORK.md).
use super::BattleController;
use crate::engine::{Flag, Fp, InstanceId, ObjectPtr};
use crate::entity::{BattleSide, Spared};
use crate::stage::map::MotionMode;
use std::sync::Arc;

mod options;
pub(crate) use range::AttackTiles;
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
pub(crate) use selector::{Given, Search, Selector, SelectorClass, SelectorData, SelectorRef};
pub(crate) use sort::{Reference, Sort, Weights};
pub(crate) use tiles::{HitRangeProvider, OnTiles, TileFilter};
pub(crate) use trigger::{Trigger, TriggerClass, TriggerData, TriggerRef};
pub(crate) use validator::{Checks, Validator, ValidatorClass};

impl BattleController {
    /// Makes what the unit `id` finds its targets with, and resets it as UnitMode.OnInit does for every mode
    /// (2BCA558). What two abilities share they share here too.
    pub(crate) fn set_up_searches(&mut self, id: InstanceId) {
        let owner = ObjectPtr::new(self, id);
        let searches = Arc::clone(&self.unit(id).searches);
        let ranges = searches.ranges.iter().cloned();
        let ranges: Vec<_> = ranges.map(|data| self.make_range(data, owner)).collect();
        self.unit_mut(id).created = self.fixed_play_time();
        let mut selectors: Vec<SelectorRef> = Vec::new();
        for data in &searches.selectors {
            let range = data.range.map(|range| ranges[range.0].clone());
            let children = data
                .children
                .iter()
                .map(|id| selectors[id.0].clone())
                .collect();
            let my_tile = data.my_tile.map(|id| ranges[id.0].clone());
            selectors.push(self.make_selector(data.clone(), range, my_tile, children, owner));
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
        if let Some(range) = self.hit_range_id(id) {
            self.register_hit_range(id, range);
        }
    }

    /// OnAbilityRangeForwardExtend: a new value goes to the abilities of the current mode and those beside the
    /// modes (27C3D1C), and to the trigger of the attack (2BD09AC). Another mode gets it as it comes.
    pub(crate) fn extend_ranges(&mut self, id: InstanceId, extend: Fp) {
        self.unit_mut(id).attack_tiles = [None, None];
        let unit = self.unit(id);
        let abilities = unit.attached.clone();
        let triggers = unit.modes[unit.mode].trigger.clone().into_iter();
        let triggers: Vec<_> = triggers
            .chain(
                unit.searches
                    .follows
                    .iter()
                    .map(|t| unit.triggers[t.0].clone()),
            )
            .collect();
        for a in abilities {
            self.extend_updated(&a, extend);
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
        !self.is_enemy(id) || self.enemy(id).motion() == MotionMode::Walk
    }
    /// EnemyHostSelector 2AFF4F4: among the living enemies on the side of the enemies, whom the enemy `id` belongs to
    /// (hostUid).
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "P6 EnemyHostSelector and its two kin")
    )]
    pub(crate) fn hosts_of(&self, id: InstanceId) -> Vec<InstanceId> {
        let host = self.is_enemy(id).then(|| self.enemy(id).host_uid);
        let side = self.tables().of_side(BattleSide::Enemy).iter().copied();
        let own = side.filter(|&other| self.is_enemy(other) && self.alive(other));
        own.filter(|&other| host == Some(self.instance_uid(other)))
            .collect()
    }
    /// EnemyTokenSelector 2B004DC and 2B0069C: the living enemies that belong to `id`, those on the side of the enemies
    /// before those on the side of the operators.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "P6 EnemyTokenSelector and its four kin")
    )]
    pub(crate) fn enemies_of(&self, id: InstanceId) -> Vec<InstanceId> {
        let uid = self.instance_uid(id);
        let sides = [BattleSide::Enemy, BattleSide::Ally];
        let units = sides.map(|side| self.tables().of_side(side).iter().copied());
        let own = units.into_iter().flatten().filter(|&other| {
            self.is_enemy(other) && self.alive(other) && self.enemy(other).host_uid == uid
        });
        own.collect()
    }
    /// CharacterData.profession of an operator.
    pub(crate) fn profession(&self, id: InstanceId) -> i32 {
        self.character_data(id).profession
    }
    /// Entity.hatred: that of an enemy is computed anew (2B7A124), an operator's was with its last change
    /// (2B5AC0C).
    pub(crate) fn hatred(&self, id: InstanceId) -> Fp {
        if self.is_enemy(id) {
            self.enemy_hatred(id)
        } else {
            self.character(id).hatred()
        }
    }
}
