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
