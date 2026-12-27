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

#[test]
fn heatwave_rejects_the_volley_board_but_not_current_assignments() {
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
        let err = load_from(&file, std::slice::from_ref(&mark))
            .unwrap_err()
            .to_string();
        assert!(
            err.contains(file.to_str().unwrap())
                && err.contains("_blackboardSource")
                && err.contains("PROJECTILE_SHARED"),
            "{err}"
        );
        mark["_blackboardSource"] = json!("CURRENT");
        let list = load_from(&file, &[then[0]["_failNodes"][0].clone(), mark]).unwrap();
        let board = b.boards.insert(Blackboard::default());
        let h = Some(&board);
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
