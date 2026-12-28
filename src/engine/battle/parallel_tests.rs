use super::ability_component_tests::{animated, spec};
use super::buff_tests::stunning;
use super::node_tests::strikes;
use super::search_tests::{Finder, selector};
use super::sequence_tests::fixture_clips;
use super::sequence_tests::{ENDLESS, acts, buffs, gives, plain};
use super::skill_tests::{alone_on, fill, only, rows, run_to, sp};
use super::talent_tests::{edited_neighbours, passive};
use super::*;
use crate::engine::{InstanceId, TickEvent};
use crate::entity::{AbilitySpec, ComponentKey, TargetSource};
use crate::parts::ability::{action, buff::ActiveBuff, group};
use crate::trace::Event;
use serde_json::json;
use std::sync::Arc;

const TODDIFONS: &str = "char_363_toddi";
const COST: i64 = 35 << 32;
const STEP: i64 = 143_165_440;
/// The 20 s of the switch.
const PERIOD: i64 = 20 << 32;
/// What the timer of the group and of the switch has left of 20 s when they end.
const LEFT: i64 = 81_920;

/// Toddifons alone at F40 with her SP full, and what her first skill casts: the group, the switch of
/// the mode and the mark. `edit` gets the last two.
fn with_children(
    ops: &[(u32, u8)],
    edit: impl FnOnce(&mut [AbilitySpec]),
) -> (BattleController, InstanceId, [ComponentKey; 3]) {
    let mut b = alone_on(TODDIFONS, (1, 2), ops, |run| {
        let abilities = &mut run.squad[0].combat.abilities;
        let group = abilities.len() - 1;
        edit(&mut abilities[group - 2..group]);
        fixture_clips(&mut run.squad[0].combat);
    });
    // As a point comes, so that the next one takes a whole second.
    run_to(&mut b, 31);
    let id = only(&b);
    fill(&mut b, id);
    run_to(&mut b, 40);
    let group = b.unit(id).combat.strike.unwrap();
    let children = &b.unit(id).combat.abilities[group.0].children;
    let abilities = [group, children[0].0, children[1].0];
    (b, id, abilities)
}

fn toddifons(ops: &[(u32, u8)]) -> (BattleController, InstanceId, [ComponentKey; 3]) {
    with_children(ops, |_| {})
}

fn casts(b: &BattleController, id: InstanceId, abilities: [ComponentKey; 3]) -> [bool; 3] {
    abilities.map(|a| b.part(id, a.0).cast.active)
}

/// 3064448: the group ends once, within the end of the child that its order makes the last one in that
/// frame, and its row comes before that one's. The buff goes on, but not what holds the SP back.
#[test]
fn a_group_whose_children_end_in_one_frame_ends_once() {
    let (mut b, id, abilities) = with_children(&[(50, 2)], |children| {
        let mut active = children[0]
            .class
            .concrete()
            .downcast_ref::<ActiveBuff>()
            .unwrap()
            .clone();
        active.casting = false;
        children[0].class = Arc::new(active);
    });
    let uid = b.instance_uid(id);
    // From the update after F52, which finds no effect any more, a point takes 30.
    run_to(&mut b, 81);
    assert_eq!(sp(&b, id), 0);
    run_to(&mut b, 82);
    assert_eq!(sp(&b, id), 1 << 32);
    run_to(&mut b, 651);
    let left = PERIOD - STEP;
    let expected = [
        format!("50 5 cast {uid} ActiveBuffAbility 0 {PERIOD}"),
        format!("50 5 cast {uid} AnimatedActionToTargetAbility 0 0"),
        format!("50 5 cast {uid} AbilityParallelGroup 0 0"),
        format!("50 5 sp {uid} {COST} 0"),
        format!("50 7 buff_new {uid} 1 {uid} toddi_s_1[switch]"),
        format!("50 7 buff_on {uid} 1"),
        format!("51 7 cast_end {uid} ActiveBuffAbility 0 {left} {left}"),
        format!("51 7 cast_end {uid} AbilityParallelGroup 0 {left} {left}"),
        format!("51 7 cast_end {uid} AnimatedActionToTargetAbility 0 0 0"),
        format!("651 3 buff_off {uid} 1"),
    ];
    assert_eq!(rows(&b, uid, 50), expected);
    assert_eq!(casts(&b, id, abilities), [false; 3]);
}

/// Two children on one target, which is she herself, act and end in their order. The time of the group is
/// that of the longest one, whichever that is (30639AC).
#[test]
fn children_with_one_target_act_and_end_in_their_order() {
    for keys in [["one", "two"], ["two", "one"]] {
        let children = keys.map(|key| {
            let own = plain(key);
            let own = if key == "one" { own.lasts(10.) } else { own };
            buffs(own, &[])
        });
        let (mut b, id, abilities) =
            with_children(&[(50, 2)], |own| own.clone_from_slice(&children));
        let uid = b.instance_uid(id);
        run_to(&mut b, 60);
        let seen = rows(&b, uid, 50);
        let starts = |row: &String, start: &str| row.starts_with(start);
        assert_eq!(seen.len(), 11, "{seen:#?}");
        // The group starts after both, with its own cooldown still to come (3063CEC-3063D58).
        for (row, class) in seen.iter().zip(["TestAbility"; 2]) {
            assert!(
                starts(row, &format!("50 5 cast {uid} {class} 0 ")),
                "{seen:#?}"
            );
        }
        let group = "AbilityParallelGroup";
        assert_eq!(seen[2], format!("50 5 cast {uid} {group} 0 0"));
        assert!(starts(&seen[3], "50 5 sp"), "{seen:#?}");
        for (i, key) in keys.iter().enumerate() {
            let (at, buff) = (4 + 2 * i, i + 1);
            let new = format!("50 7 buff_new {uid} {buff} {uid} {key}");
            assert_eq!(
                seen[at..at + 2],
                [new, format!("50 7 buff_on {uid} {buff}")]
            );
        }
        let left = ENDLESS - STEP;
        for at in [8, 10] {
            let end = format!("51 7 cast_end {uid} TestAbility 0 ");
            assert!(starts(&seen[at], &end), "{seen:#?}");
        }
        let end = format!("51 7 cast_end {uid} {group} 0 {left} {left}");
        assert_eq!(seen[9], end);
        assert_eq!(casts(&b, id, abilities), [false; 3]);
    }
}

/// 3063E38-3FA0: a child that is not ready is left out. The timer of the switch is its effect (303B484)
/// and so one of the group (306303C), whose skill then is not ready (2688F20-30): the operation waits
/// until it is over, and with it nothing is left out.
#[test]
fn a_group_starts_with_the_children_that_are_ready() {
    let (b, id, abilities) = toddifons(&[(50, 2)]);
    let [_, switch, mark] = abilities;
    let uid = b.instance_uid(id);
    for (late, frame, expected) in [
        (&[mark][..], 50, [true, true, false]),
        // 5 updates after the operation.
        (&[switch][..], 55, [true; 3]),
        (&[switch, mark][..], 55, [true; 3]),
    ] {
        let mut b = b.clone();
        run_to(&mut b, 49);
        b.face_to(id, (0., -1.), false, false);
        for ability in late {
            b.part_mut(id, ability.0).cooldown.remaining = Fp::from_raw(6 * STEP - 1);
        }
        run_to(&mut b, frame - 1);
        assert_eq!((sp(&b, id), rows(&b, uid, 50)), (COST, vec![]));
        run_to(&mut b, frame);
        assert_eq!(casts(&b, id, abilities), expected);
        // The mark turns her to where she is deployed (306B614).
        let to = if expected[2] { (1., 0.) } else { (0., -1.) };
        assert_eq!(b.unit(id).face_to, to);
        let left = b.part(id, abilities[0].0).own.get::<group::Jobs>().running;
        assert_eq!(left, expected[1..].iter().filter(|&&casts| casts).count());
        assert_eq!(sp(&b, id), 0);
        run_to(&mut b, 700);
        assert_eq!(casts(&b, id, abilities), [false; 3]);
        let rows = rows(&b, uid, frame);
        let ends = rows.iter().filter(|row| row.contains("cast_end")).count();
        assert_eq!(ends, 1 + left, "{rows:#?}");
    }
}

/// An animated action refuses a unit that is no longer alive (268DD78), and a buff does not.
#[test]
fn a_child_that_refuses_is_not_waited_for() {
    let action = || acts("action", None, &[]);
    let buff = || gives("buff");
    for (children, left) in [
        ([buff(), action()], Some(1)),
        ([action(), buff()], Some(1)),
        ([action(), action()], None),
    ] {
        let (mut b, id, [group, ..]) = with_children(&[], |own| own.clone_from_slice(&children));
        b.unit_mut(id).hp = Fp::from(0);
        assert_eq!(b.direct(id, group, false), left.is_some());
        let a = b.part(id, group.0);
        assert_eq!(
            a.cast.active.then(|| a.own.get::<group::Jobs>().running),
            left
        );
    }
}

/// `_switchToState` is 0, so the group is not what a stun ends (2B73D54-5C), and its end as captured
/// (100-p57-t #175027-175039).
#[test]
fn a_group_goes_on_through_a_stun() {
    let (mut b, id, _) = toddifons(&[(50, 2)]);
    let uid = b.instance_uid(id);
    run_to(&mut b, 60);
    let mut stun = stunning();
    stun.lifetime = Some(Fp::from(1));
    b.add_buff(id, None, stun).unwrap();
    run_to(&mut b, 651);
    let mut seen = rows(&b, uid, 50);
    seen.retain(|row| !row.contains("unit_state"));
    let expected = [
        format!("50 5 cast {uid} ActiveBuffAbility 0 {PERIOD}"),
        format!("50 5 cast {uid} AnimatedActionToTargetAbility 0 0"),
        format!("50 5 cast {uid} AbilityParallelGroup 0 0"),
        format!("50 5 sp {uid} {COST} 0"),
        format!("50 7 buff_new {uid} 1 {uid} toddi_s_1[switch]"),
        format!("50 7 buff_on {uid} 1"),
        format!("51 7 cast_end {uid} AnimatedActionToTargetAbility 0 0 0"),
        format!("60 - buff_new {uid} 2 0 stun"),
        format!("60 - buff_on {uid} 2"),
        format!("91 3 buff_off {uid} 2"),
        format!("650 7 cast_end {uid} AbilityParallelGroup 0 {LEFT} {LEFT}"),
        format!("650 7 cast_end {uid} ActiveBuffAbility 0 {LEFT} 0"),
        format!("651 3 buff_off {uid} 1"),
    ];
    assert_eq!(seen, expected);
}

/// The skill ends the group (2A511D4) and none of its children (`_alsoInterruptSubAbilities` 0): these
/// go as each ability is detached, without a row, and nothing comes of them later.
#[test]
fn a_unit_that_leaves_ends_the_group_and_drops_its_children() {
    let (b, id, _) = toddifons(&[(50, 2)]);
    let uid = b.instance_uid(id);
    for reason in [Reason::Withdraw, Reason::HpZero] {
        // After the spells, with both children and with one.
        for frames in [0, 1, 30] {
            let mut b = b.clone();
            run_to(&mut b, 49);
            run_to(&mut b, 50 + frames);
            let ended = rows(&b, uid, 50)
                .iter()
                .filter(|row| row.contains("cast_end"))
                .count();
            assert_eq!(ended, usize::from(frames > 0));
            b.finish_me(id, reason);
            run_to(&mut b, 700);
            let all = rows(&b, uid, 50);
            let ends: Vec<_> = all.iter().filter(|row| row.contains("cast_end")).collect();
            assert_eq!(ends.len(), 1 + ended);
            assert!(
                ends[ended].contains(&format!("cast_end {uid} AbilityParallelGroup 1 ")),
                "{ends:?}"
            );
            let kinds = |kind: &str| all.iter().filter(|row| row.contains(kind)).count();
            assert_eq!(kinds(&format!("buff_on {uid} 1")), 1);
            assert_eq!(kinds("buff_off"), 1);
        }
    }
}

/// One that leaves after the operations of the frame, or dies by what the spell of the first child does,
/// ends the group, and the spell of the second does not come.
#[test]
fn a_unit_that_leaves_before_its_spells_or_between_them_marks_no_one() {
    for (scale, leaves, ends, marks) in [
        (0.25, None, &[0, 0, 0][..], 1),
        (0.25, Some(Reason::Withdraw), &[1], 0),
        (0.25, Some(Reason::HpZero), &[1], 0),
        (100., None, &[1], 0),
    ] {
        let mut group = None;
        let (mut b, croissant, _) = edited_neighbours(|run| {
            let combat = &mut run.squad[0].combat;
            let first = combat.abilities.len();
            let children = [first, first + 1].map(ComponentKey);
            let mut hurts = passive("first", BuffEvent::BuffStart, vec![]);
            hurts.edit().template = strikes(BuffEvent::BuffStart, None, scale);
            let around = [(1., 0.), (-1., 0.), (0., 1.), (0., -1.)];
            let size = (1., 1.);
            let shapes = around.map(|center| Shape::Box { center, size });
            let changed =
                json!({ "_targetSide": "ALLY", "_postFilter": 0, "_limitTargetNum": false });
            let finder = Finder::new(selector("AdvancedSelector", changed), shapes.to_vec());
            let selects = finder.add(Arc::make_mut(&mut combat.searches));
            let mut base = animated();
            base.period = 0.;
            base.source = TargetSource::Owner;
            base.buffs = vec![plain("mark").data].into();
            let mut mark = spec(action::ToTarget {
                base,
                actions: crate::engine::action::ActionList::new(vec![]),
                attack: 1,
                dynamic: false,
            });
            mark.selector = Some(selects.0);
            let mut parallel = spec(group::Group {
                plan: Arc::new(group::Parallel {
                    check_children: true,
                    finish_all: false,
                    main: None,
                }),
                speed: false,
                after_attach: false,
                clear: true,
                interrupt: false,
                escape: false,
            });
            parallel.children = children.map(|key| (key, None)).to_vec();
            // This member has no skill. Its common group must interrupt on detach itself.
            Arc::make_mut(&mut parallel.meta).interrupt_on_detach = true;
            combat.abilities.extend([buffs(hurts, &[]), mark, parallel]);
            let key = ComponentKey(first + 2);
            combat.commons.push(key);
            group = Some(key);
        });
        let (uid, from) = (b.instance_uid(croissant), b.trace().unwrap().len());
        b.on_tick(|b, event| match event {
            TickEvent::Phase(Phase::PlayerOrReplayInput) => {
                assert!(b.direct(croissant, group.unwrap(), false));
            }
            TickEvent::Phase(Phase::PhysicsAndDialog) => {
                if let Some(reason) = leaves {
                    b.finish_me(croissant, reason);
                }
            }
            _ => {}
        });
        run_to(&mut b, 710);
        let rows = &b.trace().unwrap()[from..];
        let ended = rows.iter().filter_map(|r| match r.event {
            Event::CastEnd {
                uid: own, reason, ..
            } if own == uid => Some(reason),
            _ => None,
        });
        assert_eq!(ended.collect::<Vec<_>>(), ends, "{scale} {rows:#?}");
        let buffs = side_tests::buffs(&b);
        let marked = |r: &&crate::trace::Record| matches!(&r.event, Event::BuffOn { buff: buff @ 1.., .. } if buffs[buff].1 == "mark");
        assert_eq!(
            rows.iter().filter(marked).count(),
            marks,
            "{scale} {rows:#?}"
        );
    }
}

/// An ability of `_commonAbilities` beside the group, cast in the same call or while it runs, keeps its
/// own rows, and the group its own.
#[test]
fn a_group_and_another_ability_do_not_hear_of_each_other() {
    let run = |casts: bool, other: Option<u32>| {
        let mut own = None;
        let ops: &[_] = if casts { &[(50, 2)] } else { &[] };
        let mut b = alone_on(TODDIFONS, (1, 2), ops, |run| {
            let combat = &mut run.squad[0].combat;
            own = Some(ComponentKey(combat.abilities.len()));
            combat.abilities.push(acts("other", Some(0.28), &["after"]));
            combat.commons.extend(own);
            fixture_clips(combat);
        });
        run_to(&mut b, 31);
        let id = only(&b);
        fill(&mut b, id);
        if let Some(frame) = other {
            run_to(&mut b, frame);
            assert!(b.direct(id, own.unwrap(), true));
        }
        run_to(&mut b, 700);
        assert_eq!(
            b.unit(id)
                .parts
                .iter()
                .filter(|a| b.ability(a).cast.active)
                .count(),
            0
        );
        let uid = b.instance_uid(id);
        // The number of a buff counts those of both.
        let seen = rows(&b, uid, 50).into_iter().map(|row| {
            let number = row
                .contains("buff_")
                .then(|| row.split(' ').nth(4))
                .flatten();
            let number = number.map(|number| format!(" {uid} {number}"));
            number.map_or(row.clone(), |number| row.replacen(&number, "", 1))
        });
        seen.collect::<Vec<_>>()
    };
    let alone = run(true, None);
    // With the switch, with the mark and in between.
    for frame in [50, 51, 300, 649] {
        let other = run(false, Some(frame));
        let mut both = run(true, Some(frame));
        for row in alone.iter().chain(&other) {
            let at = both.iter().position(|own| own == row);
            both.remove(at.unwrap_or_else(|| panic!("F{frame} {row}\n{both:#?}")));
        }
        assert!(both.is_empty(), "F{frame} {both:#?}");
        assert_eq!(other.len(), 8, "{other:#?}");
    }
}

/// The group is cancelled (268E2E0, which it does not override) while another ability of the unit runs.
#[test]
fn another_ability_goes_on_when_the_group_is_cancelled() {
    let run = |ops: &[(u32, u8)], cancelled: bool| {
        let mut own = None;
        let mut b = alone_on(TODDIFONS, (1, 2), ops, |run| {
            let combat = &mut run.squad[0].combat;
            own = Some(ComponentKey(combat.abilities.len()));
            combat.abilities.push(acts("other", Some(0.28), &["after"]));
            combat.commons.extend(own);
            fixture_clips(combat);
        });
        run_to(&mut b, 31);
        let id = only(&b);
        fill(&mut b, id);
        run_to(&mut b, 300);
        assert!(b.direct(id, own.unwrap(), true));
        // Before the event of the other one.
        run_to(&mut b, 305);
        let group = b.unit(id).combat.strike.unwrap();
        assert_eq!(b.part(id, group.0).cast.active, cancelled);
        if cancelled {
            b.interrupt_skill(id);
            assert!(!b.part(id, group.0).cast.active);
            assert!(b.part(id, own.unwrap().0).cast.active);
        }
        run_to(&mut b, 400);
        let uid = b.instance_uid(id);
        // Without the number of a buff, which counts those of both.
        let row = |row: String| {
            let words = row.split(' ').enumerate();
            let numbered = row.contains("buff_");
            let words = words.filter(|&(at, _)| !numbered || at != 4);
            words.map(|word| word.1).collect::<Vec<_>>().join(" ")
        };
        (
            uid,
            rows(&b, uid, 300).into_iter().map(row).collect::<Vec<_>>(),
        )
    };
    let (_, other) = run(&[], false);
    let (uid, mut both) = run(&[(50, 2)], true);
    assert!(other.iter().any(|row| row.contains("effect")), "{other:#?}");
    for row in &other {
        let at = both.iter().position(|own| own == row);
        both.remove(at.unwrap_or_else(|| panic!("{row}\n{both:#?}")));
    }
    // All that is left is the end of the group.
    assert_eq!(both.len(), 1, "{both:#?}");
    let end = format!("cast_end {uid} AbilityParallelGroup 1 ");
    assert!(both[0].contains(&end), "{both:#?}");
}
