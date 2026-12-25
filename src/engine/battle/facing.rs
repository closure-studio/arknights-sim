//! Where a unit looks: its graphic, and the direction of its body (Entity.m_direction). That of an operator is
//! the direction of its deployment.
use super::BattleController;
use crate::engine::context::Layer;
use crate::engine::{BuffEvent, Flag, InstanceId};
use crate::math::{Vec2, within};

impl BattleController {
    pub(super) fn face_target(&mut self, owner: InstanceId, target: InstanceId) {
        let [x, y, _] = self.root_position(owner);
        let [a, b, _] = self.root_position(target);
        // Facing changes at cast, not launch, and never within 0.2 (Entity.FaceToTarget 27B67C4).
        if within((x, y), (a, b), 0.2) {
            return;
        }
        let to = (a - x, b - y);
        if self.is_enemy(owner) {
            self.face_enemy(owner, to, false);
        } else {
            let (character, mut tweens) = self.character_and_tweens(owner);
            character.face(to, false, &mut tweens);
        }
    }

    /// Entity.FaceTo 27B634C and Enemy.OnFaceChanged 2B87DD4. Without `forced` one that cannot move
    /// (27B17F4) goes on looking where it does.
    pub(super) fn face_enemy(&mut self, id: InstanceId, to: Vec2, forced: bool) {
        let (unit, mut tweens) = self.unit_and_tweens(id);
        let stunned = unit.stunned();
        if !forced && (stunned || unit.has(Flag::Frozen)) {
            return;
        }
        unit.face_to = to;
        if stunned {
            return;
        }
        unit.face(to, forced, &mut tweens);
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
}
