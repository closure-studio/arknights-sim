//! Links the prefab graph once per allocation, then assigns it in native slot order.
use super::Channel;
use crate::engine::{BattleController, InstanceId};
use crate::entity::{Character, Combat, ComponentKey, Mode};
use std::sync::Arc;

impl BattleController {
    pub(crate) fn init_abilities(&mut self, id: InstanceId, dummy: bool) {
        let combat = Arc::clone(&self.unit(id).combat);
        let unit = self.unit_mut(id);
        unit.dummy = dummy;
        // An object of the pool has the components of its prefab, whatever the data of its last unit named.
        let mut spare = std::mem::take(&mut unit.parts);
        let mut parts = self.take_abilities(id, &combat.abilities, &mut spare);
        parts.append(&mut spare);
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
        // The data of an enemy come before those of its base (2B865EC, 2B86694).
        let enemy = self.is_enemy(id);
        // Until then its abilities see what the last unit of this object has left.
        let own = enemy.then(|| {
            let unit = self.unit_mut(id);
            unit.attributes.exchange(unit.last_attributes)
        });
        self.assign_beside(id, &combat);
        if enemy {
            self.places.assign_skills(id, &combat.enemy_skills);
            self.assign_dynamic(id, &[]);
        } else {
            self.reset_skill_trigger(id, true);
            self.places.assign_talents(id);
            // MakeDummy 2B5F7F4 switches once before Unit.OnInit.
            if dummy {
                self.places.mode(id, combat.default_mode, true);
            }
        }
        // Unit.OnInit 2BCA488 follows Attributes.Reset 27BCBF4.
        if let Some(own) = own {
            self.unit_mut(id).attributes.exchange(own);
        }
        for (i, spec) in combat.modes.iter().enumerate() {
            self.assign_mode(id, i, &spec.data, spec.signals.clone());
        }
        let mut common = combat.modes[combat.default_mode].data.clone();
        // 2BCAD70: GetModeRangeRadius, not the board-scaled attack reach.
        common.range.radius = combat.common_radius;
        self.assign_commons(id, &common);
        if enemy {
            self.assign_enemy_skills(id);
        }
        self.switch_ability_mode(id, combat.default_mode, false, false, true);
        if !enemy {
            self.init_skill_ability(id);
        }
    }
    /// GetRangeIdByModeIndex 2BD1D88. The modes belong to the object: Unit.OnReset 2BCF400 goes back to the default
    /// mode, but the options of its attack stay those of its last use until Unit.OnInit assigns new ones.
    pub(crate) fn mode_range_id(&self, id: InstanceId, mode: usize) -> Option<&Arc<str>> {
        let unit = self.unit(id);
        let spec = unit
            .combat
            .modes
            .get(mode)
            .filter(|m| m.trigger.is_some())?;
        let path = unit.combat.abilities[spec.attack?.0].path;
        let attack = unit.parts.iter().map(|a| self.ability(a));
        attack
            .into_iter()
            .find(|a| a.path == path)?
            .range
            .id
            .as_ref()
    }
    /// The abilities of its talents and its skills.
    fn assign_beside(&mut self, id: InstanceId, combat: &Combat) {
        for (key, data) in &combat.assigned {
            let a = self.unit(id).parts[key.0].clone();
            self.give_ability(&a, id, data);
        }
    }

    pub(crate) fn drop_casts(&mut self, id: InstanceId) {
        // _ClearAbilityProjectilesIfNeeded 2B65D2C.
        if self.unit(id).combat.clears_shots {
            for a in self.unit(id).attached.clone() {
                self.clear_shots(&a);
            }
        }
        // 27BEEE0–27BEF1C: a detach can also remove earlier entries.
        let mut end = self.unit(id).attached.len();
        while end > 0 {
            let a = self.unit(id).attached[end - 1].clone();
            self.detach_ability(&a);
            end = (end - 1).min(self.unit(id).attached.len());
        }
        self.unit_mut(id).attached.clear();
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
