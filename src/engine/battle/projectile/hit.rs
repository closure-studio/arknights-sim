//! Whom a projectile hits, and what it leaves there.
use super::{BattleController, Touch};
use crate::engine::action::FROM_PROJECTILE;
use crate::engine::context::Layer;
use crate::engine::{
    Ask, BlackboardValue, BuffEvent, BuffId, Checks, Fp, InstanceId, ObjectPtr, OptionsData, Shape,
    TargetOptions, Validator,
};
use crate::entity::{Dictionary, Frame, PartRef, Payload, ProjectileEvent, Toucher};
use crate::math::EPS;
use crate::stage::GridPosition;
use crate::trace::Event;
use std::sync::Arc;

impl BattleController {
    /// DealHitTarget 29E23A8. With `force` the most hits do not count.
    pub(crate) fn hit_with(&mut self, id: InstanceId, target: InstanceId, force: bool) -> bool {
        let (uid, target_uid) = (self.instance_uid(id), self.instance_uid(target));
        let result = self.try_hit(id, target, force);
        self.record(Event::Impact {
            uid,
            target: target_uid,
            force: force.into(),
            result: result.into(),
        });
        result
    }
    fn try_hit(&mut self, id: InstanceId, target: InstanceId, force: bool) -> bool {
        let class = self.shot(id).data.class.clone();
        if class.has_hit(self, id, target) {
            return false;
        }
        let shot = self.shot(id);
        if !force && shot.count >= shot.limit {
            return false;
        }
        class.hit(self, id, target);
        self.shot_mut(id).count += 1;
        let full = |battle: &Self| battle.shot(id).count >= battle.shot(id).limit;
        if class.stops_at_max(self, id) && full(self) || class.stops_at_first(self, id) {
            self.stop_shot(id);
        }
        true
    }

    /// OnHitTarget 29EBD24.
    pub(crate) fn common_shot_hit(&mut self, id: InstanceId, target: InstanceId) {
        self.dispatch_shot_hit(id, target, true);
    }
    pub(crate) fn dispatch_shot_hit(&mut self, id: InstanceId, target: InstanceId, notify: bool) {
        self.remember_hit(id, target);
        self.each_part(id, |battle, class, me| class.hit(battle, me, target));
        // 29EBE04, 29EC288.
        if self.shot(id).only_graphic {
            return;
        }
        if let Some(source) = self.shot_source(id).filter(|_| notify) {
            let given = Layer {
                projectile: Some(ObjectPtr::new(self, id)),
                target: Some(ObjectPtr::new(self, target)),
                ..Layer::default()
            };
            self.raise(BuffEvent::ProjectileHitTarget, source, given);
        }
        // ActionController.OnHitTarget 29EC244.
        let shot = self.shot(id);
        let data = shot.data.clone();
        let controller = &data.base.controller;
        let gives = !controller.no_buffs
            && (!controller.only_trace || self.shot_target(id) == Some(target))
            && (!controller.once || shot.payload.times == 0);
        if gives {
            self.shot_mut(id).payload.times += 1;
            self.give_shot_buffs(id, target);
            if !controller.no_attachments {
                let shot = self.shot(id);
                let list = shot.payload.attachments;
                let (board, by) = (shot.payload.board.clone(), shot.ability.clone());
                let source = shot.source.lock(self);
                self.apply_attachments(list, target, source, &board, by.as_ref());
            }
        }
        if controller.closing_on_hit && self.shot(id).stopped {
            self.close_with(id, Some(target));
        }
        self.run_shot_actions(id, ProjectileEvent::HitObject, Some(target));
    }

    /// CheckTargetAlreadyHitAndUpdate 29EC924.
    pub(crate) fn common_has_hit(&mut self, id: InstanceId, target: InstanceId) -> bool {
        if self.shot(id).data.base.repeat {
            return false;
        }
        let known = self.was_hit(id, target);
        if !known {
            self.remember_hit(id, target);
        }
        known
    }
    /// CheckTargetAlreadyHit 29E7718.
    pub(crate) fn was_hit(&self, id: InstanceId, target: InstanceId) -> bool {
        let own = ObjectPtr::new(self, target);
        let mut hits = self.shot(id).hits.iter();
        hits.find(|(ptr, _)| *ptr == own)
            .is_some_and(|&(_, until)| until < Fp::from(0) || until > self.fixed_play_time())
    }
    /// UpdateAlreadyHit 29EBFC0.
    pub(crate) fn remember_hit(&mut self, id: InstanceId, target: InstanceId) {
        let own = ObjectPtr::new(self, target);
        let now = self.fixed_play_time();
        let shot = self.shot_mut(id);
        let until = match shot.keep < Fp::from(0) {
            true => Fp::from(-1),
            false => now + shot.keep,
        };
        match shot.hits.iter_mut().find(|(ptr, _)| *ptr == own) {
            Some(hit) => hit.1 = until,
            None => shot.hits.push((own, until)),
        }
    }

    /// What a query asks with for a collider of the projectile, which turns with it. 2A9AA1C, 2A9AB60: a box takes its
    /// bounds in the world.
    pub(in crate::engine::battle) fn shot_bounds(&self, id: InstanceId, shape: Shape) -> Shape {
        let shot = self.shot(id);
        let (c, s) = shot.facing;
        let (u, v) = shot.across;
        let depth = 1. - (u * u + v * v);
        let across = (u * c - v * s, u * s + v * c);
        shape.tilted((1., shot.tilt), 0.).in_frame(Frame {
            axes: [across, (-s, c)],
            x_depth: if depth > EPS { depth.sqrt() } else { 0. },
            ..Frame::BODY
        })
    }
    /// Whether a query of a collider of the projectile finds the body of `target`.
    pub(in crate::engine::battle) fn shot_touches(
        &self,
        id: InstanceId,
        shape: &Shape,
        target: InstanceId,
    ) -> bool {
        let [x, y, _] = self.shot(id).position;
        self.touches_root(&self.shot_bounds(id, *shape), (x, y), (1., 0.), target)
    }
    /// Box2dPhysicsUtil.FindTargets_DISPOSE 2A99E38 of the colliders of a projectile.
    pub(crate) fn find_around(
        &mut self,
        id: InstanceId,
        shapes: &[Shape],
        options: &TargetOptions,
    ) -> Vec<InstanceId> {
        self.sync_colliders();
        self.overlap_by(
            shapes.iter().copied(),
            &Ask { options, by: None },
            |battle, shape, target| battle.shot_touches(id, shape, target),
        )
    }
    /// TargetOptions.Init with the side of the projectile and its source.
    pub(crate) fn shot_options(&self, id: InstanceId, data: Arc<OptionsData>) -> TargetOptions {
        let shot = self.shot(id);
        TargetOptions::bind_from(data, self, shot.side, shot.source)
    }
    /// TargetValidator.Validate for the source of the projectile.
    pub(crate) fn shot_validates(
        &mut self,
        id: InstanceId,
        (validator, checks): (&Validator, &mut Checks),
        target: InstanceId,
        ignore_side: bool,
    ) -> bool {
        let bind = |b: &Self, data| Some(b.shot_options(id, data));
        let source = self.shot_source(id);
        self.checks_take(validator, checks, &bind, source, target, ignore_side)
    }
    /// TrigOrQueueFixedPtrEvent of a contact: by the UID of the unit, then by that of the part.
    pub(crate) fn queue_touch(&mut self, me: PartRef, what: Touch, id: InstanceId, weight: u32) {
        if let Touch::Enter(_) | Touch::Exit(_) = what {
            let entered = what == Touch::Enter(id);
            let target = self.instance_uid(id);
            self.record_touch(&Toucher::Part(me), me.index as u32, target, entered);
        }
        let (target, uid) = (
            ObjectPtr::new(self, id),
            self.shot(me.projectile).parts[me.index].uid,
        );
        self.queue_fixed_ptr_event(target, uid, weight, move |battle, _| {
            let class = battle.shot(me.projectile).parts[me.index].class.clone();
            class.touched(battle, me, what);
        });
    }
    /// Entity.OnProjectileSelectTargets 27C1D84, 2773CF8.
    pub(crate) fn shot_selects(&mut self, id: InstanceId, count: usize) {
        if let Some(source) = self.shot_source(id).filter(|_| count > 0) {
            let board = self.shot(id).payload.board.clone();
            let count = BlackboardValue::Number(count as f32);
            self.write(Some(&board), "projectile_targets_count", count);
            let given = Layer {
                projectile: Some(ObjectPtr::new(self, id)),
                ..Layer::default()
            };
            self.raise(BuffEvent::ProjectileSelectTargets, source, given);
        }
    }

    /// _DealHitTraceTarget 29EB61C.
    pub(super) fn hit_trace(&mut self, id: InstanceId) {
        if self.shot(id).forced {
            return;
        }
        let target = self.shot_target(id).filter(|&target| self.alive(target));
        if let Some(target) = target {
            self.shot_mut(id).forced = true;
            self.hit_with(id, target, true);
        }
    }

    /// DealHitTargetLeft 29E7668. Without `_fixDealHitTargetLeft` it is for those whom the projectile has not hit
    /// (29E76EC), and then its record stays.
    pub(crate) fn hit_target_left(&mut self, id: InstanceId, target: InstanceId) {
        let fixes = self.shot(id).data.base.fix_left;
        if self.was_hit(id, target) != fixes {
            return;
        }
        let own = ObjectPtr::new(self, target);
        let shot = self.shot_mut(id);
        if fixes {
            shot.hits.retain(|(ptr, _)| *ptr != own);
        }
        // ActionController.OnHitTargetLeft 29EC434.
        if shot.data.base.controller.detach_on_leave {
            if let Some(buffs) = shot.payload.given.get(&own).cloned() {
                for buff in buffs {
                    self.remove_buff(buff);
                }
                self.shot_mut(id).payload.given.remove(&own);
            }
        }
    }

    /// _AttachBuffs 29EEDE8. What one of them does can stop the projectile, which then takes back those before it.
    fn give_shot_buffs(&mut self, id: InstanceId, target: InstanceId) {
        let shot = self.shot(id);
        if shot.stopped && shot.data.base.controller.detach_on_stop {
            return;
        }
        let (buffs, board, missed) = (
            shot.payload.buffs.clone(),
            shot.payload.board.clone(),
            shot.missed,
        );
        let (by, own) = (shot.ability.clone(), ObjectPtr::new(self, target));
        // 29EEF7C precedes even the check for an empty buff list.
        self.shot_mut(id).payload.given.ensure(own);
        for data in buffs.iter().filter(|data| !missed || !data.damage_missable) {
            let source = self.shot_source(id);
            let copy = data.join(self.board(Some(&board)));
            let given = self.create_buff(
                (target, source),
                data,
                copy,
                by.as_ref(),
                Some(ObjectPtr::new(self, id)),
            );
            if let Some(ids) = self.shot_mut(id).payload.given.get_mut(&own) {
                ids.extend(given);
            }
        }
    }

    /// _AttachExtraBuffWhenStop 29EF6E4 and its two like, once their switches allow it.
    pub(super) fn close_with(&mut self, id: InstanceId, target: Option<InstanceId>) {
        if self.shot(id).only_graphic {
            return;
        }
        let Some(target) = target else {
            return;
        };
        let shot = self.shot(id);
        let (data, board) = (shot.data.clone(), shot.payload.board.clone());
        let (by, own) = (shot.ability.clone(), ObjectPtr::new(self, target));
        for buff in data.base.controller.closing.iter() {
            let source = self.shot_source(id);
            let given = self.new_buff_from_boards(target, source, buff, &board, None, by.as_ref());
            // 29EF84C / 29EFAD0: closing buffs create their slot after AddBuff.
            let closing = &mut self.shot_mut(id).payload.closing;
            closing.ensure(own);
            if let Some(ids) = closing.get_mut(&own) {
                ids.extend(given);
            }
        }
    }
    pub(super) fn take_back(
        &mut self,
        id: InstanceId,
        map: fn(&Payload) -> &Dictionary<ObjectPtr, Vec<BuffId>>,
    ) -> bool {
        let mut next = map(&self.shot(id).payload).enumerator();
        while let Some(entry) = next(map(&self.shot(id).payload)) {
            let Ok((target, buffs)) = entry else {
                self.refuse_enumeration("ActionController.OnProjectileStop", self.instance_uid(id));
                return false;
            };
            if target.lock(self).is_some() {
                for buff in buffs {
                    self.remove_buff(buff);
                }
            }
        }
        true
    }

    /// ActionController._RunActions 29EF490. It walks the list that the projectile has at that moment, which a node
    /// can make longer.
    pub(crate) fn run_shot_actions(
        &mut self,
        id: InstanceId,
        event: ProjectileEvent,
        target: Option<InstanceId>,
    ) {
        let target = target.or_else(|| {
            (event != ProjectileEvent::Trigger)
                .then(|| self.shot_target(id))
                .flatten()
        });
        let target = target.map(|target| ObjectPtr::new(self, target));
        self.run_shot_list(id, event, |top| top.target = target);
    }
    /// RunActionsOnTile 29ED344: whoever was the target before stays it.
    pub(crate) fn run_shot_actions_on(
        &mut self,
        id: InstanceId,
        event: ProjectileEvent,
        tile: GridPosition,
    ) {
        self.run_shot_list(id, event, |top| top.tile = Some(tile));
    }
    fn run_shot_list(
        &mut self,
        id: InstanceId,
        event: ProjectileEvent,
        change: impl FnOnce(&mut Layer),
    ) {
        if self.shot(id).only_graphic {
            return;
        }
        let list = |battle: &Self| battle.shot(id).payload.actions[event as usize].clone();
        if list(self).is_empty() && self.shot(id).callbacks[event as usize].is_empty() {
            return;
        }
        let shot = self.shot(id);
        let (source, board) = (shot.source, shot.payload.board.clone());
        let ability = shot.ability.as_ref().and_then(|own| own.lock(self));
        let ability = ability.cloned();
        let main_target = self.shot_target(id);
        let own = ObjectPtr::new(self, id);
        self.within(
            |top| {
                (top.projectile, top.source) = (Some(own), Some(source));
                (top.ability, top.main_target) = (ability, main_target);
                change(top);
            },
            |battle| {
                let mut snapshot = battle.snapshot();
                let (mut index, mut previous) = (0, true);
                loop {
                    let list = list(battle);
                    if index >= list.len() {
                        return;
                    }
                    let ran = battle.run_node(
                        &list,
                        index,
                        previous,
                        Some(&board),
                        FROM_PROJECTILE,
                        &mut snapshot,
                    );
                    match ran {
                        Some(result) => previous = result,
                        None => return,
                    }
                    index += 1;
                }
            },
        );
        // 29ED4AC/29EF610: look up the delegate only after popping the action context.
        for callback in self.shot(id).callbacks[event as usize].clone() {
            callback(self, id);
        }
    }
}
