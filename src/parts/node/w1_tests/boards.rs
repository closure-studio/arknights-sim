use super::*;

#[test]
fn tower_missing_buff_and_missing_entry_choose_different_branches() {
    let (mut b, id, mut s) = owner();
    let dest = buff_board(&b, &s);
    let run = b.boards.insert(Blackboard::default());
    let h = Some(&run);
    let mut branch = row("ubtower_turn", "IfConditions");
    // Stop before BlackboardModInRange, which isn't registered.
    branch["_failNodes"].as_array_mut().unwrap().truncate(1);
    let list = load(std::slice::from_ref(&branch)).unwrap();
    b.write(h, "start_dir", V::Number(1.75));
    assert!(b.run_actions(&list, h, BUFF, &mut s));
    assert_eq!(b.board(h).number("temp_dir"), Some(2.));
    assert!(!b.board(Some(&dest)).has("end_dir"));
    let cache = extra(&mut b, id, "ubtower_turn_direction_cache");
    b.remove_board_key(&run, "temp_dir");
    assert!(b.run_actions(&list, h, BUFF, &mut s));
    assert!(!b.board(h).has("temp_dir"));
    assert_eq!(b.board(Some(&dest)).int("end_dir"), Some(0));
    b.write(Some(&cache), "TARGET_DIRECTION", V::String("UP".into()));
    assert!(b.run_actions(&list, h, BUFF, &mut s));
    assert_eq!(b.board(Some(&dest)).text("end_dir"), Some("UP"));
    assert!(!b.board(h).has("end_dir"));
    rejects(
        branch["_conditionsNode"][0].clone(),
        "_targetType",
        json!("ABSENT"),
    );
    rejects(branch, "_isAnd", json!("yes"));
}

#[test]
fn conditions_short_circuit_writes_and_return_the_branch_result() {
    let (mut b, id, mut s) = owner();
    let board = buff_board(&b, &s);
    let h = Some(&board);
    let mut branch = row("ubtower_range_effect", "IfConditions");
    let original = load(std::slice::from_ref(&branch)).unwrap();
    assert!(b.run_actions(&original, h, BUFF, &mut s));
    assert_eq!(b.board(h).int("new_warning_state"), Some(1));
    let checker = extra(&mut b, id, "ubtower_turn_checker");
    b.write(Some(&checker), "warning_target_count", V::Number(1.));
    assert!(b.run_actions(&original, h, BUFF, &mut s));
    assert_eq!(b.board(h).int("new_warning_state"), Some(2));
    let assign = row("enemy_dqwlpl_on_eat", "AssignValueToBB");
    branch["_conditionsNode"]
        .as_array_mut()
        .unwrap()
        .push(assign.clone());
    for and in [false, true] {
        branch["_isAnd"] = json!(and);
        let list = load(std::slice::from_ref(&branch)).unwrap();
        assert!(b.run_actions(&list, h, BUFF, &mut s));
        assert_eq!(b.board(h).int("one"), and.then_some(1));
    }
    branch["_succeedNodes"] = json!([row(
        "enemy_durcar_silence",
        "FilterByExecuteBlackboardValue"
    )]);
    assert!(!b.run_actions(&load(&[branch]).unwrap(), h, BUFF, &mut s));
    rejects(assign, "_keySource", json!("UNKNOWN"));
}

fn volley_field() -> (Battle, InstanceId, InstanceId, Snapshot, Value) {
    use crate::stage::prefab::shipped::Shipped;
    let key = "projectile_arrow";
    let (b, id, other) = edited_neighbours(|run| {
        run.shots
            .insert(key.into(), Shipped::open().projectile(key).unwrap());
    });
    let mut s = b.snapshot();
    s.source = Some(id);
    s.ability = b.unit(id).modes[b.unit(id).mode].attack.clone();
    let mut raw = row("oxi_s_3_wave", "EmitDirectionalMapEdgeProjectileVolley");
    raw["_projectileKey"] = json!(key);
    raw["_ownerType"] = json!("SOURCE");
    (b, id, other, s, raw)
}
fn lanes(b: &Battle) -> Vec<InstanceId> {
    b.shots()
        .into_iter()
        .filter_map(|p| p.lock(b))
        .filter(|&p| &*b.shot(p).data.key == "projectile_arrow" && !b.shot(p).stopped)
        .collect()
}

/// The width shifts away from a gap and each lane ends at its own first invalid tile.
#[test]
fn a_volley_shifts_the_window_but_does_not_cross_a_gap() {
    use crate::engine::action::FROM_ABILITY;
    use crate::entity::PartRef;
    use crate::parts::projectile::movement::Motion;
    use crate::stage::GridPosition;
    let (mut b, id, _, mut s, mut raw) = volley_field();
    b.set_direction(id, 1);
    let root = b.root_tile(id).unwrap();
    let at = |dy, dx| GridPosition {
        row: root.row + dy,
        col: root.col + dx,
    };
    b.tile_mut(at(-1, 0)).key = "tile_empty".into();
    b.tile_mut(at(0, 2)).key = "tile_acempty".into();
    b.tile_mut(at(1, -1)).key = "tile_empty".into();
    b.tile_mut(at(1, 1)).key = "tile_empty".into();
    raw["_emitSingleTileLane"] = json!(false);
    let list = load(&[raw]).unwrap();
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    for width in [-1., 33.] {
        b.write(h, "wave_half_width", V::Number(width));
        assert!(!b.run_actions(&list, h, FROM_ABILITY, &mut s));
    }
    b.write(h, "wave_half_width", V::Number(1.));
    b.write(h, "wave_max_back_distance", V::Number(0.5));
    b.write(h, "wave_exit_distance", V::Number(0.25));
    assert!(b.run_actions(&list, h, FROM_ABILITY, &mut s));
    let shots = lanes(&b);
    assert_eq!(shots.len(), 2);
    let motion = |projectile| {
        b.shot_part::<Motion>(PartRef {
            projectile,
            index: b.shot(projectile).movement.unwrap(),
        })
    };
    let (x, y) = root.center();
    let z = -b.game().unwrap().run.graphic_highland;
    assert_eq!(motion(shots[0]).origin, [x - 0.5, y, z]);
    assert_eq!(motion(shots[0]).target, [x + 1.25, y, z]);
    assert_eq!(motion(shots[1]).origin, [x - 0.5, y + 2., z]);
}

/// 3283434 allocates once per execution, before launching any lane. Use the actual heatwave
/// per-target branch on a loadable projectile, without its unsupported outer range search.
#[test]
fn a_volley_marks_each_target_once_across_lanes_but_not_across_volleys() {
    use crate::engine::action::{FROM_ABILITY, FROM_PROJECTILE};
    use crate::entity::ProjectileEvent;
    let (mut b, id, other, mut s, mut raw) = volley_field();
    let volley = load(&[raw.clone()]).unwrap();
    raw["_createSharedActionBlackboard"] = json!(false);
    let separate = load(&[raw]).unwrap();
    let file = Path::new("prefab_data/projectile/projectile_chr_oxi_s_3_heatwave_logic.json");
    let raw = Log::load(|log| log.json(file)).unwrap();
    let actions: Value = serde_json::from_str(raw[7][2][5][0].as_str().unwrap()).unwrap();
    let then = &actions[1]["_perTargetActions"][0]["_succeedNodes"];
    let mark = load(&[then[2].clone()]).unwrap();
    let check = load(&[then[0]["_conditionNode"].clone()]).unwrap();
    let branch = load(&[then[0].clone(), then[2].clone()]).unwrap();
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    for (name, value) in [
        ("wave_half_width", 1.),
        ("heatwave_atk_scale", 2.),
        ("same_wave_repeat_damage_scale", 0.25),
    ] {
        b.write(h, name, V::Number(value));
    }
    let uid = b.instance_uid(other).to_string();
    s.target = Some(other);
    for round in 0..2 {
        assert!(b.run_actions(&volley, h, FROM_ABILITY, &mut s));
        let shots = lanes(&b);
        assert_eq!(shots.len(), 3, "round {round}");
        for (i, p) in shots.into_iter().enumerate() {
            let own = b.shot(p).payload.board.clone();
            b.register_actions(p, ProjectileEvent::HitObject, &branch, false, false);
            let target = if i == 2 { id } else { other };
            assert!(b.hit_with(p, target, true));
            let expected = if i == 1 { 0.5 } else { 2. };
            assert_eq!(
                b.board(Some(&own)).number("heatwave_resolved_atk_scale"),
                Some(expected)
            );
            assert!(!b.board(Some(&own)).has(&uid));
            b.stop_shot(p);
        }
        assert!(!b.board(h).has(&uid));
        b.on_tick(|_, _| {});
    }
    assert!(b.run_actions(&separate, h, FROM_ABILITY, &mut s));
    s.projectile = Some(lanes(&b)[0]);
    assert!(!b.run_actions(&mark, h, FROM_PROJECTILE, &mut s));
    b.write(h, &uid, V::Number(1.));
    assert!(!b.run_actions(&check, h, FROM_PROJECTILE, &mut s));
}

#[test]
fn heatwave_requires_the_selected_board_and_rejects_unknown_sources() {
    let (mut b, id, mut s) = owner();
    let uid = b.instance_uid(id).to_string();
    for suffix in ["", "_logic"] {
        let file = Path::new("prefab_data/projectile")
            .join(format!("projectile_chr_oxi_s_3_heatwave{suffix}.json"));
        let raw = Log::load(|log| log.json(&file)).unwrap();
        let actions: Value = serde_json::from_str(raw[7][2][5][0].as_str().unwrap()).unwrap();
        // The enclosing ForEachTargetInRange is itself unregistered.
        let then = &actions[1]["_perTargetActions"][0]["_succeedNodes"];
        let mut mark = then[2].clone();
        assert_eq!(mark["_blackboardSource"], "PROJECTILE_SHARED");
        let mut check = then[0]["_conditionNode"].clone();
        let board = b.boards.insert(Blackboard::default());
        let h = Some(&board);
        for action in [&mark, &check] {
            let list = load_from(&file, std::slice::from_ref(action)).unwrap();
            assert!(!b.run_actions(&list, h, BUFF, &mut s));
            rejects(action.clone(), "_blackboardSource", json!("UNKNOWN"));
        }
        assert!(!b.board(h).has(&uid));
        let err = load_from(&file, &[actions[1].clone()])
            .unwrap_err()
            .to_string();
        assert!(
            err.contains(file.to_str().unwrap()) && err.contains("_forceUseProjectileCachedAtk"),
            "{err}"
        );
        mark["_blackboardSource"] = json!("CURRENT");
        check["_blackboardSource"] = json!("CURRENT");
        let list = load_from(&file, &[then[0]["_failNodes"][0].clone(), mark, check]).unwrap();
        assert!(b.run_actions(&list, h, crate::engine::action::FROM_PROJECTILE, &mut s));
        assert_eq!(b.board(h).int(&uid), Some(1));
        assert_eq!(b.board(h).number("heatwave_resolved_atk_scale"), Some(1.));
    }
}

#[test]
fn execution_board_filters_observe_changes_without_a_target() {
    let (mut b, _, _) = owner();
    let mut s = b.snapshot();
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    let zero = row("enemy_xi_s2[shield_last]", "IsBlackboardZero");
    let gate = row("enemy_cbrokt_s", "FilterByExecuteBlackboardValue");
    let list = load(&[zero.clone(), gate.clone()]).unwrap();
    b.write(h, "max_fly_count", V::Number(1.));
    b.write(h, "fly_count", V::Number(0.8));
    assert!(!b.run_actions(&list, h, BUFF, &mut s));
    b.write(h, "fly_count", V::Number(1.));
    assert!(b.run_actions(&list, h, BUFF, &mut s));
    b.write(h, "dynamic", V::Number(1e-6));
    assert!(b.run_actions(&list, h, BUFF, &mut s));
    b.write(h, "dynamic", V::Number(0.01));
    assert!(!b.run_actions(&list, h, BUFF, &mut s));
    rejects(zero, "_var", json!(1));
    rejects(gate, "_condType", json!("NE"));
}

#[test]
fn ability_addition_reads_its_delta_and_cap_from_the_destination() {
    let mut add = row("enemy_xdagt_s[summon_cnt]", "AddAbilityBlackboard");
    let (mut b, id, mut s) = owner();
    let a = b.named_ability(id, "Attack").unwrap();
    s.ability = Some(a.clone());
    let event = buff_board(&b, &s);
    b.write(Some(&event), "ability_name", V::String("Attack".into()));
    b.write(Some(&event), "add_cnt", V::Number(12.));
    let own = b.ability(&a).board.clone();
    b.write(Some(&own), "max_cnt", V::Number(3.));
    let absent = load(&[add.clone()]).unwrap();
    assert!(!b.run_actions(&absent, Some(&event), BUFF, &mut s));
    assert_eq!(b.board(Some(&own)).number("summon_cnt"), None);
    add["_abilityName"] = json!("Attack");
    let plus = load(&[add.clone()]).unwrap();
    assert!(b.run_actions(&plus, Some(&event), BUFF, &mut s));
    assert_eq!(b.board(Some(&own)).number("summon_cnt"), Some(1.));
    b.write(Some(&own), "add_cnt", V::Number(2.5));
    assert!(b.run_actions(&plus, Some(&event), BUFF, &mut s));
    assert_eq!(b.board(Some(&own)).number("summon_cnt"), Some(3.));
    add["_isMinus"] = json!(true);
    b.write(Some(&own), "max_cnt", V::Number(0.75));
    let minus = load(&[add.clone()]).unwrap();
    assert!(b.run_actions(&minus, Some(&event), BUFF, &mut s));
    assert_eq!(b.board(Some(&own)).number("summon_cnt"), Some(0.75));
    // 32FBE5C: the ability still has add_cnt = 2.5, but the event no longer does.
    b.remove_board_key(&event, "add_cnt");
    add["_fromOwnerBlackBoard"] = json!(true);
    add["_isMinus"] = json!(false);
    b.write(Some(&own), "max_cnt", V::Number(4.));
    let from_event = load(&[add.clone()]).unwrap();
    assert!(b.run_actions(&from_event, Some(&event), BUFF, &mut s));
    assert_eq!(b.board(Some(&own)).number("summon_cnt"), Some(1.75));
    rejects(add, "_abilityOwnerType", json!("ABILITY_OWNER"));
}

#[test]
fn ability_addition_refreshes_the_selector_only_when_requested() {
    let (mut b, id, mut s) = owner();
    let a = b.named_ability(id, "Attack").unwrap();
    let selector = b.mode_selector(id).unwrap();
    b.ability_mut(&a).selector = Some(selector.clone());
    let own = b.ability(&a).board.clone();
    b.write(Some(&own), "max_target", V::Number(1.));
    let mut add = row("legion_splash_s2[danger_trig]", "AddAbilityBlackboard");
    add["_abilityName"] = json!("Attack");
    for (refresh, count, limit) in [(false, 2, 1), (true, 3, 3)] {
        add["_isUpdateSelector"] = json!(refresh);
        let actions = load(&[add.clone()]).unwrap();
        assert!(b.run_actions(&actions, None, BUFF, &mut s));
        assert_eq!(b.board(Some(&own)).int("max_target"), Some(count));
        assert_eq!(b.selector(&selector).given.most, limit);
    }
}

#[test]
fn local_and_other_buff_additions_have_different_missing_caps() {
    let (mut b, id, mut s) = owner();
    let board = buff_board(&b, &s);
    let h = Some(&board);
    let other = extra(&mut b, id, "enemy_shpkg_shield_checker");
    let dest = Some(&other);
    let local = row("gvial2_004[steal]", "BlackboardAdd");
    let remote = row("enemy_shpkg_shield", "AddBuffBlackboard");
    let list = load(&[local.clone(), remote.clone()]).unwrap();
    b.write(h, "stolen_atk", V::Number(2.5));
    b.write(h, "atk_delta", V::Number(0.75));
    b.write(h, "max_atk", V::Number(3.));
    b.write(dest, "curr_value", V::Number(4.));
    b.write(dest, "stmbot_count", V::Number(2.));
    b.write(dest, "max_value", V::Number(5.));
    assert!(b.run_actions(&list, h, BUFF, &mut s));
    assert_eq!(b.board(h).number("stolen_atk"), Some(3.));
    assert_eq!(b.board(dest).number("curr_value"), Some(5.));
    b.remove_board_key(&board, "max_atk");
    b.remove_board_key(&other, "max_value");
    assert!(b.run_actions(&list, h, BUFF, &mut s));
    assert_eq!(b.board(h).number("stolen_atk"), Some(3.75));
    assert_eq!(b.board(dest).number("curr_value"), Some(0.));
    rejects(local, "_addition", json!(0.5));
    rejects(remote, "_isMinus", json!("bad"));
}

#[test]
fn bridge_direction_uses_the_named_buff_and_exact_case() {
    let (mut b, id, mut s) = owner();
    let board = buff_board(&b, &s);
    let h = Some(&board);
    b.write(h, "direction", V::String("UP".into()));
    let raw = row("prtrop_s[finish_bridge]", "IsBlackboardEqualWithString");
    let list = load(std::slice::from_ref(&raw)).unwrap();
    assert!(!b.run_actions(&list, h, BUFF, &mut s));
    let storage = extra(&mut b, id, "prtrop_s[tile_storage]");
    for (v, expected) in [("UP", true), ("up", false)] {
        b.write(Some(&storage), "direction", V::String(v.into()));
        assert_eq!(b.run_actions(&list, h, BUFF, &mut s), expected);
    }
    rejects(raw, "_compareValue", json!(42));
}

#[test]
fn strong_cost_checks_the_absolute_price_without_charging() {
    let (mut b, _, mut s) = owner();
    let board = buff_board(&b, &s);
    let h = Some(&board);
    let cost = row("strong_tr", "CheckCost");
    let list = load(std::slice::from_ref(&cost)).unwrap();
    b.write(h, "cost", V::Number(-3.));
    for amount in [3, 2] {
        b.set_side_cost(crate::engine::PlayerSide::Default, amount);
        assert_eq!(b.run_actions(&list, h, BUFF, &mut s), amount == 3);
        assert_eq!(b.game().unwrap().cost(), amount);
    }
    rejects(cost, "_compareType", json!("NE"));
}

#[test]
fn blackboard_float_equality_requires_present_numeric_key_within_epsilon() {
    let (mut b, _, mut s) = owner();
    let board = buff_board(&b, &s);
    let h = Some(&board);
    let mut raw = row("nasti_s3[tile_buff]", "IsBlackboardEqualWithFloat");
    let key = raw["_var"].as_str().unwrap().to_owned();
    let target = raw["_compareValue"].as_f64().unwrap() as f32;
    let list = load(std::slice::from_ref(&raw)).unwrap();
    assert!(!b.run_actions(&list, h, BUFF, &mut s));
    b.write(h, &key, V::String(format!("{target}")));
    assert!(!b.run_actions(&list, h, BUFF, &mut s));
    b.write(h, &key, V::Number(target + 2e-5));
    assert!(!b.run_actions(&list, h, BUFF, &mut s));
    b.write(h, &key, V::Number(target + 5e-6));
    assert!(b.run_actions(&list, h, BUFF, &mut s));
    // Missing key fails even when comparing against 0.
    let mut zero = raw.clone();
    zero["_compareValue"] = json!(0.0);
    let zero_list = load(&[zero]).unwrap();
    let empty_board = b.boards.insert(Blackboard::default());
    assert!(!b.run_actions(&zero_list, Some(&empty_board), BUFF, &mut s));
    // Empty _var fails even when key "" exists.
    raw["_var"] = json!("");
    raw["_compareValue"] = json!(0.0);
    let empty_var = load(&[raw.clone()]).unwrap();
    b.write(Some(&empty_board), "", V::Number(0.0));
    assert!(!b.run_actions(&empty_var, Some(&empty_board), BUFF, &mut s));
    rejects(raw, "_compareValue", json!("bad"));
}

#[test]
fn character_skill_sp_cost_writes_cost_and_tolerates_missing_skill() {
    use crate::stage::{GameData, GridPosition, Input, Member, Operation, Run};
    let data = GameData::open(Path::new("data")).unwrap();
    let input = Input {
        squad: vec![Member {
            card: 1,
            character: "char_201_moeshd".into(),
            phase: 1,
            level: 30,
            favor: 0,
            potential: 0,
            skill: 0,
            skill_level: 1,
            skin: None,
            module: None,
        }],
        operations: vec![Operation {
            stamp: (330f32 / 30.).to_bits(),
            op: 0,
            card: 1,
            tile: GridPosition { row: 3, col: 5 },
            direction: 3,
        }],
    };
    let run = Run::load(&data, "main_01-01", &LEVEL_INPUTS, &input).unwrap();
    let mut b = Battle::new(0);
    b.start_game(run.into());
    while b.fixed_frame_cnt() < 340 {
        b.on_tick(|_, _| {});
    }
    let id = b.operators().next().unwrap().0;
    let mut s = b.snapshot();
    s.buff = b.enabled_buffs(id, "moeshd_t_1[self]", By::Anyone).next();
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    let mut raw = row("catap2_s2[trigger]", "AssignCharacterSkillSpCostToBB");
    let key = raw["_blackboardKey"].as_str().unwrap().to_owned();
    let list = load(std::slice::from_ref(&raw)).unwrap();
    let expected = b.skill(id).config.cost as f32;
    assert!(expected > 0.);
    assert!(b.run_actions(&list, h, BUFF, &mut s));
    assert_eq!(b.board(h).number(&key), Some(expected));
    // Counterexample: character without a mainSkill still returns true without writing.
    b.character_mut(id).skill = None;
    let fresh = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&list, Some(&fresh), BUFF, &mut s));
    assert_eq!(b.board(Some(&fresh)).number(&key), None);
    // Missing target or empty key returns false.
    let saved = s.buff;
    s.buff = None;
    assert!(!b.run_actions(&list, Some(&fresh), BUFF, &mut s));
    s.buff = saved;
    raw["_blackboardKey"] = json!("");
    let empty_key = load(&[raw.clone()]).unwrap();
    assert!(!b.run_actions(&empty_key, Some(&fresh), BUFF, &mut s));
    rejects(raw, "_targetType", json!("BOGUS"));
}

#[test]
fn check_remain_time_compares_snapshot_buff_remaining_time() {
    let (mut b, id, mut s) = owner();
    let board = buff_board(&b, &s);
    let h = Some(&board);
    let raw = row("iris_s_2_countdown", "CheckRemainTime");
    let limit = raw["_checkRemainTime"].as_f64().unwrap() as f32;
    let list = load(std::slice::from_ref(&raw)).unwrap();
    let buff = crate::engine::Buff {
        key: "check_remain_time_test".into(),
        lifetime: Some(Fp::from_float(limit)),
        modifiers: vec![],
        flags: vec![],
    };
    let own = b.add_buff(id, Some(id), buff).unwrap().unwrap();
    s.buff = Some(own);
    assert!(b.run_actions(&list, h, BUFF, &mut s));
    // Counterexample: remainingTime > limit returns false.
    b.unit_mut(id)
        .buffs
        .set_time(own.uid, Fp::from_float(limit + 0.5));
    assert!(!b.run_actions(&list, h, BUFF, &mut s));
    // Missing snapshot.buff returns false.
    s.buff = None;
    assert!(!b.run_actions(&list, h, BUFF, &mut s));
    rejects(raw, "_checkRemainTime", json!("bad"));
}
