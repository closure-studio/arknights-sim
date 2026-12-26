//! Aura contacts are dispatched inside the physics step, before AfterSimulate writes the rounded position.
use crate::engine::{
    Arg, BattleController, BattleEvent, InstanceId, ObjectPtr, RangeRef, turned_up,
};
use crate::entity::{AbilityRef, Contacts};

impl BattleController {
    pub(crate) fn watch_range(&mut self, a: &AbilityRef, range: &RangeRef) {
        self.unwatch_range(a);
        self.contacts.push(Contacts::new(a.clone(), range.clone()));
    }
    pub(crate) fn unwatch_range(&mut self, a: &AbilityRef) {
        self.contacts.retain(|c| &c.owner != a);
    }
    pub(crate) fn aura_units(&self) -> Vec<InstanceId> {
        self.tables().all().to_vec()
    }
    /// Multiple hits by the colliders of one range count as one enter (inferred from TargetRef.refCnt).
    fn contact_count(&self, range: &RangeRef, owner: InstanceId, target: InstanceId) -> usize {
        let origin = self.ability_position(owner);
        let point = self.ability_position(target);
        let range = self.ranges.get(range);
        let local = turned_up(
            (point.0 - origin.0, point.1 - origin.1),
            self.range_direction(range),
        );
        let radius = self.unit(target).body.map_or(0., |body| body.radius);
        range
            .shapes
            .iter()
            .filter(|shape| shape.touches(local, radius))
            .count()
    }
    fn deliver_contact(&mut self, a: &AbilityRef, id: InstanceId, count: usize) {
        let target = ObjectPtr::new(self, id);
        let Some(watch) = self.contacts.iter_mut().find(|c| &c.owner == a) else {
            return;
        };
        if let Some(entered) = watch.update(target, count) {
            self.trig_or_queue_fixed_entity_event(id, |b, id| b.contact(a, id, entered));
        }
    }
    pub(in crate::engine) fn enter_auras(&mut self) {
        if self.contacts.is_empty() {
            return;
        }
        // Simultaneous enters are ordered by uid. Native uses fixture IDs, absent from the export.
        let mut units: Vec<_> = self.units().map(|(id, _)| id).collect();
        units.sort_by_key(|&id| self.instance_uid(id));
        let units: Vec<_> = units
            .into_iter()
            .map(|id| ObjectPtr::new(self, id))
            .collect();
        let watches: Vec<_> = self
            .contacts
            .iter()
            .map(|c| (c.owner.clone(), c.range.clone()))
            .collect();
        for (a, range) in watches {
            let Some(owner) = self.ability(&a).owner.lock(self) else {
                continue;
            };
            if let Some(c) = self.contacts.iter_mut().find(|c| c.owner == a) {
                c.retain(|p| units.contains(&p));
            }
            for ptr in &units {
                let Some(id) = ptr.lock(self) else {
                    continue;
                };
                let count = self.contact_count(&range, owner, id);
                self.deliver_contact(&a, id, count);
            }
        }
    }
    /// 2B6E89C: notify global listeners before switching the collider off. Re-entry is next step.
    pub(crate) fn rejoin_auras(&mut self, id: InstanceId) {
        self.emit(BattleEvent::RallypointReborn, id, Arg::Nothing);
        let owners: Vec<_> = self.contacts.iter().map(|c| c.owner.clone()).collect();
        for a in owners {
            if self.ability(&a).owner.lock(self) != Some(id) {
                self.deliver_contact(&a, id, 0);
            }
        }
    }
}
