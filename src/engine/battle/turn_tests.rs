use super::Reason;
use super::ability_tests::{MAIN_01_01, SLIME, SPOT, captured_battle, load};
use super::buff_tests::crowd;
use super::flag_tests::gives;
use super::modifier_tests::{Log as Told, does};
use super::push_tests::hound;
use super::side_tests::{advance_until, start, template};
use crate::engine::{
    BattleController, BuffEvent, FIXED_DELTA_TIME_FP, Flag, InstanceId, Listener, UnitEvent,
};
use crate::entity::MountKind;
use crate::math::Vec2;
use crate::parts::unit::UNITS;
use crate::read::{Field, Log};
use serde_json::json;
use std::path::Path;
use std::sync::Arc;

const LEFT: Vec2 = (-1., 0.);
const RIGHT: Vec2 = (1., 0.);
const UP: Vec2 = (0., 1.);

pub(super) fn turning(frame: u32) -> (BattleController, InstanceId) {
    let mut b = captured_battle(
        72,
        "stage main_04-02
run seed=78182649
member 2147483654 char_126_shotst 1 1 0 0 -1 0
op 4212aaa2 0 2147483654 2 4 0
",
    );
    while b.fixed_frame_cnt() < frame {
        b.on_tick(|_, _| {});
    }
    let found = b.operators().find(|&(id, _)| b.instance_uid(id) == 84);
    let id = found.unwrap().0;
    (b, id)
}

fn sides(b: &BattleController, id: InstanceId) -> String {
    let mut b = b.clone();
    let mut side = |_| {
        b.tick_tweens(FIXED_DELTA_TIME_FP);
        let pose = b.unit(id).pose();
        let side = if pose.left { 'l' } else { 'r' };
        match pose.turn {
            Some(_) => side.to_ascii_uppercase(),
            None => side,
        }
    };
    (0..7).map(&mut side).collect()
}
fn aim(b: &BattleController, id: InstanceId) -> [f32; 3] {
    let c = b.character(id);
    let (body, pose) = (c.unit.body.as_ref().unwrap(), c.unit.pose());
    let hit = body.mounts[usize::from(MountKind::HIT.0)].unwrap()[usize::from(pose.back)];
    body.graphic.as_ref().unwrap().point(hit, pose)
}

fn grani() -> (BattleController, InstanceId) {
    let mut run = load("main_00-01", &[("char_220_grani", 30, (2, 2), 1)]);
    run.initial = run.cap;
    let mut b = start(run);
    advance_until(&mut b, |b| b.operators().any(|(id, _)| b.unit(id).located));
    let id = super::skill_tests::only(&b);
    (b, id)
}
