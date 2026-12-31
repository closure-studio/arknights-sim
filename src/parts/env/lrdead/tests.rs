use super::*;
use crate::engine::edited_neighbours as edited;
use crate::parts::env::tests::{frames, managers, neighbours, node, run};

const KEY: &str = "env_v050_mainline14_lrdeadP2Ctrl";

/// The front between 4 and 11 of main_14-16, with an ATK of 100 that grows by 50 up to 180 on both sides.
fn front() -> (B, Id, Id) {
    let number = |key, value| (key, BlackboardValue::Number(value));
    let text = |key, value: &str| (key, BlackboardValue::String(value.into()));
    let board = [
        text("difs", "0|1|2"),
        text("offsets", "1|2|4"),
        number("ally_eff_start_col", 8.),
        number("base_enemy_atk", 100.),
        number("enemy_atk_step", 50.),
        number("bound_enemy_atk", 180.),
        number("base_ally_atk", 100.),
        number("ally_atk_step", 50.),
        number("bound_ally_atk", 180.),
        number("atk_scale_to_boss", 3.),
        number("dmg_interval", 1.),
    ];
    let (mut b, id, _) = neighbours(managers(KEY, &board).unwrap(), |_| {});
    let enemy = b.enemies().map(|(id, _)| id).find(|&id| b.alive(id));
    let enemy = enemy.unwrap();
    for unit in [id, enemy] {
        b.unit_mut(unit)
            .overwrite(crate::engine::Attribute::MaxHp, Fp::from(100_000));
        b.unit_mut(unit).hp = Fp::from(100_000);
        b.unit_mut(unit)
            .overwrite(crate::engine::Attribute::Res, Fp::from(0));
    }
    (b, id, enemy)
}
fn skill(b: &mut B, id: Id, by_boss: bool) -> bool {
    let from = if by_boss {
        "enemy_lrdead[triggerSkill]"
    } else {
        "trap_lrcore[triggerSkill]"
    };
    let list = node(from, "Mainline14TriggerSkill", &[]).unwrap();
    run(b, id, &list, &[]).0
}
fn own(b: &mut B) -> State {
    b.manager_state::<State>(KEY).unwrap().clone()
}
/// What one tick of the damage does to the unit.
fn lost(b: &B, id: Id) -> f32 {
    let mut b = b.clone();
    let me = b.env(KEY).unwrap().uid;
    let me = Part { uid: me, index: 0 };
    let hp = b.unit(id).hp;
    b.env_state(me).get_mut::<State>().damage.make_ready();
    Line(own(&mut b).rules).tick(&mut b, me, Fp::from(0));
    (hp - b.unit(id).hp).as_float().round()
}

#[test]
fn the_line_moves_with_the_balance_of_the_skills() {
    let (mut b, id, _) = front();
    assert_eq!(own(&mut b).offset, 0.);
    assert_eq!(own(&mut b).exceed, 5.);
    // The boss leads by one, and nobody has answered yet.
    assert!(skill(&mut b, id, true));
    assert_eq!(own(&mut b).offset, -100.);
    // A skill of an ally counts at once, but moves the line half a second later.
    assert!(skill(&mut b, id, false));
    assert_eq!(own(&mut b).ally.count, 1);
    frames(&mut b, 10);
    assert_eq!(own(&mut b).offset, -100.);
    frames(&mut b, 10);
    assert_eq!(own(&mut b).offset, 1.);
    let mut behind = b.clone();
    assert!(skill(&mut behind, id, true));
    assert_eq!(own(&mut behind).offset, 0.5);
    for offset in [2., 4., 5., 5.] {
        assert!(skill(&mut b, id, false));
        frames(&mut b, 20);
        assert_eq!(own(&mut b).offset, offset);
    }
    let died = "enemy_lrdead[inform_death]";
    let died = node(died, "Mainline14InformLrdeadDeath", &[]).unwrap();
    assert!(run(&mut b, id, &died, &[]).0);
    assert_eq!(own(&mut b).offset, 100.);
}

#[test]
fn each_side_hurts_whoever_stands_behind_the_line() {
    let (mut b, id, enemy) = front();
    assert_eq!((lost(&b, id), lost(&b, enemy)), (0., 0.));
    assert!(skill(&mut b, id, true));
    // Column 5 is before 8 + 100.
    assert_eq!((lost(&b, id), lost(&b, enemy)), (100., 0.));
    own_mut(&mut b, |own| own.enemy.count = 2);
    assert_eq!(lost(&b, id), 150.);
    own_mut(&mut b, |own| own.enemy.count = 3);
    assert_eq!(lost(&b, id), 180.);
    b.character_mut(id).category = 2;
    assert_eq!(lost(&b, id), 0.);
    // For the allies the enemy must be at the line or beyond it: 8 - 4.
    own_mut(&mut b, |own| {
        own.enemy.active = false;
        own.ally.trigger();
        own.offset = 4.;
    });
    b.enemy_mut(enemy).registered = Some(Grid { row: 3, col: 4 });
    assert_eq!(lost(&b, enemy), 100.);
    b.enemy_mut(enemy).registered = Some(Grid { row: 3, col: 3 });
    assert_eq!(lost(&b, enemy), 0.);
    let mark = |b: &mut B, key: &str| {
        let buff = crate::engine::Buff {
            key: key.into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        };
        b.add_buff(enemy, None, buff).unwrap().unwrap();
    };
    mark(&mut b, "enemy_lrdead[p2_mark]");
    assert_eq!(lost(&b, enemy), 0.);
    // The marked one everywhere, once the allies lead beyond the list, and by the scale for a boss.
    own_mut(&mut b, |own| own.offset = own.exceed);
    b.enemy_mut(enemy).registered = Some(Grid { row: 3, col: 2 });
    assert_eq!(lost(&b, enemy), 300.);
    mark(&mut b, "enemy_lrking[mark][p1]");
    assert_eq!(lost(&b, enemy), 0.);
}
/// 29299D0 and 292A218 walk the sides: trap_159_lrcore is a character of the enemy, and nobody of the front hurts it.
#[test]
fn whoever_is_of_the_other_side_is_not_hurt() {
    use crate::entity::BattleSide;
    let (mut b, id, enemy) = front();
    b.enemy_mut(enemy).registered = Some(Grid { row: 3, col: 9 });
    own_mut(&mut b, |own| {
        own.enemy.trigger();
        own.ally.trigger();
    });
    assert_eq!((lost(&b, id), lost(&b, enemy)), (100., 100.));
    let mut core = b.clone();
    core.switch_side(id, BattleSide::Enemy);
    assert_eq!((lost(&core, id), lost(&core, enemy)), (0., 100.));
    b.switch_side(enemy, BattleSide::Ally);
    assert_eq!((lost(&b, id), lost(&b, enemy)), (100., 0.));
}
fn own_mut(b: &mut B, edit: impl FnOnce(&mut State)) {
    edit(b.manager_state::<State>(KEY).unwrap());
}

#[test]
fn without_the_environment_its_nodes_fail_and_devices_of_the_enemy_are_refused() {
    let (mut b, id, _) = edited(|_| {});
    assert!(!skill(&mut b, id, true));
    let board = [("enable_damage_to_lrcore", BlackboardValue::Number(1.))];
    let refused = managers(KEY, &board).err().unwrap().to_string();
    assert!(refused.contains("enable_damage_to_lrcore"), "{refused}");
}
