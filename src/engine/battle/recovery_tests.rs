use super::ability_tests::{SPOT, load};
use super::buff_tests::struck;
use super::side_tests::start;
use super::*;
use crate::engine::{Attribute, InstanceId};

pub(super) fn hurt(attributes: &[(Attribute, Fp)], hp: i32) -> (BattleController, InstanceId) {
    let mut run = load("main_00-01", &[(SPOT, 1, (2, 2), 1)]);
    run.initial = run.cap;
    run.stage.waves[0].fragments[0].pre_delay = 1000.;
    for &(attribute, value) in attributes {
        run.squad[0].panel.set(attribute, value);
    }
    let mut battle = start(run);
    battle.on_tick(|_, _| {});
    let (id, _) = battle.operators().next().unwrap();
    battle.unit_mut(id).hp = Fp::from(hp);
    (battle, id)
}

pub(super) fn gains(battle: &mut BattleController, id: InstanceId, ticks: u32) -> Vec<i32> {
    let mut gain = || {
        let before = battle.unit(id).hp;
        battle.on_tick(|_, _| {});
        (battle.unit(id).hp - before).as_int()
    };
    (0..ticks).map(|_| gain()).collect()
}
