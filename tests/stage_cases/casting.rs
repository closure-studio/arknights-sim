//! What an ability plays while it casts, on shipped operators.
use crate::common::{ID, MIRROR, PREFABS, SABER, SLIME};
use crate::slots::{DEMON, arena, fight, input};
use crate::unit_modes::{edited, field, record};
use arknights_sim::stage::{PrefabData, Run};
use arknights_sim::trace::Event;
use serde_json::json;

const MELAN: &str = "char_208_melan";
const ONESHOT: &str = "Torappu.Battle.Abilities.ThreePartOneshotAnimation";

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
            Event::AnimEvent { uid } => uid == own && marker,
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
    let (_root, always) = with("_onlyPlayBeginAnimWhenFirstAttack", json!(0));
    assert_eq!(markers(&always), [28, 29]);
    let (_root, capped) = with("_maxAnimScale", json!("3f800000"));
    assert_eq!(markers(&capped), [28, 14]);
    let (_root, silent) = with("_beginAnim", json!(""));
    assert_eq!(markers(&silent), [21, 21]);
}

/// A clip that a longer cooldown would slow down while it plays (3116640) is refused.
#[test]
fn a_oneshot_animation_that_retimes_its_playing_clip_is_refused() {
    let load = |prefabs| Run::load(&MIRROR, ID, prefabs, &input(&[(MELAN, 160, (2, 2), 1)]));
    assert!(load(&PREFABS).is_ok());
    let mut r = record("character", MELAN);
    let mut objects = r.as_array_mut().unwrap().iter_mut();
    let oneshot = objects.find(|o| o[1] == ONESHOT).unwrap();
    *field(oneshot, "_fixAnimWhenCooldownSlow") = json!(1);
    let (_root, prefabs) = edited(&[SLIME, SABER], "character", MELAN, &r);
    let error = load(&prefabs).err().unwrap().to_string();
    let field =
        "ThreePartOneshotAnimation[8163500864054691301]._fixAnimWhenCooldownSlow: require 0";
    assert!(error.contains(field), "{error}");
}
