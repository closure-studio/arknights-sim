//! NearestHighlandWallBottomMovement.OnInit 2EECE04: straight on to the foot of the first wall behind lowland.
use super::*;
use crate::engine::BlackboardValue;
use crate::stage::GridPosition;
use crate::stage::map::FOUR;

#[derive(Clone, Debug)]
pub(crate) struct WallBottom {
    pub base: Paracurve,
    /// `_includeSourceGrid`
    pub own_grid: bool,
}

impl WallBottom {
    /// _SetTargetPos 2EECF00. None leaves m_targetPos.
    fn target(&self, b: &mut BattleController, id: InstanceId) -> Option<Vec3> {
        let source = b.shot_source(id)?;
        let a = b.shot(id).ability.as_ref()?.lock(b)?;
        let (at, direction) = (b.grid(source), b.unit(source).direction);
        let &(dy, dx) = FOUR.get(usize::from(direction))?;
        let run = &b.game()?.run;
        let range = run.ranges.get(b.ability(a).range.id.as_deref()?)?;
        let skipped = usize::from(!self.own_grid);
        let count = range.tiles.len().checked_sub(skipped)?;
        // 2BFE4C4: on to the border of the map.
        let steps = (skipped as i32..).map(|i| GridPosition {
            row: at.row + dy * i,
            col: at.col + dx * i,
        });
        let line: Vec<_> = steps.take_while(|&to| b.map().contains(to)).collect();
        let last = count.min(line.len()).checked_sub(1)?;
        let high = |i: usize| b.tile(line[i]).highland;
        // 2EED320–47C: the last lowland of the first stretch.
        let low = (0..=last).find(|&i| !high(i));
        let end = low.map(|from| (from..last).find(|&i| high(i + 1)).unwrap_or(last));
        let wall = low.is_some() && end.is_some_and(|i| i < last);
        // 2EED48C: a range that the border cuts ends at a wall too.
        let hit = wall || count > line.len();
        let to = line[if hit { end.unwrap_or(0) } else { last }];
        let z = if !hit && b.tile(to).highland {
            -run.graphic_highland
        } else {
            0.
        };
        let half = if hit { 0.5 } else { 0. };
        let (x, y) = to.center();
        let target = [x + dx as f32 * half, y + dy as f32 * half, z];
        let board = b.shot(id).payload.board.clone();
        let flag = BlackboardValue::Number(f32::from(u8::from(hit)));
        b.write(Some(&board), "hit_wall_flag", flag);
        Some(target)
    }
}

impl Moving for WallBottom {
    fn state(&self, own: &mut States) {
        self.base.state(own);
    }
    fn reset(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.reset(b, c);
    }
    fn set_up(
        &self,
        b: &mut BattleController,
        c: Call<'_>,
        start: &Aim,
        _: &Aim,
    ) -> Result<(), ()> {
        let to = self.target(b, c.me.projectile).unwrap_or_default();
        self.base.set_up(b, c, start, &Aim::Fixed(to))
    }
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        if Paracurve::advance(b, c, dt) {
            self.check(b, c);
        }
    }
    fn check(&self, b: &mut BattleController, c: Call<'_>) {
        self.base.check(b, c, self.clone());
    }
    fn arrives(&self, b: &mut BattleController, c: Call<'_>) -> bool {
        self.base.arrives(b, c)
    }
}

#[test]
fn b3_ash_stops_at_the_foot_of_a_wall_or_at_the_end_of_her_range() {
    use crate::engine::{
        edited_neighbours,
        projectile::{Launch, Origin},
    };
    use crate::stage::prefab::shipped::Shipped;
    let data = Shipped::open()
        .projectile("projectile_chr_ash_s3_logic")
        .unwrap();
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let a = b.unit(owner).modes[0].attack.clone().unwrap();
    let at = b.grid(owner);
    b.unit_mut(owner).direction = 3;
    // (range, columns to the left with a wall, columns to the target, flag): 4-1 has four tiles beside its own.
    let cases: [(&str, &[i32], f32, f32); 5] = [
        ("4-1", &[3], 2.5, 1.),
        ("4-1", &[1, 3], 2.5, 1.),
        ("4-1", &[], 4., 0.),
        ("4-1", &[4], 3.5, 1.),
        // The map ends five tiles from it, within the six of 6-1.
        ("6-1", &[], at.col as f32 + 0.5, 1.),
    ];
    for (range, walls, to, flag) in cases {
        for i in 1..=at.col {
            let tile = GridPosition {
                col: at.col - i,
                ..at
            };
            b.tile_mut(tile).highland = walls.contains(&i);
        }
        b.ability_mut(&a).range.id = Some(range.into());
        let (x, y) = at.center();
        let id = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(a.clone()),
                start: Aim::Fixed([x, y, -0.5]),
                target: Aim::Fixed([x + 1., y, 0.]),
            })
            .unwrap();
        let me = PartRef {
            projectile: id,
            index: b.shot(id).movement.unwrap(),
        };
        let target = b.shot_part::<Motion>(me).target;
        assert_eq!(target, [x - to, y, 0.], "{range} {walls:?}");
        let board = b.board(Some(&b.shot(id).payload.board));
        assert_eq!(board.number("hit_wall_flag"), Some(flag));
    }
}
