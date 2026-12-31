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

/// 32F5B30: the template of 能天使's bomb compares the source of the modifier with the cell on its board.
#[test]
fn a_grid_row_or_column_is_compared_with_the_board() {
    let same = "CheckTargetGridPositionRowOrColWithBB";
    let raw: Vec<_> = {
        let mut found = Vec::new();
        for (row, compare) in [(true, "LE"), (false, "GT")] {
            let mut node = super::row("check_at_tile", same);
            node["_checkRow"] = json!(row);
            node["_blackboardKey"] = json!(if row { "row" } else { "col" });
            node["_compareType"] = json!(compare);
            found.push(load(json!([node])).unwrap());
        }
        found
    };
    let (mut b, id, _, mut s) = owner();
    s.target = Some(id);
    assert_eq!(b.grid(id), crate::stage::GridPosition { row: 3, col: 5 });
    let board = b.boards.insert(Blackboard::default());
    for (list, key, cases) in [
        (&raw[0], "row", [(2., false), (3., true), (4., true)]),
        (&raw[1], "col", [(4., true), (5., false), (6., false)]),
    ] {
        // Not on the board: it is compared with zero.
        let zero = key == "col";
        assert_eq!(b.run_actions(list, Some(&board), BUFF, &mut s), zero);
        for (value, expected) in cases {
            b.write(Some(&board), key, V::Number(value));
            assert_eq!(b.run_actions(list, Some(&board), BUFF, &mut s), expected);
        }
    }
    s.target = None;
    assert!(!b.run_actions(&raw[0], Some(&board), BUFF, &mut s));
}

/// 335A8E8: the way leads to the root tile of the source, and ends with the buff.
#[test]
fn attraction_leads_to_the_root_tile_of_the_source() {
    let list = node(
        "abnormal_buff[attracted]",
        "AddAttractToTargetRootTile",
        "_sourceType",
    );
    let (mut b, id, other, mut s) = owner();
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, other));
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    let root = b.root_tile(other).unwrap();
    assert_eq!(root, crate::stage::GridPosition { row: 4, col: 5 });
    assert_eq!(b.enemy(enemy).attractions, [(s.buff.unwrap(), root)]);
    // An operator has no way to turn from.
    s.buff = Some(attach(&mut b, id, other));
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(b.enemy(enemy).attractions.len(), 1);
}

/// 31AB478-31AB4B4: her token and she herself lead to the same card; what stays in it is not what it can hold.
#[test]
fn the_card_of_a_token_gives_its_stock_or_its_most() {
    let key = "wang_s3_charge_token";
    let mut raw = row(key, "AssignTokenCardCntToBB");
    assert_eq!(raw["_countKey"], "max_cnt");
    let most = load(json!([raw.clone()])).unwrap();
    raw["_assignMaxCount"] = json!(false);
    raw["_countKey"] = json!("remaining_cnt");
    let left = load(json!([raw])).unwrap();
    let (mut b, token, host, mut s) = b1_nodes::hosted(("char_400_weedy", 2), true);
    let card = b.token_card(host).unwrap();
    b.card_mut(card).max_stack = 5;
    b.card_mut(card).stock = 2;
    let board = b.boards.insert(Blackboard::default());
    for id in [host, token] {
        s.buff = Some(attach(&mut b, id, id));
        b.write(Some(&board), "max_cnt", V::Number(0.));
        b.write(Some(&board), "remaining_cnt", V::Number(0.));
        assert!(b.run_actions(&most, Some(&board), BUFF, &mut s));
        assert!(b.run_actions(&left, Some(&board), BUFF, &mut s));
        assert_eq!(b.board(Some(&board)).int("max_cnt"), Some(5));
        assert_eq!(b.board(Some(&board)).int("remaining_cnt"), Some(2));
    }
    // An operator without a token has no such card.
    let (mut b, id, _, mut s) = owner();
    let board = b.boards.insert(Blackboard::default());
    s.buff = Some(attach(&mut b, id, id));
    assert!(!b.run_actions(&most, Some(&board), BUFF, &mut s));
    assert_eq!(b.board(Some(&board)).int("max_cnt"), None);
}

/// 32E7CF0 and 32E80C8: the stone asks whether it stands in the range of its host, whatever that one may attack.
#[test]
fn a_token_asks_for_the_range_of_its_host_without_the_options() {
    let raw = row("wang_stone1_t_1[trigger]", "CheckEntityInAttackRange");
    let list = load(json!([raw.clone()])).unwrap();
    let mut own = raw.clone();
    own["_useSourceHost"] = json!(false);
    let own = load(json!([own])).unwrap();
    let mut overlap = raw;
    overlap["_useOverlap"] = json!(true);
    let overlap = load(json!([overlap])).unwrap();
    let (mut b, token, host, mut s) = b1_nodes::hosted(("char_400_weedy", 2), true);
    s.buff = Some(attach(&mut b, token, token));
    let selector = b.mode_selector(host).unwrap();
    let tiles = b.find_tiles(&selector);
    let all: Vec<_> = b.all_tiles().collect();
    let outside = all.into_iter().find(|at| !tiles.contains(at)).unwrap();
    for (at, expected) in [(tiles[0], true), (outside, false)] {
        b.character_mut(token).tile = at;
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), expected);
        // She attacks enemies only, so that the leg with the options never takes the token.
        assert!(!b.run_actions(&overlap, None, BUFF, &mut s));
    }
    // Without a host there is no range, though the host has the tile in its own.
    b.character_mut(token).tile = tiles[0];
    s.buff = Some(attach(&mut b, host, host));
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    assert!(b.run_actions(&own, None, BUFF, &mut s));
}

/// 3015A8C: the spell of 傀影异格 runs its list once for each target, so that the target is never missing.
#[test]
fn a_spell_that_aims_checks_the_recovery_of_its_target() {
    use crate::entity::{AbilityEvent, Element};
    use crate::stage::{AssetKind::Skill, prefab::shipped::Shipped};
    let class = "AnimatedActionToTargetAbility";
    let found = Shipped::open().ability(Skill, "skchr_phatm2_3", class);
    let found = found.unwrap();
    let (mut b, id, other, mut s) = owner();
    b.unit_mut(id).searches = std::sync::Arc::new(found.searches);
    b.set_up_searches(id);
    let a = b.make_abilities(id, &found.specs).pop().unwrap();
    let class = b.ability(&a).class.clone();
    let list = class.event_actions(&b, &a, AbilityEvent::SpellOn).unwrap();
    s.target = Some(other);
    let mut first = |recovering, element| {
        let ep = &mut b.unit_mut(other).ep;
        (ep.recovering, ep.element) = (recovering, Some(element));
        let source = crate::engine::action::FROM_ABILITY;
        b.run_node(&list, 0, true, None, source, &mut s)
    };
    assert_eq!(first(true, Element::Sanity), Some(true));
    assert_eq!(first(false, Element::Sanity), Some(false));
    assert_eq!(first(true, Element::Fire), Some(false));
}

/// The stones of 望 write the allowed source of a class, which has no setter, into their files.
#[test]
fn a_written_allowed_source_has_to_be_that_of_the_class() {
    let mut raw = row("wang_stone1_t_1[trigger]", "AssignGridPositionToBlackboard");
    raw["allowedSource"] = json!("ALL");
    let list = load(json!([raw.clone()])).unwrap();
    let (mut b, id, _, mut s) = owner();
    s.buff = Some(attach(&mut b, id, id));
    let board = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    assert_eq!(b.board(Some(&board)).int("row"), Some(3));
    assert_eq!(b.board(Some(&board)).int("col"), Some(5));
    raw["allowedSource"] = json!("FROM_BUFF");
    let why = load(json!([raw])).unwrap_err().to_string();
    assert!(why.contains("allowedSource"), "{why}");
}

/// The board of what the stones of 望 give is a list that names its class. No other class is one.
#[test]
fn a_board_that_names_its_class_is_read_as_a_list() {
    use crate::stage::AssetKind;
    let raw =
        token_projectile::prefab_node(AssetKind::Character, "char_2027_wang", "CreateBuffAllowAll");
    let mut bad = raw.clone();
    let keys = [
        "wang_stone1_t[damage]",
        "wang_stone1_t[damage_audio]",
        "empty",
    ];
    let templates = BTreeMap::from(keys.map(|key| (key.to_owned(), template(key))));
    let load = |node| load_among(&templates, json!([node]), &mut None).0;
    let list = format!("{:?}", load(raw).unwrap());
    assert!(list.contains("base_atk_scale"), "{list}");
    bad["_buff"]["blackboard"]["$type"] = json!("Torappu.Other");
    let error = load(bad).unwrap_err().to_string();
    assert!(error.contains("blackboard"), "{error}");
}
