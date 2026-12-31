//! TargetTileLRFarthestMovement 2EF3448: along the row of the target, from one end of the battle area to the other.
use super::*;
use crate::stage::GridPosition;

#[derive(Debug)]
pub(crate) struct Edges {
    pub base: Advanced,
    /// `_isLeftToRight`
    pub rightwards: bool,
    /// `_overrideMovementAdjustable`
    pub adjustable: bool,
}
/// m_targetTile, dropped as the projectile stops (2EF3858).
#[derive(Clone, Default)]
struct Edge(Option<GridPosition>);

impl Moving for Edges {
    fn state(&self, own: &mut States) {
        self.base.state(own);
        own.add(Edge::default());
    }
    fn adjustable(&self) -> bool {
        self.adjustable
    }
    fn reset(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.reset(b, c);
    }
    fn set_up(
        &self,
        b: &mut BattleController,
        c: Call<'_>,
        _: &Aim,
        target: &Aim,
    ) -> Result<(), ()> {
        let [x, y, _] = b.aim_point(target)?.unwrap_or_default();
        let row = GridPosition::from_vector_position(x, y).row;
        // 2964D58 / 2965144. shortcut: the whole map; a boss rush has an area of its own, when one has this part.
        let ends = [0, b.map().width as i32 - 1].map(|col| GridPosition { row, col });
        let [from, to] = if self.rightwards {
            ends
        } else {
            [ends[1], ends[0]]
        };
        b.shot_part_mut::<Edge>(c.me).0 = Some(to);
        self.base.set_up(b, c, &Aim::Tile(from), &Aim::Tile(to))?;
        let origin = c.own(b).origin;
        c.place(b, origin);
        let way = if self.rightwards { 1. } else { -1. };
        c.own_mut(b).direction = [way, 0., 0.];
        Ok(())
    }
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        self.base.tick(b, c, dt);
    }
    fn check(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.check(b, c);
    }
    /// 2EF3918.
    fn trace_point(&self, b: &BattleController, c: Call<'_>) -> Option<Vec3> {
        match b.shot_part::<Edge>(c.me).0 {
            Some(to) => Some(b.tile_point(to)),
            None => self.base.trace_point(b, c),
        }
    }
    fn arrives(&self, b: &mut BattleController, c: Call<'_>) -> bool {
        self.base.arrives(b, c)
    }
    fn stopped(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.stopped(b, c);
        *b.shot_part_mut(c.me) = Edge::default();
    }
}
