//! ClemntS2Behaviour (cs 358630): the flight ends before a tile that nobody walks to.
use super::*;
use crate::stage::map::MotionMode;

#[derive(Debug)]
pub(in crate::parts) struct EdgeStop {
    /// `_stopProjectileIfNextGridNotPassable`, without which it asks for nothing.
    pub stops: bool,
    pub highland: bool,
    pub edges: bool,
    pub distance: f32,
    pub eps: f32,
}
impl ProjectilePart for EdgeStop {
    fn init_state(&self, own: &mut States) {
        own.add(None::<PartRef>);
    }
    /// 2EA0EE4.
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, _: &Aim) {
        *b.shot_part_mut::<Option<PartRef>>(me) = beside(b, me);
    }
    /// 2EA0FBC, 2EA1070.
    fn tick(&self, b: &mut BattleController, me: PartRef, _: Fp) {
        let Some(movement) = *b.shot_part::<Option<PartRef>>(me) else {
            return;
        };
        let ahead = Ahead::of(b, movement);
        if !self.stops || ahead.distance > self.distance || ahead.distance <= self.eps {
            return;
        }
        let map = b.map();
        // 2EA14FC, then 2EA169C.
        let closed = !map.passable(ahead.next, MotionMode::Walk)
            || map.tile(ahead.next).class.hole_like(b, ahead.next)
            || self.highland && map.tile(ahead.next).highland;
        let edge = |to: usize| {
            map.contains(ahead.here)
                && map.tile(ahead.here).goes[MotionMode::Walk as usize] & (1 << to) == 0
        };
        if closed || self.edges && ahead.direction.is_some_and(edge) {
            b.stop_shot(me.projectile);
        }
    }
}
