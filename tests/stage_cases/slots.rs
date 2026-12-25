//! Enemies whose `_combat` and `_attack` are different abilities, in runs with operators.
use crate::common::{DB, ID, LEVEL, MIRROR, PREFABS, Root, SLIME, replay};
use crate::stun::{BLOCKER, ENEMY, OPERATOR, Stun, find};
use crate::unit_modes::{YOKAI, edited, exported, field, mode0, read, record, squad_cut};
use arknights_sim::engine::{BattleController, GameResult, Phase};
use arknights_sim::stage::{
    GameData, GridPosition, Input, Member, Operation, PrefabData, Run, UnitRef,
};
use arknights_sim::trace::{Event, Record};
use serde_json::{Value, json};
use std::sync::Arc;

pub(super) const SPOT: &str = "char_284_spot";
pub(super) const RANG: &str = "char_503_rang";
const BUBBLE: &str = "char_381_bubble";
pub(super) const NCBOW: &str = "enemy_1003_ncbow_2";
pub(super) const DEMON: &str = "enemy_1010_demon";
const WIZARD: &str = "enemy_1011_wizard_2";
const MOCOCK: &str = "enemy_1028_mocock";
pub(super) const MELEE: &str = "Torappu.Battle.Abilities.MeleeAttack";
const RANGED: &str = "Torappu.Battle.Abilities.RangedAttack";
const DEMON_SKELETON: &str = "enemy_1010_demon_SkeletonData";
const ANIMATOR: &str = "Torappu.Battle.SingleSpineAnimator";
pub(super) const EMPTY: &str = "Torappu.Battle.Abilities.EmptyAnimatedAbility";
pub(super) const NO_PRE: &str = "Torappu.Battle.Abilities.NoPreOneshotAnimation";

/// `(character, frame, (row, col), direction)`; the operators stay deployed.
pub(super) type Deploy<'a> = (&'a str, u32, (i32, i32), u8);

pub(super) fn input(squad: &[Deploy<'_>]) -> Input {
    let member = |(card, &(character, ..)): (u32, &Deploy<'_>)| Member {
        card,
        character: character.into(),
        phase: 0,
        level: 1,
        favor: 0,
        potential: 0,
        skill: -1,
        skill_level: 0,
        module: None,
    };
    let deploy = |(card, &(_, frame, (row, col), direction)): (u32, &Deploy<'_>)| Operation {
        stamp: (frame as f32 / 30.).to_bits(),
        op: 0,
        card,
        tile: GridPosition { row, col },
        direction,
    };
    Input {
        squad: (1..).zip(squad).map(member).collect(),
        operations: (1..).zip(squad).map(deploy).collect(),
    }
}

/// main_04-02 with one enemy on route 0: from (1,0) right to (1,3), then up to (3,3). It comes at
/// F2, a shooter at F32: an operator of F1 is only then located, and can be shot.
pub(super) fn stage(key: &str, edit: impl Fn(&mut Value, &mut Value)) -> (Root, GameData) {
    let mut cut = squad_cut();
    let mut level = read("data/levels/obt/main/level_main_04-02.json");
    level["options"] = cut[LEVEL]["options"].clone();
    level["enemyDbRefs"] =
        json!([{ "useDb": true, "id": key, "level": 0, "overwrittenData": null }]);
    let action = json!({
        "actionType": 0, "key": key, "routeIndex": 0, "preDelay": i32::from(key == NCBOW),
        "count": 1, "interval": 1, "autoPreviewRoute": false
    });
    level["waves"] = json!([{
        "preDelay": 0, "postDelay": 0, "maxTimeWaitingForNextWave": -1,
        "fragments": [{ "preDelay": 0, "actions": [action] }]
    }]);
    let mut table = read(&format!("data/{DB}"));
    let rows = table["enemies"].as_array_mut().unwrap();
    rows.retain(|row| row["key"] == key);
    let enemy = &mut rows[0]["value"][0]["enemyData"];
    enemy["attributes"]["maxHp"]["m_value"] = json!(100_000);
    edit(&mut level, enemy);
    cut[LEVEL] = level;
    cut[DB] = table;
    let root = Root::write(&cut);
    let data = GameData::open(&root.0).unwrap();
    (root, data)
}

pub(super) fn arena(key: &str, edit: impl Fn(&mut Value)) -> (Root, GameData) {
    stage(key, |_, enemy| edit(enemy))
}

/// The enemy walks from `start` through `points`, each `(row, col)`.
fn routed(key: &str, start: (i32, i32), points: &[(i32, i32)]) -> (Root, GameData) {
    stage(key, |level, _| {
        let route = &mut level["routes"][0];
        let mut point = route["checkpoints"][0].clone();
        route["startPosition"] = json!({ "row": start.0, "col": start.1 });
        let points = points.iter().map(|&(row, col)| {
            point["position"] = json!({ "row": row, "col": col });
            point.clone()
        });
        route["checkpoints"] = points.collect();
    })
}

pub(super) fn fight(
    data: &GameData,
    prefabs: &PrefabData,
    squad: &[Deploy<'_>],
    frames: u32,
) -> Vec<Record> {
    let run = Run::load(data, ID, prefabs, &input(squad)).unwrap_or_else(|e| panic!("{e}"));
    let mut battle = replay::recorded(Arc::new(run), 0);
    replay::advance_to(&mut battle, frames);
    battle.trace().unwrap().to_vec()
}

fn uid(records: &[Record], key: &str) -> u32 {
    let mut spawns = records.iter().filter_map(|r| match &r.event {
        Event::Spawn {
            uid, prefab_key, ..
        } if prefab_key == key => Some(*uid),
        _ => None,
    });
    spawns.next().unwrap()
}

/// What `unit` does, one word and frame each.
fn story(records: &[Record], unit: u32) -> Vec<(u32, &'static str)> {
    let word = |r: &Record| {
        Some(match r.event {
            Event::Cast { uid, .. } if uid == unit => "cast",
            Event::AnimEvent { uid } if uid == unit => "event",
            Event::Launch { source, .. } if source == unit => "launch",
            Event::Damage { source, .. } if source == unit => "damage",
            Event::CastEnd { uid, reason: 0, .. } if uid == unit => "end",
            Event::CastEnd { uid, .. } if uid == unit => "cut",
            Event::Block { enemy, .. } if enemy == unit => "block",
            Event::EnemyState { uid, to, .. } if uid == unit => match to {
                1 => "MOVE",
                2 => "ATTACK",
                3 => "COMBAT",
                _ => "other",
            },
            _ => return None,
        })
    };
    let words = records.iter().filter_map(|r| Some((r.frame, word(r)?)));
    words.collect()
}

/// `(frame, phase, word)` of the casts and states of `unit` from tick `from` on. Phase 0 is outside a
/// tick, and "hit" is a launch or damage.
pub(super) fn timed(b: &BattleController, unit: u32, from: u32) -> Vec<(u32, usize, String)> {
    let word = |r: &Record| {
        Some(match r.event {
            Event::Cast { uid, .. } if uid == unit => "cast".into(),
            Event::AnimEvent { uid } if uid == unit => "event".into(),
            Event::Effect { uid, .. } if uid == unit => "effect".into(),
            Event::Launch { source, .. } | Event::Damage { source, .. } if source == unit => {
                "hit".into()
            }
            Event::CastEnd { uid, reason, .. } if uid == unit => format!("end {reason}"),
            Event::EnemyState { uid, from, to } if uid == unit => format!("{from}>{to}"),
            _ => return None,
        })
    };
    let phase = |p| Phase::ALL.iter().position(|&other| other == p).unwrap() + 1;
    let records = b.trace().unwrap().iter().filter(|r| r.frame >= from);
    records
        .filter_map(|r| Some((r.frame, r.phase.map_or(0, phase), word(r)?)))
        .collect()
}

#[track_caller]
pub(super) fn assert_timed(
    b: &BattleController,
    unit: u32,
    from: u32,
    expected: &[(u32, usize, &str)],
) {
    let actual = timed(b, unit, from);
    let actual: Vec<_> = actual
        .iter()
        .map(|(f, p, w)| (*f, *p, w.as_str()))
        .collect();
    assert_eq!(actual, expected);
}

/// Beside (1,1) to (1,3), in range of the enemy from its spawn and located by then.
pub(super) const BAIT: Deploy<'static> = (RANG, 1, (2, 1), 2);

#[test]
fn slots_of_one_ability_share_it_and_different_ones_keep_both() {
    let abilities = |key| {
        let modes = PREFABS.modes(key).unwrap();
        let slots = [&modes[0].combat, &modes[0].attack].into_iter().flatten();
        let mut ids: Vec<_> = slots.map(|a| a.path_id).collect();
        ids.dedup();
        ids.len()
    };
    assert_eq!([SLIME, MOCOCK, NCBOW].map(abilities), [1, 1, 2]);
}

#[test]
fn a_block_never_cancels_the_shot_and_the_strike_has_its_own_timer() {
    let (_root, data) = arena(NCBOW, |_| {});
    // The second shot, from F106 on. Without a block the third comes at F179.
    let shot = [
        (106, "ATTACK"),
        (106, "cast"),
        (122, "event"),
        (123, "launch"),
        (126, "damage"),
        (136, "end"),
        (137, "MOVE"),
    ];
    let next_shot = [(179, "ATTACK"), (179, "cast")];
    let strikes = [
        (138, "COMBAT"),
        (138, "cast"),
        (153, "event"),
        (154, "damage"),
        (168, "end"),
        (211, "cast"),
    ];
    let expect = |squad: &[Deploy<'_>], end, rest: &[(u32, &'static str)]| {
        let records = fight(&data, &PREFABS, squad, end);
        let mut story = story(&records, uid(&records, NCBOW));
        story.retain(|&(frame, word)| frame >= 106 && word != "block");
        assert_eq!(story, [&shot, rest].concat());
        records
    };
    expect(&[BAIT], 179, &next_shot);
    // In the wind-up, after the launch and in the recovery.
    for (deployed, blocked) in [(108, 109), (123, 124), (128, 129)] {
        let records = expect(&[BAIT, (SPOT, deployed, (1, 1), 2)], 211, &strikes);
        let mut blocks = records.iter();
        let block = blocks.find(|r| matches!(r.event, Event::Block { .. }));
        assert_eq!(block.unwrap().frame, blocked);
    }
}

#[test]
fn the_state_picks_the_slot_whatever_it_launches() {
    let mut record = record("enemy", NCBOW);
    let mode = mode0(&mut record);
    let [combat, attack] = ["_combat", "_attack"].map(|slot| field(mode, slot).clone());
    *field(mode, "_combat") = attack;
    *field(mode, "_attack") = combat;
    let (_export, prefabs) = edited(&[NCBOW], "enemy", NCBOW, &record);
    let (_root, data) = arena(NCBOW, |_| {});
    let records = fight(&data, &prefabs, &[BAIT, (SPOT, 75, (1, 1), 2)], 119);
    let expected = [
        // The strike in ATTACK, with the event of `Combat`.
        (33, "ATTACK"),
        (33, "cast"),
        (48, "event"),
        (49, "damage"),
        (63, "end"),
        (64, "MOVE"),
        // The shot in COMBAT, with the event of `Attack`.
        (88, "block"),
        (89, "COMBAT"),
        (89, "cast"),
        (105, "event"),
        (106, "launch"),
        (107, "damage"),
        (119, "end"),
    ];
    assert_eq!(story(&records, uid(&records, NCBOW)), expected);
}

pub(super) fn attack_time(seconds: f32) -> impl Fn(&mut Value) {
    move |enemy| enemy["attributes"]["baseAttackTime"]["m_value"] = json!(seconds)
}

#[test]
fn only_combat_casts_again_when_a_cast_ends_ready() {
    let (_root, data) = arena(NCBOW, attack_time(0.9));
    let squad = [(RANG, 39, (2, 1), 2), (SPOT, 100, (1, 1), 2)];
    let records = fight(&data, &PREFABS, &squad, 184);
    let mut story = story(&records, uid(&records, NCBOW));
    story.retain(|(_, word)| !matches!(*word, "event" | "launch" | "damage"));
    let expected = [
        (72, "ATTACK"),
        (72, "cast"),
        (99, "end"),
        (100, "MOVE"),
        (101, "ATTACK"),
        (101, "cast"),
        (101, "block"),
        (128, "end"),
        (129, "MOVE"),
        (130, "COMBAT"),
        (130, "cast"),
        // The finish callback casts before the finish is recorded.
        (157, "cast"),
        (157, "end"),
        (184, "cast"),
        (184, "end"),
    ];
    assert_eq!(story, expected);
}

#[test]
fn a_cooldown_counts_as_over_within_half_a_tick_less_the_tolerance() {
    // Raw values: half a tick is 71,582,720 and EN5 is 42,950, so LT (99E9828) wants less than
    // 71,539,770. A period of 27 ticks and `left` is as long as the cast that ends in F89; what is
    // left decides whether the next strike follows at once or waits for two more ticks.
    let casts = |left: i64| {
        let period = (27 * 143_165_440 + left) as f32 / (1i64 << 32) as f32;
        let (_root, data) = arena(NCBOW, attack_time(period));
        let records = fight(&data, &PREFABS, &[(SPOT, 60, (1, 1), 2)], 150);
        let story = story(&records, uid(&records, NCBOW)).into_iter();
        let casts = story.filter(|(_, word)| *word == "cast");
        casts.map(|(frame, _)| frame).collect::<Vec<_>>()
    };
    assert_eq!(casts(71_539_712), [62, 89, 116, 143]);
    assert_eq!(casts(71_539_968), [62, 91, 120, 149]);
}

#[test]
fn only_a_cast_as_long_as_its_period_ends_the_cooldown_within_half_a_tick() {
    // The strike of F62 ends in F89 with 0.28 ticks of its period left. The clip is 1 s long, so
    // `_maxAnimScale` is the longest cast in seconds: 1 leaves it as long as the period, the other
    // makes it 0.14 ticks shorter, which MathUtil.Equals tells apart (306E3B8).
    let seconds = |left: i64| (27 * 143_165_440 + left) as f32 / (1i64 << 32) as f32;
    let (_root, data) = arena(NCBOW, attack_time(seconds(40_000_000)));
    let casts = |cap: f32| {
        let mut r = record("enemy", NCBOW);
        let mut objects = r.as_array_mut().unwrap().iter_mut();
        let strike = objects.find(|o| o[1] == MELEE).unwrap();
        *field(strike, "_maxAnimScale") = json!(format!("{:08x}", cap.to_bits()));
        let (_export, prefabs) = edited(&[NCBOW], "enemy", NCBOW, &r);
        let records = fight(&data, &prefabs, &[(SPOT, 60, (1, 1), 2)], 120);
        let story = story(&records, uid(&records, NCBOW)).into_iter();
        let shown = story.filter(|(_, word)| ["cast", "end"].contains(word));
        shown.collect::<Vec<_>>()
    };
    // The finish callback casts before the finish is recorded.
    let at_once = [
        (62, "cast"),
        (89, "cast"),
        (89, "end"),
        (116, "cast"),
        (116, "end"),
    ];
    assert_eq!(casts(1.), at_once);
    let waits = [
        (62, "cast"),
        (89, "end"),
        (91, "cast"),
        (118, "end"),
        (120, "cast"),
    ];
    assert_eq!(casts(seconds(20_000_000)), waits);
}

/// Yokai on foot, with an attack that would show, striking every `seconds`.
fn walking_yokai(seconds: f32) -> (Root, GameData) {
    stage(YOKAI, move |level, enemy| {
        level["routes"][0]["motionMode"] = json!(0);
        enemy["motion"]["m_value"] = json!(0);
        enemy["attributes"]["atk"]["m_value"] = json!(1000);
        attack_time(seconds)(enemy);
    })
}

/// Advances to the first cast of the walking yokai, which [BLOCKER] holds, and gives its frame.
fn first_cast(data: &GameData, prefabs: &PrefabData, input: &Input) -> (BattleController, u32) {
    let run = Run::load(data, ID, prefabs, input).unwrap_or_else(|e| panic!("{e}"));
    let mut b = replay::recorded(Arc::new(run), 0);
    while timed(&b, ENEMY, 0).is_empty() {
        assert!(b.fixed_frame_cnt() < 300, "it is never blocked");
        b.on_tick(|_, _| {});
    }
    let cast = b.fixed_frame_cnt();
    assert_timed(&b, ENEMY, 0, &[(cast, 3, "1>3"), (cast, 3, "cast")]);
    (b, cast)
}

/// The cooldown before and after each cast end of the yokai.
fn cooldowns(b: &BattleController) -> Vec<(i64, i64)> {
    let ends = b.trace().unwrap().iter().filter_map(|r| match r.event {
        Event::CastEnd {
            uid: ENEMY,
            before,
            after,
            ..
        } => Some((before, after)),
        _ => None,
    });
    ends.collect()
}

const TICK: i64 = 143_165_440;

#[test]
fn a_blocked_enemy_casts_an_empty_ability_that_does_nothing_for_a_whole_period() {
    // The wait for OnAttack lasts the n ticks of the period and counts the phase 7 of a cast made in
    // phase 3; one made in phase 7 starts to wait in the next tick. The rest of the period is then
    // over, but waiting for it takes a tick.
    for (seconds, n) in [(2.3, 69), (1., 30)] {
        let (_root, data) = walking_yokai(seconds);
        let (mut b, c) = first_cast(&data, &PREFABS, &input(&[BLOCKER]));
        replay::advance_to(&mut b, c + 2 * n + 1);
        let expected = [
            (c, 3, "1>3"),
            (c, 3, "cast"),
            (c + n - 1, 7, "effect"),
            // The finish callback casts before the finish is recorded.
            (c + n, 7, "cast"),
            (c + n, 7, "end 0"),
            (c + 2 * n, 7, "effect"),
            (c + 2 * n + 1, 7, "cast"),
            (c + 2 * n + 1, 7, "end 0"),
        ];
        assert_timed(&b, ENEMY, 0, &expected);
        let touched = |r: &Record| {
            matches!(
                r.event,
                Event::Damage { uid: OPERATOR, .. } | Event::Launch { .. }
            )
        };
        assert!(!b.trace().unwrap().iter().any(touched));
    }
}

/// Withdraws the first operator of `input` at `frame`.
fn withdraw(input: &mut Input, frame: u32) {
    input.operations.push(Operation {
        stamp: (frame as f32 / 30.).to_bits(),
        op: 1,
        ..input.operations[0]
    });
}

#[test]
fn an_empty_cast_runs_on_without_a_block_but_not_without_its_target_or_into_a_stun() {
    let n = 69;
    let (_root, data) = walking_yokai(2.3);
    let (held, c) = first_cast(&data, &PREFABS, &input(&[BLOCKER]));
    let start = [(c, 3, "1>3"), (c, 3, "cast")];

    // A stunned operator lets go, but stays.
    let mut b = held.clone();
    replay::advance_to(&mut b, c + 10);
    b.stun(find(&b, OPERATOR));
    replay::advance_to(&mut b, c + n - 1);
    let freed = |r: &Record| matches!(r.event, Event::UnblockAll { uid: OPERATOR, .. });
    assert!(b.trace().unwrap().iter().any(freed));
    replay::advance_to(&mut b, c + n + 5);
    let rest = [
        (c + n - 1, 7, "effect"),
        (c + n, 7, "3>1"),
        (c + n, 7, "end 0"),
    ];
    assert_timed(&b, ENEMY, 0, &[&start[..], &rest].concat());

    // A withdrawn one is gone when the spell comes.
    let mut withdrawn = input(&[BLOCKER]);
    withdraw(&mut withdrawn, c + 10);
    let (mut b, _) = first_cast(&data, &PREFABS, &withdrawn);
    replay::advance_to(&mut b, c + n + 5);
    let rest = [(c + n - 1, 7, "3>1"), (c + n - 1, 7, "end 3")];
    assert_timed(&b, ENEMY, 0, &[&start[..], &rest].concat());
    assert!(matches!(cooldowns(&b)[..], [(before, 0)] if before > 0));

    // A stun keeps the cooldown, which runs on: ready after n ticks, it casts one later.
    let mut b = held;
    replay::advance_to(&mut b, c + 10);
    let id = find(&b, ENEMY);
    b.stun(id);
    replay::advance_to(&mut b, c + 20);
    b.end_stun(id);
    replay::advance_to(&mut b, c + n + 1);
    let rest = [
        (c + 11, 3, "end 1"),
        (c + 11, 3, "3>4"),
        (c + 21, 3, "4>1"),
        (c + 22, 3, "1>3"),
        (c + n + 1, 3, "cast"),
    ];
    assert_timed(&b, ENEMY, 0, &[&start[..], &rest].concat());
    let [(before, after)] = cooldowns(&b)[..] else {
        panic!("one cast ends");
    };
    let left = (before as f64 / TICK as f64).round();
    assert_eq!((left, after), (f64::from(n - 10), before));
}

#[test]
fn a_cast_keeps_its_target_when_another_operator_takes_the_block_over() {
    const TAKER: u32 = 3;
    let n = 69;
    let (_root, data) = walking_yokai(2.3);
    // The enemy that (1,2) holds touches (1,1) as well.
    let holder = (SPOT, 1, (1, 2), 1);
    let (_, c) = first_cast(&data, &PREFABS, &input(&[holder]));
    let squad = input(&[holder, (BUBBLE, c + 4, (1, 1), 1)]);
    let mut leaves = squad.clone();
    withdraw(&mut leaves, c + 10);

    // Stunned, the holder lets go but stays a target (2693824, 67112F0); withdrawn, it is none, and
    // the spell ends the cast. Either end picks again and reads the current blocker (2B9F6A4).
    let stays = [
        (c, 3, "cast", OPERATOR),
        (c + n - 1, 7, "effect", OPERATOR),
        (c + n, 7, "cast", TAKER),
        (c + n, 7, "end 0", 0),
        (c + 2 * n, 7, "effect", TAKER),
    ];
    let gone = [
        (c, 3, "cast", OPERATOR),
        (c + n - 1, 7, "cast", TAKER),
        (c + n - 1, 7, "end 3", 0),
        (c + 2 * n - 1, 7, "effect", TAKER),
    ];
    for (input, stunned, expected) in [(&squad, true, &stays[..]), (&leaves, false, &gone)] {
        let (mut b, _) = first_cast(&data, &PREFABS, input);
        replay::advance_to(&mut b, c + 10);
        if stunned {
            b.stun(find(&b, OPERATOR));
        }
        replay::advance_to(&mut b, c + n - 2);
        let taken = |r: &Record| matches!(r.event, Event::Block { uid: TAKER, .. });
        assert!(b.trace().unwrap().iter().any(taken));
        replay::advance_to(&mut b, expected.last().unwrap().0);
        let records = b.trace().unwrap().iter();
        let targets = records.filter_map(|r| match r.event {
            Event::Cast { uid, target, .. } | Event::Effect { uid, target } if uid == ENEMY => {
                Some(target)
            }
            Event::CastEnd { uid: ENEMY, .. } => Some(0),
            _ => None,
        });
        let mut casts = timed(&b, ENEMY, 0);
        casts.retain(|(_, _, word)| !word.contains('>'));
        let actual: Vec<_> = casts
            .iter()
            .zip(targets)
            .map(|((f, p, w), target)| (*f, *p, w.as_str(), target))
            .collect();
        assert_eq!(
            actual, expected,
            "a spell takes the target of its cast, not the current blocker"
        );
    }
}

/// The yokai with `edit` applied to its empty ability.
fn edited_empty(edit: impl Fn(&mut Value)) -> (Root, PrefabData) {
    let mut r = record("enemy", YOKAI);
    let mut objects = r.as_array_mut().unwrap().iter_mut();
    edit(objects.find(|o| o[1] == EMPTY).unwrap());
    edited(&[YOKAI], "enemy", YOKAI, &r)
}

#[test]
fn an_empty_ability_with_an_animation_key_follows_its_clip() {
    // The clip lasts 1 s and has its event at 0.267 s. Scaled up to the cap of 1.1 the ninth step
    // passes the event, and the first is made in the cast frame.
    let (_export, prefabs) = edited_empty(|ability| {
        *field(ability, "_animKey") = json!("Attack");
        *field(ability, "_maxAnimScale") = json!(format!("{:08x}", 1.1f32.to_bits()));
    });
    let (_root, data) = walking_yokai(2.3);
    let (mut b, c) = first_cast(&data, &prefabs, &input(&[BLOCKER]));
    replay::advance_to(&mut b, c + 70);
    let expected = [
        (c, 3, "1>3"),
        (c, 3, "cast"),
        (c + 8, 9, "event"),
        (c + 9, 7, "effect"),
        (c + 33, 7, "end 0"),
        (c + 70, 3, "cast"),
    ];
    assert_timed(&b, ENEMY, 0, &expected);
}

#[test]
fn an_empty_ability_without_a_key_needs_no_animation_but_a_silent_idle() {
    let animated = |edit: &dyn Fn(&mut Vec<Value>)| {
        let mut r = record("enemy", YOKAI);
        let mut objects = r.as_array_mut().unwrap().iter_mut();
        let animator = objects.find(|o| o[1] == ANIMATOR).unwrap();
        edit(field(animator, "_animations").as_array_mut().unwrap());
        edited(&[YOKAI], "enemy", YOKAI, &r)
    };
    let (_root, data) = walking_yokai(2.3);
    let (_export, prefabs) = animated(&|rows| rows.clear());
    assert_eq!(rejection(&prefabs, YOKAI), None);
    first_cast(&data, &prefabs, &input(&[BLOCKER]));
    // It runs in COMBAT and would end the wait.
    let (_export, prefabs) = animated(&|rows| {
        let idle = rows.iter_mut().find(|row| row[0] == "Idle").unwrap();
        idle[1] = json!("Attack");
    });
    let error = rejection(&prefabs, YOKAI).unwrap();
    let expected = format!("{YOKAI}.Idle: require no events");
    assert!(error.contains(&expected), "{error}");
}

#[test]
fn an_empty_ability_is_rejected_by_field_unless_it_works_like_an_attack() {
    let error = |name: &str, value: Value| {
        let (_export, prefabs) = edited_empty(|ability| *field(ability, name) = value.clone());
        rejection(&prefabs, YOKAI)
    };
    assert_eq!(error("_selectTargetSource", json!(2)), None);
    for (name, value, rule) in [
        ("_selectTargetSource", json!(3), "require 1 or 2"),
        ("_timeMode", json!(2), "require 0"),
        ("_waitForAttackEvent", json!(0), "require 1"),
        ("_faceToTarget", json!(0), "require 1"),
        ("_resetCdStrategy", json!(0), "require 1"),
        ("_selectTargetTiming", json!(1), "require 0"),
        ("_interuptIfTargetDead", json!(1), "require 0"),
        ("_allowNoTarget", json!(1), "require 0"),
        ("_alwaysIncludeTarget", json!(0), "require 1"),
        ("_escapeTime", json!("3f800000"), "require zero"),
        ("_preDelay", json!("3f800000"), "require zero"),
        ("_cooldown", json!("3f800000"), "require zero"),
        (
            "_selector",
            json!([0, 8646020601647070049i64]),
            "require null",
        ),
        ("_activeBuffs", json!([1]), "require empty buff list"),
        ("_upAnimKey", json!("Attack"), "require no other animation"),
    ] {
        let error = error(name, value).unwrap_or_else(|| panic!("{name} is not checked"));
        let expected = format!("{YOKAI}._modes[0]._combat.{name}: {rule}");
        let late = format!("{YOKAI}._combat.{name}: {rule}");
        assert!(
            error.contains(&expected) || error.contains(&late),
            "{error}"
        );
    }
    // An attack still needs its key.
    for (class, slot) in [(MELEE, "_combat"), (RANGED, "_attack")] {
        let mut r = record("enemy", NCBOW);
        let mut objects = r.as_array_mut().unwrap().iter_mut();
        *field(objects.find(|o| o[1] == class).unwrap(), "_animKey") = json!("");
        let (_export, prefabs) = edited(&[NCBOW], "enemy", NCBOW, &r);
        let error = rejection(&prefabs, NCBOW).unwrap();
        let expected = format!("{NCBOW}.{slot}._animKey: require an animation key");
        assert!(error.contains(&expected), "{error}");
    }
}

#[test]
fn a_no_pre_animation_plays_its_long_clip_only_on_entering_combat() {
    // `end` comes after the cast that the finish callback starts. The end animation starts in between. The first event is 0.9 s into
    // `Attack`, the later ones 0.5 s into `Attack_NoPre`; at 1 s both clips play faster. Without
    // an `_animKey` a cast lasts the whole period.
    let slow = [29, 56, 57, 89, 89, 104, 105, 149, 149, 164, 165];
    let fast = [29, 47, 48, 59, 59, 72, 73, 89, 89, 102, 103];
    let words = [
        "cast", "event", "damage", "cast", "end", "event", "damage", "cast", "end", "event",
        "damage",
    ];
    for (time, frames) in [(2.0, slow), (1.0, fast)] {
        let (_root, data) = arena(DEMON, attack_time(time));
        let squad = [(SPOT, 1, (1, 1), 2)];
        let records = fight(&data, &PREFABS, &squad, frames[10]);
        let story = story(&records, uid(&records, DEMON));
        assert_eq!(story[..2], [(29, "block"), (29, "COMBAT")]);
        let expected: Vec<_> = frames.into_iter().zip(words).collect();
        assert_eq!(story[2..], expected);
    }
}

/// The shooter with a NoPreOneshotAnimation next to its RangedAttack, over the clips it has.
fn shooting_no_pre() -> Value {
    no_pre(record("enemy", NCBOW), RANGED, ["Attack", "Combat", ""])
}

/// `record` with a NoPreOneshotAnimation next to its only ability of `class`. It plays the first two
/// `keys`, and the last one after them.
pub(super) fn no_pre(mut record: Value, class: &str, keys: [&str; 3]) -> Value {
    let mut objects = self::record("enemy", DEMON);
    let mut objects = objects.as_array_mut().unwrap().drain(..);
    let mut behaviour = objects.find(|o| o[1] == NO_PRE).unwrap();
    let list = record.as_array_mut().unwrap();
    let at = list.iter().position(|o| o[1] == class).unwrap();
    *field(&mut list[at], "_animKey") = json!("");
    let owner = list[at][2][0].clone();
    *field(&mut behaviour, "m_GameObject") = owner.clone();
    for (name, key) in ["_animWithPre", "_animNoPre", "_endAnim"]
        .into_iter()
        .zip(keys)
    {
        *field(&mut behaviour, name) = json!(key);
    }
    let link = json!([behaviour[0]]);
    let object = list.iter_mut().find(|o| o[0] == owner[1]).unwrap();
    let links = object[2][0].as_array_mut().unwrap();
    links.push(json!([[0, link[0]]]));
    list.insert(at + 1, behaviour);
    record
}

#[test]
fn every_cast_from_move_is_a_first_one() {
    let (_export, prefabs) = edited(&[NCBOW], "enemy", NCBOW, &shooting_no_pre());
    let (_root, data) = arena(NCBOW, |_| {});
    let records = fight(&data, &prefabs, &[BAIT], 200);
    let story = story(&records, uid(&records, NCBOW));
    let frames = |word| -> Vec<_> {
        let found = story.iter().filter(|(_, w)| *w == word);
        found.map(|&(frame, _)| frame).collect()
    };
    // 16 frames to the event of `Attack`; `Combat`, the later clip, has it after 15.
    assert_eq!(frames("cast"), [33, 107, 181]);
    assert_eq!(frames("event"), [49, 123, 197]);
}

/// Where the first projectile of `unit` is after its first step.
fn launched_from(records: &[Record], unit: u32) -> f32 {
    let mut events = records.iter().map(|r| &r.event);
    let shot = events.find_map(|e| match e {
        Event::Launch { uid, source, .. } if *source == unit => Some(*uid),
        _ => None,
    });
    let start = events.find_map(|e| match e {
        Event::Fly { uid, position, .. } if Some(*uid) == shot => Some(position.0),
        _ => None,
    });
    f32::from_bits(start.unwrap())
}

#[test]
fn an_enemy_faces_its_route_until_a_cast_turns_it() {
    // The target is within 0.05 of the enemy's column, so the cast does not turn it: at F33 on the
    // spawn tile, and later 0.02 behind an enemy that has turned round and passed it.
    let across = (1, 2);
    // `_defaultLOrR` 3 is left, and a route that starts upwards does not turn it before the
    // enemy moves; a move upwards then faces the turn right at (5,1).
    let up = (3, 1);
    for (start, points, deployed, from) in [
        (across, vec![(1, 3)], 1, 2.3709),
        (across, vec![(1, 1)], 1, 1.6291),
        (across, vec![(1, 3), (1, 1)], 139, 1.6146),
        (across, vec![(1, 1), (1, 3)], 139, 2.3854),
        // 0.13 behind it, the target does turn it.
        (across, vec![(1, 3), (1, 1)], 147, 2.2568),
        (up, vec![(5, 1), (5, 3)], 1, 0.6073),
        (up, vec![(5, 1), (5, 3)], 39, 1.4358),
    ] {
        let (_root, data) = routed(NCBOW, start, &points);
        let bait = (2, start.1);
        let squad = [(RANG, deployed, bait, 2)];
        let records = fight(&data, &PREFABS, &squad, deployed + 61);
        let x = launched_from(&records, uid(&records, NCBOW));
        assert_eq!(x, from, "{points:?} {deployed}");
    }
}

#[test]
fn a_shooter_walking_left_launches_from_its_left() {
    let mut squad = input(&[(RANG, 0, (5, 7), 0)]);
    squad.operations[0].stamp = (2093f32 / 30.).to_bits();
    let run = Run::load(&MIRROR, "main_01-09", &PREFABS, &squad).unwrap();
    let mut battle = arknights_sim::engine::BattleController::new(1);
    battle.record_trace();
    battle.start_game(Arc::new(run));
    replay::advance_to(&mut battle, 2170);
    // Uid 26, at x 7.0815, walks left; facing right it would launch from 7.4105.
    assert_eq!(launched_from(battle.trace().unwrap(), 26), 6.7523);
}

fn operator(records: &[Record]) -> u32 {
    let mut deploys = records.iter().filter_map(|r| match r.event {
        Event::Deploy { uid, .. } => Some(uid),
        _ => None,
    });
    deploys.next().unwrap()
}

#[test]
fn an_operator_deployed_down_shoots_from_the_side_the_routes_start_on() {
    // Every route of main_00-04 starts in column 0. At its first cast, F452, the Ranger is within
    // 0.2 of the target's column, so the cast does not turn it.
    let mut squad = input(&[(RANG, 0, (5, 4), 2)]);
    squad.operations[0].stamp = 14f32.to_bits();
    let run = Run::load(&MIRROR, "main_00-04", &PREFABS, &squad).unwrap();
    let mut battle = arknights_sim::engine::BattleController::new(1);
    battle.record_trace();
    battle.start_game(Arc::new(run));
    replay::advance_to(&mut battle, 480);
    let records = battle.trace().unwrap();
    let ranger = operator(records);
    // Facing right it would launch from 4.2795 and hit at F474.
    assert_eq!(launched_from(records, ranger), 3.8518);
    let hit = |r: &&Record| matches!(r.event, Event::Damage { source, .. } if source == ranger);
    assert_eq!(records.iter().find(hit).unwrap().frame, 475);
}

#[test]
fn only_routes_that_agree_turn_an_operator_deployed_up_or_down() {
    // The one enemy starts in the operator's column, on a route that therefore does not count.
    // Its first target is too near that column to turn it.
    let shot = |prefabs: &PrefabData, starts: [i32; 2], direction| {
        let row = if direction == 0 { 3 } else { 1 };
        let (_root, data) = stage(SLIME, |level, enemy| {
            enemy["attributes"]["moveSpeed"] = json!({ "m_defined": true, "m_value": 0.1 });
            for (i, route) in level["routes"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .enumerate()
            {
                // A route that no enemy takes counts, a placeholder (2) does not.
                let (mode, col) = match i {
                    0 => (0, 1),
                    1 => (2, 9 - starts[0]),
                    _ => (1, starts[i % 2]),
                };
                route["startPosition"] = json!({ "row": row, "col": col });
                route["motionMode"] = json!(mode);
            }
            level["routes"][0]["checkpoints"] = json!([]);
        });
        let records = fight(&data, prefabs, &[(RANG, 1, (2, 1), direction)], 90);
        launched_from(&records, operator(&records))
    };
    let skin = "char_503_rang_defaultskin";
    let mut record = record("skin", skin);
    let mut objects = record.as_array_mut().unwrap().iter_mut();
    let switcher = objects.find(|o| o[1] == "Torappu.Battle.FaceSwitcher");
    *field(switcher.unwrap(), "_defaultLOrR") = json!(1);
    let (_root, right) = edited(&[SLIME], "skin", skin, &record);
    // Without an answer the graphic stays as the skin's `_defaultLOrR` leaves it: 3 is left, as in
    // the export, and 1 right.
    let left = &*PREFABS;
    for (prefabs, starts, direction, x) in [
        (&right, [0, 0], 2, 0.8099),
        (&right, [0, 0], 0, 0.8163),
        (left, [9, 9], 2, 1.2202),
        (left, [9, 9], 0, 1.2167),
        (left, [0, 9], 2, 0.8099),
        (&right, [0, 9], 2, 1.2202),
        (left, [1, 1], 2, 0.8099),
        (&right, [1, 1], 2, 1.2202),
        (left, [0, 0], 1, 1.2202),
        (left, [9, 9], 3, 0.8099),
    ] {
        assert_eq!(
            shot(prefabs, starts, direction),
            x,
            "{starts:?} {direction}"
        );
    }
}

#[test]
fn a_face_that_cannot_be_turned_is_rejected_by_name() {
    let skin = format!("{SPOT}_defaultskin");
    let squad = input(&[(SPOT, 1, (1, 1), 2)]).squad;
    let operator = UnitRef::Member(&squad[0]);
    let shooter = UnitRef::Enemy {
        key: NCBOW,
        level: 0,
    };
    let switcher = 4121916909512948262_i64;
    for (unit, class, id, at, value, error) in [
        (
            operator,
            "Torappu.Battle.FaceSwitcher",
            None,
            "_switchTime",
            json!("00000000"),
            "_switchTime: require a positive time",
        ),
        (
            operator,
            "Transform",
            Some(switcher),
            "m_LocalRotation",
            json!(["00000000", "00000000", "3dcccccd", "3f800000"]),
            "FaceSwitcher.m_LocalRotation: require no rotation, or the known roll about z",
        ),
        (
            shooter,
            ANIMATOR,
            None,
            "_neverImmediatelyFaceSwitcher",
            json!(1),
            "_neverImmediatelyFaceSwitcher: require 0",
        ),
    ] {
        let (kind, key) = if matches!(unit, UnitRef::Member(_)) {
            ("skin", &*skin)
        } else {
            ("enemy", NCBOW)
        };
        let mut record = record(kind, key);
        let mut objects = record.as_array_mut().unwrap().iter_mut();
        let object = objects.find(|o| o[1] == class && id.is_none_or(|id| o[0] == id));
        *field(object.unwrap(), at) = value;
        let (_root, data) = edited(&[NCBOW], kind, key, &record);
        let found = unsupported(&data, unit, 0).unwrap();
        assert!(found.contains(error), "{found}");
    }
}

/// The demon with one 15 s clip whose event is at 9 s, and `cap` as the behaviour's cap.
fn slow_demon(cap: f32) -> (Root, PrefabData) {
    let root = exported(&[DEMON], |kind, name| {
        let mut record = record(kind, name);
        match (kind, name) {
            ("enemy", DEMON) => {
                let mut objects = record.as_array_mut().unwrap().iter_mut();
                let behaviour = objects.find(|o| o[1] == NO_PRE).unwrap();
                *field(behaviour, "_maxAnimScale") = json!(format!("{:08x}", cap.to_bits()));
                // At speed 100 it would replace `Attack_NoPre` before its event.
                *field(behaviour, "_endAnim") = json!("");
            }
            ("bake", DEMON) => record["events"][0][2] = json!(["41100000"]),
            ("spine", _) if record["skeletonDataAsset"]["name"] == DEMON_SKELETON => {
                record["animations"][0][1] = json!("41700000");
            }
            _ => return None,
        }
        Some(record)
    });
    let data = PrefabData::open(&root.0).unwrap();
    (root, data)
}

#[test]
fn a_no_pre_animation_has_its_own_cap_no_floor_and_the_clamped_speed() {
    // The first cast is at F29; `frames` steps of the animation pass 9 s.
    for (cap, period, frames) in [
        // Speed 15, where the ability's floor would give 10.
        (1., 1., 19),
        // The behaviour's cap gives speed 20; the ability's cap is 1.
        (0.05, 2., 14),
        // 1 / 0.005 is clamped to 100.
        (0.005, 2., 3),
    ] {
        let (_export, prefabs) = slow_demon(cap);
        let (_root, data) = arena(DEMON, attack_time(period));
        let squad = [(SPOT, 1, (1, 1), 2)];
        let records = fight(&data, &prefabs, &squad, 60);
        let story = story(&records, uid(&records, DEMON));
        let event = story.iter().find(|(_, word)| *word == "event").unwrap();
        // The cast frame already plays the first step.
        assert_eq!(event.0, 29 + frames - 1, "{cap} {period}");
    }
}

#[test]
fn a_shot_leaves_the_muzzle_of_its_clip_at_the_time_it_has_played() {
    let combat = {
        let mut r = record("enemy", NCBOW);
        let mut objects = r.as_array_mut().unwrap().iter_mut();
        *field(objects.find(|o| o[1] == RANGED).unwrap(), "_animKey") = json!("Combat");
        edited(&[NCBOW], "enemy", NCBOW, &r)
    };
    for (prefabs, period, x) in [
        // `Attack` sample 17.
        (&*PREFABS, 2.4, 0.69),
        // Speed 2, sample 18.
        (&*PREFABS, 0.5, 0.6929),
        // Speed 1.25, a quarter past sample 16.
        (&*PREFABS, 0.8, 0.6929),
        // `Combat` sample 16.
        (&combat.1, 2.4, 0.1337),
    ] {
        let (_root, data) = arena(NCBOW, attack_time(period));
        let records = fight(&data, prefabs, &[BAIT], 70);
        let from = launched_from(&records, uid(&records, NCBOW));
        assert_eq!(from, x, "{period}");
    }
}

fn unsupported(data: &PrefabData, unit: UnitRef<'_>, mode: usize) -> Option<String> {
    let unit = MIRROR.assemble(data, unit).unwrap();
    unit.modes[mode].unsupported.as_ref().map(|e| e.to_string())
}

/// Why a run with a squad rejects the enemy; here the assembly gives the same reason.
fn rejection(data: &PrefabData, key: &str) -> Option<String> {
    let (_root, game) = arena(key, |enemy| enemy["motion"]["m_value"] = json!(0));
    let run = Run::load(&game, ID, data, &input(&[(SPOT, 1, (1, 1), 2)]));
    let error = run.err().map(|e| e.to_string());
    assert_eq!(
        unsupported(data, UnitRef::Enemy { key, level: 0 }, 0),
        error
    );
    error
}

#[test]
fn a_missing_clip_or_event_names_the_key_that_an_ability_plays() {
    let bake = record("bake", NCBOW);
    let spine = "CAB-4cdaf31e669f8d5caa552cc11103c0ac_-8266391204662417824";
    let skeleton = record("spine", spine);
    let row = |rows: &Value, at: usize, name: &str| {
        let mut rows = rows.as_array().unwrap().iter();
        rows.position(|r| r[at] == name).unwrap()
    };
    let event = row(&bake["events"], 1, "Combat");
    let clip = row(&skeleton["animations"], 0, "Combat");
    let error = |kind, key, record: &Value| {
        let (_export, data) = edited(&[NCBOW], kind, key, record);
        rejection(&data, NCBOW)
    };
    let rejected = |kind, key, record: &Value, reason: &str| {
        let error = error(kind, key, record).unwrap();
        assert!(error.contains(&format!("{NCBOW}.{reason}")), "{error}");
    };

    let mut r = bake.clone();
    r["events"].as_array_mut().unwrap().remove(event);
    rejected("bake", NCBOW, &r, "Combat.events: require Default or both");
    let mut r = bake.clone();
    r["events"][event][2] = json!(["40000000"]);
    rejected(
        "bake",
        NCBOW,
        &r,
        "Combat.events: require OnAttack within the clip",
    );
    let mut r = skeleton.clone();
    r["animations"].as_array_mut().unwrap().remove(clip);
    rejected("spine", spine, &r, "Combat.duration: require this clip");
    // The unit plays `Die` when it dies, and never `Default`.
    let with_event = |clip: &str| {
        let mut r = bake.clone();
        let events = r["events"].as_array_mut().unwrap();
        events.push(json!(["Default", clip, ["40000000"], []]));
        r
    };
    rejected(
        "bake",
        NCBOW,
        &with_event("Die"),
        &format!("Die: {EVENTLESS}"),
    );
    assert_eq!(error("bake", NCBOW, &with_event("Default")), None);
}

#[test]
fn an_end_animation_needs_a_clip_and_an_ability_that_does_not_launch() {
    let root = exported(&[DEMON], |kind, name| {
        let mut record = record(kind, name);
        if kind != "spine" || record["skeletonDataAsset"]["name"] != DEMON_SKELETON {
            return None;
        }
        let clips = record["animations"].as_array_mut().unwrap();
        clips.retain(|clip| clip[0] != "Attack_Idle");
        Some(record)
    });
    let error = rejection(&PrefabData::open(&root.0).unwrap(), DEMON).unwrap();
    assert!(
        error.contains(&format!("{DEMON}._combat._endAnim: ")),
        "{error}"
    );

    let mut shooter = shooting_no_pre();
    let mut objects = shooter.as_array_mut().unwrap().iter_mut();
    *field(objects.find(|o| o[1] == NO_PRE).unwrap(), "_endAnim") = json!("Idle");
    let (_export, data) = edited(&[NCBOW], "enemy", NCBOW, &shooter);
    let error = rejection(&data, NCBOW).unwrap();
    assert!(
        error.contains(&format!("{NCBOW}._attack._endAnim: ")),
        "{error}"
    );
}

#[test]
fn an_end_animation_starts_after_the_event_or_the_attack_time_is_rejected() {
    let at = |base: f32| {
        arena(DEMON, move |enemy| {
            attack_time(base)(enemy);
            for (name, value) in [("baseAttackTime", base), ("attackSpeed", 600.)] {
                enemy["attributes"][name] = json!({ "m_defined": true, "m_value": value });
            }
        })
    };
    let squad = [(SPOT, 1, (1, 1), 2)];
    // Three frames: the second animation step passes both events.
    let (_root, data) = at(0.6);
    let records = fight(&data, &PREFABS, &squad, 32);
    let mut story = story(&records, uid(&records, DEMON));
    story.retain(|(_, word)| matches!(*word, "event" | "damage" | "end"));
    assert_eq!(story, [(30, "event"), (31, "damage"), (32, "end")]);
    // Two frames: the only step before the end animation is too short.
    let (_root, data) = at(0.4);
    let error = Run::load(&data, ID, &PREFABS, &input(&squad))
        .err()
        .unwrap();
    let expected = format!("{DEMON}._combat._endAnim: require OnAttack before");
    assert!(error.to_string().contains(&expected), "{error}");
}

#[test]
fn a_hit_point_and_a_positive_step_interval_are_required() {
    // Column 2 is the mount point type: 1 for the hit point, 2 for the muzzle.
    for (kind, reason) in [(1, "mountPoints: "), (2, "Attack.mountPoints: ")] {
        let mut r = record("bake", NCBOW);
        let mut tracks = r["mountPoints"].as_array_mut().unwrap().iter_mut();
        let track = tracks.find(|m| m[1] == "Attack" && m[2] == kind).unwrap();
        track[3] = json!(0);
        let (_export, data) = edited(&[NCBOW], "bake", NCBOW, &r);
        let error = rejection(&data, NCBOW).unwrap();
        assert!(error.contains(&format!("{NCBOW}.{reason}")), "{error}");
    }
    let mut r = record("bake", NCBOW);
    let tracks = r["mountPoints"].as_array_mut().unwrap();
    tracks.retain(|m| m[2] != 1);
    let (_export, data) = edited(&[NCBOW], "bake", NCBOW, &r);
    let error = rejection(&data, NCBOW).unwrap();
    let expected = format!("{NCBOW}.mountPoints: require one constant hit mount point");
    assert!(error.contains(&expected), "{error}");
}

#[test]
fn a_malformed_animation_row_matters_only_if_the_unit_plays_it() {
    let error = |key: &str, column: usize, value: Value| {
        let mut r = record("enemy", NCBOW);
        let mut objects = r.as_array_mut().unwrap().iter_mut();
        let animator = objects.find(|o| o[1] == ANIMATOR).unwrap();
        let rows = field(animator, "_animations").as_array_mut().unwrap();
        let mut other = rows[0].clone();
        other[0] = json!("Other");
        rows.push(other);
        rows.iter_mut().find(|row| row[0] == key).unwrap()[column] = value;
        let (_export, data) = edited(&[NCBOW], "enemy", NCBOW, &r);
        rejection(&data, NCBOW)
    };
    // `[animKey, animName, loop, speed, ...]`
    for (column, value) in [(1, json!(0)), (2, json!("bad")), (3, json!("bad"))] {
        assert_eq!(error("Other", column, value.clone()), None);
        let reason = error("Die", column, value.clone()).unwrap();
        assert!(
            reason.contains(&format!("{NCBOW}.Die: {EVENTLESS}")),
            "{reason}"
        );
        let reason = error("Combat", column, value).unwrap();
        let expected = format!("{NCBOW}.Combat: require animName, loop and speed");
        assert!(reason.contains(&expected), "{reason}");
    }
}

#[test]
fn a_looping_animation_row_needs_a_readable_speed_too() {
    // `[animKey, animName, loop, speed, ...]`; Idle loops in the export.
    let error = |key: &str, speed: Value| {
        let mut r = record("enemy", NCBOW);
        let mut objects = r.as_array_mut().unwrap().iter_mut();
        let animator = objects.find(|o| o[1] == ANIMATOR).unwrap();
        let mut rows = field(animator, "_animations")
            .as_array_mut()
            .unwrap()
            .iter_mut();
        let row = rows.find(|row| row[0] == key).unwrap();
        (row[2], row[3]) = (json!(1), speed);
        let (_export, data) = edited(&[NCBOW], "enemy", NCBOW, &r);
        rejection(&data, NCBOW)
    };
    assert_eq!(error("Idle", json!("3f800000")), None);
    let plain = "require one _animations row without loop at speed 1";
    let readable = "require animName, loop and speed as in the schema";
    for (key, speed, rule) in [
        ("Idle", "bad", EVENTLESS),
        ("Combat", "bad", readable),
        ("Combat", "3f800000", plain),
    ] {
        let error = error(key, json!(speed)).unwrap();
        assert!(error.contains(&format!("{NCBOW}.{key}: {rule}")), "{error}");
    }
}

#[test]
fn a_muzzle_or_event_of_another_face_does_not_count() {
    for (rows, reason) in [
        ("mountPoints", "Attack.mountPoints: require a muzzle"),
        ("events", "Attack.events: require Default or both"),
    ] {
        for face in ["Front", "Down"] {
            let mut r = record("bake", NCBOW);
            for row in r[rows].as_array_mut().unwrap() {
                // Column 2 is the mount point type, 2 for the muzzle.
                if row[1] == "Attack" && (rows == "events" || row[2] == 2) {
                    row[0] = json!(face);
                }
            }
            let (_export, data) = edited(&[NCBOW], "bake", NCBOW, &r);
            let error = rejection(&data, NCBOW).unwrap();
            assert!(error.contains(&format!("{NCBOW}.{reason}")), "{error}");
        }
    }
}

#[test]
fn an_undecoded_animation_is_rejected_by_field() {
    let edit = |class: &str, name: &str, value: Value| {
        let mut r = record("enemy", DEMON);
        let mut objects = r.as_array_mut().unwrap().iter_mut();
        *field(objects.find(|o| o[1] == class).unwrap(), name) = value;
        let (_export, data) = edited(&[DEMON], "enemy", DEMON, &r);
        rejection(&data, DEMON)
    };
    let enemy = "Torappu.Battle.Enemy";
    let no_key = "_combat._animWithPre: require an animation key";
    let no_event = "Attack_Idle.events: require Default or both";
    let own_key = "_combat._animKey: require empty with NoPreOneshotAnimation";
    let up_key = "_combat._upAnimKey: require empty with NoPreOneshotAnimation";
    let cap = "_combat._maxAnimScale: require finite";
    let end = "_combat._endAnim: require empty or one _animations row whose clip has no events";
    for (class, name, value, reason) in [
        (NO_PRE, "_animWithPre", json!(""), no_key),
        (NO_PRE, "_animNoPre", json!("Attack_Idle"), no_event),
        (NO_PRE, "_maxAnimScale", json!("00000000"), cap),
        // The end animation would fire a second OnAttack in the same cast.
        (NO_PRE, "_endAnim", json!("Attack_NoPre"), end),
        (NO_PRE, "_endAnim", json!("Attack_End"), end),
        (MELEE, "_animKey", json!("Attack"), own_key),
        (MELEE, "_upAnimKey", json!("Attack"), up_key),
    ] {
        let error = edit(class, name, value).unwrap();
        assert!(error.contains(&format!("{DEMON}.{reason}")), "{error}");
    }
    for name in ["_dontSetEnemyFaceByCursorWhenBorn", "_useMoveDirAsFaceDir"] {
        let error = edit(enemy, name, json!(1)).unwrap();
        assert!(
            error.contains(&format!("{DEMON}.{name}: require 0")),
            "{error}"
        );
    }
}

#[test]
fn a_kind_of_damage_that_no_formula_covers_is_refused_by_name() {
    // DamageType: 1 PHYSICAL, 2 MAGICAL, 3 PURE, 4 HEAL, 5 ELEMENT. ElementType: 0 NONE.
    for (key, class, slot, own) in [
        (NCBOW, MELEE, "_combat", 1),
        (NCBOW, RANGED, "_attack", 1),
        (WIZARD, RANGED, "_combat", 2),
    ] {
        let edit = |name, value: i32| {
            let mut r = record("enemy", key);
            let mut objects = r.as_array_mut().unwrap().iter_mut();
            *field(objects.find(|o| o[1] == class).unwrap(), name) = json!(value);
            let (_export, data) = edited(&[key], "enemy", key, &r);
            rejection(&data, key)
        };
        assert_eq!(edit("_damageType", own), None);
        for (name, value, rule) in [
            ("_damageType", 3, own),
            ("_damageType", 5, own),
            ("_elementDamageType", 1, 0),
        ] {
            let error = edit(name, value).unwrap();
            let rule = format!("{key}._modes[0].{slot}.{name}: require {rule}");
            assert!(error.contains(&rule), "{error}");
        }
    }
}

const EVENTLESS: &str = "require one _animations row whose clip has no events";

#[test]
fn a_clip_that_replaces_an_attack_must_not_have_events() {
    let edit = |kind: &str, name: &str, enemy: &str, change: &dyn Fn(&mut Vec<Value>)| {
        let mut r = record(kind, name);
        let mut objects = r.as_array_mut().unwrap().iter_mut();
        let animators = [ANIMATOR, "Torappu.Battle.CharacterAnimator"].map(Value::from);
        let animator = objects.find(|o| animators.contains(&o[1])).unwrap();
        change(field(animator, "_animations").as_array_mut().unwrap());
        edited(&[enemy], kind, name, &r)
    };
    let play = |key: &'static str, clip: &'static str| {
        move |rows: &mut Vec<Value>| {
            let mut row = rows[0].clone();
            rows.retain(|row| row[0] != key);
            (row[0], row[1]) = (json!(key), json!(clip));
            rows.push(row);
        }
    };
    let drop = |key: &'static str| move |rows: &mut Vec<Value>| rows.retain(|row| row[0] != key);
    // An enemy plays Stun if it has the key, and Idle instead of a missing Move.
    for key in ["Idle", "Move", "Stun", "Die"] {
        let (_export, data) = edit("enemy", NCBOW, NCBOW, &play(key, "Combat"));
        let error = rejection(&data, NCBOW).unwrap();
        assert!(
            error.contains(&format!("{NCBOW}.{key}: {EVENTLESS}")),
            "{error}"
        );
        let (_export, data) = edit("enemy", NCBOW, NCBOW, &play(key, "Idle"));
        assert_eq!(rejection(&data, NCBOW), None);
        let (_export, data) = edit("enemy", NCBOW, NCBOW, &drop(key));
        assert_eq!(
            rejection(&data, NCBOW).is_some(),
            matches!(key, "Idle" | "Die")
        );
    }
    // Yokai never attacks, so nothing listens.
    let (_export, data) = edit("enemy", YOKAI, YOKAI, &play("Move", "Attack"));
    let yokai = UnitRef::Enemy {
        key: YOKAI,
        level: 0,
    };
    assert_eq!(unsupported(&data, yokai, 0), None);
    // An operator never moves.
    let squad = input(&[(SPOT, 1, (1, 1), 2)]).squad;
    let skin = format!("{SPOT}_defaultskin");
    for (key, rejected) in [("Stun", true), ("Move", false)] {
        let (_export, data) = edit("skin", &skin, NCBOW, &play(key, "Attack"));
        let error = unsupported(&data, UnitRef::Member(&squad[0]), 0);
        let (_root, game) = arena(NCBOW, |_| {});
        let run = Run::load(&game, ID, &data, &input(&[(SPOT, 1, (1, 1), 2)]));
        assert_eq!(run.err().map(|e| e.to_string()), error);
        let expected = format!("{SPOT}.{key}: {EVENTLESS}");
        assert_eq!(error.is_some_and(|e| e.contains(&expected)), rejected);
    }
    // Without a clip of its birth it would be there at once (2B5E1E8).
    for (change, refused) in [
        (&drop("Born") as &dyn Fn(&mut Vec<Value>), true),
        (&play("Born", "Idle"), true),
        (&play("Born", "Start"), true),
        (&|_| {}, false),
    ] {
        let (_export, data) = edit("skin", &skin, NCBOW, change);
        let (_root, game) = arena(NCBOW, |_| {});
        let run = Run::load(&game, ID, &data, &input(&[(SPOT, 1, (1, 1), 2)]));
        let error = run.err().map(|e| e.to_string());
        let rule = "require one Born row that plays Start without loop at speed 1";
        assert_eq!(error.is_some_and(|e| e.contains(rule)), refused);
    }

    // Nor may the clip that the end of a cast plays.
    for (class, slot) in [(MELEE, "_combat"), (RANGED, "_attack")] {
        let error = |name: &str, value: Value| {
            let mut r = record("enemy", NCBOW);
            let mut objects = r.as_array_mut().unwrap().iter_mut();
            *field(objects.find(|o| o[1] == class).unwrap(), name) = value;
            let (_export, data) = edited(&[NCBOW], "enemy", NCBOW, &r);
            rejection(&data, NCBOW)
        };
        let end = "require empty or one _animations row whose clip has no events";
        let other = "require no other end animation than _endAnimKey";
        for (name, value, rule) in [
            ("_endAnimKey", json!("MissingEnd"), end),
            ("_endAnimKey", json!("Combat"), end),
            ("_downEndAnimKey", json!("Idle"), other),
            ("_upEndAnimKey", json!("Idle"), other),
            ("_onlyPlayEndAnimWhenIsLastAbility", json!(1), "require 0"),
        ] {
            let error = error(name, value).unwrap();
            assert!(
                error.contains(&format!("{NCBOW}.{slot}.{name}: {rule}")),
                "{error}"
            );
        }
        assert_eq!(error("_endAnimKey", json!("")), None);
    }
}

/// TryApplyCustomMixAnimSettings 26BB868: a third animation comes between the one that runs and the next
/// (26BB964-BA48), or the next does not come at all (26BB994-BB08).
#[test]
fn a_mixed_pair_of_animations_is_refused_only_if_the_unit_plays_both() {
    let refused = |data: &PrefabData, error: Option<String>, key: &str| {
        let expected = format!("{key}._mixSettings: require none between two");
        let error = error.inspect(|e| assert!(e.contains(&expected), "{e}"));
        error.is_some() && data.modes(key).is_ok()
    };
    for (pair, expected) in [
        (json!(["Attack", "Move_Loop", "Default", "", "", 0]), true),
        (json!(["Move_Loop", "Combat", "Default", "", "", 0]), true),
        // The names count, not the keys.
        (json!(["Attack", "Move", "Default", "", "", 0]), false),
        // No state and no ability plays it.
        (json!(["Skill", "Move_Loop", "Default", "", "", 0]), false),
        (json!(["Attack", "Skill", "Default", "", "", 0]), false),
        // `acceptAllSource`.
        (json!(["Skill", "Move_Loop", "Default", "", "", 1]), true),
        (json!(["Attack", "Skill", "Default", "", "", 1]), false),
        (json!(["", "", "", "Attack", "Move_Loop", 0]), true),
        (json!(["", "", "", "Skill", "Move_Loop", 0]), false),
        (json!(["", "", "", "Skill", "Move_Loop", 1]), true),
    ] {
        let mut r = record("enemy", NCBOW);
        let mut objects = r.as_array_mut().unwrap().iter_mut();
        let animator = objects.find(|o| o[1] == ANIMATOR).unwrap();
        *field(animator, "_mixSettings") = json!([pair]);
        let (_export, data) = edited(&[NCBOW], "enemy", NCBOW, &r);
        assert_eq!(
            refused(&data, rejection(&data, NCBOW), NCBOW),
            expected,
            "{pair}"
        );
    }
    // Only the second mode plays Skill, right after what the first has played.
    let skin = format!("{SPOT}_defaultskin");
    let squad = input(&[(SPOT, 1, (1, 1), 2)]).squad;
    for (source, expected) in [("Attack", [false, true]), ("Other", [false, false])] {
        let mut r = record("skin", &skin);
        let mut objects = r.as_array_mut().unwrap().iter_mut();
        let class = "Torappu.Battle.CharacterAnimator";
        let animator = objects.find(|o| o[1] == class).unwrap();
        *field(animator, "_mixSettings") = json!([[source, "Skill", "Default", "", "", 0]]);
        let (_export, data) = edited(&[NCBOW], "skin", &skin, &r);
        let why = |mode| unsupported(&data, UnitRef::Member(&squad[0]), mode);
        let found = [0, 1].map(|mode| refused(&data, why(mode), SPOT));
        assert_eq!(found, expected, "{source}");
    }
}

#[test]
fn a_mode_that_cannot_run_reports_why() {
    let why = |key| {
        let squad = input(&[(key, 1, (1, 1), 2)]).squad;
        unsupported(&PREFABS, UnitRef::Member(&squad[0]), 1)
    };
    let error = why(BUBBLE).unwrap();
    let reason = format!("{BUBBLE}._attack._animKey: require an animation key");
    assert!(error.contains(&reason), "{error}");
    assert_eq!(why(SPOT), None);
}

/// The casts of each `key` by spawn: frame, state and whether the cast launches.
fn casts(records: &[Record], key: &str) -> Vec<Vec<(u32, &'static str, bool)>> {
    let spawns = records.iter().filter_map(|r| match &r.event {
        Event::Spawn {
            uid, prefab_key, ..
        } if prefab_key == key => Some(*uid),
        _ => None,
    });
    let of = |unit| {
        let mut casts = Vec::new();
        let mut state = "";
        for (frame, word) in story(records, unit) {
            match word {
                "MOVE" | "ATTACK" | "COMBAT" => state = word,
                "cast" => casts.push((frame, state, false)),
                "launch" => casts.last_mut().unwrap().2 = true,
                _ => (),
            }
        }
        casts
    };
    spawns.map(of).collect()
}

#[test]
fn main_04_02_runs_with_a_squad_until_it_is_lost() {
    let squad = [
        (BUBBLE, 300, (4, 8), 2),
        ("char_501_durin", 900, (5, 8), 2),
        (RANG, 2514, (2, 8), 0),
        (SPOT, 2700, (1, 7), 0),
    ];
    let mut input = input(&squad);
    // The highest levels below their first talent.
    for (member, (level, skill, skill_level)) in
        (input.squad.iter_mut()).zip([(45, 0, 4), (29, -1, 0), (29, -1, 0), (40, -1, 0)])
    {
        member.level = level;
        member.favor = 200;
        member.skill = skill;
        member.skill_level = skill_level;
    }
    let run = Run::load(&MIRROR, "main_04-02", &PREFABS, &input).unwrap();
    let mut battle = replay::recorded(Arc::new(run), 0);
    replay::advance_to(&mut battle, 3021);
    let records = battle.trace().unwrap();
    assert!(records.iter().any(|r| r.frame == 3021
        && matches!(
            r.event,
            Event::FinishGame {
                result: GameResult::Lose,
                ..
            }
        )));

    let ncbow = casts(records, NCBOW);
    let shots =
        |frames: &[u32]| -> Vec<_> { frames.iter().map(|&f| (f, "ATTACK", true)).collect() };
    let strikes =
        |frames: &[u32]| -> Vec<_> { frames.iter().map(|&f| (f, "COMBAT", false)).collect() };
    let first = [
        shots(&[2547, 2620]),
        strikes(&[2702, 2775, 2848, 2921, 2994]),
    ];
    let second = [shots(&[2753, 2826, 2899]), strikes(&[2938, 3011])];
    assert_eq!(ncbow, [first.concat(), second.concat()]);
    // Its `_attack` is empty.
    assert_eq!(casts(records, DEMON), [strikes(&[2212]), vec![]]);
    // One ability in both slots launches in both states.
    let wizard = casts(records, WIZARD);
    let states = |casts: &[(u32, &'static str, bool)]| -> Vec<_> {
        assert!(casts.iter().all(|cast| cast.2));
        casts.iter().map(|cast| (cast.0, cast.1)).collect()
    };
    let expected = [
        (1441, "ATTACK"),
        (1562, "ATTACK"),
        (1683, "ATTACK"),
        (1804, "COMBAT"),
        (1925, "COMBAT"),
        (2046, "COMBAT"),
        (2167, "COMBAT"),
        (2288, "ATTACK"),
    ];
    assert_eq!(states(&wizard[0]), expected);
    assert_eq!(states(&wizard[1]), [(2419, "ATTACK"), (2546, "ATTACK")]);
}
