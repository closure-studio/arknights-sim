use crate::engine::{
    BattleController, InstanceId, Listener, ObjectPtr, UnitEvent,
    ability::{AttackHook, Channel},
};
use crate::entity::{AbilityRef, FinishReason, TalentSpec};
use std::sync::Arc;

struct Hook(usize);
impl Hook {
    fn current(&self, b: &BattleController, id: InstanceId) -> bool {
        let u = b.unit(id);
        u.talents[self.0].valid && u.talents[self.0].spec.mode.is_none_or(|i| i == u.mode)
    }
}
impl AttackHook for Hook {
    fn before(
        &self,
        b: &mut BattleController,
        id: InstanceId,
        channel: Channel,
        a: &AbilityRef,
    ) -> bool {
        !self.current(b, id)
            || b.unit(id).talents[self.0]
                .spec
                .class
                .clone()
                .before(b, id, self.0, channel, a)
    }
    fn after(
        &self,
        b: &mut BattleController,
        id: InstanceId,
        channel: Channel,
        a: &AbilityRef,
        r: FinishReason,
    ) {
        if self.current(b, id) {
            b.unit(id).talents[self.0]
                .spec
                .class
                .clone()
                .after(b, id, self.0, channel, a, r);
        }
    }
}
impl BattleController {
    pub(super) fn link_talents(&mut self, id: InstanceId) {
        let u = self.unit_mut(id);
        u.attack_hooks.talents = (0..u.talents.len())
            .map(|i| Arc::new(Hook(i)) as Arc<dyn AttackHook>)
            .collect();
    }
    pub(crate) fn talent_ability(&self, id: InstanceId, i: usize) -> Option<AbilityRef> {
        let u = self.unit(id);
        u.talents[i].spec.ability.map(|a| u.parts[a.0].clone())
    }
    pub(crate) fn equip_talent(&mut self, id: InstanceId, i: usize, on: bool) {
        let Some(a) = self.talent_ability(id, i) else {
            return;
        };
        if on {
            self.attach_ability(&a, id, self.unit(id).dummy);
        } else {
            self.detach_ability(&a);
        }
    }
    /// BasicTalent.Attach / Detach 2A7838C / 2A7845C: the owner can outlive the attachment.
    pub(crate) fn mount_talent(&mut self, id: InstanceId, i: usize, on: bool) {
        let spec = &self.unit(id).talents[i].spec;
        let (class, path, modal) = (spec.class.clone(), spec.path, spec.mode.is_some());
        if on {
            self.places.node(id, path, true);
            if let Some(a) = self.talent_ability(id, i) {
                self.activate_ability(&a, true);
            }
            self.unit_mut(id).talents[i].owner = true;
            class.attach(self, id, i);
        } else if self.unit(id).talents[i].owner {
            class.detach(self, id, i);
            let listeners = std::mem::take(&mut self.unit_mut(id).talents[i].listeners);
            for (event, l) in listeners {
                self.unit_mut(id).events.forget(event, &l);
            }
            self.unit_mut(id).talents[i].owner = false;
            // OnFinish 2BCEC0C leaves root talents on; a preview recycles without Finish.
            if modal && !self.unit(id).dummy {
                self.places.node(id, path, false);
            }
            if let Some(a) = self.talent_ability(id, i) {
                self.activate_ability(&a, false);
            }
        }
    }
    pub(crate) fn talent_listen(
        &mut self,
        id: InstanceId,
        i: usize,
        event: UnitEvent,
        step: fn(&mut Self, InstanceId, usize),
    ) {
        let owner = ObjectPtr::new(self, id);
        let listener: Listener = Arc::new(move |b, _| {
            if let Some(id) = owner.lock(b).filter(|&id| b.unit(id).talents[i].owner) {
                step(b, id, i);
            }
        });
        self.unit_mut(id).events.listen(event, false, &listener);
        self.unit_mut(id).talents[i]
            .listeners
            .push((event, listener));
    }
    /// 2B6DD78: refresh each component completely before touching the next one.
    pub(crate) fn assign_talents(
        &mut self,
        id: InstanceId,
        dummy: bool,
        refresh: Option<&[Option<TalentSpec>]>,
    ) {
        let assign = |b: &mut Self, i: usize| {
            let t = &b.unit(id).talents[i];
            if t.valid {
                t.spec.class.clone().assign(b, id, i);
            }
        };
        let slots = 0..self.unit(id).talents.len();
        // 2B8BEF4/2B6D3FC: on first birth even the last assignment precedes the first attach.
        if refresh.is_none() {
            for i in slots.clone() {
                assign(self, i);
            }
        }
        for i in slots {
            if let Some(rows) = refresh {
                let old = &self.unit(id).talents[i];
                if old.valid && old.spec.class.attached(self, id, i) {
                    self.mount_talent(id, i, false);
                }
                let entry = &mut self.unit_mut(id).talents[i];
                entry.valid = rows[i].is_some();
                entry.own = Default::default();
                if let Some(row) = &rows[i] {
                    entry.probability = row.class.probability(&row.data.board);
                    entry.spec = row.clone();
                    entry.uses = 0;
                    entry.inherited = None;
                    if let Some(a) = self.talent_ability(id, i) {
                        self.give_ability(&a, id, &row.data);
                    }
                } else {
                    entry.owner = false;
                }
                assign(self, i);
            }
            let t = &self.unit(id).talents[i];
            if t.valid
                && t.spec.mode.is_none_or(|m| m == self.unit(id).mode)
                && (!dummy || t.spec.dummy)
            {
                self.mount_talent(id, i, true);
            }
            if let Some(a) = self.talent_ability(id, i).filter(|_| refresh.is_some()) {
                self.activate_ability(&a, false);
            }
        }
    }
}
