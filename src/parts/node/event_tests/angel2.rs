//! Package b4: the shot of char_1041_angel2 that brings an operator back, and the small nodes beside it.
use super::token_projectile::prefab_node;
use super::*;
use crate::engine::projectile::{Launch, Origin};
use crate::engine::{CardRef, PlayerSide, Spawn, SpawnResult};
use crate::entity::card::{CardBuff, Lifetime};
use crate::entity::{Aim, Assignment, Family};
use crate::stage::AssetKind::Character;
use crate::stage::prefab::shipped::Shipped;
use crate::stage::{GameData, GridPosition, Input, Member, Run};

const KEY: &str = "char_1041_angel2";
const CARD: &str = "card_id";
const CARDS: [u32; 4] = [0x8000_0003, 0x8000_0004, 0x8000_0005, 0x8000_0006];
/// The owner of the shot, two for the ground and one for a highland.
const SQUAD: [&str; 4] = [
    "char_500_noirc",
    "char_502_nblade",
    "char_208_melan",
    "char_503_rang",
];
const SPOTS: [GridPosition; 4] = [
    GridPosition { row: 3, col: 4 },
    GridPosition { row: 3, col: 5 },
    GridPosition { row: 3, col: 6 },
    GridPosition { row: 4, col: 5 },
];
const FREE: Spawn = Spawn {
    manual: false,
    strict: false,
    free: true,
    force: true,
    ignore_advanced: false,
    keep_state: false,
};

fn squad() -> (Battle, [InstanceId; 4]) {
    static DATA: LazyLock<GameData> = LazyLock::new(|| GameData::open(Path::new("data/gamedata")).unwrap());
    let member = |(card, key): (u32, &str)| Member {
        card,
        character: key.into(),
        phase: 0,
        level: 1,
        favor: 0,
        potential: 0,
        skill: -1,
        skill_level: 0,
        skin: None,
        module: None,
    };
    let input = Input {
        squad: CARDS.into_iter().zip(SQUAD).map(member).collect(),
        ..Input::default()
    };
    let mut run = Run::load(&DATA, "main_01-01", &LEVEL_INPUTS, &input).unwrap();
    let mut all = templates(&["empty"], &Blackboard::default()).unwrap();
    let empty = all["empty"].clone();
    all.insert("angel2_s_3[sp]".into(), empty);
    run.templates.extend(all);
    let mut b = Battle::new(0);
    b.record_trace();
    b.start_game(run.into());
    let ids = [0, 1, 2, 3].map(|i| match b.spawn_card(card(&b, i), SPOTS[i], 1, FREE) {
        SpawnResult::Succeeded(Some(id)) => id,
        _ => panic!("{i} did not deploy"),
    });
    frames(&mut b, 60);
    (b, ids)
}
fn frames(b: &mut Battle, count: u32) {
    for _ in 0..count {
        b.on_tick(|_, _| {});
    }
}
fn card(b: &Battle, i: usize) -> CardRef {
    b.find_card(PlayerSide::Default, CARDS[i]).unwrap()
}
/// A shot of `id` to that tile.
fn shot(b: &mut Battle, id: InstanceId, to: GridPosition) -> InstanceId {
    let data = Shipped::open()
        .projectile("projectile_chr_yukari_s1_final")
        .unwrap();
    let attack = b.unit(id).modes[b.unit(id).mode].attack.clone().unwrap();
    let shot = b.launch(Launch {
        data: &data,
        from: Origin::Unit(id, attack),
        start: Aim::Tile(b.grid(id)),
        target: Aim::Tile(to),
    });
    let shot = shot.unwrap();
    b.trace_target(shot, &Aim::Tile(to));
    shot
}
fn card_buff(key: &str) -> CardBuff {
    CardBuff {
        checker: None,
        key: key.into(),
        board: Blackboard::default(),
        ratio: false,
        owner: ObjectPtr::NULL,
        stack_key: String::new(),
        advance: 0,
        uid: None,
        source: None,
        life: Lifetime::Next,
    }
}
fn own(name: &str, field: &str) -> ActionList {
    checked_node(prefab_node(Character, KEY, name), field)
}

/// 3355978: the longest respawn, then the higher cost. A card that only counts elsewhere, and none at all.
#[test]
fn the_card_that_waits_longest_is_recorded() {
    let find = own("Angel2FindRefreshRespawnTimeTarget", "_keyToStore");
    let (mut b, [id, first, second, ranged]) = squad();
    let h = b.boards.insert(Blackboard::default());
    b.write(Some(&h), CARD, V::String("old".into()));
    let found = |b: &mut Battle| {
        let own = shot(b, id, SPOTS[1]);
        let mut s = b.snapshot();
        s.projectile = Some(own);
        let done = b.run_actions(&find, Some(&h), BUFF, &mut s);
        (done, b.board(Some(&h)).text(CARD).unwrap().to_owned())
    };
    // 3355EA0: nobody waits, and the key stays.
    assert_eq!(found(&mut b), (false, "old".into()));
    b.suicide(first, true, true);
    frames(&mut b, 30);
    b.suicide(second, true, true);
    frames(&mut b, 30);
    b.suicide(ranged, true, true);
    frames(&mut b, 30);
    let waits = |b: &Battle, i| b.card(card(b, i)).remaining.unwrap();
    assert!(waits(&b, 1) < waits(&b, 2) && waits(&b, 2) < waits(&b, 3));
    assert_eq!(found(&mut b), (true, CARDS[2].to_string()));
    // The cost decides only between equal times: that of the first card is raised here.
    let equal = waits(&b, 2);
    let mut even = b.clone();
    let c = card(&even, 1);
    even.card_mut(c).remaining = Some(equal);
    assert_eq!(found(&mut even), (true, CARDS[2].to_string()));
    even.card_mut(c).delta = 20;
    assert_eq!(found(&mut even), (true, CARDS[1].to_string()));
    for (key, expected) in [("other", CARDS[2]), ("char_angel2_target_free", CARDS[1])] {
        let c = card(&b, 2);
        b.add_card_buff(c, card_buff(key));
        assert_eq!(found(&mut b), (true, expected.to_string()));
    }
}

/// 333BC8C with TileFilter 36 behind `MeleeTileSelector`: the tile of the shot, or none.
#[test]
fn the_recorded_card_comes_to_the_tile_of_the_shot() {
    let name = "Angel2DeployCharacterOnTileBySelector";
    let raw = BTreeMap::from([("angel2_s_3[sp]".to_owned(), template("angel2_s_3[sp]"))]);
    let mut node = prefab_node(Character, KEY, name);
    // The shipped one gives its SP and ends at once. Here it stays, to be seen.
    node["_buffToCharacter"][0]["lifeTimeType"] = json!("INFINITY");
    let nodes = json!([node]);
    let deploy = load_among(&raw, nodes, &mut None).0.unwrap();
    let (mut b, [id, first, _, ranged]) = squad();
    let made = Shipped::open()
        .ability(Character, KEY, "EmptyAbility")
        .unwrap();
    b.unit_mut(id).searches = made.searches.into();
    b.set_up_searches(id);
    let a = b.make_abilities(id, &made.specs).pop().unwrap();
    assert_eq!(b.ability(&a).meta.name.as_ref(), "MeleeTileSelector");
    let data = Assignment {
        family: Family::General,
        signal: None,
        range: crate::engine::RangeOptions {
            id: Some("x-1".into()),
            radius: -1.,
        },
        board: Default::default(),
    };
    b.give_ability(&a, id, &data);
    b.attach_ability(&a, id, false);
    b.suicide(first, true, true);
    b.suicide(ranged, true, true);
    // Until they have left their tiles.
    frames(&mut b, 90);
    let run = |b: &mut Battle, uid: &str, to: Option<GridPosition>| {
        let own = to.map(|to| shot(b, id, to));
        let mut s = b.snapshot();
        s.source = Some(id);
        s.projectile = own;
        let h = b.boards.insert(Blackboard::default());
        b.write(Some(&h), CARD, V::String(uid.into()));
        b.write(Some(&h), "direction", V::Number(3.));
        let done = b.run_actions(&deploy, Some(&h), BUFF, &mut s);
        let left = b.board(Some(&h)).text(CARD).is_some();
        let new = b
            .operators()
            .map(|(new, _)| new)
            .find(|&new| b.alive(new) && b.card_of(new) == Some(card(b, 1)));
        (done, left, new)
    };
    let uid = CARDS[1].to_string();
    // The road under the shot is free.
    let mut near = b.clone();
    let (done, left, new) = run(&mut near, &uid, Some(SPOTS[1]));
    assert_eq!((done, left), (true, true));
    let new = new.expect("deployed");
    assert_eq!((near.grid(new), near.unit(new).direction), (SPOTS[1], 3));
    let given = near.enabled_buffs(new, "angel2_s_3[sp]", By::Only(Some(id)));
    assert_eq!(given.count(), 1);
    assert!(near.shared(id).extra.is_none());
    // 333BE70, 333BE90, 333BEA8, 333BEE0, 333BF32
    let highland = CARDS[3].to_string();
    for (uid, to) in [
        ("", Some(SPOTS[1])),
        ("7", Some(SPOTS[1])),
        (highland.as_str(), Some(SPOTS[1])),
        (uid.as_str(), None),
    ] {
        assert_eq!(run(&mut b.clone(), uid, to), (false, true, None), "{uid}");
    }
    // 333C11C: without a tile the key goes.
    // The range of the shipped selector is the one tile, and here its owner stands on it.
    assert_eq!(run(&mut b, &uid, Some(SPOTS[0])), (false, false, None));
}

/// 3351800 → 2BA169C: the next tick takes the whole way, not a step.
#[test]
fn an_enemy_takes_the_height_at_once() {
    let list = node(
        "chyue_s_2_finish_levitate",
        "ChangeEnemyLevitateHeightImmediately",
        "_target",
    );
    let (mut b, id, _) = edited_neighbours(|_| {});
    let enemy = moving_enemy(&mut b);
    let mut s = b.snapshot();
    s.buff = Some(attach(&mut b, id, id));
    assert!(!b.run_actions(&list, None, BUFF, &mut s));
    b.enemy_mut(enemy).height.target = 3.;
    let mut slow = b.clone();
    s.buff = Some(attach(&mut b, enemy, enemy));
    assert!(b.run_actions(&list, None, BUFF, &mut s));
    frames(&mut b, 1);
    frames(&mut slow, 1);
    assert_eq!(b.enemy(enemy).high, -3.);
    assert!(slow.enemy(enemy).high > -1.);
}

/// 32ACBA8: only which line is spoken, and only by a character with a skill.
#[test]
fn a_skill_without_a_voice_line_of_its_own() {
    let list = node(
        "chyue_s_3_end_check",
        "SwitchSkillCharWordToPassiveType",
        "_targetType",
    );
    let (mut b, id, _) = w3_r3::deployed("char_491_humus", 1, 3);
    let id = (id, moving_enemy(&mut b));
    for (id, expected) in [(id.0, true), (id.1, false)] {
        let mut s = b.snapshot();
        s.buff = Some(attach(&mut b, id, id));
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), expected);
    }
}
