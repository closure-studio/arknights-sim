//! Projectiles: one state in the object table, which every function takes anew by its id. Marks and records are
//! written before anything else hears of them, so that a hit and a stop can come from within each other.
mod class;
mod flow;
mod hit;
mod launch;
mod service;

pub(crate) use class::{ProjectileClass, ProjectilePart, Touch};
pub(crate) use launch::{Launch, Origin};
pub(crate) use service::Scaling;

use super::BattleController;
use crate::engine::{InstanceId, ObjectPtr};
use crate::entity::{PartRef, ProjectileData};
use std::sync::Arc;

pub(crate) type ShotCallback = crate::engine::tween::Callback<InstanceId>;
impl BattleController {
    /// 29EA570: append, including a callback identical to an earlier one.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "29EA570: Act56SideChainLinkController belongs to P6"
        )
    )]
    pub(crate) fn register_shot_callback(
        &mut self,
        id: InstanceId,
        event: crate::entity::ProjectileEvent,
        callback: ShotCallback,
    ) {
        self.shot_mut(id).callbacks[event as usize].push(callback);
    }
    /// 29E6370: Trigger is synchronous, not a queued contact.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "29E6370: the stone manager belongs to P6")
    )]
    pub(crate) fn trigger_shot(&mut self, id: InstanceId) {
        self.run_shot_actions(id, crate::entity::ProjectileEvent::Trigger, None);
        self.each_part(id, |b, part, me| part.triggered(b, me));
    }
    /// Of the run, for a node that names it by its key. Loading has read every one that a board of the data
    /// names, so any other key has no prefab.
    pub(crate) fn projectile_data(&self, key: &str) -> Option<Arc<ProjectileData>> {
        let run = &self.game().expect("units exist only in a game").run;
        run.shots.get(key).cloned()
    }
    /// GenNextUniqueId 26897AC.
    pub(crate) fn next_unique_id(&mut self) -> u32 {
        self.unique_ids = self.unique_ids.wrapping_add(1);
        self.unique_ids
    }
    /// The list of managed projectiles: an operator has it in the data that all its deployments share (2B5D570),
    /// an enemy has its own (2B7A4F4).
    pub(crate) fn managed_shots(&mut self, owner: InstanceId) -> &mut Vec<ObjectPtr> {
        if let Some(c) = self.card_of(owner) {
            &mut self.card_mut(c).managed
        } else {
            &mut self.unit_mut(owner).managed
        }
    }
    /// Components referring to one PhysicsRange share it only within this projectile.
    pub(crate) fn shot_range(
        &mut self,
        id: InstanceId,
        data: &crate::engine::RangeData,
        kept: Option<crate::engine::RangeRef>,
    ) -> crate::engine::RangeRef {
        if let Some((_, range)) = self
            .shot(id)
            .ranges
            .iter()
            .find(|(class, _)| Arc::ptr_eq(class, &data.class))
        {
            return range.clone();
        }
        let range = kept.unwrap_or_else(|| self.make_free_range(data.clone()));
        self.range_mut(&range).projectile = Some(id);
        self.shot_mut(id)
            .ranges
            .push((data.class.clone(), range.clone()));
        range
    }
    pub(crate) fn shot_part<T: 'static>(&self, me: PartRef) -> &T {
        self.shot(me.projectile).parts[me.index].own.get()
    }
    pub(crate) fn shot_part_mut<T: 'static>(&mut self, me: PartRef) -> &mut T {
        self.shot_mut(me.projectile).parts[me.index].own.get_mut()
    }
    /// Asks every part in the order of the components, also after the projectile has stopped.
    fn each_part(
        &mut self,
        id: InstanceId,
        mut call: impl FnMut(&mut Self, &dyn ProjectilePart, PartRef),
    ) {
        for index in 0..self.shot(id).parts.len() {
            let class = self.shot(id).parts[index].class.clone();
            let me = PartRef {
                projectile: id,
                index,
            };
            call(self, class.as_ref(), me);
        }
    }
    /// Projectile.source, which can be gone.
    pub(crate) fn shot_source(&self, id: InstanceId) -> Option<InstanceId> {
        self.shot(id).source.lock(self)
    }
    pub(crate) fn shot_target(&self, id: InstanceId) -> Option<InstanceId> {
        self.shot(id).trace.and_then(|trace| trace.lock(self))
    }
    /// Registered shots in UID order, e.g. when looking up a pooled component.
    pub(crate) fn shots(&self) -> Vec<ObjectPtr> {
        self.projectile_ids()
            .into_iter()
            .map(|id| ObjectPtr::new(self, id))
            .collect()
    }
    /// 2B17358, 308B96C → 8DB7CC0: enumerate from the last occupied slot down.
    pub(crate) fn enumerate_shots(&self) -> Vec<ObjectPtr> {
        self.object_manager
            .projectiles
            .iter()
            .rev()
            .map(|&id| ObjectPtr::new(self, id))
            .collect()
    }
}
