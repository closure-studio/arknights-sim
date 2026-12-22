//! Enemies whose `_combat` and `_attack` are different abilities, in runs with operators.
use crate::common::{DB, ID, LEVEL, MIRROR, PREFABS, Root, SLIME, export, replay};
use crate::unit_modes::{edited, exported, field, mode0, read, record, squad_cut};
use arknights_sim::stage::{
    GameData, GridPosition, Input, Member, Operation, PrefabData, Run, UnitRef,
};
use arknights_sim::trace::{Event, Record};
use serde_json::{Value, json};
use std::sync::Arc;

const SPOT: &str = "char_284_spot";
const RANG: &str = "char_503_rang";
const BUBBLE: &str = "char_381_bubble";
const NCBOW: &str = "enemy_1003_ncbow_2";
const DEMON: &str = "enemy_1010_demon";
const MOCOCK: &str = "enemy_1028_mocock";
const MELEE: &str = "Torappu.Battle.Abilities.MeleeAttack";
const RANGED: &str = "Torappu.Battle.Abilities.RangedAttack";
const NO_PRE: &str = "Torappu.Battle.Abilities.NoPreOneshotAnimation";

/// `(character, frame, (row, col), direction)`; the operators stay deployed.
type Deploy<'a> = (&'a str, u32, (i32, i32), u8);

fn input(squad: &[Deploy<'_>]) -> Input {
    let member = |(card, &(character, ..)): (u32, &Deploy<'_>)| Member {
        card,
        character: character.into(),
        phase: 0,
        level: 1,
        favor: 0,
        potential: 0,
        skill: -1,
        skill_level: 0,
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

/// main_04-02 with one enemy at F2 on route 0: from (1,0) right to (1,3), then up to (3,3).
fn stage(key: &str, edit: impl Fn(&mut Value, &mut Value)) -> (Root, GameData) {
    let mut cut = squad_cut();
    let mut level = read("data/levels/obt/main/level_main_04-02.json");
    level["options"] = cut[LEVEL]["options"].clone();
    level["enemyDbRefs"] =
        json!([{ "useDb": true, "id": key, "level": 0, "overwrittenData": null }]);
    let action = json!({
        "actionType": 0, "key": key, "routeIndex": 0, "preDelay": 0,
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

fn arena(key: &str, edit: impl Fn(&mut Value)) -> (Root, GameData) {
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

fn fight(data: &GameData, prefabs: &PrefabData, squad: &[Deploy<'_>], frames: u32) -> Vec<Record> {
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

/// Beside (1,1) to (1,3), in range of the enemy from its spawn.
const BAIT: Deploy<'static> = (RANG, 1, (2, 1), 2);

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
    // The second shot, from F76 on. Without a block the third comes at F149.
    let shot = [
        (76, "ATTACK"),
        (76, "cast"),
        (92, "event"),
        (93, "launch"),
        (96, "damage"),
        (106, "end"),
        (107, "MOVE"),
    ];
    let next_shot = [(149, "ATTACK"), (149, "cast")];
    let strikes = [
        (108, "COMBAT"),
        (108, "cast"),
        (123, "event"),
        (124, "damage"),
        (138, "end"),
        (181, "cast"),
    ];
    let expect = |squad: &[Deploy<'_>], end, rest: &[(u32, &'static str)]| {
        let records = fight(&data, &PREFABS, squad, end);
        let mut story = story(&records, uid(&records, NCBOW));
        story.retain(|&(frame, word)| frame >= 76 && word != "block");
        assert_eq!(story, [&shot, rest].concat());
        records
    };
    expect(&[BAIT], 149, &next_shot);
    // In the wind-up, after the launch and in the recovery.
    for (deployed, blocked) in [(78, 79), (93, 94), (98, 99)] {
        let records = expect(&[BAIT, (SPOT, deployed, (1, 1), 2)], 181, &strikes);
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
    let records = fight(&data, &prefabs, &[BAIT, (SPOT, 45, (1, 1), 2)], 89);
    let expected = [
        // The strike in ATTACK, with the event of `Combat`.
        (3, "ATTACK"),
        (3, "cast"),
        (18, "event"),
        (19, "damage"),
        (33, "end"),
        (34, "MOVE"),
        // The shot in COMBAT, with the event of `Attack`.
        (58, "block"),
        (59, "COMBAT"),
        (59, "cast"),
        (75, "event"),
        (76, "launch"),
        (77, "damage"),
        (89, "end"),
    ];
    assert_eq!(story(&records, uid(&records, NCBOW)), expected);
}

fn attack_time(seconds: f32) -> impl Fn(&mut Value) {
    move |enemy| enemy["attributes"]["baseAttackTime"]["m_value"] = json!(seconds)
}

#[test]
fn only_combat_casts_again_when_a_cast_ends_ready() {
    let (_root, data) = arena(NCBOW, attack_time(0.9));
    let squad = [(RANG, 40, (2, 1), 2), (SPOT, 70, (1, 1), 2)];
    let records = fight(&data, &PREFABS, &squad, 154);
    let mut story = story(&records, uid(&records, NCBOW));
    story.retain(|(_, word)| !matches!(*word, "event" | "launch" | "damage"));
    let expected = [
        (42, "ATTACK"),
        (42, "cast"),
        (69, "end"),
        (70, "MOVE"),
        (71, "ATTACK"),
        (71, "cast"),
        (71, "block"),
        (98, "end"),
        (99, "MOVE"),
        (100, "COMBAT"),
        (100, "cast"),
        // The finish callback casts before the finish is recorded.
        (127, "cast"),
        (127, "end"),
        (154, "cast"),
        (154, "end"),
    ];
    assert_eq!(story, expected);
}

/// The enemy record with a SkeletonDataAsset of enemy_1010_demon, which the export lacks.
fn with_demon_skeleton(record: &Value, clips: &Value) -> (Root, PrefabData) {
    let root = exported(&[DEMON], |kind, name| {
        ((kind, name) == ("enemy", DEMON)).then(|| record.clone())
    });
    let asset = -2186287270104982945i64;
    let mut entry = json!({
        "kind": "spine", "key": format!("CAB-4463197635215184957a37747f2d6d0f_{asset}")
    });
    let spine = json!({
        "skeletonDataAsset": { "name": format!("{DEMON}_SkeletonData"), "pathID": asset },
        "animations": clips
    });
    export::replace(&root, &mut entry, &spine.to_string());
    let path = root.0.join("manifest.json");
    let mut manifest = read(path.to_str().unwrap());
    let entries = manifest["prefabs"].as_array_mut().unwrap();
    entries.push(entry);
    entries.sort_by_key(|e| ["kind", "key"].map(|name| e[name].as_str().unwrap().to_owned()));
    export::save(&root, &manifest);
    let data = PrefabData::open(&root.0).unwrap();
    (root, data)
}

/// 1.5 s, constructed, and 1.1 s, which a native run reported. The bake record has their events
/// at 0.9 s and 0.5 s.
fn demon_clips() -> Value {
    json!([["Attack", "3fc00000", []], ["Attack_NoPre", "3f8ccccd", []]])
}

#[test]
fn a_no_pre_animation_plays_its_long_clip_only_on_entering_combat() {
    let (_export, prefabs) = with_demon_skeleton(&record("enemy", DEMON), &demon_clips());
    // `end` comes after the cast that the finish callback starts. The first event is 0.9 s into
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
        let records = fight(&data, &prefabs, &squad, frames[10]);
        let story = story(&records, uid(&records, DEMON));
        assert_eq!(story[..2], [(29, "block"), (29, "COMBAT")]);
        let expected: Vec<_> = frames.into_iter().zip(words).collect();
        assert_eq!(story[2..], expected);
    }
}

/// `record` with a NoPreOneshotAnimation next to its RangedAttack, over the clips it has.
fn shooting_no_pre() -> Value {
    let mut record = record("enemy", NCBOW);
    let mut objects = self::record("enemy", DEMON);
    let mut objects = objects.as_array_mut().unwrap().drain(..);
    let mut behaviour = objects.find(|o| o[1] == NO_PRE).unwrap();
    let list = record.as_array_mut().unwrap();
    let at = list.iter().position(|o| o[1] == RANGED).unwrap();
    *field(&mut list[at], "_animKey") = json!("");
    let owner = list[at][2][0].clone();
    *field(&mut behaviour, "m_GameObject") = owner.clone();
    *field(&mut behaviour, "_animWithPre") = json!("Attack");
    *field(&mut behaviour, "_animNoPre") = json!("Combat");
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
    let records = fight(&data, &prefabs, &[BAIT], 170);
    let story = story(&records, uid(&records, NCBOW));
    let frames = |word| -> Vec<_> {
        let found = story.iter().filter(|(_, w)| *w == word);
        found.map(|&(frame, _)| frame).collect()
    };
    // 16 frames to the event of `Attack`; `Combat`, the later clip, has it after 15.
    assert_eq!(frames("cast"), [3, 77, 151]);
    assert_eq!(frames("event"), [19, 93, 167]);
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
    // The target is within 0.05 of the enemy's column, so the cast does not turn it: at F3 on the
    // spawn tile, and later 0.02 behind an enemy that has turned round and passed it.
    let across = (1, 2);
    // `_defaultLOrR` 3 is left, and a route that starts upwards does not turn it before the
    // enemy moves; a move upwards then faces the turn right at (5,1).
    let up = (3, 1);
    for (start, points, deployed, from) in [
        (across, vec![(1, 3)], 1, 2.3709),
        (across, vec![(1, 1)], 1, 1.6291),
        (across, vec![(1, 3), (1, 1)], 140, 1.6146),
        (across, vec![(1, 1), (1, 3)], 140, 2.3854),
        // 0.13 behind it, the target does turn it.
        (across, vec![(1, 3), (1, 1)], 148, 2.2568),
        (up, vec![(5, 1), (5, 3)], 1, 0.6073),
        (up, vec![(5, 1), (5, 3)], 40, 1.4358),
    ] {
        let (_root, data) = routed(NCBOW, start, &points);
        let bait = (2, start.1);
        let squad = [(RANG, deployed, bait, 2)];
        let records = fight(&data, &PREFABS, &squad, deployed + 30);
        let x = launched_from(&records, uid(&records, NCBOW));
        assert_eq!(x, from, "{points:?} {deployed}");
    }
}

#[test]
fn a_shooter_walking_left_launches_from_its_left() {
    let mut squad = input(&[(RANG, 0, (5, 7), 0)]);
    squad.operations[0].stamp = 70.8f32.to_bits();
    let run = Run::load(&MIRROR, "main_01-09", &PREFABS, &squad).unwrap();
    let mut battle = arknights_sim::engine::BattleController::new(1);
    battle.record_trace();
    battle.start_game(Arc::new(run));
    replay::advance_to(&mut battle, 2170);
    // Uid 26, at x 7.0815, walks left; facing right it would launch from 7.4105.
    assert_eq!(launched_from(battle.trace().unwrap(), 26), 6.7523);
}

fn unsupported(data: &PrefabData, unit: UnitRef<'_>, mode: usize) -> Option<String> {
    let unit = MIRROR.assemble(data, unit).unwrap();
    unit.modes[mode].unsupported.as_ref().map(|e| e.to_string())
}

/// What a run with a squad says about the enemy, which the assembly must repeat.
fn rejection(data: &PrefabData, key: &str) -> Option<String> {
    let (_root, game) = arena(key, |_| {});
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
    // No ability plays `Die`.
    let mut r = bake.clone();
    r["events"]
        .as_array_mut()
        .unwrap()
        .push(json!(["Default", "Die", ["40000000"], []]));
    assert_eq!(error("bake", NCBOW, &r), None);
}

#[test]
fn an_undecoded_animation_is_rejected_by_field() {
    let edit = |class: &str, name: &str, value: Value| {
        let mut r = record("enemy", DEMON);
        let mut objects = r.as_array_mut().unwrap().iter_mut();
        *field(objects.find(|o| o[1] == class).unwrap(), name) = value;
        let (_export, data) = with_demon_skeleton(&r, &demon_clips());
        rejection(&data, DEMON)
    };
    let enemy = "Torappu.Battle.Enemy";
    let no_key = "_combat._animWithPre: require an animation key";
    let no_event = "Attack_Idle.events: require Default or both";
    let own_key = "_combat._animKey: require empty with NoPreOneshotAnimation";
    let up_key = "_combat._upAnimKey: require empty with NoPreOneshotAnimation";
    let cap = "_combat._maxAnimScale: require finite";
    for (class, name, value, reason) in [
        (NO_PRE, "_animWithPre", json!(""), no_key),
        (NO_PRE, "_animNoPre", json!("Attack_Idle"), no_event),
        (NO_PRE, "_maxAnimScale", json!("00000000"), cap),
        (MELEE, "_animKey", json!("Attack"), own_key),
        (MELEE, "_upAnimKey", json!("Attack"), up_key),
    ] {
        let error = edit(class, name, value).unwrap();
        assert!(error.contains(&format!("{DEMON}.{reason}")), "{error}");
    }
    for name in [
        "_dontSetEnemyFaceByCursorWhenBorn",
        "_useMoveDirAsFaceDir",
        "_isFixedRotation",
    ] {
        let error = edit(enemy, name, json!(1)).unwrap();
        assert!(
            error.contains(&format!("{DEMON}.{name}: require 0")),
            "{error}"
        );
    }
}

#[test]
fn a_mode_that_cannot_run_reports_why() {
    for (key, reason) in [
        (
            SPOT,
            "_modes[1]._attack Torappu.Battle.Abilities.RangedHeal: require MeleeAttack",
        ),
        (BUBBLE, "_attack._animKey: require an animation key"),
    ] {
        let squad = input(&[(key, 1, (1, 1), 2)]).squad;
        let error = unsupported(&PREFABS, UnitRef::Member(&squad[0]), 1).unwrap();
        assert!(error.contains(&format!("{key}.{reason}")), "{error}");
    }
}
