use super::*;
use crate::parts::effect::Index;
use crate::read::Field;

// Keep the real keys; make exactly the indicated creations observable in the trivial stream.
fn draws(b: &mut BattleController, keys: &[&str]) {
    let file = Path::new("prefab_data/actions/effect_index.json");
    let mut raw: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    for key in keys {
        let steps = &mut raw["effects"][key];
        assert_eq!(*steps, json!([]), "{key}");
        *steps = json!([{"$type":"EmitterRandomGroup", "_dontCheckOwner":true,
            "_useMainEffectPos":false,"_selfExcluded":true,"_effectPickFrom":["common_empty", "common_empty"]}]);
    }
    let index = Log::load(|log| Index::read(Field::root(log, file, &raw))).unwrap();
    Arc::make_mut(&mut b.running_game().run).effects = Some(Arc::new(index));
}

#[test]
fn a_channel_restarts_on_first_attack_and_unregisters_its_checkpoint() {
    let from = (Skill, "skchr_huang_3", "ChannelingMeleeAttack");
    let (mut b, id, target) = both();
    SHIPPED.ability(from.0, from.1, from.2).unwrap();
    let mut own = Shipped::open();
    // The host fixture doesn't have the skill's separate damage buff template.
    own.drop(from.0, from.1, "BuffDuringCasting");
    let a = attach_of(&own, &mut b, id, from, &[("duration", 5.)]);
    draws(
        &mut b,
        &[
            "huang_skill_03_start_01",
            "huang_skill_03_start_02",
            "huang_skill_03_range",
            "huang_skill_03_end",
        ],
    );
    for first in [true, false, true] {
        b.ability_mut(&a).cooldown.make_ready();
        let before = b.random_trivial().drawn;
        assert!(b.cast_on(&a, Some(target), None, first));
        assert_eq!(b.ability(&a).cast.duration, Fp::from(5));
        assert_eq!(b.random_trivial().drawn - before, if first { 2 } else { 0 });
        b.emit(UnitEvent::AttackCheckpoint, id, Arg::Nothing);
        assert_eq!(b.random_trivial().drawn - before, if first { 4 } else { 2 });
        assert!(b.interrupt_ability(&a));
        assert!(!b.ability(&a).cast.active);
    }
    b.detach_ability(&a);
    let before = b.random_trivial().drawn;
    b.emit(UnitEvent::AttackCheckpoint, id, Arg::Nothing);
    assert_eq!(b.random_trivial().drawn, before);
    spells::refusal(
        from,
        "ChannelingEffectGroupEmitter",
        "_extraEventGroup",
        json!([[9, "", 3, 0]]),
    );
}

#[test]
fn a_tile_effect_does_not_spend_its_once_without_a_selector() {
    let from = (Skill, "skchr_ifrit_3", "ChannelingMeleeAttack");
    let (mut b, id, _) = both();
    SHIPPED.ability(from.0, from.1, from.2).unwrap();
    let mut own = Shipped::open();
    own.drop(from.0, from.1, "BuffDuringCasting");
    let a = attach_of(&own, &mut b, id, from, &[("duration", 5.)]);
    draws(&mut b, &["ifrit_skill_03_range"]);
    b.ability_mut(&a).range.id = Some("x-5".into());
    let s = b.ability_mut(&a).selector.take().unwrap();
    b.reset_selector(&s, &b.targeting(&a), None);
    let tiles = 5;
    let before = b.random_trivial().drawn;
    b.ability_event(&a, AbilityEvent::SpellOn);
    assert_eq!(b.random_trivial().drawn, before);
    b.ability_mut(&a).selector = Some(s);
    for n in 1..=2 {
        if n == 2 {
            b.behaviours(&a, |b, c, i| c.cast_start(b, &a, i));
        }
        b.ability_event(&a, AbilityEvent::SpellOn);
        b.ability_event(&a, AbilityEvent::AttackFinish);
        b.ability_event(&a, AbilityEvent::SpellOn);
        assert_eq!((b.random_trivial().drawn - before) as usize, n * tiles);
    }
    spells::refusal(
        from,
        "RangeEffectEmitter",
        "_playCastEffectOnEvent",
        json!(9),
    );
}

#[test]
fn mode_is_checked_again_at_the_hit_not_cached_at_cast_start() {
    let from = (Skill, "skchr_judge_1", "MeleeAttack");
    let (mut b, id, target) = both();
    let a = attach(&mut b, id, from, &[]);
    draws(
        &mut b,
        &["judge_skill_01_hit_02", "judge_attack_start_01_down"],
    );
    let before = b.random_trivial().drawn;
    let modes = &mut Arc::make_mut(&mut b.unit_mut(id).combat).modes;
    let mut second = modes[0].clone();
    second.path_id += 1;
    *modes = vec![modes[0].clone(), second, modes[0].clone()];
    let important = b.random_imp().drawn;
    for (mode, face, expected) in [
        (0, (1., 0.), 0),
        (0, (0., -1.), 1),
        (1, (0., -1.), 1),
        (2, (0., -1.), 2),
    ] {
        b.unit_mut(id).mode = mode;
        b.unit_mut(id).face_to = face;
        b.behaviours(&a, |b, c, i| c.event(b, &a, i, AbilityEvent::CastStart));
        assert_eq!(b.random_trivial().drawn - before, expected);
    }
    for (mode, expected) in [(1, 3), (0, 3)] {
        b.unit_mut(id).mode = mode;
        b.behaviours(&a, |b, c, i| c.cast_on_target(b, &a, i, Some(target)));
        assert_eq!(b.random_trivial().drawn - before, expected);
    }
    assert_eq!(b.random_imp().drawn, important);
    spells::refusal(
        from,
        "UberEffectEmitterInCertainMode",
        "_activeMode",
        json!(-1),
    );
}
