use super::ability_tests::{SPOT, load};
use super::buff_tests::struck;
use super::side_tests::start;
use super::*;
use crate::engine::{InstanceId, Panel};

/// Spot, deployed at F1 with these slots and hurt before its first tick, alone on the field.
pub(super) fn hurt(slots: &[(usize, Fp)], hp: i32) -> (BattleController, InstanceId) {
    let mut run = load("main_00-01", &[(SPOT, 1, (2, 2), 1)]);
    run.initial = run.cap;
    run.stage.waves[0][0].pre_delay = 1000.;
    for &(slot, value) in slots {
        run.squad[0].panel.0[slot] = value.raw_value();
    }
    let mut battle = start(run);
    battle.on_tick(|_, _| {});
    let (id, _) = battle.operators().next().unwrap();
    battle.unit_mut(id).hp = Fp::from(hp);
    (battle, id)
}

/// The points that `id` gains in each of its next ticks.
pub(super) fn gains(battle: &mut BattleController, id: InstanceId, ticks: u32) -> Vec<i32> {
    let mut gain = || {
        let before = battle.unit(id).hp;
        battle.on_tick(|_, _| {});
        (battle.unit(id).hp - before).as_int()
    };
    (0..ticks).map(|_| gain()).collect()
}

#[test]
fn an_operator_recovers_from_the_first_tick_of_its_birth() {
    const RATE: usize = Panel::HP_RECOVERY_PER_SEC;
    // 30 steps of 143165440 raw leave 4096 of a second.
    let (mut b, id) = hurt(&[(RATE, Fp::from(1))], 10);
    let mut expected = vec![0; 60];
    (expected[29], expected[59]) = (1, 1);
    assert_eq!(b.character(id).state(), 7);
    assert_eq!(gains(&mut b, id, 60), expected);

    let (mut b, id) = hurt(&[(RATE, Fp::from(80))], 10);
    assert_eq!(gains(&mut b, id, 8), [2, 3, 3, 2, 3, 3, 2, 3]);
    let (mut b, id) = hurt(&[(RATE, Fp::from(150))], 10);
    assert_eq!(gains(&mut b, id, 4), [5; 4]);
    let (mut b, id) = hurt(&[(RATE, Fp::from(200))], 10);
    assert_eq!(gains(&mut b, id, 7), [6, 7, 7, 6, 7, 7, 6]);
}

#[test]
fn the_share_of_the_maximum_adds_to_the_rate() {
    let slots = [
        (Panel::HP, Fp::from(200)),
        (Panel::HP_RECOVERY_PER_SEC, Fp::from(30)),
        (
            Panel::HP_RECOVERY_PER_SEC_BY_MAX_HP_RATIO,
            Fp::from_float(0.25),
        ),
    ];
    let (mut b, id) = hurt(&slots, 10);
    assert_eq!(gains(&mut b, id, 4), [2, 3, 3, 2]);
}

#[test]
fn a_dead_unit_does_not_recover() {
    let (mut b, id) = hurt(&[(Panel::HP_RECOVERY_PER_SEC, Fp::from(150))], 10);
    struck(
        &mut b,
        None,
        id,
        Fp::from(10_000),
        crate::entity::DamageType::Physical,
    );
    assert_eq!(gains(&mut b, id, 20), [0; 20]);
    assert_eq!(b.unit(id).hp, Fp::from(0));

    // Entity.alive asks for more than the tolerance (27C3640, 27AEF5C).
    let (mut b, id) = hurt(&[(Panel::HP_RECOVERY_PER_SEC, Fp::from(150))], 10);
    b.unit_mut(id).hp = Fp::EN5;
    b.on_tick(|_, _| {});
    assert_eq!(b.unit(id).hp, Fp::EN5);
}
