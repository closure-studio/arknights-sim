//! LrwzrdRangedAttack: one fixed line, never a trace to the chosen unit.
use super::{Class, Row, shooter};
use crate::engine::{
    BattleController, InstanceId,
    ability::AbilityClass,
    action::ActionList,
    projectile::{Launch, Origin},
};
use crate::entity::{
    AbilityRef, Aim, Assignment, Effects, FinishReason, ProjectileData, parse_direction,
};
use crate::math::{DIRECTIONS, EPS};
use crate::parts::ability::ranged::{Plain, Ranged, track};
use crate::read::{Result, Unused};
use std::sync::Arc;

#[derive(Debug)]
struct Lrwzrd {
    base: Ranged<Plain>,
    shots: [Arc<ProjectileData>; 4],
    owner_direction: bool,
    extra: ActionList,
}

pub(in crate::parts) fn read(r: &mut Row<'_>) -> Result<Class> {
    let base = shooter(r, Ok(Plain))?;
    let mut shot = |field| match r.word(field)?.filter(|key| !key.is_empty()) {
        Some(key) => r.projectile(field, &key),
        None => Ok(base.own.shot.clone()),
    };
    let shots = [
        shot("_upProjectile")?,
        shot("_rightProjectile")?,
        shot("_downProjectile")?,
        shot("_leftProjectile")?,
    ];
    r.ignore(Unused::Native, &["_hasExtraAction"]);
    Ok(Arc::new(Lrwzrd {
        base,
        shots,
        owner_direction: r.truth("_useOwnerDirection")?,
        extra: r.actions("_extraActions")?,
    }))
}

impl AbilityClass for Lrwzrd {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }

    // 3028A70: replace the assigned list, not the original damage node.
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        id: InstanceId,
        data: &Assignment,
    ) {
        self.base.set_data(b, a, id, data);
        if !self.extra.is_empty() {
            let actions = b.bind_shared_hits(a, &self.extra);
            b.replace_basic_actions(a, actions);
        }
    }

    // 3028B88 / 3029350: UP aims at row zero; the fixed positions still face Vector2.up.
    fn cast_on_targets(&self, b: &mut BattleController, a: &AbilityRef, _: &Effects) -> bool {
        let Some(target) = b
            .ability(a)
            .cast
            .targets
            .first()
            .and_then(|p| p.lock(b))
            .filter(|&id| b.alive(id))
        else {
            return false;
        };
        let owner = b.ability_owner(a);
        let (x, y) = b.ability_position(owner);
        let (tx, ty) = b.ability_position(target);
        let (dx, dy) = (tx - x, ty - y);
        let direction = if self.owner_direction {
            usize::from(parse_direction(b.unit(owner).face_to, 0.))
        } else if dx * dx + dy * dy < EPS * EPS {
            1
        } else if dx.abs() >= dy.abs() {
            if dx < 0. { 3 } else { 1 }
        } else if dy < 0. {
            0
        } else {
            2
        };
        let map = &b.stage().map;
        let end = [
            (x, 0.),
            ((map.width - 1) as f32, y),
            (x, (map.height - 1) as f32),
            (0., y),
        ][direction];
        let fixed = |(x, y)| Aim::Directed([x, y, -0.], DIRECTIONS[direction]);
        if let Some(id) = b.launch(Launch {
            data: &self.shots[direction],
            from: Origin::Ability(a.clone()),
            start: fixed((x, y)),
            target: fixed(end),
        }) {
            track(b, a, id);
        }
        false
    }

    // 3029578: interrupt even when the base did not wait for invalidation.
    fn cast_end(&self, b: &mut BattleController, a: &AbilityRef, reason: FinishReason) {
        self.base.cast_end(b, a, reason);
        b.clear_shots(a);
    }
}
