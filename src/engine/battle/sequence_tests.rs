use super::ability_component_tests::{animated, easy, spec};
use super::buff_tests::{buff, run_for, struck, stunning};
use super::node_tests::{
    Act, ability_name, always_next, area, atk_scale, clear_all, clear_sp, create, derive,
    finish_derived, if_mode, if_not, interrupt, new, rally, run, show_sp, strikes, switch_mode,
    trigger, with,
};
use super::push_tests::held;
use super::search_tests::validator;
use super::side_tests::advance_until;
use super::skill_tests::{alone, fill, only, run_to};
use super::talent_tests::{edited_neighbours, neighbours, passive, uids};
use super::*;
use crate::engine::context::AttackInfo;
use crate::engine::{Attribute, InstanceId, Operation as Op};
use crate::entity::{
    AbilityBuff, AbilitySpec, Animation, Character, ComponentKey, DamageType, Marker, Replaced,
    TargetSource, Timeline,
};
use crate::parts::ability::ranged::{Plain, Ranged};
use crate::parts::ability::{action, aura, buff as ability_buff, group};
use crate::parts::behaviour::buff::{AfterAffecting, Armed};
use crate::trace::Event;
use serde_json::json;

const CARDIGAN: &str = "char_209_ardign";
const CROISSANT: &str = "char_201_moeshd";
const IDLE: i32 = 1;
/// The frame in which the tests begin.
const FROM: u32 = 40;
/// 180000 s and one tick in raw.
pub(super) const ENDLESS: i64 = 773_094_113_280_000;
const TICK: i64 = 143_165_440;

pub(super) fn plain(key: &str) -> AbilityBuff {
    passive(key, BuffEvent::BuffStart, vec![])
}

fn after(mut spec: AbilitySpec, keys: &[&str]) -> AbilitySpec {
    if !keys.is_empty() {
        spec.behaviours.push(Arc::new(AfterAffecting {
            buffs: keys.iter().map(|k| plain(k).data).collect(),
            stop_only: false,
        }));
    }
    spec
}
pub(super) fn gives(key: &str) -> AbilitySpec {
    buffs(plain(key), &[])
}
pub(super) fn buffs(passive: AbilityBuff, keys: &[&str]) -> AbilitySpec {
    after(
        spec(ability_buff::ActiveBuff {
            base: easy(),
            buffs: vec![passive.data].into(),
            casting: false,
            update_on_spell: false,
            early: false,
            ignore_infinite: false,
            duration: false,
            pre: Fp::from(0),
            escape: Fp::from(0),
        }),
        keys,
    )
}
pub(super) fn acts(key: &str, event: Option<f32>, keys: &[&str]) -> AbilitySpec {
    let mut base = animated();
    base.base.event = event.is_some();
    base.clock = crate::engine::ability::Clock::Animation;
    base.period = 0.;
    base.cap = 1.;
    base.source = TargetSource::Owner;
    base.buffs = vec![plain(key).data].into();
    base.keys[0] = format!("fixture_{}", event.unwrap_or(f32::INFINITY)).into();
    after(
        spec(action::ToOwner {
            base,
            actions: crate::engine::action::ActionList::new(vec![]),
        }),
        keys,
    )
}
pub(super) fn fixture_clips(combat: &mut crate::entity::Combat) {
    for (i, spec) in combat.abilities.iter_mut().enumerate() {
        let Some(action) = spec.class.concrete().downcast_ref::<action::ToOwner>() else {
            continue;
        };
        let key = &action.base.keys[0];
        let Some(time) = key.strip_prefix("fixture_") else {
            continue;
        };
        // This fixture grants a per-target buff, so it actually needs a self selector.
        spec.selector = Some(Arc::make_mut(&mut combat.searches).selector(
            i64::MIN + i as i64,
            crate::engine::SelectorData {
                my_tile: None,
                class: super::search_tests::selector("SelfSelector", serde_json::json!({})),
                range: None,
                children: Vec::new(),
            },
        ));
        let t = Arc::new(Timeline {
            name: Default::default(),
            duration: if action.base.period > 0. {
                action.base.period
            } else {
                1.
            },
            markers: vec![(time.parse().unwrap(), Marker::Attack)].into(),
        });
        combat.clips.0.insert(
            key.clone(),
            Arc::new(Animation {
                faces: [Some(t.clone()), Some(t), None],
                mounts: Default::default(),
                speed: 1.,
                looping: false,
            }),
        );
    }
}
fn group(first: usize, children: &[AbilitySpec], always_next: bool) -> AbilitySpec {
    let mut spec = spec(group::Group {
        plan: Arc::new(group::Sequence {
            skip_repeated_data: false,
            stop_if_idle: false,
            longest: false,
            always_next,
            skip_failed: false,
            check: false,
            fire: false,
            stop: true,
            reset: true,
            interruptible: (0..children.len()).collect(),
            stop_on_death: false,
            at_point: false,
            loops: Vec::new(),
        }),
        speed: false,
        after_attach: false,
        clear: true,
        interrupt: false,
        escape: false,
    });
    spec.children = (first..first + children.len())
        .map(|i| (ComponentKey(i), None))
        .collect();
    spec
}
fn remaining(b: &BattleController, id: InstanceId, key: ComponentKey) -> usize {
    let a = b.part(id, key.0);
    a.children.len() - a.own.get::<group::Jobs>().selected.unwrap()
}

/// Cardigan alone at [`FROM`] with a group of `children`, then `others`, as common abilities. Returns
/// the first child, which the group follows after the last one.
pub(super) fn with_group(
    children: Vec<AbilitySpec>,
    always_next: bool,
    others: Vec<AbilitySpec>,
) -> (BattleController, InstanceId, usize) {
    let mut first = 0;
    let mut b = alone(CARDIGAN, &[], |run| {
        let combat = &mut run.squad[0].combat;
        first = combat.abilities.len();
        let group = group(first, &children, always_next);
        combat.abilities.extend(children);
        combat.abilities.push(group);
        combat.abilities.extend(others);
        fixture_clips(combat);
        combat.commons = (first..combat.abilities.len()).map(ComponentKey).collect();
        for (index, ability) in combat.abilities.iter_mut().enumerate() {
            Arc::make_mut(&mut ability.meta).name = ability_name(index).unwrap().into();
        }
    });
    run_to(&mut b, FROM);
    let id = only(&b);
    (b, id, first)
}

/// The children of `kazema[switch2stand]`, with the buff after the last one.
fn stand() -> Vec<AbilitySpec> {
    vec![
        gives("begin"),
        acts("heal", None, &[]),
        acts("damage", Some(0.28), &["end"]),
    ]
}

/// The rows of the unit `own` from the row `from` on, each with the frames since [`FROM`]; a buff by
/// its key.
fn rows(b: &BattleController, own: u32, from: usize) -> Vec<(u32, String)> {
    let buffs = super::side_tests::buffs(b);
    let rows = b.trace().unwrap()[from..].iter();
    let rows = rows.filter_map(|r| {
        let row = match &r.event {
            Event::BuffOn {
                uid,
                buff: buff @ 1..,
            } if *uid == own => format!("on {}", buffs[buff].1),
            Event::BuffOff { uid, buff } if *uid == own => format!("off {}", buffs[buff].1),
            Event::Effect { uid, .. } if *uid == own => "effect".into(),
            Event::CastEnd {
                uid,
                reason,
                before,
                after,
                ..
            } if *uid == own => format!("end {reason} {before} {after}"),
            Event::UnitState { uid, from, to } if *uid == own => format!("{from} -> {to}"),
            Event::Modify {
                uid, applied: 0, ..
            } if *uid == own => "unchanged".into(),
            Event::Modify {
                uid,
                target_type: 0,
                real,
                ..
            } if *uid == own => format!("hp {real}"),
            Event::Cast { uid, target, .. } if *uid == own && *target == own => "to itself".into(),
            _ => return None,
        };
        Some((r.frame - FROM, row))
    });
    rows.collect()
}

fn rows_of(
    b: &mut BattleController,
    id: InstanceId,
    act: impl FnOnce(&mut BattleController),
) -> Vec<(u32, String)> {
    let (own, from) = (b.instance_uid(id), b.trace().unwrap().len());
    act(b);
    rows(b, own, from)
}

fn texts(rows: &[(u32, String)]) -> Vec<&str> {
    rows.iter().map(|(_, row)| &**row).collect()
}

/// `kazema[switch2stand]` in 100-p57-k from F1006 on: its buffs, effects and ends come 1, 2, 3, 32, 41
/// and 62 frames after the cast, and the buff after it with the next update (seq 87642-93697). The next
/// child starts within the end of the one before, whose row comes after it, and the row of the group
/// before that of its last child (seq 93622-93624), both with the cooldowns of the capture.
#[test]
fn a_group_casts_its_children_one_after_another() {
    let (mut b, id, first) = with_group(stand(), true, vec![]);
    let rows = rows_of(&mut b, id, |b| {
        assert!(run(b, id, 0, &[trigger(ComponentKey(first + 3), true)]));
        let group = b.part(id, first + 3);
        assert_eq!(group.cooldown.remaining.raw_value(), ENDLESS);
        run_for(b, 70);
    });
    let (begin, group) = (ENDLESS - TICK, ENDLESS - 62 * TICK);
    let expected = [
        (1, "on begin".to_owned()),
        (2, format!("end 0 {begin} {begin}")),
        (3, "effect".into()),
        (3, "on heal".into()),
        (32, "end 0 4096 0".into()),
        (41, "effect".into()),
        (41, "on damage".into()),
        (62, format!("end 0 {group} {group}")),
        (62, "end 0 4096 0".into()),
        (63, "on end".into()),
    ];
    assert_eq!(rows, expected);
    let own = b.instance_uid(id);
    let casts = b.trace().unwrap().iter().filter_map(|r| match r.event {
        Event::Cast {
            uid,
            target: 0,
            cooldown,
            ..
        } if uid == own => Some((r.frame - FROM, cooldown)),
        _ => None,
    });
    // The group starts after its first child, with its own cooldown still to come (3069038-3069074).
    let second = 1 << 32;
    let expected = [(0, ENDLESS), (0, 0), (2, second), (32, second)];
    assert_eq!(casts.collect::<Vec<_>>(), expected);
    let abilities: Vec<_> = b.unit(id).parts[first..]
        .iter()
        .map(|a| b.ability(a))
        .collect();
    assert!(abilities.iter().all(|a| !a.cast.active
        && a.behaviours.iter().all(|hook| {
            !hook
                .own
                .as_ref()
                .read()
                .downcast_ref::<Armed>()
                .is_some_and(|v| v.0)
        })));
    // ResetCooldown(false) of every child with the end of the group (seq 93619-93621).
    let ready = abilities[..3]
        .iter()
        .all(|a| a.cooldown.remaining == Fp::from(0));
    assert!(ready);
}

/// A child that another reason ends takes the group with it only without `_alwaysNext` (30698A4), and
/// nothing comes of either any more but the buff after the last child.
#[test]
fn an_interrupted_child_ends_the_group_by_its_flag() {
    for (at, frames) in [(0, 0), (1, 2), (2, 35)] {
        for always_next in [true, false] {
            let (mut b, id, first) = with_group(stand(), always_next, vec![]);
            let group = ComponentKey(first + 3);
            assert!(b.direct(id, group, true));
            run_for(&mut b, frames);
            assert_eq!(remaining(&b, id, group), 3 - at);
            let rows = rows_of(&mut b, id, |b| b.cut(id, ComponentKey(first + at)));
            let ends = texts(&rows)
                .iter()
                .filter(|row| row.starts_with("end 1"))
                .count();
            let goes_on = always_next && at < 2;
            assert_eq!(b.part(id, group.0).cast.active, goes_on);
            // The last child ends a group that always goes on as if it had ended itself.
            assert_eq!(ends, if always_next { 1 } else { 2 });
            let later = rows_of(&mut b, id, |b| run_for(b, 70));
            if !goes_on {
                let after: &[&str] = if at == 2 { &["on end"] } else { &[] };
                assert_eq!(texts(&later), after);
            }
            let abilities = b.unit(id).parts[first..].iter().map(|a| b.ability(a));
            assert!(abilities.into_iter().all(|a| !a.cast.active));
        }
    }
}

/// An animated action needs an owner that is alive (268DCA0), as it does not `_allowNoTarget`. A group
/// whose first child is refused is so itself and starts nothing (306903C); one whose next child is
/// ends as interrupted (3069AFC).
#[test]
fn a_refused_child_refuses_or_ends_the_group() {
    let (mut b, id, first) = with_group(vec![acts("heal", None, &[])], true, vec![]);
    b.unit_mut(id).hp = Fp::from(0);
    let rows = rows_of(&mut b, id, |b| {
        assert!(!b.direct(id, ComponentKey(first + 1), true));
    });
    assert_eq!(rows, []);
    // Without `_useCastResult` the node goes on whatever becomes of its cast.
    let trigger = trigger(ComponentKey(first + 1), true);
    assert!(run(&mut b, id, 0, &[trigger]));
    let mut abilities = b.unit(id).parts[first..].iter().map(|a| b.ability(a));
    assert!(abilities.all(|a| !a.cast.active && a.cooldown.remaining == Fp::from(0)));
    assert_eq!(rows_of(&mut b, id, |b| run_for(b, 40)), []);

    let (mut b, id, first) = with_group(stand(), true, vec![]);
    assert!(b.direct(id, ComponentKey(first + 3), true));
    run_for(&mut b, 1);
    b.unit_mut(id).hp = Fp::from(0);
    let rows = rows_of(&mut b, id, |b| run_for(b, 1));
    let reasons: Vec<_> = texts(&rows).iter().map(|row| row[..5].to_owned()).collect();
    assert_eq!(reasons, ["end 1", "end 0"]);
    assert_eq!(rows_of(&mut b, id, |b| run_for(b, 70)), []);
}

/// 268D9C0: a cast on a target asks whether the ability is ready, before it drops the cast that runs. That
/// of an ActiveBuffAbility is not as long as it has an effect (303B484), here without an end. A direct one
/// does not ask (268DC1C).
#[test]
fn only_a_cast_on_a_target_asks_whether_the_ability_is_ready() {
    let (mut b, id, first) = with_group(vec![gives("one")], true, vec![]);
    let mut cast = |directly, frames| {
        let ability = ComponentKey(first);
        let node = trigger(ability, directly);
        let rows = rows_of(&mut b, id, |b| {
            assert!(run(b, id, 0, &[node.clone(), node]));
            run_for(b, frames);
        });
        let count = |text| texts(&rows).iter().filter(|row| **row == text).count();
        [count("to itself"), count("on one")]
    };
    assert_eq!(cast(false, 5), [1, 1]);
    assert_eq!(cast(false, 5), [0, 0]);
    // The second one drops the first.
    assert_eq!(cast(true, 5), [0, 1]);
}

/// The end of a group touches no other ability of the unit: another common one gives its buff and ends,
/// and so does another group.
#[test]
fn another_ability_goes_on_without_the_group() {
    let others = vec![acts("other", Some(0.28), &["after"])];
    let (mut b, id, first) = with_group(stand(), false, others);
    for ability in [first + 3, first + 4] {
        assert!(b.direct(id, ComponentKey(ability), true));
    }
    run_for(&mut b, 1);
    b.cut(id, ComponentKey(first));
    let rows = rows_of(&mut b, id, |b| run_for(b, 70));
    assert_eq!(
        rows,
        [
            (10, "effect".to_owned()),
            (10, "on other".into()),
            (30, "end 0 4096 0".into()),
            (31, "on after".into())
        ]
    );
}

/// The attack of a unit goes on as if there were no group, whether that ends or is cancelled: its state
/// hears of no common ability (2B74010).
#[test]
fn an_attack_goes_on_without_the_group() {
    let mut first = 0;
    let (mut b, _, rangers) = edited_neighbours(|run| {
        let combat = &mut run.squad[1].combat;
        for ability in &mut combat.abilities {
            if let Some(ranged) = ability.class.concrete().downcast_ref::<Ranged<Plain>>() {
                let mut ranged = Ranged {
                    base: ranged.base.clone(),
                    own: ranged.own.clone(),
                    kind: Plain,
                };
                ranged.base.base.escape = Fp::from(1);
                ability.class = Arc::new(ranged);
            }
        }
        first = combat.abilities.len();
        let children = vec![gives("one"), gives("two")];
        let group = group(first, &children, false);
        combat.abilities.extend(children);
        combat.abilities.push(group);
        combat.commons = (first..first + 3).map(ComponentKey).collect();
    });
    let casts = |b: &BattleController| {
        let trace = b.trace().unwrap().iter();
        let own = b.instance_uid(rangers);
        trace
            .filter(|r| matches!(r.event, Event::Cast { uid, .. } if uid == own))
            .count()
    };
    advance_until(&mut b, |b| casts(b) == 2);
    let fight = |casts: bool, cancels: bool| {
        let mut b = b.clone();
        let from = b.trace().unwrap().len();
        for round in 0..40 {
            // Without a target it stays in ATTACK for the time of its last attack.
            if round == 20 {
                let enemies: Vec<_> = b.enemies().map(|(id, _)| id).collect();
                for enemy in enemies {
                    b.finish_me(enemy, Reason::HpZero);
                }
            }
            if casts {
                assert!(b.direct(rangers, ComponentKey(first + 2), true));
            }
            run_for(&mut b, 1);
            if cancels {
                b.cut(rangers, ComponentKey(first + 1));
            }
            run_for(&mut b, 4);
        }
        let rows = b.trace().unwrap()[from..].iter();
        let rows = rows.filter(|r| {
            let state = matches!(r.event, Event::UnitState { .. });
            // The group and its children have no target.
            state
                || matches!(
                    r.event,
                    Event::Cast { target: 1.., .. } | Event::Modify { target_type: 0, .. }
                )
        });
        rows.map(|r| format!("{} {:?}", r.frame, r.event))
            .collect::<Vec<_>>()
    };
    let alone = fight(false, false);
    // It attacks on, and is idle a second after the last one.
    assert!(alone.iter().any(|row| row.contains("Cast")));
    assert!(alone.iter().any(|row| row.contains("from: 2, to: 1")));
    assert_eq!(fight(true, false), alone);
    assert_eq!(fight(true, true), alone);
}

/// A unit that leaves in any child takes the group with it: its casts end without a row, an effect or a
/// next child, then and later (100-p57-death, seq 142246 on).
#[test]
fn a_unit_that_leaves_drops_its_group() {
    for frames in [0, 1, 2, 10, 35, 50] {
        for reason in [Reason::Withdraw, Reason::HpZero] {
            let (mut b, id, first) = with_group(stand(), true, vec![]);
            assert!(b.direct(id, ComponentKey(first + 3), true));
            run_for(&mut b, frames);
            let rows = rows_of(&mut b, id, |b| {
                b.finish_me(id, reason);
                run_for(b, 80);
            });
            let known = |row: &&str| row.starts_with("off ") || row.contains("->");
            assert!(
                !rows.is_empty() && texts(&rows).iter().all(known),
                "{rows:?}"
            );
        }
    }
}

/// The finish list of a buff of a unit that leaves can still cast: an ActiveBuffAbility is accepted,
/// an animated action not, and either way nothing comes of it (100-p57-death, seq 142211-142245).
#[test]
fn a_trigger_on_a_unit_that_leaves_comes_to_nothing() {
    for (children, accepted) in [(stand(), true), (vec![acts("heal", None, &[])], false)] {
        for reason in [Reason::Withdraw, Reason::HpZero] {
            let count = children.len();
            let (mut b, id, first) = with_group(children.clone(), true, vec![]);
            let trigger = trigger(ComponentKey(first + count), true);
            let ends = passive("ends", BuffEvent::BuffFinish, vec![trigger, create("next")]);
            b.put(id, None, ends);
            let mut dying = b.clone();
            dying.unit_mut(id).hp = Fp::from(0);
            let casts = dying.direct(id, ComponentKey(first + count), true);
            assert_eq!(casts, accepted);
            let rows = rows_of(&mut b, id, |b| {
                b.finish_me(id, reason);
                run_for(b, 80);
            });
            let rows: Vec<_> = texts(&rows)
                .into_iter()
                .filter(|row| !row.contains("->"))
                .collect();
            assert_eq!(rows.iter().filter(|row| **row == "off ends").count(), 1);
            assert!(
                rows.iter()
                    .all(|row| row.starts_with("off ") || *row == "on next")
            );
        }
    }
}

/// A cast of a group that still casts starts with its first child again, and the child that ran goes on
/// with the group: its end is that of the child at that place (3068F84, 30698C4).
#[test]
fn a_group_that_casts_can_start_again() {
    let (mut b, id, first) = with_group(stand(), true, vec![]);
    let group = ComponentKey(first + 3);
    assert!(b.direct(id, group, true));
    run_for(&mut b, 10);
    assert!(b.direct(id, group, true));
    let casts = |b: &BattleController| {
        let abilities = b.unit(id).parts[first..first + 3]
            .iter()
            .map(|a| b.ability(a));
        abilities.map(|a| a.cast.active).collect::<Vec<_>>()
    };
    assert_eq!(casts(&b), [true, true, false]);
    assert_eq!(remaining(&b, id, group), 3);
    run_for(&mut b, 2);
    // The first child has started the second again.
    assert_eq!(casts(&b), [false, true, false]);
    run_for(&mut b, 70);
    assert_eq!(casts(&b), [false; 3]);
    assert!(!b.part(id, group.0).cast.active);

    // An ability of its own drops the cast that runs, and nothing comes of that (268AEE8).
    let rows = rows_of(&mut b, id, |b| {
        for _ in 0..2 {
            assert!(b.direct(id, ComponentKey(first + 1), true));
            run_for(b, 10);
        }
        run_for(b, 40);
    });
    let ends = texts(&rows)
        .into_iter()
        .filter(|row| row.starts_with("end"));
    assert_eq!(ends.count(), 1);
}

/// ResetCooldown 3069DE4 with `_alsoResetSubAbilityCooldown`: the cast of the group starts the timer of
/// each child again, here that of a child whose effect of 0.5 s still lasts, and the buff after it waits
/// for that.
#[test]
fn a_group_that_starts_again_renews_the_timers_of_its_children() {
    let short = plain("short").lasts(0.5);
    let children = vec![
        acts("first", None, &[]),
        buffs(short, &["after"]),
        acts("last", None, &[]),
    ];
    let (b, id, first) = with_group(children, true, vec![]);
    let group = ComponentKey(first + 3);
    let after = |again: bool| {
        let mut b = b.clone();
        assert!(b.direct(id, group, true));
        let rows = rows_of(&mut b, id, |b| {
            run_for(b, 40);
            assert!(!again || b.direct(id, group, true));
            run_for(b, 20);
        });
        rows.iter().find(|(_, row)| row == "on after").unwrap().0
    };
    // Its spell comes with frame 31, and the group starts again with frame 40.
    assert_eq!([after(false), after(true)], [31 + 15, 40 + 15]);
}

/// 268A6D8: resetting a timer does not ask the ability for a new period, even for a child.
#[test]
fn starting_a_group_restarts_existing_periods_until_an_explicit_reset() {
    let (mut b, id, first) = with_group(stand(), true, vec![]);
    let group = b.unit(id).parts[first + 3].clone();
    let child = b.unit(id).parts[first + 1].clone();
    for (a, period) in [(&group, 7), (&child, 5)] {
        b.update_cooldown(a, Fp::from(period), false, false);
    }
    assert!(b.cast_direct(&group, None, true));
    for (a, period) in [(&child, 5), (&group, 7)] {
        let period = Fp::from(period);
        assert_eq!(b.ability(a).cooldown.remaining, period);
        b.reset_cooldown(a, false);
        assert_eq!(b.ability(a).cooldown.period, period);
        assert!(b.ability(a).cooldown.ready());
        b.reset(a);
        assert_eq!(b.ability(a).cooldown.period, b.cooldown(a));
    }
}

/// 268ABBC resets the group's own timer, not the children that ResetCooldown would visit.
#[test]
fn finishing_a_group_restarts_only_its_current_period() {
    let (mut b, id, first) = with_group(stand(), true, vec![]);
    let group = b.unit(id).parts[first + 3].clone();
    let child = b.unit(id).parts[first + 1].clone();
    assert!(b.cast_direct(&group, None, true));
    b.update_cooldown(&group, Fp::from(7), false, false);
    b.update_cooldown(&child, Fp::from(5), true, false);
    let reason = crate::entity::FinishReason::Interrupted;
    b.end_cooldown(&group, reason, true);
    for (a, period) in [(&child, 5), (&group, 7)] {
        let timer = &b.ability(a).cooldown;
        assert_eq!(
            (timer.period, timer.remaining),
            (Fp::from(period), Fp::from(period))
        );
    }
    // In a full finish this group's explicit `clear` runs first and leaves each child ready.
    b.update_cooldown(&group, Fp::from(7), false, false);
    assert!(b.finish_cast(&group, reason, true));
    assert_eq!(b.ability(&child).cooldown.remaining, Fp::from(0));
    assert_eq!(b.ability(&group).cooldown.remaining, Fp::from(7));
}

/// 306AE3C: a change of the attack time does not reach an ability that lasts as long as its clip.
#[test]
fn a_group_keeps_its_time_whatever_the_attack_speed() {
    let mut children = stand();
    // Not a second, which no rounding would touch.
    let action = children[1]
        .class
        .concrete()
        .downcast_ref::<action::ToOwner>()
        .unwrap();
    let mut base = action.base.clone();
    base.period = 0.7;
    children[1].class = Arc::new(action::ToOwner {
        base,
        actions: action.actions.clone(),
    });
    let (mut b, id, first) = with_group(children, true, vec![]);
    let mut other = b.clone();
    let ends = [&mut b, &mut other].map(|b| {
        assert!(b.direct(id, ComponentKey(first + 3), true));
        run_for(b, 10);
        b
    });
    let [plain, faster] = ends;
    let speed = buff("speed", &[(Attribute::AttackSpeed, Op::Addition, 77.)]);
    faster.add_buff(id, None, speed).unwrap();
    let [plain, mut faster] = [plain, faster].map(|b| rows_of(b, id, |b| run_for(b, 70)));
    faster.retain(|(_, row)| row != "on speed");
    assert_eq!(plain, faster);
}

/// Each node that is new with the group, as the first of a list and behind one that returns false: it
/// does what it does and lets the list go on, or nothing at all.
#[test]
fn a_node_acts_only_if_the_list_reaches_it() {
    let others = vec![acts("other", Some(0.28), &[])];
    let (mut b, id, first) = with_group(stand(), true, others);
    let (ability, uid) = (ComponentKey(first + 4), b.instance_uid(id));
    fill(&mut b, id);
    b.unit_mut(id).hp = b.unit(id).max_hp();
    let outer = b.put(id, Some(id), plain("outer"));
    let derived = b.put(id, Some(id), plain("derived"));
    b.derive(
        BuffId {
            target: id,
            uid: derived,
        },
        BuffId {
            target: id,
            uid: outer,
        },
        true,
    );
    let mode = |mode, then: &str| if_mode(mode, vec![create(then)], vec![create("otherwise")]);
    let created = |key| vec![format!("on {key}")];
    let state = b.character(id).state();
    for (node, does) in [
        (trigger(ability, true), vec!["cast".to_owned()]),
        (
            trigger(ability, true).but("_triggerHostAbility", true.into()),
            vec!["cast".to_owned()],
        ),
        (
            trigger(ability, false),
            vec!["cast".into(), "to itself".into()],
        ),
        (
            derive(new("new", BuffEvent::BuffStart, vec![])),
            created("new"),
        ),
        (finish_derived(), vec!["off derived".into()]),
        (clear_all(&["outer"]), vec!["off derived".into()]),
        (interrupt(), vec![]),
        (rally(), vec![]),
        (clear_sp(), vec!["no sp".into()]),
        (switch_mode(Some(1), true), vec![]),
        (show_sp(), vec![]),
        (mode(0, "then"), created("then")),
        (mode(1, "then"), created("otherwise")),
    ] {
        let fails = if_mode(0, vec![if_not()], vec![if_not()]);
        for (reached, before) in [(true, always_next()), (false, fails)] {
            let mut b = b.clone();
            let from = b.trace().unwrap().len();
            let nodes = [before, node.clone(), create("after")];
            assert_eq!(run(&mut b, id, outer, &nodes), reached, "{node:?}");
            let rows = rows(&b, uid, from);
            let mut done: Vec<_> = texts(&rows).into_iter().map(|row| row.to_owned()).collect();
            if b.part(id, ability.0).cast.active {
                done.push("cast".into());
            }
            if b.unit(id).sp.value() == Fp::from(0) {
                done.push("no sp".into());
            }
            assert_eq!(b.character(id).state(), state);
            let mut expected = Vec::new();
            if reached {
                expected.extend(does.iter().cloned());
                let at = does
                    .iter()
                    .filter(|row| row.contains(' ') && *row != "no sp")
                    .count();
                expected.insert(at, "on after".into());
            }
            for row in &mut done {
                if row.starts_with("hp ") {
                    row.truncate(2);
                }
            }
            done.sort();
            expected.sort();
            assert_eq!(done, expected, "{node:?}");
        }
    }
}

/// 322E594: the attack of the source by the scale, with what its buffs do to a hit, on every enemy there;
/// true even if there is no one, and false without a source.
#[test]
fn an_area_hits_everyone_in_it() {
    let (mut b, spot, enemy) = held();
    let twice = passive("twice", BuffEvent::CalculateDamage, vec![atk_scale(2.)]);
    b.put(spot, None, twice);
    let run = |b: &mut BattleController, source| {
        let buff = b.put(spot, source, plain("around"));
        let from = b.trace().unwrap().len();
        let result = run(b, spot, buff, &[area(0.25)]);
        let rows = b.trace().unwrap()[from..].iter();
        let hits = rows.filter_map(|r| match r.event {
            Event::Modify {
                uid,
                source,
                target_type: 0,
                amount,
                ..
            } => Some((uid, source, amount)),
            _ => None,
        });
        (hits.collect::<Vec<_>>(), result)
    };
    let info = AttackInfo::new(b.unit(spot).atk(), DamageType::Arts, Fp::from_float(0.5));
    let amount = b.unit(enemy).calculate(&info, None);
    let hit = (
        b.instance_uid(enemy),
        b.instance_uid(spot),
        amount.raw_value(),
    );
    assert_eq!(run(&mut b, None), (vec![], false));
    assert_eq!(run(&mut b, Some(spot)), (vec![hit], true));
    // 2AAB6E4 keeps table order even for a dead entry; 27A9F3C leaves its HP untouched.
    let route = b.stage().routes.level[2].clone().unwrap();
    let next = b
        .spawn_with_route(
            scheduler::MAIN,
            super::ability_tests::SLIME,
            route,
            &Default::default(),
        )
        .unwrap();
    let center = b.character(spot).tile.center();
    b.set_position(next, center);
    b.set_position(enemy, center);
    let mut second = hit;
    second.0 = b.instance_uid(next);
    b.finish_me(enemy, Reason::HpZero);
    let left = b.unit(enemy).hp;
    let before = b.unit(next).hp;
    assert_eq!(run(&mut b, Some(spot)), (vec![hit, second], true));
    assert_eq!(b.unit(enemy).hp, left);
    assert_eq!(b.unit(next).hp, before - amount);
}

/// 322EE34 and 2AAB6E4: a target is in the range by its tile. The old query took whoever's body reached into
/// it. The text `range_id` of the board replaces `_rangeId` (322ED98), and an unknown range has no one.
#[test]
fn an_area_takes_those_whose_tile_is_in_its_range() {
    let hits = |x: f32, range: Option<&str>| {
        let (mut b, spot, enemy) = held();
        let (col, row) = b.character(spot).tile.center();
        b.set_position(enemy, (col + x, row));
        let mut node = area(0.25);
        if let Some(range) = range {
            node = node.says("range_id", range);
        }
        let buff = b.put(spot, Some(spot), plain("around"));
        let before = b.unit(enemy).hp;
        assert!(run(&mut b, spot, buff, &[node]));
        b.unit(enemy).hp < before
    };
    assert!(hits(1.45, None));
    assert!(!hits(1.55, None));
    assert!(!hits(1.45, Some("0-1")));
    assert!(hits(0.45, Some("0-1")));
    assert!(hits(-1.45, Some("x-4")));
    assert!(!hits(0., Some("no-range")));
}

/// 2741ABC and 2741E60: as the end of a buff is marked, those end that it has derived. Each finishes
/// later, and a new buff first lets the ones that have ended finish (274D540). One of them that ends alone
/// leaves it, and FinishDerivedBuff ends them without it.
#[test]
fn derived_buffs_end_with_their_parent_and_alone() {
    let (mut b, id, _) = with_group(stand(), true, vec![]);
    let nested =
        |key: &str, finish: &str| derive(new(key, BuffEvent::BuffFinish, vec![create(finish)]));
    let start = vec![nested("one", "one_ends"), nested("two", "two_ends")];
    let lists = [
        (BuffEvent::BuffStart, start),
        (BuffEvent::BuffFinish, vec![create("parent_ends")]),
    ];
    let uid = b.put(id, Some(id), with(buff("parent", &[]), &lists));
    let ends = |b: &mut BattleController, act: &dyn Fn(&mut BattleController)| {
        let rows = rows_of(b, id, |b| {
            act(b);
            run_for(b, 1);
        });
        texts(&rows)
            .into_iter()
            .map(|row| row.to_owned())
            .collect::<Vec<_>>()
    };
    let with = ends(&mut b.clone(), &|b| {
        assert!(b.end_buff(id, uid));
        assert!(!b.remove_buff_by_key(id, "one"));
    });
    assert_eq!(
        with,
        [
            "off parent",
            "off one",
            "off two",
            "on parent_ends",
            "on one_ends",
            "on two_ends"
        ]
    );
    let mut alone = b.clone();
    let one = ends(&mut alone, &|b| {
        assert!(b.remove_buff_by_key(id, "one"));
    });
    assert_eq!(one, ["off one", "on one_ends"]);
    let nodes = ends(&mut alone, &|b| {
        assert!(run(b, id, uid, &[finish_derived()]));
        assert!(run(b, id, uid, &[finish_derived()]));
    });
    assert_eq!(nodes, ["off two", "on two_ends"]);
    assert!(
        alone
            .unit(id)
            .buffs
            .iter()
            .any(|buff| buff.data.key == "parent")
    );

    // Of a unit that leaves, each ends once, and with the parent. What comes of it has no end.
    let leaves = ends(&mut b, &|b| b.finish_me(id, Reason::Withdraw));
    assert_eq!(
        leaves,
        [
            "1 -> -1",
            "off parent",
            "off one",
            "off two",
            "on one_ends",
            "on two_ends",
            "on parent_ends"
        ]
    );
}

/// The walk of an event passes the buffs that ended in it (2761588): one that another ends with
/// FinishDerivedBuff does not hear of the attempt, as `kazema_tr` does to hers.
#[test]
fn a_derived_buff_that_ends_in_a_walk_does_not_hear_of_its_event() {
    for ends in [true, false] {
        let (mut b, id, _) = with_group(stand(), true, vec![]);
        let event = BuffEvent::BeforeTrySetHpZero;
        let mut hears = new("one", event, vec![create("heard")]);
        hears.grouped = true;
        let node = match ends {
            true => finish_derived(),
            false => always_next(),
        };
        let lists = [
            (BuffEvent::BuffStart, vec![derive(hears)]),
            (event, vec![node]),
        ];
        b.put(id, Some(id), with(buff("parent", &[]), &lists));
        let rows = rows_of(&mut b, id, |b| {
            struck(b, None, id, Fp::from(100_000), DamageType::Physical);
        });
        assert_eq!(texts(&rows).contains(&"on heard"), !ends);
        assert_eq!(texts(&rows)[0] == "off one", ends);
    }
}

/// A buff in the group "g".
fn grouped(key: &str, priority: i32, modifiers: &[(Attribute, Op, f32)]) -> AbilityBuff {
    let mut passive = plain(key).like(buff(key, modifiers));
    let data = passive.edit();
    (data.named, data.priority) = (Some("g".into()), Some(priority));
    passive
}

/// 2741ABC-D8: the next one of a group acts only once what the one before has derived is gone.
#[test]
fn what_a_buff_has_derived_goes_before_the_next_of_its_group_acts() {
    let (mut b, id, _) = with_group(stand(), true, vec![]);
    let first = b.put(id, Some(id), grouped("first", 1, &[]));
    let max = [(Attribute::MaxHp, Op::FinalScaler, 2.)];
    let twice = plain("twice").like(buff("twice", &max));
    let twice = b.put(id, Some(id), twice);
    b.derive(
        BuffId {
            target: id,
            uid: twice,
        },
        BuffId {
            target: id,
            uid: first,
        },
        true,
    );
    let more = [(Attribute::MaxHp, Op::Addition, 1000.)];
    b.put(id, Some(id), grouped("next", 0, &more));

    let (from, max) = (b.trace().unwrap().len(), b.unit(id).max_hp());
    assert!(b.end_buff(id, first));
    let rows = b.trace().unwrap()[from..].iter();
    let written: Vec<_> = rows
        .filter_map(|r| match r.event {
            Event::Hp { after, .. } => Some(Fp::from_raw(after)),
            _ => None,
        })
        .collect();
    let base = max / Fp::from(2);
    assert_eq!(written, [base, base + Fp::from(1000)]);
}

/// 275B1DC-E4: none that waits in a group acts while a clear goes over it. One that is kept waits until
/// its own group is updated again. An ended one at the head of the list brings that with the next sweep,
/// as the clear never takes it out (274C03C, 274DA70), and any other one does not.
#[test]
fn a_clear_lets_none_that_waits_act() {
    let (mut b, id, _) = with_group(stand(), true, vec![]);
    let more = [(Attribute::MaxHp, Op::Addition, 1000.)];
    b.clear_buffs(id);
    let mut leads = b.clone();
    b.put(id, Some(id), plain("leads"));
    for b in [&mut b, &mut leads] {
        b.put(id, Some(id), grouped("first", 1, &[]));
        b.put(id, Some(id), grouped("waits", 0, &more));
    }
    let (from, max) = (b.trace().unwrap().len(), b.unit(id).max_hp());
    let mut kept = b.clone();
    b.clear_buffs(id);
    let mut rows = b.trace().unwrap()[from..].iter();
    assert!(!rows.any(|r| matches!(r.event, Event::Hp { .. })));

    kept.clear_buffs_but(id, &["waits".into()], false);
    kept.put(id, Some(id), plain("other"));
    assert_eq!(kept.unit(id).max_hp(), max);
    kept.put(id, Some(id), grouped("last", -1, &[]));
    assert_eq!(kept.unit(id).max_hp(), max + Fp::from(1000));

    leads.clear_buffs_but(id, &["waits".into()], false);
    assert_eq!(leads.unit(id).max_hp(), max);
    leads.put(id, Some(id), plain("other"));
    assert_eq!(leads.unit(id).max_hp(), max + Fp::from(1000));
}

/// 275A30C and 2744500: each buff of a unit that leaves has its finish before the next one goes, so the
/// finish of the first still has the attack that the second gives.
#[test]
fn the_finish_of_a_buff_of_a_unit_that_leaves_has_what_the_later_ones_give() {
    let (mut b, croissant, rangers) = neighbours();
    let mut first = plain("first");
    first.edit().template = strikes(BuffEvent::BuffFinish, Some(rangers), 1.);
    b.put(croissant, Some(croissant), first);
    let more = |attribute| (attribute, Op::Addition, 1000.);
    let strong = buff("strong", &[more(Attribute::Atk), more(Attribute::MaxHp)]);
    let strong = plain("strong").like(strong);
    b.put(croissant, Some(croissant), strong);
    let info = AttackInfo::new(b.unit(croissant).atk(), DamageType::Arts, Fp::from(1));
    let hit = b.unit(rangers).calculate(&info, None);
    let (from, other) = (b.trace().unwrap().len(), b.instance_uid(rangers));
    let own = b.instance_uid(croissant);
    b.finish_me(croissant, Reason::Withdraw);
    let rows = b.trace().unwrap()[from..].iter();
    let hits: Vec<_> = rows
        .filter_map(|r| match r.event {
            Event::Modify {
                target_type: 0,
                uid,
                amount,
                ..
            } if uid == other => Some(Fp::from_raw(amount)),
            _ => None,
        })
        .collect();
    assert_eq!(hits, [hit]);
    // SetHpInternal 27BD47C writes no HP of a unit that is not alive, whose maximum goes back all the same.
    let mut rows = b.trace().unwrap()[from..].iter();
    assert!(!rows.any(|r| matches!(r.event, Event::Hp { uid, .. } if uid == own)));
}

/// 275AB90 in the order of addition, each with its finish list before the next one ends. What those lists
/// bring goes at last without an end of its own, unless its key is kept too (275B480-574): it is not yet
/// in the walk, whose copy is older. The kept ones are those with a key of the list, however many (seq
/// 87642-87657).
#[test]
fn a_clear_ends_each_buff_that_is_not_kept() {
    let (mut b, id, _) = with_group(stand(), true, vec![]);
    let own = uids(&b, id);
    for key in ["a", "keep", "b"] {
        let mut listed = passive(
            key,
            BuffEvent::BuffFinish,
            vec![create(&format!("{key}_ends"))],
        );
        listed.edit().alone = true;
        b.put(id, None, listed);
    }
    let rows = rows_of(&mut b, id, |b| {
        assert!(run(b, id, 0, &[clear_all(&["keep", "b_ends"])]));
    });
    let rows = texts(&rows);
    assert_eq!(
        rows[own.len()..],
        ["off a", "on a_ends", "off b", "on b_ends"]
    );
    let keys: Vec<_> = b
        .unit(id)
        .buffs
        .iter()
        .map(|buff| buff.data.key.clone())
        .collect();
    assert_eq!(keys, ["keep", "b_ends"]);
}

#[test]
fn a_board_mode_that_is_missing_or_current_is_a_successful_no_op() {
    let (mut b, id, _) = neighbours();
    let switch = switch_mode(Some(1), true).but("_loadModeFromBlackboard", json!(true));
    for mode in [-1., 0., 999.] {
        let before = b.trace().unwrap().len();
        assert!(run(&mut b, id, 0, &[switch.clone().with("mode", mode)]));
        assert_eq!(b.unit(id).mode_index(), 0);
        let [row] = &b.trace().unwrap()[before..] else {
            panic!("more than the node itself")
        };
        assert!(matches!(row.event, Event::Node { result: 1, .. }));
        assert!(b.game().unwrap().checked_result().unwrap().is_none());
    }
    assert!(run(&mut b, id, 0, &[switch])); // No entry: use the field, not the last board.
    assert_eq!(b.unit(id).mode_index(), 1);
}

/// Unit.OnSwitchMode 2BCEE24: with `_restartFSM` the state ends and starts again, once the mode has
/// changed (100-p57-k F1069.3 in IDLE). ATTACK needs a target again and is IDLE without one (2B733B8);
/// the born time and the stun start again. A switch to the current mode does nothing at all.
#[test]
fn a_switch_can_start_the_state_again() {
    let states = |b: &mut BattleController, id, nodes: &[Act]| {
        let rows = rows_of(b, id, |b| assert!(run(b, id, 0, nodes)));
        let rows = texts(&rows).into_iter();
        rows.filter(|row| row.contains("->"))
            .map(|row| row.to_owned())
            .collect::<Vec<_>>()
    };
    let (battle, croissant, _) = neighbours();
    let mut idle = battle.clone();
    advance_until(&mut idle, |b| b.character(croissant).state() == IDLE);
    assert_eq!(
        states(&mut idle.clone(), croissant, &[switch_mode(Some(1), true)]),
        ["1 -> -1", "-1 -> 1"]
    );
    assert!(states(&mut idle.clone(), croissant, &[switch_mode(Some(1), false)]).is_empty());
    assert!(states(&mut idle, croissant, &[switch_mode(Some(0), true)]).is_empty());

    let mut stunned = battle.clone();
    stunned.add_buff(croissant, None, stunning()).unwrap();
    run_for(&mut stunned, 1);
    let state = Character::STUN;
    let again = [format!("{state} -> -1"), format!("-1 -> {state}")];
    assert_eq!(
        states(&mut stunned, croissant, &[switch_mode(Some(1), true)]),
        again
    );

    let mut attack = battle;
    advance_until(&mut attack, |b| {
        let unit = b.unit(croissant);
        let mut slots = unit.modes[unit.mode].ordered();
        b.character(croissant).state() == Character::ATTACK
            && slots.any(|ability| b.ability(ability).cast.active)
    });
    let mut alone = attack.clone();
    let modes = &attack.unit(croissant).modes;
    let first = modes[0].trigger.clone().unwrap();
    let second = modes[1].trigger.clone().unwrap();
    assert_ne!(first, second);
    assert!(attack.trigger_target(&first).is_some());
    assert!(attack.trigger_target(&second).is_none());
    let rows = states(&mut attack, croissant, &[switch_mode(Some(1), true)]);
    assert_eq!(rows, ["2 -> -1", "-1 -> 2", "2 -> 1"]);
    let casts = |b: &BattleController| {
        let unit = b.unit(croissant);
        let mut slots = unit.modes[unit.mode].ordered();
        slots.any(|ability| {
            let ability = b.ability(ability);
            ability.cast.active && ability.cast.first
        })
    };
    assert!(!casts(&attack));
    assert!(attack.trigger_target(&second).is_none());
    // Re-enter the old mode once its search is due. Its previous target still locks.
    advance_until(&mut attack, |b| {
        casts(b) && b.fixed_frame_cnt() >= b.trigger(&first).ticker.next
    });
    assert!(attack.trigger_target(&first).is_some());
    let rows = states(&mut attack, croissant, &[switch_mode(Some(0), true)]);
    assert_eq!(rows, ["2 -> -1", "-1 -> 2"]);
    assert!(casts(&attack));
    let enemies: Vec<_> = alone.enemies().map(|(id, _)| id).collect();
    for enemy in enemies {
        alone.finish_me(enemy, Reason::HpZero);
    }
    let rows = states(&mut alone, croissant, &[switch_mode(Some(1), true)]);
    assert_eq!(rows, ["2 -> -1", "-1 -> 2", "2 -> 1"]);
    assert!(!casts(&alone));
}

/// AttackState.OnExit 2B73C34 ends the attack that stands in for that of the mode, which the change of
/// the mode itself leaves alone.
#[test]
fn a_restart_ends_the_attack_of_a_replacement() {
    let mut extra = ComponentKey(0);
    let (mut b, croissant, _) = edited_neighbours(|run| {
        let combat = &mut run.squad[0].combat;
        extra = ComponentKey(combat.abilities.len());
        let own = combat.modes[0].attack.unwrap();
        combat.assigned.push((extra, combat.modes[0].data.clone()));
        combat.abilities.push(combat.abilities[own.0].clone());
    });
    b.register_replacement(
        croissant,
        Replaced {
            by: crate::entity::Registrant::Talent(0),
            cancel_on_miss: false,
            ability: b.unit(croissant).parts[extra.0].clone(),
            trigger: None,
        },
    );
    advance_until(&mut b, |b| b.part(croissant, extra.0).cast.active);
    for (restart, runs) in [(false, true), (true, false)] {
        let mut b = b.clone();
        let rows = rows_of(&mut b, croissant, |b| {
            assert!(run(b, croissant, 0, &[switch_mode(Some(1), restart)]));
        });
        assert_eq!(b.part(croissant, extra.0).cast.active, runs);
        let ended = texts(&rows).iter().any(|row| row.starts_with("end 1"));
        assert_eq!(ended, restart);
    }
}

/// The born state plays its clip again from the start, and its exit comes that much later (2B5E044).
#[test]
fn a_restart_in_born_takes_the_whole_time_again() {
    let left = |restart: bool| {
        let mut b = alone(CROISSANT, &[], |_| {});
        let id = only(&b);
        run_for(&mut b, 9);
        assert_eq!(b.character(id).state(), Character::BORN);
        if restart {
            assert!(run(&mut b, id, 0, &[switch_mode(Some(1), true)]));
        }
        let from = b.fixed_frame_cnt();
        advance_until(&mut b, |b| b.character(id).state() != Character::BORN);
        b.fixed_frame_cnt() - from
    };
    assert_eq!(left(true), left(false) + 9);
}

/// OnRallyPointLikeReborn: the aura of another operator loses it with its buffs at once and enters it
/// again with the next physics step. A global one takes its buffs off and gives them again at once
/// (307FCF0), even if a clear has ended them before. Its own aura keeps the others.
#[test]
fn a_rally_leaves_and_enters_the_auras() {
    let (mut b, croissant, rangers) = edited_neighbours(|run| {
        for operator in &mut run.squad {
            operator.tags.push("tag".into());
        }
        let op = &mut run.squad[1];
        let key = ComponentKey(op.combat.abilities.len());
        let grants = aura::Grants {
            buffs: vec![plain("global").data].into(),
            own: aura::SelfOption::Default,
            remove: true,
            check: validator("FilterGroupTagTargetValidator", &["tag"], json!({})),
        };
        let part = spec(aura::GlobalAura {
            grants,
            interval: None,
            only_initial: false,
            listen_reborn: true,
            remove_first: false,
            durable: false,
            disappear: false,
            by_key: false,
            include_reborn: false,
            exclude_reborn: false,
        });
        op.combat.abilities.push(part);
        op.combat
            .assigned
            .push((key, super::ability_component_tests::assignment()));
        op.talents
            .push(super::ability_component_tests::talent(key, None, true));
    });
    let rallied = |b: &BattleController, id, clear: bool| {
        let mut b = b.clone();
        if clear {
            assert!(run(&mut b, id, 0, &[clear_all(&[])]));
        }
        let rows = rows_of(&mut b, id, |b| {
            assert!(run(b, id, 0, &[rally()]));
            run_for(b, 2);
        });
        let shown = rows.into_iter().map(|(frame, row)| (frame + FROM, row));
        shown.collect::<Vec<_>>()
    };
    let row = |frame, row: &str| (frame, row.to_owned());
    let (off, on) = (row(700, "off global"), row(700, "on global"));
    let left = row(700, "off moeshd_t_1[aura]");
    let entered = row(701, "on moeshd_t_1[aura]");
    let expected = [left, off.clone(), on.clone(), entered.clone()];
    assert_eq!(rallied(&b, rangers, false), expected);
    assert_eq!(rallied(&b, rangers, true), [on.clone(), entered]);
    assert_eq!(rallied(&b, croissant, false), [off, on]);
    // The rally of the owner leaves its own aura on the other one.
    let rows = rows_of(&mut b, rangers, |b| {
        assert!(run(b, croissant, 0, &[rally()]));
        run_for(b, 2);
    });
    assert_eq!(rows, []);
}

#[test]
fn interrupt_resets_an_idle_cooldown_only_when_ignoring_the_effect_gate() {
    // A heal, unlike an active buff, can be on cooldown without an effect.
    let b = alone(CARDIGAN, &[], |_| {});
    let id = only(&b);
    for (reset, always) in [(true, false), (false, true), (true, true)] {
        let mut b = b.clone();
        let a = b.main_skill(id);
        b.change_cooldown(&a, Fp::from(5), true, false);
        let node = interrupt()
            .but("_resetAbilityCooldown", json!(reset))
            .but("_resetAbilityCooldownIgnoreAffecting", json!(always));
        assert!(!b.skill_affecting(id));
        assert!(run(&mut b, id, 0, &[node]));
        assert_eq!(
            b.ability(&a).cooldown.remaining,
            Fp::from(if always { 0 } else { 5 })
        );
    }
}

#[test]
fn interrupt_can_leave_the_skill_state_without_an_active_effect() {
    for leave in [false, true] {
        let (mut b, id) = super::skill_component_tests::charged();
        b.unit_mut(id)
            .machine
            .enter(crate::entity::Character::SKILL);
        let node = interrupt().but("_switchOutFromSkillState", json!(leave));
        assert!(run(&mut b, id, 0, &[node]));
        assert_eq!(
            b.character(id).state() == crate::entity::Character::SKILL,
            !leave
        );
    }
}

/// 31D7F24 with StopAffect 303B6A8 of the ability of the skill: its buffs go at once, and its SP can
/// come again. Without an effect nothing happens to the skill. ClearCharacterSp 3330C8C leaves no SP
/// and starts the period of the next point again, and no other list or cast hears of either.
#[test]
fn a_skill_can_be_interrupted_and_lose_its_sp() {
    let mut b = alone(CROISSANT, &[], |_| {});
    run_to(&mut b, FROM);
    let id = only(&b);
    let interrupt = [interrupt()];
    fill(&mut b, id);
    let sp = b.unit(id).sp.value();
    let rows = rows_of(&mut b, id, |b| assert!(run(b, id, 0, &interrupt)));
    assert_eq!(rows, []);
    assert_eq!(b.unit(id).sp.value(), sp);

    assert!(!b.use_skill(id)); // Croissant's skill is automatic, not a click.
    assert!(b.automatic_skill(id));
    run_for(&mut b, 5);
    let ability = b.character(id).skill.as_ref().unwrap().ability(b.unit(id));
    let given = b
        .ability(&ability)
        .own
        .get::<ability_buff::Granted>()
        .instances
        .clone();
    assert!(b.affecting(&ability) && !given.is_empty());
    let rows = rows_of(&mut b, id, |b| assert!(run(b, id, 0, &interrupt)));
    assert_eq!(
        texts(&rows)
            .iter()
            .filter(|row| row.starts_with("off "))
            .count(),
        given.len()
    );
    let stopped = b.ability(&ability).own.get::<ability_buff::Granted>();
    assert!(!b.affecting(&ability) && stopped.instances.is_empty());

    fill(&mut b, id);
    for expected in [&[][..], &["unchanged"]] {
        let clear = |b: &mut _| assert!(run(b, id, 0, &[clear_sp()]));
        let rows = rows_of(&mut b, id, clear);
        assert_eq!(texts(&rows), expected);
        assert_eq!(b.unit(id).sp.value(), Fp::from(0));
    }
    run_for(&mut b, 29);
    assert_eq!(b.unit(id).sp.value(), Fp::from(0));
    run_for(&mut b, 2);
    assert_eq!(b.unit(id).sp.value(), Fp::from(1));
}

/// 32F3D04: the mode at the moment of the event, by the first index that names it. The lethal hit of
/// `kazema_tr` takes the other branch in mode 1 (100-p57-k seq 87505-87538, 100-p57-death seq 142211).
#[test]
fn a_branch_follows_the_mode_of_its_moment() {
    let (mut b, croissant, _) = neighbours();
    let branch = |mode| {
        let otherwise = vec![create("otherwise"), if_not()];
        if_mode(mode, vec![create("then")], otherwise)
    };
    let taken = |b: &mut BattleController, mode| {
        let mut result = false;
        let rows = rows_of(b, croissant, |b| {
            result = run(b, croissant, 0, &[branch(mode)])
        });
        (texts(&rows)[0].to_owned(), result)
    };
    let (then, otherwise) = (("on then".into(), true), ("on otherwise".into(), false));
    assert_eq!(taken(&mut b, 1), otherwise);
    assert_eq!(taken(&mut b, 0), then);
    assert!(run(&mut b, croissant, 0, &[switch_mode(Some(1), false)]));
    assert_eq!(taken(&mut b, 1), then);
    let first = b.unit(croissant).combat.modes[0].path_id;
    Arc::make_mut(&mut b.unit_mut(croissant).combat).modes[1].path_id = first;
    assert_eq!(taken(&mut b, 1), otherwise);
    assert_eq!(taken(&mut b, 0), then);
}

/// BuffAfterAffecting 3118B08 waits for the effect of an ActiveBuffAbility, which lasts as long as its
/// longest buff: 1 s, counted from the spell (303C3D0).
#[test]
fn a_buff_after_an_ability_waits_for_its_effect() {
    let short = plain("short").lasts(1.);
    let child = buffs(short, &["after"]);
    let (mut b, id, first) = with_group(vec![child], true, vec![]);
    assert!(b.direct(id, ComponentKey(first), true));
    let rows = rows_of(&mut b, id, |b| run_for(b, 60));
    let on: Vec<_> = rows
        .iter()
        .filter(|(_, row)| row.starts_with("on "))
        .collect();
    assert_eq!(
        on,
        [&(1, "on short".to_owned()), &(31, "on after".to_owned())]
    );
}

/// `kazema[switch2normal]` in 100-p57-k from F1670 on, which the end of her stand-in casts in the state
/// update (seq 166493-166516): the first buff comes with the same frame, and the last child waits for an
/// event that its clip does not have, so that its spell comes a frame before its end, whose cooldown has
/// run out by then (seq 172978, 173098).
#[test]
fn a_group_that_the_end_of_a_buff_casts_starts_in_the_same_frame() {
    let children = vec![
        gives("begin"),
        acts("heal", None, &["audio"]),
        acts("born", Some(f32::INFINITY), &["end"]),
    ];
    let (mut b, id, first) = with_group(children, true, vec![]);
    let trigger = vec![trigger(ComponentKey(first + 3), true)];
    let stand = passive("stand", BuffEvent::BuffFinish, trigger).lasts(0.1);
    b.put(id, Some(id), stand);
    let rows = rows_of(&mut b, id, |b| run_for(b, 80));
    let from = rows[0].0;
    let shown = rows.into_iter().map(|(frame, row)| (frame - from, row));
    let (begin, group) = (ENDLESS - TICK, ENDLESS - 62 * TICK);
    let expected = [
        (0, "off stand".to_owned()),
        (0, "on begin".into()),
        (1, format!("end 0 {begin} {begin}")),
        (2, "effect".into()),
        (2, "on heal".into()),
        (31, "end 0 4096 0".into()),
        (32, "on audio".into()),
        (61, "effect".into()),
        (61, "on born".into()),
        (62, format!("end 0 {group} {group}")),
        (62, "end 0 0 0".into()),
        (63, "on end".into()),
    ];
    assert_eq!(shown.collect::<Vec<_>>(), expected);
}
