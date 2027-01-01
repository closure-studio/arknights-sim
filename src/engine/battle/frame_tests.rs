use super::side_tests::{advance_until, load, start};
use super::*;
use crate::engine::{Routine, Step, TickEvent};
use crate::entity::BattleSide;
use crate::stage::GridPosition;
use crate::stage::squad::Command;

const SPOT: (&str, GridPosition) = ("char_284_spot", GridPosition { row: 3, col: 5 });
const RANG: (&str, GridPosition) = ("char_503_rang", GridPosition { row: 4, col: 5 });

fn run(ops: &[(u32, u8, u32)]) -> Run {
    load(&[SPOT, RANG], ops, BattleSide::Enemy)
}
fn frames(b: &mut BattleController, count: u32) {
    for _ in 0..count {
        b.on_tick(|_, _| {});
    }
}
fn cost(b: &BattleController) -> i32 {
    b.game().unwrap().cost()
}
fn deployed(b: &BattleController) -> usize {
    b.operators().count()
}

struct Mode {
    resumes: u32,
    lasts_until: u32,
}
impl GameMode for Mode {
    fn on_map_random_reset(&self, _seed: i32, random: &mut LegacyRandom) {
        *random = LegacyRandom::new(77);
    }
    fn final_schedule(&self, _: &mut BattleController, _: i32) -> Routine {
        let mut left = self.resumes;
        Routine::new(move |_| {
            left -= 1;
            if left == 0 { Step::Done } else { Step::Yield }
        })
    }
    fn game_not_finish_condition(&self, battle: &mut BattleController) -> bool {
        battle.fixed_frame_cnt() < self.lasts_until
    }
}
