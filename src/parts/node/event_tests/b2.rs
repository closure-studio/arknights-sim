use super::*;
use crate::engine::{SelectorRef, ability::Channel};
use crate::stage::prefab::shipped::shipped_selector;

fn equip(b: &mut Battle, id: InstanceId) -> SelectorRef {
    let mut searches = crate::entity::Searches::default();
    let slot = shipped_selector(
        "enemy/enemy_10021_vtcar",
        2019701310075945276,
        &mut searches,
    );
    b.unit_mut(id).searches = searches.into();
    b.set_up_searches(id);
    let sel = b.unit(id).selectors[slot.0].clone();
    let a = b.channel(id, Channel::Attack).unwrap();
    b.reset_selector(&sel, &b.targeting(&a), None);
    sel
}

#[test]
fn equipment_occupies_its_root_until_finish_and_blocks_a_second_pick() {
    let events = &template("enemy_vtmstr_equip_tr")["eventToActions"];
    let born = checked_node(events["ON_OWNER_POST_BORN"][0].clone(), "_addition");
    let finish = checked_node(events["ON_OWNER_FINISH"][0].clone(), "_blackboardKey");
    let (mut b, id, other, mut s) = owner();
    let sel = equip(&mut b, id);
    let at = b.grid(id);
    s.tile = Some(b.grid(other));
    let available = |b: &mut Battle| {
        let mut tiles = vec![at];
        b.selector(&sel)
            .class
            .clone()
            .post_filter_tiles(b, &sel, &mut tiles);
        !tiles.is_empty()
    };
    assert!(available(&mut b));
    assert!(b.run_actions(&born, None, BUFF, &mut s));
    assert_eq!(b.tile(at).board.int("act37side_equip"), Some(1));
    assert!(!available(&mut b));
    assert!(b.run_actions(&finish, None, BUFF, &mut s));
    assert!(available(&mut b));
    s.buff = None;
    assert!(!b.run_actions(&born, None, BUFF, &mut s));
    assert_eq!(b.tile(at).board.int("act37side_equip"), Some(0));
    b.tile_mut(at).board.put("act37side_equip", V::Number(0.9));
    assert!(available(&mut b));
    b.add_buff(
        id,
        Some(id),
        crate::engine::Buff {
            key: "enemy_vtmstr_equip_char[mark]".into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        },
    )
    .unwrap()
    .unwrap();
    assert!(!available(&mut b));
}

#[test]
fn b2_excu2_uses_remaining_progress_at_the_zero_boundary() {
    let list = node("excu2_t_1", "CheckSkillRemainingProgress", "_condType");
    let (mut b, id, mut s) = values::with_skill();
    for (progress, pass) in [(1, false), (0, true)] {
        b.skill_mut(id).state.locked_progress = Some(Fp::from(progress));
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), pass);
    }
}

#[test]
fn b2_parrot_and_cledub_count_from_the_last_checkpoint() {
    let name = "CheckEnemyWhetherReachedSomeCheckPoint";
    let parrot = node("parrot_m1_t[ThrowTrigger]", name, "_backToFront");
    let dead = node("cledub_m2_t[dead_tri]", name, "_indexBbKey");
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    let at = b.main_cursor(enemy);
    let mut data = (*b.cursor(at).data).clone();
    data.checkpoints.clear();
    data.move_and_wait(1.);
    b.reconstruct_route(enemy, data.end, data.checkpoints);
    let board = b.global_board(0);
    b.cursor_mut(at).index = 1;
    assert!(!b.run_actions(&parrot, None, BUFF, &mut s));
    b.cursor_mut(at).index = 2;
    assert!(b.run_actions(&parrot, None, BUFF, &mut s));
    assert!(!b.run_actions(&dead, Some(&board), BUFF, &mut s));
    b.write(Some(&board), "dead_index", V::Number(1.));
    assert!(b.run_actions(&dead, Some(&board), BUFF, &mut s));
}

#[test]
fn vtarsn_discards_checkpoints_only_with_a_buff_source() {
    let list = node(
        "trap_vtarsn_s_changeRoute[work]",
        "EnemyChangeRouteToTarget",
        "_enemy",
    );
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    let at = b.main_cursor(enemy);
    let old = b.cursor(at).data.end;
    assert_ne!(old, b.grid(id));
    let mut data = (*b.cursor(at).data).clone();
    data.move_and_wait(1.);
    b.reconstruct_route(enemy, old, data.checkpoints);
    let event = || crate::engine::Buff {
        key: "event".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    s.buff = b.add_buff(enemy, None, event()).unwrap();
    assert!(s.buff.is_some());
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    assert!(!b.cursor(at).data.checkpoints.is_empty());
    s.buff = b.add_buff(enemy, Some(id), event()).unwrap();
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(b.cursor(at).data.end, b.grid(id));
    assert!(b.cursor(at).data.checkpoints.is_empty());
}

#[test]
fn vtcar_cannot_change_character_range_but_a_character_needs_the_named_selector() {
    let list = node(
        "enemy_vtcar_stun",
        "ModifyCharacterAbilityRange",
        "_allowNoRangeSelector",
    );
    let (mut b, id, _, mut s) = owner();
    let sel = equip(&mut b, id);
    let r = b.selector(&sel).range.clone().unwrap();
    let a = b.channel(id, Channel::Attack).unwrap();
    std::sync::Arc::make_mut(&mut b.ability_mut(&a).meta).name = "equip".into();
    b.ability_mut(&a).selector = Some(sel);
    let mut board = Blackboard::default();
    board.put("range_id", V::String("x-4".into()));
    let board = b.boards.insert(board);
    let character = s.buff;
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, enemy));
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
    s.buff = character;
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    assert_eq!(b.ability(&a).range.id.as_deref(), Some("x-4"));
    assert_eq!(b.grid_range(&r).loaded.as_deref(), Some("x-4"));
    b.ability_mut(&a).selector = None;
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
}
