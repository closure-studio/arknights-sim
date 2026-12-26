//! Links the prefab graph once per allocation, then assigns it in native slot order.
use super::Channel;
use crate::engine::{BattleController, InstanceId};
use crate::entity::{Character, ComponentKey, Mode};
use std::sync::Arc;

impl BattleController {
    pub(crate) fn init_abilities(&mut self, id: InstanceId, dummy: bool) {
        let combat = Arc::clone(&self.unit(id).combat);
        let unit = self.unit_mut(id);
        unit.dummy = dummy;
        let mut parts = std::mem::take(&mut unit.parts);
        if parts.is_empty() {
            parts = self.make_abilities(id, &combat.abilities);
        } else {
            self.link_abilities(id, &combat.abilities, &parts);
        }
        let get = |key: ComponentKey| parts[key.0].clone();
        let unit = self.unit_mut(id);
        unit.modes = combat
            .modes
            .iter()
            .map(|spec| Mode {
                general_range: spec.data.range.clone(),
                combat: spec.combat.map(get),
                attack: spec.attack.map(get),
                trigger: spec.trigger.map(|t| unit.triggers[t.0].clone()),
                generals: spec.generals.iter().copied().map(get).collect(),
                dynamics: Vec::new(),
                animations: spec.animations.clone(),
            })
            .collect();
        unit.commons = combat.commons.iter().copied().map(get).collect();
        unit.parts = parts;
        self.link_talents(id);
        for (i, spec) in combat.modes.iter().enumerate() {
            self.assign_mode(id, i, &spec.data);
        }
        let mut common = combat.modes[combat.default_mode].data.clone();
        // 2BCAD70: GetModeRangeRadius, not the board-scaled attack reach.
        common.range.radius = combat.common_radius;
        self.assign_commons(id, &common);
        for (key, data) in &combat.assigned {
            let a = self.unit(id).parts[key.0].clone();
            self.give_ability(&a, id, data);
        }
        self.switch_ability_mode(id, combat.default_mode, false, false, true);
        if !self.is_enemy(id) {
            self.init_skill_ability(id);
        }
    }

    pub(crate) fn drop_casts(&mut self, id: InstanceId) {
        // _ClearAbilityProjectilesIfNeeded 2B65D2C.
        if self.unit(id).combat.clears_shots {
            for a in self.unit(id).attached.clone() {
                self.clear_shots(&a);
            }
        }
        for a in self.unit(id).attached.clone() {
            self.detach_ability(&a);
        }
    }

    pub(crate) fn seek(&mut self, id: InstanceId) -> bool {
        if !self.search_attack(id) {
            return false;
        }
        self.request_state(id, Character::ATTACK);
        true
    }

    pub(crate) fn casting_channel(&self, id: InstanceId, kind: Channel) -> bool {
        self.channel(id, kind)
            .is_some_and(|a| self.ability(&a).cast.active)
    }

    pub(crate) fn mark_range_dirty(&mut self, id: InstanceId) {
        let extend = self
            .unit(id)
            .get(crate::entity::Attribute::RangeForwardExtend);
        self.extend_ranges(id, extend);
    }

    pub(crate) fn is_reborning(&self, id: InstanceId) -> bool {
        self.any_unit(id)
            .is_some_and(|u| u.machine.current() == self.reborn_state(id))
    }
}
