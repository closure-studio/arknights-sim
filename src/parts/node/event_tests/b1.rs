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
