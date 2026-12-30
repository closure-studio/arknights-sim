use super::*;
use crate::entity::DamageType;

#[test]
fn clemnt_checks_attack_info_independently_of_the_modifier() {
    let key = "clemnt_t1[dice_damage]";
    let test = node(key, "CheckDamageType", "_damageType");
    let (mut b, id, _, mut s) = owner();
    s.modifier = Modifier::heal(Fp::from(1), None, ObjectPtr::new(&b, id));
    for (kind, want) in [(DamageType::Physical, true), (DamageType::Arts, false)] {
        s.atk_info.damage = Some(kind);
        assert_eq!(b.run_actions(&test, None, BUFF, &mut s), want);
    }
    let mut raw = row(key, "CheckDamageType");
    raw["_checkAttackInfo"] = json!(false);
    assert!(b.run_actions(&load(json!([raw])).unwrap(), None, BUFF, &mut s));
}

#[test]
fn ascln_counts_highlands_in_the_rotated_cross() {
    let key = "ascln_t_2";
    let gate = node(key, "CheckHeightTypeInRange", "_condType");
    let (mut b, id, _, mut s) = owner();
    let h = b.boards.insert(Blackboard::default());
    let h = Some(&h);
    let tiles = b.footprint("x-5", b.grid(id), b.unit(id).direction);
    for p in tiles {
        if b.on_map(p) {
            b.tile_mut(p).highland = false;
        }
    }
    assert!(!b.run_actions(&gate, h, BUFF, &mut s));
    let at = b.grid(id);
    b.tile_mut(at).highland = true;
    assert!(b.run_actions(&gate, h, BUFF, &mut s));
    b.write(h, "cnt", V::Number(2.));
    assert!(!b.run_actions(&gate, h, BUFF, &mut s));
}

#[test]
fn billro_requires_affecting_while_yukari_accepts_a_displayed_buff() {
    let billro = node(
        "billro_s_1[eff_cond]",
        "CheckCharSkillAffecting",
        "_checkTargetHost",
    );
    let yukari = node(
        "yukari_e_002_tr[check]",
        "CheckCharSkillAffecting",
        "_checkSpShowedBuff",
    );
    let (mut b, id, mut s) = values::with_skill();
    let mut raw = row("kazema_standin[switch]", "SpShowBuff");
    let show = load(json!([raw])).unwrap();
    b.skill_mut(id).state.locked_progress = Some(Fp::from(0));
    assert!(!b.run_actions(&yukari, None, BUFF, &mut s));
    assert!(b.run_actions(&show, None, BUFF, &mut s));
    assert!(!b.run_actions(&billro, None, BUFF, &mut s));
    assert!(b.run_actions(&yukari, None, BUFF, &mut s));
    raw["_isSkillCountDown"] = json!(true);
    let countdown = checked_node(raw.clone(), "_isSkillCountDown");
    assert!(b.run_actions(&countdown, None, BUFF, &mut s));
    assert!(!b.run_actions(&yukari, None, BUFF, &mut s));
    raw["_isSelf"] = json!(false);
    raw["_spShowBuffKey"] = json!("missing");
    raw["_advancedShowType"] = json!("USE_BLACKBOARD_DELTA_AS_RATIO");
    raw["_isSkillCountDown"] = json!(false);
    let missing = checked_node(raw.clone(), "_advancedShowType");
    assert!(b.run_actions(&missing, None, BUFF, &mut s));
    assert!(!b.has_sp_showed_buff(id));
    raw["_spShowBuffKey"] = json!("event");
    let other = attach(&mut b, id, id);
    attach(&mut b, id, id);
    let advanced = checked_node(raw, "_spShowBuffKey");
    assert!(b.run_actions(&advanced, None, BUFF, &mut s));
    assert_eq!(b.unit(id).sp_showed_buff, Some(other));
    assert!(!b.run_actions(&yukari, None, BUFF, &mut s));
    b.skill_mut(id).state.locked_progress = Some(Fp::from(1));
    assert!(b.run_actions(&billro, None, BUFF, &mut s));
    assert!(b.run_actions(&yukari, None, BUFF, &mut s));
}

#[test]
fn cetsyr_copies_the_next_projectile_key_to_the_named_ability() {
    templates(&["cetsyr_s_3"], &Blackboard::default()).unwrap();
    let mut invalid = Blackboard::default();
    invalid.put(
        "next_projectile_key",
        V::String("no_such_projectile".into()),
    );
    let why = templates(&["cetsyr_s_3"], &invalid)
        .err()
        .unwrap()
        .to_string();
    assert!(
        why.contains("buff_template_data.json")
            && why.contains("_fromBlackboardKeys")
            && why.contains("no_such_projectile"),
        "{why}"
    );
    let events = &template("cetsyr_s_3")["eventToActions"];
    let start = checked_node(events["ON_BUFF_START"][1].clone(), "_fromBlackboardKeys");
    let finish = checked_node(events["ON_BUFF_FINISH"][1].clone(), "_assignString");
    let (mut b, id, mut s) = values::with_skill();
    let a = b.unit(id).attached[0].clone();
    std::sync::Arc::make_mut(&mut b.ability_mut(&a).meta).name = "1".into();
    let dest = b.ability(&a).board.clone();
    let key = "next_projectile_key";
    let h = b.boards.insert(Blackboard::default());
    b.write(
        Some(&h),
        key,
        V::String("projectile_chr_cetsyr_talent_s3".into()),
    );
    b.write(
        Some(&h),
        "default_projectile_key",
        V::String("projectile_chr_cetsyr_talent".into()),
    );
    for (list, want) in [
        (&start, "projectile_chr_cetsyr_talent_s3"),
        (&finish, "projectile_chr_cetsyr_talent"),
    ] {
        assert!(b.run_actions(list, Some(&h), BUFF, &mut s));
        assert_eq!(b.board(Some(&dest)).text(key), Some(want));
    }
    b.remove_board_key(&h, key);
    assert!(b.run_actions(&start, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&dest)).number(key), Some(0.));
    assert_eq!(b.board(Some(&dest)).text(key), None);
}

#[test]
fn presaint_uses_the_first_named_attachment_not_the_parent_skill() {
    let raw = row(
        "enemy_presaint_multi_attack[calculate]",
        "ModifyAbilityBlackboard",
    );
    let empty = checked_node(raw.clone(), "_abilityOwnerType");
    let (mut b, id, mut s) = values::with_skill();
    let attack = b
        .channel(id, crate::engine::ability::Channel::Attack)
        .unwrap();
    let skill = s.ability.clone().unwrap();
    let (a, skill_board) = (
        b.ability(&attack).board.clone(),
        b.ability(&skill).board.clone(),
    );
    assert_ne!(a, skill_board);
    b.unit_mut(id).attached = vec![attack.clone(), skill.clone()];
    let name = |b: &mut Battle, ability: &crate::entity::AbilityRef, key: &str| {
        std::sync::Arc::make_mut(&mut b.ability_mut(ability).meta).name = key.into();
    };
    name(&mut b, &attack, "first");
    name(&mut b, &skill, "second");
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), "times", V::Number(3.));
    assert!(!b.run_actions(&empty, Some(&h), BUFF, &mut s));
    let mut literal = raw;
    literal["_abilityName"] = json!("second");
    let literal = checked_node(literal, "_abilityName");
    b.write(Some(&h), "ability_name", V::String("first".into()));
    assert!(b.run_actions(&literal, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&a)).int("times"), Some(3));
    name(&mut b, &skill, "first");
    b.write(Some(&h), "times", V::Number(5.));
    assert!(b.run_actions(&empty, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&a)).int("times"), Some(5));
    assert!(!b.board(Some(&skill_board)).has("times"));
}

#[test]
fn threye_tests_dark_recovery_on_the_damage_recipient_not_the_owner() {
    use crate::engine::{BuffEvent, context::AttackInfo};
    use crate::entity::Element;
    let key = "threye_e_002_talent";
    let raw = row(key, "FilterEPBreakRecoveryType");
    assert!(
        load(json!([raw]))
            .unwrap_err()
            .to_string()
            .contains("_target")
    );
    let all = templates(&[key, "empty"], &Blackboard::default()).unwrap();
    let list = all[key].lists[&BuffEvent::OutputDamage].clone();
    let (mut b, id, other) = edited_neighbours(|run| run.templates.extend(all));
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, id, id));
    s.modifier = Modifier::damage(
        Fp::from(1),
        &AttackInfo::new(Fp::from(1), DamageType::Physical, Fp::from(1)),
        Some(ObjectPtr::new(&b, id)),
        ObjectPtr::new(&b, other),
    );
    b.unit_mut(other).ep.element = Some(Element::Dark);
    for active in [false, true] {
        b.unit_mut(other).ep.recovering = active;
        assert_eq!(b.run_node(&list, 0, true, None, BUFF, &mut s), Some(active));
    }
}

#[test]
fn lpeopl_skips_waits_without_starting_or_rewinding_checkpoints() {
    use crate::{parts::checkpoint::Point, stage::route::CheckpointData};
    let raw = &template("lpeopl_t[move_next_tri]")["eventToActions"]["ON_BUFF_TRIGGER"][1]["_succeedNodes"];
    let on = checked_node(raw[1].clone(), "_ignore");
    let off = checked_node(raw[2].clone(), "_ownerType");
    let (mut b, id, _, mut s) = owner();
    assert!(!b.run_actions(&on, None, BUFF, &mut s));
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    let at = b.main_cursor(enemy);
    for (kind, want) in [(1, 2), (5, 1)] {
        let points = [1, kind, 0].map(|kind| {
            Point::new(CheckpointData {
                kind,
                time: 1.,
                position: b.grid(enemy),
                reach_offset: (0., 0.),
                random_offset: false,
                reach_distance: 0.,
            })
        });
        b.cursor_mut(at).points = points.into();
        b.cursor_mut(at).index = 0;
        assert!(b.run_actions(&on, None, BUFF, &mut s));
        assert_eq!(b.cursor(at).index, want);
        assert!(b.run_actions(&off, None, BUFF, &mut s));
        assert_eq!(b.cursor(at).index, want);
        assert!(!b.cursor(at).moves_only);
    }
}

#[test]
fn r4_b6_id_override_and_unset_do_not_accept_a_missing_owner() {
    let gate = node("acpara[core]", "FilterId", "_filterIdKey");
    let (mut b, id, _, mut s) = owner();
    let h = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&gate, Some(&h), BUFF, &mut s));
    b.write(Some(&h), "enemy_key", V::String(b.unit_key(id).into()));
    assert!(!b.run_actions(&gate, Some(&h), BUFF, &mut s));
    b.remove_board_key(&h, "enemy_key");
    s.buff = None;
    assert!(!b.run_actions(&gate, Some(&h), BUFF, &mut s));
}

#[test]
fn r4_b6_odda_counts_even_expired_attack_entries_but_not_the_event_ability() {
    let gate = node(
        "odda_e_002_trait",
        "CheckEnemyCountWhenAttackDoCast",
        "_countKey",
    );
    let (mut b, id, mut s) = values::with_skill();
    let attack = b
        .channel(id, crate::engine::ability::Channel::Attack)
        .unwrap();
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), "cnt", V::Number(1.));
    assert!(!b.run_actions(&gate, Some(&h), BUFF, &mut s));
    b.ability_mut(&attack).cast.targets.push(ObjectPtr::NULL);
    assert!(b.run_actions(&gate, Some(&h), BUFF, &mut s));
    let headb2 = row("headb2_e_002_trait", "IfElse");
    let skill = checked_node(
        headb2["_succeedNodes"][0]["_conditionNode"].clone(),
        "_condType",
    );
    assert!(!b.run_actions(&skill, Some(&h), BUFF, &mut s));
    b.ability_mut(s.ability.as_ref().unwrap())
        .cast
        .targets
        .push(ObjectPtr::NULL);
    assert!(b.run_actions(&skill, Some(&h), BUFF, &mut s));
}

#[test]
fn r4_b6_liesel_assigns_only_living_entries_of_a_standard_cast() {
    let assign = node("liesel_t", "AssignTargetsCountToBB", "_targetKey");
    let (mut b, id, mut s) = values::with_skill();
    let a = s.ability.clone().unwrap();
    let p = ObjectPtr::new(&b, id);
    let h = b.boards.insert(Blackboard::default());
    std::sync::Arc::make_mut(&mut b.ability_mut(&a).meta).standard = true;
    b.ability_mut(&a).cast.targets = vec![p, ObjectPtr::NULL, p];
    assert!(b.run_actions(&assign, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).int("target_cnt"), Some(2));
    b.ability_mut(&a).cast.targets.clear();
    assert!(b.run_actions(&assign, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).int("target_cnt"), Some(0));
    std::sync::Arc::make_mut(&mut b.ability_mut(&a).meta).standard = false;
    assert!(!b.run_actions(&assign, Some(&h), BUFF, &mut s));
}

#[test]
fn r4_b6_hlslp_cycles_only_the_exact_side_of_an_attached_aura() {
    let key = "enemy_hlslp[end_sleep_core]";
    let name = "RestartAuraAbilityBySideType";
    let enemy = node(key, name, "_sideType");
    let mut ally = row(key, name);
    ally["_sideType"] = json!("ALLY");
    let ally = load(json!([ally])).unwrap();
    let (mut b, id, _, mut s) = owner();
    assert!(!b.aura_rows(id).is_empty());
    assert!(b.run_actions(&enemy, None, BUFF, &mut s));
    assert!(!b.aura_rows(id).is_empty());
    assert!(b.run_actions(&ally, None, BUFF, &mut s));
    assert!(b.aura_rows(id).is_empty());
    s.buff = None;
    assert!(!b.run_actions(&ally, None, BUFF, &mut s));
}

#[test]
fn surtr_counts_each_still_valid_entry_of_this_cast() {
    let gate = node(
        "surtr_s_2[critical]",
        "FilterAbilityValidCastTargetCnt",
        "_condType",
    );
    let (mut b, id, mut s) = values::with_skill();
    let a = s.ability.clone().unwrap();
    let p = ObjectPtr::new(&b, id);
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), "cnt", V::Number(1.));
    std::sync::Arc::make_mut(&mut b.ability_mut(&a).meta).standard = true;
    b.ability_mut(&a).cast.targets = vec![p, ObjectPtr::NULL];
    assert!(b.run_actions(&gate, Some(&h), BUFF, &mut s));
    b.ability_mut(&a).cast.targets[1] = p;
    assert!(!b.run_actions(&gate, Some(&h), BUFF, &mut s));
    b.ability_mut(&a).cast.targets.clear();
    b.remove_board_key(&h, "cnt");
    assert!(b.run_actions(&gate, Some(&h), BUFF, &mut s));
    std::sync::Arc::make_mut(&mut b.ability_mut(&a).meta).standard = false;
    assert!(!b.run_actions(&gate, Some(&h), BUFF, &mut s));
}

#[test]
fn dupilr_turns_away_from_the_source_but_not_when_coincident() {
    let mut raw = row("trap_dupilr_trait[ondead]", "SwitchSourceDirection");
    for key in ["_rightNodes", "_leftNodes", "_upNodes", "_downNodes"] {
        raw[key] = json!([pick(&raw[key], "SetBodyDirection").unwrap()]);
    }
    let switch = checked_node(raw, "_upNodes");
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.source = Some(enemy);
    let (x, y) = b.ability_position(id);
    for (dx, dy, want) in [
        (1., 0., 3),
        (-1., 0., 1),
        (0., -1., 0),
        (0., 1., 2),
        (0., 0., 2),
    ] {
        b.set_position(enemy, (x + dx, y + dy));
        assert_eq!(
            b.run_actions(&switch, None, BUFF, &mut s),
            dx != 0. || dy != 0.
        );
        assert_eq!(b.unit(id).direction, want);
    }
}

#[test]
fn jesca2_reads_direction_at_execution_and_only_notifies_a_change() {
    use crate::engine::{BattleEvent, Listener};
    use std::sync::{Arc, Mutex};
    let turn = node(
        "jesca2_jckshd_dir_set[wait]",
        "SetBodyDirection",
        "_directionKey",
    );
    let (mut b, id, _, mut s) = owner();
    b.set_direction(id, 1);
    let events = Arc::new(Mutex::new(Vec::new()));
    for (event, n) in [
        (BattleEvent::RangeChanged, 42),
        (BattleEvent::CharacterDirectionChanged, 61),
    ] {
        let seen = events.clone();
        let listen: Listener = Arc::new(move |_, (who, _)| {
            if who == Some(id) {
                seen.lock().unwrap().push(n)
            }
        });
        b.events.listen(event, false, &listen);
    }
    let h = b.boards.insert(Blackboard::default());
    for _ in 0..2 {
        assert!(b.run_actions(&turn, Some(&h), BUFF, &mut s));
    }
    assert_eq!(b.unit(id).direction, 3);
    assert_eq!(*events.lock().unwrap(), [42, 61]);
    b.write(Some(&h), "direction", V::Number(2.));
    assert!(b.run_actions(&turn, Some(&h), BUFF, &mut s));
    assert_eq!(b.unit(id).direction, 2);
    let mut face = row("orchd2_s_2[direction_force]", "SetBodyDirection");
    face["_includeFace"] = Value::Null;
    let only = checked_node(face, "_directionSourceType");
    assert!(b.run_actions(&only, None, BUFF, &mut s));
    assert_eq!(b.unit(id).face_to, crate::math::DIRECTIONS[2]);
    assert_eq!(*events.lock().unwrap(), [42, 61, 42, 61]);
    let both = node("enemy_mpascl_shield", "SetBodyDirection", "_includeFace");
    events.lock().unwrap().clear();
    for _ in 0..2 {
        assert!(b.run_actions(&both, None, BUFF, &mut s));
        assert_eq!(b.unit(id).direction, 3);
        assert_eq!(b.unit(id).face_to, crate::math::DIRECTIONS[3]);
    }
    assert_eq!(*events.lock().unwrap(), [42, 61, 42, 61]);
}

#[test]
fn uareap_preflights_the_pair_before_changing_the_hook() {
    use crate::entity::AnimationHook;
    let raw =
        template("uareap_a[hook_animation]")["eventToActions"]["ON_BUFF_START"][0]["_succeedNodes"]
            .clone();
    assert!(
        load(raw.clone())
            .unwrap_err()
            .to_string()
            .contains("_replaceAnimPairs")
    );
    let mut plan = Some(Default::default());
    let replace = load_with_plan(raw, &mut plan).unwrap();
    let changes = plan.unwrap().changes;
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].pairs, [["Attack", "F_Attack_B"]]);
    let (mut b, id, _, mut s) = owner();
    let i = b.unit(id).mode;
    b.unit_mut(id).modes[i].animations = Default::default();
    assert!(!b.run_actions(&replace, None, BUFF, &mut s));
    b.unit_mut(id).modes[i].animations = vec![AnimationHook {
        path: 13,
        ..Default::default()
    }]
    .into();
    assert!(b.run_actions(&replace, None, BUFF, &mut s));
    assert_eq!(b.unit(id).animation_pairs[&13], changes[0].pairs);
}

#[test]
fn kljbp_does_not_repeat_the_sound_for_an_unchanged_skin() {
    use crate::stage::prefab::shipped::Shipped;
    let branch = &template("enemy_kljbp_switch_skin")["eventToActions"]["ON_BUFF_TRIGGER"][1]["_succeedNodes"];
    let skin = checked_node(branch[0].clone(), "_failIfUnchanged");
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    b.unit_mut(enemy).clips = Shipped::clips("enemy_10220_kljbp");
    b.unit_mut(enemy).skins = vec!["default".into()];
    assert!(b.run_actions(&skin, None, BUFF, &mut s));
    assert_eq!(&*b.unit(enemy).skins[0], "Fire_4");
    assert!(!b.run_actions(&skin, None, BUFF, &mut s));
}
