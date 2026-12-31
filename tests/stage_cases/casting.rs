//! What an ability plays while it casts, on shipped operators.
use crate::common::{ID, MIRROR, PREFABS, SABER, SLIME, replay};
use crate::modes::object;
use crate::skills::{component, member};
use crate::slots::{DEMON, arena, fight, input, stage};
use crate::unit_modes::{edited, field, record};
use arknights_sim::stage::{Member, PrefabData, Run};
use arknights_sim::trace::Event;
use serde_json::json;

const MELAN: &str = "char_208_melan";
const ONESHOT: &str = "Torappu.Battle.Abilities.ThreePartOneshotAnimation";

#[test]
fn a_skill_wrapper_grants_its_child_aura_only_during_the_cast() {
    let (_root, data) = stage(DEMON, |level, _| level["waves"][0]["preDelay"] = json!(100));
    let acast = "char_509_acast";
    let mut squad = input(&[(acast, 1, (2, 1), 2)]);
    squad.squad[0] = member(acast, 0, 0, 1);
    let mut cast = squad.operations[0];
    (cast.op, cast.stamp) = (2, 50f32.to_bits());
    squad.operations.push(cast);
    let run = Run::load(&data, ID, &PREFABS, &squad).unwrap_or_else(|e| panic!("{e}"));
    let mut b = replay::recorded(run.into(), 0);
    replay::advance_to(&mut b, 2450);
    let (records, buffs) = (b.trace().unwrap(), replay::buffs(&b));
    let mut aura = records.iter().filter_map(|r| match r.event {
        Event::BuffOn {
            buff: buff @ 1.., ..
        } if buffs[&buff].1 == "acast_s_1[aura]" => Some((r.frame, buff)),
        _ => None,
    });
    let (start, id) = aura.next().unwrap();
    assert!(aura.next().is_none());
    assert!((1500..1510).contains(&start));
    assert!(records.iter().any(|r| (2400..2410).contains(&r.frame)
        && matches!(r.event, Event::BuffOff { buff, .. } if buff == id)));
}

#[test]
fn a_skill_wrapper_cannot_leave_its_child_unreferenced() {
    let mut r = record("skill", "skchr_acast_1");
    let wrapper = component(&mut r, "Torappu.Battle.Abilities.ActiveAbilityWrapper");
    *field(wrapper, "_wrappedAbilities") = json!([]);
    let (_root, prefabs) = edited(&[SLIME, SABER], "skill", "skchr_acast_1", &r);
    let mut squad = input(&[("char_509_acast", 700, (4, 3), 1)]);
    squad.squad[0] = member("char_509_acast", 0, 0, 1);
    let error = Run::load(&MIRROR, ID, &prefabs, &squad)
        .err()
        .unwrap()
        .to_string();
    assert!(
        error
            .contains("ActiveAbilityWrapper._wrappedAbilities: require at least one child ability"),
        "{error}"
    );
}

#[test]
fn a_nested_timed_clip_is_required_only_by_its_own_mode() {
    let switch = |prefabs: &PrefabData, op: Member| {
        let mut squad = input(&[(&op.character, 160, (2, 2), 1)]);
        squad.squad[0] = op;
        let run = Run::load(&MIRROR, ID, prefabs, &squad).unwrap();
        let mut b = replay::recorded(run.into(), 0);
        replay::advance_to(&mut b, 200);
        let id = b.operators().next().unwrap().0;
        b.switch_mode(id, 1)
    };
    let crosly = "char_1502_crosly";
    let base = || member(crosly, 0, -1, 0);
    assert!(switch(&PREFABS, base()).unwrap());
    let mut r = record("character", crosly);
    let key = field(object(&mut r, 219846864311994114), "_animKey");
    assert_eq!(*key, "Skill_1_A");
    *key = json!("missing_skill_1_a");
    let (_root, prefabs) = edited(&[SLIME, SABER], "character", crosly, &r);
    assert!(switch(&prefabs, base()).unwrap());
    let skin = format!("{crosly}_defaultskin");
    let mut r = record("skin", &skin);
    let rows = field(
        component(&mut r, "Torappu.Battle.CharacterAnimator"),
        "_animations",
    );
    let clip = rows
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|r| r[0] == "Skill_1_A")
        .unwrap();
    clip[1] = json!("missing_skill_1_a");
    let (_root, prefabs) = edited(&[SLIME, SABER], "skin", &skin, &r);
    let error = switch(&prefabs, base()).unwrap_err().to_string();
    assert!(
        error.contains("Skill_1_A.duration: require this clip"),
        "{error}"
    );

    // Flint's front begin clip lasts zero seconds; the back timeline cannot supply its timing.
    let flint = "char_415_flint";
    let skill = || member(flint, 2, 1, 7);
    let error = switch(&PREFABS, skill()).unwrap_err().to_string();
    assert!(
        error.contains("Skill2_Begin.duration: require a single positive finite duration"),
        "{error}"
    );
    let mut r = record("character", flint);
    *field(component(&mut r, ONESHOT), "_oneshotAnim") = json!("missing_attack_a");
    let (_root, prefabs) = edited(&[SLIME, SABER], "character", flint, &r);
    let error = switch(&prefabs, skill()).unwrap_err().to_string();
    assert!(
        error.contains("missing_attack_a.duration: require this clip"),
        "{error}"
    );
}

/// 306EEA0, 303F320: no marker is needed to launch after the wait expires.
#[test]
fn a_missing_skill_clip_still_launches_the_heal_after_one_attack_period() {
    use crate::slots::{NCBOW, SPOT};
    use crate::stun::{BLOCKER, OPERATOR, find};
    let (_root, data) = arena(NCBOW, |_| {});
    let mut r = record("character", SPOT);
    let heal = component(&mut r, "Torappu.Battle.Abilities.RangedHeal");
    *field(heal, "_animKey") = json!("missing_skill");
    let (_export, prefabs) = edited(&[NCBOW], "character", SPOT, &r);
    let run = Run::load(&data, ID, &prefabs, &input(&[BLOCKER])).unwrap();
    let mut b = replay::recorded(run.into(), 0);
    replay::advance_to(&mut b, 70);
    assert!(b.switch_mode(find(&b, OPERATOR), 1).unwrap());
    replay::advance_to(&mut b, 180);
    let mut events = b.trace().unwrap().iter().filter_map(|r| match &r.event {
        Event::Cast {
            uid: OPERATOR,
            class,
            ..
        } if class == "RangedHeal" => Some((r.frame, "cast")),
        Event::AnimEvent { uid: OPERATOR, .. } => Some((r.frame, "marker")),
        Event::Launch {
            source: OPERATOR, ..
        } => Some((r.frame, "launch")),
        _ => None,
    });
    let (start, kind) = events.next().unwrap();
    assert_eq!(kind, "cast");
    // The first of 36 updates is in the cast frame.
    assert_eq!(events.next(), Some((start + 35, "launch")));
}

/// Frames from each of the first two casts of the operator to its attack marker.
fn markers(prefabs: &PrefabData) -> Vec<u32> {
    let (_root, data) = arena(DEMON, |_| {});
    let records = fight(&data, prefabs, &[(MELAN, 1, (1, 1), 2)], 150);
    let mut own = records.iter().filter_map(|r| match r.event {
        Event::Deploy { uid, .. } => Some(uid),
        _ => None,
    });
    let own = own.next().unwrap();
    let of = |marker: bool| {
        let frames = records.iter().filter(move |r| match r.event {
            Event::Cast { uid, .. } => uid == own && !marker,
            Event::AnimEvent { uid, .. } => uid == own && marker,
            _ => false,
        });
        frames.map(|r| r.frame)
    };
    of(true)
        .zip(of(false))
        .map(|(to, from)| to - from)
        .take(2)
        .collect()
}

/// `Attack_Begin` takes 0.5 s and the marker is 0.467 s into the 1 s of `Attack_Loop`. The cooldown is
/// 1.5 s: both fit it once, and then the loop alone is stretched over it. The first cast begins as its unit ticks,
/// before the coroutines of that frame, of which its wait for the loop already counts one. The next one begins in a
/// coroutine, as the one before it ends, so its wait takes a frame more.
#[test]
fn a_oneshot_animation_shares_the_cooldown_between_the_clips_it_plays() {
    assert_eq!(markers(&PREFABS), [28, 21]);
    let with = |name: &str, value| {
        let mut r = record("character", MELAN);
        let mut objects = r.as_array_mut().unwrap().iter_mut();
        *field(objects.find(|o| o[1] == ONESHOT).unwrap(), name) = value;
        edited(&[DEMON], "character", MELAN, &r)
    };
    let (_root, retimed) = with("_fixAnimWhenCooldownSlow", json!(1));
    assert_eq!(markers(&retimed), [28, 21]);
    let (_root, always) = with("_onlyPlayBeginAnimWhenFirstAttack", json!(0));
    assert_eq!(markers(&always), [28, 29]);
    let (_root, capped) = with("_maxAnimScale", json!("3f800000"));
    assert_eq!(markers(&capped), [28, 14]);
    let (_root, silent) = with("_beginAnim", json!(""));
    assert_eq!(markers(&silent), [21, 21]);
}

#[test]
fn a_oneshot_animation_requires_a_boolean_retiming_flag() {
    let load = |prefabs| Run::load(&MIRROR, ID, prefabs, &input(&[(MELAN, 160, (2, 2), 1)]));
    assert!(load(&PREFABS).is_ok());
    let mut r = record("character", MELAN);
    let mut objects = r.as_array_mut().unwrap().iter_mut();
    let oneshot = objects.find(|o| o[1] == ONESHOT).unwrap();
    *field(oneshot, "_fixAnimWhenCooldownSlow") = json!(2);
    let (_root, prefabs) = edited(&[SLIME, SABER], "character", MELAN, &r);
    let error = load(&prefabs).err().unwrap().to_string();
    let field =
        "ThreePartOneshotAnimation[8163500864054691301]._fixAnimWhenCooldownSlow: require 0 or 1";
    assert!(error.contains(field), "{error}");
}
