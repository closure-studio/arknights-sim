//! Where a unit looks: its graphic, and the direction of its body (Entity.m_direction). That of an operator is
//! the direction of its deployment.
use super::BattleController;
use crate::engine::context::Layer;
use crate::engine::{Arg, BuffEvent, InstanceId, UnitEvent};
use crate::entity::Marker;
use crate::math::{DIRECTIONS, Vec2, within};

impl BattleController {
    pub(crate) fn face_point(&mut self, owner: InstanceId, (a, b): Vec2, forced: bool) {
        let [x, y, _] = self.root_position(owner);
        // Facing changes at cast, not launch, and never within 0.2 (Entity.FaceToTarget 27B67C4).
        if !within((x, y), (a, b), 0.2) {
            self.face_to(owner, (a - x, b - y), forced, false);
        }
    }

    /// Ordinary turns swap skeletons only at half-time (26A9044). Check what shows before
    /// advancing or replacing a guarded track, not just where the unit was told to turn.
    pub(super) fn guard_front_mix(&mut self, id: InstanceId) -> bool {
        let unit = self.unit(id);
        let Some(cause) = unit.playback.as_ref().and_then(|p| p.front_only.as_ref()) else {
            return false;
        };
        if unit.pose().back {
            // Neither _TryGotoMixTarget (26B17A0) nor 26B4450 installs the missing back track.
            self.refuse_mix(id, cause.clone());
        }
        true
    }

    pub(super) fn refuse_mix(&mut self, id: InstanceId, cause: crate::entity::Refusal) {
        let unit = self.unit_mut(id);
        unit.playback = None;
        let mode = unit.mode;
        self.refuse_mode(id, mode, cause);
    }

    /// Entity.FaceTo 27B634C, the only way to turn a unit. Without `forced` one that cannot move goes on
    /// looking where it does.
    pub(crate) fn face_to(&mut self, id: InstanceId, to: Vec2, forced: bool, idle: bool) {
        self.guard_front_mix(id);
        let unit = self.unit_mut(id);
        if !forced && (unit.fixed || !unit.can_move()) {
            return;
        }
        let old = unit.animation_face();
        unit.face_to = to;
        self.face_changed(id, to, forced, idle);
        self.sync_animation_face(id, old);
    }

    /// 26A9044 → 26A92D4: synchronize tracks when the shown face actually changes.
    pub(in crate::engine) fn sync_animation_face(&mut self, id: InstanceId, old: usize) {
        if self.guard_front_mix(id) {
            return;
        }
        let unit = self.unit_mut(id);
        let index = unit.animation_face();
        if index == old {
            return;
        }
        let Some(p) = &mut unit.playback else {
            return;
        };
        // _TryGotoMixTarget 26B177C: a turn skips the rest of the transition.
        unit.stopped_bake = None;
        if p.queued.is_some() || p.handoff_from.is_some() {
            p.start_queued(index, 0.);
            p.spine.apply(index, &p.clip, 0.);
            unit.mount_sample = Some(p.mount_sample());
            return;
        }
        let Some(face) = p.clip.faces[index].clone() else {
            // 26B42CC → 26B4450 skips the forced zero-delta update.
            if !p.resume_face(&unit.clips, index) {
                unit.playback = None;
            } else if unit.clips.refresh_on_set(&p.face.name) {
                unit.mount_sample = Some(p.mount_sample());
            }
            return;
        };
        if !std::sync::Arc::ptr_eq(&face, &p.face) {
            // 26B4364–4424 reads the unwrapped Spine track (+0x88), not the baked point clock.
            let time = (p.face.duration > 0.)
                .then(|| (p.spine.track().time / p.face.duration * face.duration).clamp(0., 1.));
            let old = std::mem::replace(&mut p.face, face.clone());
            p.start(&unit.clips, index, time);
            let last = p.spine.track().last;
            // 2705C20–D04 finishes the old timeline before the new face's points are read.
            if p.clip.looping && last > p.elapsed {
                let arg = p.by.clone().map_or(Arg::Nothing, Arg::Ability);
                for &(when, marker) in old.markers.iter() {
                    if marker == Marker::Attack && when > last {
                        self.emit(UnitEvent::Attack, id, arg.clone());
                        if self
                            .unit(id)
                            .playback
                            .as_ref()
                            .is_none_or(|p| !std::sync::Arc::ptr_eq(&p.face, &face))
                        {
                            return;
                        }
                    }
                }
            }
            let unit = self.unit_mut(id);
            let Some(p) = &mut unit.playback else { return };
            p.spine.apply(index, &p.clip, 0.);
            unit.mount_sample = Some(p.mount_sample());
            // _ForceUpdateAnimation 26B1A48 → 270492C checks the new face at zero delta.
            self.check_animation_markers(id);
        }
    }

    /// Its graphic turns.
    pub(crate) fn common_face_changed(&mut self, id: InstanceId, to: Vec2, forced: bool, _: bool) {
        let (unit, mut tweens) = self.unit_and_tweens(id);
        unit.look(to, forced, &mut tweens);
    }

    /// The setter 27B0660: the buffs of the unit hear of a change before it and after it.
    pub(crate) fn set_direction(&mut self, id: InstanceId, direction: u8) {
        self.set_body_direction(id, direction, false);
    }

    /// 27B69A8: forcing the same direction repeats the virtual notification, not the buff setter.
    pub(crate) fn set_body_direction(
        &mut self,
        id: InstanceId,
        direction: u8,
        force: bool,
    ) -> bool {
        if self.unit(id).direction != direction {
            self.raise(BuffEvent::BeforeDirectionChange, id, Layer::default());
            self.unit_mut(id).direction = direction;
            self.moved_colliders(id);
            self.raise(BuffEvent::DirectionChanged, id, Layer::default());
        } else if !force {
            return false;
        }
        // 27C4214 → 2BCF0E0 → 27C4314, before Character.OnDirectionChanged emits 61.
        if self.borned(id) && self.instance_uid(id) != 0 {
            self.range_changed(id);
        }
        self.direction_changed(id);
        true
    }

    /// 2B87A74/27B6C8C: the enemy's body policy sees the previous face.
    pub(crate) fn set_body_and_face_direction(&mut self, id: InstanceId, to: Vec2, force: bool) {
        let dir = if self.is_enemy(id) {
            self.enemy(id).body_direction(to)
        } else {
            crate::entity::parse_direction(to, 0.)
        };
        self.set_body_direction(id, dir, force);
        self.face_to(id, to, force, false);
    }

    /// PlayAnimationInternal 26A62EC–63F4 turns immediately if only the other skeleton has the clip.
    pub(super) fn show_animation_face(&mut self, id: InstanceId, back: bool) {
        if self.unit(id).pose().back != back {
            self.face_vertical(id, back, true);
        }
    }
    pub(crate) fn face_front(&mut self, id: InstanceId, forced: bool) {
        self.face_vertical(id, false, forced);
    }
    /// FaceToFront / FaceToBack (27B662C, 27B67B8) lean to the logical side.
    fn face_vertical(&mut self, id: InstanceId, back: bool, forced: bool) {
        let side = if self.unit(id).left { -0.5 } else { 0.5 };
        self.face_to(id, (side, if back { 1. } else { -1. }), forced, false);
    }
    pub(crate) fn try_face_idle(&mut self, id: InstanceId) {
        let ch = self.character(id);
        if ch.idle_locks.is_empty() && ch.unit.block.list.is_empty() && self.has_clip(id, "Idle") {
            self.face_to(id, ch.deployment(), false, true);
        }
    }

    pub(crate) fn face_direction(&mut self, id: InstanceId, forced: bool) {
        let to = DIRECTIONS[usize::from(self.unit(id).direction)];
        self.face_to(id, to, forced, false);
    }
}
