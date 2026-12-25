//! Where a unit looks: its graphic, and the direction of its body (Entity.m_direction). That of an operator is
//! the direction of its deployment.
use super::BattleController;
use crate::engine::context::Layer;
use crate::engine::{BuffEvent, InstanceId};
use crate::math::{Vec2, within};

impl BattleController {
    pub(super) fn face_target(&mut self, owner: InstanceId, target: InstanceId) {
        let [x, y, _] = self.root_position(owner);
        let [a, b, _] = self.root_position(target);
        // Facing changes at cast, not launch, and never within 0.2 (Entity.FaceToTarget 27B67C4).
        if !within((x, y), (a, b), 0.2) {
            self.face_to(owner, (a - x, b - y), false, false);
        }
    }

    /// Entity.FaceTo 27B634C, the only way to turn a unit. Without `forced` one that cannot move goes on
    /// looking where it does. Only the graphic of an operator differs for `idle`.
    pub(super) fn face_to(&mut self, id: InstanceId, to: Vec2, forced: bool, idle: bool) {
        let unit = self.unit_mut(id);
        if !forced && (unit.fixed || !unit.can_move()) {
            return;
        }
        unit.face_to = to;
        let stunned = unit.stunned();
        if !self.is_enemy(id) {
            let (character, mut tweens) = self.character_and_tweens(id);
            character.look(to, forced, idle, &mut tweens);
            return;
        }
        // Enemy.OnFaceChanged 2B87DD4.
        if stunned {
            return;
        }
        let (unit, mut tweens) = self.unit_and_tweens(id);
        unit.look(to, forced, &mut tweens);
        self.set_direction(id, self.enemy(id).body_direction(to));
    }

    /// The setter 27B0660: the buffs of the unit hear of a change before it and after it.
    pub(super) fn set_direction(&mut self, id: InstanceId, direction: u8) {
        if self.unit(id).direction == direction {
            return;
        }
        self.raise(BuffEvent::BeforeDirectionChange, id, Layer::default());
        self.unit_mut(id).direction = direction;
        self.raise(BuffEvent::DirectionChanged, id, Layer::default());
    }

    /// PlayAnimationInternal 26A62DC-63F4 for an animation that the back does not have, if that shows
    /// (26A62F4-FC).
    pub(super) fn show_front(&mut self, id: InstanceId) {
        if self.unit(id).pose().back {
            self.face_front(id);
        }
    }
    /// The forced Entity.FaceToFront 27B64AC, which leans to the side it faces (26A4C0C).
    pub(super) fn face_front(&mut self, id: InstanceId) {
        let side = if self.unit(id).left { -0.5 } else { 0.5 };
        self.face_to(id, (side, -1.), true, false);
    }
}
