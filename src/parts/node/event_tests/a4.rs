use super::*;
use crate::engine::{Buff, CancelReason};
use crate::entity::{Element, SkillEvent};

fn mark(b: &mut Battle, id: InstanceId, key: &str) -> crate::engine::BuffId {
    b.add_buff(
        id,
        Some(id),
        Buff {
            key: key.into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        },
    )
    .unwrap()
    .unwrap()
}

#[test]
fn a4_empgrd_records_character_damage_and_clears_only_the_named_board() {
    use crate::engine::context::AttackInfo;
    use crate::entity::DamageType;
    let record = node(
        "enemy_empgrd_damge_buffer",
        "RecordDamageModifier",
        "_filterModifierCancelled",
    );
    let clear = node(
        "enemy_empgrd_blackfog_trigger",
        "ClearFirstBuffBlackboardByKey",
        "_buffKey",
    );
    let (mut b, id, attacker, mut s) = owner();
    let buff = mark(&mut b, id, "record");
    let h = b.unit(id).buffs.board(buff.uid).unwrap().clone();
    let info = AttackInfo::new(Fp::from(100), DamageType::Pure, Fp::from(1));
    let enemy = b.enemies().next().unwrap().0;
    for source in [enemy, attacker, attacker] {
        s.modifier = Modifier::damage(
            Fp::from(7),
            &info,
            Some(ObjectPtr::new(&b, source)),
            ObjectPtr::new(&b, id),
        );
        assert_eq!(
            b.run_actions(&record, Some(&h), BUFF, &mut s),
            source == attacker
        );
    }
    let key = b.instance_uid(attacker).to_string();
    assert_eq!(b.board(Some(&h)).number(&key), Some(14.));
    let board = b.boards.insert(Blackboard::default());
    for name in ["missing", "record"] {
        b.write(
            Some(&board),
            "buff_key",
            crate::engine::BlackboardValue::String(name.into()),
        );
        assert_eq!(
            b.run_actions(&clear, Some(&board), BUFF, &mut s),
            name == "record"
        );
        assert_eq!(b.board(Some(&h)).entries().is_empty(), name == "record");
    }
}

#[test]
fn minima_refresh_finishes_only_the_listed_shields_on_the_owner() {
    let list = node(
        "enemy_minima_shield[refresh]",
        "FinishSeveralBuffsById",
        "_buffKeys",
    );
    let (mut b, id, other, mut s) = owner();
    let keys = [
        "enemy_minima_shield[a]",
        "enemy_minima_shield[b]",
        "enemy_minima_shield[c]",
        "enemy_minima_shield[aura]",
    ];
    for key in keys {
        mark(&mut b, id, key);
        mark(&mut b, other, key);
    }
    let buff = s.buff.take();
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert!(b.enabled_buffs(id, keys[0], By::Anyone).next().is_some());
    s.buff = buff;
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    for key in keys {
        assert_eq!(
            b.enabled_buffs(id, key, By::Anyone).next().is_some(),
            key == keys[3]
        );
        assert!(b.enabled_buffs(other, key, By::Anyone).next().is_some());
    }
}

#[test]
fn philae_and_agoat_consume_the_selected_shield_without_cancelling() {
    let (mut b, id, other, mut s) = owner();
    s.buff = Some(attach(&mut b, id, other));
    let local = node("philae_s_1", "BlockElementDamage", "_shieldBlackboardKey");
    let external = node("agoat2_s_2", "BlockElementDamage", "_shieldSource");
    let h = b.unit(id).buffs.board(s.buff.unwrap().uid).unwrap().clone();
    s.modifier = Modifier::element_damage(Fp::from(7), Element::Fire, None, ObjectPtr::new(&b, id));
    assert!(!b.run_actions(&local, None, BUFF, &mut s));
    b.write(Some(&h), "shield_value", V::Number(5.));
    let mut cancelled = s.clone();
    cancelled.modifier.cancel(CancelReason::Miss);
    assert!(!b.run_actions(&local, None, BUFF, &mut cancelled));
    assert!(b.run_actions(&local, None, BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).int("shield_value"), Some(0));
    assert_eq!(s.modifier.value(), Fp::from(2));
    assert!(!b.run_actions(&external, Some(&h), BUFF, &mut s));
    let shield = mark(&mut b, other, "agoat2_s_2[shield]");
    let remote = b.unit(other).buffs.board(shield.uid).unwrap().clone();
    b.write(Some(&remote), "value", V::Number(3.));
    assert!(b.run_actions(&external, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&remote)).int("value"), Some(1));
    assert_eq!(s.modifier.value(), Fp::from(0));
    assert!(s.modifier.is_element_damage());
    assert_eq!(s.modifier.cancel_reason(), CancelReason::None);
    assert!(!b.run_actions(&external, Some(&h), BUFF, &mut s));
}

#[test]
fn tmoris_validates_the_owner_on_success_before_starting_fever() {
    let (mut b, id, _) = w3_r3::deployed("char_4186_tmoris", 0, 3);
    let key = "env_033_fever";
    assert!(b.change_fever(key, id, Some(Fp::from(450))));
    let part = b.skill(id).behaviours[0].0.clone();
    let mut blocked = b.clone();
    mark(&mut blocked, id, "tmoris_s_1[self][no_auto_fever]");
    part.event(&mut blocked, id, 0, SkillEvent::Succeed);
    part.event(&mut b, id, 0, SkillEvent::Succeed);
    assert_eq!(blocked.fever(key), Some((true, false)));
    assert!(b.fever(key).unwrap().1);
    assert!(b.game().unwrap().checked_result().is_err());
}

#[test]
fn nowell_checks_the_heal_recipient_for_a_listed_resistable_buff() {
    let list = node(
        "nowell_t_1",
        "CheckContainsStatusResistableBuff",
        "_targetType",
    );
    let (mut b, id, other, mut s) = owner();
    s.modifier = Modifier::heal(
        Fp::from(1),
        Some(ObjectPtr::new(&b, id)),
        ObjectPtr::new(&b, other),
    );
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    b.add_buff(
        other,
        Some(id),
        Buff {
            key: "frozen".into(),
            flags: vec![crate::engine::Flag::Frozen],
            lifetime: None,
            modifiers: vec![],
        },
    )
    .unwrap()
    .unwrap();
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    s.modifier.target = None;
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn harold_compares_minimum_ep_unless_recovering() {
    let list = node("harold_t_1", "FilterByTargetEpRatio", "_condType");
    let (mut b, id, _, mut s) = owner();
    let h = b.boards.insert(Blackboard::default());
    let half = b.max_ep(id) / Fp::from(2);
    b.unit_mut(id).ep.left.fill(half);
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
    b.unit_mut(id).ep.set(Element::Fire, half - Fp::from(1));
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    b.unit_mut(id).ep.recovering = true;
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
    b.write(Some(&h), "ep_ratio", V::Number(1.1));
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
}

#[test]
fn laios_shares_enemy_keys_but_kichi_keeps_them_local() {
    let add = node(
        "laios_t_1",
        "AddEnemyIdToCharacterSharedBlackboard",
        "_target",
    );
    let shared = node(
        "laios_t_1",
        "CheckHasEnemyIdInCharacterSharedBlackboard",
        "_source",
    );
    let assign = node("kichi_t", "AssignEnemyIdInBlackboard", "_source");
    let local = node(
        "kichi_t",
        "CheckHasEnemyIdInBlackboard",
        "_doNotCheckSourceType",
    );
    let (mut b, id, other, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    let key = b.unit_key(enemy).to_owned();
    let h = b.boards.insert(Blackboard::default());
    s.buff = Some(attach(&mut b, id, id));
    s.target = Some(other);
    assert!(!b.run_actions(&add, Some(&h), BUFF, &mut s));
    assert!(!b.run_actions(&assign, Some(&h), BUFF, &mut s));
    s.target = Some(enemy);
    assert!(!b.run_actions(&shared, Some(&h), BUFF, &mut s));
    assert!(b.run_actions(&add, Some(&h), BUFF, &mut s));
    assert!(b.run_actions(&shared, Some(&h), BUFF, &mut s));
    assert!(!b.run_actions(&local, Some(&h), BUFF, &mut s));
    assert!(b.run_actions(&assign, Some(&h), BUFF, &mut s));
    assert!(b.run_actions(&local, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).int(&key), Some(1));
    b.shared_data(id).put(&key, V::Number(0.5));
    b.write(Some(&h), &key, V::Number(0.5));
    assert!(!b.run_actions(&shared, Some(&h), BUFF, &mut s));
    assert!(b.run_actions(&local, Some(&h), BUFF, &mut s));
}

#[test]
fn windft_triggers_the_wrench_and_grants_sp_to_its_selected_ally() {
    use crate::engine::{BuffEvent, SpawnResult};
    let (mut b, id, spawn) = token_projectile::deploy("char_433_windft", 0);
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, id, id));
    let trigger = node("windft_s_1", "TriggerTokensAbility", "_abilityName");
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    assert!(!b.run_actions(&trigger, h, BUFF, &mut s));
    let card = b.token_card(id).unwrap();
    let mut at = b.grid(id);
    at.col -= 1;
    let SpawnResult::Succeeded(Some(token)) = b.spawn_card(card, at, 1, spawn) else {
        panic!("wrench did not deploy");
    };
    for _ in 0..45 {
        b.on_tick(|_, _| {});
    }
    assert!(
        b.enabled_buffs(id, "windft_wrench_t", By::Anyone)
            .next()
            .is_some()
    );
    let ability = b.named_ability(token, "ModifySp").unwrap();
    b.write(h, "ability_name", V::String("missing".into()));
    assert!(!b.run_actions(&trigger, h, BUFF, &mut s));
    b.remove_board_key(&board, "ability_name");
    assert!(b.run_actions(&trigger, h, BUFF, &mut s));
    assert!(b.ability(&ability).cast.first);

    let key = "windft_wrench_t_check_flag";
    let loaded = templates(&[key, "windft_s_1_modify_sp"], &Blackboard::default()).unwrap();
    let grant = &loaded[key].lists[&BuffEvent::BuffStart];
    b.write(h, "sp", V::Number(2.));
    b.unit_mut(id).sp.set(Fp::from(0));
    s.buff = None;
    assert!(!b.run_actions(grant, h, BUFF, &mut s));
    s.buff = Some(attach(&mut b, token, token));
    assert!(b.run_actions(grant, h, BUFF, &mut s));
    assert_eq!(b.unit(id).sp.value(), Fp::from(2));
}
