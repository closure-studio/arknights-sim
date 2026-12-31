use super::*;
use crate::engine::{Attribute, Buff, ability::Channel};
use crate::entity::{AbilityRef, FinishReason, Registrant, Replaced};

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
    for (factor, expected) in [(2., original * Fp::from(2)), (-1., Fp::from(0))] {
        b.write(Some(&h), "atk_scale", V::Number(factor));
        assert!(b.run_actions(&named, Some(&h), BUFF, &mut s));
        assert_eq!(b.hit_state(&hit).scale, expected);
    }
    b.scale_attack(&a, Fp::from(3), true);
    assert!(b.run_actions(&restore, Some(&h), BUFF, &mut s));
    assert_eq!(b.hit_state(&hit).scale, original);
}

/// 32291A4, 2B6E530: a ProjectileToTileAbility is no AbstractBasicAttack, whatever it launches.
#[test]
fn a_projectile_to_a_tile_has_no_attack_scale_to_reset() {
    use crate::stage::{AssetKind::Character, prefab::shipped::Shipped};
    use std::sync::Arc;
    let restore = node(
        "orchd2_t_2[use_power]",
        "ResetAbilityAtkScale",
        "_defaultAtkScale",
    );
    let (mut b, id, _, mut s) = owner();
    let board = b.boards.insert(Blackboard::default());
    let attack = attack_buff(&mut b, id, &mut s);
    assert!(b.run_actions(&restore, Some(&board), BUFF, &mut s));
    let current = super::super::damage::current_unit_attack;
    assert_eq!(current(&b, id).as_ref(), Some(&attack));

    let found = Shipped::open()
        .ability(Character, "char_487_bobb", "ProjectileToTileAbility")
        .unwrap();
    b.unit_mut(id).searches = Arc::new(found.searches);
    b.set_up_searches(id);
    let thrown = b.make_abilities(id, &found.specs).pop().unwrap();
    let data = crate::entity::Assignment {
        family: crate::entity::Family::Attack,
        signal: None,
        range: crate::engine::RangeOptions {
            id: Some("x-6".into()),
            radius: -1.,
        },
        board: Arc::default(),
    };
    b.give_ability(&thrown, id, &data);
    b.attach_ability(&thrown, id, false);
    let mode = b.unit(id).mode;
    b.unit_mut(id).modes[mode].attack = Some(thrown.clone());
    assert_eq!(attack_buff(&mut b, id, &mut s), thrown);
    assert!(!b.run_actions(&restore, Some(&board), BUFF, &mut s));
    assert_eq!(current(&b, id), None);
}

#[test]
fn lemuen_checks_even_dead_targets_against_current_scale_and_exact_defence() {
    let physical = node(AIM, "CheckAbilityDamageDeadly", "_damageType");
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
    let absent = ("_sourceType", "MODIFIER_SOURCE");
    for (key, value) in [("_damageType", "MAGICAL"), absent] {
        let mut raw = row(AIM, "CheckAbilityDamageDeadly");
        raw[key] = json!(value);
        assert!(!b.run_actions(&checked_node(raw, key), None, BUFF, &mut s));
    }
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
    b.character_mut(other).tile.row += 1;
    assert!(b.run_actions(&face, None, BUFF, &mut s));
    assert_eq!(b.unit(id).face_to, (0., 2.));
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
        Some(FinishReason::Interrupted)
    );
    b.hold(id, &[]);
    assert!(b.run_actions(&stop, None, BUFF, &mut s));
}

// 2B5B0C0 / 2B5B280: both getters prefer the replacement.
#[test]
fn lemuen_interrupts_only_the_replacement_while_registered() {
    let stop = node(EFFECT, "InterruptCharacterAttack", "_charFrom");
    let (mut b, id, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    let original = b.channel(id, Channel::Attack).unwrap();
    let combat = b.unit(id).combat.clone();
    let mode = &combat.modes[b.unit(id).mode];
    let mut spec = combat.abilities[mode.attack.unwrap().0].clone();
    spec.active = true;
    let replacement = b.make_abilities(id, &[spec]).pop().unwrap();
    b.give_ability(&replacement, id, &mode.data);
    b.attach_ability(&replacement, id, false);
    for a in [&original, &replacement] {
        b.interrupt_ability(a);
        b.ability_mut(a).cooldown.make_ready();
        assert!(b.cast_on(a, Some(enemy), None, false));
    }
    let by_skill = Replaced {
        by: Registrant::Skill,
        ability: replacement.clone(),
        trigger: None,
        cancel_on_miss: false,
    };
    for (registered, held) in [(false, &[][..]), (true, &[][..]), (true, &[enemy][..])] {
        let mut b = b.clone();
        b.hold(id, held);
        let (stop_this, keep) = if registered {
            b.register_replacement(id, by_skill.clone());
            (&replacement, &original)
        } else {
            (&original, &replacement)
        };
        assert!(b.ability(stop_this).cast.active && b.ability(keep).cast.active);
        assert!(b.run_actions(&stop, None, BUFF, &mut s));
        assert!(!b.ability(stop_this).cast.active);
        assert_eq!(
            b.ability(stop_this).cast.reason,
            Some(FinishReason::Interrupted)
        );
        assert!(b.ability(keep).cast.active);
    }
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

    // 32145A8: Unit.FetchHost (slot 167) resolves summoned enemy hosts too (2B7FE50).
    let loaded = templates(&["entlec_effect"], &Blackboard::default()).unwrap();
    let entlec = loaded["entlec_effect"].lists[&crate::engine::BuffEvent::BuffStart].clone();
    let (mut b, caster, host) = edited_neighbours(|run| run.templates.extend(loaded));
    let child = moving_enemy(&mut b);
    b.enemy_mut(child).host_uid = b.instance_uid(host);
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, child, caster));
    for summoned in [false, true] {
        b.enemy_mut(child).options.summon = summoned;
        assert_eq!(b.run_actions(&entlec, None, BUFF, &mut s), summoned);
    }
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
fn lemuen_second_skill_aims_until_the_shot_is_lethal_or_the_mark_disappears() {
    let (mut b, id, _) = w3_r3::deployed("char_4193_lemuen", 1, 4);
    assert_ne!(b.unit(id).mode, 2);
    let sp = &mut b.unit_mut(id).sp;
    sp.set(Fp::from(sp.max));
    assert!(b.cast_skill(id, false));
    let tick = |b: &mut Battle| {
        b.on_tick(|_, _| {});
        assert!(b.game().unwrap().checked_result().unwrap().is_none());
    };
    for _ in 0..30 {
        tick(&mut b);
    }
    assert_eq!(b.unit(id).mode, 2);

    // Keep ordinary shots out of the way until the talent has marked the first enemy.
    let attack = b.channel(id, Channel::Attack).unwrap();
    b.ability_mut(&attack).cooldown.remaining = Fp::from(30);
    let target = moving_enemy(&mut b);
    // 2B4C09C: the talent's level mask admits only elites and bosses.
    b.enemy_mut(target).level_type = 1;
    b.overwrite_raw(target, Attribute::MoveSpeed, Fp::from(0), true);
    b.set_position(target, (5., 2.));
    let by = By::Only(Some(id));
    let wanted = |b: &Battle| b.enabled_buffs(target, "char_lemuen_range_aim", by).next();
    assert!(wanted(&b).is_none());
    for _ in 0..450 {
        tick(&mut b);
        if wanted(&b).is_some() {
            break;
        }
    }
    assert!(wanted(&b).is_some());
    assert!(b.enabled_buffs(target, EFFECT, by).next().is_none());
    let board = &b.skill(id).board;
    let base = board.number("attack@main_atk_scale").unwrap();
    let raised = Fp::from_float(base + board.number("attack@ex_atk_scale").unwrap());
    let power = b.unit(id).atk() * raised;
    let lethal = power - b.unit(target).get(Attribute::Def);
    b.overwrite_raw(target, Attribute::MaxHp, lethal, true);
    b.unit_mut(target).hp = lethal;
    b.ability_mut(&attack).cooldown.make_ready();
    b.unit_mut(id).fixed = true;
    assert!(b.search_attack(id));
    assert!(b.start_channel(id, Channel::Attack, true));
    let mark = b.enabled_buffs(target, EFFECT, by).next().unwrap();
    let aim = b.buff_ability(mark).unwrap().lock(&b).unwrap().clone();
    let hit = b.damage_node(&aim).unwrap();
    assert_eq!(b.hit_state(&hit).scale, Fp::from_float(base));
    let (x, y) = b.enemy(target).map_position();
    assert_eq!(b.unit(id).face_to, (x - 5., y - 4.));
    assert!(b.ability(&attack).cast.active && b.ability(&aim).cast.active);

    let mut gone = b.clone();
    gone.set_disappeared(target, true);
    for a in [&attack, &aim] {
        assert!(!gone.ability(a).cast.active);
        assert_eq!(gone.ability(a).cast.reason, Some(FinishReason::Interrupted));
    }

    // 3229760: the first check raises the scale, the next one sees lethal damage at equality.
    tick(&mut b);
    assert_eq!(b.hit_state(&hit).scale, raised);
    assert!(b.ability(&aim).cast.active && !b.ability(&aim).cast.attack_finished);
    for _ in 0..60 {
        tick(&mut b);
        if !b.alive(target) {
            break;
        }
    }
    assert_eq!(b.hit_state(&hit).scale, raised);
    assert!(b.ability(&aim).cast.attack_finished);
    assert_eq!(b.ability(&aim).cast.spells, 1);
    let board = b.board(Some(&b.ability(&aim).board));
    assert_eq!(board.number("current_value"), Some(power.as_float()));
    assert!(!b.alive(target));
}
