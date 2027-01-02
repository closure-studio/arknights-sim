//! What six nodes of package a1 leave behind when they succeed. Their refusals are tested beside them.
use super::*;
use crate::engine::{Spawn, SpawnResult, action::FROM_PROJECTILE, projectile};
use crate::entity::{Aim, BuffData};
use crate::stage::{GameData, GridPosition, Input, Member, Run, prefab::shipped::Shipped};
use b1_nodes::{advance, at, hosted};

/// 333834C, 29851CC and 2984E18: a tile that was switched stays so when an operator leaves that is on its list, once.
#[test]
fn a_tile_keeps_its_mode_when_an_excluded_operator_leaves() {
    let list = node(
        "chen3_s2[try_resapwn]",
        "AddExcludeCharacterToDynamicBuffTile",
        "_targetType",
    );
    const G: GridPosition = GridPosition { row: 5, col: 3 };
    let input = Input {
        squad: vec![Member {
            card: 0x8000_0003,
            character: "char_201_moeshd".into(),
            phase: 1,
            level: 1,
            favor: 0,
            potential: 0,
            skill: 0,
            skill_level: 1,
            skin: None,
            module: None,
        }],
        ..Input::default()
    };
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let run = Run::load(&data, "act12side_06", &LEVEL_INPUTS, &input).unwrap();
    let mut b = Battle::new(0);
    b.start_game(run.into());
    let card = b
        .find_card(crate::engine::PlayerSide::Default, 0x8000_0003)
        .unwrap();
    let how = Spawn {
        free: true,
        force: true,
        ..Default::default()
    };
    let mode = |b: &Battle| b.tile_mode(G).unwrap();
    let first = mode(&b);
    for excluded in [true, false] {
        // The second visit shows that the list holds for one time only.
        let SpawnResult::Succeeded(Some(id)) = b.spawn_card(card, G, 1, how) else {
            panic!("{excluded}");
        };
        advance(&mut b, 45);
        b.switch_tile(G, 1 - first);
        let mut s = b.snapshot();
        s.source = Some(id);
        assert!(!excluded || b.run_actions(&list, None, BUFF, &mut s));
        assert!(b.withdraw(id, false, true, false));
        advance(&mut b, 1);
        let left = if excluded { 1 - first } else { first };
        assert_eq!(mode(&b), left, "{excluded}");
    }
}

/// 31A0F60: from the first enabled buff with the key on the host, or the default without the entry.
#[test]
fn a_token_reads_the_board_of_a_buff_of_its_host() {
    let mut raw = row("prosts[atk_up]", "AssignHostBlackboardToBuffBlackboard");
    raw["_defaultValue"] = json!(7.);
    let list = checked_node(raw, "_hostBuffKey");
    let (mut b, token, host, mut s) = hosted(("char_1012_skadi2", 0), true);
    s.buff = Some(attach(&mut b, host, token));
    let h = b.boards.insert(Blackboard::default());
    assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
    for (entry, read) in [(None, 7.), (Some(0.75), 0.75)] {
        let mut b = b.clone();
        let mut board = Blackboard::default();
        if let Some(value) = entry {
            board.put("atk", V::Number(value));
        }
        given(&mut b, host, "monstr_t_1[born_charge]", board, None);
        assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
        assert_eq!(b.board(Some(&h)).number("atk"), Some(read));
        // She is no token, so she has no host.
        let mut own = s.clone();
        own.buff = Some(attach(&mut b, host, host));
        assert!(!b.run_actions(&list, Some(&h), BUFF, &mut own));
    }
}
/// A buff with this key and nothing else, that lasts.
fn given(
    b: &mut Battle,
    id: InstanceId,
    key: &str,
    board: Blackboard,
    projectile: Option<ObjectPtr>,
) -> crate::engine::BuffId {
    let data = BuffData::from(crate::engine::Buff {
        key: key.into(),
        lifetime: None,
        modifiers: vec![],
        flags: vec![],
    });
    b.create_buff((id, Some(id)), &data.into(), board, None, projectile)
        .unwrap()
}

/// 31C3D20: the buffs of the tokens end, and none of the host or of a token of another one.
#[test]
fn a_host_ends_the_buffs_of_its_tokens() {
    const KEY: &str = "mlyss_s_3[token_buff]";
    let list = node("mlyss_s_3[buff]", "FinishTokenBuffsById", "_buffKey");
    for linked in [true, false] {
        let (mut b, token, host, mut s) = hosted(("char_1012_skadi2", 0), linked);
        for (id, key) in [(token, KEY), (host, KEY), (token, "another")] {
            given(&mut b, id, key, Blackboard::default(), None);
        }
        assert!(b.run_actions(&list, None, BUFF, &mut s));
        let has = |id, key| b.enabled_buffs(id, key, By::Anyone).count();
        assert_eq!(has(token, KEY), usize::from(!linked));
        assert_eq!((has(host, KEY), has(token, "another")), (1, 1));
    }
}

/// 327DAFC: 3 and 4 tiles away make 5.
#[test]
fn a_target_is_within_the_distance_of_the_projectile_of_its_buff() {
    let list = node(
        "lemuen_s3_attack",
        "CheckDistanceToProjectileCenter",
        "_distBbKey",
    );
    let (mut b, id, _, mut s) = owner();
    let data = Shipped::open().projectile("projectile_chr_ray_s2_logic");
    let (x, y) = b.ability_position(id);
    let shot = b.launch(projectile::Launch {
        data: &data.unwrap(),
        from: projectile::Origin::Ability(b.unit(id).modes[0].attack.clone().unwrap()),
        start: Aim::Fixed([x - 3., y - 4., 0.]),
        target: Aim::Fixed([x, y, 0.]),
    });
    let shot = ObjectPtr::new(&b, shot.unwrap());
    let by = given(&mut b, id, "shot", Blackboard::default(), Some(shot));
    s.target = Some(id);
    s.buff = Some(by);
    let h = b.boards.insert(Blackboard::default());
    for (limit, within) in [(5., true), (4.9, false)] {
        b.write(Some(&h), "dist_1", V::Number(limit));
        let found = b.run_actions(&list, Some(&h), FROM_PROJECTILE, &mut s);
        assert_eq!(found, within, "{limit}");
    }
}

/// 33578D8: char_4046_ebnhlz charges while nobody is there, up to the three shots of its board.
#[test]
fn a_charging_trait_counts_what_it_has_stored() {
    let list = node("ebnhlz_e_003_trait", "FilterChargeTimes", "_times");
    let (mut b, _, mut s) = w3_r3::deployed("char_4046_ebnhlz", 0, 4);
    let mut had = [0; 4];
    for (times, had) in had.iter_mut().enumerate() {
        let h = b.boards.insert(Blackboard::default());
        b.write(Some(&h), "times", V::Number(times as f32));
        let mut frames = 0;
        while !b.run_actions(&list, Some(&h), BUFF, &mut s) && frames < 400 {
            let near: Vec<_> = b.enemies().map(|(id, _)| id).collect();
            for enemy in near {
                b.enemy_mut(enemy).place(at(3, 1).center());
            }
            advance(&mut b, 1);
            frames += 1;
        }
        *had = frames;
    }
    // She has none at first, and never more than she can hold.
    assert!(had[0] > 0);
    assert_eq!(had.map(|n| n < 400), [true, true, true, false], "{had:?}");
}

/// 31D09A8 and 2783C5C: the first card from the left alone gets the buff, for the source.
#[test]
fn the_first_card_of_the_hand_gets_the_card_buff() {
    const KEY: &str = "makiri_e_002[tr]";
    let real = row(KEY, "CreateCardBuffWithSelectOrder");
    checked_node(real.clone(), "_selectOrder");
    let (mut b, id, _) = edited_neighbours(|run| {
        for (card, profession) in [(3, 2), (4, 4)] {
            let mut own = run.squad[0].clone();
            (own.member.card, own.profession) = (card, profession);
            run.squad.push(own);
        }
    });
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, id, id));
    let h = b.boards.insert(Blackboard::default());
    let side = b.unit(id).player_side;
    let cards = [3, 4].map(|card| b.find_card(side, card).unwrap());
    for (order, count, has) in [
        ("FROM_LEFT", 1, [1, 0]),
        ("FROM_RIGHT", 1, [0, 1]),
        ("FROM_LEFT", 2, [1, 1]),
    ] {
        let mut raw = real.clone();
        (raw["_selectOrder"], raw["_count"]) = (json!(order), json!(count));
        let list = load(json!([raw])).unwrap();
        let mut b = b.clone();
        assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
        let got = cards.map(|c| b.card(c).buffs.iter().filter(|x| x.key == KEY).count());
        assert_eq!(got, has, "{order} {count}");
    }
}

/// 32EDA08, with the skill types of the skill table: 1 for skchr_shu_3 and 0 for sktok_skadi2_1.
#[test]
fn a_skill_has_the_type_of_the_table() {
    let list = node(
        "atk_up_on_manual_skill_start[listener]",
        "CheckCharacterSkillType",
        "_skillType",
    );
    let (mut b, _, mut s) = w3_r3::deployed("char_2025_shu", 2, 3);
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    let (mut b, token, _, mut s) = hosted(("char_1012_skadi2", 0), true);
    s.buff = Some(attach(&mut b, token, token));
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    assert_eq!(at(3, 5), b.grid(token));
}
