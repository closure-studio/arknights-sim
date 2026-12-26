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

impl BattleController {
    /// Of the run, for a node that names it by its key.
    pub(crate) fn projectile_data(&self, key: &str) -> Arc<ProjectileData> {
        let run = &self.game().expect("units exist only in a game").run;
        run.shots[key].clone()
    }
    /// GenNextUniqueId (29EE4DC), of which only the order of the parts among each other counts.
    pub(crate) fn next_part_uid(&mut self) -> u32 {
        self.part_counter += 1;
        self.part_counter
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
    /// Every projectile that flies, in the order of its UID.
    pub(crate) fn shots(&self) -> Vec<ObjectPtr> {
        let ids = self.projectile_ids();
        ids.into_iter().map(|id| ObjectPtr::new(self, id)).collect()
    }
}
