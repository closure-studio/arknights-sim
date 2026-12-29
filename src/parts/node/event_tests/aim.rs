use super::*;
use crate::engine::{Attribute, Buff, ability::Channel};
use crate::entity::AbilityRef;

const AIM: &str = "lemuen_s2_aim_attack";
const EFFECT: &str = "lemuen_s2_aim_attack[effect]";

fn attack_buff(b: &mut Battle, id: InstanceId, s: &mut Snapshot) -> AbilityRef {
    let a = b.channel(id, Channel::Attack).unwrap();
    let parent = Buff {
        key: "aim".into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    s.buff = b.give_ability_buff(&a, id, &std::sync::Arc::new(parent.into()));
    a
}

#[test]
fn lemuen_overwrites_the_buff_attack_but_swire_merges_with_the_original_scale() {
    let reset = node(AIM, "ResetAbilityAtkScale", "_overwriteAtkScale");
    let restore = node(
        "orchd2_t_2[use_power]",
        "ResetAbilityAtkScale",
        "_defaultAtkScale",
    );
    let named = node("swire2_skill_3", "ResetAbilityAtkScale", "_abilityName");
    let (mut b, id, mut s) = values::with_skill();
    let h = b.boards.insert(Blackboard::default());
    assert!(!b.run_actions(&reset, Some(&h), BUFF, &mut s));
    let a = attack_buff(&mut b, id, &mut s);
    let hit = b.damage_node(&a).unwrap();
    let original = b.hit_state(&hit).scale;
    assert!(b.run_actions(&reset, Some(&h), BUFF, &mut s));
    assert_eq!(b.hit_state(&hit).scale, Fp::from(0));
    b.write(Some(&h), "curr_atk_scale", V::Number(3.));
    assert!(b.run_actions(&reset, Some(&h), BUFF, &mut s));
    assert_eq!(b.hit_state(&hit).scale, Fp::from(3));
    assert!(!b.run_actions(&named, Some(&h), BUFF, &mut s));
    std::sync::Arc::make_mut(&mut b.ability_mut(&a).meta).name = "named".into();
    b.write(Some(&h), "ability_name", V::String("named".into()));
    b.write(Some(&h), "atk_scale", V::Number(2.));
    assert!(b.run_actions(&named, Some(&h), BUFF, &mut s));
    assert_eq!(b.hit_state(&hit).scale, original * Fp::from(2));
    b.scale_attack(&a, Fp::from(3), true);
    assert!(b.run_actions(&restore, Some(&h), BUFF, &mut s));
    assert_eq!(b.hit_state(&hit).scale, original);
}

#[test]
fn lemuen_checks_even_dead_targets_against_current_scale_and_exact_defence() {
    let mut raw = row(AIM, "CheckAbilityDamageDeadly");
    let physical = checked_node(raw.clone(), "_damageType");
    raw["_damageType"] = json!("MAGICAL");
    let arts = checked_node(raw, "_sourceType");
    let (mut b, id, other, mut s) = owner();
    let a = attack_buff(&mut b, id, &mut s);
    b.ability_mut(&a).cast.targets.clear();
    assert!(!b.run_actions(&physical, None, BUFF, &mut s));
    let targets = vec![
        ObjectPtr::NULL,
        ObjectPtr::new(&b, id),
        ObjectPtr::new(&b, other),
    ];
    b.ability_mut(&a).cast.targets = targets;
    b.unit_mut(id).overwrite(Attribute::Atk, Fp::from(100));
    b.unit_mut(other).overwrite(Attribute::Def, Fp::from(30));
    b.unit_mut(other).hp = Fp::from(170);
    b.scale_attack(&a, Fp::from(2), true);
    assert!(b.run_actions(&physical, None, BUFF, &mut s));
    assert!(!b.run_actions(&arts, None, BUFF, &mut s));
    b.unit_mut(other).hp = Fp::from(170) + Fp::from_raw(1);
    assert!(!b.run_actions(&physical, None, BUFF, &mut s));
    b.unit_mut(other).hp = Fp::from(1);
    b.unit_mut(other).overwrite(Attribute::Def, Fp::from(201));
    assert!(!b.run_actions(&physical, None, BUFF, &mut s));
    b.unit_mut(other).hp = Fp::from(0);
    b.unit_mut(other).overwrite(Attribute::Def, Fp::from(200));
    assert!(b.run_actions(&physical, None, BUFF, &mut s));
}

#[test]
fn lemuen_turns_the_source_towards_the_mark_without_changing_body_direction() {
    let face = node(EFFECT, "FaceToTarget", "_force");
    let (mut b, id, other, mut s) = owner();
    let direction = b.unit(id).direction;
    let before = b.unit(id).face_to;
    b.unit_mut(id).fixed = true;
    assert!(b.run_actions(&face, None, BUFF, &mut s)); // The self buff needs no turn.
    assert_eq!(b.unit(id).face_to, before);
    s.buff = None;
    assert!(!b.run_actions(&face, None, BUFF, &mut s));
    s.buff = Some(attach(&mut b, other, id));
    assert!(b.run_actions(&face, None, BUFF, &mut s));
    assert_eq!(b.unit(id).face_to, (0., 1.));
    assert_eq!(b.unit(id).direction, direction);
}

#[test]
fn lemuen_interrupts_combat_only_while_blocking_and_gnosis_forces_attack() {
    let stop = node(EFFECT, "InterruptCharacterAttack", "_charFrom");
    let reset = node("gnosis_s_3", "InterruptCharacterAttack", "_resetCD");
    let clear = node(
        "jesca2_s_3[bomb]",
        "InterruptCharacterAttack",
        "_resetAndClearCD",
    );
    let (mut b, id, other, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, id, enemy));
    assert!(!b.run_actions(&stop, None, BUFF, &mut s));
    s.buff = Some(attach(&mut b, id, id));
    let attack = b.channel(id, Channel::Attack).unwrap();
    let combat = b.channel(other, Channel::Attack).unwrap();
    let mode = b.unit(id).mode;
    b.unit_mut(id).modes[mode].combat = None;
    b.hold(id, &[enemy]);
    assert!(!b.run_actions(&stop, None, BUFF, &mut s));
    b.ability_mut(&attack).cooldown.make_ready();
    assert!(b.run_actions(&reset, None, BUFF, &mut s));
    assert!(!b.ability(&attack).cooldown.ready());
    assert!(b.run_actions(&clear, None, BUFF, &mut s));
    assert!(b.ability(&attack).cooldown.ready());
    b.unit_mut(id).modes[mode].combat = Some(combat.clone());
    b.interrupt_ability(&combat);
    b.ability_mut(&combat).cooldown.make_ready();
    assert!(b.cast_on(&combat, Some(enemy), None, false));
    assert!(b.run_actions(&stop, None, BUFF, &mut s));
    assert_eq!(
        b.ability(&combat).cast.reason,
        Some(crate::entity::FinishReason::Interrupted)
    );
    b.hold(id, &[]);
    assert!(b.run_actions(&stop, None, BUFF, &mut s));
}

#[test]
fn a_line_requires_an_indexed_dynamic_emitter_not_just_an_effect() {
    let mut raw = row(EFFECT, "CreateLineEffect");
    let line = checked_node(raw.clone(), "_useHostAsTarget");
    let (mut b, id, other, mut s) = owner();
    s.buff = Some(attach(&mut b, other, id));
    assert!(b.run_actions(&line, None, BUFF, &mut s));
    raw["_useHostAsTarget"] = json!(true);
    let host = checked_node(raw.clone(), "_useTargetAsEffectSource");
    assert!(!b.run_actions(&host, None, BUFF, &mut s));
    raw["_useHostAsTarget"] = json!(false);
    raw["_effectKey"] = json!("lemuen_skill_02_crosshair_01");
    let plain = checked_node(raw.clone(), "_effectKey");
    assert!(!b.run_actions(&plain, None, BUFF, &mut s));
    raw["_effectKey"] = json!("");
    let dynamic = load(json!([raw])).unwrap();
    let h = b.boards.insert(Blackboard::default());
    assert!(!b.run_actions(&dynamic, Some(&h), BUFF, &mut s));
    b.write(
        Some(&h),
        "effect",
        V::String("lemuen_skill_02_trail_01".into()),
    );
    assert!(b.run_actions(&dynamic, Some(&h), BUFF, &mut s));
    raw["_effectKey"] = json!("not_indexed");
    let error = load(json!([raw])).unwrap_err().to_string();
    assert!(
        error.contains("effect_index.json") && error.contains("_effectKey"),
        "{error}"
    );

    // 321436C: the gem's whitelist replaces the trail with common_empty, which has no emitter.
    let data = crate::stage::GameData::open(Path::new("data")).unwrap();
    let run =
        crate::stage::Run::load(&data, "act35side_07", &LEVEL_INPUTS, &Default::default()).unwrap();
    let mut b = Battle::new(0);
    b.start_game(run.into());
    let (gem, _) = b
        .enemies()
        .find(|(_, e)| e.prefab_key() == "enemy_10009_sggem")
        .unwrap();
    let source = moving_enemy(&mut b);
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, gem, source));
    assert!(!b.run_actions(&line, None, BUFF, &mut s));
}

#[test]
fn lemuen_marks_cast_targets_even_at_zero_hp_and_ends_the_marks_with_the_parent() {
    let mut bad = row(AIM, "CreateBuffToCastedTargets");
    bad["_buffSource"] = json!("MISSING");
    let error = load(json!([bad])).unwrap_err().to_string();
    assert!(
        error.contains(FILE) && error.contains("_buffSource"),
        "{error}"
    );
    let loaded = templates(&[AIM, EFFECT, "empty"], &Blackboard::default()).unwrap();
    let start = loaded[AIM].lists[&crate::engine::BuffEvent::BuffStart].clone();
    let (mut b, id, other) = edited_neighbours(|run| run.templates.extend(loaded));
    let mut s = b.snapshot();
    let a = attack_buff(&mut b, id, &mut s);
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), "marker", V::Number(7.));
    let give = |b: &mut Battle, s: &mut Snapshot| {
        assert_eq!(b.run_node(&start, 2, true, Some(&h), BUFF, s), Some(false));
    };
    b.ability_mut(&a).cast.targets.clear();
    give(&mut b, &mut s);
    assert_eq!(b.enabled_buffs(other, EFFECT, By::Anyone).count(), 0);
    let enemy = moving_enemy(&mut b);
    let targets = vec![
        ObjectPtr::new(&b, other),
        ObjectPtr::NULL,
        ObjectPtr::new(&b, enemy),
    ];
    b.ability_mut(&a).cast.targets = targets;
    b.unit_mut(enemy).hp = Fp::from(0);
    assert!(!b.alive(enemy));
    give(&mut b, &mut s);
    b.write(Some(&h), "marker", V::Number(8.));
    for target in [other, enemy] {
        let mark = b
            .enabled_buffs(target, EFFECT, By::Only(Some(id)))
            .next()
            .unwrap();
        assert_eq!(b.buff_ability(mark).unwrap().lock(&b), Some(&a));
        assert_eq!(
            b.board(b.unit(target).buffs.board(mark.uid)).int("marker"),
            Some(7)
        );
    }
    assert!(b.remove_buff(s.buff.unwrap()));
    for target in [other, enemy] {
        assert_eq!(b.unfinished_buffs(target, EFFECT, By::Anyone).count(), 0);
    }
}

#[test]
fn lemuen_second_skill_enters_its_board_selected_aim_mode() {
    let (mut b, id, _) = w3_r3::deployed("char_4193_lemuen", 1, 4);
    assert_ne!(b.unit(id).mode, 2);
    let sp = &mut b.unit_mut(id).sp;
    sp.set(Fp::from(sp.max));
    assert!(b.cast_skill(id, false));
    for _ in 0..30 {
        b.on_tick(|_, _| {});
        assert!(b.game().unwrap().checked_result().unwrap().is_none());
    }
    assert_eq!(b.unit(id).mode, 2);
}
