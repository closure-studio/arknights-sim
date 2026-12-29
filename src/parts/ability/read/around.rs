//! AroundTargetRangedAttack fires from the target's root tile towards its foot, not from the owner's muzzle.
use super::{Class, Row, shooter};
use crate::engine::{
    BattleController as B, InstanceId,
    ability::AbilityClass,
    projectile::{Launch, Origin},
};
use crate::entity::{AbilityRef, Aim, Assignment, Effects, MountKind, States, rotate};
use crate::parts::ability::ranged::{Ranged, RangedKind, Shooting};
use crate::read::{Result, Rule::Abilities};
use std::sync::Arc;

#[derive(Debug)]
struct Around {
    base: Ranged<Ring>,
    count: i32,
    radius: f32,
    forward: bool,
    clear: bool,
}
#[derive(Debug)]
struct Ring;
#[derive(Default, Clone)]
struct Volley {
    count: i32,
    radius: f32,
    start: [f32; 3],
}

pub(in crate::parts) fn around(r: &mut Row<'_>) -> Result<Class> {
    // 3020248 needs a validated next_projectile_key and the old logic and graphic projectiles.
    r.flags(
        Abilities,
        &[
            ("_createNewProjectileWhenCastOnTarget", 0),
            ("_emitToInputPosWhenTargetIsInvalid", 0),
            ("_emitToInputRootTileWhenTargetIsInvalid", 0),
        ],
    );
    Ok(Arc::new(Around {
        count: r.whole("_projectileCnt")?,
        radius: r.real("_projectileAroundRadius")?,
        forward: r.truth("_useCharacterDirectionAsForward")?,
        clear: r.truth("_clearProjectilesWhenDetached")?,
        base: shooter(r, Ok(Ring))?,
    }))
}
impl RangedKind for Ring {
    // 3020E84: bypass the muzzle group and the create event, but keep RangedAttack's shot list.
    fn create(&self, b: &mut B, a: &AbilityRef, own: &Shooting, target: Aim) -> Option<InstanceId> {
        b.launch(Launch {
            data: &own.shot,
            from: Origin::Ability(a.clone()),
            start: Aim::Fixed(b.ability(a).own.get::<Volley>().start),
            target,
        })
    }
}
impl AbilityClass for Around {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Volley::default());
    }
    // 302003C
    fn set_data(&self, b: &mut B, a: &AbilityRef, owner: InstanceId, data: &Assignment) {
        self.base.set_data(b, a, owner, data);
        let board = b.board(Some(&b.ability(a).board));
        let count = board.int("cnt").unwrap_or(self.count);
        let radius = board.number("range_radius").unwrap_or(self.radius);
        let volley = b.ability_mut(a).own.get_mut::<Volley>();
        (volley.count, volley.radius) = (count, radius);
    }
    // 3020470, 302094C: the angle of the first launch is one step, not zero.
    fn cast_on_target(&self, b: &mut B, a: &AbilityRef, target: Option<InstanceId>, _: &Effects) {
        let Some(id) = target else { return };
        let Some(tile) = b.root_tile(id) else { return };
        let &Volley { count, radius, .. } = b.ability(a).own.get();
        if count <= 0 {
            return;
        }
        let [x, y, z] = b.tile_point(tile);
        let (ax, ay) = b.stage().map.anchor();
        let (x, y) = (x + ax, y + ay);
        let dy = (y + radius) - y;
        let length = (dy * dy).sqrt();
        let unit = if length > 1e-5 { dy / length } else { 0. };
        // 30213C8: quaternion about +Z, composed before rotating the up vector.
        let direction = if self.forward {
            b.unit(b.ability_owner(a)).direction
        } else {
            0
        };
        let (s, c) = half_angle([0., -90., 180., 90.][usize::from(direction)]);
        let step = 360. / count as f32;
        let target = b.aim_at(id, MountKind(0));
        for i in 1..=count {
            let (sin, cos) = half_angle(step * i as f32);
            let rotation = [0., 0., cos * s + sin * c, cos * c - sin * s];
            let [dx, dy, _] = rotate(rotation, [0., unit, 0.]);
            b.ability_mut(a).own.get_mut::<Volley>().start =
                [x + length * dx - ax, y + length * dy - ay, z];
            self.base.shoot(b, a, target);
        }
    }
    // 3020FCC
    fn detached(&self, b: &mut B, a: &AbilityRef) {
        self.base.detached(b, a);
        if self.clear {
            b.clear_shots(a);
        }
    }
}
fn half_angle(degrees: f32) -> (f32, f32) {
    (degrees.to_radians() * 0.5).sin_cos()
}
