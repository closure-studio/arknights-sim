use super::*;
use crate::engine::{Attribute, CancelReason, SpawnResult};
use crate::entity::DamageType::{Arts, Physical};
use crate::stage::GridPosition;

#[test]
fn rockr_stun_reads_elapsed_time_even_on_an_unlimited_buff() {
    let list = node(
        "rockr_s_2[overload]",
        "AssignBuffExistingTimeIntoBlackboard",
        "_extraDurationKey",
    );
    let (mut b, id, mut s) = w3_r3::deployed("char_4040_rockr", 1, 4);
    for _ in 0..10 {
        b.on_tick(|_, _| {});
    }
    let elapsed = b
        .unit(id)
        .buffs
        .state(s.buff.unwrap().uid)
        .unwrap()
        .existing;
    assert!(elapsed > Fp::default());
    let h = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert_eq!(b.board(Some(&h)).number("stun"), Some(elapsed.as_float()));
    s.buff = None;
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
}

#[test]
fn rockr_overload_changes_the_limit_not_the_current_target_or_stack() {
    use crate::parts::ability::funnel::remote;
    let events = &template("rockr_s_2[overload]")["eventToActions"];
    let raise = checked_node(events["ON_BUFF_START"][0].clone(), "_resetToOne");
    let reset = checked_node(events["ON_BUFF_FINISH"][3].clone(), "_resetToOne");
    let (mut b, id, mut s) = w3_r3::deployed("char_4040_rockr", 1, 4);
    let h = b.boards.insert((*b.skill(id).board).clone());
    let scale = b.board(Some(&h)).number("scale").unwrap();
    let talent = remote::talent(&b, id).unwrap();
    let attack = b.main_skill(id);
    let target = moving_enemy(&mut b);
    let hit = |b: &mut Battle| remote::scale(b, &talent, &attack, target);
    for _ in 0..10 {
        hit(&mut b);
    }
    let base = hit(&mut b);
    for _ in 0..2 {
        assert!(b.run_actions(&raise, Some(&h), BUFF, &mut s));
        assert!(hit(&mut b) > base);
        for _ in 0..10 {
            hit(&mut b);
        }
        assert_eq!(hit(&mut b), base * scale);
    }
    assert!(b.run_actions(&reset, Some(&h), BUFF, &mut s));
    assert_eq!(hit(&mut b), base);
    s.source = Some(target);
    assert!(!b.run_actions(&raise, Some(&h), BUFF, &mut s));
}

#[test]
fn provence_uses_body_direction_and_excludes_only_the_exact_forward_tile() {
    let name = "CheckModifierDirectionOffset";
    let front = node("prove_t_1[b]", name, "_offset");
    let other = node("prove_t_1[a]", name, "_exceptThisOffset");
    let (mut b, id, mut s) = w3_r3::deployed("char_145_prove", 0, 4);
    let target = moving_enemy(&mut b);
    s.target = Some(target);
    let (x, y) = b.grid(id).center();
    for (dir, dx, dy) in [(0, 0., 1.), (1, 1., 0.), (2, 0., -1.), (3, -1., 0.)] {
        b.set_direction(id, dir);
        for d in [1., 2.] {
            b.set_position(target, (x + dx * d, y + dy * d));
            assert_eq!(b.run_actions(&front, None, BUFF, &mut s), d == 1.);
            assert_eq!(b.run_actions(&other, None, BUFF, &mut s), d != 1.);
        }
    }
    s.target = None;
    assert!(!b.run_actions(&other, None, BUFF, &mut s));
}

#[test]
fn provence_adds_a_continuous_bonus_only_for_positive_loss_and_step() {
    let list = node(
        "hp_ratio_to_atk_scale",
        "TargetHpRatioToAtkScale",
        "_startHpRatio",
    );
    let (mut b, id, mut s) = w3_r3::deployed("char_145_prove", 0, 4);
    let h = b.boards.insert((*b.skill(id).board).clone());
    let step = b.fp(Some(&h), "hp_ratio_drop", 0.);
    let up = b.fp(Some(&h), "atk_scale_up", 0.);
    assert!(step > Fp::default() && up > Fp::default());
    let half = Fp::from_float(0.5);
    let max = b.unit(id).max_hp();
    for (hp, bonus) in [(max, Fp::default()), (max * half, half * up / step)] {
        b.unit_mut(id).hp = hp;
        s.atk_info.atk_scale = Fp::from(2);
        assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
        assert_eq!(s.atk_info.atk_scale, Fp::from(2) + bonus);
    }
    b.write(Some(&h), "hp_ratio_drop", V::Number(0.000001));
    s.atk_info.atk_scale = Fp::from(2);
    assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
    assert_eq!(s.atk_info.atk_scale, Fp::from(2));
    s.target = None;
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
}

#[test]
fn melanite_replaces_the_prior_miss_mask_instead_of_extending_it() {
    let list = node("melnte_e_002_tr", "SetIgnoreMissFlag", "_ignoreMissFlag");
    let (mut b, _, _, mut s) = owner();
    for kind in [Physical, Arts] {
        s.modifier.damage = Some(kind);
        s.modifier.ignore_miss = 4;
        assert!(b.run_actions(&list, None, BUFF, &mut s));
        assert_eq!(s.modifier.ignores(CancelReason::Miss), kind == Physical);
    }
}

#[test]
fn mayer_module_grants_only_the_first_slot_and_counts_other_live_instances_on_finish() {
    use crate::engine::{PlayerSide, Reason, Spawn};
    use crate::stage::{GameData, Input, Member, Module, Run};
    let input = Input {
        squad: vec![Member {
            card: 0x8000_0003,
            character: "char_242_otter".into(),
            phase: 2,
            level: 50,
            favor: 100,
            potential: 0,
            skill: 0,
            skill_level: 7,
            skin: None,
            module: Some(Module {
                id: "uniequip_002_otter".into(),
                level: 1,
            }),
        }],
        ..Input::default()
    };
    let data = GameData::open(Path::new("data")).unwrap();
    let run = Run::load(&data, "main_01-01", &LEVEL_INPUTS, &input).unwrap();
    let mut b = Battle::new(0);
    b.start_game(run.into());
    let spawn = |b: &mut Battle, card, row, col| {
        let how = Spawn {
            free: true,
            force: true,
            ..Default::default()
        };
        let SpawnResult::Succeeded(Some(id)) =
            b.spawn_card(card, GridPosition { row, col }, 2, how)
        else {
            panic!("failed to deploy");
        };
        for _ in 0..30 {
            b.on_tick(|_, _| {});
        }
        id
    };
    let card = b
        .find_card(PlayerSide::Default, input.squad[0].card)
        .unwrap();
    let host = spawn(&mut b, card, 4, 5);
    let token = b.token_card(host).unwrap();
    let free = |b: &Battle| {
        b.enabled_buffs(host, "otter_equip_1_1_p1[card]", By::Anyone)
            .next()
            .is_some()
    };
    assert!(free(&b));
    let first = spawn(&mut b, token, 3, 4);
    assert!(!free(&b));
    let buff = b
        .enabled_buffs(first, "otter_equip_1_1_p1[token]", By::Anyone)
        .next()
        .unwrap();
    let board = b.unit(first).buffs.board(buff.uid).unwrap().clone();
    let mut s = b.snapshot();
    s.buff = Some(buff);
    let list = node(
        "free_summon[token]",
        "CheckTheLeftSameDeployedToken",
        "_minCnt",
    );
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
    let second = spawn(&mut b, token, 3, 5);
    assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
    b.finish_me(second, Reason::Withdraw);
    assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
    assert!(!free(&b));
    b.finish_me(first, Reason::Withdraw);
    assert!(free(&b));
}

#[test]
fn mayer_blast_samples_the_host_at_cast_start_but_not_with_zero_token_atk() {
    let (mut b, host, how) = token_projectile::deploy("char_242_otter", 1);
    let card = b.token_card(host).unwrap();
    let SpawnResult::Succeeded(Some(token)) =
        b.spawn_card(card, GridPosition { row: 3, col: 4 }, 1, how)
    else {
        panic!("token did not deploy");
    };
    let a = b.main_skill(token);
    let hit = b.damage_node(&a).unwrap();
    let base = b.hit_state(&hit).scale;
    b.overwrite_raw(host, Attribute::Atk, Fp::from(300), true);
    for (atk, factor) in [(100, 3), (0, 1)] {
        let mut b = b.clone();
        b.overwrite_raw(token, Attribute::Atk, Fp::from(atk), true);
        b.behaviours(&a, |b, c, i| c.cast_start(b, &a, i));
        assert_eq!(b.hit_state(&hit).scale, base * Fp::from(factor));
    }
}

#[test]
fn a2_finish_buffs_of_every_enemy_by_id_respects_source_and_missing_source() {
    let by_source = node(
        "sbell2_t1[dead_clean_buff]",
        "FinishBuffsOfEveryEnemyById",
        "_checkBuffSource",
    );
    let all = node(
        "blaze2_s_2[cleaner]",
        "FinishBuffsOfEveryEnemyById",
        "_checkBuffSource",
    );
    let (mut b, id, other, mut s) = owner();
    let e1 = moving_enemy(&mut b);
    let e2 = loop {
        if let Some((e, _)) = b.enemies().find(|(e, _)| *e != e1) {
            break e;
        }
        assert!(b.fixed_frame_cnt() < 1500);
        b.on_tick(|_, _| {});
    };
    let make = |key: &str| crate::engine::Buff {
        key: key.into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    };
    let active = |b: &Battle, e, key| b.enabled_buffs(e, key, By::Anyone).next().is_some();
    b.add_buff(e1, Some(id), make("sbell2_t1[enemy_enter]"))
        .unwrap()
        .unwrap();
    b.add_buff(e2, Some(other), make("sbell2_t1[enemy_enter]"))
        .unwrap()
        .unwrap();
    // Missing BUFF_OWNER (s.buff = None): source is None, nothing removed, still returns true.
    s.buff = None;
    assert!(b.run_actions(&by_source, None, BUFF, &mut s));
    assert!(active(&b, e1, "sbell2_t1[enemy_enter]") && active(&b, e2, "sbell2_t1[enemy_enter]"));
    // With BUFF_OWNER = id: only b1 (sourced by id) is removed; b2 (sourced by other) stays.
    s.buff = Some(attach(&mut b, id, other));
    assert!(b.run_actions(&by_source, None, BUFF, &mut s));
    assert!(!active(&b, e1, "sbell2_t1[enemy_enter]") && active(&b, e2, "sbell2_t1[enemy_enter]"));
    // _checkBuffSource = false removes matching key on every enemy regardless of source.
    b.add_buff(e1, Some(id), make("blaze2_s_2[on_tile]"))
        .unwrap()
        .unwrap();
    b.add_buff(e2, Some(other), make("blaze2_s_2[on_tile]"))
        .unwrap()
        .unwrap();
    let from = b.trace().unwrap().len();
    assert!(b.run_actions(&all, None, BUFF, &mut s));
    assert!(!active(&b, e1, "blaze2_s_2[on_tile]") && !active(&b, e2, "blaze2_s_2[on_tile]"));
    // 8DB7CC4 counts down: the enemy that came last loses its buff first.
    let off = b.trace().unwrap()[from..].iter();
    let off = off.filter_map(|row| match row.event {
        crate::trace::Event::BuffOff { uid, .. } => Some(uid),
        _ => None,
    });
    let newest_first = [e2, e1].map(|e| b.instance_uid(e));
    assert_eq!(off.collect::<Vec<_>>(), newest_first);
}

/// 333995C and 333958C walk UnitManager.enemies and characters, which are tables of a side (2BD44BC), and their
/// enumerator counts down (8DB7CC4).
#[test]
fn finishing_the_buffs_of_every_unit_begins_with_the_last_one_of_its_side() {
    let enemies = node(
        "angel2_t_2[cleaner]",
        "FinishBuffsOfEveryEnemyById",
        "_checkBuffSource",
    );
    let characters = node(
        "enemy_murad_passive_buff",
        "FinishBuffsOfEveryCharacterById",
        "_checkBuffSource",
    );
    let switch = load(json!([{
        "$type": "Torappu.Battle.Action.Nodes+SwitchSide, Assembly-CSharp",
        "_targetType": "TARGET",
        "_sideType": "ALLY",
        "_alwaysShowEnemyHp": false,
        "_markEnemyKilled": false,
    }]))
    .unwrap();
    let (mut b, id, other, mut s) = owner();
    let first = moving_enemy(&mut b);
    let second = loop {
        if let Some((e, _)) = b.enemies().find(|(e, _)| *e != first) {
            break e;
        }
        assert!(b.fixed_frame_cnt() < 1500);
        b.on_tick(|_, _| {});
    };
    let ended = |b: &Battle, list, s: &Snapshot| {
        let mut b = b.clone();
        let mut known = Vec::new();
        for unit in [id, other, first, second] {
            for key in [
                "angel2_t_1[target][mark]",
                "enemy_murad_check_appear[sp_recover]",
            ] {
                let mark = crate::engine::Buff {
                    key: key.into(),
                    lifetime: None,
                    modifiers: vec![],
                    flags: vec![],
                };
                b.add_buff(unit, Some(id), mark).unwrap().unwrap();
            }
            known.push((b.instance_uid(unit), unit));
        }
        let start = b.trace().unwrap().len();
        assert!(b.run_actions(list, None, BUFF, &mut s.clone()));
        let rows = b.trace().unwrap()[start..].iter();
        rows.filter_map(|row| match row.event {
            crate::trace::Event::BuffOff { uid, .. } => known
                .iter()
                .find(|(own, _)| *own == uid)
                .map(|(_, unit)| *unit),
            _ => None,
        })
        .collect::<Vec<_>>()
    };
    assert_eq!(ended(&b, &enemies, &s), [second, first]);
    assert_eq!(ended(&b, &characters, &s), [other, id]);
    s.target = Some(first);
    let board = b.boards.insert(Blackboard::default());
    assert!(b.run_actions(&switch, Some(&board), BUFF, &mut s));
    assert_eq!(ended(&b, &enemies, &s), [second]);
    assert_eq!(ended(&b, &characters, &s), [first, other, id]);
}

#[test]
fn a2_check_source_projectile_key_matches_only_the_configured_key() {
    use crate::engine::projectile::{Launch, Origin};
    let list = node(
        "renatu_tr[heal]",
        "CheckSourceProjectileKey",
        "_projectileKey",
    );
    let (mut b, id, _, mut s) = owner();
    s.projectile = None;
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    let shipped = crate::stage::prefab::shipped::Shipped::open();
    let right = shipped.projectile("projectile_chr_renatu_s1").unwrap();
    let wrong = shipped.projectile("projectile_arrow").unwrap();
    let at = b.root_position(id);
    let a = b.unit(id).modes[0].attack.clone().unwrap();
    let p_right = b
        .launch(Launch {
            data: &right,
            from: Origin::Unit(id, a.clone()),
            start: crate::entity::Aim::Fixed(at),
            target: crate::entity::Aim::Fixed(at),
        })
        .unwrap();
    let p_wrong = b
        .launch(Launch {
            data: &wrong,
            from: Origin::Unit(id, a),
            start: crate::entity::Aim::Fixed(at),
            target: crate::entity::Aim::Fixed(at),
        })
        .unwrap();
    s.projectile = Some(p_right);
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    s.projectile = Some(p_wrong);
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn a2_alga_blocked_and_in_range_enemy_level_and_sort_80() {
    let blocked = node(
        "alga[check_enemy]",
        "CheckBlockEnemysLevelType",
        "_targetLevelType",
    );
    let in_range = node(
        "alga[check_enemy]",
        "CheckEnemyLevelMaskInRange",
        "_targetLevelMask",
    );
    let (mut b, id, mut s) = w3_r3::deployed("char_4245_alga", 1, 3);
    let enemy = moving_enemy(&mut b);
    b.overwrite_raw(enemy, Attribute::MaxHp, Fp::from(100_000), true);
    b.unit_mut(enemy).hp = Fp::from(100_000);
    let tile = b.grid(id);
    b.set_position(enemy, tile.center());
    b.enemy_mut(enemy).level_type = 0; // NORMAL
    // Not blocked yet -> false.
    assert!(!b.run_actions(&blocked, None, BUFF, &mut s));
    // Normal enemy in range -> false for ELITE_AND_BOSS mask.
    assert!(!b.run_actions(&in_range, None, BUFF, &mut s));
    // Promote to ELITE -> in_range becomes true, still not blocked -> blocked false.
    b.enemy_mut(enemy).level_type = 1;
    assert!(b.run_actions(&in_range, None, BUFF, &mut s));
    // Different map_layer -> in_range becomes false.
    b.unit_mut(enemy).map_layer = crate::engine::PlayerSide::SideB;
    assert!(!b.run_actions(&in_range, None, BUFF, &mut s));
    b.unit_mut(enemy).map_layer = b.unit(id).map_layer;
    // Step until alga blocks the enemy on her tile -> blocked becomes true; demote to NORMAL -> false.
    for _ in 0..30 {
        b.set_position(enemy, tile.center());
        b.on_tick(|_, _| {});
        if !b.blocked_by(id).is_empty() {
            break;
        }
    }
    assert!(!b.blocked_by(id).is_empty());
    assert!(b.run_actions(&blocked, None, BUFF, &mut s));
    b.enemy_mut(enemy).level_type = 0;
    assert!(!b.run_actions(&blocked, None, BUFF, &mut s));

    // Sort #80 (ATK_DES_ELITE_BOSS_FIRST): elite with lower ATK ranks ahead of normal with higher ATK.
    let e2 = loop {
        if let Some((e, _)) = b.enemies().find(|(e, _)| *e != enemy) {
            break e;
        }
        assert!(b.fixed_frame_cnt() < 1500);
        b.on_tick(|_, _| {});
    };
    b.enemy_mut(enemy).level_type = 0;
    b.enemy_mut(e2).level_type = 1;
    b.overwrite_raw(enemy, Attribute::Atk, Fp::from(900), true);
    b.overwrite_raw(e2, Attribute::Atk, Fp::from(100), true);
    let sort = crate::parts::sorts(80).expect("sort #80 registered");
    let by = b.reference(id);
    let mut list = vec![enemy, e2];
    b.rank(&mut list, sort, &by, 2);
    assert_eq!(list, vec![e2, enemy]);
    // Same tier: higher ATK first.
    b.enemy_mut(enemy).level_type = 1;
    let mut list = vec![e2, enemy];
    b.rank(&mut list, sort, &by, 2);
    assert_eq!(list, vec![enemy, e2]);
}

#[test]
fn a2_renatu_default_blackboard_behaviour_fills_only_missing_keys() {
    let (mut b, id, _) = w3_r3::deployed("char_4241_renatu", 0, 4);
    let skill_attack = b.main_skill(id);
    let board = b.ability(&skill_attack).board.clone();
    // DefaultBlackboardBehaviour on skchr_renatu_1 fills modifier_custom_key = "renatu_s_1".
    assert_eq!(
        b.board(Some(&board)).text("modifier_custom_key"),
        Some("renatu_s_1")
    );
    // Counterexample: if the key already exists before set_data, it is not overwritten.
    b.write(
        Some(&board),
        "modifier_custom_key",
        V::String("kept".into()),
    );
    b.behaviours(&skill_attack, |b, c, i| c.set_data(b, &skill_attack, i));
    assert_eq!(
        b.board(Some(&board)).text("modifier_custom_key"),
        Some("kept")
    );
}

#[test]
fn a2_renatu_attach_as_derived_buff_and_is_target_giant_boss() {
    let raw_node = row("renatu_s_2[enter]", "AttachAsDerivedBuff");
    let root = Path::new("data");
    let file = Path::new(FILE);
    let buffs = BuffTable::new(root);
    let mut raw = BTreeMap::new();
    raw.insert("empty".into(), template("empty").clone());
    let breaks = BTreeMap::new();
    let mut t = Templates::new(NODES, &raw, (&buffs, &breaks), (root, &LEVEL_INPUTS));
    let nodes_json = json!([raw_node]);
    let derived = Log::load(|log| {
        t.ability_actions(
            Field::root(log, file, &nodes_json),
            &Blackboard::default(),
            User {
                log,
                file,
                path: "actions",
            },
        )
    })
    .unwrap();
    let giant = node("renatu_s_2[enter]", "IsTargetGiantBoss", "_target");
    let loaded = templates(&["empty"], &Blackboard::default()).unwrap();
    let (mut b, id, other) = edited_neighbours(|run| run.templates.extend(loaded));
    let mut s = b.snapshot();
    s.source = Some(id);
    s.target = Some(other);
    let enemy = moving_enemy(&mut b);
    let h = b.boards.insert(Blackboard::default());
    // Missing _sourceType (s.buff = None) -> AttachAsDerivedBuff returns false.
    s.buff = None;
    assert!(!b.run_actions(&derived, Some(&h), BUFF, &mut s));
    // BUFF_OWNER = enemy, BUFF_SOURCE = id. Without parent buff on id -> returns true, no child added.
    s.buff = Some(attach(&mut b, enemy, id));
    assert!(b.run_actions(&derived, Some(&h), BUFF, &mut s));
    assert!(
        b.enabled_buffs(enemy, "renatu_s_2[binded]", By::Anyone)
            .next()
            .is_none()
    );
    // Add parent buff renatu_s_2[state] on id -> child renatu_s_2[binded] is added on enemy and linked.
    let parent = b
        .add_buff(
            id,
            Some(other),
            crate::engine::Buff {
                key: "renatu_s_2[state]".into(),
                lifetime: None,
                modifiers: vec![],
                flags: vec![],
            },
        )
        .unwrap()
        .unwrap();
    assert!(b.run_actions(&derived, Some(&h), BUFF, &mut s));
    let child = b
        .enabled_buffs(enemy, "renatu_s_2[binded]", By::Only(Some(id)))
        .next()
        .expect("derived child buff attached with BUFF_SOURCE");
    // Finishing parent finishes child because _finishDerivedBuffIfParentFinish is true.
    b.mark_finish(parent, true);
    assert!(b.unit(enemy).buffs.is_finished(child.uid));

    // IsTargetGiantBoss: false for operator and false for non-giant enemy.
    s.buff = Some(attach(&mut b, id, id));
    assert!(!b.run_actions(&giant, None, BUFF, &mut s));
    s.buff = Some(attach(&mut b, enemy, id));
    assert!(!b.run_actions(&giant, None, BUFF, &mut s));
}

#[test]
fn a2_character_shared_blackboard_add_and_filter() {
    let add_str = node(
        "trap_lhtree_composite",
        "AddCharacterSharedBlackboard",
        "_isStringBB",
    );
    let filter = node(
        "act1autochess_band28_buff",
        "FilterByCharacterSharedBlackboard",
        "_condType",
    );
    let (mut b, id, _, mut s) = owner();
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), "range_id", V::String("3-1".into()));
    assert!(b.run_actions(&add_str, Some(&h), BUFF, &mut s));
    assert_eq!(b.shared_data(id).text("range_id"), Some("3-1"));
    // Counterexample: enemy target returns false.
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    assert!(!b.run_actions(&add_str, Some(&h), BUFF, &mut s));
    assert!(!b.run_actions(&filter, Some(&h), BUFF, &mut s));
    // FilterByCharacterSharedBlackboard: reborn_mask defaults to 0 (== 0 -> true), setting 1 -> false.
    s.buff = Some(attach(&mut b, id, id));
    assert!(b.run_actions(&filter, Some(&h), BUFF, &mut s));
    b.shared_data(id).put("reborn_mask", V::Number(1.));
    assert!(!b.run_actions(&filter, Some(&h), BUFF, &mut s));
}

#[test]
fn a2_makiri_deck_selector_and_sequence_order_nodes() {
    // Load makiri_s_1 (CreateCardBuffByDeckSequenceOrder) and makiri_s_2 (CreateDeckBuffWithDeckSelector + CreateCardBuffWithDeckSelector).
    let seq = node(
        "makiri_s_1",
        "CreateCardBuffByDeckSequenceOrder",
        "_selectOrder",
    );
    let card_sel = node("makiri_s_2", "CreateCardBuffWithDeckSelector", "_source");
    let raw_deck = row("makiri_s_2", "CreateDeckBuffWithDeckSelector");
    let root = Path::new("data");
    let file = Path::new(FILE);
    let buffs = BuffTable::new(root);
    let mut raw = BTreeMap::new();
    raw.insert("empty".into(), template("empty").clone());
    let breaks = BTreeMap::new();
    let mut t = Templates::new(NODES, &raw, (&buffs, &breaks), (root, &LEVEL_INPUTS));
    let nodes_json = json!([raw_deck]);
    let deck_sel = Log::load(|log| {
        t.ability_actions(
            Field::root(log, file, &nodes_json),
            &Blackboard::default(),
            User {
                log,
                file,
                path: "actions",
            },
        )
    })
    .unwrap();

    // Build a deck with two extra un-deployed cards in hand:
    // card 3 (SNIPER, profession=2, cost=10) and card 4 (TANK, profession=4, cost=10).
    // By sort_hand (cost, profession), card 3 comes before card 4 in hand.
    let (mut b, id, _) = edited_neighbours(|run| {
        let mut c3 = run.squad[0].clone();
        c3.member.card = 3;
        c3.profession = 2; // SNIPER
        let mut c4 = run.squad[0].clone();
        c4.member.card = 4;
        c4.profession = 4; // TANK
        run.squad.push(c3);
        run.squad.push(c4);
    });
    let side = b.unit(id).player_side;
    let c3 = b.find_card(side, 3).unwrap();
    let c4 = b.find_card(side, 4).unwrap();
    assert!(b.in_hand(c3) && b.in_hand(c4));
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, id, id));
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), "cnt", V::Number(1.));
    b.write(Some(&h), "cost", V::Number(-2.));

    // CreateCardBuffByDeckSequenceOrder (FROM_RIGHT, cnt=1): only the rightmost in-hand card (c4) gets a card buff.
    assert!(b.run_actions(&seq, Some(&h), BUFF, &mut s));
    assert!(b.card(c3).buffs.is_empty());
    assert_eq!(b.card(c4).buffs.len(), 1);
    // Counterexample: missing buff returns false.
    let mut no_buff = s.clone();
    no_buff.buff = None;
    assert!(!b.run_actions(&seq, Some(&h), BUFF, &mut no_buff));
    assert!(!b.run_actions(&card_sel, Some(&h), BUFF, &mut no_buff));
    assert!(!b.run_actions(&deck_sel, Some(&h), BUFF, &mut no_buff));

    // CreateCardBuffWithDeckSelector & CreateDeckBuffWithDeckSelector (TANK, SUPPORT):
    // c4 (TANK) gets both makiri_s_2[cost] and makiri_s_2[attr]; c3 (SNIPER) gets neither.
    assert!(b.run_actions(&card_sel, Some(&h), BUFF, &mut s));
    assert!(b.run_actions(&deck_sel, Some(&h), BUFF, &mut s));
    assert!(b.card(c4).buffs.iter().any(|x| x.key == "makiri_s_2[cost]"));
    assert!(
        b.card(c4)
            .grants
            .iter()
            .any(|g| g.key == "makiri_s_2[attr]")
    );
    assert!(!b.card(c3).buffs.iter().any(|x| x.key == "makiri_s_2[cost]"));
    assert!(
        !b.card(c3)
            .grants
            .iter()
            .any(|g| g.key == "makiri_s_2[attr]")
    );
}
