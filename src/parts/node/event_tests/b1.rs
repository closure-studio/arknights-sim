use super::*;

#[test]
fn b1_ray_grants_only_for_a_marked_live_trace() {
    use crate::engine::{
        Buff, SpawnResult,
        projectile::{Launch, Origin},
    };
    use crate::entity::Aim;
    use crate::stage::{GridPosition, prefab::shipped::Shipped};
    let data = Shipped::open()
        .projectile("projectile_chr_ray_s2_logic")
        .unwrap();
    let (mut b, owner, how) = token_projectile::deploy("char_4117_ray", 1);
    let card = b.token_card(owner).unwrap();
    let SpawnResult::Succeeded(Some(token)) =
        b.spawn_card(card, GridPosition { row: 3, col: 4 }, 1, how)
    else {
        panic!("sandbeast did not deploy");
    };
    let shot = b
        .launch(Launch {
            data: &data,
            from: Origin::Ability(b.unit(owner).modes[0].attack.clone().unwrap()),
            start: Aim::Fixed([3., 3., 0.]),
            target: Aim::Unit(ObjectPtr::new(&b, owner)),
        })
        .unwrap();
    assert_eq!(b.shot_target(shot), Some(owner));
    for marked in [false, true] {
        let mut b = b.clone();
        if marked {
            b.add_buff(
                owner,
                Some(owner),
                Buff {
                    key: "ray_sndbst_aura".into(),
                    flags: vec![],
                    modifiers: vec![],
                    lifetime: None,
                },
            )
            .unwrap();
        }
        assert_eq!(b.token_or_host(owner).next(), Some(token));
        assert_eq!(
            b.enabled_buffs(owner, "ray_sndbst_aura", By::Anyone)
                .next()
                .is_some(),
            marked
        );
        b.reach(shot);
        assert_eq!(
            b.trace().unwrap().iter().any(|r| matches!(&r.event,
            crate::trace::Event::BuffNew { uid, key, .. }
                if *uid == b.instance_uid(token) && key == "ray_s_2[addBullet]")),
            marked
        );
    }
}

#[test]
fn b1_aigis_spread_follows_the_cast_face_not_the_body() {
    use crate::engine::projectile::{Launch, Origin};
    use crate::entity::Aim;
    use crate::stage::prefab::shipped::Shipped;
    let data = Shipped::open()
        .projectile("projectile_chr_aigis_s2_1_logic")
        .unwrap();
    let (b, source, _, _) = owner();
    let step = |direction, face| {
        let mut b = b.clone();
        let u = b.unit_mut(source);
        u.direction = direction;
        u.left = true;
        u.face_to = face;
        let [x, y, z] = b.root_position(source);
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(b.unit(source).modes[0].attack.clone().unwrap()),
                start: Aim::Fixed([x, y, z]),
                target: Aim::Fixed([x - 3., y, z]),
            })
            .unwrap();
        b.common_tick_shot(shot, b.delta_play_time_fp());
        b.shot(shot).position
    };
    assert_eq!(step(0, (-1., 0.)), step(3, (-1., 0.)));
    assert_ne!(step(0, (-1., 0.)), step(0, (0., 1.)));
}

#[test]
fn b1_aigis_group_switches_before_the_step_on_proximity_or_timer() {
    use crate::engine::projectile::{Launch, Origin};
    use crate::entity::Aim;
    use crate::stage::{AssetKind, prefab::shipped::Shipped};
    let key = "projectile_chr_aigis_s2_1_logic";
    let controller = "MovementSwitchControllerBasedOnTime";
    let mut own = Shipped::open();
    let (b, source, _, _) = owner();
    // The first movement has inertia and a launch spread. The second flies straight.
    let step = |own: &mut Shipped| {
        let data = own.projectile(key).unwrap();
        let mut b = b.clone();
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(b.unit(source).modes[0].attack.clone().unwrap()),
                start: Aim::Fixed([1., 3., 0.]),
                target: Aim::Fixed([2., 3., 0.]),
            })
            .unwrap();
        b.common_tick_shot(shot, b.delta_play_time_fp());
        b.shot(shot).position
    };
    let straight = step(&mut own);
    assert_eq!(straight[1], 3.);
    own.set(
        AssetKind::Projectile,
        key,
        (controller, "_switchWhenNearTarget"),
        json!(0),
    );
    assert_ne!(step(&mut own)[1], 3.);
    own.set(
        AssetKind::Projectile,
        key,
        (controller, "_periodTimeSlots"),
        json!(["3c23d70a"]),
    );
    assert_eq!(step(&mut own), straight);
    own.set(
        AssetKind::Projectile,
        key,
        ("GroupedMovement", "_movements"),
        json!([]),
    );
    assert!(
        own.projectile(key)
            .unwrap_err()
            .to_string()
            .contains("_movements")
    );
}

#[test]
fn b1_brigid_holds_a_valid_target_but_returns_when_it_disappears() {
    use crate::engine::projectile::{Launch, Origin};
    use crate::entity::Aim;
    use crate::stage::prefab::shipped::Shipped;
    let data = Shipped::open()
        .projectile("projectile_chr_brigid_s2_logic")
        .unwrap();
    let (mut b, source, _, _) = owner();
    let enemy = moving_enemy(&mut b);
    let at = b.root_position(enemy);
    let shot = b
        .launch(Launch {
            data: &data,
            from: Origin::Ability(b.unit(source).modes[0].attack.clone().unwrap()),
            start: Aim::Fixed([at[0] - 0.4, at[1], at[2]]),
            target: Aim::Unit(ObjectPtr::new(&b, enemy)),
        })
        .unwrap();
    let dt = b.delta_play_time_fp();
    b.common_tick_shot(shot, dt);
    assert!(b.shot(shot).reached);
    assert_eq!(b.shot_target(shot), None);
    assert!(b.shot(shot).time > Fp::from(0));
    for lost in [false, true] {
        let mut b = b.clone();
        b.unit_mut(enemy).disappeared = lost;
        b.common_tick_shot(shot, dt);
        assert_eq!(b.shot(shot).time == Fp::from(0), lost);
    }
}

#[test]
fn b1_brigid_fixed_bounce_takes_only_the_curve_step() {
    use crate::engine::projectile::{Launch, Origin};
    use crate::entity::Aim;
    use crate::stage::{AssetKind, prefab::shipped::Shipped};
    let key = "projectile_chr_brigid_s1_logic";
    let mut own = Shipped::open();
    let (b, source, _, _) = owner();
    for (fixed, distance) in [(true, 0.5), (false, 1.)] {
        if !fixed {
            own.set(
                AssetKind::Projectile,
                key,
                ("BouncedWithParacurveMovement", "_fixBaseOnTick"),
                json!(0),
            );
        }
        let data = own.projectile(key).unwrap();
        let mut b = b.clone();
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(b.unit(source).modes[0].attack.clone().unwrap()),
                start: Aim::Fixed([1., 3., 0.]),
                target: Aim::Fixed([5., 3., 0.]),
            })
            .unwrap();
        b.common_tick_shot(shot, b.delta_play_time_fp());
        assert_eq!(b.shot(shot).position[0], 1. + distance);
    }
}

#[test]
fn b1_brigid_returns_at_launch_speed_scaled_even_after_a_bounce() {
    use crate::engine::projectile::{Launch, Origin};
    use crate::entity::Aim;
    use crate::stage::prefab::shipped::Shipped;
    let data = Shipped::open()
        .projectile("projectile_chr_brigid_s1_logic")
        .unwrap();
    let (b, source, other, _) = owner();
    let [x, y, z] = b.aim_point(&b.hit_mount(source)).unwrap().unwrap();
    for bounced in [false, true] {
        let mut b = b.clone();
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(b.unit(source).modes[0].attack.clone().unwrap()),
                start: Aim::Fixed([x + 2.5, y, z]),
                target: Aim::Fixed([x, y, z]),
            })
            .unwrap();
        b.on_tick(|b, event| {
            use crate::engine::{Phase, TickEvent};
            if event == TickEvent::Phase(Phase::BattleSystems) {
                if bounced {
                    b.bounce_to(shot, Some(other));
                }
                b.bounce_to(shot, None);
            }
        });
        let before = b.shot(shot).position[0];
        b.common_tick_shot(shot, b.delta_play_time_fp());
        assert_eq!(b.shot(shot).position[0], before - 0.125, "bounce={bounced}");
    }
}

#[test]
fn b1_brigid_end_bounce_waits_only_for_a_returning_movement() {
    use crate::engine::projectile::{Launch, Origin};
    use crate::entity::Aim;
    use crate::stage::{AssetKind, prefab::shipped::Shipped};
    let key = "projectile_chr_brigid_s1_logic";
    let mut own = Shipped::open();
    let (b, source, _, _) = owner();
    for returns in [true, false] {
        if !returns {
            own.set(
                AssetKind::Projectile,
                key,
                ("BouncedWithParacurveMovement", "_comeBack"),
                json!(0),
            );
        }
        let data = own.projectile(key).unwrap();
        let mut b = b.clone();
        let shot = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(b.unit(source).modes[0].attack.clone().unwrap()),
                start: Aim::Fixed([1., 3., 0.]),
                target: Aim::Fixed([1.3, 3., 0.]),
            })
            .unwrap();
        let handle = ObjectPtr::new(&b, shot);
        b.common_tick_shot(shot, b.delta_play_time_fp());
        assert_eq!(handle.lock(&b).is_some(), returns);
        if returns {
            assert!(b.shot(shot).reached);
            assert_eq!(b.shot(shot).life - b.shot(shot).time, Fp::from_float(0.01));
        }
    }
}

#[test]
fn b1_oxi_delayed_graphic_requires_a_draw_free_main_effect() {
    use crate::stage::{AssetKind, prefab::shipped::Shipped};
    let mut own = Shipped::open();
    let shot = "projectile_chr_oxi_s_3_heatwave_graphic";
    assert_eq!(
        own.projectile(shot).unwrap().base.main.as_deref(),
        Some("oxi_skill_03_trail_01")
    );
    let draws = "marcil_skill_03_range_01";
    own.set(
        AssetKind::Projectile,
        shot,
        ("SimpleProjectile", "_mainEffect"),
        json!(draws),
    );
    assert!(
        own.projectile(shot)
            .unwrap_err()
            .to_string()
            .contains(draws)
    );
}

#[test]
fn b1_nasti_triggers_derived_buffs_not_the_parent() {
    let list = node(
        "nasti_nstchr_m2[dec_blood]",
        "TriggerBuff",
        "_triggerDerivedBuffs",
    );
    let (mut b, id, other, mut s) = owner();
    s.buff = Some(attach(&mut b, id, id));
    let child = attach(&mut b, other, id);
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    b.derive(child, s.buff.unwrap(), false);
    assert!(b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn b1_valid_token_requires_the_hosts_non_predefined_token() {
    use crate::engine::SpawnResult;
    use crate::stage::GridPosition;
    let list = node(
        "monstr_t_1[born_charge]",
        "CharacterHasValidToken",
        "_hostType",
    );
    let (mut b, owner, how) = token_projectile::deploy("char_452_bstalk", 0);
    let card = b.token_card(owner).unwrap();
    let SpawnResult::Succeeded(Some(token)) =
        b.spawn_card(card, GridPosition { row: 3, col: 4 }, 1, how)
    else {
        panic!("rally point did not deploy");
    };
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, owner, owner));
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    b.character_mut(token).predefined = true;
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn b1_aigis_uses_the_buffs_finish_reason_instead_of_the_event() {
    let list = node(
        "aigis_s2_block_walk",
        "FilterByAbilityFinishReason",
        "_useBuffAbility",
    );
    let (mut b, id, mut s) = values::with_skill();
    let a = s.ability.take().unwrap();
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    b.ability_mut(&a).cast.reason = Some(crate::entity::FinishReason::Interrupted);
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    s.ability = b.unit(id).modes[0].attack.clone();
    s.buff = None;
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn b1_projectile_audio_requires_a_projectile() {
    let raw = token_projectile::prefab_node(
        crate::stage::AssetKind::Projectile,
        "projectile_chr_aigis_s2_1_logic",
        "PlayProjectileAudio",
    );
    let list = checked_node(raw, "_audioSignal");
    let (mut b, id, _, mut s) = owner();
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    let data = crate::stage::prefab::shipped::Shipped::open()
        .projectile("projectile_chr_ray_s2_logic")
        .unwrap();
    s.projectile = b.launch(crate::engine::projectile::Launch {
        data: &data,
        from: crate::engine::projectile::Origin::Ability(
            b.unit(id).modes[0].attack.clone().unwrap(),
        ),
        start: crate::entity::Aim::Fixed([3., 3., 0.]),
        target: crate::entity::Aim::Fixed([5., 3., 0.]),
    });
    assert!(b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn b1_marcil_copies_mana_only_if_present() {
    let raw = template("marcil_t");
    let read = node(
        "marcil_t",
        "CopyCharacterSharedBlackboard",
        "_blackboardKey",
    );
    let write = checked_node(
        pick(
            &raw["eventToActions"]["ON_OWNER_FINISH"],
            "CopyCharacterSharedBlackboard",
        )
        .unwrap()
        .clone(),
        "_target",
    );
    let (mut b, id, _, mut s) = owner();
    s.target = Some(id);
    let board = b.boards.insert(Blackboard::default());
    let h = Some(&board);
    b.write(h, "mana", V::Number(12.));
    assert!(b.run_actions(&write, h, BUFF, &mut s));
    assert_eq!(b.shared_data(id).number("mana"), Some(12.));
    for present in [true, false] {
        b.write(h, "mana", V::Number(3.));
        if !present {
            b.shared_data(id).remove("mana");
        }
        assert!(b.run_actions(&read, h, BUFF, &mut s));
        assert_eq!(
            b.board(h).number("mana"),
            Some(if present { 12. } else { 3. })
        );
    }
}

#[test]
fn b1_zumama_face_front_needs_a_character_target() {
    let raw = template("zumama_s_3");
    let [list, end] = ["ON_BUFF_START", "ON_BUFF_FINISH"].map(|event| {
        let real = pick(
            &raw["eventToActions"][event],
            "ForceCharacterAnimatorFaceFront",
        );
        checked_node(real.unwrap().clone(), "_FroceFaceFront")
    });
    let (mut b, id, _, mut s) = owner();
    let up = |b: &mut crate::engine::BattleController| {
        b.face_to(id, (0., 1.), true, false);
        b.unit(id).back
    };
    s.target = Some(id);
    assert!(up(&mut b));
    // 3254E4C → 26A4140 stores the flag without a turn; 26A5EEC reads it at the next one.
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert!(b.unit(id).back);
    assert!(!up(&mut b));
    assert!(b.run_actions(&end, None, BUFF, &mut s));
    assert!(up(&mut b));
    s.target = Some(moving_enemy(&mut b));
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
}

#[test]
fn b1_fireseed_copies_the_named_ability_even_when_source_is_destination() {
    let list = node(
        "enemy_presaint_reset_fireseed",
        "AssignAbilityBlackboardFromOthers",
        "_sourceAbilityName",
    );
    let (mut b, id, _, mut s) = owner();
    let a = b.unit(id).modes[0].attack.clone().unwrap();
    let board = b.ability(&a).board.clone();
    let h = Some(&board);
    b.write(h, "init_stack_cnt_2", V::Number(7.));
    b.write(h, "max_stack_cnt_2", V::Number(9.));
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    std::sync::Arc::make_mut(&mut b.ability_mut(&a).meta).name = "fireseedAbility".into();
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(b.board(h).number("init_stack_cnt"), Some(7.));
    assert_eq!(b.board(h).number("max_stack_cnt"), Some(9.));
}

#[test]
fn r4_b1_fang_uses_the_card_uid_and_the_raw_key_even_with_use_key_off() {
    use crate::entity::card::Lifetime;
    let mut raw = row("fang2_t_1", "CreateCardBuffToAllCard");
    let all = checked_node(raw.clone(), "_cardBuffKey");
    raw["_exceptOwner"] = json!(true);
    let others = load(json!([raw])).unwrap();
    let (mut b, id, other, mut s) = owner();
    let mine = b.card_of(id).unwrap();
    let theirs = b.card_of(other).unwrap();
    let before = b.card(mine).delta;
    let board = talent("char_1036_fang2", 0, 0);
    let discount = board.int("value").unwrap();
    let h = b.boards.insert(board);
    assert!(b.run_actions(&others, Some(&h), BUFF, &mut s));
    assert_eq!(b.card(mine).delta, before);
    let item = b.card(theirs).buffs.last().unwrap();
    assert_eq!(item.key, "fang2_t_1[card]");
    assert_eq!(item.uid, Some(b.character(id).card_uid));
    assert_eq!(item.source, None);
    assert_eq!(item.stack_key, b.card_data(mine).member.character);
    assert!(item.life == Lifetime::AllNext);
    assert!(b.run_actions(&all, Some(&h), BUFF, &mut s));
    assert_eq!(b.card(mine).delta, before + discount);
    s.buff = None;
    assert!(!b.run_actions(&all, Some(&h), BUFF, &mut s));
}

#[test]
fn r4_b1_held_card_buffs_keep_the_buff_not_the_card() {
    let held = node(
        "trap_mubrck_s_respawn",
        "CreateCardBuffToAllCard",
        "_buffAsSource",
    );
    let finish = load(json!([row("trap_mubrck_s_respawn", "FinishCardBuff")])).unwrap();
    let (mut b, _, other, mut s) = owner();
    let c = b.card_of(other).unwrap();
    let h = b.boards.insert(Blackboard::default());
    let before = b.card(c).buffs.len();
    assert!(b.run_actions(&held, Some(&h), BUFF, &mut s));
    let item = b.card(c).buffs.last().unwrap();
    assert_eq!(item.source, s.buff);
    assert_eq!(item.uid, None);
    assert!(b.run_actions(&finish, Some(&h), BUFF, &mut s));
    assert_eq!(b.card(c).buffs.len(), before);
}

#[test]
fn r4_b1_firework_route_only_skips_seconds_and_can_leave_the_point_current() {
    use crate::{parts::checkpoint::Point, stage::route::CheckpointData};
    let skip = node(
        "enemy_cnvpvd[no_wait]",
        "EnemySkipWaitCheckPoint",
        "_targetType",
    );
    let zero = node(
        "trap_cnvfwks[route]",
        "EnemySkipWaitCheckPoint",
        "_useSkipInsteadOfSetToZero",
    );
    let (mut b, id, _, mut s) = owner();
    assert!(!b.run_actions(&skip, None, BUFF, &mut s));
    let enemy = moving_enemy(&mut b);
    s.buff = Some(attach(&mut b, enemy, id));
    let at = b.main_cursor(enemy);
    let points = [1, 2].map(|kind| {
        Point::new(CheckpointData {
            kind,
            time: 100.,
            position: b.grid(enemy),
            reach_offset: (0., 0.),
            random_offset: false,
            reach_distance: 0.,
        })
    });
    b.cursor_mut(at).points = points.into();
    for (action, next) in [(&zero, 0), (&skip, 1)] {
        b.rewind(at);
        assert!(!b.cursor(at).points[0].class.reached(&b.here(at, 0)));
        assert!(b.run_actions(action, None, BUFF, &mut s));
        assert_eq!(b.cursor(at).index, next);
        b.tick_cursor(at, Fp::default(), true);
        assert_eq!(b.cursor(at).index, 1);
        assert!(!b.run_actions(action, None, BUFF, &mut s));
    }
}

#[test]
fn r4_b1_firework_tiles_require_a_board_before_reading_the_attack() {
    use crate::engine::{ability::Channel, action::FROM_ABILITY};
    let rows: Vec<Value> = serde_json::from_str(
        LEVEL_INPUTS
            .asset_record(crate::stage::AssetKind::Token, "trap_186_cnvfwks")
            .unwrap(),
    )
    .unwrap();
    let mut actions = rows
        .iter()
        .filter(|r| r[1] == "Torappu.Battle.Abilities.ActionToOwner")
        .filter_map(|r| {
            let raw = r[2].as_array()?.iter().find_map(|v| {
                v[0].as_str()
                    .filter(|s| s.contains("CreateTileEffectInRange"))
            })?;
            Some(serde_json::from_str::<Value>(raw).unwrap())
        });
    let list = load(actions.next().unwrap()).unwrap();
    let mut tiles = actions.next().unwrap();
    assert_eq!(tiles[0]["_effectKey"], "trap_cnvfwks_tile_00");
    let switchable = load(tiles.clone()).unwrap();
    tiles[0]["_effectKey"] = json!("unindexed");
    assert!(load(tiles).unwrap_err().to_string().contains("_effectKey"));
    let (mut b, id, _, mut s) = owner();
    s.ability = b.raw_channel(id, Channel::Attack);
    let attack = s.ability.as_ref().unwrap().clone();
    let h = b.boards.insert(Blackboard::default());
    assert!(!b.run_actions(&list, Some(&h), FROM_ABILITY, &mut s));
    b.ability_mut(&attack).selector = b.mode_selector(id);
    assert!(!b.run_actions(&list, None, FROM_ABILITY, &mut s));
    assert!(b.run_actions(&list, Some(&h), FROM_ABILITY, &mut s));
    assert!(b.run_actions(&switchable, Some(&h), FROM_ABILITY, &mut s));
    let selector = b.ability_selector(&attack).unwrap();
    b.selector_mut(&selector).range = None;
    assert!(!b.run_actions(&list, Some(&h), FROM_ABILITY, &mut s));
    let fixed = node(
        "aegiret_passive_vfx",
        "CreateTileEffectInRange",
        "_buildableType",
    );
    assert!(b.run_actions(&fixed, None, BUFF, &mut s));
}

#[test]
fn b1_for_each_target_in_range_falls_back_to_shot_and_restores_snapshot() {
    use crate::{
        engine::{
            action::FROM_PROJECTILE,
            projectile::{Launch, Origin},
        },
        entity::Aim,
        stage::prefab::shipped::Shipped,
    };
    let rows: Vec<Value> = serde_json::from_str(
        LEVEL_INPUTS
            .asset_record(
                crate::stage::AssetKind::Projectile,
                "projectile_chr_oxi_s_3_heatwave",
            )
            .unwrap(),
    )
    .unwrap();
    let actions: Value = serde_json::from_str(rows[7][2][5][0].as_str().unwrap()).unwrap();
    let mut each = actions[1].clone();
    // Replace the inner condition/recovery nodes (tested separately) with a counter write.
    each["_perTargetActions"] = json!([{
        "$type": "Torappu.Battle.Action.Nodes+AssignValueToBB",
        "_blackboardKey": "",
        "_blackboardSource": "CURRENT",
        "_keySource": "TARGET_INSTANCE_UID",
        "_keyTargetType": "TARGET",
        "_value": 1.0,
        "_copyFromKey": "",
        "_assignString": false
    }]);
    let list = load(json!([each.clone()])).unwrap();
    let mut no_fallback = each.clone();
    no_fallback["_useProjectileContextWhenSourceInvalid"] = json!(false);
    let strict = load(json!([no_fallback])).unwrap();
    let (mut b, source, _, mut s) = owner();
    let enemy = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let origin = b.grid(source);
    let attack = b.unit(source).modes[b.unit(source).mode]
        .attack
        .clone()
        .unwrap();
    let data = Shipped::open().projectile("projectile_arrow").unwrap();
    let shot = b
        .launch(Launch {
            data: &data,
            from: Origin::Unit(source, attack),
            start: Aim::Tile(origin),
            target: Aim::Unit(ObjectPtr::new(&b, enemy)),
        })
        .unwrap();
    // Source gone: fallback uses shot side + DEFAULT map layer; strict refuses.
    s.source = None;
    s.target = Some(enemy);
    s.projectile = Some(shot);
    let saved = (s.target, s.main_target, s.tile);
    let h = b.boards.insert(Blackboard::default());
    assert!(!b.run_actions(&strict, Some(&h), FROM_PROJECTILE, &mut s));
    assert!(b.run_actions(&list, Some(&h), FROM_PROJECTILE, &mut s));
    assert_eq!((s.target, s.main_target, s.tile), saved);
    assert_eq!(
        b.board(Some(&h)).int(&b.instance_uid(enemy).to_string()),
        Some(1)
    );
    // Dead target skipped when _checkTargetAlive is true.
    let h2 = b.boards.insert(Blackboard::default());
    b.unit_mut(enemy).hp = Fp::from(0);
    assert!(b.run_actions(&list, Some(&h2), FROM_PROJECTILE, &mut s));
    assert!(!b.board(Some(&h2)).has(&b.instance_uid(enemy).to_string()));
}
