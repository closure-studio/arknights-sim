//! RangedAttackWithProjectilesRotatingAround owns its shots across casts.
use super::{Class, Row, shooter};
use crate::engine::{
    BattleController as B, CoroutineHost, InstanceId, ObjectPtr,
    ability::AbilityClass,
    projectile::{Launch, Origin},
};
use crate::entity::{AbilityRef, Aim, Assignment, Effects, States};
use crate::parts::ability::ranged::{Plain, Ranged};
use crate::parts::projectile::movement::orbit::rotate_z;
use crate::read::{Result, Rule::Data};
use std::sync::Arc;

#[derive(Debug)]
struct Rotating {
    base: Ranged<Plain>,
    radius: f32,
    radius_key: String,
    count: i32,
    count_key: String,
    spread: bool,
}
#[derive(Default, Clone)]
struct Managed {
    radius: f32,
    count: i32,
    // 3038348 / 3038444 retain the pooled projectile, not the UID of this flight.
    hosts: Vec<CoroutineHost>,
}

pub(in crate::parts) fn rotating(r: &mut Row<'_>) -> Result<Class> {
    let spread = match r.whole("_projectileType")? {
        0 => false,
        1 => true,
        _ => return Err(r.reject("_projectileType", Data("require mainline 14 or Lrtsia"))),
    };
    Ok(Arc::new(Rotating {
        base: shooter(r, Ok(Plain))?,
        radius: r.real("_radius")?,
        radius_key: r.text("_radiusKey")?,
        count: r.whole("_initCount")?,
        count_key: r.text("_initCountKey")?,
        spread,
    }))
}

fn interrupt(b: &mut B, a: &AbilityRef) {
    // 30372A4 / 303809C check the current occupant before each Interrupt.
    for host in std::mem::take(&mut b.ability_mut(a).own.get_mut::<Managed>().hosts) {
        if let Some(id) = b
            .enumerate_shots()
            .into_iter()
            .filter_map(|p| p.lock(b))
            .find(|&id| b.shot(id).host == host)
        {
            b.stop_shot(id);
        }
    }
}
impl AbilityClass for Rotating {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.add(Managed::default());
    }
    // 30370AC
    fn set_data(&self, b: &mut B, a: &AbilityRef, owner: InstanceId, data: &Assignment) {
        self.base.set_data(b, a, owner, data);
        let board = b.board(Some(&b.ability(a).board));
        let radius = board.number(&self.radius_key).unwrap_or(self.radius);
        let count = board.int(&self.count_key).unwrap_or(self.count);
        let managed = b.ability_mut(a).own.get_mut::<Managed>();
        (managed.radius, managed.count) = (radius, count);
        interrupt(b, a);
    }
    // 3037494: snapshot the center and face before the first launch. Lrtsia uses integer steps.
    fn cast_on_target(&self, b: &mut B, a: &AbilityRef, target: Option<InstanceId>, _: &Effects) {
        let Some(id) = target else { return };
        let &Managed { radius, count, .. } = b.ability(a).own.get();
        if count <= 0 {
            return;
        }
        let [x, y, z] = b.root_position(id);
        let dx = if b.unit(b.ability_owner(a)).left {
            -radius
        } else {
            radius
        };
        let target = Aim::Unit(ObjectPtr::new(b, id));
        for i in 0..count {
            let offset = [dx, 0., 0.];
            let [u, v, _] = if self.spread {
                let angle = (i * (360 / count)) as f32;
                rotate_z((angle.to_radians() * 0.5).sin_cos(), offset)
            } else {
                offset
            };
            // 3037B0C / 3037D1C → 3037E34: no base hit, muzzle, or per-cast wait list.
            if let Some(shot) = b.launch(Launch {
                data: &self.base.own.shot,
                from: Origin::Ability(a.clone()),
                start: Aim::Fixed([x + u, y + v, z]),
                target,
            }) {
                let host = b.shot(shot).host;
                b.ability_mut(a).own.get_mut::<Managed>().hosts.push(host);
            }
        }
    }
    // 3037F5C
    fn detached(&self, b: &mut B, a: &AbilityRef) {
        interrupt(b, a);
    }
}
