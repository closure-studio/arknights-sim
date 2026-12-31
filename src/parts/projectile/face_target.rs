//! FaceProjectileRotationToTargetDirection (cs 502676): the body points where its target looks.
use super::movement::heading;
use super::read::Row;
use crate::engine::{BattleController, Fp, projectile::ProjectilePart};
use crate::entity::{Aim, PartRef, States};
use crate::math::{DIRECTIONS, Vec2};
use crate::read::{Result, Rule::Projectiles};
use std::sync::Arc;

#[derive(Debug)]
struct FaceTarget;
#[derive(Clone, Copy, Default)]
struct Direction(Vec2);

pub(in crate::parts) fn read(r: &mut Row<'_>) -> Result<Arc<dyn ProjectilePart>> {
    // 2EA75F8 turns the body once more, within the projectile.
    let still = !r.has_loose_body()?;
    let rule = Projectiles("require no colliders on a body of its own");
    r.check(still, "m_Script", rule);
    Ok(Arc::new(FaceTarget))
}
impl ProjectilePart for FaceTarget {
    fn init_state(&self, own: &mut States) {
        own.add(Direction::default());
    }
    /// 2EA72C0.
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, target: &Aim) {
        let unit = match *target {
            Aim::Mount(ptr, _) | Aim::FaceHit(ptr, _) => ptr.lock(b),
            _ => None,
        };
        let to = match unit {
            Some(id) => DIRECTIONS[usize::from(b.unit(id).direction)],
            None => heading(b, me.projectile),
        };
        b.shot_part_mut::<Direction>(me).0 = to;
    }
    /// 2EA74EC, MapUtil.FaceTo2d 2BFE8A8.
    fn tick(&self, b: &mut BattleController, me: PartRef, _: Fp) {
        let (x, y) = b.shot_part_mut::<Direction>(me).0;
        let shot = b.shot_mut(me.projectile);
        (shot.facing, shot.tilt, shot.across) = ((y, -x), 1., (1., 0.));
        b.moved_colliders(me.projectile);
    }
}

#[test]
fn the_range_of_the_eagle_points_where_she_looks() {
    use crate::engine::{
        ObjectPtr, edited_neighbours,
        projectile::{Launch, Origin},
    };
    use crate::entity::MountKind;
    let key = "projectile_chr_svash2_s3";
    let data = crate::stage::prefab::shipped::Shipped::open()
        .projectile(key)
        .unwrap();
    let (mut b, owner, target) = edited_neighbours(|_| {});
    // Of two units that look to different sides the target decides.
    b.unit_mut(owner).direction = 0;
    b.unit_mut(target).direction = 3;
    let at = ObjectPtr::new(&b, target);
    let turned = |target| {
        let mut b = b.clone();
        let shot = Launch {
            data: &data,
            from: Origin::Ability(b.unit(owner).modes[0].attack.clone().unwrap()),
            start: Aim::Unit(ObjectPtr::new(&b, owner)),
            target,
        };
        let shot = b.launch(shot).unwrap();
        b.common_tick_shot(shot, crate::engine::FIXED_DELTA_TIME_FP);
        (b.shot(shot).facing, heading(&b, shot))
    };
    // The local x axis is a quarter turn right of (-1, 0).
    assert_eq!(turned(Aim::Mount(at, MountKind(0))).0, (0., 1.));
    // 2EA74BC: a unit that is no mount point gives only the direction of the movement.
    let (facing, (x, y)) = turned(Aim::Unit(at));
    assert!(x * y != 0. && facing == (y, -x));
}
