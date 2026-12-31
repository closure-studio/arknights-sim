use super::*;

#[test]
fn b3_lmlee_excludes_locked_attack_targets_not_the_range_anchor() {
    use crate::{
        engine::{BuffEvent, ability::Channel},
        trace::Event,
    };
    let key = "lmlee_s_3[knockback]";
    let loaded = templates(
        &[key, "empty", "knockback[relative]"],
        &Blackboard::default(),
    )
    .unwrap();
    let list = loaded[key].lists[&BuffEvent::BuffStart].clone();
    let (mut b, source, other) = edited_neighbours(|run| run.templates.extend(loaded));
    let enemy = moving_enemy(&mut b);
    let attack = b.channel(source, Channel::Attack).unwrap();
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, source, source));
    s.target = Some(enemy);
    let h = b.boards.insert(Blackboard::default());
    let ptr = ObjectPtr::new(&b, enemy);
    for (targets, expected) in [
        (vec![], true),
        (vec![ObjectPtr::NULL, ObjectPtr::new(&b, other)], true),
        (vec![ObjectPtr::NULL, ptr], false),
    ] {
        let mut b = b.clone();
        b.ability_mut(&attack).cast.targets = targets;
        let start = b.trace().unwrap().len();
        assert_eq!(
            b.run_node(&list, 3, true, Some(&h), BUFF, &mut s.clone()),
            Some(true)
        );
        let granted = b.trace().unwrap()[start..].iter().any(|row| {
            matches!(&row.event, Event::BuffNew { uid, key: name, .. } if *uid == b.instance_uid(enemy) && name == key)
        });
        assert_eq!(granted, expected);
    }
}

#[test]
fn b3_tippi_explicit_auto_request_does_not_search_the_never_trigger() {
    use crate::stage::SkillType;
    let trigger = node("tippi_s_2[trigger]", "TriggerAutoSkill", "_useInputTarget");
    let (mut b, id, s) = w3_r3::deployed("char_4191_tippi", 1, 3);
    let full = Fp::from(b.unit(id).sp.max);
    b.unit_mut(id).sp.set(full);
    assert_eq!(b.skill(id).kind, SkillType::Auto);
    for (kind, expected) in [(SkillType::Manual, false), (SkillType::Auto, true)] {
        let mut b = b.clone();
        b.skill_mut(id).kind = kind;
        assert!(b.skill_available(id));
        assert_eq!(
            b.run_actions(&trigger, None, BUFF, &mut s.clone()),
            expected
        );
        assert_eq!(
            b.unit(id).sp.value(),
            if expected { Fp::from(0) } else { full }
        );
    }
}

#[test]
fn murad_measures_the_buff_pair_and_checks_the_owners_current_block_mode() {
    let distance = node(
        "enemy_murad_pollut_buff",
        "AssignManhattanDistanceToBB",
        "_sourceType",
    );
    let walk = node(
        "enemy_murad_pollut_buff[ally]",
        "CheckBlockMode",
        "_blockMode",
    );
    let (mut b, id, other, mut s) = owner();
    s.source = Some(id);
    s.target = Some(id);
    s.buff = Some(attach(&mut b, id, other));
    let h = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&distance, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).int("distance"), Some(1));
    assert!(b.run_actions(&walk, None, BUFF, &mut s));
    b.change_block_mode(id, Some(MotionMode::Fly));
    assert!(!b.run_actions(&walk, None, BUFF, &mut s));
    s.buff = None;
    assert!(!b.run_actions(&distance, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).int("distance"), Some(1));
}

#[test]
fn murad_grants_only_to_covered_professions_and_inherits_the_parent_source() {
    use crate::{engine::BuffEvent, trace::Event};
    let key = "enemy_murad_check_appear";
    let child = "enemy_murad_check_appear[sp_recover]";
    let loaded = templates(&[key, child, "empty"], &Blackboard::default()).unwrap();
    let list = loaded[key].lists[&BuffEvent::BuffTrigger].clone();
    let (mut b, id, other) = edited_neighbours(|run| run.templates.extend(loaded));
    let mut s = b.snapshot();
    s.source = Some(id);
    s.buff = Some(attach(&mut b, id, other));
    let h = b.boards.insert(Blackboard::default());
    let run = |b: &mut Battle| {
        let start = b.trace().unwrap().len();
        assert_eq!(
            b.run_node(&list, 0, true, Some(&h), BUFF, &mut s.clone()),
            Some(true)
        );
        b.trace().unwrap()[start..]
            .iter()
            .filter_map(|row| match &row.event {
                Event::BuffNew {
                    uid, source, key, ..
                } if key == child => Some((*uid, *source)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let source = b.instance_uid(other);
    assert_eq!(
        run(&mut b.clone()),
        [(b.instance_uid(id), source), (source, source)]
    );
    let data = b.character(id).data;
    std::sync::Arc::make_mut(&mut b.running_game().run).squad[data].profession =
        crate::parts::find(crate::parts::target::options::PROFESSIONS, "TRAP").unwrap();
    assert_eq!(run(&mut b), [(source, source)]);
}

#[test]
fn murad_finishes_the_named_buff_on_each_character_but_not_other_buffs() {
    let key = "enemy_murad_check_appear[sp_recover]";
    let list = node(
        "enemy_murad_passive_buff",
        "FinishBuffsOfEveryCharacterById",
        "_buffKey",
    );
    let (mut b, id, other, mut s) = owner();
    for to in [id, other] {
        for name in [key, "control"] {
            b.add_buff(
                to,
                Some(id),
                crate::engine::Buff {
                    key: name.into(),
                    lifetime: None,
                    modifiers: vec![],
                    flags: vec![],
                },
            )
            .unwrap()
            .unwrap();
            assert!(b.enabled_buffs(to, name, By::Anyone).next().is_some());
        }
    }
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    for to in [id, other] {
        assert!(b.enabled_buffs(to, key, By::Anyone).next().is_none());
        assert!(b.enabled_buffs(to, "control", By::Anyone).next().is_some());
    }
}

#[test]
fn murad_without_a_firewall_fails_before_reading_the_radiation_source() {
    let raw = row(
        "enemy_murad_check_appear",
        "CreateFirewallVulnerabilityButton",
    );
    let list = load(json!([raw])).unwrap();
    let (mut b, _, _, mut s) = owner();
    assert_eq!(b.run_node(&list, 0, true, None, BUFF, &mut s), Some(false));
    let data = crate::stage::GameData::open(Path::new("data")).unwrap();
    let err = Log::load(|log| {
        crate::parts::env::Env::read(
            (&data, &LEVEL_INPUTS, &mut Default::default()),
            log,
            "env_v073_mainline17_boss_ctrl",
            Blackboard::default(),
        )
    })
    .err()
    .unwrap()
    .to_string();
    assert!(err.contains("Mainline17BossManager"), "{err}");
}

#[test]
fn ayer_checks_the_snapshot_against_the_next_attack_skill_instance() {
    let list = node(
        "ayer_e_002_tr",
        "CheckCharacterNextAttackOrCombatSkill",
        "_targetType",
    );
    for (skill, expected) in [(0, true), (1, false)] {
        let (mut b, id, mut s) = w3_r3::deployed("char_294_ayer", skill, 3);
        s.ability = Some(b.main_skill(id));
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), expected);
        s.ability = Some(
            b.raw_channel(id, crate::engine::ability::Channel::Attack)
                .unwrap(),
        );
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
        s.ability = None;
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
    }
}

/// 32D566C: the tile that enemy_1563_fthlgj has set on fire, whichever way the tile is found.
#[test]
fn b3_fthlgj_burning_tile_is_that_of_the_target_or_of_the_snapshot() {
    let mut raw = row("enemy_fthlgj[damage_reduce_check]", "FilterTileBlackboard");
    let root = checked_node(raw.clone(), "_blackboardKey");
    raw["_useTargetRoottile"] = json!(false);
    let snapshot = load(json!([raw])).unwrap();
    raw["_useTargetOldTile"] = json!(true);
    let old = load(json!([raw])).unwrap();
    raw["_anotherKeyToCompare"] = json!("least");
    let other = load(json!([raw])).unwrap();
    let (mut b, _, _, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.source = Some(enemy);
    s.target = Some(enemy);
    let own = attach(&mut b, enemy, enemy);
    s.buff = Some(own);
    let at = b.root_tile(enemy).unwrap();
    let before = crate::stage::GridPosition { col: 0, ..at };
    b.enemy_mut(enemy).old_tile = Some(before);
    s.tile = Some(before);
    let lists = [&root, &snapshot, &old, &other];
    let empty = b.boards.insert(Blackboard::default());
    let holds = |b: &mut Battle, s: &Snapshot| {
        lists.map(|list| b.run_actions(list, Some(&empty), BUFF, &mut s.clone()))
    };
    assert_eq!(holds(&mut b, &s), [false; 4]);
    b.tile_mut(at).board.put("enemy_fthlgj_burn", V::Number(1.));
    assert_eq!(holds(&mut b, &s), [true, false, false, false]);
    b.tile_mut(before)
        .board
        .put("enemy_fthlgj_burn", V::Number(1.));
    assert_eq!(holds(&mut b, &s), [true; 4]);
    let board = b.boards.insert(Blackboard::default());
    b.write(Some(&board), "least", V::Number(1.));
    assert!(!b.run_actions(&other, Some(&board), BUFF, &mut s));
    s.tile = None;
    assert!(!b.run_actions(&snapshot, None, BUFF, &mut s));
}

/// 3373410: enemy_mutdek_passive puts a trap at `row` and `col`, for the enemies. The trap is one that main_11-18 has.
#[test]
fn b3_mutdek_spawns_at_the_place_of_the_board() {
    use crate::entity::BattleSide;
    use crate::stage::{GameData, Run};
    let mut raw = row("enemy_mutdek_passive", "SpawnTokenOnTileByBlackboard");
    let token = row("enemy_stmkgt_s[hero_hard]", "SpawnTokenOnRangeTile");
    raw["_tokenToSpawn"] = token["_tokenToSpawn"].clone();
    let list = checked_node(raw.clone(), "_rangeId");
    raw["_validTileBlackboard"] = json!("marked");
    // projectile_enemy_fthlgj_s2 has the trust under its other name.
    let inst = raw["_tokenToSpawn"]["inst"].as_object_mut().unwrap();
    let favor = inst.remove("favorPoint").unwrap();
    inst.insert("favorBattlePhase".into(), favor);
    let marked = load(json!([raw])).unwrap();
    raw["_validTileBlackboard"] = json!(null);
    raw["_excludeTileInBlackboard"] = json!(true);
    let others = load(json!([raw])).unwrap();
    let data = GameData::open(Path::new("data")).unwrap();
    let run = Run::load(&data, "main_11-18", &LEVEL_INPUTS, &Default::default()).unwrap();
    let mut b = Battle::new(0);
    b.start_game(run.into());
    let free = b
        .all_tiles()
        .find(|&g| b.bottom(g).is_none() && b.tile(g).buildable != 0)
        .unwrap();
    let mut s = b.snapshot();
    let mut spawns = |list: &ActionList, row: i32, mark: bool| {
        let mut b = b.clone();
        let board = b.boards.insert(Blackboard::default());
        b.write(Some(&board), "row", V::Number(row as f32));
        b.write(Some(&board), "col", V::Number(free.col as f32));
        if mark {
            b.tile_mut(free).board.put("marked", V::Number(0.));
        }
        let ran = b.run_actions(list, Some(&board), BUFF, &mut s);
        let who = b.bottom(free);
        (ran, who.map(|id| (b.unit(id).side, b.unit(id).direction)))
    };
    let here = Some((BattleSide::Enemy, 3));
    assert_eq!(spawns(&list, free.row, false), (true, here));
    assert_eq!(spawns(&list, 99, false), (false, None));
    assert_eq!(spawns(&marked, free.row, false), (true, None));
    assert_eq!(spawns(&marked, free.row, true), (true, here));
    assert_eq!(spawns(&others, free.row, false), (true, None));
}
