//! Where a unit looks: its graphic, and the direction of its body (Entity.m_direction). That of an operator is
//! the direction of its deployment.
use super::BattleController;
use crate::engine::context::Layer;
use crate::engine::{BuffEvent, InstanceId};
use crate::math::{DIRECTIONS, Vec2, within};

impl BattleController {
    pub(crate) fn face_point(&mut self, owner: InstanceId, (a, b): Vec2, forced: bool) {
        let [x, y, _] = self.root_position(owner);
        // Facing changes at cast, not launch, and never within 0.2 (Entity.FaceToTarget 27B67C4).
        if !within((x, y), (a, b), 0.2) {
            self.face_to(owner, (a - x, b - y), forced, false);
        }
    }

    /// Entity.FaceTo 27B634C, the only way to turn a unit. Without `forced` one that cannot move goes on
    /// looking where it does.
    pub(crate) fn face_to(&mut self, id: InstanceId, to: Vec2, forced: bool, idle: bool) {
        let unit = self.unit_mut(id);
        if !forced && (unit.fixed || !unit.can_move()) {
            return;
        }
        let old = unit.animation_face();
        unit.face_to = to;
        self.face_changed(id, to, forced, idle);
        let unit = self.unit_mut(id);
        let index = unit.animation_face();
        if index == old {
            return;
        }
        let Some(p) = &mut unit.playback else {
            return;
        };
        // _TryGotoMixTarget 26B177C: a turn skips the rest of the transition.
        if p.queued.is_some() {
            p.start_queued(index, 0.);
            return;
        }
        if let Some(face) = p.clip.faces[index]
            .clone()
            .filter(|f| !std::sync::Arc::ptr_eq(f, &p.face))
        {
            // 26B4424: the synchronized track keeps relative progress, not the old frame index.
            p.elapsed = (p.elapsed / p.face.duration * face.duration).clamp(0., 1.);
            p.next = face.markers.partition_point(|(t, _)| *t < p.elapsed);
            p.face = face;
        }
    }

    /// Its graphic turns.
    pub(crate) fn common_face_changed(&mut self, id: InstanceId, to: Vec2, forced: bool, _: bool) {
        let (unit, mut tweens) = self.unit_and_tweens(id);
        unit.look(to, forced, &mut tweens);
    }

    /// The setter 27B0660: the buffs of the unit hear of a change before it and after it.
    pub(crate) fn set_direction(&mut self, id: InstanceId, direction: u8) {
        if self.unit(id).direction == direction {
            return;
        }
        self.raise(BuffEvent::BeforeDirectionChange, id, Layer::default());
        self.unit_mut(id).direction = direction;
        self.unit_mut(id).attack_tiles = [None, None];
        self.raise(BuffEvent::DirectionChanged, id, Layer::default());
        self.direction_changed(id);
    }

    /// PlayAnimationInternal 26A62DC-63F4 for an animation that the back does not have, if that shows
    /// (26A62F4-FC).
    pub(crate) fn show_front(&mut self, id: InstanceId) {
        if self.unit(id).pose().back {
            self.face_front(id, true);
        }
    }
    /// The forced Entity.FaceToFront 27B64AC, which leans to the side it faces (26A4C0C).
    pub(crate) fn face_front(&mut self, id: InstanceId, forced: bool) {
        let side = if self.unit(id).left { -0.5 } else { 0.5 };
        self.face_to(id, (side, -1.), forced, false);
    }
    pub(crate) fn try_face_idle(&mut self, id: InstanceId) {
        let ch = self.character(id);
        if ch.idle_locks.is_empty()
            && ch.unit.block.list.is_empty()
            && self.clip_time(id, "Idle").is_some()
        {
            self.face_to(id, ch.deployment(), false, true);
        }
    }

    pub(crate) fn face_direction(&mut self, id: InstanceId, forced: bool) {
        let to = DIRECTIONS[usize::from(self.unit(id).direction)];
        self.face_to(id, to, forced, false);
    }
}
