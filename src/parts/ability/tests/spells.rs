//! Attacks that repeat, splash or wait for their projectile, and what stands beside them.
use super::checks::changed;
use super::funnels::dummy;
use super::hits::give;
use super::*;
use crate::engine::Flag;
use crate::engine::ability::Channel;
use crate::parts::ability::toggle::toggled;

const HSGUMA: (AssetKind, &str, &str) = (Skill, "skchr_hsguma_3", "ChannelingMeleeAttack");
const XDROCK: (AssetKind, &str, &str) = (Enemy, "enemy_10145_xdrock", "MeleeAttackWithSplashDmg");
const HEADB: (AssetKind, &str, &str) = (Skill, "skchr_headb2_3", "MultiMeleeAttackWithSplashDmg");
const SHWAZ: (AssetKind, &str, &str) = (
    Character,
    "char_340_shwaz",
    "ToggleablePassiveWrapperAbility",
);

/// The text of what refuses the ability with this `field` of `class`.
pub(super) fn refusal(
    from: (AssetKind, &str, &str),
    class: &str,
    field: &str,
    value: serde_json::Value,
) {
    let own = changed(from, class, &[(field, value)]);
    let bad = own.ability(from.0, from.1, from.2).err();
    let bad = bad.unwrap_or_else(|| panic!("{field}")).to_string();
    assert!(bad.contains(field), "{bad}");
}

#[test]
fn a5_buildr_uses_the_extra_buffs_only_after_a_successful_spell_since_reset() {
    let mut b = super::funnels::posted("char_488_buildr", 1, 1, ((3, 5), 3));
    frames(&mut b, 30);
    let id = b.operators().next().unwrap().0;
    let a = b.main_skill(id);
    let initial = b.cooldown(&a);
    assert!(b.spell_start(&a));
    assert_eq!(buffs(&b, id, "buildr_s_2[a]"), 1);
    assert_eq!(b.ability(&a).cooldown.period, initial);
    b.stop_affect(&a);
    frames(&mut b, 1);
    let mut reset = b.clone();
    reset.reset(&a);
    for (battle, repeated) in [(&mut b, true), (&mut reset, false)] {
        assert!(battle.spell_start(&a));
        assert_eq!(buffs(battle, id, "buildr_s_2[b]"), usize::from(repeated));
        assert_eq!(buffs(battle, id, "buildr_s_2[a]"), usize::from(!repeated));
        assert_eq!(battle.ability(&a).cooldown.period > initial, repeated);
    }
    let from = (Skill, "skchr_buildr_2", "ActiveOneOfBuffAbility");
    refusal(from, from.2, "_extraBuffs", json!([]));
}

#[test]
fn r4_a1_chestnut_repeats_the_input_target_until_a_change_or_reset() {
    let from = (Character, "char_4041_chnut", "ContinuouslyRangedHeal");
    let (mut b, owner, other) = two();
    b.unit_mut(owner).clips = Shipped::clips(from.1);
    b.unit_mut(owner).trait_board = None;
    b.overwrite_raw(owner, Attribute::Atk, Fp::from(24), true);
    let a = attach(
        &mut b,
        owner,
        from,
        &[("heal_scale", 0.5), ("heal_continuously_scale", 2.)],
    );
    for (id, reset, repeated) in [
        (other, false, false),
        (other, false, true),
        (other, false, true),
        (owner, false, false),
        (owner, false, true),
        (owner, true, false),
    ] {
        b.interrupt_ability(&a);
        if reset {
            b.reset(&a);
        }
        b.unit_mut(id).hp = Fp::from(1);
        b.unit_mut(id).ep.set(Element::Fire, Fp::from(1));
        let start = b.trace().unwrap().len();
        casts::strike(&mut b, &a, id);
        let key = if repeated {
            "projectile_chr_chnut_3"
        } else {
            "projectile_chr_chnut_2"
        };
        assert!(
            b.trace().unwrap()[start..]
                .iter()
                .any(|r| matches!(&r.event,
            Event::Launch { key: k, .. } if k == key))
        );
        let shot = b
            .shots()
            .into_iter()
            .filter_map(|p| p.lock(&b))
            .find(|&p| &*b.shot(p).data.key == key);
        if let Some(shot) = shot {
            assert!(b.hit_with(shot, id, true));
        }
        let expected = Fp::from(if repeated { 25 } else { 13 });
        assert_eq!(b.unit(id).hp, expected);
        assert_eq!(b.unit(id).ep.left(Element::Fire), expected);
    }
}

#[test]
fn agoat2_multi_melee_heal_is_bound_to_s3_mode_two() {
    let data = GameData::open(Path::new("data")).unwrap();
    let input = Input {
        squad: vec![Member {
            card: 1,
            character: "char_1016_agoat2".into(),
            phase: 2,
            level: 90,
            favor: 100,
            potential: 2,
            skill: 2,
            skill_level: 10,
            skin: None,
            module: Some(crate::stage::Module {
                id: "uniequip_002_agoat2".into(),
                level: 3,
            }),
        }],
        operations: vec![],
    };
    let run = Run::load(
        &data,
        "main_01-07",
        &crate::stage::prefab::shipped::LEVEL_INPUTS,
        &input,
    )
    .unwrap();
    let combat = &run.squad[0].combat;
    let mode = &combat.modes[2];
    assert!(mode.refusal.is_none());
    assert_eq!(
        combat.abilities[mode.attack.unwrap().0].path,
        298229981973768067
    );
}

#[test]
fn agoat2_multi_melee_heal_waits_between_heals_of_one_cast() {
    let from = (Character, "char_1016_agoat2", "MultiMeleeHeal");
    let once = changed(from, from.2, &[("_additionalTimes", json!(0))]);
    for (own, count) in [(&*SHIPPED, 5), (&once, 1)] {
        let (mut b, id, target) = two();
        let a = attach_of(own, &mut b, id, from, &[("heal_scale", 1.)]);
        b.overwrite_raw(id, Attribute::Atk, Fp::from(10), true);
        // The secondary filter prefers a unit without the previous spell's healed marker.
        b.unit_mut(id).hp = b.unit(id).max_hp() / Fp::from(2);
        b.unit_mut(target).hp = Fp::from(1);
        let mut hp = b.unit(id).hp + b.unit(target).hp;
        cast(&mut b, &a, target);
        b.emit(UnitEvent::Attack, id, Arg::Nothing);
        let mut hits = Vec::new();
        for frame in 1..=45 {
            frames(&mut b, 1);
            let next = b.unit(id).hp + b.unit(target).hp;
            if next != hp {
                assert_eq!(next - hp, b.unit(id).atk());
                hp = next;
                hits.push(frame);
            }
        }
        assert_eq!(hits.len(), count, "{hits:?}");
        assert!(hits.windows(2).all(|p| p[1] - p[0] == 6), "{hits:?}");
        assert_eq!(b.ability(&a).cast.spells, count as i32);
    }
    refusal(from, from.2, "_triggerDelta", json!("7f7fffff"));
}

/// 3019D38 and 3019E70: a spell each `interval` for as long as more than `_postDelayChecker` of the duration is left.
/// The board has the last word on the interval (3019AAC).
#[test]
fn a_channeled_attack_repeats_until_too_little_time_is_left() {
    let late = changed(
        HSGUMA,
        HSGUMA.2,
        &[("_postDelayChecker", json!("4019999a"))],
    );
    for (own, board, spells) in [
        (&*SHIPPED, &[("duration", 5.3)][..], 6),
        // 2.4 instead of 0.8 s.
        (&late, &[("duration", 5.3)], 4),
        (&*SHIPPED, &[("duration", 5.3), ("interval", 2.)], 4),
        (&*SHIPPED, &[("duration", 0.5)], 1),
    ] {
        let (mut b, id, target) = both();
        b.overwrite_raw(id, Attribute::Atk, Fp::from(0), true);
        let a = attach_of(own, &mut b, id, HSGUMA, board);
        for _ in 0..2 {
            cast(&mut b, &a, target);
            frames(&mut b, 200);
            assert_eq!(b.ability(&a).cast.spells, spells, "{board:?}");
            assert!(!b.ability(&a).cast.active);
        }
        cast(&mut b, &a, target);
        frames(&mut b, 10);
        b.interrupt_ability(&a);
        let cut = b.ability(&a).cast.spells;
        frames(&mut b, 60);
        assert_eq!(
            b.ability(&a).cast.spells,
            cut,
            "an interrupted cast is over"
        );
    }
    refusal(HSGUMA, HSGUMA.2, "_postDelayChecker", json!("7f7fffff"));
    refusal(HSGUMA, HSGUMA.2, "_triggerDelta", json!("7f7fffff"));
}

/// 301A150 and 3019F44: only with their flags, as enemy_2150_shchmr has them, do a new period and
/// `first_trigger_interval` count.
#[test]
fn a_channeled_attack_takes_a_new_period_for_its_duration_if_it_may() {
    let flags = ["_enableUpdateCooldown", "_specifiedPredelay"].map(|field| (field, json!(1)));
    let own = changed(HSGUMA, HSGUMA.2, &flags);
    let board = [("duration", 4.), ("first_trigger_interval", 1.5)];
    for (own, duration, pre) in [(&own, 9, true), (&*SHIPPED, 4, false)] {
        let (mut b, id, _) = both();
        let a = attach_of(own, &mut b, id, HSGUMA, &board);
        assert_eq!(b.duration(&a), Fp::from(4));
        b.update_cooldown(&a, Fp::from(9), true, false);
        assert_eq!(b.duration(&a), Fp::from(duration));
        assert_eq!(b.cooldown(&a), Fp::from(duration));
        assert_eq!(b.ability(&a).cooldown.remaining, Fp::from(9));
        assert_eq!(b.pre_delay(&a) == Fp::from_float(1.5), pre);
    }
}

/// What a unit takes, with the shared flags of the hit.
fn taken(b: &mut BattleController, id: InstanceId) -> Arc<Mutex<Vec<(Fp, u32, u8)>>> {
    let hits = Arc::new(Mutex::new(Vec::new()));
    let seen = hits.clone();
    let listener: Listener = Arc::new(move |_, (_, arg)| {
        if let Arg::Modifier(m) = arg {
            let hit = (m.value(), m.flags, m.attack_type);
            seen.lock().unwrap().push(hit);
        }
    });
    let events = &mut b.unit_mut(id).events;
    events.listen(UnitEvent::TakeDamage, false, &listener);
    hits
}

/// 301BA50: the input target takes the main hit, everyone else one of `atk_scale_2`, each with the flag of its hit
/// (301B5C0, 301B510). A new scale of the ability leaves the splash alone. 301B958: without the input target there is
/// neither.
#[test]
fn a_splash_hits_all_but_the_input_target() {
    let start = [("_selectTargetTiming", json!(0))];
    let own = changed(XDROCK, XDROCK.2, &start);
    let mut goes_on = changed(XDROCK, XDROCK.2, &start);
    let field = (XDROCK.2, "_interruptSpellIfInputTargetDead");
    goes_on.set(XDROCK.0, XDROCK.1, field, json!(0));
    for (own, dead, rescaled) in [
        (&own, false, false),
        (&own, false, true),
        (&own, true, false),
        (&goes_on, true, false),
    ] {
        let (mut b, first, other) = two();
        let id = b.enemies().next().unwrap().0;
        for unit in [first, other] {
            b.overwrite_raw(unit, Attribute::Def, Fp::from(0), true);
        }
        b.overwrite_raw(id, Attribute::Atk, Fp::from(100), true);
        let a = attach_of(own, &mut b, id, XDROCK, &[("atk_scale_2", 0.5)]);
        let hits = [first, other].map(|unit| taken(&mut b, unit));
        if rescaled {
            b.scale_attack(&a, Fp::from(2), false);
        }
        cast(&mut b, &a, first);
        b.ability_mut(&a).cast.targets = [first, other].map(|id| ObjectPtr::new(&b, id)).into();
        if dead {
            b.finish_me(first, Reason::Withdraw);
        }
        b.emit(UnitEvent::Attack, id, Arg::Nothing);
        frames(&mut b, 1);
        let [main, splash] = hits.map(|hits| hits.lock().unwrap().clone());
        let main_hit = (Fp::from(if rescaled { 200 } else { 100 }), 0x80000, 0);
        let splash_hit = (Fp::from(50), 0x100000, 0);
        let kinds = |hits: Vec<(Fp, u32, u8)>| hits.iter().map(|h| (h.0, h.1)).collect::<Vec<_>>();
        assert_eq!(
            kinds(main),
            if dead {
                vec![]
            } else {
                vec![(main_hit.0, main_hit.1)]
            }
        );
        let stops = dead && !std::ptr::eq(own, &goes_on);
        assert_eq!(
            kinds(splash),
            if stops {
                vec![]
            } else {
                vec![(splash_hit.0, splash_hit.1)]
            }
        );
    }
    refusal(XDROCK, XDROCK.2, "_splashAtkScale", json!("7f7fffff"));
}

fn repeated_splash(fields: &[(&str, serde_json::Value)]) -> Shipped {
    let mut own = changed(HEADB, HEADB.2, fields);
    own.drop(HEADB.0, HEADB.1, "Headb2S3HighlandAOE");
    // Isolate main/splash hits from the cast's attack modifier.
    own.drop(HEADB.0, HEADB.1, "BuffDuringCastingFixed");
    own
}

/// 3019D18, 301A6E0: both kinds of splash roll with the float from SetData, even for empty buff lists.
#[test]
fn melee_buff_rolls_use_the_assigned_float() {
    let repeated = repeated_splash(&[]);
    for (own, from) in [(&*SHIPPED, XDROCK), (&repeated, HEADB)] {
        for (initial, changed, expected) in [
            (None, Some(0.5), None),
            (Some(0.5), Some(1.), Some(0.5)),
            (Some(0.99999), None, None),
            (Some(0.99998), None, Some(0.99998)),
        ] {
            let (mut b, id, target) = both();
            let board = initial.map(|p| ("buff_prob", p));
            let a = attach_of(own, &mut b, id, from, board.as_slice());
            if let Some(p) = changed {
                b.assign_ability_board(&a, "buff_prob", BlackboardValue::Number(p));
            }
            let start = b.trace().unwrap().len();
            b.cast_on_target(&a, Some(target), &b.ability_effects(&a));
            assert_eq!(
                take_rolls(&mut b, start),
                expected.as_slice(),
                "{} {initial:?}",
                from.2
            );
        }
    }
}

/// 32FBC14: BuffDuringCastingFixed computes the talent bonus on the buff, then writes the named ability.
#[test]
fn a_cast_writes_the_highland_scale_only_to_the_named_ability() {
    let from = HEADB;
    let mut shipped = Shipped::open();
    let mut different = changed(from, from.2, &[("_metadata", json!(["other", ""]))]);
    for own in [&mut shipped, &mut different] {
        // The separate Unity coroutine cannot run on the battle clock.
        own.drop(from.0, from.1, "Headb2S3HighlandAOE");
    }
    for (own, expected) in [(&shipped, 0.24 * 3.5), (&different, 5.)] {
        let (mut b, id, target) = both();
        b.unit_mut(id).clips = Shipped::clips("char_1051_headb2");
        let key = "splash_atk_scale";
        let board = [
            ("atk_base", 1.),
            ("splash_atk_scale_base", 0.24),
            ("splash_atk_scale_bonus", 3.5),
            (key, 5.),
        ];
        let a = attach_of(own, &mut b, id, from, &board);
        let dest = b.ability(&a).board.clone();
        for _ in 0..2 {
            cast(&mut b, &a, target);
            let buff = b
                .enabled_buffs(id, "headb2_s_3", By::Anyone)
                .next()
                .unwrap();
            assert_eq!(
                b.board(b.unit(id).buffs.board(buff.uid)).number(key),
                Some(0.24 * 3.5)
            );
            assert_eq!(b.board(Some(&dest)).number(key), Some(expected));
            b.interrupt_ability(&a);
            assert_eq!(buffs(&b, id, "headb2_s_3"), 0);
            assert_eq!(b.board(Some(&dest)).number(key), Some(expected));
        }
    }
}

/// 301E32C, 301E7C4 and 301E03C: skchr_headb2_3 looks before each spell for whom it faces. That one takes the main hit
/// and the others in reach the splash. Without anyone the attack goes on, unless it needs a target.
#[test]
fn a_repeated_splash_looks_for_its_input_target_before_each_hit() {
    let from = HEADB;
    let start = ("_selectTargetTiming", json!(0));
    let keeps = ("_refreshInputTargetOnCheckSpell", json!(0));
    let needs = ("_allowNoTarget", json!(0));
    let [shipped, at_start, keeps, needs] =
        [vec![], vec![start.clone()], vec![start, keeps], vec![needs]]
            .map(|fields| repeated_splash(&fields));
    let (main, splash) = ((100, 0x80000), (50, 0x100000));
    // What each of the five hits does to the first enemy, which leaves after two, and to the other, which leaves
    // after four. With `both` the targets of the start stay, and it looks right after a hit, before the first leaves.
    for (own, both, spells, one, next) in [
        (&shipped, false, 5, &[main; 2][..], &[main; 2][..]),
        (&needs, false, 4, &[main; 2], &[main; 2]),
        (
            &at_start,
            true,
            5,
            &[main; 2],
            &[splash, splash, splash, main],
        ),
        (&keeps, true, 5, &[main; 2], &[splash; 4]),
    ] {
        let (mut b, id, _) = two();
        while b.enemies().count() < 2 {
            assert!(b.fixed_frame_cnt() < 3000);
            frames(&mut b, 1);
        }
        let attack = b.channel(id, Channel::Attack).unwrap();
        b.interrupt_ability(&attack);
        b.ability_mut(&attack).cooldown.remaining = Fp::from(1000);
        b.overwrite_raw(id, Attribute::Atk, Fp::from(100), true);
        let enemies: Vec<_> = b.enemies().map(|(id, _)| id).take(2).collect();
        let (first, other) = (enemies[0], enemies[1]);
        for enemy in [first, other] {
            dummy(&mut b, enemy);
            b.overwrite_raw(enemy, Attribute::Def, Fp::from(0), true);
        }
        // The operator is at (3, 5) and faces left.
        b.enemy_mut(first).place((4., 3.));
        b.enemy_mut(other).place((0., 0.));
        let hits = [first, other].map(|enemy| taken(&mut b, enemy));
        b.unit_mut(id).clips = Shipped::clips("char_1051_headb2");
        let a = attach_of(own, &mut b, id, from, &[("atk_scale_2", 0.5)]);
        cast(&mut b, &a, first);
        if both {
            b.ability_mut(&a).cast.targets = [first, other].map(|id| ObjectPtr::new(&b, id)).into();
        }
        // Its clip has five attack events.
        let mut seen = 0;
        for _ in 0..600 {
            frames(&mut b, 1);
            let count = b.ability(&a).cast.spells;
            if count == seen || !b.ability(&a).cast.active {
                continue;
            }
            seen = count;
            match count {
                2 => {
                    b.finish_me(first, Reason::Withdraw);
                    b.enemy_mut(other).place((4., 3.));
                }
                4 => b.finish_me(other, Reason::Withdraw),
                _ => {}
            }
        }
        assert_eq!(b.ability(&a).cast.spells, spells);
        let kinds = hits.map(|hits| {
            let hits = hits.lock().unwrap();
            let own = hits.iter().filter(|hit| hit.1 != 0);
            let own = own.map(|hit| (hit.0.as_float() as i32, hit.1));
            own.collect::<Vec<_>>()
        });
        assert_eq!(kinds, [one, next]);
    }
    refusal(from, from.2, "_splitDamage", json!(1));
    refusal(from, from.2, "_splashAtkScale", json!("7f7fffff"));
}

/// 301DBA0: even with refresh off, reset the trigger without giving its selector a new target limit.
#[test]
fn repeated_splash_resets_its_trigger_without_reading_its_board() {
    for refresh in [1, 0] {
        let mut own = repeated_splash(&[("_refreshInputTargetOnCheckSpell", json!(refresh))]);
        // Skip the unrelated highland AOE selector to edit the one beside the trigger.
        own.drop(Skill, HEADB.1, "AdvancedSelector");
        own.set(
            Skill,
            HEADB.1,
            ("AdvancedSelector", "_limitTargetNum"),
            json!(1),
        );
        let hooks = ("AdvancedSelector", "_targetOptionHookedKeys");
        own.set(Skill, HEADB.1, hooks, json!(["ignore_target_free"]));
        let (mut b, id, target) = both();
        dummy(&mut b, target);
        b.enemy_mut(target).place((4., 3.));
        let board = [("max_target", 0.), ("ignore_target_free", 1.)];
        let a = attach_of(&own, &mut b, id, HEADB, &board);
        let t = b.unit(id).triggers[0].clone();
        let s = b.trigger(&t).selector.clone().unwrap();
        assert_eq!(b.selector(&s).given.most, 1);
        assert!(b.search_trigger(&t, false));
        assert_eq!(b.trigger_target(&t), Some(target));
        b.read_selector_board(&s, &data(&[("max_target", 2.)]).board);
        b.give_ability(&a, id, &data(&board));
        assert_eq!(b.trigger_target(&t), None);
        assert_eq!(b.trigger(&t).ticker.next, 0);
        assert_eq!(b.selector(&s).given.most, 2);
        assert!(
            b.selector(&s)
                .options
                .as_ref()
                .unwrap()
                .data
                .ignore_target_free
        );
        assert!(b.search_trigger(&t, false));
    }
}

/// 30366A0, 302CF4C and 3036708: the aim of char_2012_typhon outlives the cast and goes with the ability.
#[test]
fn a_controlled_shot_goes_with_its_ability() {
    let from = (
        Character,
        "char_2012_typhon",
        "RangedAttackWithControllProjectile",
    );
    let aim = "projectile_chr_typhon_s3_aim";
    let mut stays = Shipped::open();
    // The aim itself also hits, which is no part of the ability.
    stays.drop(AssetKind::Projectile, aim, "SelectorForceHitBehaviour");
    let mut clears = Shipped::open();
    clears.drop(AssetKind::Projectile, aim, "SelectorForceHitBehaviour");
    let field = (from.2, "_waitForProjectileInvalid");
    clears.set(from.0, from.1, field, json!(1));
    for (own, stays) in [(&stays, 1), (&clears, 0)] {
        let (mut b, id, target) = both();
        b.unit_mut(id).clips = Shipped::clips(from.1);
        let a = attach_of(own, &mut b, id, from, &[("duration", 1.)]);
        let shots = |b: &BattleController| {
            let live = b.shots().into_iter().filter(|shot| shot.lock(b).is_some());
            let own = |shot: &ObjectPtr| {
                let id = shot.lock(b).unwrap();
                &*b.shot(id).data.key == aim
            };
            live.filter(own).count()
        };
        cast(&mut b, &a, target);
        frames(&mut b, 2);
        assert_eq!(shots(&b), 1);
        frames(&mut b, 120);
        assert!(b.ability(&a).cast.active, "it waits for the shot");
        b.interrupt_ability(&a);
        frames(&mut b, 1);
        assert_eq!(shots(&b), stays);
        b.detach_ability(&a);
        frames(&mut b, 1);
        assert_eq!(shots(&b), 0);
    }
}

/// 312BCA4: skchr_yato2_2 draws one of its three groups of hit effects for each target that it hits. Whoever shows
/// them in turn draws nothing.
#[test]
fn hit_effects_at_random_draw_once_for_each_target() {
    let yato = (Skill, "skchr_yato2_2", "MultiMeleeAttack");
    let class = "MultiHitUberEffectEmitter";
    let in_turn = changed(yato, class, &[("_useRandomHitEffect", json!(0))]);
    let none = changed(yato, class, &[("_hitGroups", json!([]))]);
    let drawn = |own: &Shipped, from| {
        let (mut b, first, other) = two();
        let id = b.enemies().next().unwrap().0;
        let a = attach_of(own, &mut b, id, from, &[]);
        cast(&mut b, &a, first);
        let before = b.random_imp().drawn;
        let effects = b.ability_effects(&a);
        for target in [first, other] {
            b.cast_on_target(&a, Some(target), &effects);
        }
        b.random_imp().drawn - before
    };
    // The hits themselves draw too.
    let hits = drawn(&none, yato);
    assert_eq!(drawn(&in_turn, yato), hits);
    assert_eq!(drawn(&SHIPPED, yato), hits + 2);
    refusal(yato, class, "_oncePerTarget", json!(1));
    let both = [
        ("_useTimesBasedHitEffect", json!(1)),
        ("_timesBasedHitEffects", json!([[3, []]])),
    ];
    let own = changed(yato, class, &both);
    let bad = own.ability(yato.0, yato.1, yato.2).err().unwrap();
    assert!(bad.to_string().contains(both[0].0), "{bad}");
}

/// 31434F8 names the events, 31435B0 only stops an effect. They stand beside the second attack of the enemy.
#[test]
fn a_paused_effect_only_needs_its_events() {
    let from = (Enemy, "enemy_10020_sgcat", "MeleeAttack");
    let field = |name| ("PauseEffectDuringCasting", name);
    let mut own = Shipped::open();
    own.drop(from.0, from.1, from.2);
    let read = |own: &Shipped| own.ability(from.0, from.1, from.2);
    let beside = read(&own).unwrap_or_else(|e| panic!("{e}")).specs;
    let pauses = beside.last().unwrap().behaviours.iter();
    let pauses = pauses.filter(|class| format!("{class:?}").contains("Shown"));
    assert_eq!(pauses.count(), 5);
    own.set(from.0, from.1, field("_startEv"), json!(9));
    let bad = read(&own).err().unwrap().to_string();
    assert!(bad.contains("_startEv"), "{bad}");
}

/// 3152898: one projectile from each emitter to each cast target at CAST_START, to a dead one only with
/// `_includeDeadTargets`. Those that the owner manages are in its list.
#[test]
fn an_emitter_shoots_at_the_cast_targets_as_the_cast_starts() {
    let ines = (Character, "char_4087_ines", "ActiveBuffAbility");
    let class = "SimpleProjectileEmitter";
    let alive = changed(ines, class, &[("_includeDeadTargets", json!(0))]);
    let loose = changed(ines, class, &[("_manageProjectileByOwner", json!(0))]);
    let input = changed(ines, class, &[("_onlyToInputTarget", json!(1))]);
    let late = changed(ines, class, &[("_emitEvent", json!(3))]);
    for (own, dead, shot, managed) in [
        (&*SHIPPED, false, 2, 2),
        (&*SHIPPED, true, 2, 2),
        (&alive, true, 1, 1),
        (&loose, false, 2, 0),
        (&input, false, 1, 1),
        (&late, false, 0, 0),
    ] {
        let (mut b, id, target) = both();
        let other = b.operators().map(|(id, _)| id).find(|&other| other != id);
        let other = other.unwrap();
        let a = attach_of(own, &mut b, id, ines, &[]);
        let ptrs = [target, other].map(|id| ObjectPtr::new(&b, id));
        let cast = &mut b.ability_mut(&a).cast;
        (cast.targets, cast.input) = (ptrs.into(), Some(ptrs[0]));
        if dead {
            b.unit_mut(other).hp = Fp::from(0);
        }
        let start = b.trace().unwrap().len();
        let before = b.managed_shots(id).len();
        b.ability_event(&a, AbilityEvent::CastStart);
        let rows = b.trace().unwrap()[start..].iter();
        let launched = rows.filter(|row| matches!(row.event, Event::Launch { .. }));
        assert_eq!(launched.count(), shot, "dead {dead}");
        assert_eq!(b.managed_shots(id).len() - before, managed, "dead {dead}");
        // 303BA34: whom they hit gets the buffs of the ability.
        frames(&mut b, 30);
        assert_eq!(buffs(&b, target, "ines_t_2[enemy]") > 0, shot > 0);
    }
    refusal(ines, class, "_emitEvent", json!(9));
}

/// 30A13C8, 30A225C and 30A72D8: the child is attached while enough of the professions of the mask are there.
#[test]
fn a_toggle_counts_professions_and_attaches_its_children() {
    let class = "ProfessionCntToggleChecker";
    let (mut b, id, other) = two();
    let (own, second) = (b.profession(id), b.profession(other));
    assert_ne!(own, second);
    let shipped = |mask: i32, field: &str| {
        let mut fields = vec![("_professionMask", json!(mask))];
        if !field.is_empty() {
            fields.push((field, json!(1)));
        }
        changed(SHWAZ, class, &fields)
    };
    let (same, different) = (
        "_checkMaxSameProfessionCount",
        "_checkMaxDifferentProfessionCount",
    );
    for (mask, field, least, before, after) in [
        (own | second, "", None, true, false),
        // None in the mask counts everyone.
        (0, "", None, true, false),
        (own, "", None, false, false),
        (own, "", Some(1.), true, true),
        (own | second, same, None, false, false),
        (own | second, different, None, true, false),
    ] {
        let (mut b, id, other) = two();
        let board: Vec<_> = least.map(|least| ("cnt", least)).into_iter().collect();
        let a = attach_of(&shipped(mask, field), &mut b, id, SHWAZ, &board);
        let child = b.ability(&a).children[0].0.clone();
        let state = |b: &BattleController| (toggled(b, &a), b.ability(&child).attached);
        assert_eq!(state(&b), (before, before), "{mask} {field}");
        b.finish_me(other, Reason::Withdraw);
        assert_eq!(state(&b), (after, after), "{mask} {field}");
    }
    // With `_setToggleFalseOnDetached` 0 the child outlasts it, and a second attach does not double it.
    let a = attach_of(&shipped(0, ""), &mut b, id, SHWAZ, &[]);
    let child = b.ability(&a).children[0].0.clone();
    b.detach_ability(&a);
    assert!(b.ability(&child).attached);
    b.attach_ability(&a, id, false);
    b.finish_me(other, Reason::Withdraw);
    assert!(!b.ability(&child).attached);
    refusal(SHWAZ, class, "_professionMask", json!(1024));
    refusal(SHWAZ, class, "_forceToggleFlag", json!(1));
}

/// 3036818: the first cast of Gladiia's third skill only keeps where its target is, and the second one goes there.
#[test]
fn b3_glady_casts_the_second_time_where_the_first_has_looked() {
    let from = (Skill, "skchr_glady_3", "RangedAttackWithDoubleConfirm");
    let forced = (from.2, "_useCachedPositionForced");
    let mut own = Shipped::open();
    for keeps in [1, 0] {
        own.set(from.0, from.1, forced, json!(keeps));
        let (mut b, id, target) = both();
        let a = attach_of(&own, &mut b, id, from, &[("duration", 1.)]);
        let shots = |b: &BattleController| b.shots().iter().filter(|s| s.lock(b).is_some()).count();
        let (before, seen) = (shots(&b), b.ability_position(target));
        cast(&mut b, &a, target);
        assert!(!b.ability(&a).cast.active);
        assert_eq!(b.casts_at(&a), seen);
        let now = (seen.0 + 0.4, seen.1);
        b.set_position(target, now);
        cast(&mut b, &a, target);
        assert!(b.ability(&a).cast.active);
        assert_eq!(b.input_target(&a).is_none(), keeps == 1);
        assert_eq!(shots(&b), before);
        // A disarmed one neither looks nor casts, and forgets.
        b.interrupt_ability(&a);
        cast(&mut b, &a, target);
        give(&mut b, id, "stun", vec![Flag::Stunned]);
        assert!(!b.cast_on(&a, Some(target), None, false));
        assert!(!b.ability(&a).cast.active);
    }
}

/// 322FC78: the drone of Ash hits everyone around where it ends, with another scale at a wall.
#[test]
fn b3_ash_hits_harder_at_a_wall() {
    let from = (Skill, "skchr_ash_3", "RangedAttackWithExtraActions");
    let board = [
        ("atk_scale", 3.),
        ("not_hitwall_scale", 4.),
        ("hitwall_scale", 8.),
        ("range_radius", 1.5),
    ];
    let lost = |wall: bool, radius: f32| {
        let (mut b, id, target) = both();
        let at = b.grid(id);
        for i in 1..=4 {
            let tile = crate::stage::GridPosition {
                col: at.col - i,
                ..at
            };
            b.tile_mut(tile).highland = wall && i == 3;
        }
        b.unit_mut(id).direction = 3;
        let mut board = board;
        board[3].1 = radius;
        let a = attach_of(&Shipped::open(), &mut b, id, from, &board);
        b.ability_mut(&a).range.id = Some("4-1".into());
        b.release_from_blocker(target);
        let (x, y) = at.center();
        // Beside the end of the flight, out of reach of the flight itself.
        let end = if wall { 2.5 } else { 4. };
        b.set_position(target, (x - end, y + 1.45));
        b.overwrite_raw(target, Attribute::Def, Fp::from(0), true);
        b.overwrite_raw(target, Attribute::MaxHp, Fp::from(1_000_000), true);
        b.unit_mut(target).hp = Fp::from(1_000_000);
        cast(&mut b, &a, target);
        frames(&mut b, 60);
        (Fp::from(1_000_000) - b.unit(target).hp, b.unit(id).atk())
    };
    let (hit, atk) = lost(true, 1.5);
    assert_eq!(hit, atk * Fp::from(8));
    let (hit, atk) = lost(false, 1.5);
    assert_eq!(hit, atk * Fp::from(4));
    assert_eq!(lost(true, 0.5).0, Fp::from(0));
}

/// 304D9A0, 304D7C0 and 304E5E8: enemy_1563_fthlgj has a tile for each spell, and a projectile for each spell.
#[test]
fn b3_fthlgj_takes_its_tiles_one_by_one() {
    let from = (Enemy, "enemy_1563_fthlgj", "MultiProjectileToTileAbility");
    let run = |one: i32| {
        let mut own = Shipped::open();
        own.set(from.0, from.1, (from.2, "_castToTileOneByOne"), json!(one));
        let (mut b, target, id) = both();
        let a = attach_of(&own, &mut b, id, from, &[("times", 3.)]);
        let tiles: Vec<_> = b.all_tiles().take(2).collect();
        b.ability_mut(&a).cast.tiles = tiles.clone();
        b.ability_mut(&a).cast.input = Some(ObjectPtr::new(&b, target));
        b.cast_start(&a);
        let mut seen = vec![b.ability(&a).cast.tiles.clone()];
        for spells in 1..=3 {
            if !b.another_spell(&a, spells) {
                break;
            }
            seen.push(b.ability(&a).cast.tiles.clone());
        }
        (seen, tiles)
    };
    let (seen, tiles) = run(1);
    // Two tiles make two spells, though `times` allows three.
    assert_eq!(seen, [vec![tiles[0]], vec![tiles[1]]]);
    let (seen, tiles) = run(0);
    assert_eq!(seen, [tiles.clone(), tiles.clone(), tiles]);
}

/// 3147F48, 314860C, 3148198: skchr_acspec_3 pulls whom it hits to half a tile before its owner, for 0.5 seconds.
#[test]
fn b3_acspec_pulls_the_targets_of_its_spell() {
    let run = |force: f32, duration: Option<&str>| {
        let from = (Skill, "skchr_acspec_3", "MeleeAttack");
        let mut own = Shipped::open();
        if let Some(duration) = duration {
            let field = ("PullCastTargets", "_pullDuration");
            own.set(from.0, from.1, field, json!(duration));
        }
        let (mut b, id, _) = two();
        let target = loop {
            if let Some((id, _)) = b.enemies().find(|&(id, _)| b.moves_by_itself(id)) {
                break id;
            }
            assert!(b.fixed_frame_cnt() < 1500);
            frames(&mut b, 1);
        };
        b.unit_mut(id).direction = 3;
        let [x, y, _] = b.root_position(id);
        b.set_position(target, (x - 3., y));
        b.update_current_tile(target, false);
        b.overwrite_raw(target, Attribute::MassLevel, Fp::from(0), true);
        let a = attach_of(&own, &mut b, id, from, &[("force", force)]);
        let behaviours = &b.ability(&a).behaviours;
        let i = behaviours
            .iter()
            .position(|own| format!("{:?}", own.class).contains("PullsCast"));
        let i = i.unwrap();
        let class = behaviours[i].class.clone();
        class.cast_on_target(&mut b, &a, i, Some(target));
        let by = ObjectPtr::new(&b, id);
        let mut held = Vec::new();
        for step in 1..=25 {
            frames(&mut b, 1);
            if b.enemy(target).forced.pulls.contains(&by) {
                held.push(step);
            }
        }
        (held, x - b.root_position(target)[0])
    };
    let (held, away) = run(0., None);
    // Registered in step 1 and begun in step 2. FP(1/30) is a little less than that, but what 15 ticks
    // leave of 0.5 seconds is within the tolerance of MathUtil.LE (31487B0).
    assert_eq!(held, (2..=15).collect::<Vec<_>>());
    // By itself it walks less than a tile.
    assert!(away < 1., "{away}");
    // Three levels below the zero there is no force, and without time it never begins.
    assert!(run(-4., None).0.is_empty());
    let (held, away) = run(0., Some("00000000"));
    assert!(held.is_empty() && away > 2., "{away}");
}

/// 322FFF0, 3230120: the bomb of enemy_1156_hymhr hits with the circle of its selector, which no hit part has.
/// Every circle that is on counts, and `range_radius` is of the first alone.
#[test]
fn w1_mist_bomb_hits_with_the_circle_of_its_selector() {
    use crate::engine::Shape;
    use crate::entity::{Frame, ProjectileData};
    use crate::stage::prefab::colliders::{Tree, projectile_tree_without};
    let from = (Enemy, "enemy_1156_hymhr", "RangedAttackWithExtraActions");
    let key = "projectile_enemy_hymhr";
    let hits = |radius: f32, tree: Option<Arc<Tree>>| {
        let (mut b, aim, beside) = two();
        let enemy = b.enemies().next().unwrap().0;
        dummy(&mut b, enemy);
        for id in [aim, beside] {
            dummy(&mut b, id);
            // What the enemy hits by itself is PHYSICAL.
            b.overwrite_raw(id, Attribute::Def, Fp::from(100), true);
        }
        // The one beside has just been deployed, and nobody hits it before it stands.
        frames(&mut b, 60);
        let board = [
            ("range_radius", radius),
            ("reach_atk_scale", 1.),
            ("projectile_delay_time", 10.),
            ("block_cnt", -1.),
        ];
        let a = attach_of(&SHIPPED, &mut b, enemy, from, &board);
        b.release_from_blocker(enemy);
        let (x, y) = b.ability_position(aim);
        b.set_position(enemy, (x - 3., y));
        let start = b.trace().unwrap().len();
        super::casts::strike(&mut b, &a, aim);
        let mut shots = b.shots().into_iter().filter_map(|shot| shot.lock(&b));
        let shot = shots.find(|&id| &*b.shot(id).data.key == key).unwrap();
        drop(shots);
        assert!(!b.shot(shot).reached);
        if let Some(tree) = tree {
            let data = ProjectileData::clone(&b.shot(shot).data);
            b.shot_mut(shot).data = Arc::new(ProjectileData { tree, ..data });
        }
        frames(&mut b, 60);
        let atk = b.unit(enemy).atk().as_float();
        [aim, beside].map(|id| {
            let all = super::funnels::dealt(&b, enemy, id, start);
            all.iter().filter(|&&lost| lost == atk).count()
        })
    };
    assert_eq!(hits(2., None), [1, 1]);
    assert_eq!(hits(0.3, None), [1, 0]);
    let off = projectile_tree_without(key, "Selector");
    assert_eq!(hits(2., Some(off)), [0, 0]);
    let circle = |radius| {
        let center = (0., 0.);
        (Shape::Circle { center, radius }, Frame::BODY)
    };
    let two = Tree {
        circles: vec![circle(1.5), circle(2.)],
        ..Tree::default()
    };
    assert_eq!(hits(0.3, Some(Arc::new(two))), [1, 1]);
}
