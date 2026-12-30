//! IceTile and IceCornerTile both recheck frozen state after each friction step.
use super::{TileClass, live::Fixed};
use crate::engine::{
    BattleController as B, EnemyState, Flag, InstanceId as Id, Listener, ObjectPtr,
    UnitEvent::FrictionUpdated,
};
use crate::math::{EPS, Vec2, norm};
use crate::stage::GridPosition as Grid;
use std::sync::Arc;

pub(crate) const CORNER: &str = "Torappu.Battle.IceCornerTile";
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ice(pub Option<Vec2>);
#[derive(Clone)]
struct Slide(Listener);

impl TileClass for Ice {
    fn init(&self, b: &mut B, g: Grid) {
        let ice = *self;
        b.cell_state(g).add(Slide(Arc::new(move |b, (unit, _)| {
            if let Some(id) = unit {
                ice.check(b, g, id);
            }
        })));
    }
    // 29926FC / 29921B4: verify again after the base grants, then listen on the enemy.
    fn entered(&self, b: &mut B, g: Grid, id: Id) {
        if Fixed.accepts_switch(b, g, id) {
            self.check(b, g, id);
            let cb = b.cell(g).get::<Slide>().0.clone();
            b.unit_mut(id).events.listen(FrictionUpdated, false, &cb);
        }
    }
    // 29925EC / 29920A4: restore even if entry was refused.
    fn left(&self, b: &mut B, g: Grid, id: Id) {
        b.enemy_mut(id).forced.friction = 1.;
        let cb = b.cell(g).get::<Slide>().0.clone();
        b.unit_mut(id).events.forget(FrictionUpdated, &cb);
    }
}
impl Ice {
    // 2992454 / 2991F38 / 2991D28.
    fn check(&self, b: &mut B, g: Grid, id: Id) {
        if !b.alive(id) {
            return self.left(b, g, id);
        }
        b.enemy_mut(id).forced.friction = if b.unit(id).has(Flag::Frozen) {
            0.5
        } else {
            1.
        };
        let Some(offset) = self.0 else {
            return;
        };
        if !b.unit(id).has(Flag::UnbalanceImmune)
            && b.enemy(id).state() == Some(EnemyState::Unbalance)
        {
            orbit(b, g, id, offset);
        }
    }
}

fn dot(a: Vec2, b: Vec2) -> f32 {
    a.0 * b.0 + a.1 * b.1
}
// MathUtil.Project 99EB5E0.
fn project(a: Vec2, b: Vec2) -> Vec2 {
    let scale = dot(a, b) / dot(b, b);
    (b.0 * scale, b.1 * scale)
}

fn orbit(b: &mut B, g: Grid, id: Id, offset: Vec2) {
    // 2991E38 / 2991230: both transforms are in world coordinates before subtraction.
    let (ax, ay) = b.stage().map.anchor();
    let (x, y) = g.center();
    let tile = (x + ax, y + ay);
    let (x, y) = b.enemy(id).map_position();
    let at = (x + ax, y + ay);
    if (at.0 - tile.0).abs() > 0.5 + EPS || (at.1 - tile.1).abs() > 0.5 + EPS {
        return;
    }
    let center = (tile.0 + offset.0, tile.1 + offset.1);
    let radial = (center.0 - at.0, center.1 - at.1);
    let r = dot(radial, radial).sqrt();
    let v = b.enemy(id).forced.velocity;
    // 2991558–1860: outside the orbit, reflect each projection towards its exit.
    if r > 1. + EPS {
        let exit = |axis| {
            let dir = norm(axis);
            let (x, y) = project(v, dir);
            if dot(v, dir) < 0. { (-x, -y) } else { (x, y) }
        };
        let a = exit((center.0 - tile.0, 0.));
        let d = exit((0., center.1 - tile.1));
        b.enemy_mut(id).forced.velocity = (a.0 + d.0, a.1 + d.1);
        return;
    }
    if r <= 0.4 + EPS {
        return;
    }
    // 2991888–1A68: damp only the radial component, then restore speed in this order.
    let (x, y) = project(v, radial);
    let factor = (r - 0.4) / 0.6;
    let damped = (v.0 - x * factor, v.1 - y * factor);
    let speed = dot(damped, damped).sqrt();
    let speed = speed + (dot(v, v).sqrt() - speed);
    let (x, y) = norm(damped);
    let v = (x * speed, y * speed);
    b.enemy_mut(id).forced.velocity = v;
    // 2991A94–1D20: StillPull reverses the direction it is given.
    let (x, y) = project(v, radial);
    let tangent = (v.0 - x, v.1 - y);
    let force = dot(tangent, tangent) * b.enemy(id).body.mass / r * (r / 0.8).clamp(0., 1.);
    if force >= -EPS {
        let (x, y) = norm(radial);
        b.still_pull(id, ObjectPtr::NULL, (-x, -y), force);
    }
}
