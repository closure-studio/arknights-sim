use super::casts::direct;
use super::checks::changed;
use super::*;
use crate::engine::{Buff, ability::Channel, action::FROM_PROJECTILE};
use crate::entity::{BuffData, FinishReason};
use crate::stage::prefab::shipped::LEVEL_INPUTS;

const DRONE: &str = "enemy_1145_atkspd";

/// 30A42E4: the exit check uses the locator, not merely the cell, in either direction.
#[test]
fn air_support_changes_its_disarm_only_at_the_exit() {
    let from = (Enemy, DRONE, TOGGLE);
    let checker = "AirSupportReachExitChecker";
    let activate = changed(
        from,
        checker,
        &[
            ("_isInitToggled", json!(0)),
            ("_toggleWhenReached", json!(1)),
        ],
    );
    for (own, initially) in [(&*SHIPPED, true), (&activate, false)] {
        let (mut b, _, id) = both();
        let a = attach_of(own, &mut b, id, from, &[]);
        let at = b.main_cursor(id);
        let (x, y) = b.cursor(at).data.end.center();
        b.cursor_mut(at).offset = (0., 0.);
        for (dx, disarmed) in [(0.06, initially), (0.04, !initially)] {
            b.enemy_mut(id).place((x + dx, y));
            b.tick_ability(&a, b.delta_play_time_fp());
            assert_eq!(buffs(&b, id, "atkspd_disarm"), usize::from(disarmed));
        }
    }
}

/// 3130354: a tile marker with gameplay or random actions is not a visual-only effect.
#[test]
fn b2_vtzepl_muzzle_group_requires_draw_free_cached_effects() {
    let (key, attack) = ("enemy_10026_vtzepl", "MultiRangedAttack");
    SHIPPED.ability(Enemy, key, attack).unwrap();
    let mut own = Shipped::open();
    own.effects(&["enemy_vtzepl_attack_start"]);
    let error = own.ability(Enemy, key, attack).err().unwrap();
    assert!(error.to_string().contains("_muzzleEffect"), "{error}");
}

#[test]
fn air_support_requires_a_visual_lock_marker() {
    let mut own = Shipped::open();
    SHIPPED.ability(Enemy, DRONE, TOGGLE).unwrap();
    own.effects(&["enemy_atkspd_buff_02"]);
    let error = own.ability(Enemy, DRONE, TOGGLE).err().unwrap();
    assert!(error.to_string().contains("_tileEffect"), "{error}");
}

/// 3030E7C / 29D30AC: calculate once before shooting but give the projectile the original hit.
#[test]
fn atkspd_precalculates_only_when_splitting_and_restores_the_projectile_hit() {
    let from = (Enemy, DRONE, "MultiRangedAttack");
    let unsplit = changed(from, from.2, &[("_splitDamage", json!(0))]);
    for (own, calculations) in [(&*SHIPPED, 1), (&unsplit, 0)] {
        let (mut b, target, id) = both();
        let a = attach_of(own, &mut b, id, from, &[]);
        let mut buff = BuffData::from(Buff {
            key: "glady_t_2".into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        });
        buff.template = Some("glady_t_2".into());
        b.create_buff(
            (id, Some(id)),
            &buff.into(),
            Blackboard::default(),
            None,
            None,
        )
        .unwrap();
        b.overwrite_raw(id, Attribute::Atk, Fp::from(100), true);
        b.overwrite_raw(target, Attribute::Def, Fp::from(0), true);
        b.cast_start(&a);
        let hp = b.unit(target).hp;
        let start = b.trace().unwrap().len();
        for spell in 0..2 {
            b.ability_mut(&a).cast.spells = spell;
            b.apply_on_target(&a, Some(target), &b.ability_effects(&a));
        }
        let seen = b.trace().unwrap()[start..]
            .iter()
            .filter(|r| matches!(&r.event, Event::Node {class, ..} if class.0 == "Attribute"))
            .count();
        assert_eq!(seen, calculations);
        assert_eq!(b.unit(target).hp, hp);
        b.overwrite_raw(target, Attribute::Def, Fp::from(30), true);
        let list = b.shot_actions(&a, 0).unwrap();
        let mut s = b.snapshot();
        s.source = Some(id);
        s.target = Some(target);
        s.ability = Some(a.clone());
        let board = b.ability(&a).board.clone();
        assert!(b.run_actions(&list, Some(&board), FROM_PROJECTILE, &mut s));
        assert_eq!(hp - b.unit(target).hp, Fp::from(70));
    }
}

/// 305A18C / 305AD3C: the drone flies from the marked base to the input's original tile.
#[test]
fn merbow_uses_the_air_support_base_as_route_source() {
    let data = GameData::open(Path::new("data")).unwrap();
    let run = Run::load(&data, "act18d0_02", &LEVEL_INPUTS, &Input::default()).unwrap();
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    frames(&mut b, 150);
    let id = b.enemies().next().unwrap().0;
    let start = b
        .tables()
        .of_type(false)
        .iter()
        .copied()
        .find(|&unit| buffs(&b, unit, "trap_airsup_base") != 0)
        .unwrap();
    let end = b.root_tile(id).unwrap();
    let from = (Enemy, "enemy_1141_merbow", "SummonEnemyToTileAbility");
    let a = attach(&mut b, id, from, &[]);
    b.ability_mut(&a).cast.input = Some(ObjectPtr::new(&b, id));
    b.cast_start(&a);
    b.set_position(id, (4., 3.));
    b.update_current_tile(id, true);
    assert_ne!(b.root_tile(id), Some(end));
    b.cast_end(&a, FinishReason::Normal);
    let child = *b.tables().of_type(true).last().unwrap();
    assert_eq!(b.enemy(child).prefab_key(), DRONE);
    let route = &b.cursor(b.main_cursor(child)).data;
    assert_eq!((route.start, route.end), (b.grid(start), end));
}

/// 305A0A4: InputTargetOnlySelector finds tiles as well, but is no TileSelector, so the unit it finds is the source.
#[test]
fn llstone_summons_on_the_unit_that_has_its_buff() {
    let (mut b, target, id) = both();
    let from = (Enemy, "enemy_6005_llstone", "SummonEnemyToTileAbility");
    let mut own = Shipped::open();
    // The first of them is the skill, which aims at tiles; the other is PassiveDurance.
    own.drop(from.0, from.1, from.2);
    // Its fystone is not in this level.
    let key = b.enemy(id).prefab_key().to_owned();
    own.set(from.0, from.1, (from.2, "_enemyKey"), json!(key));
    let a = attach_of(&own, &mut b, id, from, &[]);
    b.ability_mut(&a).cast.input = Some(ObjectPtr::new(&b, target));
    let before = b.tables().of_type(true).len();
    b.cast_start(&a);
    b.cast_end(&a, FinishReason::Normal);
    let spawned = &b.tables().of_type(true)[before..];
    assert_eq!(spawned.len(), 1);
    let at = b.grid(target);
    assert_ne!(b.grid(id), at);
    let route = &b.cursor(b.main_cursor(spawned[0])).data;
    assert_eq!((route.start, route.end), (at, at));
}

/// 305A0A8 / 305B5DC: the equipment uses the cached tiles only on normal completion.
#[test]
fn vtcar_summons_on_its_selected_tiles_unless_interrupted() {
    let data = GameData::open(Path::new("data")).unwrap();
    let run = Run::load(&data, "act37side_05", &LEVEL_INPUTS, &Input::default()).unwrap();
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    frames(&mut b, 30);
    // Run the shipped equip on a live enemy without waiting for vtcar's second mode.
    let id = b.enemies().next().unwrap().0;
    b.set_position(id, (4., 3.));
    b.update_current_tile(id, true);
    let from = (Enemy, "enemy_10021_vtcar", "SummonEnemyToTileAbility");
    let a = attach(&mut b, id, from, &[]);
    b.ability_mut(&a).range.id = Some("x-4".into());
    b.reset(&a);
    b.cast_start(&a);
    let before = b.tables().of_type(true).len();
    let mut stopped = b.clone();
    stopped.cast_end(&a, FinishReason::Interrupted);
    assert_eq!(stopped.tables().of_type(true).len(), before);
    b.cast_end(&a, FinishReason::Normal);
    let spawned = &b.tables().of_type(true)[before..];
    assert!(!spawned.is_empty());
    for &child in spawned {
        assert_eq!(b.enemy(child).host_uid, b.instance_uid(id));
        assert!(matches!(
            b.enemy(child).prefab_key(),
            "enemy_10028_vtswd" | "enemy_10029_vtshld" | "enemy_10030_vtwand"
        ));
        assert_eq!(b.cursor(b.main_cursor(child)).data.end.center(), (0., 0.));
    }
}

fn events(b: &mut BattleController, a: &AbilityRef, event: AbilityEvent) {
    for i in 0..b.ability(a).behaviours.len() {
        let class = b.ability(a).behaviours[i].class.clone();
        if format!("{class:?}").starts_with("Cached {") {
            class.event(b, a, i, event);
        }
    }
}

/// 311B818, 311BEDC: the plane of closur stays on whoever is still a target, for a second at most.
#[test]
fn closur_keeps_her_buff_on_repeated_targets_for_a_second() {
    let from = (Character, "char_4228_closur", "RangedAttack");
    let class = "CachedBuffToCastTargetsBehaviour";
    let key = "closur_s_3[eff_airplane]";
    // Her own buff but for its template, whose effect this does not ask about.
    let buffs_field = json!([[
        [[], [], [], [], [], []],
        key,
        0,
        1,
        0,
        0,
        0,
        0,
        0,
        0,
        2,
        "empty",
        0,
        "",
        0,
        1,
        0,
        0,
        -1,
        0,
        "",
        0,
        0,
        "",
        2,
        0,
        "_",
        "",
        "3e4ccccd",
        0,
        0,
        "bf800000",
        1,
        "bf800000",
        -1,
        [],
        0,
        [],
        0
    ]]);
    let [timed, kept] = [0, 1].map(|endless| {
        let fields = [
            ("_notCacheTime", json!(endless)),
            ("_buffs", buffs_field.clone()),
        ];
        let mut own = changed(from, class, &fields);
        // It is the third of them that has it.
        own.drop(from.0, from.1, from.2);
        own.drop(from.0, from.1, from.2);
        own
    });
    for (own, timed) in [(&timed, true), (&kept, false)] {
        let (mut b, _, [one, two, ..]) = crowd();
        let id = b.operators().next().unwrap().0;
        let a = attach_of(own, &mut b, id, from, &[]);
        let count = |b: &BattleController| [one, two].map(|id| buffs(b, id, key));
        let uid = |b: &BattleController| {
            let mut found = b.enabled_buffs(two, key, By::Anyone);
            found.next().map(|buff| buff.uid)
        };
        let targets = |b: &mut BattleController, ids: &[InstanceId]| {
            let ids = ids.iter().map(|&id| ObjectPtr::new(b, id)).collect();
            b.ability_mut(&a).cast.targets = ids;
            events(b, &a, AbilityEvent::ALL[4]);
        };
        targets(&mut b, &[one, two]);
        assert_eq!(count(&b), [1, 1]);
        let first = uid(&b);
        targets(&mut b, &[two]);
        b.finish_buffs(one);
        assert_eq!(count(&b), [0, 1]);
        assert_eq!(uid(&b), first, "the same buff, not a new one");
        let tick = |b: &mut BattleController, time: f32| {
            for i in 0..b.ability(&a).behaviours.len() {
                let class = b.ability(&a).behaviours[i].class.clone();
                if format!("{class:?}").starts_with("Cached {") {
                    class.tick(b, &a, i, Fp::from_float(time));
                }
            }
            b.finish_buffs(two);
        };
        tick(&mut b, 0.75);
        assert_eq!(count(&b), [0, 1]);
        tick(&mut b, 0.25);
        assert_eq!(count(&b), [0, usize::from(!timed)]);
        targets(&mut b, &[two]);
        assert_eq!(count(&b), [0, 1]);
        events(&mut b, &a, AbilityEvent::Detached);
        b.finish_buffs(two);
        assert_eq!(count(&b), [0, 0]);
    }
}

/// 3140170: monstr gets her SP back unless the cast was interrupted, and the target of the context stays.
#[test]
fn monstr_runs_her_actions_for_every_other_reason_to_finish() {
    let from = (Skill, "skchr_monstr_3", "AnimatedActionToOwnerAbility");
    let class = "CastFinishReasonActionBehaviour";
    // Her own actions, without the buffs of the ability, which this does not ask about.
    let no_buffs = (from.2, "_activeBuffs");
    let [other, only] = [0, 1].map(|matching| {
        let mut own = changed(from, class, &[("_isReasonMatch", json!(matching))]);
        own.set(from.0, from.1, no_buffs, json!([]));
        own
    });
    for (own, matching) in [(&other, false), (&only, true)] {
        for (reason, interrupted) in [
            (FinishReason::Normal, false),
            (FinishReason::Interrupted, true),
            (FinishReason::OwnerDead, false),
        ] {
            let (mut b, id, _) = two();
            let a = attach_of(own, &mut b, id, from, &[]);
            b.unit_mut(id).sp.max = 10;
            b.unit_mut(id).sp.set(Fp::from(0));
            let i = b.ability(&a).behaviours.len();
            for i in 0..i {
                let class = b.ability(&a).behaviours[i].class.clone();
                if format!("{class:?}").starts_with("FinishActions {") {
                    class.cast_finish(&mut b, &a, i, reason);
                }
            }
            let sp = &b.unit(id).sp;
            let full = sp.value() == Fp::from(sp.max);
            assert_eq!(full, interrupted == matching, "{matching} {reason:?}");
        }
    }
}

/// 3114BEC–3114C30: a loop that ends before its time leaves in Idle, one that has lasted it does not.
#[test]
fn ulpia_ends_in_idle_only_after_a_loop_cut_short() {
    let from = (Skill, "skchr_ulpia_1", "RangedAttack");
    let (shipped, mut plain) = (direct(from), direct(from));
    let field = (
        "ThreePartChannelingAnimation",
        "_earlyFinishEndIdleAnimation",
    );
    plain.set(from.0, from.1, field, json!(0));
    for (own, cut, idle) in [
        (&shipped, true, true),
        (&shipped, false, false),
        (&plain, true, false),
    ] {
        let (mut b, id, target) = both();
        // The projectile is gone long before 60 seconds are over, and there is no loop to cut in one.
        let time = Fp::from(if cut { 60 } else { 1 });
        b.overwrite_raw(id, Attribute::BaseAttackTime, time, true);
        b.unit_mut(id).clips = Shipped::clips("char_4145_ulpia");
        let a = attach_of(own, &mut b, id, from, &[]);
        let attack = b.channel(id, Channel::Attack).unwrap();
        b.detach_ability(&attack);
        assert!(b.cast_on(&a, Some(target), None, true));
        let mut seen: Vec<String> = Vec::new();
        for _ in 0..300 {
            frames(&mut b, 1);
            let name = b.unit(id).playback.as_ref().unwrap().face.name.to_string();
            if seen.last() != Some(&name) {
                seen.push(name);
            }
            // 3114BE4 ends the cast in the frame of the last clip.
            if !b.ability(&a).cast.active {
                break;
            }
        }
        let mut want = vec!["Skill_1_Begin", "Skill_1_Loop", "Skill_1_End"];
        want.extend(idle.then_some("Idle"));
        assert_eq!(seen, want, "{cut}");
    }
}
