//! ReboundMovement: turns back where it enters another tile that it cannot pass.
use super::farthest::Farthest;
use super::*;
use crate::stage::{GridPosition, map::MotionMode};

#[derive(Debug)]
pub(crate) struct Rebound {
    pub base: Farthest,
    /// `_reboundWithCharSourceRoot`
    pub at_source: bool,
    /// `_reboundWithCharSourceClone`
    pub at_clone: bool,
}
/// m_lastPos.
#[derive(Clone, Copy, Default)]
struct Last(Option<GridPosition>);

fn grid(b: &BattleController, c: Call<'_>) -> GridPosition {
    let [x, y, _] = b.shot(c.me.projectile).position;
    GridPosition::from_vector_position(x, y)
}
impl Rebound {
    fn turns(&self, b: &BattleController, c: Call<'_>, at: GridPosition) -> bool {
        if !b.on_map(at) || b.tile(at).highland {
            return true;
        }
        let source = b.shot_source(c.me.projectile);
        let Some(source) = source.filter(|&id| b.is_character(id)) else {
            return false;
        };
        let walks = |id| b.block_mode(id) == MotionMode::Walk;
        // 2EF0F00.
        if self.at_source && at == b.grid(source) && walks(source) {
            return true;
        }
        // 2EF0FBC, 2EF100C.
        self.at_clone
            && b.bottom(at)
                .is_some_and(|id| b.unit_key(id) == b.unit_key(source) && walks(id))
    }
}
impl Moving for Rebound {
    fn state(&self, own: &mut States) {
        self.base.state(own);
        own.add(Last::default());
    }
    fn reset(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.reset(b, c);
    }
    fn set_up(
        &self,
        b: &mut BattleController,
        c: Call<'_>,
        start: &Aim,
        target: &Aim,
    ) -> Result<(), ()> {
        self.base.set_up(b, c, start, target)
    }
    /// 2EF0BAC.
    fn born(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.born(b, c);
        *b.shot_part_mut(c.me) = Last(Some(grid(b, c)));
    }
    /// 2EF0C40. Where it turns it does not note the tile, so it asks again until it has left it (2EF0DF8).
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        self.base.tick(b, c, dt);
        let at = grid(b, c);
        if b.shot_part::<Last>(c.me).0 == Some(at) {
            return;
        }
        if self.turns(b, c, at) {
            let own = c.own_mut(b);
            own.direction = own.direction.map(|v| -v);
        } else {
            *b.shot_part_mut(c.me) = Last(Some(at));
        }
    }
    fn check(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.check(b, c);
    }
    fn arrives(&self, b: &mut BattleController, c: Call<'_>) -> bool {
        self.base.arrives(b, c)
    }
}
