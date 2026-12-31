//! The shipped manager in main_01-01 with two operators on the map and two in the hand.
use super::*;
use crate::engine::{BlackboardValue as V, Spawn, SpawnResult};
use crate::parts::env::tests::{DATA, frames, managers, node, run};
use crate::stage::{Input, Member, Run, prefab::shipped::LEVEL_INPUTS};

const KEY: &str = "env_act44side_level_ctrl";
const HERE: Grid = Grid { row: 3, col: 5 };

/// The board of level_act44side_01 with half a second of rush time, unless `board` says something else.
fn battle(board: &[(&str, f32)]) -> (B, Id) {
    let member = |(card, name): (u32, &str)| Member {
        card,
        character: name.into(),
        phase: 0,
        level: 1,
        favor: 0,
        potential: 0,
        skill: 0,
        skill_level: 1,
        skin: None,
        module: None,
    };
    let squad = [
        (1, "char_284_spot"),
        (2, "char_240_wyvern"),
        (3, "char_201_moeshd"),
        (4, "char_208_melan"),
    ];
    let input = Input {
        squad: squad.map(member).into(),
        operations: vec![],
    };
    let mut values = vec![
        ("total_score", 200.),
        ("duration", 0.5),
        ("character_score", 10.),
        ("enemy_score", 10.),
        ("respawn_dec_racio", -0.9),
        ("sp", 3.),
        ("init_score", 150.),
        ("cost", -99.),
        ("total_score_add_each_time", 200.),
    ];
    values.extend(board);
    let values: Vec<_> = values.iter().map(|&(k, v)| (k, V::Number(v))).collect();
    let (env, effects) = managers(KEY, &values).unwrap();
    let mut level = Run::load(&DATA, "main_01-01", &LEVEL_INPUTS, &input).unwrap();
    level.initial = level.cap;
    level.templates.extend(effects.templates);
    let all = Arc::make_mut(&mut level.stage.effects);
    all.env.push(Arc::new(env));
    let def = LEVEL_INPUTS.tile(&crate::read::Log::default(), ROAD);
    let def = def.unwrap().unwrap().as_ref().unwrap();
    let grants = def.grants.as_ref().unwrap();
    let tile = level.stage.map.tile_mut(HERE);
    tile.key = ROAD.into();
    tile.class = def.class.clone();
    tile.terrain = Some(Arc::new(crate::stage::effects::Terrain {
        side: grants.side,
        options: grants.options.clone(),
        clear: grants.clear,
        enemy_switch: grants.enemy_switch,
        mode: grants.mode,
        groups: vec![vec![]; grants.groups.len()],
    }));
    let mut b = B::new(0);
    b.start_game(level.into());
    for uid in 1..=4 {
        let card = card(&b, uid);
        b.card_mut(card).state = CardState::Ready;
    }
    let id = place(&mut b, 1, HERE);
    (b, id)
}
fn card(b: &B, uid: u32) -> CardRef {
    b.find_card(PlayerSide::Default, uid).unwrap()
}
fn place(b: &mut B, uid: u32, at: Grid) -> Id {
    let how = Spawn {
        free: true,
        force: true,
        ..Default::default()
    };
    let SpawnResult::Succeeded(Some(id)) = b.spawn_card(card(b, uid), at, 1, how) else {
        panic!("card {uid} is not placed")
    };
    id
}
fn touch(b: &mut B, id: Id) -> bool {
    let list = node(
        "ymgpck_t[ally_aura]",
        "YmgpckTouchTargetGainScoreOrGrade",
        &[],
    );
    run(b, id, &list.unwrap(), &[]).0
}
fn rush(b: &mut B, id: Id) -> bool {
    let list = node("ymgpck_a[effect]", "Act44SideIsInRushTime", &[]).unwrap();
    run(b, id, &list, &[]).0
}
fn free(b: &B, uid: u32) -> (i32, i32, usize) {
    let own = b.card(card(b, uid));
    let grants = own.grants.iter().filter(|own| own.key == DECK_BUFF);
    (
        b.card_cost(card(b, uid)),
        own.condition.occupy,
        grants.count(),
    )
}

/// 288F7F4: Spot blocks two and has a score of 20.
#[test]
fn touches_fill_the_score_and_the_rush_time_ends_after_its_duration() {
    let (mut b, id) = battle(&[]);
    assert_eq!(b.block_cnt(id), 2);
    assert!(touch(&mut b, id) && !rush(&mut b, id));
    assert_eq!(state(&mut b, KEY).score, 170);
    state(&mut b, KEY).score = 190;
    assert!(touch(&mut b, id) && rush(&mut b, id));
    let own = state(&mut b, KEY);
    assert_eq!((own.score, own.total, own.multi), (10, 400, 2));
    let list = "Act44SideAssignRushTimeProgressToBlackboard";
    let left = node("pckstp_a[display_hp]", list, &[]).unwrap();
    let rate = |b: &mut B| {
        let (done, board) = run(b, id, &left, &[]);
        assert!(done);
        board.number("rushtime_progress").unwrap()
    };
    assert_eq!(rate(&mut b), 1.);
    frames(&mut b, 6);
    assert!((rate(&mut b) - 0.6).abs() < 1e-3);
    // A full score within the rush time begins its time again.
    state(&mut b, KEY).score = 390;
    let mut last = b.clone();
    assert!(touch(&mut b, id));
    assert_eq!((rate(&mut b), state(&mut b, KEY).total), (1., 600));
    frames(&mut last, 8);
    assert!(rush(&mut last, id));
    frames(&mut last, 2);
    assert!(!rush(&mut last, id));
    let own = state(&mut last, KEY);
    assert_eq!((own.score, own.total, own.multi), (0, 200, 1));
    b.remove_env(KEY);
    assert!(!touch(&mut b, id) && !rush(&mut b, id) && !run(&mut b, id, &left, &[]).0);
}

/// 288EF6C, 288F998 and 288F410.
#[test]
fn the_dearest_card_is_free_until_the_rush_time_ends_or_its_operator_goes() {
    let (mut b, id) = battle(&[]);
    let costs = [2, 3, 4].map(|uid| b.card_cost(card(&b, uid)));
    let dear = [2, 3, 4][(0..3).max_by_key(|&i| costs[i]).unwrap()];
    let price = b.card_cost(card(&b, dear));
    let mut waiting = b.clone();
    let hers = card(&waiting, dear);
    waiting.card_mut(hers).state = CardState::Respawning;
    state(&mut waiting, KEY).score = 190;
    assert!(touch(&mut waiting, id));
    assert_eq!(free(&waiting, dear), (price, 1, 0));

    state(&mut b, KEY).score = 190;
    assert!(touch(&mut b, id));
    assert_eq!(free(&b, dear), (0, 0, 1));
    let mut unused = b.clone();
    frames(&mut unused, 16);
    assert_eq!(free(&unused, dear), (price, 1, 0));

    let taken = |b: &B| b.game().unwrap().player(PlayerSide::Default).occupied;
    assert_eq!(taken(&b), 1);
    let hers = place(&mut b, dear, Grid { row: 3, col: 4 });
    assert_eq!(taken(&b), 1);
    // 288FCAC stores UNTIL_NEXT_SPAWN: the deployment takes the deck buff from the card (2796A7C).
    assert_eq!(free(&b, dear).2, 0);
    let period = b.card(card(&b, dear)).period;
    let mut gone = b.clone();
    frames(&mut b, 16);
    assert!(!b.alive(hers) && b.alive(id));
    // The template of the deck buff keeps the place from being given back.
    assert_eq!(taken(&b), 1);
    // 288FDC4 with -0.9: a tenth of the respawn time.
    gone.withdraw(hers, false, false, true);
    let own = gone.card(card(&gone, dear));
    let tenth = (own.period.as_float() / period.as_float() - 0.1).abs();
    assert!(tenth < 1e-3 && state(&mut gone, KEY).placed.is_empty());

    let list = node(
        "ymgscm_m1[stop_rushtime]",
        "Act44SideEndRushTimeByBoss",
        &[],
    )
    .unwrap();
    assert!(run(&mut unused, id, &list, &[]).0);
}

/// 28906D0 and 288E034: the time of a tile that an operator on it was touched, then its operator.
#[test]
fn a_bonus_tile_shows_the_touch_and_then_who_stands_on_it() {
    let (mut b, id) = battle(&[]);
    frames(&mut b, 1);
    assert_eq!(b.tile_mode(HERE), Some(1));
    assert!(touch(&mut b, id));
    frames(&mut b, 58);
    assert_eq!(b.tile_mode(HERE), Some(2));
    frames(&mut b, 3);
    assert_eq!(b.tile_mode(HERE), Some(1));
    let data = b.character(id).data;
    Arc::make_mut(&mut b.running_game().run).squad[data].profession = 256;
    frames(&mut b, 1);
    assert_eq!(b.tile_mode(HERE), Some(0));
}

/// 288E540: only the extra type has a time, after which the battle is won.
#[test]
fn the_extra_type_ends_with_its_time() {
    for (level, playing) in [(0., true), (1., false)] {
        let (mut b, _) = battle(&[("level", level), ("times", 1.)]);
        frames(&mut b, 40);
        assert_eq!(b.is_playing(), playing);
    }
}
