use super::*;
use crate::engine::{Blackboard, BlackboardValue as V};
use crate::entity::{Flags, Masks};

fn takes(
    b: &mut BattleController,
    v: &Validator,
    board: &Blackboard,
    owner: InstanceId,
    id: InstanceId,
) -> bool {
    let mut checks = vec![];
    v.set_data(board, &mut checks);
    b.checks_take(
        v,
        &mut checks,
        &|b, o| Some(TargetOptions::bind(o, b, owner)),
        Some(owner),
        id,
        false,
    )
}

#[test]
fn tocka_and_dminon_ask_their_own_buffs_about_any_target() {
    let board = Blackboard::default();
    let (mut b, owner, a, _) = crowd();
    let tocka = validator("character/char_4244_tocka", -9014692208020384042);
    mark(&mut b, a, "tocka_t2[aoe_mark]", vec![]);
    assert!(!takes(&mut b, &tocka, &board, owner, a));
    mark(&mut b, owner, "tocka_t2[aoe_mark]", vec![]);
    assert!(takes(&mut b, &tocka, &board, owner, a));
    // Without keys no buff counts, which `_excludeKey` turns round; the side is still that of the options.
    let (mut b, owner, other) = edited_neighbours(|_| {});
    let dminon = validator("character/char_4246_dminon", 6911374522353665594);
    assert!(takes(&mut b, &dminon, &board, owner, other));
    let enemy = enemy(&b);
    assert!(!takes(&mut b, &dminon, &board, owner, enemy));
}

#[test]
fn thumpy_takes_enemies_up_to_the_mass_level_of_its_board() {
    let (mut b, owner, a, _) = crowd();
    let v = validator("character/char_4235_thumpy", 6790175863515465345);
    let mut board = Blackboard::default();
    for (mass, given, expected) in [
        (0, None, true),
        (1, None, false),
        (1, Some(1.), true),
        (2, Some(1.), false),
    ] {
        b.unit_mut(a)
            .overwrite(Attribute::MassLevel, Fp::from(mass));
        if let Some(given) = given {
            board.put("mass_level", V::Number(given));
        }
        assert_eq!(
            takes(&mut b, &v, &board, owner, a),
            expected,
            "{mass} {given:?}"
        );
    }
}

#[test]
fn sort_81_puts_units_without_sp_last_and_equal_ratios_newest_first() {
    let (mut b, a, c) = edited_neighbours(|_| {});
    let sort = crate::parts::sorts(81).unwrap();
    let by = b.reference(a);
    let rank = |b: &mut BattleController, sp: [(i32, i32); 2], newer: InstanceId| {
        for (id, (now, max)) in [a, c].into_iter().zip(sp) {
            b.unit_mut(id).sp.max = max;
            b.unit_mut(id).sp.set(Fp::from(now));
            b.unit_mut(id).created = Fp::from(i32::from(id == newer));
        }
        let mut found = vec![a, c];
        b.rank(&mut found, sort, &by, 2);
        found[0]
    };
    assert_eq!(rank(&mut b, [(5, 10), (6, 10)], a), c);
    assert_eq!(rank(&mut b, [(5, 10), (8, 16)], a), a);
    assert_eq!(rank(&mut b, [(5, 10), (8, 16)], c), c);
    assert_eq!(rank(&mut b, [(0, 0), (0, 10)], a), c);
}

#[test]
fn sort_82_puts_nightmares_before_sleepers_before_hatred() {
    let (mut b, owner, a, c) = crowd();
    let sort = crate::parts::sorts(82).unwrap();
    let by = b.reference(owner);
    let first = |b: &mut BattleController, combos: [u64; 2]| {
        for (id, combos) in [a, c].into_iter().zip(combos) {
            b.unit_mut(id).attributes.flags = Flags::new(&Masks {
                combos,
                ..Masks::default()
            });
        }
        let mut found = vec![c, a];
        b.rank(&mut found, sort, &by, 2);
        found[0]
    };
    const SLEEPING: u64 = 1;
    const NIGHTMARE: u64 = 1 << 3;
    assert_eq!(first(&mut b, [0, 0]), a);
    assert_eq!(first(&mut b, [0, SLEEPING]), c);
    assert_eq!(first(&mut b, [SLEEPING, NIGHTMARE]), c);
    assert_eq!(first(&mut b, [SLEEPING, SLEEPING]), a);
}
