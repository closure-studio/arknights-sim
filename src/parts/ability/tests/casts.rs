//! What an ability gives or changes as it is attached or cast.
use super::checks::changed;
use super::*;

type From<'a> = (AssetKind, &'a str, &'a str);

/// The shipped data with an ability that takes whom it is cast on, wherever that is.
pub(super) fn direct(from: From<'_>) -> Shipped {
    let fields = [
        ("_selector", json!([0, 0])),
        ("_alwaysIncludeTarget", json!(1)),
    ];
    changed(from, from.2, &fields)
}
/// A cast on this target up to its hit, after whatever cast still runs.
pub(super) fn strike(b: &mut BattleController, a: &AbilityRef, target: InstanceId) {
    b.interrupt_ability(a);
    cast(b, a, target);
    let id = b.ability_owner(a);
    b.emit(UnitEvent::Attack, id, Arg::Nothing);
    frames(b, 1);
}
#[test]
fn b3_sgrobh_repeats_a_sole_target_only_when_requested() {
    let from = (Enemy, "enemy_10018_sgrobh", "DuoRangedAttack");
    let twice = changed(from, from.2, &[("_lastTargetDuoAttack", json!(1))]);
    let multi = changed(
        from,
        from.2,
        &[
            ("_multiProjectilePerTarget", json!(2)),
            ("_multiProjectileMountPointTypes", json!([5])),
        ],
    );
    let (b, target, owner) = two();
    for (shipped, mounts) in [
        (&*SHIPPED, &[2][..]),
        (&twice, &[2, 5]),
        (&multi, &[2, 5, 5]),
    ] {
        let mut b = b.clone();
        let a = attach_of(shipped, &mut b, owner, from, &[]);
        let ptr = ObjectPtr::new(&b, target);
        b.ability_mut(&a).cast.targets = vec![ptr];
        let before = b.shots();
        let effects = b.ability_effects(&a);
        assert!(b.cast_on_targets(&a, &effects));
        let shots: Vec<_> = b
            .shots()
            .into_iter()
            .filter(|p| !before.contains(p))
            .collect();
        assert_eq!(shots.len(), mounts.len());
        for (p, &mount) in shots.into_iter().zip(mounts) {
            let projectile = p.lock(&b).unwrap();
            let index = b.shot(projectile).movement.unwrap();
            let motion: &crate::parts::projectile::movement::Motion =
                b.shot_part(crate::entity::PartRef { projectile, index });
            assert_eq!(motion.origin, b.mount_point(owner, MountKind(mount)));
        }
    }
}

#[test]
fn lrwzrd_uses_the_first_target_or_the_owners_facing_and_interrupts_the_beam() {
    use crate::entity::FinishReason;
    let from = (Enemy, "enemy_1429_lrwzrd", "LrwzrdRangedAttack");
    let facing = changed(from, from.2, &[("_useOwnerDirection", json!(1))]);
    let (b, target, owner) = both();
    for (shipped, key) in [
        (&*SHIPPED, "projectile_enemy_lrwzrd_right"),
        (&facing, "projectile_enemy_lrwzrd_up"),
    ] {
        let mut b = b.clone();
        let [x, y, _] = b.root_position(target);
        b.force_position(owner, (x - 1., y));
        b.unit_mut(owner).face_to = (0., 1.);
        let a = attach_of(shipped, &mut b, owner, from, &[]);
        let effects = b.ability_effects(&a);
        let before = b.shots();
        assert!(!b.cast_on_targets(&a, &effects));
        assert_eq!(b.shots(), before);
        b.ability_mut(&a).cast.targets = vec![ObjectPtr::new(&b, target)];
        assert!(!b.cast_on_targets(&a, &effects));
        let p = b.shots().into_iter().find(|p| !before.contains(p)).unwrap();
        let shot = p.lock(&b).unwrap();
        assert_eq!(&*b.shot(shot).data.key, key);
        assert!(b.shot_target(shot).is_none());
        b.common_tick_shot(shot, crate::engine::FIXED_DELTA_TIME_FP);
        assert!(b.shot(shot).reached);
        let end = if key.ends_with("right") {
            ((b.stage().map.width - 1) as f32, y)
        } else {
            (x - 1., 0.)
        };
        let [u, v, _] = b.shot(shot).position;
        assert_eq!((u, v), end);
        b.cast_end(&a, FinishReason::Normal);
        assert!(p.lock(&b).is_none_or(|id| b.shot(id).stopped));
    }
}

#[test]
fn b3_cbsisy_fires_up_down_right_left_without_cast_targets() {
    let from = (Enemy, "enemy_1331_cbsisy", "CrossRangedAttack");
    let eight = changed(from, from.2, &[("_useEightDirections", json!(1))]);
    let (b, _, owner) = both();
    for (shipped, count) in [(&*SHIPPED, 4), (&eight, 8)] {
        let mut b = b.clone();
        let a = attach_of(shipped, &mut b, owner, from, &[]);
        let before = b.shots();
        let effects = b.ability_effects(&a);
        assert!(!b.cast_on_targets(&a, &effects));
        let shots: Vec<_> = b
            .shots()
            .into_iter()
            .filter(|p| !before.contains(p))
            .collect();
        assert_eq!(shots.len(), count);
        for (ptr, i) in shots.iter().zip([0, 2, 1, 3]) {
            let projectile = ptr.lock(&b).unwrap();
            let index = b.shot(projectile).movement.unwrap();
            let motion: &crate::parts::projectile::movement::Motion =
                b.shot_part(crate::entity::PartRef { projectile, index });
            let (x, y) = crate::math::DIRECTIONS[i];
            assert_eq!(motion.direction, [x, y, 0.]);
        }
    }
}

#[test]
fn b3_murad_fires_at_the_input_even_without_a_live_target() {
    let (b, target, owner) = two();
    let from = (Enemy, "enemy_10211_murad", "NoTargetRangedAttack");
    for alive in [false, true] {
        let mut b = b.clone();
        let a = attach(
            &mut b,
            owner,
            from,
            &[("projectileNum", 2.), ("startAngle", 0.), ("endAngle", 90.)],
        );
        b.ability_mut(&a).cast.targets = vec![ObjectPtr::new(&b, target)];
        if !alive {
            b.unit_mut(target).hp = Fp::from(0);
        }
        let before = b.shots();
        let effects = b.ability_effects(&a);
        assert_eq!(b.cast_on_targets(&a, &effects), alive);
        let shots: Vec<_> = b
            .shots()
            .into_iter()
            .filter(|p| !before.contains(p))
            .map(|p| p.lock(&b).unwrap())
            .collect();
        assert_eq!(shots.len(), 2);
        let [first, second] = [shots[0], shots[1]];
        let [x, y, z] = b.shot(first).position;
        assert_eq!(b.shot(second).position, [x, y, z]);
        assert!(b.shot(first).trace.is_none());
        assert_eq!(b.unit(owner).direction, 2);
        for id in [first, second] {
            b.common_tick_shot(id, crate::engine::FIXED_DELTA_TIME_FP);
        }
        assert_eq!(b.shot(first).position, [x, crate::math::round4(y - 0.2), z]);
        assert_eq!(
            b.shot(second).position,
            [crate::math::round4(x + 0.2), y, z]
        );
        assert_eq!(b.shot(second).facing, (1., 0.));
    }
}

/// 3116640, 26B8798: an attack already playing slows in place, but never catches up.
#[test]
fn mounted_oneshot_retimes_only_a_slowing_cast() {
    let from = (Character, "char_4077_palico", "AbilityParallelGroup");
    let class = "ThreePartOneshotAnimation";
    let fix = "_fixAnimWhenCooldownSlow";
    for enabled in [true, false] {
        let without;
        let shipped = if enabled {
            &*SHIPPED
        } else {
            without = changed(from, class, &[(fix, json!(0))]);
            &without
        };
        let (mut b, id, target) = both();
        b.unit_mut(id).clips = Shipped::clips(from.1);
        let group = attach_of(shipped, &mut b, id, from, &[]);
        let a = b.ability(&group).children[1].0.clone();
        cast(&mut b, &a, target);
        let play = b.unit(id).playback.as_ref().unwrap();
        assert_eq!(play.face.name.as_ref(), "Attack_Loop");
        let speed = play.speed;
        let marker = play.face.markers[0].0;
        b.tick_animation(id, marker * 0.5 / speed);
        let elapsed = b.unit(id).playback.as_ref().unwrap().elapsed;
        let period = b.unit(id).get(Attribute::BaseAttackTime);
        b.overwrite_raw(id, Attribute::BaseAttackTime, period * Fp::from(2), true);
        let play = b.unit(id).playback.as_ref().unwrap();
        assert_eq!(play.elapsed, elapsed);
        assert_eq!(play.speed, if enabled { speed * 0.5 } else { speed });
        b.overwrite_raw(id, Attribute::BaseAttackTime, period, true);
        let before = b.ability(&a).cast.attack_events;
        b.tick_animation(id, marker * 0.75 / speed);
        assert_eq!(
            b.ability(&a).cast.attack_events - before,
            if enabled { 0 } else { 1 }
        );
        b.tick_animation(id, marker * 0.5 / speed);
        assert_eq!(b.ability(&a).cast.attack_events - before, 1);
        b.interrupt_ability(&a);
        b.detach_ability(&a);
    }
    let bad = changed(from, class, &[(fix, json!(2))]);
    let error = bad.ability(from.0, from.1, from.2).err().unwrap();
    assert!(error.to_string().contains(fix), "{error}");
}

/// 3136A6C, 3136E14, 31375A4: the loop survives interruption but not reattachment.
#[test]
fn emitter_advances_only_on_a_matching_cast() {
    let from = (Enemy, "enemy_2046_smwar", "MeleeAttack");
    let (mut b, id, target) = both();
    b.unit_mut(id).clips = Shipped::clips(from.1);
    let a = attach(&mut b, id, from, &[]);
    let count = b.random_imp().drawn;
    for name in ["Attack_A", "Attack_B", "Attack_A"] {
        cast(&mut b, &a, target);
        assert_eq!(
            b.unit(id).playback.as_ref().unwrap().face.name.as_ref(),
            name
        );
        b.interrupt_ability(&a);
    }
    b.detach_ability(&a);
    b.attach_ability(&a, id, false);
    cast(&mut b, &a, target);
    assert_eq!(
        b.unit(id).playback.as_ref().unwrap().face.name.as_ref(),
        "Attack_A"
    );
    assert_eq!(b.random_imp().drawn, count);
}

/// 30196CC precedes 3136EE4. Attack is the key, Attack_1 the first raw timeline.
#[test]
fn emitter_draws_after_hit_rate_and_compares_keys_not_raw_names() {
    let from = (Enemy, "enemy_5076_izdoc", "MeleeAttack");
    let class = "UberAnimationEffectEmitter";
    let (mut b, id, target) = both();
    b.unit_mut(id).clips = Shipped::clips(from.1);
    b.overwrite_raw(id, Attribute::HitratePhysical, Fp::from_float(0.5), true);
    let a = attach(&mut b, id, from, &[]);
    let mut expected = b.random_imp().clone();
    let trivial = b.random_trivial().drawn;
    for _ in 0..6 {
        let miss = !expected.dice(0.5).hit;
        let index = expected.range_int(0, 3) as usize;
        cast(&mut b, &a, target);
        assert_eq!(b.ability(&a).missed, miss);
        assert_eq!(
            b.unit(id).playback.as_ref().unwrap().face.name.as_ref(),
            ["Attack_2", "Attack_3", "Attack_1"][index]
        );
        b.interrupt_ability(&a);
        assert_eq!(b.random_imp().drawn, expected.drawn);
        assert_eq!(b.random_trivial().drawn, trivial);
    }
    b.overwrite_raw(id, Attribute::HitratePhysical, Fp::from(1), true);
    for (field, value, name) in [
        ("_sourceAnimKey", json!("Attack_1"), "Attack_1"),
        ("_replaceGroup", json!([]), "Attack_1"),
        ("_replaceGroup", json!([["Attack_3", [], []]]), "Attack_3"),
    ] {
        let own = changed(from, class, &[(field, value)]);
        let a = attach_of(&own, &mut b, id, from, &[]);
        cast(&mut b, &a, target);
        assert_eq!(
            b.unit(id).playback.as_ref().unwrap().face.name.as_ref(),
            name
        );
        b.interrupt_ability(&a);
        assert_eq!(b.random_imp().drawn, expected.drawn);
    }
    for (field, value) in [
        ("_loopType", 2),
        ("_convertCastEndToAttachFinish", 1),
        ("_recalculatePlaybackSpeed", 1),
    ] {
        let own = changed(from, class, &[(field, json!(value))]);
        let bad = own.ability(from.0, from.1, from.2).err().unwrap();
        assert!(bad.to_string().contains(field), "{bad}");
    }
}

/// 301CDC8, 29D28FC: defense is applied once; only the first segment counts for hit SP.
#[test]
fn split_melee_reuses_the_first_modifier_until_the_next_cast() {
    let from = (Character, "char_237_gravel", "MultiMeleeAttack");
    let unsplit = changed(from, from.2, &[("_splitDamage", json!(0))]);
    let extra = changed(from, from.2, &[("_extraDamageType", json!(3))]);
    for (own, expected) in [
        (&*SHIPPED, &[(30, false), (30, true), (40, false)][..]),
        (&unsplit, &[(60, false), (80, false), (80, false)]),
        (
            &extra,
            &[
                (100, false),
                (30, false),
                (100, false),
                (30, true),
                (100, false),
                (40, false),
            ],
        ),
    ] {
        let (mut b, id, target) = both();
        b.overwrite_raw(id, Attribute::Atk, Fp::from(100), true);
        b.overwrite_raw(target, Attribute::Def, Fp::from(40), true);
        let a = attach_of(own, &mut b, id, from, &[]);
        let hits = Arc::new(Mutex::new(Vec::new()));
        let seen = hits.clone();
        let listener: Listener = Arc::new(move |_, (_, arg)| {
            if let Arg::Modifier(m) = arg {
                seen.lock().unwrap().push((m.value(), m.ignore_for_sp));
            }
        });
        b.unit_mut(target)
            .events
            .listen(UnitEvent::TakeDamage, false, &listener);
        strike(&mut b, &a, target);
        b.overwrite_raw(target, Attribute::Def, Fp::from(20), true);
        b.emit(UnitEvent::Attack, id, Arg::Nothing);
        frames(&mut b, 1);
        strike(&mut b, &a, target);
        let expected: Vec<_> = expected
            .iter()
            .map(|&(n, skip)| (Fp::from(n), skip))
            .collect();
        assert_eq!(*hits.lock().unwrap(), expected);
    }
}

/// 301C1E8, 29D2A04: reattaching binds the new node, but the divisor is from the first attach.
#[test]
fn split_melee_calculates_a_new_target_even_on_a_later_segment() {
    let from = (Character, "char_237_gravel", "MultiMeleeAttack");
    let (mut b, _, [_, _, first, other]) = crowd();
    let id = b.operators().next().unwrap().0;
    let a = attach(&mut b, id, from, &[("times", 3.)]);
    b.detach_ability(&a);
    b.give_ability(&a, id, &data(&[("atk_scale", 2.)]));
    b.attach_ability(&a, id, false);
    b.overwrite_raw(id, Attribute::Atk, Fp::from(60), true);
    b.overwrite_raw(first, Attribute::Def, Fp::from(30), true);
    b.overwrite_raw(other, Attribute::Def, Fp::from(60), true);
    strike(&mut b, &a, first);
    let before = b.unit(other).hp;
    let ptr = ObjectPtr::new(&b, other);
    b.ability_mut(&a).cast.targets.push(ptr);
    b.emit(UnitEvent::Attack, id, Arg::Nothing);
    frames(&mut b, 1);
    assert_eq!(before - b.unit(other).hp, Fp::from(20));
}

#[test]
fn split_attacks_refuse_bad_counts_and_flags() {
    let melee = (Character, "char_237_gravel", "MultiMeleeAttack");
    let ranged = (Enemy, "enemy_1586_suiy", "MultiRangedAttack");
    for (from, field, value) in [
        (melee, "_additionalTimes", -1),
        (melee, "_additionalTimes", i32::MAX),
        (melee, "_splitDamage", 2),
        (melee, "_allowNoTarget", 1),
        (melee, "_selectTargetSource", 0),
        (ranged, "_splitDamage", 2),
    ] {
        let own = changed(from, from.2, &[(field, json!(value))]);
        let bad = own.ability(from.0, from.1, from.2).err().unwrap();
        assert!(bad.to_string().contains(field), "{bad}");
    }
}

fn attack_speed(b: &BattleController, id: InstanceId) -> Fp {
    b.unit(id).get(Attribute::AttackSpeed)
}

/// 30ABD90–30ABE10: a replacement can sit detached while its owner gains attack speed.
#[test]
fn selectable_borrows_the_child_clock_at_attach() {
    let (mut b, id, _) = both();
    let from = (Character, "char_493_firwhl", "AbilitySelectableGroup");
    let group = attach(&mut b, id, from, &[]);
    let old = b.cooldown(&group);
    b.detach_ability(&group);
    b.overwrite_raw(id, Attribute::AttackSpeed, Fp::from(150), true);
    let child = b.ability(&group).children[0].0.clone();
    assert_ne!(b.cooldown(&child), old);
    assert_eq!(b.cooldown(&group), old);
    b.attach_ability(&group, id, false);
    b.reset_cooldown(&group, true);
    assert_eq!(b.ability(&group).cooldown.remaining, b.cooldown(&child));
}

#[test]
fn fuze_rejects_a_sixth_shot_or_an_unknown_launch_effect() {
    let from = (Skill, "skchr_fuze_2", "FuzeSkill2RangedAttack");
    super::spells::refusal(from, from.2, "_additionalTimes", json!(5));
    super::spells::refusal(from, from.2, "_effectKey", json!("missing-effect"));
}

/// 30AB660 precedes 30AB694: the cast sees the old clock, the reset borrows the new one.
#[test]
fn selectable_starts_before_synchronizing_the_reload_clock() {
    let mut battle = super::funnels::posted("char_4104_coldst", 2, 0, ((4, 5), 2));
    frames(&mut battle, 45);
    let id = battle.operators().next().unwrap().0;
    let group = battle
        .unit(id)
        .parts
        .iter()
        .find(|a| battle.ability(a).name == "AbilitySelectableGroup" && battle.ability(a).attached)
        .unwrap()
        .clone();
    let ta = crate::parts::node::calculation::trait_ability(&battle, id).unwrap();
    let board = battle.ability(&ta).board.clone();
    let reload = battle.ability(&group).children[2].0.clone();
    for (child, _) in battle.ability(&group).children.clone() {
        battle.reset_cooldown(&child, child != reload);
    }
    let before = battle.ability(&group).cooldown.period / Fp::from(2);
    battle.ability_mut(&group).cooldown.remaining = before;
    let periods = [0.5, -0.25].map(|interval| {
        let mut b = battle.clone();
        let interval = BlackboardValue::Number(interval);
        b.write(Some(&board), "reload_interval", interval);
        assert!(b.cast_direct(&group, None, false));
        assert!(b.ability(&reload).cast.active);
        let mut rows = b.trace().unwrap().iter().rev();
        let started = rows.find_map(|r| match &r.event {
            Event::Cast {
                class, cooldown, ..
            } if class == "AbilitySelectableGroup" => Some(*cooldown),
            _ => None,
        });
        assert_eq!(started, Some(before.raw_value()));
        assert_eq!(b.ability(&group).cooldown.remaining, b.cooldown(&reload));
        b.cooldown(&group)
    });
    assert_eq!(periods[0] - periods[1], Fp::from_float(0.75));
}

/// Reset clears the cursor (3065714); the first pick increments it before indexing (3066C24).
#[test]
fn loop_group_restarts_on_reattach_but_not_on_interrupt() {
    let (mut b, id, target) = both();
    let from = (Character, "char_2024_chyue", "AbilityRandomGroup");
    let group = attach(&mut b, id, from, &[]);
    let draws = b.random_imp().drawn;
    let pick = |b: &mut BattleController, expected: &str| {
        cast(b, &group, target);
        let active = b.ability(&group).children.iter().filter_map(|(child, _)| {
            let child = b.ability(child);
            child.cast.active.then_some(child.meta.name.as_ref())
        });
        assert_eq!(active.collect::<Vec<_>>(), [expected]);
        assert_eq!(b.random_imp().drawn, draws);
        assert!(b.interrupt_ability(&group));
    };
    pick(&mut b, "Attack_B");
    let mut kept = b.clone();
    b.detach_ability(&group);
    b.attach_ability(&group, id, false);
    pick(&mut kept, "Attack_A");
    pick(&mut b, "Attack_B");
}

/// 3065E18: every child once before one comes again, the last one left without a Range.
#[test]
fn a_group_that_takes_all_does_not_draw_for_the_last_one() {
    let (mut b, id, target) = both();
    let from = (Character, "char_2024_chyue", "AbilityRandomGroup");
    let fields = [
        ("_selectMethod", json!(0)),
        ("_selectAllAtLeastOnce", json!(1)),
    ];
    let group = attach_of(&changed(from, from.2, &fields), &mut b, id, from, &[]);
    let start = b.trace().unwrap().len();
    let picks = [0; 4].map(|_| {
        cast(&mut b, &group, target);
        let children = &b.ability(&group).children;
        let pick = children.iter().position(|(c, _)| b.ability(c).cast.active);
        assert!(b.interrupt_ability(&group));
        pick.unwrap()
    });
    assert!(picks[0] != picks[1] && picks[2] != picks[3], "{picks:?}");
    let rows = b.trace().unwrap()[start..].iter();
    let ranges = rows.filter_map(|r| match r.event {
        Event::Range { lo, hi, .. } => Some((lo, hi)),
        _ => None,
    });
    assert_eq!(ranges.collect::<Vec<_>>(), [(0, 2), (0, 2)]);
}

#[test]
fn uareap_excludes_before_the_limit_and_retries_only_when_empty() {
    let from = (Enemy, "enemy_10123_uareap", "MultiRangedAttack");
    let persistent = changed(
        from,
        "ExCludeCastTargetsWhenSucceeded",
        &[("_clearSelectorCacheWhenCastOnTarget", json!(0))],
    );
    for (shipped, clear) in [(&*SHIPPED, true), (&persistent, false)] {
        let (mut b, left, right) = two();
        frames(&mut b, 30); // The second operator was just deployed.
        let owner = b.enemies().next().unwrap().0;
        let a = attach_of(
            shipped,
            &mut b,
            owner,
            from,
            &[("range_radius", 100.), ("max_target", 1.)],
        );
        let s = b.ability_selector(&a).unwrap();
        let pick = |b: &mut BattleController| {
            let mut candidates = vec![left, right];
            b.selector(&s)
                .class
                .clone()
                .post_filter(b, &s, &mut candidates);
            candidates
        };
        let first = pick(&mut b)[0];
        let other = if first == left { right } else { left };
        let hit = |b: &mut BattleController, id| {
            b.behaviours(&a, |b, c, i| c.cast_on_target(b, &a, i, Some(id)))
        };
        hit(&mut b, first);
        assert_eq!(pick(&mut b), [other]);
        let mut next = b.clone();
        next.behaviours(&a, |b, c, i| c.cast_start(b, &a, i));
        assert_eq!(pick(&mut next), [if clear { first } else { other }]);
        hit(&mut b, other);
        assert!(pick(&mut b).is_empty());
        assert_eq!(b.find_targets(&s).unwrap().len(), 1);
        assert_eq!(pick(&mut b), [first]);
        hit(&mut b, first);
        assert_eq!(pick(&mut b), [other]);
    }
}

/// 311B2A8: enemy_8011_mcndog attacks faster, at most once, from its second cast on the same target on. A cast on
/// another one ends that.
#[test]
fn a_second_cast_on_the_same_target_gives_a_buff_until_it_changes() {
    let (mut b, first, second) = two();
    let id = b.enemies().next().unwrap().0;
    let from = (Enemy, "enemy_8011_mcndog", "MeleeAttack");
    let board = [("attack_speed", 10.), ("duration", 100.)];
    let a = attach_of(&direct(from), &mut b, id, from, &board);
    let start = attack_speed(&b, id);
    for (target, more) in [
        (first, 0),
        (first, 10),
        (first, 10),
        (second, 0),
        (second, 10),
        (first, 0),
    ] {
        strike(&mut b, &a, target);
        assert_eq!(attack_speed(&b, id) - start, Fp::from(more));
    }
}

const TO_TARGETS: &str = "BuffToCastTargets";
const DOROTH: From<'_> = (Skill, "sktok_doroth_2", "MeleeAttack");
const HELD: &str = "doroth_s_2[unmovable_2]";
/// The trap of char_4048_doroth with these fields, without the buff that waits for its host.
fn trap(fields: &[(&str, serde_json::Value)]) -> Shipped {
    let mut own = changed(DOROTH, TO_TARGETS, fields);
    own.set(
        DOROTH.0,
        DOROTH.1,
        ("BuffDuringCastingFixed", "_buffs"),
        json!([]),
    );
    own
}
/// It reaches every enemy and takes `most` of them.
fn attach_trap(own: &Shipped, b: &mut BattleController, id: InstanceId, most: f32) -> AbilityRef {
    let board = [
        ("max_target", most),
        ("duration", 100.),
        ("duration_2", 100.),
    ];
    let a = attach_of(own, b, id, DOROTH, &board);
    b.detach_ability(&a);
    let mut wide = data(&board);
    wide.range.radius = 100.;
    b.give_ability(&a, id, &wide);
    b.attach_ability(&a, id, false);
    a
}

/// 311997C, 3119A54 and 3119EA4: with `_extraCondition` 1 the buff is only for one that is left alone by `_postFilter`.
/// The nearest (11) are `max_target` of the board at most, but ALL (0) has no limit.
#[test]
fn a_buff_to_cast_targets_can_ask_for_a_lone_one() {
    for (lone, filter, most, given) in [
        (1, 11, 1., 1),
        (1, 11, 2., 0),
        (0, 11, 2., 2),
        (1, 0, 1., 0),
        (0, 0, 1., 4),
    ] {
        let own = trap(&[
            ("_extraCondition", json!(lone)),
            ("_postFilter", json!(filter)),
        ]);
        let (mut b, _, enemies) = crowd();
        let id = b.operators().next().unwrap().0;
        let a = attach_trap(&own, &mut b, id, most);
        strike(&mut b, &a, enemies[0]);
        assert_eq!(b.ability(&a).cast.targets.len(), 4);
        let held = enemies.iter().map(|&id| buffs(&b, id, HELD));
        assert_eq!(held.sum::<usize>(), given, "{lone} {filter} {most}");
    }
}

/// 3119D6C, 311A218 and 3119A54: `_clearBuffWhenChangeTarget` leaves the buff to the last target alone and takes it at
/// a detach. An interrupted cast takes it only with `_alsoClearBuffWhenCastInterrupted`.
#[test]
fn a_buff_to_cast_targets_moves_with_them() {
    for (moves, cut) in [(0, 0), (1, 0), (1, 1)] {
        let mut own = trap(&[
            ("_clearBuffWhenChangeTarget", json!(moves)),
            ("_alsoClearBuffWhenCastInterrupted", json!(cut)),
        ]);
        let (mut b, _, [one, other, ..]) = crowd();
        let id = b.operators().next().unwrap().0;
        own.set(
            DOROTH.0,
            DOROTH.1,
            ("MeleeAttack", "_selector"),
            json!([0, 0]),
        );
        own.set(
            DOROTH.0,
            DOROTH.1,
            ("MeleeAttack", "_alwaysIncludeTarget"),
            json!(1),
        );
        let a = attach_of(
            &own,
            &mut b,
            id,
            DOROTH,
            &[("duration", 100.), ("duration_2", 100.)],
        );
        let held = |b: &BattleController| [one, other].map(|id| buffs(b, id, HELD));
        strike(&mut b, &a, one);
        assert_eq!(held(&b), [1, 0]);
        b.interrupt_ability(&a);
        assert_eq!(held(&b), [1 - cut, 0]);
        strike(&mut b, &a, other);
        assert_eq!(held(&b), [1 - moves, 1]);
        b.detach_ability(&a);
        assert_eq!(held(&b), [1 - moves, 1 - moves]);
    }
}

/// 3118444, 3118744 and 31184AC: skchr_shining_2 writes `atk_scale` of the ATK and its share for each second of `duration`, at
/// the attach and again at the start of each cast.
#[test]
fn a_dynamic_variable_follows_the_attribute() {
    let heal = (Skill, "skchr_shining_2", "Heal");
    let mut own = direct(heal);
    own.set(heal.0, heal.1, ("Heal", "_activeBuffs"), json!([]));
    for (seconds, share) in [(5., Some(0.4)), (0., None)] {
        let (mut b, id, target) = two();
        let board = [("atk_scale", 2.), ("duration", seconds)];
        let a = attach_of(&own, &mut b, id, heal, &board);
        let written = |b: &BattleController| {
            let board = b.board(Some(&b.ability(&a).board));
            ["dynamic", "dynamic_spd"].map(|key| board.number(key))
        };
        let expected = |atk: Fp| {
            let value = |scale: f32| (atk * Fp::from_float(scale)).as_float();
            [Some(value(2.)), share.map(value)]
        };
        let near = |[a, b]: [Option<f32>; 2], [c, d]: [Option<f32>; 2]| {
            let same = |x: Option<f32>, y: Option<f32>| match (x, y) {
                (Some(x), Some(y)) => (x - y).abs() < 0.01,
                (x, y) => x == y,
            };
            same(a, c) && same(b, d)
        };
        let before = b.unit(id).atk();
        assert!(near(written(&b), expected(before)), "{:?}", written(&b));
        let fmout = (Character, "char_109_fmout", "PassiveOneOfBuffAbility");
        let own = changed(fmout, fmout.2, &[("_selectMethod", json!(2))]);
        let more = attach_of(&own, &mut b, id, fmout, &[("atk", 1.)]);
        b.detach_ability(&more);
        b.attach_ability(&more, id, false);
        assert_ne!(b.unit(id).atk(), before);
        assert!(near(written(&b), expected(before)));
        cast(&mut b, &a, target);
        assert!(near(written(&b), expected(b.unit(id).atk())));
    }
}

/// 31185FC and 31186F8 only convert the scale and a positive duration.
#[test]
fn a_dynamic_variable_checks_only_the_fp_inputs_it_reads() {
    let (kind, key, class) = (Skill, "skchr_shining_2", "Heal");
    let mut own = Shipped::open();
    let mut board = Blackboard::default();
    own.ability_on(kind, key, class, &board).unwrap();
    board.put("atk_scale", BlackboardValue::Number(2147483648.));
    let why = own.ability_on(kind, key, class, &board).err().unwrap();
    assert!(
        why.to_string()
            .contains("blackboard[atk_scale]: require binary32 within FP range"),
        "{why}"
    );
    own.set(
        kind,
        key,
        ("SetAttributeAsDynamicVar", "_scaleVar"),
        json!(""),
    );
    own.ability_on(kind, key, class, &board).unwrap();
}

#[test]
fn dynamic_speed_checks_the_projected_duration_only_when_positive() {
    let (kind, key, class) = (Skill, "skchr_shining_2", "Heal");
    // Isolate the behaviour's projected duration from the shield's own lifetime check.
    let own = changed(
        (kind, key, class),
        class,
        &[("_metadata", json!(["", "heal@"]))],
    );
    let mut board = Blackboard::default();
    board.put("heal@duration", BlackboardValue::Number(-2147483648.));
    own.ability_on(kind, key, class, &board).unwrap();
    board.put("heal@duration", BlackboardValue::Number(2147483648.));
    let why = own.ability_on(kind, key, class, &board).err().unwrap();
    assert!(
        why.to_string()
            .contains("blackboard[duration]: require binary32 within FP range"),
        "{why}"
    );
}

const PLATNM: From<'_> = (Character, "char_204_platnm", "RangedAttack");
const RESTED: &str = "UpdateAtkScaleByLastCastTime";
/// 314E500–314E57C read all four keys from the mode's attack board.
#[test]
fn a_resting_attack_checks_all_four_projected_fp_overrides() {
    use crate::read::{Field, Table};
    let (kind, key, class) = PLATNM;
    let file = Path::new("data/excel/character_table.json");
    let talent = Log::load(|log| {
        let row = Table::new(file.into()).get(log, key)?.unwrap();
        let values = &row["talents"][0]["candidates"][0]["blackboard"];
        Blackboard::read(&Field::root(log, file, values))
    })
    .unwrap();
    SHIPPED
        .ability_on(kind, key, class, &talent.attack())
        .unwrap();
    for field in ["min_delta", "max_delta", "min_atk_scale", "max_atk_scale"] {
        let mut board = talent.clone();
        let name = format!("attack@{field}");
        assert!(board.number(&name).is_some());
        board.put(&name, BlackboardValue::Number(2147483648.));
        let why = SHIPPED
            .ability_on(kind, key, class, &board.attack())
            .err()
            .unwrap();
        let reason = format!("blackboard[{field}]: require binary32 within FP range");
        assert!(why.to_string().contains(&reason), "{why}");
    }
}

/// 314E5C8 and 314E7C0: a shot of char_204_platnm takes 1.0 to 1.9 of the ATK after 1.0 to 2.5 s without a cast.
#[test]
fn a_shot_gains_with_the_time_since_the_last_cast() {
    for (rest, scale) in [(15, 1.), (30, 1.), (45, 1.3), (75, 1.9), (120, 1.9)] {
        let (mut b, a, target) = platnm(1);
        cast(&mut b, &a, target);
        // It has not shot yet. A flight would count as well.
        b.interrupt_ability(&a);
        rested(&mut b, &a, rest);
        let next = b.trace().unwrap().len();
        strike(&mut b, &a, target);
        assert_scale(&mut b, &a, target, next, scale);
    }
}
/// With `_createNewNodeEachTime` a shot in flight keeps its scale while the next cast already has another. Without it
/// both have the last one (314E8BC).
#[test]
fn a_shot_in_flight_keeps_the_scale_of_its_cast() {
    for (each, scale) in [(1, 1.9), (0, 1.)] {
        let (mut b, a, target) = platnm(each);
        rested(&mut b, &a, 90);
        let start = b.trace().unwrap().len();
        strike(&mut b, &a, target);
        b.interrupt_ability(&a);
        cast(&mut b, &a, target);
        assert_eq!(hit(&b, &a, target, start), None);
        assert_scale(&mut b, &a, target, start, scale);
    }
}
/// The one that is farthest from `id`. Among the enemies that is one which nobody else reaches.
pub(super) fn farthest<const N: usize>(
    b: &BattleController,
    id: InstanceId,
    units: [InstanceId; N],
) -> InstanceId {
    let (x, y) = b.ability_position(id);
    let far = |&unit: &InstanceId| {
        let (u, v) = b.ability_position(unit);
        (u - x).hypot(v - y)
    };
    let last = units.into_iter().max_by(|a, b| far(a).total_cmp(&far(b)));
    last.unwrap()
}
fn platnm(each: i32) -> (BattleController, AbilityRef, InstanceId) {
    let mut own = direct(PLATNM);
    own.set(
        PLATNM.0,
        PLATNM.1,
        (RESTED, "_createNewNodeEachTime"),
        json!(each),
    );
    let (mut b, _, enemies) = crowd();
    let id = b.operators().next().unwrap().0;
    let target = farthest(&b, id, enemies);
    let board = [
        ("min_delta", 1.),
        ("max_delta", 2.5),
        ("min_atk_scale", 1.),
        ("max_atk_scale", 1.9),
    ];
    let a = attach_of(&own, &mut b, id, PLATNM, &board);
    (b, a, target)
}
/// Time for the ability alone.
fn rested(b: &mut BattleController, a: &AbilityRef, count: u32) {
    let dt = b.delta_play_time_fp();
    (0..count).for_each(|_| b.tick_ability(a, dt));
}
/// The first damage that the owner does to `target` after the row `start` of the trace.
fn hit(b: &BattleController, a: &AbilityRef, target: InstanceId, start: usize) -> Option<Fp> {
    let (from, to) = (b.instance_uid(b.ability_owner(a)), b.instance_uid(target));
    b.trace().unwrap()[start..]
        .iter()
        .find_map(|row| match row.event {
            Event::Modify {
                uid,
                source,
                target_type: 0,
                amount,
                ..
            } if (uid, source) == (to, from) => Some(Fp::from_raw(amount)),
            _ => None,
        })
}
fn assert_scale(
    b: &mut BattleController,
    a: &AbilityRef,
    target: InstanceId,
    start: usize,
    scale: f32,
) {
    let (atk, def) = (
        b.unit(b.ability_owner(a)).atk(),
        b.unit(target).get(Attribute::Def),
    );
    let left = (0..60).find(|_| {
        let done = hit(b, a, target, start).is_some();
        if !done {
            frames(b, 1);
        }
        done
    });
    left.expect("it hits within two seconds");
    let amount = hit(b, a, target, start).unwrap().as_float();
    let expected = atk.as_float() * scale - def.as_float();
    assert!((amount - expected).abs() < 0.5, "{amount} {expected}");
}

/// 3017844: enemy_10037_cnvpcar kills itself with a cast that has no target.
#[test]
fn an_instant_ability_runs_its_actions_on_its_owner() {
    let from = (Enemy, "enemy_10037_cnvpcar", "InstantActionToOwnerAbility");
    let idle = changed(from, from.2, &[("_actions", json!(["[]", []]))]);
    for (shipped, alive) in [(&*SHIPPED, false), (&idle, true)] {
        let (mut b, _, id) = both();
        let a = attach_of(shipped, &mut b, id, from, &[]);
        assert!(b.alive(id));
        assert!(b.cast_at(&a, (0., 0.), None, false));
        frames(&mut b, 2);
        assert_eq!(b.alive(id), alive);
    }
}

/// 31B8E38: the actions of an ability mark who is in the range of its owner without a parent buff.
#[test]
fn an_ability_gives_buffs_in_range_without_a_buff() {
    let skadi = (Module, "skadi2_equip_2_2_p5", "InstantActionToOwnerAbility");
    let key = "skadi2_e_003_t_2[sp][mark]";
    for (range, marks) in [("x-5", 1), ("0-1", 0)] {
        let (mut b, id, near) = two();
        let a = attach(&mut b, id, skadi, &[]);
        let attack = b.unit(id).modes[0].attack.clone().unwrap();
        b.ability_mut(&attack).range.id = Some(range.into());
        assert!(b.cast_at(&a, (0., 0.), None, false));
        frames(&mut b, 2);
        assert_eq!((buffs(&b, near, key), buffs(&b, id, key)), (marks, 0));
    }
}

const ONE_OF: &str = "PassiveOneOfBuffAbility";
/// 3095F78: char_109_fmout draws one of three with randomImp.
#[test]
fn a_passive_can_draw_one_of_its_buffs() {
    let fmout = (Character, "char_109_fmout", ONE_OF);
    let own = |b: &BattleController, id| {
        [Attribute::AttackSpeed, Attribute::Atk, Attribute::MaxHp].map(|own| b.unit(id).get(own))
    };
    let mut drawn = Vec::new();
    for draws in 0..8 {
        let (mut b, id, _) = two();
        for _ in 0..draws {
            b.random_imp().next();
        }
        let before = own(&b, id);
        let place = b.clone().random_imp().range_int(0, 3) as usize;
        let board = [("attack_speed", 20.), ("atk", 0.5), ("max_hp", 0.5)];
        attach(&mut b, id, fmout, &board);
        let after = own(&b, id);
        let grown: Vec<_> = (0..3).filter(|&i| after[i] > before[i]).collect();
        assert_eq!(grown, [place], "{draws}");
        drawn.push(place);
    }
    drawn.sort_unstable();
    drawn.dedup();
    assert!(drawn.len() > 1);
}
/// shining_equip_2_3_p2 has a buff for each skill of its operator, and none for one beyond them.
#[test]
fn a_passive_can_take_the_buff_of_the_skill() {
    let shining = (Module, "shining_equip_2_3_p2", ONE_OF);
    let keys = [
        "shining_e_003_empty",
        "shining_e_003_skill_2",
        "shining_e_003_skill_3",
    ];
    for (skill, place) in [
        (0, Some(0)),
        (1, Some(1)),
        (2, Some(2)),
        (3, None),
        (-1, None),
    ] {
        let (mut b, id, _) = two();
        let at = b.character(id).data;
        let run = &mut b.running_game().run;
        Arc::make_mut(run).squad[at].member.skill = skill;
        attach(&mut b, id, shining, &[]);
        let has = keys.map(|key| buffs(&b, id, key));
        assert_eq!(
            has,
            [0, 1, 2].map(|i| usize::from(Some(i) == place)),
            "{skill}"
        );
    }
}
/// 3095EA4: skchr_amgoat_1 has the second buff from the second attach on, until its data come again. Method 3 never
/// gives the last one once more.
#[test]
fn a_passive_can_change_its_buff_with_each_attach() {
    let amgoat = (Skill, "skchr_amgoat_1", ONE_OF);
    let keys = ["amgoat_s_1[a]", "amgoat_s_1[b]"];
    let others = changed(amgoat, ONE_OF, &[("_selectMethod", json!(3))]);
    for (shipped, ordered) in [(&*SHIPPED, true), (&others, false)] {
        let (mut b, id, _) = two();
        let a = attach_of(shipped, &mut b, id, amgoat, &[]);
        let place = |b: &BattleController| {
            let has = keys.map(|key| buffs(b, id, key));
            assert_eq!(has[0] + has[1], 1);
            has[1]
        };
        let mut seen = vec![place(&b)];
        for _ in 0..5 {
            b.detach_ability(&a);
            assert_eq!(keys.map(|key| buffs(&b, id, key)), [0; 2]);
            b.attach_ability(&a, id, false);
            seen.push(place(&b));
        }
        if ordered {
            assert_eq!(seen, [0, 1, 1, 1, 1, 1]);
            b.detach_ability(&a);
            b.give_ability(&a, id, &data(&[]));
            b.attach_ability(&a, id, false);
            assert_eq!(place(&b), 0);
        } else {
            assert!(seen.windows(2).all(|two| two[0] != two[1]), "{seen:?}");
        }
    }
}

/// 2E9F0C4 also scales elemental damage. Leizi has no other unsupported chain options.
#[test]
fn leizi_chain_accepts_a_known_element_only() {
    let mut own = Shipped::open();
    let key = "char_306_leizi";
    let class = "RangedAttack";
    own.ability(Character, key, class).unwrap();
    own.set(
        Character,
        key,
        (class, "_elementDamageType"),
        json!(Element::Dark as i32),
    );
    own.ability(Character, key, class).unwrap();
    own.set(Character, key, (class, "_elementDamageType"), json!(6));
    let why = own.ability(Character, key, class).err().unwrap();
    assert!(
        why.to_string()
            .contains("_elementDamageType: require an ElementType"),
        "{why}"
    );
}

#[test]
fn a_part_refuses_what_it_does_not_read() {
    let fmout = (Character, "char_109_fmout", ONE_OF);
    let heal = (Skill, "skchr_shining_2", "Heal");
    for (from, class, field, value) in [
        (fmout, ONE_OF, "_selectMethod", json!(4)),
        // All three have the same key.
        (fmout, ONE_OF, "_selectMethod", json!(3)),
        (fmout, ONE_OF, "_buffs", json!([])),
        (DOROTH, TO_TARGETS, "_postFilter", json!(999)),
        (DOROTH, TO_TARGETS, "_extraCondition", json!(2)),
        (
            heal,
            "SetAttributeAsDynamicVar",
            "_attributeType",
            json!(999),
        ),
    ] {
        let names = if value == json!(3) { "_buffs" } else { field };
        let own = changed(from, class, &[(field, value)]);
        let why = own.ability(from.0, from.1, from.2).err().unwrap();
        assert!(why.to_string().contains(names), "{names}: {why}");
    }
}
