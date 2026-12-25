//! What the prefab of Kazemaru can say and no reference shows, each on a copy of her record with that one
//! change. `sequences` has her ability groups.
use super::*;
use crate::common::{CHARS, MIRROR, TEMPLATES};
use arknights_sim::stage::UnitRef;

const KAZEMARU: &str = "char_4016_kazema";
const HOOKER: &str = "Torappu.Battle.SimpleUnitAnimatorHooker";
/// The passive of the talent below her second mode.
const STAND: i64 = 3037925435979761766;
/// The ability that puts `kazema_switchbegin` on her as she falls.
const SWITCH_BEGIN: i64 = 459317470513039462;

fn stand_record(edit: impl Fn(&mut Value)) -> Value {
    let mut r = record("character", KAZEMARU);
    edit(&mut r);
    r
}

fn stand(edit: impl Fn(&mut Value)) -> (Root, PrefabData) {
    edited(&ENEMIES, "character", KAZEMARU, &stand_record(edit))
}

/// [`lane`] with this change of the only candidate of her trait.
fn way(edit: impl Fn(&mut Value)) -> (Root, GameData) {
    let (root, _) = lane(SWITCH, |_, _| {});
    let path = root.0.join(CHARS).to_str().unwrap().to_owned();
    let mut table = read(&path);
    edit(&mut table[KAZEMARU]["trait"]["candidates"][0]);
    std::fs::write(&path, table.to_string()).unwrap();
    std::fs::copy(format!("data/{TEMPLATES}"), root.0.join(TEMPLATES)).unwrap();
    let data = GameData::open(&root.0).unwrap();
    (root, data)
}

/// Kazemaru beside the way, whose enemies come within the nine tiles around her but not in front.
fn beside(data: &GameData, prefabs: &PrefabData) -> Result<BattleController, String> {
    let input = input(&[(KAZEMARU, 1, (2, 3), 1)]);
    let run = Run::load(data, ID, prefabs, &input).map_err(|e| e.to_string())?;
    Ok(replay::recorded(Arc::new(run), 0))
}

/// She enters her second mode at the end of F100.
fn standing(data: &GameData, prefabs: &PrefabData, end: u32) -> BattleController {
    let mut b = beside(data, prefabs).unwrap();
    replay::advance_to(&mut b, 100);
    let id = find(&b, 1);
    assert!(b.switch_mode(id, 1).unwrap());
    replay::advance_to(&mut b, end);
    b
}

/// Character.GetModeRangeId 2B61D00.
#[test]
fn a_mode_has_the_range_of_the_talent_below_it() {
    let (_export, prefabs) = stand(|_| {});
    let ranges = |edit: &dyn Fn(&mut Value)| {
        let (_root, data) = way(edit);
        let member = input(&[(KAZEMARU, 1, (2, 3), 1)]).squad.remove(0);
        let unit = data.assemble(&prefabs, UnitRef::Member(&member)).unwrap();
        let ranges = unit.modes.into_iter().map(|mode| mode.range_id);
        (
            ranges.collect::<Vec<_>>(),
            beside(&data, &prefabs).err().unwrap_or_default(),
        )
    };
    let flag = |value: Value| {
        move |row: &mut Value| *entry(row, "talent_override_rangeid_flag") = value.clone()
    };
    let own = vec![None, Some("x-4".to_owned()), None];
    assert_eq!(ranges(&|_| {}), (own.clone(), String::new()));
    assert_eq!(ranges(&flag(json!(0.5))), (own, String::new()));
    let (none, error) = ranges(&flag(json!(0)));
    assert_eq!(none, [None, None, None]);
    let rule = "rangeId: require none, or talent_override_rangeid_flag";
    assert!(error.contains(rule), "{error}");

    // The range that a skill gives the mode comes first, if it has one.
    let skill = "skchr_kazema_2";
    let mut r = record("skill", skill);
    *field(
        component(&mut r, "Torappu.Battle.CastSkill"),
        "_rangeIdModeIndex",
    ) = json!(1);
    let (_export, prefabs) = edited(&ENEMIES, "skill", skill, &r);
    let member = crate::skills::member(KAZEMARU, 1, 1, 1);
    for (range, taken) in [(json!("1-2"), "1-2"), (json!(null), "x-4")] {
        let (_root, data) = crate::skills::row_of(skill, |level| level["rangeId"] = range.clone());
        let unit = data.assemble(&prefabs, UnitRef::Member(&member)).unwrap();
        assert_eq!(unit.modes[1].range_id.as_deref(), Some(taken));
    }
}

/// The entry of a candidate with this key.
fn entry<'a>(row: &'a mut Value, key: &str) -> &'a mut Value {
    let entries = row["blackboard"].as_array_mut().unwrap();
    &mut entries.iter_mut().find(|e| e["key"] == key).unwrap()["value"]
}

/// What each of her hits takes, and when her own buffs come and go, from the end of F100 on.
fn dealt(b: &BattleController) -> Vec<(u32, String)> {
    let mut rows = story(b, |event| match event {
        Event::Damage {
            source: 1, amount, ..
        } => Some(format!("{}", amount / SECOND)),
        Event::BuffOn { uid: 1, key, .. } => Some(format!("on {key}")),
        Event::BuffOff { uid: 1, .. } => Some("off".into()),
        _ => None,
    });
    rows.retain(|row| row.0 >= 100);
    rows
}

/// 20 s leave 81920 raw after 600 updates (p57-k: #93763 in F1069, #166494 in F1670).
#[test]
fn a_talent_below_a_mode_can_change_the_attack_for_its_own_time() {
    let (_export, prefabs) = stand(|_| {});
    let (_root, data) = way(|row| *entry(row, "atk") = json!(0.5));
    let mut b = standing(&data, &prefabs, 700);
    let mut early = b.clone();
    let mut expected = vec![(100, "on kazema_standin[switch]")];
    expected.extend((114..700).step_by(36).map(|frame| (frame, "469")));
    assert_eq!(dealt(&b), told(&expected));
    // It goes with the mode, if it has not ended before.
    let id = find(&early, 1);
    assert!(early.switch_mode(id, 0).unwrap());
    for (b, end) in [(&mut early, 700), (&mut b, 701)] {
        replay::advance_to(b, 702);
        let rest = [(end, "off"), (701, "on kazema_switchbegin")];
        assert_eq!(dealt(b), told(&[&expected[..], &rest].concat()));
    }

    let refused = |prefabs: &PrefabData, data: &GameData, field: &str| {
        let error = beside(data, prefabs).err().unwrap();
        assert!(error.contains(field), "{field}\n{error}");
    };
    let (_root, without) = way(|row| {
        let entries = row["blackboard"].as_array_mut().unwrap();
        entries.retain(|entry| entry["key"] != "duration");
    });
    let field = "blackboard[duration]: require the lifetime of the buff";
    refused(&prefabs, &without, field);
    let (_export, prefabs) = stand(|r| {
        let ability = object(r, STAND);
        *nested(
            ability,
            "_buffs.0.attributes.attributeModifiers.0.attributeType",
        ) = json!(2);
    });
    let field = "attributes.attributeModifiers: require only ATK on a talent below";
    refused(&prefabs, &data, field);
}

/// A [`stand`] with `value` in this field of the buff of its talent.
fn stand_with(field: &str, value: Value) -> (Root, PrefabData) {
    let path = format!("_buffs.0.{field}");
    stand(|r| *nested(object(r, STAND), &path) = value.clone())
}

/// The flags and immunities of `kazema_switchbegin` on a buff that lasts while she blocks. In a reference none
/// strikes her then, as she blocks nobody.
#[test]
fn neither_a_hit_nor_a_stun_reaches_her_during_her_switch() {
    let mut real = record("character", KAZEMARU);
    let real = nested(object(&mut real, SWITCH_BEGIN), "_buffs.0.attributes");
    let (_export, prefabs) = stand_with("attributes", real.clone());
    let (_root, data) = way(|_| {});
    let input = input(&[(KAZEMARU, 1, (1, 4), 1)]);
    let run = Run::load(&data, ID, &prefabs, &input).unwrap_or_else(|e| panic!("{e}"));
    let mut b = replay::recorded(Arc::new(run), 0);
    replay::advance_to(&mut b, 100);
    let id = find(&b, 1);
    assert!(b.switch_mode(id, 1).unwrap());
    for start in [600, 800] {
        replay::advance_to(&mut b, start);
        let stun = Buff {
            key: "stun".into(),
            lifetime: Some(Fp::from(1)),
            modifiers: vec![],
            flags: vec![Flag::Stunned],
        };
        b.add_buff(id, None, stun).unwrap();
    }
    replay::advance_to(&mut b, 840);
    let hits = story(&b, |event| match event {
        Event::Cancel {
            uid: 1,
            source,
            reason,
        } if *source != 1 => Some(*reason),
        _ => None,
    });
    // Her real switch follows, until F763.
    let kept = |&(frame, reason): &(u32, i32)| frame <= 763 && reason == 1;
    assert!(!hits.is_empty() && hits.iter().all(kept), "{hits:?}");
    let stuns = story(&b, |event| match event {
        Event::CharState { uid: 1, to, .. } => (*to == 5).then_some(()),
        _ => None,
    });
    assert_eq!(stuns, [(801, ())]);

    for (list, number) in [("Flags", 2), ("Immunes", 1), ("ComboImmunes", 1)] {
        let field = format!("attributes.abnormal{list}");
        let (_export, prefabs) = stand_with(&field, json!([number]));
        let error = beside(&data, &prefabs).err().unwrap();
        let field = format!("abnormal{list}: require only what this buff can give");
        assert!(error.contains(&field), "{field}\n{error}");
    }
}

/// Buff.Reset assigns the board of the buff after that of its source (273F790-D8).
#[test]
fn the_board_of_a_buff_comes_after_that_of_its_source() {
    let (_root, data) = way(|row| *entry(row, "atk") = json!(2));
    let half = json!([["ATK", "3f000000", ""], ["text", "00000000", "1"]]);
    let (_export, joined) = stand_with("blackboard", half.clone());
    // Without the entries of the source that do not name the buff (273FC54).
    let (_stripped, stripped) = stand(|r| {
        let ability = object(r, STAND);
        *nested(ability, "_buffs.0.blackboard") = half.clone();
        *nested(ability, "_buffs.0.stripBlackboardParamsWithBuffKey") = json!(1);
    });
    // The entries come one after another where the source has some (4350AF4-BFC).
    let twice = json!([["atk", "40000000", ""], ["ATK", "3f000000", ""]]);
    let (_twice, twice) = stand_with("blackboard", twice);
    // The lifetime is still that of the source.
    let mut expected = vec![(100, "on kazema_standin[switch]")];
    expected.extend((114..700).step_by(36).map(|frame| (frame, "469")));
    expected.extend([(701, "off"), (701, "on kazema_switchbegin")]);
    for prefabs in [joined, stripped, twice] {
        let b = standing(&data, &prefabs, 701);
        assert_eq!(dealt(&b), told(&expected));
    }

    let refused = |prefabs: &PrefabData, rule: &str| {
        let error = beside(&data, prefabs).err().unwrap();
        assert!(error.contains(&format!("blackboard: {rule}")), "{error}");
    };
    let both = json!([["atk", "3f000000", "1"]]);
    let (_export, prefabs) = stand_with("blackboard", both);
    refused(&prefabs, "require a list of numbers and strings");
}

/// Why no run executes each of her modes.
fn modes(kind: &str, key: &str, record: &Value) -> Vec<Option<String>> {
    let root = exported(&ENEMIES, |k, name| match (k, name) {
        _ if (k, name) == (kind, key) => Some(record.clone()),
        ("character", KAZEMARU) => Some(stand_record(|_| {})),
        _ => None,
    });
    let prefabs = PrefabData::open(&root.0).unwrap();
    let member = input(&[(KAZEMARU, 1, (2, 3), 1)]).squad.remove(0);
    let unit = MIRROR.assemble(&prefabs, UnitRef::Member(&member)).unwrap();
    let modes = unit.modes.into_iter();
    let reasons = modes.map(|mode| mode.unsupported.map(|e| e.to_string()));
    reasons.collect()
}

/// SimpleUnitAnimatorHooker.TryHookAnimation 26B297C.
#[test]
fn a_mode_needs_the_clips_that_its_hooker_makes_the_states_play() {
    let name = format!("{KAZEMARU}_defaultskin");
    let skin = |edit: &dyn Fn(&mut Value)| {
        let mut r = record("skin", &name);
        edit(component(&mut r, "Torappu.Battle.CharacterAnimator"));
        modes("skin", &name, &r)
    };
    let expect = |found: Vec<Option<String>>, wanted: [Option<&str>; 2]| {
        for (found, wanted) in found.iter().zip(wanted) {
            let same = match (found, wanted) {
                (Some(error), Some(field)) => error.contains(&format!("{KAZEMARU}.{field}")),
                (found, wanted) => found.is_none() && wanted.is_none(),
            };
            assert!(same, "{found:?} {wanted:?}");
        }
    };
    expect(skin(&|_| {}), [None, None]);
    let without = |key: &'static str| {
        move |animator: &mut Value| {
            let rows = field(animator, "_animations").as_array_mut().unwrap();
            rows.retain(|row| row[0] != key);
        }
    };
    let eventless = |key| {
        format!(
            "{key}: {}",
            "require one _animations row whose clip has no events"
        )
    };
    for key in ["Idle", "Die"] {
        let (idle, hooked) = (eventless(key), format!("{key}_B"));
        expect(skin(&without(key)), [Some(&idle), None]);
        expect(
            skin(&without(Box::leak(hooked.into()))),
            [None, Some(&idle)],
        );
    }
    // What two clips do to each other counts where both play. The second mode follows the first.
    let mixed = |from: &'static str, to: &'static str| {
        move |animator: &mut Value| {
            *field(animator, "_mixSettings") = json!([[from, to, "Default", "", "", 0]]);
        }
    };
    let pair = Some("_mixSettings: require none between two");
    expect(skin(&mixed("Idle_B", "Attack_B")), [None, pair]);
    expect(skin(&mixed("Idle", "Idle_B")), [None, pair]);
    expect(skin(&mixed("Idle", "Attack")), [pair, pair]);
    expect(skin(&mixed("Idle_B", "Default_B")), [None, None]);
    // An ability of her groups plays `Start_B`.
    expect(skin(&mixed("Start_B", "Idle_B")), [None, pair]);

    let hooker = |name: &'static str, value: Value| {
        let r = stand_record(|r| *field(component(r, HOOKER), name) = value.clone());
        modes("character", KAZEMARU, &r)
    };
    let pairs = "_replaceAnimPairs";
    // The first pair of a key counts, and a pair is not followed by another (26B29F8-26B2A68).
    let first = json!([
        ["Idle", "Idle_B"],
        ["Idle", "None"],
        ["Idle_B", "None"],
        ["Die", "Die_B"]
    ]);
    expect(hooker(pairs, first), [None, None]);
    let last = json!([["Idle", "None"], ["Idle", "Idle_B"]]);
    expect(hooker(pairs, last), [None, Some(&eventless("Idle"))]);
    let own = "_modes[1]._animatorHooker: require one that replaces no key of an ability";
    expect(
        hooker(pairs, json!([["Attack_B", "Attack"]])),
        [None, Some(own)],
    );
    let other = "_modes[1]._animatorHooker: require null or a SimpleUnitAnimatorHooker";
    expect(
        hooker("_excludeAnimKeys", json!(["Idle"])),
        [None, Some(other)],
    );
    let switch = json!([["Idle", "Attack"]]);
    expect(
        hooker("_disableSwitchSettings", switch),
        [None, Some(other)],
    );
}
