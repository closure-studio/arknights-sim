use super::*;
use crate::engine::{
    Arg, Attribute, AttributeModifier, BattleEvent, BlackboardValue as V, By, Listener, Operation,
};
use crate::entity::BattleSide;
use crate::stage::map::MotionMode;
use std::sync::Mutex;

fn pair(loaded: Loaded) -> (Battle, Id, Id) {
    let (mut b, a, r) = edited_neighbours(|run| run.templates.extend(loaded));
    b.remove_buff_by_key(a, "moeshd_t_1[self]");
    b.remove_buff_by_key(r, "moeshd_t_1[aura]");
    (b, a, r)
}

fn dragon_fire() -> (Loaded, Arc<BuffData>, Blackboard) {
    let loaded = read(
        "dragon_fire[timer]",
        Event::BuffStart,
        &["dragon_fire[damage]"],
        |_| {},
    )
    .unwrap();
    let skill = enemy_data("enemy_3002_ftrtal")
        .skills
        .into_iter()
        .find(|s| s.prefab_key == "DragonFire")
        .unwrap();
    let board = skill.board.unwrap().blackboard;
    let timer = Log::load(|log| {
        let user = User {
            log,
            file: Path::new("data/gamedata/buff_table.json"),
            path: "DragonFire",
        };
        BuffTable::new(Path::new("data/gamedata")).entry(
            user,
            "dragon_fire",
            &Blackboard::default(),
            |_, _| {},
        )
    })
    .unwrap();
    (loaded, timer, board)
}

#[test]
fn bleeding_dragon_fire_only_grants_hit_sp_when_not_ignored() {
    let key = "dragon_fire[damage]";
    let (shipped, timer, board) = dragon_fire();
    let mut control = shipped.clone();
    let changed = read(key, Event::BuffTrigger, &[], |l| {
        assert_eq!(l[0]["_ignoreForSp"], true);
        l[0]["_ignoreForSp"] = json!(false);
    })
    .unwrap();
    Arc::make_mut(&mut control.get_mut(key).unwrap().lists).insert(
        Event::BuffTrigger,
        changed[key].lists[&Event::BuffTrigger].clone(),
    );

    for (loaded, points) in [(control, 1), (shipped, 0)] {
        let (mut b, target, source) = pair(loaded);
        let sp = &mut b.unit_mut(target).sp;
        // The pair deploys without skills, so its SP capacity starts at zero.
        sp.max = 2;
        sp.kinds = crate::stage::SpSource::Hit as i32;
        assert_eq!(sp.value(), Fp::from(0));
        b.create_buff(
            (target, Some(source)),
            &timer,
            timer.join(&board),
            None,
            None,
        )
        .unwrap();
        let before = b.unit(target).hp;
        assert!(b.trigger_buffs(target, &[key.into()], None, (false, false)));
        assert_eq!(before - b.unit(target).hp, Fp::from_raw(901_943_132_200));
        assert_eq!(b.unit(target).sp.value(), Fp::from(points));
    }
}

#[test]
fn bleeding_dragon_fire_extends_the_timer_without_resetting_the_damage() {
    let key = "dragon_fire[damage]";
    let (loaded, timer, ref board) = dragon_fire();
    let tick = loaded[key].lists[&Event::BuffTrigger].clone();
    let (mut b, one, two) = pair(loaded);
    let give = |b: &mut Battle, to, from, board: &Blackboard| {
        b.create_buff((to, Some(from)), &timer, timer.join(board), None, None)
    };
    let child = |b: &Battle, id| b.enabled_buffs(id, key, By::Anyone).next().unwrap();
    let trigger = |b: &mut Battle, id| {
        let hp = b.unit(id).hp;
        assert!(b.trigger_buffs(id, &[key.into()], None, (false, false)));
        hp - b.unit(id).hp
    };
    let parent = give(&mut b, one, two, board).unwrap();
    let damage = child(&b, one);
    let h = b.unit(one).buffs.board(damage.uid).unwrap().clone();
    let params = b.board(Some(&h));
    assert_eq!(params.number("baseDamage"), Some(200.));
    assert_eq!(params.number("addOnDamage"), Some(200.));
    assert_eq!(params.number("addOnDuration"), Some(20.));
    let mut s = b.snapshot();
    s.target = Some(one);
    assert!(!b.run_actions(&tick, Some(&h), BUFF, &mut s));
    s.buff = Some(damage);
    assert!(!b.run_actions(&tick, None, BUFF, &mut s));
    s.target = None;
    assert!(!b.run_actions(&tick, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).number("dynamic"), Some(-1.));
    for _ in 0..29 {
        b.on_tick(|_, _| {});
    }
    assert_eq!(b.board(Some(&h)).number("dynamic"), Some(-1.));
    let before = b.unit(one).hp;
    let records = b.trace().unwrap().len();
    b.on_tick(|_, _| {});
    // 200 + 200 × FP(1 / 20), not FP(210): the division rounds first.
    let first = Fp::from_raw(901_943_132_200);
    assert_eq!(before - b.unit(one).hp, first);
    assert!(
        b.trace().unwrap()[records..]
            .iter()
            .any(|r| matches!(r.event,
                crate::trace::Event::Modify { uid, source: 0, target_type: 0, amount, .. }
                if uid == b.instance_uid(one) && amount == first.raw_value()
            ))
    );
    let left = |b: &Battle| b.unit(one).buffs.state(parent.uid).unwrap().remaining;
    assert!(left(&b) < Fp::from_float(30.5));
    give(&mut b, one, one, board);
    assert_eq!(left(&b), Fp::from_float(30.5));
    assert_eq!(child(&b, one), damage);
    assert_eq!(trigger(&mut b, one), Fp::from_raw(944_892_805_200));

    let mut fast = board.clone();
    fast.put("dragon_fire.interval", V::Number(0.5));
    fast.put("dragon_fire.first_trigger_interval", V::Number(0.25));
    give(&mut b, two, one, &fast);
    let other = child(&b, two);
    let other_board = b.unit(two).buffs.board(other.uid).unwrap().clone();
    b.write(Some(&other_board), "interval", V::Number(2.));
    assert_eq!(trigger(&mut b, two), Fp::from_raw(440_234_147_800));
    assert_eq!(b.board(Some(&other_board)).number("dynamic"), Some(0.5));
    assert_eq!(b.board(Some(&h)).number("dynamic"), Some(2.));
    assert!(b.remove_buff(parent));
    assert!(b.enabled_buffs(one, key, By::Anyone).next().is_none());
    give(&mut b, one, two, board).unwrap();
    assert_ne!(child(&b, one), damage);
    assert_eq!(trigger(&mut b, one), first);
    assert_eq!(child(&b, two), other);
    b.write(Some(&other_board), "dynamic", V::Number(20.));
    assert_eq!(trigger(&mut b, two), Fp::from(200));
    assert_eq!(b.board(Some(&other_board)).number("dynamic"), Some(20.5));
}

#[test]
fn b6_fear_cage_scales_before_ramping_and_skips_damage_listeners() {
    let key = "enemy_wlfmster_fearcage";
    let board = enemy_data("enemy_1535_wlfmster")
        .skills
        .into_iter()
        .find(|s| s.prefab_key == "FearCage")
        .unwrap()
        .board
        .unwrap()
        .blackboard;
    let ratio = Fp::from_float(board.number("hp_ratio").unwrap());
    let ramp = Fp::from(1) / Fp::from_float(board.number("duration_bleed").unwrap());
    for skip in [true, false] {
        let loaded = read(key, Event::BuffTrigger, &[], |l| {
            assert_eq!(l[0]["_skipModifierEvent"], true);
            if !skip {
                l[0]["_skipModifierEvent"] = json!(false);
            }
        })
        .unwrap();
        let (mut b, target, source) = pair(loaded);
        let mut data = BuffData::from(Buff {
            key: key.into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![crate::engine::Flag::Invincible],
        });
        data.template = Some(key.into());
        data.trigger = Some(crate::entity::Trigger {
            count: -1,
            interval: Fp::from(1),
            first: Fp::from(-1),
            waits: true,
        });
        b.create_buff(
            (target, Some(source)),
            &Arc::new(data),
            board.clone(),
            None,
            None,
        )
        .unwrap();
        let hp = b.unit(target).hp;
        assert!(b.trigger_buffs(target, &[key.into()], None, (false, false)));
        let damage = ratio * b.unit(target).max_hp() * ramp;
        assert_eq!(
            hp - b.unit(target).hp,
            if skip { damage } else { Fp::default() }
        );
    }
}

#[test]
fn blood_fog_keeps_tile_selectors_and_rejects_unit_selectors() {
    use crate::stage::AssetKind::{Enemy, Skill};
    use crate::stage::prefab::shipped::Shipped;
    let mut shipped = Shipped::open();
    let class = "ProjectileToTileAbility";
    for (kind, key, unit_selector) in [
        (Enemy, "enemy_1547_blord", 8342204107274517195_i64),
        (Skill, "sktok_bldore", 3818124871771649908_i64),
    ] {
        shipped.ability(kind, key, class).unwrap();
        shipped.set(
            kind,
            key,
            (class, "_selector"),
            serde_json::json!([0, unit_selector]),
        );
        let error = shipped.ability(kind, key, class).err().unwrap().to_string();
        assert!(error.contains("require a selector of units"), "{error}");
    }
}

#[test]
fn blood_fog_ramps_before_magic_resistance() {
    let key = "enemy_blord_fog_damage";
    let loaded = read(key, Event::BuffTrigger, &[], |_| {}).unwrap();
    let board = enemy_data("enemy_1547_blord")
        .skills
        .into_iter()
        .find(|s| s.prefab_key == "BloodFog")
        .unwrap()
        .board
        .unwrap()
        .blackboard;
    let (mut b, target, source) = pair(loaded);
    let mut data = BuffData::from(Buff {
        key: key.into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    });
    data.template = Some(key.into());
    data.trigger = Some(crate::entity::Trigger {
        count: -1,
        interval: Fp::from(1),
        first: Fp::from(-1),
        waits: true,
    });
    b.create_buff((target, Some(source)), &Arc::new(data), board, None, None)
        .unwrap();
    for res in [0, 50] {
        let mut b = b.clone();
        b.unit_mut(target).overwrite(Attribute::Res, Fp::from(res));
        let hp = b.unit(target).hp;
        assert!(b.trigger_buffs(target, &[key.into()], None, (false, false)));
        let raw = Fp::from(50) + Fp::from(150) * (Fp::from(1) / Fp::from(10));
        let info = AttackInfo::new(raw, DamageType::Arts, Fp::from(1));
        assert_eq!(
            hp - b.unit(target).hp,
            b.unit(target).calculate(&info, None)
        );
    }
}

#[test]
fn bleeding_dragon_fire_rejects_other_damage_rules() {
    let key = "dragon_fire[damage]";
    for (field, invalid) in [
        ("_damageType", json!("PHYSICAL")),
        ("_attackType", json!("SPLASH")),
        ("_elementDamageType", json!("FIRE")),
        ("_isRatioToMaxHp", json!(1)),
        ("_isIncreasingToCap", json!(false)),
        ("_isEnvDamage", json!(true)),
        ("_skipModifierEvent", json!(1)),
        ("_ignoreForSp", json!("true")),
        ("_baseDamageKey", json!(1)),
        ("_damageKey", json!("")),
        ("_durationToIncreaseKey", json!("")),
    ] {
        reject(key, Event::BuffTrigger, field, |l| l[0][field] = invalid);
    }
    let loaded = read(key, Event::BuffTrigger, &[], |l| {
        l[0]["_ignoreForSp"] = json!(false)
    })
    .unwrap();
    let node = loaded[key].lists[&Event::BuffTrigger].shared(0);
    assert_eq!(node.allowed_source(), BUFF);
    assert_eq!(node.purpose(), 1);
}

#[test]
fn hsguma_reflects_her_attack_or_the_incoming_value() {
    let key = "inverse_damage";
    for sourced in [true, false] {
        let loaded = read(key, Event::TakeDamage, &[], |l| {
            l[0]["_hasSource"] = json!(sourced)
        })
        .unwrap();
        let (mut b, owner, attacker) = pair(loaded);
        b.unit_mut(attacker).side = BattleSide::Enemy;
        let bb = skill("skchr_hsguma_2");
        let incoming = Fp::from(100);
        let atk = if sourced {
            b.unit(owner).atk()
        } else {
            incoming
        };
        let info = AttackInfo::new(
            atk,
            DamageType::Physical,
            Fp::from_float(bb.number("atk_scale").unwrap()),
        );
        let expected = b
            .unit(attacker)
            .calculate(&info, sourced.then(|| b.unit(owner)));
        let hp = b.unit(attacker).hp;
        attach(&mut b, owner, owner, key, bb);
        let mut hit = damage(&b, attacker, owner, incoming);
        b.raise_modifier(Event::TakeDamage, owner, &mut hit);
        assert_eq!(b.unit(attacker).hp, hp - expected);
        assert_eq!(hit.value(), incoming);
    }
    reject(key, Event::TakeDamage, "_damageType", |l| {
        l[0]["_damageType"] = json!("MIXED")
    });
    reject(key, Event::TakeDamage, "_damageTypeKey", |l| {
        l[0]["_damageTypeKey"] = json!("type")
    });
}

#[test]
fn utage_only_heals_on_the_opposite_side() {
    let key = "utage_trait";
    let loaded = read(key, Event::OutputDamage, &[], |_| {}).unwrap();
    let (mut b, from, to) = pair(loaded);
    let file = Path::new("data/gamedata/excel/character_table.json");
    let bb = Log::load(|log| {
        let row = Table::new(file.into()).get(log, "char_337_utage")?.unwrap();
        let last = row["trait"]["candidates"]
            .as_array()
            .unwrap()
            .last()
            .unwrap();
        Blackboard::read(&Field::root(log, file, &last["blackboard"]))
    })
    .unwrap();
    let value = Fp::from(bb.int("value").unwrap());
    attach(&mut b, from, from, key, bb);
    for side in [BattleSide::Enemy, BattleSide::Ally] {
        b.unit_mut(to).side = side;
        b.unit_mut(from).hp = Fp::from(10);
        let mut hit = damage(&b, from, to, Fp::from(1));
        b.raise_modifier(Event::OutputDamage, from, &mut hit);
        let extra = if side == BattleSide::Enemy {
            value
        } else {
            Fp::default()
        };
        assert_eq!(b.unit(from).hp, Fp::from(10) + extra);
    }
    reject(key, Event::OutputDamage, "_sideMask", |l| {
        l[0]["_sideMask"] = json!("OTHER")
    });
}

#[test]
fn kazema_takes_half_the_current_hp_even_below_maximum() {
    let key = "kazema_s_2";
    let loaded = read(key, Event::BuffStart, &[], |l| only(l, 0)).unwrap();
    let (base, owner, _) = pair(loaded);
    for hp in [600, 400, 1] {
        let mut b = base.clone();
        b.unit_mut(owner).hp = Fp::from(hp);
        attach(&mut b, owner, owner, key, skill("skchr_kazema_2"));
        assert_eq!(b.unit(owner).hp, Fp::from((hp / 2).max(1)));
    }
    reject(key, Event::BuffStart, "_applyWay", |l| {
        only(l, 0);
        l[0]["_applyWay"] = json!("UNKNOWN");
    });
}

#[test]
fn dsdivi_deducts_missing_health_instead_of_setting_hp() {
    let key = "dsdivi_tr_1[copy_hp]";
    for ratio in [true, false] {
        let loaded = read(key, Event::BuffStart, &[], |l| {
            l[0]["_copyByRatio"] = json!(ratio)
        })
        .unwrap();
        let (mut b, to, from) = pair(loaded);
        let half = b.unit(from).max_hp() / Fp::from(2);
        b.unit_mut(from).hp = half;
        let hp = b.unit(to).max_hp() - Fp::from(10);
        b.unit_mut(to).hp = hp;
        let lost = if ratio {
            b.unit(to).max_hp() / Fp::from(2)
        } else {
            half
        };
        attach(&mut b, to, from, key, Blackboard::default());
        assert_eq!(b.unit(to).hp, hp - lost);
    }
    reject(key, Event::BuffStart, "_skipModifierEvent", |l| {
        l[0]["_skipModifierEvent"] = json!(1)
    });
}

#[test]
fn puzzle_counts_the_snapshot_and_only_changes_display_at_the_threshold() {
    let key = "puzzle_s_2[damage]";
    let loaded = read(key, Event::BuffTrigger, &[], |_| {}).unwrap();
    let (mut base, to, from) = pair(loaded);
    let mut bb = skill("skchr_puzzle_2").attack();
    let count = bb.int("max_cnt").unwrap();
    bb.put("cnt", V::Number(count as f32));
    let scale = Fp::from_float(bb.number("atk_scale_2").unwrap()) * Fp::from(count);
    let snapshot = base.unit(from).atk();
    let info = AttackInfo::new(snapshot, DamageType::Arts, scale);
    let damage = base.unit(to).calculate(&info, Some(base.unit(from)));
    attach(&mut base, to, from, key, bb);
    let add = AttributeModifier {
        attribute: Attribute::Atk,
        operation: Operation::Addition,
        value: Fp::from(200),
    };
    base.add_buff(
        from,
        None,
        Buff {
            key: "extra".into(),
            lifetime: None,
            modifiers: vec![add],
            flags: vec![],
        },
    )
    .unwrap()
    .unwrap();
    assert_ne!(base.unit(from).atk(), snapshot);
    for limit in [count, count + 1] {
        let mut b = base.clone();
        let buff = b.enabled_buffs(to, key, By::Anyone).next().unwrap();
        let board = b.unit(to).buffs.board(buff.uid).cloned();
        b.write(board.as_ref(), "max_cnt", V::Number(limit as f32));
        let seen = Arc::new(Mutex::new(None));
        let log = seen.clone();
        let listener: Listener = Arc::new(move |_, (_, arg)| {
            if let Arg::Modifier(m) = arg {
                *log.lock().unwrap() = Some(m)
            }
        });
        b.events
            .listen(BattleEvent::AppliedModifier, false, &listener);
        let before = b.unit(to).hp;
        assert!(b.trigger_buffs(to, &[key.into()], None, (false, true)));
        let lock = seen.lock().unwrap();
        let hit = lock.as_ref().unwrap();
        assert_eq!(hit.source(&b), Some(from));
        assert_eq!(hit.has(1 << 11), count == limit);
        assert_eq!(before - b.unit(to).hp, damage);
    }
    reject(key, Event::BuffTrigger, "_buffCnt", |l| {
        l[0]["_buffCnt"] = json!(5)
    });
}

#[test]
fn rgrdmn_heals_from_damage_not_real_delta() {
    let key = "vampire_new";
    let loaded = read(key, Event::AfterOutputDamage, &[], |_| {}).unwrap();
    let (base, from, to) = pair(loaded);
    let bb = enemy("enemy_1114_rgrdmn", "vampire");
    for enabled in [true, false] {
        let mut b = base.clone();
        let mut data = bb.clone();
        if !enabled {
            data.put("heal_scale", V::Number(0.));
        }
        attach(&mut b, from, from, key, data);
        b.unit_mut(from).hp = Fp::from(10);
        let mut hit = damage(&b, from, to, Fp::from(100));
        hit.real_delta = Fp::from(-25);
        b.raise_modifier(Event::AfterOutputDamage, from, &mut hit);
        assert_eq!(b.unit(from).hp, Fp::from(if enabled { 160 } else { 10 }));
        assert_eq!(hit.real_delta, Fp::from(-25));
    }
    reject(key, Event::AfterOutputDamage, "_healType", |l| {
        l[0]["_healType"] = json!("REAL")
    });
}

#[test]
fn ccheal_resamples_the_threshold_on_every_dynamic_heal() {
    let key = "ccheal_s_heal";
    let loaded = read(key, Event::BuffTrigger, &[], |_| {}).unwrap();
    let (mut b, to, from) = pair(loaded);
    let mut bb = skill("skchr_ccheal_1");
    bb.put("dynamic", V::Number(100.));
    attach(&mut b, to, from, key, bb.clone());
    for (ratio, scale) in [(0.5, "heal_scale_2"), (0.51, "heal_scale")] {
        let before = b.unit(to).max_hp() * Fp::from_float(ratio);
        b.unit_mut(to).hp = before;
        assert!(b.trigger_buffs(to, &[key.into()], None, (false, true)));
        assert_eq!(
            b.unit(to).hp - before,
            Fp::from(100) * Fp::from_float(bb.number(scale).unwrap())
        );
    }
    reject(key, Event::BuffTrigger, "_targetType", |l| {
        l[0]["_targetType"] = json!("UNKNOWN")
    });
}

#[test]
fn breeze_heals_only_the_neighbour_in_the_box() {
    let key = "breeze_range";
    let loaded = read(key, Event::BuffStart, &[], |_| {}).unwrap();
    let (base, anchor, from) = pair(loaded);
    let mut bb = skill("skchr_breeze_2").attack();
    bb.put("range_id", V::String("x-4".into()));
    for near in [true, false] {
        let mut b = base.clone();
        if !near {
            b.character_mut(from).tile.col += 3;
        }
        let low = Fp::from(10);
        b.unit_mut(anchor).hp = low;
        b.unit_mut(from).hp = low;
        let amount = b.unit(from).atk() * Fp::from_float(bb.number("scale").unwrap());
        attach(&mut b, anchor, from, key, bb.clone());
        assert_eq!(b.unit(anchor).hp, low);
        assert_eq!(b.unit(from).hp, if near { low + amount } else { low });
    }
    reject(key, Event::BuffStart, "targetMotion", |l| {
        l[0]["_targetOptions"]["targetMotion"] = json!("UNKNOWN")
    });
    reject(key, Event::BuffStart, "_createEffect", |l| {
        l[0]["_createEffect"] = json!(true)
    });
}

#[test]
fn cnvber_drains_only_a_marked_walker_in_the_circle() {
    let key = "enemy_cnvber[sp]";
    let loaded = read(key, Event::BuffStart, &["enemy_cnvber[fire]"], |_| {}).unwrap();
    let (mut base, to, owner) = pair(loaded);
    let data = enemy_data("enemy_10039_cnvber");
    let bb = &data.skills[0].board.as_ref().unwrap().blackboard;
    base.add_buff(
        to,
        None,
        Buff {
            key: "enemy_cnvfire[passive]".into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        },
    )
    .unwrap()
    .unwrap();
    let sp = &mut base.unit_mut(to).sp;
    sp.max = 10;
    sp.kinds = 1;
    sp.set(Fp::from(5));
    for (mode, left) in [(MotionMode::Walk, 2), (MotionMode::Fly, 5)] {
        let mut b = base.clone();
        b.change_motion(to, Some(mode));
        attach(&mut b, owner, owner, key, bb.clone());
        assert_eq!(b.unit(to).sp.value(), Fp::from(left));
    }
    reject(key, Event::BuffStart, "_checkInArcCircle", |l| {
        l[0]["_checkInArcCircle"] = json!(true)
    });
    reject(key, Event::BuffStart, "_postFilter", |l| {
        l[0]["_limitCount"] = json!(true);
        l[0]["_count"] = json!(1);
        l[0]["_postFilter"] = json!("HP_RATIO_ASC");
    });
}

/// 31C88E8 ranks only with `_limitCount`, which the shipped node leaves off; 2B07794 puts who sleeps last and
/// drops who is immune to it.
#[test]
fn cnvber_drains_all_in_the_circle_but_under_a_limit_the_sleeping_last() {
    let key = "enemy_cnvber[sp]";
    let data = enemy_data("enemy_10039_cnvber");
    let bb = &data.skills[0].board.as_ref().unwrap().blackboard;
    let sleep = |combos, combo_immunes| {
        let mut data = BuffData::from(Buff {
            key: "sleep".into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        });
        data.masks.combos = combos;
        data.masks.combo_immunes = combo_immunes;
        Arc::new(data)
    };
    let (asleep, immune) = (sleep(1, 0), sleep(0, 1));
    // Whether the hated and the other one lose SP, with what each of them has.
    let drained = |limit: Option<i32>, given: [Option<&Arc<BuffData>>; 2]| {
        let loaded = read(key, Event::BuffStart, &["enemy_cnvber[fire]"], |l| {
            l[0]["_postFilter"] = json!("HATRED_DES_SLEEPING_LAST_EXCLUDE_SLEEP_IMMUNE");
            if let Some(count) = limit {
                l[0]["_limitCount"] = json!(true);
                l[0]["_count"] = json!(count);
            }
        });
        let (mut b, hated, other) = pair(loaded.unwrap());
        for (id, given) in [hated, other].into_iter().zip(given) {
            let mark = Buff {
                key: "enemy_cnvfire[passive]".into(),
                lifetime: None,
                modifiers: vec![],
                flags: vec![],
            };
            b.add_buff(id, None, mark).unwrap().unwrap();
            let sp = &mut b.unit_mut(id).sp;
            sp.max = 10;
            sp.kinds = 1;
            sp.set(Fp::from(5));
            if let Some(data) = given {
                b.create_buff((id, Some(id)), data, Blackboard::default(), None, None)
                    .unwrap();
            }
        }
        b.unit_mut(hated)
            .overwrite(Attribute::TauntLevel, Fp::from(1));
        attach(&mut b, other, other, key, bb.clone());
        [hated, other].map(|id| b.unit(id).sp.value() == Fp::from(2))
    };
    let (asleep, immune) = (Some(&asleep), Some(&immune));
    assert_eq!(drained(None, [asleep, immune]), [true, true]);
    assert_eq!(drained(Some(1), [None, None]), [true, false]);
    assert_eq!(drained(Some(1), [asleep, None]), [false, true]);
    assert_eq!(drained(Some(2), [asleep, None]), [true, true]);
    assert_eq!(drained(Some(1), [asleep, asleep]), [true, false]);
    assert_eq!(drained(Some(1), [asleep, immune]), [true, false]);
    assert_eq!(drained(Some(2), [asleep, immune]), [true, false]);
}
