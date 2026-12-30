use super::*;
use crate::engine::{Buff, BuffEvent, Spawn, SpawnResult};
use crate::stage::{AssetKind, GridPosition};

fn prefab_node(kind: AssetKind, key: &str, name: &str) -> Value {
    let rows: Vec<Value> =
        serde_json::from_str(LEVEL_INPUTS.asset_record(kind, key).unwrap()).unwrap();
    let raw = rows
        .iter()
        .flat_map(|r| r[2].as_array().unwrap())
        .find_map(|v| v[0].as_str().filter(|s| s.contains(name)))
        .unwrap();
    pick(&serde_json::from_str(raw).unwrap(), name)
        .unwrap()
        .clone()
}

#[test]
fn a4_peacok_rolls_once_and_returns_the_selected_action_result() {
    let raw = prefab_node(AssetKind::Skill, "skchr_peacok_2", "RandomAction");
    let list = checked_node(raw, "_probKey");
    let (mut base, owner, mut s) = w3_r3::deployed("char_159_peacok", 1, 3);
    // Leave only Success attached so the two real TriggerAbilityUseSelector calls differ.
    let failure = base.named_ability(owner, "Failure").unwrap();
    base.detach_ability(&failure);
    assert!(base.named_ability(owner, "Success").is_some());
    for prob in [0., 1.] {
        let mut b = base.clone();
        let mut expected = b.random_imp().clone();
        let hit = expected.dice(prob).hit;
        let h = b.boards.insert(Blackboard::default());
        b.write(Some(&h), "prob", V::Number(prob));
        assert_eq!(
            b.run_actions(&list, Some(&h), crate::engine::action::FROM_ABILITY, &mut s),
            hit
        );
        assert_eq!(b.random_imp().next(), expected.next());
    }
}

fn crab(skill: i32) -> (Battle, InstanceId, InstanceId, Snapshot) {
    use crate::stage::{GameData, Input, Member, PrefabData, Run, prefab::shipped::Shipped};
    let input = Input {
        squad: vec![Member {
            card: 0x8000_0003,
            character: "char_452_bstalk".into(),
            phase: 2,
            level: 1,
            favor: 0,
            potential: 0,
            skill,
            skill_level: 7,
            module: None,
        }],
        ..Input::default()
    };
    let data = GameData::open(Path::new("data")).unwrap();
    let mut prefabs = PrefabData::open(Path::new("prefab_data")).unwrap();
    // Isolate the nodes from the missing death-effect bundle.
    prefabs.action_effects =
        Some(Shipped::open().effects(&["token_bstalk_die_02", "common_heal_hit_01"]));
    let run = Run::load(&data, "main_01-01", &prefabs, &input).unwrap();
    let mut b = Battle::new(0);
    b.start_game(run.into());
    let how = Spawn {
        free: true,
        force: true,
        ..Default::default()
    };
    let card = b
        .find_card(crate::engine::PlayerSide::Default, input.squad[0].card)
        .unwrap();
    let SpawnResult::Succeeded(Some(owner)) =
        b.spawn_card(card, GridPosition { row: 4, col: 5 }, 2, how)
    else {
        panic!("host did not deploy");
    };
    let card = b.token_card(owner).unwrap();
    let SpawnResult::Succeeded(Some(token)) =
        b.spawn_card(card, GridPosition { row: 3, col: 4 }, 1, how)
    else {
        panic!("rally point did not deploy");
    };
    for _ in 0..45 {
        b.on_tick(|_, _| {});
    }
    assert!(b.is_rally(token));
    let mut s = b.snapshot();
    s.source = Some(owner);
    s.buff = Some(attach(&mut b, owner, owner));
    (b, owner, token, s)
}

#[test]
fn a4_bstalk_heal_token_rejects_reentry_from_the_modifier_not_the_event_target() {
    let list = node("bstalk_s_1", "HealToken", "_ignoreHealFree");
    let (mut b, owner, token, mut s) = crab(0);
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), "effect", V::String("common_heal_hit_01".into()));
    b.unit_mut(token).hp = Fp::from(1);
    s.target = Some(token);
    s.modifier = Modifier::heal(Fp::from(1), None, ObjectPtr::new(&b, token));
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert_eq!(b.unit(token).hp, Fp::from(1));
    s.modifier.target = Some(ObjectPtr::new(&b, owner));
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert_eq!(b.unit(token).hp, b.unit(token).max_hp());
}

#[test]
fn a4_bstalk_finish_buff_only_reaches_linked_tokens() {
    let key = "bstalk_s_2[finish]";
    let loaded = templates(&[key, "bstalk_s_2_token[finish]"], &Blackboard::default()).unwrap();
    let list = loaded[key].lists[&BuffEvent::BuffFinish].clone();
    let (mut base, owner, token, mut s) = crab(1);
    std::sync::Arc::make_mut(&mut base.running_game().run)
        .templates
        .extend(loaded);
    let grant = base
        .add_buff(
            token,
            Some(owner),
            Buff {
                key: "bstalk_s_2[def_up]".into(),
                lifetime: None,
                modifiers: vec![],
                flags: vec![],
            },
        )
        .unwrap()
        .unwrap();
    let h = base.boards.insert(Blackboard::default());
    for predefined in [false, true] {
        let mut b = base.clone();
        b.character_mut(token).predefined = predefined;
        assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
        assert_eq!(
            b.enabled_buffs(token, "bstalk_s_2[def_up]", By::Anyone)
                .next()
                == Some(grant),
            predefined
        );
    }
}

#[test]
fn a4_bstalk_selector_shuffles_only_orthogonal_neighbours_of_own_rally() {
    let (mut b, owner, token, _) = crab(1);
    let sel = b
        .unit(owner)
        .selectors
        .iter()
        .find(|r| b.selector(r).class.finds_tiles())
        .unwrap()
        .clone();
    let pick = |b: &mut Battle| {
        let mut tiles = [(3, 4), (2, 4), (2, 3), (3, 3), (3, 5)]
            .map(|(row, col)| GridPosition { row, col })
            .to_vec();
        b.selector(&sel)
            .class
            .clone()
            .post_filter_tiles(b, &sel, &mut tiles);
        tiles
    };
    let mut expected = [(2, 4), (3, 3), (3, 5)].map(|(row, col)| GridPosition { row, col });
    let mut rng = b.random_imp().clone();
    rng.shuffle(&mut expected, 3);
    assert_eq!(pick(&mut b), expected);
    assert_eq!(b.random_imp().next(), rng.next());
    b.character_mut(token).card_uid += 1;
    assert!(pick(&mut b).is_empty());
}

#[test]
fn a4_hdbell_knockback_uses_current_direction_and_optional_turn() {
    let mut raw = row(
        "char_hdbell_s1_knock_back",
        "KnockBackWithCharacterDirection",
    );
    let (mut base, source, _, mut s) = owner();
    let enemy = moving_enemy(&mut base);
    s.buff = Some(attach(&mut base, enemy, source));
    base.unit_mut(source).direction = 1;
    base.face_to(enemy, (1., 0.), true, false);
    let board = base.boards.insert(Blackboard::default());
    base.write(Some(&board), "force", V::Number(3.));
    for keep in [false, true] {
        raw["_dontChangeFaceByDirection"] = json!(keep);
        let list = checked_node(raw.clone(), "_dontChangeFaceByDirection");
        let mut b = base.clone();
        assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
        let (x, y) = b.enemy(enemy).forced.velocity;
        assert!(x > 0. && y == 0.);
        assert_eq!(b.unit(enemy).left, !keep);
        let mut b = base.clone();
        b.write(Some(&board), "force", V::Number(-10.));
        assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
        assert_eq!(b.enemy(enemy).forced.velocity, (0., 0.));
    }
}
