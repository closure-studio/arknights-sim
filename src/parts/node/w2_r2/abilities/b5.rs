use super::*;
use crate::engine::By;
use crate::engine::action::ActionList;
use crate::engine::context::Snapshot;
use crate::parts::node::event_tests::owner;
use crate::parts::target::tile::necromancer::{next_tile, push};

/// NecromancerUpgradeTokenSelector: stacks first, then how near the queued tile is.
#[test]
fn morphs_upgrades_the_least_stacked_token_nearest_to_the_queued_tile() {
    let (mut b, host, other, _) = owner();
    let mount = |b: &mut Battle, key: &str, class: &str, most: f32| {
        let mut board = Blackboard::default();
        board.put("morphs_upgrade_max_target", V::Number(most));
        mounted(b, host, AssetKind::Character, key, class, board)
    };
    let own = mount(&mut b, "char_450_necras", "EmptyAbility", 1.);
    Arc::make_mut(&mut b.ability_mut(&own).meta).name = "MorphsTokenSelector".into();
    let upgrade = mount(
        &mut b,
        "char_4152_morphs",
        "AnimatedActionToTargetAbility",
        2.,
    );
    let queue = b.ability_selector(&own).unwrap();
    let selector = b.ability_selector(&upgrade).unwrap();
    let pick = |b: &mut Battle, ids: &[Id]| {
        let mut found = ids.to_vec();
        let class = b.selector(&selector).class.clone();
        class.post_filter(b, &selector, &mut found);
        found
    };
    // They stand on neighbouring tiles, so one is on the queued tile and the other beside it.
    let (at, beside) = (b.grid(host), b.grid(other));
    for (tile, first, second) in [(at, host, other), (beside, other, host)] {
        for order in [[host, other], [other, host]] {
            assert!(push(&mut b, &queue, tile, false));
            assert_eq!(pick(&mut b, &order), [first, second]);
            assert_eq!(next_tile(&mut b, &own), None);
        }
    }
    // One candidate draws nothing, but still takes the entry.
    assert!(push(&mut b, &queue, at, false));
    let mut random = b.random_imp().clone();
    assert_eq!(pick(&mut b, &[other]), [other]);
    assert_eq!(next_tile(&mut b, &own), None);
    // Shuffle of two draws for both places; without an entry its order stays.
    let mut expected = [host, other];
    random.shuffle(&mut expected, 2);
    assert_eq!(pick(&mut b, &[host, other]), expected);
    assert_eq!(b.random_imp().next(), random.next());

    b.add_buff(
        host,
        Some(host),
        Buff {
            key: "morphs_t_1[upgrade]".into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        },
    )
    .unwrap()
    .unwrap();
    assert!(push(&mut b, &queue, at, false));
    assert_eq!(pick(&mut b, &[host, other]), [other, host]);
    b.selector_mut(&selector).given.most = 1;
    assert_eq!(pick(&mut b, &[host, other]), [other]);
    // The node that fills queues wants the other class (3362EC0).
    assert!(!push(&mut b, &selector, at, false));
}

fn tiles(at: &[(i32, i32)]) -> Vec<crate::stage::GridPosition> {
    at.iter()
        .map(|&(row, col)| crate::stage::GridPosition { row, col })
        .collect()
}
fn on(center: (f32, f32), size: (f32, f32)) -> crate::engine::Shape {
    crate::engine::Shape::Box { center, size }
}

/// CharacterSharedTileAuraAbility: joined rows, then the columns with a tile outside them (2A7FCDC).
#[test]
fn thorn2_covers_the_lines_of_its_card() {
    let (mut b, host, ..) = owner();
    let mount = |b: &mut Battle| {
        let a = mounted(
            b,
            host,
            AssetKind::Character,
            "char_1039_thorn2",
            "CharacterSharedTileAuraAbility",
            Blackboard::default(),
        );
        b.grid_range(b.ability(&a).collider.as_ref().unwrap())
            .shapes
            .clone()
    };
    assert_eq!(mount(&mut b), []);
    let rows = [
        (1, 1),
        (1, 2),
        (1, 3),
        (2, 1),
        (2, 2),
        (2, 3),
        (4, 1),
        (4, 2),
    ];
    let cols = [
        (1, 2),
        (2, 2),
        (1, 3),
        (2, 3),
        (3, 3),
        (0, 7),
        (1, 7),
        (2, 7),
    ];
    let lines = crate::parts::projectile::extra::Tiles {
        lines: [tiles(&rows), tiles(&cols)],
        ..Default::default()
    };
    let lines = b.extra_data.insert(Box::new(lines));
    let card = b.card_of(host).unwrap();
    b.card_shared(card).extra = Some(lines);
    // It stands on row 3, column 5. Column 2 lies in the rows, column 3 reaches out of them.
    assert_eq!(
        mount(&mut b),
        [
            on((-3., -1.5), (3., 2.)),
            on((-3.5, 1.), (2., 1.)),
            on((-2., -1.), (1., 3.)),
            on((2., -2.), (1., 3.)),
        ]
    );
}

/// FoamSpreadRange 2AA7400 on main_01-01, from row 3, column 5 and to the left, over the road alone.
#[test]
fn thumpy_foam_spreads_forward_first_and_anew_at_each_attachment() {
    let (mut b, host, ..) = owner();
    let run = Arc::make_mut(&mut b.running_game().run);
    for buff in ["thumpy_s_2[trigger]", "thumpy_s_2[block]"] {
        run.templates.insert(buff.into(), Default::default());
    }
    let mount = |b: &mut Battle, most: f32| {
        let mut board = Blackboard::default();
        board.put("max_cnt", V::Number(most));
        mounted(
            b,
            host,
            AssetKind::Character,
            "char_4235_thumpy",
            "FoamSpreadAuraAbility",
            board,
        )
    };
    let lies = |b: &Battle, a: &AbilityRef| {
        b.grid_range(b.ability(a).collider.as_ref().unwrap())
            .grids
            .to_vec()
    };
    let a = mount(&mut b, 5.);
    // DFS: of the tiles around the last one it takes the offsets from the end, forward comes last.
    let spread = [(3, 5), (3, 4), (4, 4), (3, 3), (3, 2)];
    assert_eq!(lies(&b, &a), tiles(&spread));
    let range = b.ability(&a).collider.clone().unwrap();
    assert_eq!(
        b.grid_range(&range).shapes,
        [on((0., 1.5), (1., 4.)), on((1., 1.), (1., 1.))]
    );
    b.detach_ability(&a);
    b.unit_mut(host).direction = 1;
    b.attach_ability(&a, host, false);
    let right = [(3, 5), (3, 6), (3, 7)];
    assert_eq!(lies(&b, &a)[..3], tiles(&right));
    b.unit_mut(host).direction = 3;

    let wall = |b: &mut Battle, row, col| {
        let at = crate::stage::GridPosition { row, col };
        b.tile_mut(at).passable = 0;
    };
    // With a wall in front of it, it starts at its sides.
    let mut walled = b.clone();
    wall(&mut walled, 3, 4);
    let a = mount(&mut walled, 3.);
    assert_eq!(lies(&walled, &a), tiles(&[(3, 5), (2, 5), (1, 5)]));
    // Without the tile at its feet there is room for one less (2AA7820).
    wall(&mut b, 3, 5);
    let a = mount(&mut b, 3.);
    assert_eq!(lies(&b, &a), tiles(&[(3, 4), (4, 4)]));
}

/// CreateBuffInRange._useCurrentModeRange: the range is that of the unit's current mode, at the target.
#[test]
fn dminon_makes_enemies_unevadeable_only_in_the_range_of_the_current_mode() {
    let (key, e, mark) = ("dminon_s_2", Event::BuffTrigger, "dminon_s_2[unevadeable]");
    let loaded = read(key, e, &[mark], |_| {}).unwrap();
    let (mut base, _, from) = edited_neighbours(|r| r.templates.extend(loaded.clone()));
    let enemy = base.enemies().find(|&(id, _)| base.alive(id)).unwrap().0;
    let tile = base.grid(from);
    base.enemy_mut(enemy).place(tile.center());
    let attack = base.unit(from).modes[base.unit(from).mode_index()]
        .attack
        .clone()
        .unwrap();
    let mut s = base.snapshot();
    s.buff = Some(attach(&mut base, from, from, key, Blackboard::default()));
    let board = base.boards.insert(Blackboard::default());
    let count = |range: Option<&str>, at: (f32, f32), l: &ActionList, s: &Snapshot| {
        let mut b = base.clone();
        b.ability_mut(&attack).range.id = range.map(Into::into);
        b.enemy_mut(enemy).place(at);
        let ran = b.run_actions(l, Some(&board), BUFF, &mut s.clone());
        (ran, b.enabled_buffs(enemy, mark, By::Anyone).count())
    };
    let list = &loaded[key].lists[&e];
    let ((x, y), here) = (tile.center(), tile.center());
    // x-5 has the four neighbours, 0-1 only the own tile.
    assert_eq!(count(Some("x-5"), (x + 1., y), list, &s), (true, 1));
    assert_eq!(count(Some("0-1"), (x + 1., y), list, &s), (true, 0));
    assert_eq!(count(Some("0-1"), here, list, &s), (true, 1));
    // Without a range the node fails (31B7700).
    assert_eq!(count(None, here, list, &s), (false, 0));

    // The range of the target needs a character, that of the source does not.
    for (of_target, want) in [(false, (true, 1)), (true, (false, 0))] {
        let edited = read(key, e, &[mark], |l| {
            l[0]["_targetType"] = json!("TARGET");
            l[0]["_useTargetRangeInsteadOfSource"] = json!(of_target);
        })
        .unwrap();
        let mut s = s.clone();
        s.target = Some(enemy);
        assert_eq!(count(Some("0-1"), here, &edited[key].lists[&e], &s), want);
    }
}
