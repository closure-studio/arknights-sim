use super::*;
use crate::engine::{Arg, CancelReason, UnitEvent, ability::Channel, context::AttackInfo};
use crate::entity::{DamageType, FinishReason};

#[test]
fn doc_reads_the_raw_ratio_only_from_a_character_in_a_buff() {
    let list = node(
        "rdoc_t2[listener]",
        "AssignCharacterMaxEsIntoBlackBoard",
        "_targetType",
    );
    let (mut b, id, _, mut s) = owner();
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    b.unit_mut(id).max_es_ratio = Fp::from_float(0.625);
    assert!(!b.run_actions(&list, h, crate::engine::action::FROM_ABILITY, &mut s));
    assert!(b.run_actions(&list, h, BUFF, &mut s));
    assert_eq!(b.board(h).number("ratio_of_max_es"), Some(0.625));
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    assert!(!b.run_actions(&list, h, BUFF, &mut s));
    assert_eq!(b.board(h).number("ratio_of_max_es"), Some(0.625));
}

#[test]
fn doc_rounds_the_named_buff_not_the_event_board() {
    let name = "rdoc_t2[shield]";
    let list = node(name, "RoundBuffBlackboard", "_roundType");
    let (mut b, id, _, mut s) = owner();
    let event = b.boards.insert(Blackboard::default());
    assert!(!b.run_actions(&list, Some(&event), BUFF, &mut s));
    let shield = crate::engine::Buff {
        key: name.into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    let own = b.add_buff(id, None, shield).unwrap().unwrap();
    let board = b.unit(id).buffs.board(own.uid).unwrap().clone();
    let key = "dynamic_dec_per_time";
    b.write(Some(&board), key, V::Number(-1.25));
    assert!(b.run_actions(&list, Some(&event), BUFF, &mut s));
    assert_eq!(b.board(Some(&board)).number(key), Some(-2.));
    assert!(!b.board(Some(&event)).has(key));
    s.buff = Some(own);
    for (template, key, value, want) in [
        ("closur_s_2[friend]", "cost", -1.25, -1.),
        ("trap_dydfst_s_4", "times", 2.5, 2.),
        ("trap_dydfst_s_4", "times", 3.5, 4.),
    ] {
        let list = node(template, "RoundBuffBlackboard", "_roundType");
        b.write(Some(&board), key, V::Number(value));
        assert!(b.run_actions(&list, Some(&event), BUFF, &mut s));
        assert_eq!(b.board(Some(&board)).number(key), Some(want));
    }
}

#[test]
fn kestrel_collects_mapped_packs_only_once_and_only_in_sandbox() {
    use crate::parts::mode::{Inputs, Sandbox};
    let list = node("rfalcn_t_2", "SandboxCollectPackedRes", "_target");
    let (mut b, id, _, mut s) = owner();
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    let mut sandbox = Sandbox::default();
    let key = b.character_data(id).member.card;
    sandbox.packed.insert(key, vec![1, 0, 0, 3]);
    let inputs = Inputs {
        sandbox: Some(sandbox),
        ..Default::default()
    };
    let inputs = Log::load(|log| inputs.bind(log, Path::new("data/gamedata"), 7, &[])).unwrap();
    b.running_game().inputs = inputs.into();
    let mut copy = b.clone();
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert!(!Sandbox::has_resource(&mut b, id, false));
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    assert!(Sandbox::has_resource(&mut copy, id, false));
    assert!(copy.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn tinman_random_delay_draws_with_a_missing_value_but_not_an_empty_name() {
    let mut raw = row("tinman_s_1[creator]", "AssignRandomValueToBB");
    let valid = checked_node(raw.clone(), "_targetKey");
    raw["_minValueKey"] = json!("");
    let empty = load(json!([raw])).unwrap();
    let (mut b, _, _, mut s) = owner();
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    b.write(h, "tinman_autochess_delay_max", V::Number(3.));
    let mut reference = b.clone();
    let expected = reference.random_imp().range_fp(Fp::from(0), Fp::from(3));
    assert!(!b.run_actions(&empty, h, BUFF, &mut s));
    assert!(!b.board(h).has("first_trigger_interval"));
    assert!(b.run_actions(&valid, h, BUFF, &mut s));
    assert_eq!(
        b.board(h).number("first_trigger_interval"),
        Some(expected.as_float())
    );
    assert_eq!(b.random_imp().next(), reference.random_imp().next());
}

#[test]
fn tinman_hit_requires_a_verified_literal_and_buff_owner() {
    let mut raw = row("tinman_s_2[buff]", "CreateEffectHookProjectileEffect");
    let list = checked_node(raw.clone(), "_targetType");
    let (mut b, _, _, mut s) = owner();
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    s.buff = None;
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    raw["_effectKey"] = json!("");
    let error = load(json!([raw])).unwrap_err().to_string();
    assert!(error.contains("_effectKey"), "{error}");
}

#[test]
fn gravel_grants_the_held_buff_only_for_a_matching_card_tag() {
    let mut raw = row("gravel_e_t_10", "CreateCardBuffFilterByTag");
    let yes = checked_node(raw.clone(), "_tag");
    raw["_tag"] = json!("other");
    let no = load(json!([raw])).unwrap();
    let (mut b, id, mut s) = w3_r3::deployed("char_237_gravel", 0, 3);
    let c = b.card_of(id).unwrap();
    let board = b.boards.insert(Blackboard::default());
    let before = b.card(c).buffs.len();
    assert!(b.run_actions(&no, Some(&board), BUFF, &mut s));
    assert_eq!(b.card(c).buffs.len(), before);
    assert!(b.run_actions(&yes, Some(&board), BUFF, &mut s));
    assert_eq!(b.card(c).buffs.len(), before + 1);
    assert_eq!(b.card(c).buffs.last().unwrap().source, s.buff);
    s.buff = None;
    assert!(!b.run_actions(&yes, Some(&board), BUFF, &mut s));
}

#[test]
fn buddy_requires_target_death_not_owner_death() {
    let list = node(
        "buddy[trigger_finish_audio]",
        "FilterByAbilityFinishReason",
        "_finishReason",
    );
    let (mut b, _, mut s) = values::with_skill();
    let a = s.ability.clone().unwrap();
    for (reason, want) in [
        (FinishReason::TargetDead, true),
        (FinishReason::OwnerDead, false),
    ] {
        b.ability_mut(&a).cast.reason = Some(reason);
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), want);
    }
    s.ability = None;
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn kormr_compares_only_the_standard_event_abilitys_spell_count() {
    let raw = row("kormr_t[attack]", "FilterAbilitySpellCnt");
    let count = raw["_compareValue"].as_f64().unwrap() as i32;
    let list = checked_node(raw, "_condType");
    let (mut b, _, mut s) = values::with_skill();
    let a = s.ability.clone().unwrap();
    let standard = |b: &mut Battle, value| {
        std::sync::Arc::make_mut(&mut b.ability_mut(&a).meta).standard = value
    };
    standard(&mut b, true);
    for (n, want) in [(count + 1, false), (count, true)] {
        b.ability_mut(&a).cast.spells = n;
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), want);
    }
    standard(&mut b, false);
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    s.ability = None;
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn strong_only_writes_the_attached_heal_for_positive_scaled_damage() {
    let list = node("strong_s_2", "AdvancedHealViaDamage", "_scaleKey");
    let (mut b, id, mut s) = w3_r3::deployed("char_272_strong", 1, 3);
    let heal = b.named_ability(id, "Heal").unwrap();
    let dest = b.ability(&heal).board.clone();
    let board = b.boards.insert(Blackboard::default());
    let p = ObjectPtr::new(&b, id);
    let info = AttackInfo::new(Fp::from(100), DamageType::Physical, Fp::from(1));
    s.modifier = Modifier::damage(Fp::from(80), &info, Some(p), p);
    b.write(Some(&dest), "value", V::Number(-1.));
    for (scale, want) in [(0., -1.), (0.25, 20.)] {
        b.write(Some(&board), "scale", V::Number(scale));
        assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
        assert_eq!(b.board(Some(&dest)).number("value"), Some(want));
    }
    s.modifier.cancel(CancelReason::Interrupt);
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
}

#[test]
fn caper_waits_for_return_not_the_first_touch_even_on_forced_search() {
    let (mut b, id, mut s) = w3_r3::deployed("char_4100_caper", 1, 4);
    let trigger = b.attack_trigger(id).unwrap();
    let attack = b.channel(id, Channel::Attack).unwrap();
    let skin = b.unit(id).skins[0].clone();
    let shot = (0..2400)
        .find_map(|_| {
            b.on_tick(|_, _| {});
            b.shots().into_iter().find(|p| {
                p.lock(&b)
                    .is_some_and(|i| b.shot_source(i) == Some(id) && !b.shot(i).only_graphic)
            })
        })
        .expect("Caper fired");
    let projectile = shot.lock(&b).unwrap();
    assert!(!b.shot(projectile).reached);
    assert_ne!(b.unit(id).skins[0], skin);
    assert!(!b.search_trigger(&trigger, true));

    // Only the already-reached flag distinguishes the two notifications (30BE69C).
    for returned in [false, true] {
        let mut copy = b.clone();
        copy.shot_mut(projectile).reached = returned;
        copy.emit(UnitEvent::ProjectileReached, id, Arg::Projectile(shot));
        assert_eq!(copy.search_trigger(&trigger, true), returned);
        assert_eq!(copy.unit(id).skins[0] == skin, returned);
    }

    // 313FC88: starting a new volley restores the skin without clearing outstanding shots.
    let mut next = b.clone();
    next.behaviours(&attack, |b, c, i| c.cast_start(b, &attack, i));
    assert_eq!(next.unit(id).skins[0], skin);
    assert!(!next.search_trigger(&trigger, true));
    assert_ne!(b.unit(id).skins[0], skin);

    let mut raw = row("caper_s_2", "ModifyBoomberangMaxCnt");
    let board = b.boards.insert(Blackboard::default());
    b.write(Some(&board), "cnt", V::Number(2.));
    for reset in [true, false] {
        raw["_reset"] = json!(reset);
        let list = checked_node(raw.clone(), "_reset");
        let mut copy = b.clone();
        assert!(copy.run_actions(&list, Some(&board), BUFF, &mut s));
        assert_eq!(copy.search_trigger(&trigger, true), !reset);
        copy.shot_mut(projectile).reached = true;
        copy.emit(UnitEvent::ProjectileReached, id, Arg::Projectile(shot));
        assert!(copy.search_trigger(&trigger, true));
    }
}

#[test]
fn wscoot_copies_from_the_live_trait_not_the_destination() {
    let raw = row("wscoot_e_002_tr", "ModifyBlackboardFromTrait");
    let key = raw["_fromBlackboardKeys"].as_str().unwrap();
    let list = checked_node(raw.clone(), "_targetType");
    let (mut b, id, mut s) = w3_r3::deployed("char_445_wscoot", 0, 3);
    let a = b.own_trait_ability(id).unwrap();
    let src = b.ability(&a).board.clone();
    let dst = b.boards.insert(Blackboard::default());
    let value = b.board(Some(&src)).number(key).unwrap();
    b.write(Some(&dst), key, V::Number(-1.));
    assert!(b.run_actions(&list, Some(&dst), BUFF, &mut s));
    assert_eq!(b.board(Some(&dst)).number(key), Some(value));
    b.remove_board_key(&src, key);
    assert!(!b.run_actions(&list, Some(&dst), BUFF, &mut s));
    assert_eq!(b.board(Some(&dst)).number(key), Some(value));
}

#[test]
fn wscoot_adds_miss_without_losing_an_earlier_block_immunity() {
    let mut raw = row("wscoot_sk2[mode]", "SetIgnoreCancelReasonMask");
    let field = "_ignoreCancelReasonMask";
    let miss = checked_node(raw.clone(), field);
    raw[field] = json!("NONE");
    let none = load(json!([raw])).unwrap();
    let (mut b, id, _, mut s) = owner();
    for (list, cancelled) in [(miss, false), (none, true)] {
        s.modifier = Modifier::hp(Fp::from(-1), ObjectPtr::new(&b, id));
        s.modifier.ignore_cancel = 1 << CancelReason::Blocked as u32;
        assert!(b.run_actions(&list, None, BUFF, &mut s));
        assert!(!s.modifier.cancel(CancelReason::Blocked));
        assert_eq!(s.modifier.cancel(CancelReason::Miss), cancelled);
    }
}
