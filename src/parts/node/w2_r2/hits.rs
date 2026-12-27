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
    let file = Path::new("data/excel/character_table.json");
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
        l[0]["_postFilter"] = json!("HATRED_DES_SLEEPING_LAST_EXCLUDE_SLEEP_IMMUNE");
    });
}
