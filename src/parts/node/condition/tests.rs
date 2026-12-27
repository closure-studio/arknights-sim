use crate::engine::{
    Attribute, BattleController as Battle, Blackboard, BlackboardValue, Buff, BuffData, BuffEvent,
    BuffId, By, DamageType, EnemyState, Flag, Fp, InstanceId, Modifier, ObjectPtr, Reason,
    action::BUFF,
    context::{AttackInfo, Layer},
    edited_neighbours,
    scheduler::MAIN,
};
use crate::entity::{Masks, Provider};
use crate::parts::{
    NODES,
    buff::BuffTable,
    node::{Subject, Templates, User},
};
use crate::read::{Field, Log, Table};
use crate::stage::{
    GameData, Run,
    prefab::shipped::{LEVEL_INPUTS, scheduler_nodes},
};
use std::{collections::BTreeMap, path::Path, sync::Arc};

fn talent(character: &str, talent: usize, candidate: usize) -> Blackboard {
    let file = Path::new("data/excel/character_table.json");
    Log::load(|log| {
        let row = Table::new(file.into()).get(log, character)?.unwrap();
        let board = &row["talents"][talent]["candidates"][candidate]["blackboard"];
        Blackboard::read(&Field::root(log, file, board))
    })
    .unwrap()
}

fn enemy_talent(enemy: &str, prefix: &str) -> Blackboard {
    let file = Path::new("data/levels/enemydata/enemy_database.json");
    Log::load(|log| {
        let db = log.json(file)?;
        let row = db["enemies"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["key"] == enemy)
            .unwrap();
        let board = &row["value"][0]["enemyData"]["talentBlackboard"];
        Ok(Blackboard::read(&Field::root(log, file, board))?.project(prefix))
    })
    .unwrap()
}

fn attach(b: &mut Battle, id: InstanceId, name: &str, board: Blackboard) -> BuffId {
    let file = Path::new("data/battle/buff_template_data.json");
    let root = Path::new("data");
    let table = Table::new(file.into());
    let read = Log::load(|log| {
        let mut raw = BTreeMap::new();
        for key in [name, "empty"] {
            raw.insert(key.into(), table.get(log, key)?.unwrap());
        }
        let buffs = BuffTable::new(root);
        let breaks = BTreeMap::new();
        let mut t = Templates::new(NODES, &raw, (&buffs, &breaks), (root, &LEVEL_INPUTS));
        t.read(
            &[(name, Subject { own: true })],
            &board,
            User {
                log,
                file,
                path: name,
            },
        )?;
        Ok(t.read)
    })
    .unwrap();
    Arc::make_mut(&mut b.running_game().run)
        .templates
        .extend(read);
    let mut data = BuffData::from(Buff {
        key: name.into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    });
    data.template = Some(name.into());
    b.create_buff((id, Some(id)), &Arc::new(data), board, None, None)
        .unwrap()
}

#[test]
fn kroos_rolls_once_per_calculation_and_only_a_hit_stuns() {
    let (mut base, target, owner) = edited_neighbours(|_| {});
    let high = talent("char_1021_kroos2", 0, 2);
    let low = talent("char_1021_kroos2", 0, 0);
    let scale = Fp::from_float(high.number("atk_scale").unwrap());
    let low_p = low.number("prob").unwrap();
    let high_p = high.number("prob").unwrap();
    while !(low_p + 1e-5..high_p).contains(&base.random_imp().clone().value()) {
        base.random_imp().next();
    }
    let mut expected = base.random_imp().clone();
    expected.next();
    let next = expected.next();
    for (board, hit) in [(high, true), (low, false)] {
        let mut b = base.clone();
        attach(&mut b, owner, "kroos2_t_1[critical]", board);
        let mut info = AttackInfo::new(Fp::from(1), DamageType::Physical, Fp::from(1));
        b.calculate_damage(Some(owner), target, &mut info, true);
        assert_eq!(info.atk_scale, if hit { scale } else { Fp::from(1) });
        assert_eq!(b.unit(target).has(Flag::Stunned), hit);
        assert_eq!(b.random_imp().next(), next);
    }
}

#[test]
fn cqbw_only_amplifies_the_named_stun() {
    let (mut base, _, owner) = edited_neighbours(|_| {});
    let board = talent("char_113_cqbw", 1, 0);
    let scale = Fp::from_float(board.number("damage_scale").unwrap());
    attach(&mut base, owner, "cqbw_t_2", board);
    for (flag, expected) in [
        (Flag::Stunned, scale),
        (Flag::StunnedNoAmplifyDamage, Fp::from(1)),
    ] {
        let mut b = base.clone();
        b.give_flags(owner, Provider::State, &[flag], true);
        assert!(b.unit(owner).stunned());
        let info = AttackInfo::new(Fp::from(1), DamageType::Physical, Fp::from(1));
        let mut hit = Modifier::damage(Fp::from(1), &info, None, ObjectPtr::new(&b, owner));
        b.raise_modifier(BuffEvent::TakeDamage, owner, &mut hit);
        assert_eq!(hit.value(), expected);
    }
}

#[test]
fn crosly_ends_on_any_listed_flag_when_counters_change() {
    let (mut b, _, owner) = edited_neighbours(|_| {});
    let buff = attach(&mut b, owner, "crosly_s_2[end]", Blackboard::default());
    b.give_flags(owner, Provider::State, &[Flag::Cold], true);
    assert!(b.unit(owner).buffs.is_enabled(buff.uid));
    b.give_flags(owner, Provider::State, &[Flag::Cold], false);
    b.give_flags(owner, Provider::State, &[Flag::Frozen], true);
    assert!(!b.unit(owner).buffs.mapped(buff.uid));
}

#[test]
fn sfji_spends_one_count_per_output_until_zero_and_an_absent_delta_assigns_the_literal() {
    let (base, _, owner) = edited_neighbours(|_| {});
    let board = enemy_talent("enemy_1207_sfji", "DeadSpawn.");
    for (has_delta, expected) in [(true, [3., 2., 1., 0., 0.]), (false, [0.; 5])] {
        let mut b = base.clone();
        let mut board = board.clone();
        if !has_delta {
            board.remove("cnt_add");
        }
        let buff = attach(&mut b, owner, "enemy_dead_spawn[sfji]", board);
        let h = b.unit(owner).buffs.board(buff.uid).unwrap().clone();
        assert_eq!(b.board(Some(&h)).number("cnt"), Some(4.));
        for count in expected {
            b.raise(BuffEvent::OutputAtkOrHeal, owner, Layer::default());
            assert_eq!(b.board(Some(&h)).number("cnt"), Some(count));
        }
    }
}

#[test]
fn wldef_writes_before_the_next_after_attack_and_does_not_repeat_the_grant() {
    let (mut b, _, owner) = edited_neighbours(|_| {});
    let buff = attach(&mut b, owner, "enemy_wldef_t_hide", Blackboard::default());
    let h = b.unit(owner).buffs.board(buff.uid).unwrap().clone();
    let done = |b: &Battle| {
        b.enabled_buffs(owner, "enemy_wldef_t_hide[done]", By::Anyone)
            .next()
    };
    assert_eq!(b.board(Some(&h)).number("active"), Some(0.));
    b.raise(BuffEvent::AfterAttack, owner, Layer::default());
    assert_eq!(b.board(Some(&h)).number("active"), Some(1.));
    let first = done(&b).unwrap();
    assert!(b.remove_buff(first));
    b.raise(BuffEvent::AfterAttack, owner, Layer::default());
    assert!(done(&b).is_none());
}

#[test]
fn a_checked_copy_distinguishes_a_missing_key_from_a_text_entry() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let lists = scheduler_nodes(
        &[("ModifyBlackboard", "hbound_t_1[hitrate]")],
        Arc::make_mut(&mut b.running_game().run),
    );
    let mut s = b.snapshot();
    let h = b.boards.insert(Blackboard::default());
    assert!(!b.run_actions(&lists[0], Some(&h), BUFF, &mut s));
    assert!(!b.board(Some(&h)).has("cached_mass"));
    b.write(
        Some(&h),
        "current_mass",
        BlackboardValue::String(b.character_data(owner).sub_profession.clone()),
    );
    assert!(b.run_actions(&lists[0], Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).number("cached_mass"), Some(0.));
    let mass = b.unit(owner).get(Attribute::MassLevel).as_float();
    b.write(Some(&h), "current_mass", BlackboardValue::Number(mass));
    assert!(b.run_actions(&lists[0], Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).number("cached_mass"), Some(mass));
}

#[test]
fn dscout_listener_only_finishes_below_the_hp_threshold() {
    let (mut b, owner, _) = edited_neighbours(|_| {});
    let board = enemy_talent("enemy_1073_dscout", "warn.");
    let threshold = Fp::from_float(board.number("hp_ratio").unwrap());
    let name = "enemy_hp_listener";
    let buff = attach(&mut b, owner, name, board);
    let at = b.unit(owner).max_hp() * threshold;
    for (hp, enabled) in [(at, true), (at - Fp::from(1), false)] {
        b.unit_mut(owner).hp = hp;
        assert!(b.trigger_buffs(owner, &[name.into()], None, (false, true)));
        assert_eq!(b.unit(owner).buffs.is_enabled(buff.uid), enabled);
    }
}

#[test]
fn audio_requires_a_target_and_its_success_allows_the_following_finish() {
    let (mut b, _, owner) = edited_neighbours(|_| {});
    let name = "yukari_s_1[audio]";
    let buff = attach(&mut b, owner, name, Blackboard::default());
    let lists = b.unit(owner).buffs.lists(buff.uid).unwrap().clone();
    let mut s = b.snapshot();
    assert!(
        !lists[&BuffEvent::BuffTrigger]
            .node(0)
            .execute(&mut b, None, BUFF, &mut s)
    );
    assert!(b.unit(owner).buffs.is_enabled(buff.uid));
    assert!(b.trigger_buffs(owner, &[name.into()], None, (false, true)));
    assert!(!b.unit(owner).buffs.is_enabled(buff.uid));
}

#[test]
fn izsvas_audio_checks_immunity_not_the_frozen_state() {
    let (mut b, _, owner) = edited_neighbours(|_| {});
    let buff = attach(&mut b, owner, "enemy_izsvas_audio", Blackboard::default());
    let lists = b.unit(owner).buffs.lists(buff.uid).unwrap().clone();
    let mut s = b.snapshot();
    s.buff = Some(buff);
    b.give_flags(owner, Provider::State, &[Flag::Frozen], true);
    assert!(b.run_actions(&lists[&BuffEvent::BuffStart], None, BUFF, &mut s));
    let masks = Masks {
        immunes: Flag::Frozen.bit(),
        ..Masks::default()
    };
    b.unit_mut(owner)
        .attributes
        .flags
        .add(Provider::Skill, &masks);
    assert!(!b.run_actions(&lists[&BuffEvent::BuffStart], None, BUFF, &mut s));
    s.buff = None;
    assert!(
        !lists[&BuffEvent::BuffStart]
            .node(0)
            .execute(&mut b, None, BUFF, &mut s)
    );
}

#[test]
fn spare_shot_selects_the_sniper_and_not_the_defender() {
    let (mut b, tank, sniper) = edited_neighbours(|_| {});
    let lists = scheduler_nodes(
        &[("CheckTargetProfession", "chen2_t_002[spareShot]")],
        Arc::make_mut(&mut b.running_game().run),
    );
    let mut s = b.snapshot();
    for (id, passes) in [(sniper, true), (tank, false)] {
        s.buff = Some(attach(&mut b, id, "empty", Blackboard::default()));
        assert_eq!(b.run_actions(&lists[0], None, BUFF, &mut s), passes);
    }
}

#[test]
fn the_drone_tag_push_state_and_reason_for_leaving_are_independent() {
    let data = GameData::open(Path::new("data")).unwrap();
    let mut run = Run::load(&data, "main_00-06", &LEVEL_INPUTS, &Default::default()).unwrap();
    let nodes = scheduler_nodes(
        &[
            ("CheckFilterTag", "enemy_carrier_t"),
            ("CheckEnemyUnbalanced", "enemy_cbjedi_bleed"),
            ("FilterDeathReason", "enemy_magmot_summon"),
        ],
        &mut run,
    );
    let [drone, pushed, fell] = &nodes[..] else {
        unreachable!()
    };
    let mut b = Battle::new(0);
    b.start_game(Arc::new(run));
    let [ground, air] = ["enemy_1007_slime", "enemy_1005_yokai"].map(|key| {
        let stage = b.stage();
        let action = stage
            .waves
            .iter()
            .flat_map(|w| &w.fragments)
            .flat_map(|f| &f.actions)
            .find(|a| a.key.as_deref() == Some(key))
            .unwrap();
        let route = stage.routes.level[action.route_index as usize]
            .clone()
            .unwrap();
        let id = b
            .spawn_with_route(MAIN, key, route, &Default::default())
            .unwrap();
        assert_eq!(b.enemy(id).prefab_key(), key);
        id
    });
    while b.enemy(ground).state() == Some(EnemyState::Born) {
        assert!(b.fixed_frame_cnt() < 90);
        b.on_tick(|_, _| {});
    }
    assert!(b.alive(ground) && b.alive(air));
    assert_eq!(b.enemy(ground).state(), Some(EnemyState::Move));
    let mut s = b.snapshot();
    let h = b.boards.insert(Blackboard::default());
    for (id, tagged) in [(air, true), (ground, false)] {
        s.buff = Some(attach(&mut b, id, "empty", Blackboard::default()));
        assert_eq!(b.run_actions(drone, Some(&h), BUFF, &mut s), tagged);
    }
    assert!(!b.run_actions(pushed, None, BUFF, &mut s));
    b.knock_back(ground, (1., 0.), 450., true);
    assert_eq!(b.enemy(ground).state(), Some(EnemyState::Unbalance));
    assert!(b.run_actions(pushed, None, BUFF, &mut s));
    s.target = Some(ground);
    for (reason, matches) in [(Reason::HpZero, false), (Reason::Falldown, true)] {
        let mut fork = b.clone();
        fork.finish_me(ground, reason);
        assert_eq!(fork.unit(ground).finish_reason, Some(reason));
        assert_eq!(fork.run_actions(fell, None, BUFF, &mut s), matches);
    }
}
