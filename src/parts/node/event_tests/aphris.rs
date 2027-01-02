//! The path of char_4229_aphris, which turns at each of her tokens: her attack, her aura and what her third skill
//! asks of it.
use super::*;
use crate::engine::UnitEvent;
use crate::engine::{Arg, Attribute, BattleEvent, PlayerSide, Reason, Spawn, SpawnResult};
use crate::stage::{GameData, GridPosition, Input, Member, Run};

const APHRIS: u32 = 0x8000_0003;
const TEXAS: u32 = 0x8000_0004;
const NBLADE: u32 = 0x8000_0005;
pub(super) const TOKEN: u32 = 0x4000_0003;
/// She looks to the left along the road of main_01-01, and her token upwards along the other one.
const HOME: GridPosition = GridPosition { row: 3, col: 6 };
const TURN: GridPosition = GridPosition { row: 3, col: 4 };
/// The first tile after the token, and the one that would follow it without a turn.
const UP: GridPosition = GridPosition { row: 4, col: 4 };
const ON: GridPosition = GridPosition { row: 3, col: 3 };

fn put(b: &mut Battle, card: u32, at: GridPosition, direction: u8) -> InstanceId {
    let how = Spawn {
        free: true,
        force: true,
        ..Default::default()
    };
    let card = b.find_card(PlayerSide::Default, card).unwrap();
    let SpawnResult::Succeeded(Some(id)) = b.spawn_card(card, at, direction, how) else {
        panic!("nobody came to {at:?}");
    };
    frames(b, 45);
    id
}
fn frames(b: &mut Battle, count: u32) {
    for _ in 0..count {
        b.on_tick(|_, _| {});
    }
}
pub(super) fn game() -> (Battle, InstanceId) {
    static DATA: LazyLock<GameData> = LazyLock::new(|| GameData::open(Path::new("data/gamedata")).unwrap());
    let member = |(card, key, phase): (u32, &str, usize)| Member {
        card,
        character: key.into(),
        phase,
        level: 1,
        favor: 0,
        potential: 0,
        skill: if phase == 2 { 0 } else { -1 },
        skill_level: if phase == 2 { 7 } else { 0 },
        skin: None,
        module: None,
    };
    let squad = [
        (APHRIS, "char_4229_aphris", 2),
        (TEXAS, "char_102_texas", 2),
        (NBLADE, "char_502_nblade", 0),
    ];
    let input = Input {
        squad: squad.map(member).into(),
        ..Input::default()
    };
    let run = Run::load(&DATA, "main_01-01", &LEVEL_INPUTS, &input).unwrap();
    let mut b = Battle::new(0);
    b.record_trace();
    b.start_game(run.into());
    let id = put(&mut b, APHRIS, HOME, 3);
    (b, id)
}
/// An enemy that stands there and survives.
fn target(b: &mut Battle, at: GridPosition, but: Option<InstanceId>) -> InstanceId {
    let id = loop {
        let fits = |id: &InstanceId| Some(*id) != but && b.moves_by_itself(*id);
        let found = b.enemies().map(|(id, _)| id).find(fits);
        if let Some(id) = found {
            break id;
        }
        assert!(b.fixed_frame_cnt() < 3000);
        frames(b, 1);
    };
    for (attribute, value) in [
        (Attribute::MaxHp, 1_000_000),
        (Attribute::MoveSpeed, 0),
        (Attribute::Res, 0),
    ] {
        b.overwrite_raw(id, attribute, Fp::from(value), true);
    }
    b.unit_mut(id).hp = Fp::from(1_000_000);
    b.set_position(id, at.center());
    frames(b, 2);
    assert_eq!(b.root_tile(id), Some(at));
    id
}
/// The frames in which each of them is hit, over the next attacks.
fn hits(b: &mut Battle, who: [InstanceId; 2], count: u32) -> [Vec<u32>; 2] {
    let mut all = [vec![], vec![]];
    let mut hp = who.map(|id| b.unit(id).hp);
    for _ in 0..count {
        frames(b, 1);
        for i in 0..2 {
            let now = b.unit(who[i]).hp;
            if now != hp[i] {
                all[i].push(b.fixed_frame_cnt());
            }
            hp[i] = now;
        }
    }
    all
}

/// 30B8B30, 30B8ED4, 30B9040, 30B9638: `_hitInterval` is 0.05 s, which two fixed steps of 1/30 s cover.
#[test]
fn aphris_hits_those_behind_a_turn_one_segment_later() {
    let (mut b, _) = game();
    put(&mut b, TOKEN, TURN, 0);
    let near = target(&mut b, GridPosition { row: 3, col: 5 }, None);
    let far = target(&mut b, UP, Some(near));
    let [first, second] = hits(&mut b, [near, far], 150);
    assert!(first.len() >= 2, "{first:?} {second:?}");
    let later: Vec<_> = first.iter().map(|at| at + 2).collect();
    assert_eq!(second, later);

    // Without a turn both are of the same group.
    let (mut b, _) = game();
    let near = target(&mut b, GridPosition { row: 3, col: 5 }, None);
    let far = target(&mut b, ON, Some(near));
    let [first, second] = hits(&mut b, [near, far], 150);
    assert!(first.len() >= 2);
    assert_eq!(second, first);
}

/// 325CB88 for the enemy on whom her third skill puts its buff.
#[test]
fn aphris_the_place_on_her_path_says_how_often_it_grew() {
    let list = {
        let mut raw = row("aphris_sk3", "AssignAphrisRangeInfoToBB");
        raw["_gridIndexBbKey"] = json!("index");
        raw["_dirChangeTimesBbKey"] = json!("turns");
        checked_node(raw, "_aphrisRangeSource")
    };
    let shipped = node("aphris_sk3", "AssignAphrisRangeInfoToBB", "_target");
    let (mut b, id) = game();
    put(&mut b, TOKEN, TURN, 0);
    let on = put(&mut b, TEXAS, UP, 0);
    let told = |b: &mut Battle, list: &ActionList, owner| {
        let board = b.boards.insert(Blackboard::default());
        let mut s = b.snapshot();
        s.buff = Some(attach(b, owner, id));
        let done = b.run_actions(list, Some(&board), BUFF, &mut s);
        let own = b.board(Some(&board));
        (
            done,
            ["index", "turns", "extendTimes"].map(|key| own.int(key)),
        )
    };
    // (3, 6), (3, 5), then the token, then she.
    let place = [Some(3), Some(1), Some(1)];
    assert_eq!(told(&mut b, &list, on), (true, place));
    assert_eq!(told(&mut b, &shipped, on), (true, [None, None, Some(1)]));
    assert_eq!(told(&mut b, &list, id), (true, [Some(0); 3]));
    // 325CD88: beside the path.
    let off = put(&mut b, NBLADE, ON, 0);
    assert_eq!(told(&mut b, &list, off), (true, [None; 3]));
    // 2A97C10: the cell under an enemy, not the tile that it came onto last. One that has just died has no such tile.
    let enemy = target(&mut b, ON, None);
    assert_eq!(told(&mut b, &list, enemy), (true, [None; 3]));
    b.set_position(enemy, UP.center());
    assert_eq!(b.root_tile(enemy), Some(ON));
    assert_eq!(told(&mut b, &list, enemy), (true, place));
}

/// 3074ADC, 30752A4, 3076680, 307689C, 3077E20 and 3075640: her second talent, for all on her path.
#[test]
fn aphris_her_aura_follows_her_path() {
    let given = |b: &Battle, id| {
        let count = b.enabled_buffs(id, "aphris[t2]", By::Anyone).count();
        (count, b.unit(id).get(Attribute::ResPenetrateFixed))
    };
    // 10 at potential 0.
    let (none, some) = ((0, Fp::from(0)), (1, Fp::from(10)));
    let (mut b, id) = game();
    let token = put(&mut b, TOKEN, TURN, 0);
    let on = put(&mut b, TEXAS, UP, 0);
    let off = put(&mut b, NBLADE, ON, 0);
    assert_eq!((given(&b, on), given(&b, off)), (some, none));
    // Another layer of the map is out of reach (3076738), and 3077F68 asks everybody again.
    let mut apart = b.clone();
    apart.unit_mut(id).map_layer = PlayerSide::SideB;
    apart.emit(UnitEvent::MapLayerChanged, id, Arg::Nothing);
    assert_eq!(given(&apart, on), none);
    // Without the token the path goes straight on.
    b.finish_me(token, Reason::Withdraw);
    b.emit(BattleEvent::RangeChanged, id, Arg::Nothing);
    assert_eq!((given(&b, on), given(&b, off)), (none, some));
    b.finish_me(id, Reason::Withdraw);
    frames(&mut b, 30);
    assert_eq!(given(&b, off), none);
}
