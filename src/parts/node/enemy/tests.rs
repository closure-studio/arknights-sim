use crate::engine::{BattleController, BlackboardValue, Buff, action::BUFF, scheduler::MAIN};
use crate::stage::prefab::shipped::scheduler_nodes;
use crate::stage::{GameData, PrefabData, Run};
use std::path::Path;

#[test]
fn a_null_skill_name_is_supplied_by_the_executing_board() {
    let data = GameData::open(Path::new("data")).unwrap();
    let prefabs = PrefabData::open(Path::new("prefab_data")).unwrap();
    let mut run = Run::load(&data, "main_05-10", &prefabs, &Default::default()).unwrap();
    let actions = scheduler_nodes(
        &[("TriggerEnemySkill", "trigger_enemy_skill_when_buff_finish")],
        &mut run,
    );
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    let route = b.stage().routes.level[16].clone().unwrap();
    let id = b
        .spawn_with_route(MAIN, "enemy_1508_faust", route, &Default::default())
        .unwrap();
    for _ in 0..2 {
        b.on_tick(|_, _| {});
    }
    let skill = b.find_enemy_skill(id, "CriticalHit", true).unwrap();
    let board = b.ability(&b.enemy(id).skills[skill].ability).board.clone();
    let mut snapshot = b.snapshot();
    snapshot.buff = b
        .add_buff(
            id,
            Some(id),
            Buff {
                key: "trigger_enemy_skill_when_buff_finish".into(),
                lifetime: None,
                flags: vec![],
                modifiers: vec![],
            },
        )
        .unwrap();
    let node = actions[0].node(0);
    assert!(!node.execute(&mut b, Some(&board), BUFF, &mut snapshot));
    b.write(
        Some(&board),
        "skill_name",
        BlackboardValue::String("CriticalHit".into()),
    );
    assert!(node.execute(&mut b, Some(&board), BUFF, &mut snapshot));
    assert_eq!(b.enemy(id).skills[skill].used, 1);
}
