//! The lifetime of a projectile, and the attack and the source of its hit, in battles on copies of
//! the records.
use crate::common::{CHARS, DB, ID, MIRROR, PREFABS, Root, SABER, SKILLS, SLIME, replay, shipped};
use crate::skills::component;
use crate::slots::{Deploy, RANG, arena, fight, input};
use crate::talents::{act, begin, duel, node, passive};
use crate::unit_modes::{edited, field, read, record};
use arknights_sim::engine::{Attribute, AttributeModifier, Buff, Fp, Operation as Op, PlayerSide};
use arknights_sim::stage::{GameData, Operation, PrefabData, Run};
use arknights_sim::trace::{Event, Record};
use serde_json::{Value, json};

const ARROW: &str = "projectile_arrow";
const PROJECTILE: &str = "Torappu.Battle.SimpleProjectile";
const RANGED: &str = "Torappu.Battle.Abilities.RangedAttack";
const MOVEMENT: &str = "Torappu.Battle.Projectiles.ParacurveMovement";
/// FIXED_DELTA_TIME_FP. An f32 holds the first multiples of it exactly.
const TICK: i64 = 143_165_440;
// Two previews per member (279B320/B92C), one enemy template (2A2DCA0).
const METEOR: u32 = 2 * SQUAD.len() as u32 + 4;
/// The arrow of the Ranger flies from F49 to F54, in 5 steps, and that of Meteor from F51 to F58.
const SQUAD: [Deploy<'static>; 2] = [(RANG, 1, (2, 1), 2), ("char_126_shotst", 2, (2, 2), 2)];
const LAUNCH: u32 = 51;
const STEPS: u32 = 7;

fn battle(prefabs: &PrefabData, hp: i32) -> Vec<Record> {
    let (_root, data) = arena(SLIME, |enemy| {
        enemy["attributes"]["maxHp"]["m_value"] = json!(hp);
    });
    fight(&data, prefabs, &SQUAD, 70)
}

/// The battle with arrows that live for `steps` steps.
fn limited(steps: u32, hp: i32) -> Vec<Record> {
    let seconds = (i64::from(steps) * TICK) as f32 / (1i64 << 32) as f32;
    let mut arrow = record("projectile", ARROW);
    let projectile = component(&mut arrow, PROJECTILE);
    *field(projectile, "_lifeTime") = json!(format!("{:08x}", seconds.to_bits()));
    let (_root, prefabs) = edited(&[SLIME], "projectile", ARROW, &arrow);
    battle(&prefabs, hp)
}

/// The arrow of Meteor, and its rows and the hits in the frame in which it ends.
fn end(records: &[Record]) -> (u32, Vec<Event>) {
    let launch = |r: &Record| match r.event {
        Event::Launch { uid, source, .. } if source == METEOR => Some((r.frame, uid)),
        _ => None,
    };
    let (frame, shot) = records.iter().find_map(launch).unwrap();
    assert_eq!(frame, LAUNCH);
    let ends = |r: &&Record| matches!(r.event, Event::ProjStop { uid, .. } if uid == shot);
    let last = records.iter().find(ends).unwrap().frame;
    let own = |e: &Event| match *e {
        Event::ProjReached { uid }
        | Event::ProjStop { uid, .. }
        | Event::ProjRecycle { uid }
        | Event::Impact { uid, .. } => uid == shot,
        Event::Hp { .. } | Event::Modify { target_type: 0, .. } => true,
        _ => false,
    };
    let rows = records.iter().filter(|r| r.frame == last);
    let rows = rows.map(|r| r.event.clone()).filter(own);
    (shot, rows.collect())
}

fn stop(uid: u32, reached: u8, steps: u32) -> Event {
    let time = i64::from(steps) * TICK;
    Event::ProjStop { uid, reached, time }
}

#[test]
fn a_projectile_whose_time_is_over_hits_from_where_it_is() {
    const HP: i32 = 100_000;
    let whole = battle(&PREFABS, HP);
    let (uid, arrival) = end(&whole);
    let [reached, written, hit, stopped, recycle, impact] = &arrival[..] else {
        panic!("{arrival:?}");
    };
    assert!(matches!(
        hit,
        Event::Modify {
            source: METEOR,
            target_type: 0,
            ..
        }
    ));
    let found = [reached, stopped, recycle].map(Event::clone);
    let own = [
        Event::ProjReached { uid },
        stop(uid, 1, STEPS),
        Event::ProjRecycle { uid },
    ];
    assert_eq!(found, own);
    // It arrives one step before its end.
    assert_eq!(limited(STEPS + 1, HP), whole);
    // It would arrive in the step of its end, or later. The order of the rows but for `reached`, for
    // which that projectile lacks a movement: 40-p51-a battle 4, seq 782992-783009.
    for steps in [STEPS, STEPS - 1] {
        let records = limited(steps, HP);
        let stop = &stop(uid, 0, steps);
        let expected = [stop, written, hit, impact, reached, recycle].map(Event::clone);
        let (_, rows) = end(&records);
        assert_eq!(rows, expected, "{steps}");
        let hits = |r: &&Record| r.event == *written;
        let frame = records.iter().find(hits).unwrap().frame;
        assert_eq!(frame, LAUNCH + steps);
    }
}

#[test]
fn a_projectile_whose_time_is_over_after_its_target_died_hits_nobody() {
    let records = limited(STEPS - 1, 1);
    let died = |r: &&Record| matches!(r.event, Event::Hp { after: 0, .. });
    assert_eq!(records.iter().find(died).unwrap().frame, 54);
    let (uid, rows) = end(&records);
    let expected = [
        stop(uid, 0, STEPS - 1),
        Event::ProjReached { uid },
        Event::ProjRecycle { uid },
    ];
    assert_eq!(rows, expected);
}

#[test]
fn a_projectile_is_refused_only_by_a_field_that_nobody_executes() {
    let bits = |v: f32| json!(format!("{:08x}", v.to_bits()));
    let seconds = "require FP-representable seconds";
    let cases = [
        (PROJECTILE, "_lifeTimeType", json!(2), ""),
        (
            PROJECTILE,
            "_lifeTimeType",
            json!(3),
            "require no CUSTOM: P6",
        ),
        (PROJECTILE, "_getLifeTimeFromBB", json!(1), ""),
        (PROJECTILE, "_lifeTime", bits(-1.), ""),
        (
            PROJECTILE,
            "_lifeTime",
            bits(f32::NAN),
            "require a finite number",
        ),
        (PROJECTILE, "_lifeTime", bits(2147483520.), ""),
        (PROJECTILE, "_lifeTime", bits(2147483648.), seconds),
        (PROJECTILE, "_lifeTime", bits(-2147483648.), seconds),
        (PROJECTILE, "_hitNumType", json!(3), ""),
        (PROJECTILE, "_hitNumType", json!(4), "require a LifeType"),
        (PROJECTILE, "_stopWhenSourceInvalid", json!(1), ""),
        (PROJECTILE, "_alwaysHitTraceTargetInTheEnd", json!(0), ""),
        (PROJECTILE, "_alwaysReachInTheEnd", json!(1), ""),
        // 29E49C4 shares the stream with factory draws; the export lacks the index.
        (
            PROJECTILE,
            "_randomDelayToBorn",
            bits(1.),
            "require effect_index.json",
        ),
        (MOVEMENT, "_forceReachedWhenTimeup", json!(0), ""),
        (MOVEMENT, "_awayFromSourceAsDirection", json!(1), ""),
        (
            MOVEMENT,
            "_flyToPredefinedLocation",
            json!(1),
            "require no predefined location: P6",
        ),
        (MOVEMENT, "_freezeRotationZ", json!(1), ""),
        (MOVEMENT, "_comeBack", json!(1), ""),
    ];
    for (class, name, value, reason) in cases {
        let mut arrow = record("projectile", ARROW);
        *field(component(&mut arrow, class), name) = value;
        let (_root, prefabs) = edited(&[SLIME, SABER], "projectile", ARROW, &arrow);
        let squad = input(&[(RANG, 160, (4, 3), 1)]);
        let error = Run::load(&MIRROR, ID, &prefabs, &squad).err();
        if reason.is_empty() {
            assert!(error.is_none(), "{name} {error:?}");
            continue;
        }
        let error = error.unwrap_or_else(|| panic!("{name} loads")).to_string();
        let short = class.rsplit('.').next().unwrap();
        let path = format!("{RANG}._modes[0]._attack._projectileKey {ARROW} {short}");
        // Path, field and reason of one and the same failure.
        let end = match name {
            "_randomDelayToBorn" => format!(".{name} EffectBehaviour: {reason}"),
            _ => format!(".{name}: {reason}"),
        };
        let own = |line: &str| line.contains(&path) && line.ends_with(&end);
        assert!(error.lines().any(own), "{path} {end}\n{error}");
    }
}

/// The export in which the attack of the Ranger has `_useCachedAtkOnly`, with this `_transferSource`.
fn cached(ranger: &mut Value, transfer: i32) -> (Root, PrefabData) {
    let attack = component(ranger, RANGED);
    *field(attack, "_useCachedAtkOnly") = json!(1);
    *field(attack, "_transferSource") = json!(transfer);
    edited(&[SLIME], "character", RANG, ranger)
}

/// A stage whose slime has a defence of 300, and `character` an attack of 1000.
fn thousand(character: &str) -> (Root, GameData) {
    let (root, _) = arena(SLIME, |enemy| {
        enemy["attributes"]["maxHp"]["m_value"] = json!(100_000);
        enemy["attributes"]["def"]["m_value"] = json!(300);
    });
    let mut row = shipped(CHARS, character);
    let frames = &mut row["phases"][0]["attributesKeyFrames"];
    for frame in frames.as_array_mut().unwrap() {
        frame["data"]["atk"] = json!(1000);
    }
    std::fs::write(root.0.join(CHARS), json!({ character: row }).to_string()).unwrap();
    let data = root.data();
    (root, data)
}

/// What happens to the shooter once a frame is over.
#[derive(Clone, Copy, Debug)]
enum Turn {
    /// 1000 more, for so many of its updates.
    Add(Option<i64>),
    Remove,
    /// It is withdrawn, which is what recycles it at once.
    Leave,
    /// Another object takes its slot.
    Replace,
}

/// The source of the first hit, with the UID of the shooter for `true` and 0 for `false`, and its damage.
fn first_hit(data: &GameData, prefabs: &PrefabData, turns: &[(u32, Turn)]) -> (bool, i64) {
    let mut squad = input(&[(RANG, 1, (2, 1), 2)]);
    for (frame, _) in turns.iter().filter(|(_, turn)| matches!(turn, Turn::Leave)) {
        squad.operations.push(Operation {
            stamp: (*frame as f32 / 30.).to_bits(),
            op: 1,
            ..squad.operations[0]
        });
    }
    let mut b = begin(data, prefabs, &squad);
    replay::advance_to(&mut b, 10);
    let (id, _) = b.operators().next().unwrap();
    let shooter = b.instance_uid(id);
    for &(frame, turn) in turns {
        replay::advance_to(&mut b, frame);
        match turn {
            Turn::Add(ticks) => {
                let more = Buff {
                    key: "more".into(),
                    lifetime: ticks.map(|n| Fp::from_raw(n * TICK)),
                    modifiers: vec![AttributeModifier {
                        attribute: Attribute::Atk,
                        operation: Op::Addition,
                        value: Fp::from(1000),
                    }],
                    flags: vec![],
                };
                b.add_buff(id, None, more).unwrap();
            }
            Turn::Remove => assert!(b.remove_buff_by_key(id, "more")),
            Turn::Leave => {}
            Turn::Replace => assert_eq!(b.allocate(PlayerSide::Default, Some(id), "BObject"), id),
        }
    }
    replay::advance_to(&mut b, 60);
    let launch = |r: &Record| matches!(r.event, Event::Launch { source, .. } if source == shooter);
    let hit = |r: &Record| match r.event {
        Event::Modify {
            source,
            target_type: 0,
            amount,
            ..
        } => Some((r.frame, source, amount)),
        _ => None,
    };
    let rows = b.trace().unwrap();
    assert_eq!(rows.iter().find(|r| launch(r)).unwrap().frame, 49);
    let (frame, source, amount) = rows.iter().find_map(hit).unwrap();
    assert_eq!(frame, 54);
    assert!(source == shooter || source == 0, "{source}");
    (source == shooter, amount)
}

/// The arrow leaves at F49 and arrives at F54. The Ranger is older than it, so what ends in that frame
/// has ended before the hit.
#[test]
fn a_hit_counts_the_attack_of_its_arrival_or_of_its_launch() {
    use Turn::*;
    let (_root, data) = thousand(RANG);
    let exports = [0, 1].map(|transfer| cached(&mut record("character", RANG), transfer));
    // Of an ordinary and of a cached shot, and whether the Ranger still is an object.
    type Case = (&'static [(u32, Turn)], i32, i32, bool);
    let cases: [Case; 10] = [
        (&[], 700, 700, true),
        (&[(48, Add(None))], 1700, 1700, true),
        (&[(51, Add(None))], 1700, 700, true),
        (&[(54, Add(None))], 700, 700, true),
        (&[(48, Add(None)), (51, Remove)], 700, 1700, true),
        (&[(48, Add(Some(6)))], 700, 1700, true),
        (&[(48, Add(Some(7)))], 1700, 1700, true),
        (&[(48, Add(None)), (51, Leave)], 1700, 1700, false),
        (&[(51, Leave)], 700, 700, false),
        (
            &[(48, Add(None)), (51, Leave), (53, Replace)],
            1700,
            1700,
            false,
        ),
    ];
    for (turns, ordinary, launched, object) in cases {
        let [ordinary, launched] = [ordinary, launched].map(|n| Fp::from(n).raw_value());
        let hit = |prefabs| first_hit(&data, prefabs, turns);
        assert_eq!(hit(&PREFABS), (object, ordinary), "{turns:?}");
        // Without `_transferSource` nobody has done it.
        let [none, shooter] = exports.each_ref().map(|(_, prefabs)| hit(prefabs));
        assert_eq!(none, (false, launched), "{turns:?}");
        assert_eq!(shooter, (object, launched), "{turns:?}");
    }
}

/// The Ranger hears ON_CALCULATE_DAMAGE of an ordinary shot only, and of its output only as the source of the
/// hit. The kill is always its own: the actions of its projectile run with it on top of the sources (29EF514,
/// 27C0220).
#[test]
fn a_cached_hit_tells_its_shooter_only_as_its_source() {
    let calculate = node("airforce_enhance", "ON_CALCULATE_DAMAGE", 1);
    let output = node("ghost_t_2[e_002]", "ON_OUTPUT_DAMAGE", 0);
    let killed = node("kill_to_add_cost", "ON_TARGET_KILLED", 0);
    let events = json!({
        "ON_CALCULATE_DAMAGE": [calculate],
        "ON_OUTPUT_DAMAGE": [output],
        "ON_TARGET_KILLED": [killed],
    });
    let board = [("atk_scale", 2.), ("damage_scale", 1.5), ("cost", 3.)];
    let (root, _) = duel(SLIME, 10, RANG, &board);
    let mut ranger = record("character", RANG);
    passive(&mut ranger, &[("rang_t_1", "airforce_enhance")]);
    let (_first, ordinary) = edited(&[SLIME], "character", RANG, &ranger);
    let [(_second, none), (_third, shooter)] = [0, 1].map(|to| cached(&mut ranger, to));
    let fight = |hp: i32, prefabs: &PrefabData| {
        let mut table = read(root.0.join(DB).to_str().unwrap());
        let enemy = &mut table["enemies"][0]["value"][0]["enemyData"]["attributes"];
        enemy["maxHp"]["m_value"] = json!(hp);
        enemy["def"]["m_value"] = json!(0);
        std::fs::write(root.0.join(DB), table.to_string()).unwrap();
        let data = act(&root, "airforce_enhance", &events.to_string());
        let mut b = begin(&data, prefabs, &input(&[(RANG, 1, (2, 1), 2)]));
        replay::advance_to(&mut b, 60);
        b.trace().unwrap().to_vec()
    };
    // Its attack is 161. In halves of a point.
    let hit = |r: &Record| match r.event {
        Event::Modify {
            source,
            target_type: 0,
            amount,
            real,
            ..
        } => Some((source != 0, amount >> 31, real >> 31)),
        _ => None,
    };
    let kill = |r: &Record| matches!(r.event, Event::CostMod { delta: 3, .. });
    for (prefabs, expected) in [
        (&ordinary, (true, 4 * 161, -6 * 161)),
        (&none, (false, 2 * 161, -2 * 161)),
        (&shooter, (true, 2 * 161, -3 * 161)),
    ] {
        let hits = fight(100_000, prefabs);
        assert_eq!(hits.iter().find_map(hit), Some(expected));
        assert!(fight(1, prefabs).iter().any(kill));
    }
}

/// The buffs of a hit come before its damage and from the projectile (29EC388), which knows its source.
#[test]
fn a_cached_hit_without_a_source_still_brings_the_buffs_of_its_shooter() {
    const SKILL: &str = "skchr_shotst_1";
    let (root, _) = arena(SLIME, |enemy| {
        let speed = json!({ "m_defined": true, "m_value": 0.1 });
        enemy["attributes"]["moveSpeed"] = speed;
    });
    let row = shipped(SKILLS, SKILL);
    std::fs::write(root.0.join(SKILLS), json!({ SKILL: row }).to_string()).unwrap();
    let data = root.data();
    let mut squad = input(&[("char_126_shotst", 2, (2, 1), 2)]);
    (squad.squad[0].skill, squad.squad[0].skill_level) = (0, 1);
    let mut damage = None;
    for (cached, transfer) in [(0, 0), (1, 0), (1, 1)] {
        let mut skill = record("skill", SKILL);
        let attack = component(&mut skill, RANGED);
        *field(attack, "_useCachedAtkOnly") = json!(cached);
        *field(attack, "_transferSource") = json!(transfer);
        let (_export, prefabs) = edited(&[SLIME], "skill", SKILL, &skill);
        let mut b = begin(&data, &prefabs, &squad);
        replay::advance_to(&mut b, 400);
        let buffs = replay::buffs(&b);
        let mut rows = b.trace().unwrap().iter().map(|r| &r.event);
        let source = rows.find_map(|e| match e {
            Event::BuffOn {
                buff: buff @ 1.., ..
            } if buffs[buff].1 == "shotst_s_1" => Some(buffs[buff].0),
            _ => None,
        });
        let source = source.expect("the skill never hits");
        assert_ne!(source, 0);
        let (
            Some(&Event::Hp { before, after, .. }),
            Some(&Event::Modify {
                source: by,
                target_type: 0,
                amount,
                real,
                ..
            }),
        ) = (rows.next(), rows.next())
        else {
            panic!("the damage follows");
        };
        assert_eq!(after - before, real);
        let nobody = (cached, transfer) == (1, 0);
        assert_eq!(by, if nobody { 0 } else { source });
        // His attack stays as it is, so they are the same, with the scale of the skill.
        assert_eq!(*damage.get_or_insert(amount), amount);
    }
}

#[test]
fn a_flag_of_a_cached_attack_without_a_model_is_refused_by_name() {
    for (cached, transfer, refused) in [
        (0, 1, ""),
        (1, 0, ""),
        (1, 1, ""),
        (2, 0, "_useCachedAtkOnly: require 0 or 1"),
        (1, 2, "_transferSource: require 0 or 1"),
    ] {
        let mut ranger = record("character", RANG);
        let attack = component(&mut ranger, RANGED);
        *field(attack, "_useCachedAtkOnly") = json!(cached);
        *field(attack, "_transferSource") = json!(transfer);
        let (_export, prefabs) = edited(&[SLIME, SABER], "character", RANG, &ranger);
        let squad = input(&[(RANG, 160, (4, 3), 1)]);
        let error = Run::load(&MIRROR, ID, &prefabs, &squad).err();
        let error = error.map(|e| e.to_string()).unwrap_or_default();
        assert_eq!(error.is_empty(), refused.is_empty(), "{error}");
        assert!(error.contains(refused), "{refused}\n{error}");
    }
}

/// char_391_rosmon names projectile_chr_rosmon_A and char_487_bobb projectile_chr_bobb_s2_Up; the assets are
/// in lower case.
#[test]
fn a_projectile_is_found_whatever_the_case_of_its_key() {
    for (operator, skill) in [("char_391_rosmon", 0), ("char_487_bobb", 1)] {
        let mut squad = input(&[(operator, 1, (2, 1), 2)]);
        squad.squad[0] = crate::skills::member(operator, 1, skill, 7);
        let load = Run::load(&MIRROR, ID, &PREFABS, &squad);
        let why = load.err().map(|e| e.to_string()).unwrap_or_default();
        assert!(
            !why.contains("require the prefab of this projectile"),
            "{why}"
        );
    }
}
