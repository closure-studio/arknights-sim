use crate::engine::{
    BlackboardValue, Buff,
    action::{BUFF, FROM_ABILITY},
    edited_neighbours,
};
use crate::stage::{
    GridPosition,
    prefab::shipped::{Shipped, scheduler_nodes},
};

#[test]
fn b1_ymillu_resolves_the_endpoint_once_and_uses_the_board_count() {
    let ability = Shipped::open()
        .ability(
            crate::stage::AssetKind::Enemy,
            "enemy_1312_ymillu",
            "AnimatedActionToOwnerAbility",
        )
        .unwrap();
    let spell = ability
        .specs
        .last()
        .unwrap()
        .class
        .concrete()
        .downcast_ref::<crate::parts::ability::action::ToOwner>()
        .unwrap();
    let (mut b, _, _) = edited_neighbours(|_| {});
    let host = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let board = b.boards.insert(Default::default());
    let mut s = b.snapshot();
    s.source = Some(host);
    assert!(!b.run_actions(&spell.actions, Some(&board), FROM_ABILITY, &mut s));
    b.write(
        Some(&board),
        "enemy_key",
        BlackboardValue::String("enemy_1000_gopro_2".into()),
    );
    let before = b.tables().of_type(true).len();
    let start = b.grid(host);
    // 2971FE4 sorts the shared list in place; a second query can reverse a tie.
    let end = b
        .clone()
        .nearest_endpoint(start, false, crate::stage::map::MotionMode::Walk, true)
        .unwrap()
        .0;
    for count in [0, 2] {
        let mut battle = b.clone();
        battle.write(Some(&board), "cnt", BlackboardValue::Number(count as f32));
        assert!(battle.run_actions(&spell.actions, Some(&board), FROM_ABILITY, &mut s));
        let children = &battle.tables().of_type(true)[before..];
        assert_eq!(children.len(), count);
        for &id in children {
            assert_eq!(battle.enemy(id).host_uid, battle.instance_uid(host));
            let route = &battle.cursor(battle.main_cursor(id)).data;
            assert_eq!((route.start, route.end), (start, end));
        }
    }
}

#[test]
fn runtime_route_spawns_at_the_snapshot_and_only_the_host_kills_its_token() {
    let mut actions = vec![];
    let (mut b, op, _) = edited_neighbours(|run| {
        actions = scheduler_nodes(
            &[
                ("SummonEnemyWithRuntimeRoute", "enemy_dhtb_summon"),
                ("EnemyKillToken", "redace_tal_trigger"),
            ],
            run,
        );
    });
    let host = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    let mut s = b.snapshot();
    s.source = Some(host);
    s.tile = b.root_tile(op);
    let board = b.global_board(0);
    b.write(
        Some(&board),
        "enemy_key",
        BlackboardValue::String("enemy_1000_gopro_2".into()),
    );
    let sid = b.current_sid();
    let spawn = actions[0].node(0);
    b.scheduler_mut(sid).allow_summon = false;
    assert!(!spawn.execute(&mut b, Some(&board), BUFF, &mut s));
    b.scheduler_mut(sid).allow_summon = true;
    assert!(spawn.execute(&mut b, Some(&board), BUFF, &mut s));
    let child = *b.tables().of_type(true).last().unwrap();
    assert_eq!(b.enemy(child).host_uid, b.instance_uid(host));
    let route = &b.cursor(b.main_cursor(child)).data;
    assert_eq!(route.start, s.tile.unwrap());
    assert_eq!(route.end, GridPosition { row: 0, col: 0 });
    let kill = actions[1].node(0);
    s.target = Some(host);
    b.enemy_mut(child).host_uid = b.instance_uid(op);
    assert!(kill.execute(&mut b, Some(&board), BUFF, &mut s));
    assert!(b.alive(child));
    b.enemy_mut(child).host_uid = b.instance_uid(host);
    assert!(kill.execute(&mut b, Some(&board), BUFF, &mut s));
    assert!(!b.alive(child));
}

/// 31A65C0: a list that runs without a board, as that of a football (2BA72F4), has nothing to write to.
#[test]
fn a_ratio_without_a_board_is_not_written() {
    let mut actions = vec![];
    let (mut b, _, target) = edited_neighbours(|run| {
        actions = scheduler_nodes(&[("AssignHpRatioToBB", "pckstp_a[display_hp]")], run);
    });
    let (node, board) = (actions[0].node(0), b.global_board(0));
    let mut s = b.snapshot();
    let own = Buff {
        key: "own".into(),
        flags: vec![],
        modifiers: vec![],
        lifetime: None,
    };
    s.buff = b.add_buff(target, None, own).unwrap();
    assert!(node.execute(&mut b, Some(&board), BUFF, &mut s));
    assert_eq!(b.board(Some(&board)).number("cur_hp_ratio"), Some(1.));
    assert!(!node.execute(&mut b, None, BUFF, &mut s));
}

#[test]
fn parrot_changes_motion_and_reenters_its_tile_after_release() {
    let mut actions = vec![];
    let (mut b, op, _) = edited_neighbours(|run| {
        actions = scheduler_nodes(
            &[
                ("ReleaseFromBlocker", "enemy_trcerb_position_check"),
                // A single ChangeMotionMode: parrot also has a reset on disable.
                ("ChangeMotionMode", "enemy_dugago_t[fly]"),
                ("UpdateEnemyCurrentTile", "parrot_a[fly]"),
            ],
            run,
        );
    });
    let id = b.enemies().find(|&(id, _)| b.alive(id)).unwrap().0;
    b.release_from_blocker(id);
    b.set_position(id, b.ability_position(op));
    assert!(b.takes_blocker(op, id));
    b.add_blockee(op, id);
    assert_eq!(b.blocker(id), Some(op));
    let mut s = b.snapshot();
    let board = b.global_board(0);
    s.target = Some(op);
    assert!(
        !actions[0]
            .node(0)
            .execute(&mut b, Some(&board), BUFF, &mut s)
    );
    s.target = Some(id);
    assert!(
        actions[0]
            .node(0)
            .execute(&mut b, Some(&board), BUFF, &mut s)
    );
    assert!(b.blocker(id).is_none());
    s.buff = b
        .add_buff(
            id,
            Some(id),
            Buff {
                key: "parrot_a[fly]".into(),
                flags: vec![],
                modifiers: vec![],
                lifetime: None,
            },
        )
        .unwrap();
    let change = actions[1].node(0);
    assert!(change.execute(&mut b, Some(&board), BUFF, &mut s));
    assert!(b.on_ground(id));
    b.write(Some(&board), "motion", BlackboardValue::Number(1.));
    assert!(change.execute(&mut b, Some(&board), BUFF, &mut s));
    assert!(!b.on_ground(id));
    let old = b.root_tile(id).unwrap();
    let at = b.all_tiles().find(|&at| at != old).unwrap();
    b.set_position(id, at.center());
    assert_eq!(b.root_tile(id), Some(old));
    assert!(
        actions[2]
            .node(0)
            .execute(&mut b, Some(&board), BUFF, &mut s)
    );
    assert_eq!(b.root_tile(id), Some(at));
    assert!(b.enemies_on(at).contains(&id));
    assert!(!b.enemies_on(old).contains(&id));
    let route = b.cursor(b.main_cursor(id)).route.clone();
    let other = b
        .spawn_with_route(
            crate::engine::scheduler::MAIN,
            "enemy_1000_gopro_2",
            route,
            &Default::default(),
        )
        .unwrap();
    b.set_position(other, at.center());
    b.update_current_tile(other, true);
    assert_eq!(b.enemies_on(at).last(), Some(&other));
    assert!(
        actions[2]
            .node(0)
            .execute(&mut b, Some(&board), BUFF, &mut s)
    );
    assert_eq!(b.enemies_on(at).last(), Some(&id));
}

#[test]
fn root_projectile_needs_a_key_and_ignores_the_snapshot_tile() {
    let mut actions = vec![];
    let key = "projectile_enemy_hymhr_2";
    let (mut b, op, other) = edited_neighbours(|run| {
        actions = scheduler_nodes(
            &[(
                "EmitProjectileOnSourceRootTile",
                "projectile_on_killed[on_tile]",
            )],
            run,
        );
        run.shots
            .insert(key.into(), Shipped::open().projectile(key).unwrap());
    });
    let mut s = b.snapshot();
    s.ability = b.unit(op).modes[b.unit(op).mode].attack.clone();
    s.buff = b
        .add_buff(
            op,
            Some(op),
            Buff {
                key: "root".into(),
                flags: vec![],
                modifiers: vec![],
                lifetime: None,
            },
        )
        .unwrap();
    s.tile = b.root_tile(other);
    let board = b.global_board(0);
    let node = actions[0].node(0);
    assert!(!node.execute(&mut b, Some(&board), FROM_ABILITY, &mut s));
    b.write(
        Some(&board),
        "projectile",
        BlackboardValue::String(key.into()),
    );
    assert!(node.execute(&mut b, Some(&board), FROM_ABILITY, &mut s));
    let shot = b
        .shots()
        .into_iter()
        .filter_map(|p| p.lock(&b))
        .find(|&id| &*b.shot(id).data.key == key)
        .unwrap();
    assert_eq!(b.shot_source(shot), Some(op));
    assert_eq!(
        b.shot(shot).trace_at,
        Some(b.root_tile(op).unwrap().center())
    );
}

#[test]
fn roland_finish_host_buffs_and_trigger_range_update_follow_native_gates() {
    let mut actions = vec![];
    let (mut b, op, other) = edited_neighbours(|run| {
        actions = scheduler_nodes(
            &[
                ("FinishHostBuffsById", "rabbtr_a[token_exist]"),
                ("TriggerAttackRangeUpdate", "roland_rabbtr_exist"),
            ],
            run,
        );
    });
    let board = b.global_board(0);
    // Counterexample: non-token target fails FinishHostBuffsById.
    let mut s = b.snapshot();
    s.buff = b
        .add_buff(
            op,
            Some(op),
            Buff {
                key: "roland_rabbtr_exist".into(),
                flags: vec![],
                modifiers: vec![],
                lifetime: None,
            },
        )
        .unwrap();
    let finish_host = actions[0].node(0);
    assert!(!finish_host.execute(&mut b, Some(&board), BUFF, &mut s));
    assert!(
        b.enabled_buffs(op, "roland_rabbtr_exist", crate::engine::By::Anyone)
            .next()
            .is_some()
    );
    // Mark `other` as a token linked to `op` (host.linked == token.card_uid).
    let r = std::sync::Arc::make_mut(&mut b.running_game().run);
    r.squad[1].linked = r.squad[0].member.card;
    r.squad[0].linked = r.squad[1].member.card;
    r.squad[1].token = Some(crate::entity::card::TokenData {
        no_tile_buff: false,
        policy: crate::entity::card::Policy::Default,
        side: crate::entity::BattleSide::Ally,
        infinite: false,
        recharge_once: false,
        hidden: false,
        ignore_excluded: false,
        initial: 1,
        rally: false,
        category: 1,
        rewrite: false,
        rewrite_all: false,
        height_only: false,
        height_by_self: false,
        allow_block: false,
        sync_sp: false,
        resource: false,
        trap: false,
        filter_tags: vec![],
        offset: GridPosition { row: 0, col: 0 },
    });
    s.buff = b
        .add_buff(
            other,
            Some(other),
            Buff {
                key: "rabbtr_a[token_exist]".into(),
                flags: vec![],
                modifiers: vec![],
                lifetime: None,
            },
        )
        .unwrap();
    assert!(finish_host.execute(&mut b, Some(&board), BUFF, &mut s));
    assert!(
        b.enabled_buffs(op, "roland_rabbtr_exist", crate::engine::By::Anyone)
            .next()
            .is_none()
    );
    // Missing host still returns true.
    std::sync::Arc::make_mut(&mut b.running_game().run).squad[0].linked = 9999;
    assert!(finish_host.execute(&mut b, Some(&board), BUFF, &mut s));

    // TriggerAttackRangeUpdate: emits RangeChanged and clears attack_tiles; null target fails.
    let trigger = actions[1].node(0);
    let mut empty = b.snapshot();
    assert!(!trigger.execute(&mut b, Some(&board), BUFF, &mut empty));
    let mut s_op = b.snapshot();
    s_op.buff = b
        .enabled_buffs(op, "moeshd_t_1[self]", crate::engine::By::Anyone)
        .next();
    let seen = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = seen.clone();
    let listener: crate::engine::Listener = std::sync::Arc::new(move |_, (id, _)| {
        if id == Some(op) {
            count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    });
    b.events
        .listen(crate::engine::BattleEvent::RangeChanged, false, &listener);
    assert!(trigger.execute(&mut b, Some(&board), BUFF, &mut s_op));
    assert_eq!(seen.load(std::sync::atomic::Ordering::Relaxed), 1);
}
