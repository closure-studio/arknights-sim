use super::*;
use crate::engine::{Buff, CancelReason, Flag};

#[test]
fn excu2_reads_maximum_not_remaining() {
    use crate::parts::behaviour::counter::Count;
    let key = "excu2_e_t_2";
    let name = "AssignAmmoSkillMaxCountToBB";
    let list = node(key, name, "originalMaxCount");
    let mut original = row(key, name);
    original["originalMaxCount"] = json!(true);
    let original = load(json!([original])).unwrap();
    let (mut b, id, mut s) = w3_r3::deployed("char_4193_lemuen", 0, 4);
    let h = b.boards.insert(Blackboard::default());
    b.switch_mode(id, 1).unwrap();
    b.on_tick(|_, _| {});
    let a = b.unit(id).modes[1].attack.clone().unwrap();
    let i = b.behaviour_index::<Count>(&a).unwrap();
    let c = b.behaviour_mut::<Count>(&a, i);
    c.maximum = 5;
    c.addition = 2;
    c.used = 3;
    for (actions, want) in [(&list, 7), (&original, 5)] {
        assert!(b.run_actions(actions, Some(&h), BUFF, &mut s));
        assert_eq!(b.board(Some(&h)).int("max_ammo_cnt"), Some(want));
    }
}

#[test]
fn hsgma2_overflow_uses_owner_hp_and_minus_state_uses_debt() {
    let overflow = node(
        "hsgma2_s_3[before_dead][aura]",
        "AssignOverflowDamageToBlackboard",
        "_target",
    );
    let minus = node("hsgma2_t_2", "CheckIfAtMinusHpState", "_targetType");
    let (mut b, id, other, mut s) = owner();
    let h = b.boards.insert(Blackboard::default());
    s.modifier = Modifier::heal(b.unit(id).hp, None, ObjectPtr::new(&b, other));
    for (delta, want) in [(-2, 0), (2, 2)] {
        s.modifier.set_value(b.unit(id).hp + Fp::from(delta));
        assert!(b.run_actions(&overflow, Some(&h), BUFF, &mut s));
        assert_eq!(b.board(Some(&h)).int("overflow_damage"), Some(want));
    }
    s.modifier.cancel(CancelReason::Miss);
    assert!(!b.run_actions(&overflow, Some(&h), BUFF, &mut s));
    assert!(!b.run_actions(&minus, None, BUFF, &mut s));
    b.unit_mut(id).minus_hp = Fp::from(1);
    assert!(b.run_actions(&minus, None, BUFF, &mut s));
}

#[test]
fn lessng_checks_cold_but_not_attraction() {
    let list = node(
        "lessng_s3[anti]",
        "CheckContainsResistableAbnormalFlagsBuff",
        "_targetType",
    );
    let (b, id, _, s) = owner();
    for (flag, want) in [(Flag::Attracted, false), (Flag::Cold, true)] {
        let mut b = b.clone();
        b.add_buff(
            id,
            Some(id),
            Buff {
                key: "condition".into(),
                lifetime: None,
                modifiers: vec![],
                flags: vec![flag],
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s.clone()), want);
    }
}

#[test]
fn ines_click_needs_character_and_return_needs_legion() {
    let click = node(
        "ines_s_3[summon]",
        "SandboxDisableClickCharacterInfo",
        "_enabled",
    );
    let mark = node(
        "ines_s_3[summon]",
        "LegionModeOnlyMarkCardReturnToHand",
        "_needKeepStatus",
    );
    let (mut b, _, _, mut s) = owner();
    assert!(b.run_actions(&click, None, BUFF, &mut s));
    s.target = Some(moving_enemy(&mut b));
    assert!(!b.run_actions(&click, None, BUFF, &mut s));
    assert!(!b.run_actions(&mark, None, BUFF, &mut s));
    s.buff = None;
    assert!(!b.run_actions(&mark, None, BUFF, &mut s));
}

#[test]
fn ghost2_exchanges_the_two_original_ratios() {
    let file = Path::new("prefab_data/skill/skchr_ghost2_1.json");
    let raw = Log::load(|log| log.json(file)).unwrap();
    let name = "ExchangeHpRatio";
    let actions = raw
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|r| r[2].as_array().unwrap())
        .find_map(|v| v.get(0)?.as_str().filter(|s| s.contains(name)))
        .unwrap();
    let actions: Value = serde_json::from_str(actions).unwrap();
    let list = checked_node(pick(&actions, name).unwrap().clone(), "_isSkipEvent");
    let (mut b, id, other, mut s) = owner();
    let (a, c) = (b.unit(id).max_hp(), b.unit(other).max_hp());
    b.unit_mut(id).hp = a;
    b.unit_mut(other).hp = c / Fp::from(2);
    s.target = None;
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    s.target = Some(other);
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!((b.unit(id).hp, b.unit(other).hp), (a / Fp::from(2), c));
}
