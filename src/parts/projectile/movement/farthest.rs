//! FarthestPointMovement.OnInit 2EDCCE8: override the pose after AdvancedMovement.
use super::*;
use crate::entity::parse_direction;

#[derive(Debug)]
pub(crate) struct Farthest {
    pub base: Advanced,
    pub direction: Option<u8>,
    pub start_face: bool,
    pub target_face: bool,
    pub toward: bool,
    pub vertical: bool,
    pub horizontal: bool,
    pub trace: bool,
    pub height: Option<u8>,
    pub remove: bool,
}

impl Farthest {
    // 2AADEEC: RangeRow is already rotated to UP; cross=0 means col=0 and dot=row.
    fn endpoint(
        &self,
        b: &BattleController,
        id: InstanceId,
        source: InstanceId,
        dir: u8,
        z: f32,
    ) -> Option<Vec3> {
        let height = self.height?;
        let a = b.shot(id).ability.as_ref()?.lock(b)?;
        let range = b.ability(a).range.id.as_deref()?;
        let run = &b.game()?.run;
        let tiles = &run.ranges.get(range)?.tiles;
        let steps = tiles
            .iter()
            .filter(|g| g.col == 0 && g.row >= 0)
            .map(|g| g.row)
            .max()?;
        let (dy, dx) = crate::stage::map::FOUR[dir as usize];
        let at = b.grid(source);
        let z = match height {
            1 => b.root_position(source)[2],
            2 => 0.,
            3 => run.graphic_highland, // 2EDD598 → 296C24C reads the positive map setting.
            _ => z,
        };
        Some([
            (at.col + dx * steps) as f32,
            (at.row + dy * steps) as f32,
            z,
        ])
    }
}

impl Moving for Farthest {
    fn state(&self, own: &mut States) {
        self.base.state(own);
    }
    fn reset(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.reset(b, c);
    }
    // 2EDCD88: each later override wins. The axis constraints use the source, not the muzzle.
    fn set_up(
        &self,
        b: &mut BattleController,
        c: Call<'_>,
        start: &Aim,
        target: &Aim,
    ) -> Result<(), ()> {
        self.base.set_up(b, c, start, target)?;
        let id = c.me.projectile;
        let Some(source) = b.shot_source(id) else {
            return Ok(());
        };
        let mut dir = self.direction.unwrap_or(b.unit(source).direction);
        if self.start_face {
            dir = parse_direction(face(b, start), 0.);
        }
        if self.target_face {
            dir = parse_direction(face(b, target), 0.);
        }
        let origin = c.own(b).origin;
        if self.toward || self.vertical || self.horizontal {
            let [x, y, _] = b.aim_point(target)?.unwrap_or_default();
            let [sx, sy, _] = if self.vertical || self.horizontal {
                b.root_position(source)
            } else {
                origin
            };
            let dx = if self.vertical { 0. } else { x - sx };
            let dy = if self.horizontal { 0. } else { y - sy };
            dir = parse_direction((dx, dy), 0.);
        }
        if let Some(t) = b.shot_target(id).filter(|_| self.trace) {
            dir = b.unit(t).direction;
        }
        let Some(&(x, y)) = DIRECTIONS.get(dir as usize) else {
            return Ok(());
        };
        let point = self
            .endpoint(b, id, source, dir, origin[2])
            .unwrap_or(origin);
        let own = c.own_mut(b);
        own.target = point;
        own.direction = [x, y, 0.];
        if self.remove {
            own.mount = None;
            b.trace_target(id, &Aim::Directed(point, (x, y)));
        }
        Ok(())
    }
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        self.base.tick(b, c, dt);
    }
    fn check(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.check(b, c);
    }
    fn arrives(&self, b: &mut BattleController, c: Call<'_>) -> bool {
        self.base.arrives(b, c)
    }
}

#[test]
fn b3_fcanon_uses_the_farthest_forward_grid_or_the_launch_point() {
    use crate::engine::{
        edited_neighbours,
        projectile::{Launch, Origin},
    };
    use crate::stage::prefab::shipped::Shipped;
    let data = Shipped::open().projectile("projectile_fcanon").unwrap();
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let a = b.unit(owner).modes[0].attack.clone().unwrap();
    let (x, y) = b.grid(owner).center();
    let start = [x + 0.1, y + 0.2, -0.5];
    for (range, expected) in [(Some("1-2"), [x - 1., y, -0.5]), (None, start)] {
        b.ability_mut(&a).range.id = range.map(Into::into);
        let id = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(a.clone()),
                start: Aim::Fixed(start),
                target: Aim::Fixed([x + 1., y, 0.]),
            })
            .unwrap();
        let me = PartRef {
            projectile: id,
            index: b.shot(id).movement.unwrap(),
        };
        assert_eq!(b.shot_part::<Motion>(me).target, expected);
        b.common_tick_shot(id, crate::engine::FIXED_DELTA_TIME_FP);
        assert!(b.shot(id).position[0] < start[0]);
    }
}
