use super::*;
use crate::engine::{Buff, ability::Channel};
use crate::entity::DamageType;
use std::sync::Arc;

#[test]
fn logos_adds_only_to_the_magical_attack_snapshot() {
    let list = node(
        "logos_t_2[core]",
        "AtkAdditionUpBeforeCalcDamage",
        "_damageType",
    );
    let (mut b, _, _, mut s) = owner();
    let board = b.boards.insert(Blackboard::default());
    b.write(Some(&board), "atk_addition", V::Number(7.5));
    s.atk_info.addition = Fp::from(2);
    s.atk_info.damage = Some(DamageType::Physical);
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
    assert_eq!(s.atk_info.addition, Fp::from(2));
    s.atk_info.damage = Some(DamageType::Arts);
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    assert_eq!(s.atk_info.addition, Fp::from_float(9.5));
}

#[test]
fn logos_saves_hp_on_the_buff_even_without_a_prior_dynamic_value() {
    let mut raw = row("logos_s_1", "SaveHpToDynamicVar");
    let list = checked_node(raw.clone(), "_saveType");
    raw["_alwaysAssign"] = json!(false);
    let conditional = load(json!([raw])).unwrap();
    let (mut b, id, _, mut s) = owner();
    let own = attach(&mut b, id, id);
    s.buff = Some(own);
    let h = b.unit(id).buffs.board(own.uid).unwrap().clone();
    b.unit_mut(id).hp = Fp::from(73);
    assert!(!b.run_actions(&conditional, None, BUFF, &mut s));
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).number("dynamic"), Some(73.));
    b.unit_mut(id).hp = Fp::from(69);
    assert!(b.run_actions(&conditional, None, BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).number("dynamic"), Some(69.));
}

#[test]
fn logos_resets_the_existing_hit_only_from_its_own_locks() {
    let list = node(
        "logos_s_2",
        "ResetBuffAbilityAtkScaleWithBuffCnt",
        "_buffSourceType",
    );
    let (mut b, id, other, mut s) = owner();
    let a = b.channel(id, Channel::Attack).unwrap();
    let buff = |key: &str| Buff {
        key: key.into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    s.buff = b.give_ability_buff(&a, id, &Arc::new(buff("logos_s_2").into()));
    let hit = b.damage_node(&a).unwrap();
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), "atk_scale_base", V::Number(2.));
    b.write(Some(&h), "atk_scale_delta", V::Number(0.5));
    for (giver, expected) in [(other, 2.), (id, 2.5)] {
        let mut copy = b.clone();
        copy.add_buff(id, Some(giver), buff("logos_s_2[lock]"))
            .unwrap()
            .unwrap();
        assert!(copy.run_actions(&list, Some(&h), BUFF, &mut s));
        assert_eq!(copy.hit_state(&hit).scale, Fp::from_float(expected));
    }
}

#[test]
fn stmkgt_spawns_all_buildable_tiles_unless_random_is_enabled() {
    use crate::engine::scheduler::MAIN;
    use crate::stage::{GameData, Run};
    let mut raw = row("enemy_stmkgt_s[hero_hard]", "SpawnTokenOnRangeTile");
    let all = checked_node(raw.clone(), "_tileEffect");
    raw["_spawnOnRandomTiles"] = json!(true);
    let random = load(json!([raw])).unwrap();
    raw["_tileEffect"] = json!("not_indexed");
    assert!(
        load(json!([raw]))
            .unwrap_err()
            .to_string()
            .contains("_tileEffect")
    );

    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let run = Run::load(&data, "main_11-18", &LEVEL_INPUTS, &Default::default()).unwrap();
    let mut b = Battle::new(0);
    b.start_game(run.into());
    let route = b.stage().routes.level[3].clone().unwrap();
    let id = b
        .spawn_with_route(MAIN, "enemy_1533_stmkgt", route, &Default::default())
        .unwrap();
    let mut s = b.snapshot();
    s.source = Some(id);
    s.target = Some(id);
    let tiles = super::super::envs::box_of(&b, (b.grid(id), b.unit(id).direction), "x-4");
    let board = b.boards.insert(Blackboard::default());
    let spawned = |list: &ActionList| {
        let mut copy = b.clone();
        let mut snap = s.clone();
        assert!(copy.run_actions(list, Some(&board), BUFF, &mut snap));
        let placed = tiles.iter().filter_map(|&at| copy.bottom(at));
        placed
            .filter(|&token| {
                assert_eq!(copy.unit(token).side, copy.unit(id).side);
                copy.character_data(token).member.character == "trap_055_tileblock"
            })
            .count()
    };
    assert!(spawned(&all) > 1);
    assert_eq!(spawned(&random), 1);
}

#[test]
fn smephi_caches_before_scaling_and_casts_only_with_a_buff() {
    let list = node(
        "smephi_poison_trigger",
        "ModifyAbilityBlackboardAndCast",
        "_blackboardKeys",
    );
    let (mut b, id, _, mut s) = owner();
    let a = b.channel(id, Channel::Attack).unwrap();
    Arc::make_mut(&mut b.ability_mut(&a).meta).name = "Poison".into();
    let h = b.ability(&a).board.clone();
    b.write(Some(&h), "damage", V::Number(3.));
    b.write(Some(&h), "max_stack_cnt", V::Number(2.));
    let own = attach(&mut b, id, id);
    attach(&mut b, id, id);
    b.ability_mut(&a).cast.first = false;
    s.buff = None;
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).number("cached_value"), Some(3.));
    assert!(!b.ability(&a).cast.first);
    assert_eq!(b.board(Some(&h)).number("damage"), Some(3.));
    s.buff = Some(own);
    for _ in 0..2 {
        assert!(b.run_actions(&list, None, BUFF, &mut s));
        assert_eq!(b.board(Some(&h)).number("dynamic"), Some(2.));
        assert_eq!(b.board(Some(&h)).number("damage"), Some(6.));
        assert!(b.ability(&a).cast.first);
    }
}
