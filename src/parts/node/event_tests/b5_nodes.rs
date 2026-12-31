use super::*;

#[test]
fn ability_values_come_as_whole_numbers_reals_or_text() {
    let real = row("xbtrkg[assign_pos]", "AssignAbilityBlackboard");
    assert_eq!(real["_abilityName"], "AOEAttack");
    let list = checked_node(real.clone(), "_blackboardKey");
    let with = |changes: Value| {
        let mut raw = real.clone();
        for (key, value) in changes.as_object().unwrap() {
            raw[key] = value.clone();
        }
        load(json!([raw])).unwrap()
    };
    let (mut b, id, _, mut s) = owner();
    let a = b.unit(id).modes[0].attack.clone().unwrap();
    let from = b.ability(&a).board.clone();
    b.write(Some(&from), "row", V::Number(2.75));
    let to = b.boards.insert(Blackboard::default());
    assert!(!b.run_actions(&list, Some(&to), BUFF, &mut s));
    assert!(!b.board(Some(&to)).has("row"));
    std::sync::Arc::make_mut(&mut b.ability_mut(&a).meta).name = "AOEAttack".into();
    assert!(b.run_actions(&list, Some(&to), BUFF, &mut s));
    assert_eq!(b.board(Some(&to)).number("row"), Some(2.));
    let float = with(json!({"_floatValue": true}));
    assert!(b.run_actions(&float, Some(&to), BUFF, &mut s));
    assert_eq!(b.board(Some(&to)).number("row"), Some(2.75));
    // A key that the ability does not have still overwrites the old value.
    let absent = with(json!({"_blackboardKey": "none"}));
    assert!(b.run_actions(&absent, Some(&to), BUFF, &mut s));
    assert_eq!(b.board(Some(&to)).number("row"), Some(0.));
    let text = with(json!({
        "_blackboardKey": "none", "stringValue": true, "_defaultValue": "x-4",
    }));
    assert!(b.run_actions(&text, Some(&to), BUFF, &mut s));
    assert_eq!(b.board(Some(&to)).text("row"), Some("x-4"));
    let unnamed = with(json!({"_targetBlackboardKey": ""}));
    assert!(!b.run_actions(&unnamed, Some(&to), BUFF, &mut s));
}

#[test]
fn the_skill_of_a_character_needs_no_ability_name() {
    let mut raw = row("xbtrkg[assign_pos]", "AssignAbilityBlackboard");
    raw["_useSkillAbility"] = json!(true);
    raw["_targetType"] = json!("TARGET");
    let list = load(json!([raw])).unwrap();
    let (mut b, id, mut s) = super::values::with_skill();
    let from = b.ability(&b.main_skill(id)).board.clone();
    b.write(Some(&from), "row", V::Number(4.));
    let to = b.boards.insert(Blackboard::default());
    s.target = Some(id);
    assert!(b.run_actions(&list, Some(&to), BUFF, &mut s));
    assert_eq!(b.board(Some(&to)).number("row"), Some(4.));
    b.character_mut(id).skill = None;
    assert!(!b.run_actions(&list, Some(&to), BUFF, &mut s));
}

#[test]
fn tocka_keeps_where_its_target_stands() {
    let list = node(
        "tocka_s3[trigger]",
        "AssignMapPositionToBlackboard",
        "_XKey",
    );
    let (mut b, _, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    b.set_position(enemy, (3.25, 1.5));
    let to = b.boards.insert(Blackboard::default());
    s.target = Some(enemy);
    assert!(b.run_actions(&list, Some(&to), BUFF, &mut s));
    assert_eq!(b.board(Some(&to)).number("new_x"), Some(3.25));
    assert_eq!(b.board(Some(&to)).number("new_y"), Some(1.5));
    s.target = None;
    assert!(!b.run_actions(&list, Some(&to), BUFF, &mut s));
}

#[test]
fn the_nightmare_slider_needs_a_unit() {
    let list = node("nightmare", "NightmareShowBuff", "_targetType");
    let (mut b, _, _, mut s) = owner();
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    s.buff = None;
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn sfsui_asks_how_long_the_battle_has_been_played() {
    let list = node("enemy_sfsui_time_check", "CheckGamePlayedTime", "_condType");
    let (mut b, _, _, mut s) = owner();
    let played = b.fixed_play_time().as_float();
    assert!(played > 1.);
    for (limit, expected) in [(played - 0.5, true), (played + 0.5, false)] {
        let h = b.boards.insert(Blackboard::default());
        b.write(Some(&h), "duration", V::Number(limit));
        assert_eq!(b.run_actions(&list, Some(&h), BUFF, &mut s), expected);
    }
}

#[test]
fn wdslm_counts_the_living_enemies_of_one_key() {
    let mut raw = row("enemy_wdslm[p1SummonTrigger]", "CheckSpecificEnemyCount");
    let absent = load(json!([raw])).unwrap();
    let (mut b, _, _, mut s) = owner();
    let first = moving_enemy(&mut b);
    let same = super::b6_nodes::another(&mut b, first);
    assert!(!b.run_actions(&absent, None, BUFF, &mut s));
    raw["_enemyId"] = json!(b.unit_key(same));
    let list = load(json!([raw])).unwrap();
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    // With a key only the blackboard says how many, and a missing entry is none.
    raw["_limitAmount"] = json!(100);
    assert!(!b.run_actions(&load(json!([raw])).unwrap(), None, BUFF, &mut s));
    raw["_limitAmountKey"] = json!("count");
    let list = load(json!([raw])).unwrap();
    let h = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    b.write(Some(&h), "count", V::Number(100.));
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
    s.buff = None;
    b.write(Some(&h), "count", V::Number(0.));
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
}

#[test]
fn a_devoured_ball_heals_the_giant_boss_wherever_it_is() {
    let boss_like = Log::load(|log| LEVEL_INPUTS.enemy(log, "enemy_1553_lrdead").cloned()).unwrap();
    let list = node(
        "trap_sfsuiball_devour",
        "HealCurrentGiantBossViaMaxHpRatio",
        "_canGeneralShield",
    );
    for giant in [true, false] {
        let (mut b, ..) = edited_neighbours(|run| {
            if giant {
                for enemy in &mut run.enemies {
                    enemy.class = boss_like.class.clone();
                }
            }
        });
        let boss = b.enemies().map(|(id, _)| id).find(|&id| b.alive(id));
        let boss = boss.unwrap();
        b.unit_mut(boss).hp = b.unit(boss).max_hp() / Fp::from(2);
        let h = b.boards.insert(Blackboard::default());
        b.write(Some(&h), "hp_ratio", V::Number(0.25));
        let before = b.unit(boss).hp;
        let mut s = b.snapshot();
        assert_eq!(b.run_actions(&list, Some(&h), BUFF, &mut s), giant);
        let healed = (b.unit(boss).hp - before).as_float() / b.unit(boss).max_hp().as_float();
        let expected = if giant { 0.25 } else { 0. };
        assert!((healed - expected).abs() < 0.001, "{healed}");
    }
}

#[test]
fn a_source_must_be_beyond_every_row_of_the_enemy() {
    let real = row("enemy_sfsui_bristleback", "IfSourceFromEnemyDirection");
    assert_eq!(real["_direction"], "UP");
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.modifier = Modifier::heal(
        Fp::from(1),
        Some(ObjectPtr::new(&b, id)),
        ObjectPtr::new(&b, enemy),
    );
    let at = b.grid(id);
    let place = |b: &mut Battle, row, col| {
        let to = crate::stage::GridPosition { row, col };
        b.enemy_mut(enemy).registered = Some(to);
    };
    let ask = |b: &mut Battle, s: &mut Snapshot, direction: &str| {
        let mut raw = real.clone();
        raw["_direction"] = json!(direction);
        let h = b.boards.insert(Blackboard::default());
        b.run_actions(&load(json!([raw])).unwrap(), Some(&h), BUFF, s)
    };
    let all =
        |b: &mut Battle, s: &mut Snapshot| ["UP", "RIGHT", "DOWN", "LEFT"].map(|d| ask(b, s, d));
    place(&mut b, at.row - 1, at.col);
    assert_eq!(all(&mut b, &mut s), [true, false, false, false]);
    place(&mut b, at.row, at.col - 1);
    assert_eq!(all(&mut b, &mut s), [false, true, false, false]);
    // One more tile of its body in the row of the source, and beyond its column.
    place(&mut b, at.row - 1, at.col - 1);
    assert_eq!(all(&mut b, &mut s), [true, true, false, false]);
    let more = crate::stage::GridPosition {
        row: at.row,
        col: at.col + 1,
    };
    b.enemy_mut(enemy).sub_tiles.push(more);
    assert_eq!(all(&mut b, &mut s), [false, true, false, true]);
    s.modifier = Modifier::heal(Fp::from(1), None, ObjectPtr::new(&b, enemy));
    assert!(!ask(&mut b, &mut s, "RIGHT"));
}

#[test]
fn a_character_counts_only_in_the_direction_and_with_a_wanted_profession() {
    let real = row(
        "enemy_sfsui_skill3_inattack",
        "HasCharacterInCertainDirection",
    );
    // One operator on (3, 5) and one above it on (4, 5).
    let (mut b, _, _, mut s) = owner();
    let ask = |b: &mut Battle, s: &mut Snapshot, changes: Value| {
        let mut raw = real.clone();
        raw["_direction"] = json!("UP");
        for (key, value) in changes.as_object().unwrap() {
            raw[key] = value.clone();
        }
        b.run_actions(&load(json!([raw])).unwrap(), None, BUFF, s)
    };
    assert!(ask(&mut b, &mut s, json!({})));
    for direction in ["DOWN", "LEFT", "RIGHT"] {
        assert!(!ask(&mut b, &mut s, json!({ "_direction": direction })));
    }
    let own = json!({"_direction": "DOWN", "_includeSelfPos": true});
    assert!(ask(&mut b, &mut s, own));
    assert!(!ask(&mut b, &mut s, json!({"_filterProfession": "NONE"})));
    assert!(!ask(&mut b, &mut s, json!({"_filterProfession": "TRAP"})));
    // An enemy below them is of the other side.
    let enemy = moving_enemy(&mut b);
    b.set_position(enemy, (5., 2.));
    s.buff = Some(attach(&mut b, enemy, enemy));
    assert!(!ask(&mut b, &mut s, json!({})));
    assert!(ask(&mut b, &mut s, json!({"_checkSameSide": false})));
}

#[test]
fn dupilr_turns_to_the_direction_with_the_most_targets() {
    let list = node(
        "trap_dupilr_t[auto_collapse]",
        "FaceToDirectionViaMoreTargets",
        "_rangeId",
    );
    let (mut b, id, other, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    let h = b.boards.insert(Blackboard::default());
    // The shipped mask wants a build condition, so the targets are operators and it belongs to an enemy.
    let at = b.grid(other);
    b.set_position(enemy, (at.col as f32 - 1., at.row as f32));
    s.buff = Some(attach(&mut b, enemy, enemy));
    b.unit_mut(enemy).direction = 3;
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert_eq!(b.unit(enemy).direction, 1);
    // Nobody in reach leaves it as it is.
    b.set_position(enemy, (0., 0.));
    b.unit_mut(enemy).direction = 3;
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert_eq!(b.unit(enemy).direction, 3);
    // An enemy has no build condition.
    s.buff = Some(attach(&mut b, id, id));
    b.set_position(enemy, (b.grid(id).col as f32 - 1., b.grid(id).row as f32));
    b.unit_mut(id).direction = 1;
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert_eq!(b.unit(id).direction, 1);
}

#[test]
fn mandra_keeps_the_cooldown_of_an_ability() {
    let list = node(
        "enemy_mandra_restore_cd",
        "RecordAbilityRemainingTime",
        "_abilityName",
    );
    let (mut b, id, _, mut s) = owner();
    let h = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert!(!b.board(Some(&h)).has("PetrifiedRay_CD"));
    let a = b.unit(id).modes[0].attack.clone().unwrap();
    std::sync::Arc::make_mut(&mut b.ability_mut(&a).meta).name = "PetrifiedRay".into();
    b.ability_mut(&a).cooldown.remaining = Fp::from_float(2.5);
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).number("PetrifiedRay_CD"), Some(2.5));
    s.buff = None;
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
}

#[test]
fn a_route_end_gets_and_loses_the_effect_of_pope() {
    let list = |key| node(key, "ManageTileEffectAssociateWithTargetRoute", "_source");
    let (give, take) = (
        list("pope_m0_a[end_tile_effect]"),
        list("pope_effect_control"),
    );
    let (mut b, _, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    let route = b.cursor(b.main_cursor(enemy)).route.clone();
    let end = b.stage().routes.get(&route).data.end;
    let shown = |b: &Battle| b.has_tile_effect(end, "tile_end_special");
    // The owner of the buff is an operator.
    assert!(!b.run_actions(&give, None, BUFF, &mut s));
    assert!(!shown(&b));
    s.buff = Some(attach(&mut b, enemy, enemy));
    for _ in 0..2 {
        assert!(b.run_actions(&give, None, BUFF, &mut s));
        assert!(shown(&b));
    }
    // Both of them go at once.
    assert!(b.run_actions(&take, None, BUFF, &mut s));
    assert!(!shown(&b));
}
