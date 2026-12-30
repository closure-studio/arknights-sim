//! The grid axis is sampled at birth, independently of the muzzle and subsequent turns.
use super::{Advanced, Call, Motion, Moving, Vec3};
use crate::engine::{BattleController as Battle, BlackboardValue, Fp, projectile::ProjectilePart};
use crate::entity::{Aim, PartRef, States, parse_direction};
use crate::math::{DIRECTIONS, Vec2};
use crate::stage::{
    GridPosition as Grid,
    map::{MotionMode::Walk, TileMap},
};

#[derive(Clone, Copy)]
struct Axis {
    anchor: Vec2,
    initial: Grid,
    direction: u8,
}
impl Axis {
    // 2EDC160, 2EB4F0C: only a valid source direction permits a root-tile anchor.
    fn born(b: &Battle, me: PartRef) -> Self {
        let projectile = me.projectile;
        let shot = b.shot(projectile);
        let source = b
            .shot_source(projectile)
            .filter(|&id| b.unit(id).direction < 4);
        let direction = if let Some(id) = source {
            b.unit(id).direction
        } else {
            let [x, y, _] = shot.movement.map_or([0.; 3], |index| {
                b.shot_part::<Motion>(PartRef { projectile, index })
                    .direction
            });
            // 2BFEC74: even a zero vector parses as UP.
            parse_direction((x, y), 0.)
        };
        let anchor = source
            .and_then(|id| b.root_tile(id))
            .map_or((shot.position[0], shot.position[1]), Grid::center);
        Self {
            anchor,
            initial: Grid::from_vector_position(anchor.0, anchor.1),
            direction,
        }
    }
    fn progress(self, [x, y, _]: Vec3) -> f32 {
        let (dx, dy) = DIRECTIONS[self.direction as usize];
        (x - self.anchor.0) * dx + (y - self.anchor.1) * dy
    }
    fn point(self, progress: f32) -> Vec2 {
        let (dx, dy) = DIRECTIONS[self.direction as usize];
        (self.anchor.0 + dx * progress, self.anchor.1 + dy * progress)
    }
}

#[derive(Debug)]
pub(crate) struct Conditional {
    pub base: Advanced,
    pub highland: f32,
    pub hole: f32,
}
#[derive(Clone, Copy)]
struct Sweep {
    axis: Axis,
    previous: Grid,
    left: bool,
}
impl Sweep {
    fn born(b: &Battle, me: PartRef) -> Self {
        let axis = Axis::born(b, me);
        Self {
            axis,
            previous: axis.initial,
            left: false,
        }
    }
    // 2EDC6F8: latch departure before the two distinct offset tests.
    fn blocked(&mut self, map: &TileMap, offsets: &Conditional, progress: f32) -> bool {
        let (x, y) = self.axis.point(progress);
        let (dx, dy) = DIRECTIONS[self.axis.direction as usize];
        let at = |offset| Grid::from_vector_position(x + dx * offset, y + dy * offset);
        self.left |= Grid::from_vector_position(x, y) != self.axis.initial;
        let hole = at(offsets.hole);
        if self.left && map.contains(hole) && map.tile(hole).class.is_hole() {
            return true;
        }
        let grid = at(offsets.highland);
        if (self.left || grid != self.axis.initial)
            && (map.highland(grid) || !map.passable(grid, Walk))
        {
            return true;
        }
        let previous = std::mem::replace(&mut self.previous, grid);
        previous != grid
            && map.contains(previous)
            && map.tile(previous).goes[Walk as usize] & (1 << self.axis.direction) == 0
    }
    // 2EDC41C/5E0: sample every forward half tile, then the end even when moving back.
    fn hit(
        &mut self,
        map: &TileMap,
        offsets: &Conditional,
        from: Vec3,
        next: Vec3,
    ) -> Option<Vec3> {
        let axis = self.axis;
        let end = axis.progress(next);
        let mut p = axis.progress(from);
        let hit = loop {
            let step = p + 0.5;
            if !(step < end && step > p) {
                break self.blocked(map, offsets, end).then_some(end);
            }
            p = step;
            if self.blocked(map, offsets, p) {
                break Some(p);
            }
        };
        let (x, y) = axis.point(hit?);
        let (u, v) = axis.point(end);
        Some([(next[0] - u) + x, (next[1] - v) + y, next[2]])
    }
}

impl Moving for Conditional {
    fn state(&self, own: &mut States) {
        self.base.state(own);
        own.add(None::<Sweep>);
    }
    fn reset(&self, b: &mut Battle, c: Call<'_>) {
        *b.shot_part_mut(c.me) = None::<Sweep>;
        self.base.reset(b, c);
    }
    fn set_up(&self, b: &mut Battle, c: Call<'_>, start: &Aim, target: &Aim) -> Result<(), ()> {
        self.base.set_up(b, c, start, target)
    }
    fn born(&self, b: &mut Battle, c: Call<'_>) {
        *b.shot_part_mut(c.me) = Some(Sweep::born(b, c.me));
    }
    fn tick(&self, b: &mut Battle, c: Call<'_>, dt: Fp) {
        self.base.tick(b, c, dt);
    }
    fn commit(&self, b: &mut Battle, c: Call<'_>, next: Vec3) -> bool {
        let mut state = *b.shot_part::<Option<Sweep>>(c.me);
        if let Some(sweep) = state.as_mut().filter(|_| b.game().is_some()) {
            let at = sweep.hit(b.map(), self, c.position(b), next);
            *b.shot_part_mut(c.me) = state;
            if let Some(at) = at {
                c.place(b, at);
                c.stop(b);
                return false;
            }
        }
        self.base.commit(b, c, next)
    }
    fn check(&self, b: &mut Battle, c: Call<'_>) {
        self.base.check(b, c);
    }
    fn arrives(&self, b: &mut Battle, c: Call<'_>) -> bool {
        self.base.arrives(b, c)
    }
}

#[derive(Debug)]
pub(crate) struct Increase(pub f32);
#[derive(Clone, Default)]
struct Scale {
    axis: Option<Axis>,
    initial: Fp,
    delta: Fp,
    max: Option<Fp>,
}
impl Scale {
    // 2EB51E8: the cap is directional, including for negative deltas.
    fn update(b: &mut Battle, me: PartRef, born: bool) {
        let own = b.shot_part::<Self>(me);
        let Some(axis) = own.axis else { return };
        let shot = b.shot(me.projectile);
        let count = if born {
            0
        } else {
            let (x, y) = axis.point(axis.progress(shot.position));
            let grid = Grid::from_vector_position(x, y);
            if axis.direction % 2 == 0 {
                (grid.row - axis.initial.row).abs()
            } else {
                (grid.col - axis.initial.col).abs()
            }
        };
        let value = own.initial + Fp::from(count) * own.delta;
        let value = own
            .max
            .filter(|&max| own.delta * (value - max) > Fp::from(0))
            .unwrap_or(value);
        let board = shot.payload.board.clone();
        b.write(
            Some(&board),
            "append_atk_scale",
            BlackboardValue::Number(value.as_float()),
        );
    }
}
impl ProjectilePart for Increase {
    fn init_state(&self, own: &mut States) {
        own.add(Scale::default());
    }
    // 2EB4C08: detach before writing, but sample from the original board.
    fn init(&self, b: &mut Battle, me: PartRef, _: &Aim, _: &Aim) {
        let board = b.shot(me.projectile).payload.board.clone();
        b.register_board(me.projectile, &board, false);
        *b.shot_part_mut(me) = Scale {
            axis: None,
            initial: b.fp(Some(&board), "init_atk_scale", self.0),
            delta: b.fp(Some(&board), "delta_atk_scale", 0.),
            max: b
                .board(Some(&board))
                .number("max_atk_scale")
                .map(Fp::from_float),
        };
    }
    fn born(&self, b: &mut Battle, me: PartRef) {
        b.shot_part_mut::<Scale>(me).axis = Some(Axis::born(b, me));
        Scale::update(b, me, true);
    }
    fn tick(&self, b: &mut Battle, me: PartRef, _: Fp) {
        if !b.shot(me.projectile).stopped {
            Scale::update(b, me, false);
        }
    }
    fn stopped(&self, b: &mut Battle, me: PartRef) {
        Scale::update(b, me, false);
    }
}
