use super::*;
use crate::parts::node::event_tests::{node, owner};

#[test]
fn necras_merges_before_the_selector_check_even_on_failure() {
    let list = node(
        "necras_s_3[delay_upgrade]",
        "TriggerAbilityUseSelectorMergeBB",
        "_checkAbilityIsReady",
    );
    let (mut base, host, _, mut s) = owner();
    let ability = mounted(
        &mut base,
        host,
        AssetKind::Character,
        "char_450_necras",
        "EmptyAbility",
        Blackboard::default(),
    );
    let target = base.ability(&ability).board.clone();
    let source = base.boards.insert(Blackboard::default());
    base.write(
        Some(&source),
        "ability_name",
        V::String("NecrasTokenSelector".into()),
    );
    base.write(Some(&source), "max_cnt", V::Number(3.));
    for present in [true, false] {
        let mut b = base.clone();
        if !present {
            b.ability_mut(&ability).selector = None;
        }
        assert_eq!(b.run_actions(&list, Some(&source), BUFF, &mut s), present);
        assert_eq!(b.board(Some(&target)).number("max_cnt"), Some(3.));
    }
}

#[test]
fn queue_consumes_one_tile_per_search_and_resets_only_the_owner() {
    for (key, buff) in [
        ("char_4164_tecno", "tecno_t_1"),
        ("char_450_necras", "necras_t_1"),
    ] {
        let push = node(
            buff,
            "NecromancerAssignTargetTileToSelector",
            "_ignoreRangeCheck",
        );
        let (mut b, host, _, mut s) = owner();
        let own = mounted(
            &mut b,
            host,
            AssetKind::Character,
            key,
            "EmptyAbility",
            Blackboard::default(),
        );
        let borrow = mounted(
            &mut b,
            host,
            AssetKind::Character,
            key,
            "SpawnTokenOnTileByIDAbility",
            Blackboard::default(),
        );
        let selector = b.ability_selector(&borrow).unwrap();
        let mut targeting = b.targeting(&borrow);
        targeting.range.id = Some("x-4".into());
        b.reset_selector(&selector, &targeting, None);
        let class = b.selector(&selector).class.clone();
        let range = b.selector(&selector).range.as_ref().unwrap();
        let tiles: Vec<_> = b
            .find_tiles_in_range(range, b.ability_position(host))
            .into_iter()
            .filter(|&t| {
                class.validates_tile(&b, b.selector(&selector), t) && b.bottom(t).is_none()
            })
            .collect();
        assert!(tiles.len() >= 2, "{key} {tiles:?}");
        let enemy = b.enemies().next().unwrap().0;
        s.buff = b
            .add_buff(
                enemy,
                Some(host),
                Buff {
                    key: "event".into(),
                    lifetime: None,
                    modifiers: vec![],
                    flags: vec![],
                },
            )
            .unwrap();
        let board = b.boards.insert(Blackboard::default());
        b.enemy_mut(enemy).registered = None;
        assert!(!b.run_actions(&push, Some(&board), BUFF, &mut s));
        for tile in [tiles[0], tiles[0], b.grid(host), tiles[1]] {
            b.enemy_mut(enemy).registered = Some(tile);
            assert!(b.run_actions(&push, Some(&board), BUFF, &mut s));
        }
        let pick = |b: &mut Battle| {
            let mut found = Vec::new();
            class.post_filter_tiles(b, &selector, &mut found);
            found
        };
        assert_eq!(pick(&mut b), [tiles[0]]);
        let mut reset = b.clone();
        reset.reset_selector(&b.ability_selector(&own).unwrap(), &b.targeting(&own), None);
        assert!(pick(&mut reset).is_empty());
        b.reset_selector(&selector, &targeting, None);
        assert_eq!(pick(&mut b), [tiles[0]]);
        assert!(pick(&mut b).is_empty());
        assert_eq!(pick(&mut b), [tiles[1]]);
        assert!(pick(&mut b).is_empty());
    }
}
