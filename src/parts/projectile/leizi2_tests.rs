use crate::engine::{
    BattleController, FIXED_DELTA_TIME_FP, InstanceId, edited_neighbours,
    projectile::{Launch, Origin},
};
use crate::entity::Aim;
use crate::math::Vec2;
use crate::stage::map::MotionMode;
use crate::stage::prefab::shipped::Shipped;

/// 2EF0C40 on main_01-01, whose row 3 is the road and whose tile (4, 3) is a wall. At one tile per second a second and
/// a half ends either a tile and a half ahead, or a tile behind the edge that turned it back after half a second.
#[test]
fn leizi2_ball_turns_back_at_walls_edges_and_her_own_likes() {
    let data = Shipped::open()
        .projectile("projectile_char_leizi2_s3")
        .unwrap();
    // The first stands at (3, 5) on the road, the second on the wall above it.
    let ahead = |b: &mut BattleController, source: InstanceId, start: Vec2, face: Vec2| -> f32 {
        let attack = b.unit(source).modes[0].attack.clone().unwrap();
        let aim = Aim::Directed([start.0, start.1, 0.], face);
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(attack),
                start: aim,
                target: aim,
            })
            .unwrap();
        for _ in 0..45 {
            b.common_tick_shot(shot, FIXED_DELTA_TIME_FP);
        }
        let [x, y, _] = b.shot(shot).position;
        (x - start.0) * face.0 + (y - start.1) * face.1
    };
    let (turned, passed) = (-0.5, 1.5);
    let near = |found: f32, wanted: f32, what: &str| {
        assert!((found - wanted).abs() < 0.1, "{what}: {found} {wanted}");
    };
    let (up, right, left) = ((0., 1.), (1., 0.), (-1., 0.));
    let (mut b, on_road, above) = edited_neighbours(|_| {});
    near(ahead(&mut b, on_road, (1., 3.), right), passed, "road");
    near(ahead(&mut b, on_road, (3., 3.), up), turned, "wall");
    near(
        ahead(&mut b, on_road, (0., 3.), left),
        turned,
        "edge of the map",
    );
    // 2EF0F00: the tile of its source, unless that one flies.
    near(ahead(&mut b, on_road, (4., 3.), right), turned, "source");
    near(
        ahead(&mut b, above, (4., 3.), right),
        passed,
        "someone else",
    );
    b.unit_mut(on_road).block.mode = MotionMode::Fly;
    near(ahead(&mut b, on_road, (4., 3.), right), passed, "it flies");
    // 2EF100C: one with the id of its source.
    let (mut b, on_road, above) = edited_neighbours(|run| {
        run.squad[1].member.character = run.squad[0].member.character.clone();
    });
    near(ahead(&mut b, above, (4., 3.), right), turned, "the same id");
    b.unit_mut(on_road).block.mode = MotionMode::Fly;
    near(ahead(&mut b, above, (4., 3.), right), passed, "that flies");
}
