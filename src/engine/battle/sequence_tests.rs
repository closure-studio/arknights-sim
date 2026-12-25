use super::buff_tests::{buff, run_for, struck, stunning};
use super::side_tests::advance_until;
use super::skill_tests::{alone, fill, only, run_to, skill};
use super::talent_tests::{create, edited_neighbours, neighbours, passive, uids};
use super::*;
use crate::engine::context::Snapshot;
use crate::engine::{Attribute, InstanceId, Operation as Op};
use crate::entity::{
    AbilityData, AbilityGroup, AbilityId, Attack, BUFF, Base, Character, Clip, Content, DamageType,
    Grouping, Hit, Limit, Node, Order, Passive, Reach, Replacement, Rules, Selector, TargetSide,
};
use crate::stage::{ActiveTalent, Among, Aura};
use crate::trace::Event;
use std::collections::BTreeMap;
use std::sync::Arc;

const CARDIGAN: &str = "char_209_ardign";
const CROISSANT: &str = "char_201_moeshd";
const IDLE: i32 = 1;
/// The frame in which the tests begin.
const FROM: u32 = 40;
/// 180000 s and one tick in raw.
pub(super) const ENDLESS: i64 = 773_094_113_280_000;
const TICK: i64 = 143_165_440;

pub(super) fn plain(key: &str) -> Passive {
    passive(key, BuffEvent::BuffStart, vec![])
}

fn trigger(ability: AbilityId) -> Node {
    Node::TriggerAbility {
        ability,
        directly: true,
    }
}

fn ability(attack: Attack, after: &[&str]) -> AbilityData {
    AbilityData {
        attack,
        interrupt_on_detach: false,
        end_anim: false,
        escape: Fp::from(0),
        at_event: false,
        after: after.iter().map(|key| plain(key)).collect(),
    }
}

/// An ActiveBuffAbility.
pub(super) fn gives(key: &str) -> AbilityData {
    buffs(plain(key), &[])
}

pub(super) fn buffs(passive: Passive, after: &[&str]) -> AbilityData {
    let attack = Attack::Buffs {
        buffs: [passive].into(),
        lasts: false,
    };
    ability(attack, after)
}

/// An AnimatedActionToOwnerAbility with a clip of 1 s, and its event so late or without the wait for it.
pub(super) fn acts(key: &str, event: Option<f32>, after: &[&str]) -> AbilityData {
    let clip = Clip {
        duration: 1.,
        event: event.unwrap_or(f32::INFINITY),
        hit: Some(Hit::Buffs([plain(key)].into())),
        front: false,
    };
    let attack = Attack::Own {
        clip,
        cap: 1.,
        timed: true,
        instant: event.is_none(),
    };
    ability(attack, after)
}

/// The group of `children`, which stand from `first` on.
fn group(first: usize, children: &[AbilityData], always_next: bool) -> AbilityData {
    let sequence = AbilityGroup {
        children: (first..first + children.len()).map(AbilityId).collect(),
        kind: Grouping::Sequence { always_next },
    };
    ability(Attack::Group(sequence), &[])
}

/// Cardigan alone at [`FROM`] with a group of `children`, then `others`, as common abilities. Returns
/// the first child, which the group follows after the last one.
fn with_group(
    children: Vec<AbilityData>,
    always_next: bool,
    others: Vec<AbilityData>,
) -> (BattleController, InstanceId, usize) {
    let mut first = 0;
    let mut b = alone(CARDIGAN, &[], |run| {
        let combat = &mut run.squad[0].combat;
        first = combat.abilities.len();
        let group = group(first, &children, always_next);
        combat.abilities.extend(children);
        combat.abilities.push(group);
        combat.abilities.extend(others);
        combat.commons = (first..combat.abilities.len()).map(AbilityId).collect();
    });
    run_to(&mut b, FROM);
    let id = only(&b);
    (b, id, first)
}

/// The children of `kazema[switch2stand]`, with the buff after the last one.
fn stand() -> Vec<AbilityData> {
    vec![
        gives("begin"),
        acts("heal", None, &[]),
        acts("damage", Some(0.28), &["end"]),
    ]
}

/// The rows of the unit `own` from the row `from` on, each with the frames since [`FROM`]; a buff by
/// its key.
fn rows(b: &BattleController, own: u32, from: usize) -> Vec<(u32, String)> {
    let mut keys = BTreeMap::new();
    let mut found = Vec::new();
    for (i, r) in b.trace().unwrap().iter().enumerate() {
        let row = match &r.event {
            Event::BuffOn { uid, buff, key, .. } if *uid == own => {
                keys.insert(*buff, key.clone());
                format!("on {key}")
            }
            Event::BuffOff { uid, buff } if *uid == own => format!("off {}", keys[buff]),
            Event::Effect { uid, .. } if *uid == own => "effect".into(),
            Event::CastEnd {
                uid,
                reason,
                before,
                after,
            } if *uid == own => format!("end {reason} {before} {after}"),
            Event::CharState { uid, from, to } if *uid == own => format!("{from} -> {to}"),
            Event::Damage { uid, delta, .. } if *uid == own => format!("hp {delta}"),
            Event::Cast { uid, target, .. } if *uid == own && *target == own => "to itself".into(),
            Event::Cancel { uid, .. } if *uid == own => "unchanged".into(),
            _ => continue,
        };
        if i >= from {
            found.push((r.frame - FROM, row));
        }
    }
    found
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

/// What a list of nodes of a buff on `id` returns.
fn run(b: &mut BattleController, id: InstanceId, buff: u32, nodes: &[Node]) -> bool {
    let mut snapshot = Snapshot {
        buff: Some(BuffId {
            target: id,
            uid: buff,
        }),
        source: Some(id),
        target: Some(id),
        ..b.snapshot()
    };
    b.run_actions(nodes, BUFF, &mut snapshot)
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
        assert!(run(b, id, 0, &[trigger(AbilityId(first + 3))]));
        let group = &b.unit(id).abilities[first + 3];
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
    let abilities = &b.unit(id).abilities[first..];
    assert!(abilities.iter().all(|a| a.cast.is_none() && !a.pending));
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
            let group = AbilityId(first + 3);
            assert!(b.cast_directly(id, group, true, None));
            run_for(&mut b, frames);
            assert_eq!(b.unit(id).abilities[group.0].cast.unwrap().left, 3 - at);
            let rows = rows_of(&mut b, id, |b| b.interrupt_cast(id, AbilityId(first + at)));
            let ends = texts(&rows)
                .iter()
                .filter(|row| row.starts_with("end 1"))
                .count();
            let goes_on = always_next && at < 2;
            assert_eq!(b.unit(id).abilities[group.0].cast.is_some(), goes_on);
            // The last child ends a group that always goes on as if it had ended itself.
            assert_eq!(ends, if always_next { 1 } else { 2 });
            let later = rows_of(&mut b, id, |b| run_for(b, 70));
            if !goes_on {
                let after: &[&str] = if at == 2 { &["on end"] } else { &[] };
                assert_eq!(texts(&later), after);
            }
            let abilities = &b.unit(id).abilities[first..];
            assert!(abilities.iter().all(|a| a.cast.is_none()));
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
        assert!(!b.cast_directly(id, AbilityId(first + 1), true, None));
    });
    assert_eq!(rows, []);
    // Without `_useCastResult` the node goes on whatever becomes of its cast.
    let trigger = trigger(AbilityId(first + 1));
    assert!(run(&mut b, id, 0, &[trigger]));
    let abilities = &b.unit(id).abilities[first..];
    assert!(
        abilities
            .iter()
            .all(|a| a.cast.is_none() && a.cooldown.remaining == Fp::from(0))
    );
    assert_eq!(rows_of(&mut b, id, |b| run_for(b, 40)), []);

    let (mut b, id, first) = with_group(stand(), true, vec![]);
    assert!(b.cast_directly(id, AbilityId(first + 3), true, None));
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
        let ability = AbilityId(first);
        let node = Node::TriggerAbility { ability, directly };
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
        assert!(b.cast_directly(id, AbilityId(ability), true, None));
    }
    run_for(&mut b, 1);
    b.interrupt_cast(id, AbilityId(first));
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
            ability.escape = Fp::from(1);
        }
        first = combat.abilities.len();
        let children = vec![gives("one"), gives("two")];
        let group = group(first, &children, false);
        combat.abilities.extend(children);
        combat.abilities.push(group);
        combat.commons = (first..first + 3).map(AbilityId).collect();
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
                    b.finish_me(enemy, Reason::Death);
                }
            }
            if casts {
                assert!(b.cast_directly(rangers, AbilityId(first + 2), true, None));
            }
            run_for(&mut b, 1);
            if cancels {
                b.interrupt_cast(rangers, AbilityId(first + 1));
            }
            run_for(&mut b, 4);
        }
        let rows = b.trace().unwrap()[from..].iter();
        let rows = rows.filter(|r| {
            let state = matches!(r.event, Event::CharState { .. } | Event::EnemyState { .. });
            state || matches!(r.event, Event::Cast { .. } | Event::Damage { .. })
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
        for reason in [Reason::Withdraw, Reason::Death] {
            let (mut b, id, first) = with_group(stand(), true, vec![]);
            assert!(b.cast_directly(id, AbilityId(first + 3), true, None));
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
        for reason in [Reason::Withdraw, Reason::Death] {
            let count = children.len();
            let (mut b, id, first) = with_group(children.clone(), true, vec![]);
            let trigger = trigger(AbilityId(first + count));
            let ends = passive("ends", BuffEvent::BuffFinish, vec![trigger, create("next")]);
            b.new_buff(id, None, ends);
            let mut dying = b.clone();
            dying.unit_mut(id).hp = Fp::from(0);
            let casts = dying.cast_directly(id, AbilityId(first + count), true, None);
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
    let group = AbilityId(first + 3);
    assert!(b.cast_directly(id, group, true, None));
    run_for(&mut b, 10);
    assert!(b.cast_directly(id, group, true, None));
    let casts = |b: &BattleController| {
        let abilities = b.unit(id).abilities[first..first + 3].iter();
        abilities.map(|a| a.cast.is_some()).collect::<Vec<_>>()
    };
    assert_eq!(casts(&b), [true, true, false]);
    assert_eq!(b.unit(id).abilities[group.0].cast.unwrap().left, 3);
    run_for(&mut b, 2);
    // The first child has started the second again.
    assert_eq!(casts(&b), [false, true, false]);
    run_for(&mut b, 70);
    assert_eq!(casts(&b), [false; 3]);
    assert!(b.unit(id).abilities[group.0].cast.is_none());

    // An ability of its own drops the cast that runs, and nothing comes of that (268AEE8).
    let rows = rows_of(&mut b, id, |b| {
        for _ in 0..2 {
            assert!(b.cast_directly(id, AbilityId(first + 1), true, None));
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
    let mut short = plain("short");
    short.buff.lifetime = Some(Fp::from_float(0.5));
    let children = vec![
        acts("first", None, &[]),
        buffs(short, &["after"]),
        acts("last", None, &[]),
    ];
    let (b, id, first) = with_group(children, true, vec![]);
    let group = AbilityId(first + 3);
    let after = |again: bool| {
        let mut b = b.clone();
        assert!(b.cast_directly(id, group, true, None));
        let rows = rows_of(&mut b, id, |b| {
            run_for(b, 40);
            assert!(!again || b.cast_directly(id, group, true, None));
            run_for(b, 20);
        });
        rows.iter().find(|(_, row)| row == "on after").unwrap().0
    };
    // Its spell comes with frame 31, and the group starts again with frame 40.
    assert_eq!([after(false), after(true)], [31 + 15, 40 + 15]);
}

/// 306AE3C: a change of the attack time does not reach an ability that lasts as long as its clip.
#[test]
fn a_group_keeps_its_time_whatever_the_attack_speed() {
    let mut children = stand();
    // Not a second, which no rounding would touch.
    if let Attack::Own { clip, .. } = &mut children[1].attack {
        clip.duration = 0.7;
    }
    let (mut b, id, first) = with_group(children, true, vec![]);
    let mut other = b.clone();
    let ends = [&mut b, &mut other].map(|b| {
        assert!(b.cast_directly(id, AbilityId(first + 3), true, None));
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
    let (ability, uid) = (AbilityId(first + 4), b.instance_uid(id));
    let kept: Arc<[String]> = Arc::new(["outer".to_owned()]);
    fill(&mut b, id);
    b.unit_mut(id).hp = b.unit(id).max_hp();
    let outer = b.new_buff(id, Some(id), plain("outer"));
    let derived = b.new_buff(id, Some(id), plain("derived"));
    b.unit_mut(id).buffs.derive(derived, outer);
    let mode = |mode, then: &str| Node::IfMode {
        mode,
        then: vec![create(then)],
        otherwise: vec![create("otherwise")],
    };
    let created = |key| vec![format!("on {key}")];
    let state = b.character(id).state();
    let aimed = Node::TriggerAbility {
        ability,
        directly: false,
    };
    for (node, does) in [
        (trigger(ability), vec!["cast".to_owned()]),
        (aimed, vec!["cast".into(), "to itself".into()]),
        (Node::CreateDerivedBuff(plain("new")), created("new")),
        (Node::FinishDerivedBuff, vec!["off derived".into()]),
        (Node::ClearAllBuffs(kept), vec!["off derived".into()]),
        (Node::InterruptCharacterSkill, vec![]),
        (Node::OnRallyPointLikeReborn, vec![]),
        (Node::ClearCharacterSp, vec!["no sp".into()]),
        (
            Node::SwitchMode {
                mode: Some(1),
                restart: true,
            },
            vec![],
        ),
        (Node::SpShowBuff, vec![]),
        (area(1.), vec!["hp".into()]),
        (mode(0, "then"), created("then")),
        (mode(1, "then"), created("otherwise")),
    ] {
        let fails = Node::IfMode {
            mode: 0,
            then: vec![Node::IfNot],
            otherwise: vec![Node::IfNot],
        };
        for (reached, before) in [(true, Node::AlwaysNext), (false, fails)] {
            let mut b = b.clone();
            let from = b.trace().unwrap().len();
            let nodes = [before, node.clone(), create("after")];
            assert_eq!(run(&mut b, id, outer, &nodes), reached, "{node:?}");
            let rows = rows(&b, uid, from);
            let mut done: Vec<_> = texts(&rows).into_iter().map(|row| row.to_owned()).collect();
            if b.unit(id).abilities[ability.0].cast.is_some() {
                done.push("cast".into());
            }
            if skill(&mut b, id).sp == Fp::from(0) {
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

/// AOEDamage with this scale, which here finds the operators within a tile of the owner of the buff.
pub(super) fn area(scale: f32) -> Node {
    let selector = Selector {
        rules: Rules {
            blocked_first: false,
            side: TargetSide::Same,
            ground_only: true,
            first: None,
            order: Order::Oldest,
            limit: Limit::Most(128),
        },
        reach: Reach::Tiles([(0., 0.), (1., 0.), (-1., 0.), (0., 1.), (0., -1.)].into()),
    };
    let content = Content {
        damage: DamageType::Arts,
        base: Base::Current,
        scale: Fp::from_float(scale),
        buffs: Arc::new([]),
    };
    Node::AoeDamage(Box::new((selector, content)))
}

/// 322E594: the attack of the source by the scale, with what its buffs do to a hit, on everyone there,
/// one after another; true even if there is no one, and false without a source.
#[test]
fn an_area_hits_everyone_in_it() {
    let (mut b, croissant, rangers) = neighbours();
    let twice = vec![Node::AtkScaleUp(Fp::from(2))];
    b.new_buff(
        croissant,
        None,
        passive("twice", BuffEvent::CalculateDamage, twice),
    );
    let run = |b: &mut BattleController, scale: f32, source| {
        let from = b.trace().unwrap().len();
        let mut snapshot = Snapshot {
            buff: Some(BuffId {
                target: croissant,
                uid: 0,
            }),
            source,
            target: Some(croissant),
            ..b.snapshot()
        };
        let result = b.run_actions(&[area(scale)], BUFF, &mut snapshot);
        let rows = b.trace().unwrap()[from..].iter();
        let hits = rows.filter_map(|r| match r.event {
            Event::Damage {
                uid, source, delta, ..
            } => Some((uid, source, delta)),
            _ => None,
        });
        (hits.collect::<Vec<_>>(), result)
    };
    let (one, other) = (b.instance_uid(croissant), b.instance_uid(rangers));
    let atk = b.unit(croissant).atk() * Fp::from_float(0.5);
    let taken = [croissant, rangers].map(|id| -b.unit(id).calculate(atk, DamageType::Arts));
    let taken = taken.map(|taken| -taken.raw_value().abs());
    let hits = vec![(one, one, taken[0]), (other, one, taken[1])];
    assert_eq!(run(&mut b, 0.25, Some(croissant)), (hits, true));
    assert_eq!(run(&mut b, 0.25, None), (vec![], false));
    b.finish_me(rangers, Reason::Withdraw);
    assert_eq!(run(&mut b, 0.25, Some(croissant)).0.len(), 1);
}

/// 2741ABC and 2741E60: as the end of a buff is marked, those end that it has derived. Each finishes
/// later, and a new buff first lets the ones that have ended finish (274D540). One of them that ends alone
/// leaves it, and FinishDerivedBuff ends them without it.
#[test]
fn derived_buffs_end_with_their_parent_and_alone() {
    let (mut b, id, _) = with_group(stand(), true, vec![]);
    let nested = |key: &str, finish: &str| {
        let mut nested = passive(key, BuffEvent::BuffFinish, vec![create(finish)]);
        nested.group = None;
        nested
    };
    let start = vec![
        Node::CreateDerivedBuff(nested("one", "one ends")),
        Node::CreateDerivedBuff(nested("two", "two ends")),
    ];
    let lists = [
        (BuffEvent::BuffStart, start),
        (BuffEvent::BuffFinish, vec![create("parent ends")]),
    ];
    let mut parent = plain("parent");
    parent.lists = Arc::new(lists.into());
    let uid = b.new_buff(id, Some(id), parent);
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
            "on parent ends",
            "on one ends",
            "on two ends"
        ]
    );
    let mut alone = b.clone();
    let one = ends(&mut alone, &|b| {
        assert!(b.remove_buff_by_key(id, "one"));
    });
    assert_eq!(one, ["off one", "on one ends"]);
    let nodes = ends(&mut alone, &|b| {
        assert!(run(b, id, uid, &[Node::FinishDerivedBuff]));
        assert!(run(b, id, uid, &[Node::FinishDerivedBuff]));
    });
    assert_eq!(nodes, ["off two", "on two ends"]);
    assert!(alone.unit(id).buffs.iter().any(|buff| buff.key == "parent"));

    // Of a unit that leaves, each ends once, and with the parent. What comes of it has no end.
    let leaves = ends(&mut b, &|b| b.finish_me(id, Reason::Withdraw));
    assert_eq!(
        leaves,
        [
            "1 -> -1",
            "off parent",
            "off one",
            "off two",
            "on one ends",
            "on two ends",
            "on parent ends"
        ]
    );
}

/// The walk of an event passes the buffs that ended in it (2761588): one that another ends with
/// FinishDerivedBuff does not hear of the attempt, as `kazema_tr` does to hers.
#[test]
fn a_derived_buff_that_ends_in_a_walk_does_not_hear_of_its_event() {
    for ends in [true, false] {
        let (mut b, id, _) = with_group(stand(), true, vec![]);
        let hears = passive("one", BuffEvent::BeforeTrySetHpZero, vec![create("heard")]);
        let node = match ends {
            true => Node::FinishDerivedBuff,
            false => Node::AlwaysNext,
        };
        let lists = [
            (BuffEvent::BuffStart, vec![Node::CreateDerivedBuff(hears)]),
            (BuffEvent::BeforeTrySetHpZero, vec![node]),
        ];
        let mut parent = plain("parent");
        parent.lists = Arc::new(lists.into());
        b.new_buff(id, Some(id), parent);
        let rows = rows_of(&mut b, id, |b| {
            struck(b, None, id, Fp::from(100_000), DamageType::Physical);
        });
        assert_eq!(texts(&rows).contains(&"on heard"), !ends);
        assert_eq!(texts(&rows)[0] == "off one", ends);
    }
}

/// A buff in the group "g".
fn grouped(key: &str, priority: i32, modifiers: &[(Attribute, Op, f32)]) -> Passive {
    let mut passive = plain(key);
    passive.buff = buff(key, modifiers);
    let group = passive.group.as_mut().unwrap();
    (group.key, group.priority) = ("g".into(), priority);
    passive
}

/// 2741ABC-D8: the next one of a group acts only once what the one before has derived is gone.
#[test]
fn what_a_buff_has_derived_goes_before_the_next_of_its_group_acts() {
    let (mut b, id, _) = with_group(stand(), true, vec![]);
    let first = b.new_buff(id, Some(id), grouped("first", 1, &[]));
    let mut twice = plain("twice");
    twice.buff = buff("twice", &[(Attribute::MaxHp, Op::FinalScaler, 2.)]);
    let twice = b.new_buff(id, Some(id), twice);
    b.unit_mut(id).buffs.derive(twice, first);
    let more = [(Attribute::MaxHp, Op::Addition, 1000.)];
    b.new_buff(id, Some(id), grouped("next", 0, &more));

    let (from, max) = (b.trace().unwrap().len(), b.unit(id).max_hp());
    assert!(b.end_buff(id, first));
    let rows = b.trace().unwrap()[from..].iter();
    let written: Vec<_> = rows
        .filter_map(|r| match r.event {
            Event::Recover { after, .. } => Some(Fp::from_raw(after)),
            _ => None,
        })
        .collect();
    let base = max / Fp::from(2);
    assert_eq!(written, [base, base + Fp::from(1000)]);
}

/// 275B1DC-E4: none that waits in a group acts while a clear goes over it. One that is kept waits until
/// its own group is updated again (2742010).
#[test]
fn a_clear_lets_none_that_waits_act() {
    let (mut b, id, _) = with_group(stand(), true, vec![]);
    let more = [(Attribute::MaxHp, Op::Addition, 1000.)];
    b.new_buff(id, Some(id), grouped("first", 1, &[]));
    b.new_buff(id, Some(id), grouped("waits", 0, &more));
    let (from, max) = (b.trace().unwrap().len(), b.unit(id).max_hp());
    let mut kept = b.clone();
    b.clear_but(id, &[]);
    let mut rows = b.trace().unwrap()[from..].iter();
    assert!(!rows.any(|r| matches!(r.event, Event::Recover { .. })));

    kept.clear_but(id, &["waits".into()]);
    kept.new_buff(id, Some(id), plain("other"));
    assert_eq!(kept.unit(id).max_hp(), max);
    kept.new_buff(id, Some(id), grouped("last", -1, &[]));
    assert_eq!(kept.unit(id).max_hp(), max + Fp::from(1000));
}

/// 275A30C and 2744500: each buff of a unit that leaves has its finish before the next one goes, so the
/// finish of the first still has the attack that the second gives.
#[test]
fn the_finish_of_a_buff_of_a_unit_that_leaves_has_what_the_later_ones_give() {
    let (mut b, croissant, rangers) = neighbours();
    let list = vec![area(1.)];
    b.new_buff(
        croissant,
        Some(croissant),
        passive("first", BuffEvent::BuffFinish, list),
    );
    let mut strong = plain("strong");
    let more = |attribute| (attribute, Op::Addition, 1000.);
    strong.buff = buff("strong", &[more(Attribute::Atk), more(Attribute::MaxHp)]);
    b.new_buff(croissant, Some(croissant), strong);
    let atk = b.unit(croissant).atk();
    let hit = b.unit(rangers).calculate(atk, DamageType::Arts);
    let (from, other) = (b.trace().unwrap().len(), b.instance_uid(rangers));
    let own = b.instance_uid(croissant);
    b.finish_me(croissant, Reason::Withdraw);
    let rows = b.trace().unwrap()[from..].iter();
    let hits: Vec<_> = rows
        .filter_map(|r| match r.event {
            Event::Damage { uid, amount, .. } if uid == other => Some(Fp::from_raw(amount)),
            _ => None,
        })
        .collect();
    assert_eq!(hits, [-hit]);
    // SetHpInternal 27BD47C writes no HP of a unit that is not alive, whose maximum goes back all the same.
    let mut rows = b.trace().unwrap()[from..].iter();
    assert!(!rows.any(|r| matches!(r.event, Event::Recover { uid, .. } if uid == own)));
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
            vec![create(&format!("{key} ends"))],
        );
        listed.group = None;
        b.new_buff(id, None, listed);
    }
    let kept: Arc<[String]> = Arc::new(["keep".to_owned(), "b ends".to_owned()]);
    let rows = rows_of(&mut b, id, |b| {
        assert!(run(b, id, 0, &[Node::ClearAllBuffs(kept)]));
    });
    let rows = texts(&rows);
    assert_eq!(
        rows[own.len()..],
        ["off a", "on a ends", "off b", "on b ends"]
    );
    let keys: Vec<_> = b
        .unit(id)
        .buffs
        .iter()
        .map(|buff| buff.key.clone())
        .collect();
    assert_eq!(keys, ["keep", "b ends"]);
}

fn switch(mode: usize, restart: bool) -> Node {
    let mode = Some(mode);
    Node::SwitchMode { mode, restart }
}

/// Unit.OnSwitchMode 2BCEE24: with `_restartFSM` the state ends and starts again, once the mode has
/// changed (100-p57-k F1069.3 in IDLE). ATTACK needs a target again and is IDLE without one (2B733B8);
/// the born time and the stun start again. A switch to the current mode does nothing at all.
#[test]
fn a_switch_can_start_the_state_again() {
    let states = |b: &mut BattleController, id, nodes: &[Node]| {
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
        states(&mut idle.clone(), croissant, &[switch(1, true)]),
        ["1 -> -1", "-1 -> 1"]
    );
    assert!(states(&mut idle.clone(), croissant, &[switch(1, false)]).is_empty());
    assert!(states(&mut idle, croissant, &[switch(0, true)]).is_empty());

    let mut stunned = battle.clone();
    stunned.add_buff(croissant, None, stunning()).unwrap();
    run_for(&mut stunned, 1);
    let state = Character::STUN;
    let again = [format!("{state} -> -1"), format!("-1 -> {state}")];
    assert_eq!(states(&mut stunned, croissant, &[switch(1, true)]), again);

    let mut attack = battle;
    advance_until(&mut attack, |b| {
        let unit = b.unit(croissant);
        let mut slots = unit.slots().abilities();
        b.character(croissant).state() == Character::ATTACK
            && slots.any(|ability| unit.abilities[ability.0].cast.is_some())
    });
    let mut alone = attack.clone();
    let rows = states(&mut attack, croissant, &[switch(1, true)]);
    assert_eq!(rows, ["2 -> -1", "-1 -> 2"]);
    let casts = |b: &BattleController| {
        let unit = b.unit(croissant);
        let mut slots = unit.slots().abilities();
        slots.any(|ability| {
            unit.abilities[ability.0]
                .cast
                .is_some_and(|cast| cast.first)
        })
    };
    assert!(casts(&attack));
    let enemies: Vec<_> = alone.enemies().map(|(id, _)| id).collect();
    for enemy in enemies {
        alone.finish_me(enemy, Reason::Death);
    }
    let rows = states(&mut alone, croissant, &[switch(1, true)]);
    assert_eq!(rows, ["2 -> -1", "-1 -> 2", "2 -> 1"]);
    assert!(!casts(&alone));
}

/// AttackState.OnExit 2B73C34 ends the attack that stands in for that of the mode, which the change of
/// the mode itself leaves alone.
#[test]
fn a_restart_ends_the_attack_of_a_replacement() {
    let mut extra = AbilityId(0);
    let (mut b, croissant, _) = edited_neighbours(|run| {
        let combat = &mut run.squad[0].combat;
        extra = AbilityId(combat.abilities.len());
        let (own, _) = combat.modes[0].slots.as_ref().unwrap().attack.unwrap();
        combat.abilities.push(combat.abilities[own.0].clone());
    });
    b.unit_mut(croissant).replace_attack(Replacement {
        ability: extra,
        trigger: None,
    });
    advance_until(&mut b, |b| {
        b.unit(croissant).abilities[extra.0].cast.is_some()
    });
    for (restart, runs) in [(false, true), (true, false)] {
        let mut b = b.clone();
        let rows = rows_of(&mut b, croissant, |b| {
            assert!(run(b, croissant, 0, &[switch(1, restart)]));
        });
        assert_eq!(b.unit(croissant).abilities[extra.0].cast.is_some(), runs);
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
            assert!(run(&mut b, id, 0, &[switch(1, true)]));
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
        let aura = Aura {
            buffs: vec![plain("global")],
            among: Among::Tagged(vec!["tag".into()]),
        };
        for operator in &mut run.squad {
            operator.tags.push("tag".into());
        }
        run.squad[1].talents.push(ActiveTalent {
            mode: None,
            passives: vec![],
            aura: Some(aura),
        });
    });
    let rally = |b: &BattleController, id, clear: bool| {
        let mut b = b.clone();
        if clear {
            let none: Arc<[String]> = Arc::new([]);
            assert!(run(&mut b, id, 0, &[Node::ClearAllBuffs(none)]));
        }
        let rows = rows_of(&mut b, id, |b| {
            assert!(run(b, id, 0, &[Node::OnRallyPointLikeReborn]));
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
    assert_eq!(rally(&b, rangers, false), expected);
    assert_eq!(rally(&b, rangers, true), [on.clone(), entered]);
    assert_eq!(rally(&b, croissant, false), [off, on]);
    // The rally of the owner leaves its own aura on the other one.
    let rows = rows_of(&mut b, rangers, |b| {
        assert!(run(b, croissant, 0, &[Node::OnRallyPointLikeReborn]));
        run_for(b, 2);
    });
    assert_eq!(rows, []);
}

/// 31D7F24 with StopAffect 303B6A8 of the ability of the skill: its buffs go at once, and its SP can
/// come again. Without an effect nothing happens to the skill. ClearCharacterSp 3330C8C leaves no SP
/// and starts the period of the next point again, and no other list or cast hears of either.
#[test]
fn a_skill_can_be_interrupted_and_lose_its_sp() {
    let mut b = alone(CROISSANT, &[], |_| {});
    run_to(&mut b, FROM);
    let id = only(&b);
    let interrupt = [Node::InterruptCharacterSkill];
    fill(&mut b, id);
    let sp = skill(&mut b, id).sp;
    let rows = rows_of(&mut b, id, |b| assert!(run(b, id, 0, &interrupt)));
    assert_eq!(rows, []);
    assert_eq!(skill(&mut b, id).sp, sp);

    assert!(b.use_skill(id));
    run_for(&mut b, 5);
    let ability = b.character(id).skill.as_ref().unwrap().ability(b.unit(id));
    let given = b.unit(id).abilities[ability.0].given.clone();
    assert!(b.unit(id).abilities[ability.0].affects() && !given.is_empty());
    let rows = rows_of(&mut b, id, |b| assert!(run(b, id, 0, &interrupt)));
    assert_eq!(
        texts(&rows)
            .iter()
            .filter(|row| row.starts_with("off "))
            .count(),
        given.len()
    );
    let stopped = &b.unit(id).abilities[ability.0];
    assert!(!stopped.affects() && stopped.given.is_empty());

    fill(&mut b, id);
    for expected in [&[][..], &["unchanged"]] {
        let clear = |b: &mut _| assert!(run(b, id, 0, &[Node::ClearCharacterSp]));
        let rows = rows_of(&mut b, id, clear);
        assert_eq!(texts(&rows), expected);
        assert_eq!(skill(&mut b, id).sp, Fp::from(0));
    }
    run_for(&mut b, 29);
    assert_eq!(skill(&mut b, id).sp, Fp::from(0));
    run_for(&mut b, 2);
    assert_eq!(skill(&mut b, id).sp, Fp::from(1));
}

/// 32F3D04: the mode at the moment of the event, by the first index that names it. The lethal hit of
/// `kazema_tr` takes the other branch in mode 1 (100-p57-k seq 87505-87538, 100-p57-death seq 142211).
#[test]
fn a_branch_follows_the_mode_of_its_moment() {
    let (mut b, croissant, _) = neighbours();
    let branch = |mode| Node::IfMode {
        mode,
        then: vec![create("then")],
        otherwise: vec![create("otherwise"), Node::IfNot],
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
    assert!(run(&mut b, croissant, 0, &[switch(1, false)]));
    assert_eq!(taken(&mut b, 1), then);
    let first = b.unit(croissant).modes[0].path_id;
    b.unit_mut(croissant).modes[1].path_id = first;
    assert_eq!(taken(&mut b, 1), otherwise);
    assert_eq!(taken(&mut b, 0), then);
}

/// BuffAfterAffecting 3118B08 waits for the effect of an ActiveBuffAbility, which lasts as long as its
/// longest buff: 1 s, counted from the spell (303C3D0).
#[test]
fn a_buff_after_an_ability_waits_for_its_effect() {
    let mut short = plain("short");
    short.buff.lifetime = Some(Fp::from(1));
    let child = buffs(short, &["after"]);
    let (mut b, id, first) = with_group(vec![child], true, vec![]);
    assert!(b.cast_directly(id, AbilityId(first), true, None));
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
    let trigger = vec![trigger(AbilityId(first + 3))];
    let mut stand = passive("stand", BuffEvent::BuffFinish, trigger);
    stand.buff.lifetime = Some(Fp::from_float(0.1));
    b.new_buff(id, Some(id), stand);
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
