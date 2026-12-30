//! What the parts of a projectile, abilities and nodes can ask of it.
use super::BattleController;
use crate::engine::action::ActionList;
use crate::engine::{Blackboard, BoardRef, Fp, InstanceId, ObjectPtr};
use crate::entity::{Aim, BuffData, ProjectileEvent};
use std::sync::Arc;

/// How ApplyAtkScaleToDamageNode 29EA680 changes the scale of a hit.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Scaling {
    pub element: bool,
    pub overwrite: bool,
    /// The ability gets its own scale back, in the same way: without `overwrite` that multiplies once more.
    pub once: bool,
}

impl BattleController {
    /// SetTraceTarget 29E5B10: a unit or one of its mount points is traced, a tile has a position, and a fixed
    /// place is neither. What stays of a unit is where it stands, also if a mount point of it is traced (29E5E40).
    pub(crate) fn trace_target(&mut self, id: InstanceId, to: &Aim) {
        let (trace, at) = match *to {
            Aim::Unit(ptr) | Aim::Mount(ptr, _) | Aim::FaceHit(ptr, _) => {
                let at = ptr.lock(self).map(|id| self.root_position(id));
                (Some(ptr), at)
            }
            Aim::Tile(tile) => (None, Some(self.tile_point(tile))),
            Aim::None | Aim::Fixed(_) | Aim::Directed(..) | Aim::Shot(_) => (None, None),
        };
        let shot = self.shot_mut(id);
        shot.trace = trace;
        shot.trace_at = at.map(|[x, y, _]| (x, y));
    }

    /// ChangeTraceTarget of the movement that bounces, or without a target its EndBounce.
    pub(crate) fn bounce_to(&mut self, id: InstanceId, target: Option<InstanceId>) {
        self.each_part(id, |battle, class, me| class.retarget(battle, me, target));
    }

    /// OnAttackTimeChanged 29EACE0.
    pub(crate) fn shot_time_changed(&mut self, id: InstanceId, value: Fp) {
        self.each_part(id, |battle, class, me| {
            class.attack_time_changed(battle, me, value)
        });
    }

    /// EnsureLifeTime 29E2518: `left` remains of its life.
    pub(crate) fn ensure_life(&mut self, id: InstanceId, left: Fp, untrace: bool) {
        let shot = self.shot_mut(id);
        shot.time = shot.life - left;
        if untrace {
            shot.trace = None;
        }
    }

    /// TryEliminate 29E6468.
    pub(crate) fn eliminate(&mut self, id: InstanceId) -> bool {
        let shot = self.shot_mut(id);
        if !shot.eliminatable {
            return false;
        }
        shot.eliminated = true;
        self.stop_shot(id);
        true
    }

    /// RegisterMoveScale 29ED57C.
    pub(crate) fn add_move_scale(&mut self, id: InstanceId, by: Fp) -> bool {
        let shot = self.shot_mut(id);
        if shot.adjustable {
            shot.scales.push(by);
        }
        shot.adjustable
    }
    /// UnregisterMoveScale 29ED7E4.
    pub(crate) fn remove_move_scale(&mut self, id: InstanceId, by: Fp) {
        let scales = &mut self.shot_mut(id).scales;
        if let Some(at) = scales.iter().position(|&own| own == by) {
            scales.remove(at);
        }
    }

    /// RegisterActions 29E64F4. With `cache` the nodes keep the attack of the source as it is now.
    pub(crate) fn register_actions(
        &mut self,
        id: InstanceId,
        event: ProjectileEvent,
        list: &ActionList,
        additive: bool,
        cache: bool,
    ) {
        // 29E6B58: also one that would take the place of others.
        if self.shot(id).only_graphic || list.is_empty() {
            return;
        }
        if cache {
            let source = self.shot_source(id);
            self.preprocess_actions(list, source);
        }
        let own = &mut self.shot_mut(id).payload.actions[event as usize];
        *own = match additive {
            true => own.joined(list),
            false => list.clone(),
        };
    }
    /// RegisterBuffs 29E6C74.
    pub(crate) fn register_buffs(
        &mut self,
        id: InstanceId,
        list: &[Arc<BuffData>],
        additive: bool,
    ) {
        let own = &mut self.shot_mut(id).payload.buffs;
        if !additive {
            own.clear();
        }
        own.extend_from_slice(list);
    }
    /// Blackboard.Assign on a board that others can share.
    pub(crate) fn extend_board(&mut self, board: &BoardRef, by: &Blackboard) {
        self.boards.get_mut(board).assign(by);
    }
    /// RegisterExtraBlackboard 29E6E30: into a copy of its own, or as a copy (29E6F68).
    pub(crate) fn register_board(&mut self, id: InstanceId, board: &BoardRef, additive: bool) {
        let board = if additive {
            let own = self.shot(id).payload.board.clone();
            let own = self.copy_board(&own);
            let extra = self.board(Some(board)).clone();
            self.boards.get_mut(&own).assign(&extra);
            own
        } else {
            self.copy_board(board)
        };
        self.shot_mut(id).payload.board = board;
    }

    /// ApplyAtkScaleToDamageNode 29EA680. An ability that scales no hit keeps the list, but the parts add
    /// theirs to it again all the same (29EAB24).
    pub(crate) fn scale_damage(&mut self, id: InstanceId, scale: Fp, how: Scaling) {
        let ability = self.shot(id).ability.as_ref();
        if let Some(a) = ability.and_then(|own| own.lock(self)).cloned() {
            if let Some(before) = self.scale_shot(&a, scale, how) {
                let list = self.shot_actions(&a, ProjectileEvent::HitObject as u8);
                self.register_actions(
                    id,
                    ProjectileEvent::HitObject,
                    &list.unwrap_or_default(),
                    false,
                    false,
                );
                if how.once {
                    self.scale_shot(&a, before, how);
                }
            }
        }
        self.each_part(id, |battle, class, me| class.register_extra(battle, me));
    }

    /// The projectiles that a unit has launched and that still fly.
    pub(crate) fn stop_shots(&mut self, shots: &[ObjectPtr]) {
        for shot in shots {
            if let Some(id) = shot.lock(self) {
                self.stop_shot(id);
            }
        }
    }
}
