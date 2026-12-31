use super::*;
use crate::engine::{Buff, action::FROM_ABILITY};
use std::sync::Arc;

/// The operator at its second promotion with one of its skills, on a free tile.
fn placed(character: &str, skill: i32) -> (Battle, InstanceId) {
    use crate::stage::{GameData, Input, Member, Run};
    let data = GameData::open("data".as_ref()).unwrap();
    let input = Input {
        squad: vec![Member {
            card: 0x8000_0001,
            character: character.into(),
            phase: 2,
            level: 1,
            favor: 0,
            potential: 0,
            skill,
            skill_level: 7,
            skin: None,
            module: None,
        }],
        ..Default::default()
    };
    let run = Run::load(&data, "main_01-01", &LEVEL_INPUTS, &input).unwrap();
    let mut b = Battle::new(0);
    b.start_game(run.into());
    let id = place(&mut b, 0x8000_0001, 5);
    (b, id)
}
fn place(b: &mut Battle, card: u32, col: i32) -> InstanceId {
    use crate::engine::{PlayerSide, Spawn, SpawnResult};
    let c = b.find_card(PlayerSide::Default, card).unwrap();
    let spawn = Spawn {
        free: true,
        ..Default::default()
    };
    let at = crate::stage::GridPosition { row: 3, col };
    let SpawnResult::Succeeded(Some(id)) = b.spawn_card(c, at, 3, spawn) else {
        panic!("{col}")
    };
    (0..60).for_each(|_| b.on_tick(|_, _| {}));
    id
}

fn marked(b: &mut Battle, key: &str, own: Option<&crate::entity::AbilityRef>) -> Snapshot {
    let id = b.operators().next().unwrap().0;
    let data = Buff {
        key: key.into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    match own {
        Some(a) => drop(b.give_ability_buff(a, id, &Arc::new(data.into()))),
        None => drop(b.add_buff(id, Some(id), data)),
    }
    let mut s = b.snapshot();
    s.target = Some(id);
    s.buff = b.enabled_buffs(id, key, By::Anyone).next();
    assert!(s.buff.is_some());
    s
}

/// 3365AC4: the board of the buff or that of the main ability takes the range of the skill, and a skill without one a
/// zero.
#[test]
fn the_range_of_a_skill_goes_to_the_named_board() {
    let node = row("aglna2_s_3[mode]", "AssignCharacterSkillRangeToBlackboard");
    let mut plain = node.clone();
    plain["_assignTarget"] = json!("BLACKBOARD");
    let (own, plain) = (load(&[node.clone()]).unwrap(), load(&[plain]).unwrap());
    let (mut b, id) = placed("char_201_moeshd", 0);
    let mut s = marked(&mut b, "mark", None);
    let board = b.boards.insert(Blackboard::default());
    let key = "projectile_range";
    for (range, text) in [(Some("3-7"), Some("3-7")), (None, None)] {
        b.skill_mut(id).ranges.skill = range.map(Into::into);
        assert!(b.run_actions(&plain, Some(&board), BUFF, &mut s));
        assert_eq!(b.board(Some(&board)).text(key), text);
        assert_eq!(b.board(Some(&board)).number(key).is_some(), range.is_none());
    }
    b.skill_mut(id).ranges.skill = Some("2-2".into());
    let main = b.ability(&b.main_skill(id)).board.clone();
    assert!(b.run_actions(&own, Some(&board), BUFF, &mut s));
    assert_eq!(b.board(Some(&main)).text(key), Some("2-2"));
    assert_eq!(b.board(Some(&board)).text(key), None);
    // Without an attack component there is no ability to ask (3365DE0).
    let mut none = b.clone();
    Arc::make_mut(&mut none.unit_mut(id).combat).strike = None;
    assert!(!none.run_actions(&own, Some(&board), BUFF, &mut s));
    s.target = Some(moving_enemy(&mut b));
    let mut enemy = node.clone();
    enemy["_targetType"] = json!("TARGET");
    assert!(!b.run_actions(&load(&[enemy]).unwrap(), Some(&board), BUFF, &mut s));
    rejects(node, "_assignTarget", json!("BY_NAME"));
}

/// 319C37C: the range of the operator's table, not that of its skill.
#[test]
fn the_default_range_of_an_operator_goes_to_range_id() {
    let list = load(&[row(
        "aglna2_t_1[self]",
        "AssignDefaultRangeIdIntoBlackboard",
    )])
    .unwrap();
    let (mut b, id) = placed("char_201_moeshd", 0);
    let mut s = marked(&mut b, "mark", None);
    b.skill_mut(id).ranges.skill = Some("3-7".into());
    let board = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    // The range of char_201_moeshd in character_table.
    assert_eq!(b.board(Some(&board)).text("range_id"), Some("0-1"));
    let enemy = moving_enemy(&mut b);
    extra(&mut b, enemy, "mark");
    s.buff = b.enabled_buffs(enemy, "mark", By::Anyone).next();
    let empty = b.boards.insert(Blackboard::default());
    assert!(!b.run_actions(&list, Some(&empty), BUFF, &mut s));
    assert_eq!(b.board(Some(&empty)).text("range_id"), None);
}

/// 32EF908: the mode is stored whether it is one of the list or not, and only a buff may ask.
#[test]
fn a_mode_is_cached_before_it_is_compared() {
    let node = row("aglna2_tr", "CacheAndCheckUnitMode");
    let mut other = node.clone();
    other["_currentModes"] = json!([1, 5]);
    let (first, other) = (load(&[node]).unwrap(), load(&[other]).unwrap());
    let (mut b, id, mut s) = owner();
    assert_eq!(b.unit(id).mode_index(), 0);
    for (list, passed) in [(&first, true), (&other, false)] {
        let board = b.boards.insert(Blackboard::default());
        assert_eq!(b.run_actions(list, Some(&board), BUFF, &mut s), passed);
        assert_eq!(b.board(Some(&board)).int("mode_cache"), Some(0));
    }
    let board = b.boards.insert(Blackboard::default());
    b.run_actions(&first, Some(&board), FROM_ABILITY, &mut s);
    assert_eq!(b.board(Some(&board)).int("mode_cache"), None);
}

/// 32D36C0: the key alone counts, not its value.
#[test]
fn a_key_with_the_value_zero_is_contained() {
    let node = row("aglna2_s_2[chant_end]", "CheckBlackboardContainsKey");
    let list = load(&[node]).unwrap();
    let (mut b, _, mut s) = owner();
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    b.write(h, "height", V::Number(1.));
    assert!(!b.run_actions(&list, h, BUFF, &mut s));
    b.write(h, "height_offset", V::Number(0.));
    assert!(b.run_actions(&list, h, BUFF, &mut s));
}

/// 3265028: the main buff or the buff of the snapshot, never the other one.
#[test]
fn a_key_is_compared_with_the_chosen_buff_of_the_snapshot() {
    let main = row("mlyss_e_003_t[lv3][name-cache]", "FilterBuffKeyInSnapshot");
    let mut own = main.clone();
    own["_mainBuff"] = json!(false);
    let (main, own) = (load(&[main]).unwrap(), load(&[own]).unwrap());
    let (mut b, ..) = owner();
    let mut s = marked(&mut b, "mlyss_e_003[lv3][sp]", None);
    for (list, only_buff, only_main) in [(&main, false, true), (&own, true, false)] {
        s.main_buff = None;
        assert_eq!(b.run_actions(list, None, BUFF, &mut s), only_buff);
        let (buff, other) = (s.buff, marked(&mut b, "other", None).buff);
        (s.main_buff, s.buff) = (buff, other);
        assert_eq!(b.run_actions(list, None, BUFF, &mut s), only_main);
        (s.main_buff, s.buff) = (None, buff);
    }
}

/// 3357DD4: the range of the ability that gave the buff makes its boxes again, as a DminonS3Range does (2AA4564). A
/// buff without an ability has none.
#[test]
fn a_forced_update_makes_the_range_of_the_parent_ability_again() {
    let list = load(&[row("leizi2_s_2[range]", "ForceUpdateRange")]).unwrap();
    let (mut b, id) = placed("char_4246_dminon", 2);
    let range = |b: &Battle, a| {
        let selector = b.ability_selector(a)?;
        let range = b.selector(&selector).range.clone()?;
        format!("{:?}", b.grid_range(&range))
            .contains("Dminon")
            .then_some(range)
    };
    let mut parts = b.unit(id).parts.iter();
    let (own, range) = parts
        .find_map(|a| Some((a.clone(), range(&b, a)?)))
        .unwrap();
    let before = b.grid_range(&range).shapes.clone();
    let other = crate::engine::Shape::Circle {
        center: (9., 9.),
        radius: 1.,
    };
    b.range_mut(&range).shapes = vec![other];
    let mut alone = marked(&mut b, "alone", None);
    assert!(!b.run_actions(&list, None, BUFF, &mut alone));
    assert_eq!(b.grid_range(&range).shapes, [other]);
    let mut given = marked(&mut b, "given", Some(&own));
    assert!(b.run_actions(&list, None, BUFF, &mut given));
    assert_eq!(b.grid_range(&range).shapes, before);
}

/// 33530C0: the token of siege2 dies with another clip once her third skill ends. Its own clips are checked at load.
#[test]
fn a_buff_for_a_token_changes_the_animation_of_the_token() {
    let (mut b, siege) = placed("char_1019_siege2", 2);
    let linked = b.character_data(siege).linked;
    let token = place(&mut b, linked, 3);
    let dies = |b: &Battle, id| {
        let mut pairs = b.unit(id).animation_pairs.values().flatten();
        pairs
            .find(|pair| pair[0] == "Die")
            .map(|pair| pair[1].clone())
    };
    extra(&mut b, siege, "siege2_s_3[kill_token]");
    assert_ne!(dies(&b, token).as_deref(), Some("Die_2"));
    b.skill_end(siege);
    assert_eq!(dies(&b, token).as_deref(), Some("Die_2"));
    assert_ne!(dies(&b, siege).as_deref(), Some("Die_2"));
}

/// Of a unit that loading does not know, the clips cannot be checked.
#[test]
fn an_animation_of_another_unit_is_refused() {
    let node = row("siege2_s_3[die]", "ModifyAnimatorHookerReplacePair");
    rejects(node, "_target", json!("SOURCE"));
}
