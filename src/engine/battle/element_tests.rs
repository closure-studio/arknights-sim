//! What a unit has beside its HP: the shield, the HP that it can owe, and the elements with their break.
use super::buff_service_tests::alone;
use super::buff_tests::{buff, flagged, run_for};
use super::lifecycle::Reason;
use super::modifier_tests::{Log, brought, does};
use super::node_tests::{Act, act, consume, learn, refused, run, with};
use super::talent_tests::{edited_neighbours, neighbours, passive};
use super::*;
use crate::engine::context::AttackInfo;
use crate::engine::{
    Arg, Attribute, BuffId, CancelReason, Flag, Listener, Modifier, ObjectPtr, Operation,
};
use crate::engine::{FIXED_DELTA_TIME_FP, UnitEvent};
use crate::entity::{BattleSide, BuffData, DamageType, ELEMENTS, Element, ElementBreak, LifeType};
use crate::stage::enemy::extra_ep;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Mutex;

/// Logs these events of the unit `who`, and those of its pool with an `e`.
fn hears(b: &mut BattleController, who: &str, id: InstanceId, events: &[BuffEvent], log: &Log) {
    for &event in events {
        let (log, name) = (log.clone(), format!("{who}{}", event as u32));
        does(b, id, event, move |_, _| log.say(name.clone()));
    }
    for (event, name) in [
        (UnitEvent::EpBreakStart, "start"),
        (UnitEvent::EpBreakFinish, "finish"),
    ] {
        let (log, name) = (log.clone(), format!("e{who}{name}"));
        let listener: Listener = Arc::new(move |_, _| log.say(name.clone()));
        b.unit_mut(id).events.listen(event, false, &listener);
    }
}

const BREAK: [BuffEvent; 7] = [
    BuffEvent::AbnormalFlagDirty,
    BuffEvent::BeforeTrySetEpZero,
    BuffEvent::EpBreakStart,
    BuffEvent::EpBreakFinish,
    BuffEvent::BeforeEpBreakFinish,
    BuffEvent::BeforeEpBreakStart,
    BuffEvent::TakeEpDamage,
];

/// main_09-11: the Flame projectile can exhaust FIRE without an ApplyFixedElementDamage node.
#[test]
fn a_basic_attack_must_not_silently_omit_an_unloaded_break_buff() {
    use super::ability_tests::{SPOT, load};
    use super::side_tests::{advance_until, start};
    let mut run = load("main_09-11", &[(SPOT, 1, (2, 2), 1)]);
    assert_eq!(run.stage.breaks[&Element::Fire].buffs, ["ep_break_fire"]);
    assert!(run.breaks.remove("ep_break_fire").is_some());
    run.initial = run.cap;
    let mut b = start(run);
    advance_until(&mut b, |b| b.operators().next().is_some());
    let id = b.operators().next().unwrap().0;
    let mut damage = b.element_damage(Fp::from(1), Element::Fire, None, id);
    b.unit_mut(id).ep.set(Element::Fire, Fp::from(2));
    assert!(b.apply_modifier(id, &mut damage, false));
    assert!(b.game().unwrap().checked_result().unwrap().is_none());
    let mut damage = b.element_damage(Fp::from(1), Element::Fire, None, id);
    b.apply_modifier(id, &mut damage, false);
    let error = b.game().unwrap().checked_result().unwrap_err();
    assert!(
        matches!(error, BattleError::ElementBreak { frame, ref key } if frame == b.fixed_frame_cnt() && key == "ep_break_fire")
    );
    assert!(error.to_string().contains("ep_break_fire"));
    assert!(!b.unit(id).ep.recovering);
    assert!(b.unit(id).ep.element.is_none());
}

/// 27C2950: Flame applies the HP hit first. A break can write HP again inside the EP call.
#[test]
fn flame_records_the_ep_loss_after_any_damage_from_its_break() {
    use super::ability_tests::load;
    use super::side_tests::{advance_until, events, find, start};
    use crate::engine::action::FROM_PROJECTILE;

    let mut run = load("main_09-11", &[]);
    let mut fragment = run.stage.waves[0].fragments.remove(2);
    fragment.actions = vec![fragment.actions.remove(3)];
    run.stage.waves[0].fragments = vec![fragment];
    let mut base = start(run);
    let flame = |b: &BattleController| find(b, "enemy_1173_duspfr");
    advance_until(&mut base, |b| flame(b).is_some_and(|id| b.alive(id)));
    let id = flame(&base).unwrap();
    let uid = base.instance_uid(id);
    let skill = base.find_enemy_skill(id, "Flame", false).unwrap();
    let ability = base.enemy(id).skills[skill].ability.clone();
    let actions = base.basic_actions(&ability).unwrap();
    let board = base.ability(&ability).board.clone();
    let amount = base.unit(id).atk() * base.fp(Some(&board), "ep_damage_ratio", 0.);
    assert!(amount > Fp::from(1));
    for remaining in [amount + Fp::from(1), Fp::from(1)] {
        let mut b = base.clone();
        b.unit_mut(id).ep.set(Element::Fire, remaining);
        let mut s = b.snapshot();
        s.source = Some(id);
        s.target = Some(id);
        let from = b.trace().unwrap().len();
        assert!(b.run_actions(&actions, Some(&board), FROM_PROJECTILE, &mut s));
        let broke = remaining < amount;
        assert_eq!(b.unit(id).ep.recovering, broke);
        let rows: Vec<_> = events(&b)
            .skip(from)
            .filter(|e| matches!(e, Event::Damage { .. } | Event::Cancel { .. }))
            .collect();
        let Event::Damage { after: before, .. } = *rows[0] else {
            panic!()
        };
        let after = b.unit(id).hp.raw_value();
        assert_eq!(after < before, broke);
        assert_eq!(rows.len(), if broke { 3 } else { 2 });
        if broke {
            assert!(
                matches!(*rows[1], Event::Damage { before: start, after: end, .. } if (start, end) == (before, after))
            );
        }
        assert_eq!(
            **rows.last().unwrap(),
            Event::Damage {
                uid,
                source: uid,
                before,
                amount: amount.raw_value(),
                delta: -remaining.min(amount).raw_value(),
                after,
            }
        );
        if broke {
            let mut denied = b.element_damage(amount, Element::Fire, Some(id), id);
            let from = b.trace().unwrap().len();
            assert!(!b.apply_modifier(id, &mut denied, false));
            assert_eq!(
                events(&b).skip(from).collect::<Vec<_>>(),
                [&Event::Cancel {
                    uid,
                    source: uid,
                    reason: 0
                }]
            );
        }
    }
}

/// The row of WATER in ep_breakbuff_table.json, with a buff of the test.
fn water(b: &mut BattleController, [ally, other]: [f32; 2]) {
    let data = BuffData {
        life: LifeType::Limited,
        duration_key: Some("ep_break_duration".into()),
        alone: true,
        ..buff("ep_break_water", &[]).into()
    };
    let row = ElementBreak {
        ally,
        other,
        buffs: vec![data.key.clone()],
    };
    let run = Arc::make_mut(&mut b.running_game().run);
    run.stage.breaks = BTreeMap::from([(Element::Water, row)]);
    run.breaks.insert(data.key.clone(), data.into());
}

fn left(b: &BattleController, id: InstanceId) -> [Fp; 5] {
    ELEMENTS.map(|element| b.unit(id).ep.left(element))
}

fn whole(left: [i32; 5]) -> [Fp; 5] {
    left.map(Fp::from)
}

/// A damage to the WATER of `target`. Returns whether it has been applied, and why not.
fn hurt(
    b: &mut BattleController,
    source: Option<InstanceId>,
    target: InstanceId,
    value: i32,
    force: bool,
) -> (bool, CancelReason, Fp) {
    let mut damage = b.element_damage(Fp::from(value), Element::Water, source, target);
    let applied = b.apply_modifier(target, &mut damage, force);
    (applied, damage.cancel_reason(), damage.real_delta)
}

/// Whether `buff` has exactly this time left.
fn has_left(b: &BattleController, BuffId { target, uid }: BuffId, time: Fp) -> bool {
    let ends = |by| b.unit(target).buffs.clone().shorten(uid, by);
    ends(time) && !ends(time - Fp::from_raw(1))
}

/// E2: 27C7870, 27C76D8 and 27C6A38. The buffs of the break come from nobody, with the time of the recovery;
/// then nothing hurts the elements, and each is empty at once.
#[test]
fn an_element_without_a_point_left_breaks() {
    for enemy in [false, true] {
        let (mut b, own, source) = neighbours();
        let id = if enemy {
            b.enemies().next().unwrap().0
        } else {
            own
        };
        water(&mut b, [10., 8.]);
        let log = Log::default();
        let after = [BuffEvent::AppliedModifier];
        hears(&mut b, "T", id, &[&BREAK[..], &after].concat(), &log);
        let output = BuffEvent::AfterOutputElementDamage;
        hears(&mut b, "S", source, &[output], &log);
        assert_eq!(left(&b, id), whole([1000; 5]));
        b.unit_mut(id).ep.set(Element::Water, Fp::from(1));
        let done = hurt(&mut b, Some(source), id, 2, false);
        assert_eq!(done, (true, CancelReason::None, Fp::from(-1)));
        let start = "T68 T46 T81 T30 eTstart T69 T46 T46 T46 T46 T46 T7 S83";
        assert_eq!(log.take(), start);
        let unit = b.unit(id);
        assert!(unit.ep.recovering && unit.has(Flag::ElementFreeAll));
        assert_eq!(left(&b, id), whole([0; 5]));
        let [own] = unit.ep.buffs[..] else {
            panic!("one buff");
        };
        let seconds = Fp::from(if enemy { 8 } else { 10 });
        assert_eq!(unit.buffs.data(own.uid).unwrap().key, "ep_break_water");
        assert!(has_left(&b, own, seconds));
        assert!(unit.buffs.source(own.uid).is_none());

        // Not even one that is forced gets through (27C2680).
        let done = hurt(&mut b, Some(source), id, 2, false);
        assert_eq!(done, (false, CancelReason::None, Fp::from(0)));
        assert_eq!(log.take(), "T68");
        assert!(!hurt(&mut b, Some(source), id, 2, true).0);
        assert_eq!(log.take(), "T68");

        // A second of updates brings its share of the maximum.
        run_for(&mut b, 30);
        let elapsed = FIXED_DELTA_TIME_FP * Fp::from(30);
        let share = Fp::from(1000) * (elapsed / seconds);
        assert_eq!(left(&b, id), [share; 5]);
        assert_eq!(log.take(), "");
        // It has no tolerance, and ends with full elements.
        let rest = seconds - elapsed;
        b.tick_break(id, rest - Fp::from_raw(1));
        assert!(b.unit(id).ep.recovering);
        b.tick_break(id, Fp::from_raw(1));
        assert_eq!(log.take(), "T79 T30 eTfinish T70");
        let unit = b.unit(id);
        assert!(!unit.ep.recovering && !unit.has(Flag::ElementFreeAll));
        assert_eq!(left(&b, id), whole([1000; 5]));
        // Its buff ends by itself.
        assert!(unit.ep.buffs.is_empty() && !unit.buffs.is_finished(own.uid));
    }
}

/// 27C795C, 27C77D8 and 27BD070: an element without a row stays empty and breaks nothing, and a recovery
/// without a duration is over within the call.
#[test]
fn a_break_needs_a_row_and_can_be_over_at_once() {
    let (mut b, id, source) = edited_neighbours(|run| run.stage.breaks.clear());
    let log = Log::default();
    hears(&mut b, "T", id, &BREAK, &log);
    for delta in [-1000, 0] {
        let from = b.trace().unwrap().len();
        assert!(hurt(&mut b, Some(source), id, 1000, false).0);
        assert!(
            matches!(&b.trace().unwrap()[from..], [Record { event: Event::Damage { delta: actual, .. }, .. }] if *actual == Fp::from(delta).raw_value())
        );
        assert_eq!(log.take(), "T68 T46");
        assert_eq!(left(&b, id), whole([1000, 0, 1000, 1000, 1000]));
        assert!(!b.unit(id).ep.recovering);
    }
    water(&mut b, [0., 8.]);
    let done = hurt(&mut b, Some(source), id, 5, false);
    assert_eq!(done, (true, CancelReason::None, Fp::from(1000)));
    let all = "T68 T46 T81 T30 eTstart T69 T46 T46 T46 T46 T46 T79 T30 eTfinish T70";
    assert_eq!(log.take(), all);
    assert_eq!(left(&b, id), whole([1000; 5]));
}

/// 27C6D48 after the buffs have gone: only the pool of the unit still hears of the end.
#[test]
fn a_unit_that_leaves_recovers_no_longer() {
    let (mut b, _, source) = neighbours();
    let id = b.enemies().next().unwrap().0;
    water(&mut b, [10., 8.]);
    assert!(hurt(&mut b, Some(source), id, 1000, false).0);
    let log = Log::default();
    hears(&mut b, "T", id, &BREAK, &log);
    b.tick_break(id, Fp::from(3));
    assert_eq!(log.take(), "");
    let times = |b: &BattleController| [b.unit(id).ep.elapsed, b.unit(id).ep.total];
    let seen = Arc::new(Mutex::new(Vec::new()));
    let own = Arc::clone(&seen);
    let finishes: Listener = Arc::new(move |b, (_, given)| {
        own.lock()
            .unwrap()
            .push((given, [b.unit(id).ep.elapsed, b.unit(id).ep.total]));
    });
    b.unit_mut(id)
        .events
        .listen(UnitEvent::EpBreakFinish, false, &finishes);
    b.finish_me(id, Reason::HpZero);
    assert_eq!(log.take(), "eTfinish");
    // 27C6DC0-E24: its times go after that.
    let passed = [3, 8].map(Fp::from);
    assert_eq!(
        *seen.lock().unwrap(),
        [(Arg::Element(Element::Water), passed)]
    );
    assert_eq!(times(&b), [Fp::from(0); 2]);
    let unit = b.unit(id);
    assert!(!unit.ep.recovering && !unit.has(Flag::ElementFreeAll));
    // SetEpInternal asks whether it is alive, unless it is forced (27BE0FC).
    b.set_ep(id, Element::Fire, Fp::from(7), false);
    // 3 of the 8 seconds have passed.
    assert_eq!(b.unit(id).ep.left(Element::Fire), Fp::from(375));
    b.set_ep(id, Element::Fire, Fp::from(7), true);
    assert_eq!(b.unit(id).ep.left(Element::Fire), Fp::from(7));
}

/// 27C6F14 and 2744AE8: the speed of the recovery is also that of the buffs with the key of a break, whoever
/// has brought them.
#[test]
fn the_buffs_of_a_break_pass_with_the_recovery() {
    let (mut b, id, source) = neighbours();
    water(&mut b, [10., 8.]);
    let speed = [(Attribute::EpBreakRecoverSpeed, Operation::Multiplier, 1.)];
    b.add_buff(id, None, buff("fast", &speed)).unwrap();
    assert!(hurt(&mut b, Some(source), id, 1000, false).0);
    let own = b.unit(id).ep.buffs[0].uid;
    let [other, same] = ["other", "ep_break_water"].map(|key| b.put(id, None, alone(key)));
    let one = Fp::from(1);
    let times = [own, same, other].map(|uid| b.unit(id).buff_time(uid, one));
    assert_eq!(times, [Fp::from(2), Fp::from(2), one]);
    b.tick_break(id, one);
    assert_eq!(b.unit(id).ep.elapsed, Fp::from(2));
    assert_eq!(
        b.unit(id).ep.left(Element::Dark),
        Fp::from(1000) * (Fp::from(2) / Fp::from(10))
    );
}

/// 27C7974: which element breaks is known before anyone hears of it.
#[test]
fn a_break_names_its_element_from_the_first_event_on() {
    let (mut b, id, source) = neighbours();
    water(&mut b, [0., 8.]);
    let first = Arc::new(Mutex::new(None));
    let own = Arc::clone(&first);
    does(&mut b, id, BuffEvent::BeforeEpBreakStart, move |b, _| {
        *own.lock().unwrap() = b.unit(id).ep.element;
    });
    let events = [UnitEvent::EpBreakStart, UnitEvent::EpBreakFinish];
    let all = brought(&mut b, id, &events);
    assert!(hurt(&mut b, Some(source), id, 1000, false).0);
    assert_eq!(*first.lock().unwrap(), Some(Element::Water));
    let water = || Arg::Element(Element::Water);
    assert_eq!(*all.lock().unwrap(), [water(), water()]);
}

/// ReduceEpBreakCooldownDuration 3301098 and 27C7054, 2743F54.
#[test]
fn a_node_shortens_a_recovery_and_the_buffs_of_its_break() {
    let (mut b, _, source) = neighbours();
    let id = b.enemies().next().unwrap().0;
    water(&mut b, [10., 8.]);
    let node = |seconds| {
        let fields = json!({ "_target": "BUFF_OWNER", "_durationSecondsKey": "duration_dec" });
        act("ReduceEpBreakCooldownDuration", fields).with("duration_dec", seconds)
    };
    assert!(!run(&mut b, id, 0, &[node(2.)]));
    assert!(hurt(&mut b, Some(source), id, 1000, false).0);
    b.tick_break(id, Fp::from(3));
    let own = b.unit(id).ep.buffs[0].uid;
    for none in [0., -2.] {
        assert!(!run(&mut b, id, 0, &[node(none)]));
        assert_eq!(b.unit(id).ep.total, Fp::from(8));
    }
    assert!(run(&mut b, id, 0, &[node(2.)]));
    assert_eq!(left(&b, id), whole([500; 5]));
    assert!(has_left(
        &b,
        BuffId {
            target: id,
            uid: own
        },
        Fp::from(6)
    ));
    // Less than what has passed ends it, but the buff still has its time.
    let log = Log::default();
    hears(&mut b, "T", id, &BREAK, &log);
    assert!(run(&mut b, id, 0, &[node(3.)]));
    assert_eq!(log.take(), "T79 T30 eTfinish T70");
    assert_eq!(left(&b, id), whole([1000; 5]));
    assert!(!b.unit(id).buffs.is_finished(own));

    assert!(hurt(&mut b, Some(source), id, 1000, false).0);
    let own = b.unit(id).ep.buffs[0].uid;
    assert!(run(&mut b, id, 0, &[node(9.)]));
    assert!(b.unit(id).buffs.is_finished(own));
    assert!(!b.unit(id).ep.recovering);
}

/// E1, 27C26A8-2704: a heal is one of every element, each up to its maximum, and what they gain adds up.
#[test]
fn a_heal_is_for_every_element() {
    let near = whole([999, 998, 997, 996, 995]);
    let heal = |fields: Value| {
        let mut all = json!({ "_healTarget": "BUFF_OWNER", "_isCont": false, "_maxEpHeal": false });
        all.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        act("ApplyElementHeal", all)
    };
    let (mut b, id, _) = neighbours();
    for (element, left) in ELEMENTS.into_iter().zip(near) {
        b.unit_mut(id).ep.set(element, left);
    }
    b.unit_mut(id).overwrite(Attribute::Atk, Fp::from(6));
    let gained = Arc::new(Mutex::new(vec![]));
    let gains = Arc::clone(&gained);
    does(
        &mut b,
        id,
        BuffEvent::AppliedModifier,
        move |_, snapshot| {
            let own = &snapshot.modifier;
            gains.lock().unwrap().push((own.real_delta, own.flags));
        },
    );
    let half = heal(json!({ "_isCont": true })).with("ep_heal_ratio", 0.5);
    let from = b.trace().unwrap().len();
    assert!(run(&mut b, id, 0, &[half]));
    assert_eq!(b.trace().unwrap().len(), from);
    assert_eq!(left(&b, id), whole([1000, 1000, 1000, 999, 998]));
    b.unit_mut(id).ep.set(Element::Fire, Fp::from(1));
    assert!(run(&mut b, id, 0, &[heal(json!({ "_maxEpHeal": true }))]));
    assert_eq!(left(&b, id), whole([1000; 5]));
    let expected = vec![(Fp::from(12), 1), (Fp::from(1002), 0)];
    assert_eq!(*gained.lock().unwrap(), expected);
    // Of a heal of the HP nobody hears (27C1774).
    let (field, _) = refused(heal(json!({})));
    assert_eq!(field, "blackboard[ep_heal_ratio]");
}

fn element_damage(fields: Value) -> Act {
    let mut all = json!({
        "_elementType": "WATER",
        "_sourceType": "BUFF_OWNER",
        "_targetType": "BUFF_OWNER",
        "_damageValueKey": "value",
        "_damageScaleKey": "scale",
        "_allowNoSourceDamage": false,
        "_isEnvDamage": false,
        "_calculateDamage": false,
    });
    all.as_object_mut()
        .unwrap()
        .extend(fields.as_object().unwrap().clone());
    act("ApplyFixedElementDamage", all).with("value", 95.)
}

/// ApplyFixedElementDamage 32357C0 and CalculateElementDamage 2735870.
#[test]
fn a_node_hurts_an_element() {
    let hurts = |act: Act, edit: fn(&mut BattleController, InstanceId)| {
        let (mut b, id, _) = neighbours();
        b.unit_mut(id)
            .overwrite(Attribute::EpResistance, Fp::from(15));
        edit(&mut b, id);
        let flags = Arc::new(Mutex::new(0));
        let sees = Arc::clone(&flags);
        does(&mut b, id, BuffEvent::TakeEpDamage, move |_, snapshot| {
            *sees.lock().unwrap() = snapshot.modifier.flags;
        });
        let done = run(&mut b, id, 0, &[act.clone()]);
        let lost = left(&b, id).map(|left| (Fp::from(1000) - left).raw_value());
        let flags = *flags.lock().unwrap();
        (done, lost, flags)
    };
    let own = |fields: Value| element_damage(fields).with("scale", 2.);
    let plain = |act| hurts(act, |_, _| {});
    let whole = Fp::from(190).raw_value();
    assert_eq!(plain(own(json!({}))), (true, [0, whole, 0, 0, 0], 0));
    let resisted = own(json!({ "_calculateDamage": true, "_isEnvDamage": true }));
    let lost = [0, 693_637_221_040, 0, 0, 0];
    assert_eq!(plain(resisted.clone()), (true, lost, 1 << 14));
    // At least a twentieth gets through.
    let (_, lost, _) = hurts(resisted, |b, id| {
        b.unit_mut(id)
            .overwrite(Attribute::EpResistance, Fp::from(100));
    });
    assert_eq!(lost[1], (Fp::from(190) * Fp::from_float(0.05)).raw_value());
    // The entry comes before the field, and neither NONE nor E_NUM is an element.
    let of = |element| own(json!({})).with("element_type", element);
    assert_eq!(plain(of(5.)), (true, [0, 0, 0, 0, whole], 0));
    for none in [0., 6.] {
        assert_eq!(plain(of(none)), (false, [0; 5], 0));
    }
    // Without a source it is for the node to allow it.
    for (allowed, lost) in [(false, 0), (true, whole)] {
        let act = own(json!({ "_sourceType": "MODIFIER_SOURCE", "_allowNoSourceDamage": allowed }));
        assert_eq!(plain(act), (allowed, [0, lost, 0, 0, 0], 0));
    }
    // 29D18A8: a neutral unit takes none, though the node has done its part.
    let neutral = |b: &mut BattleController, id| b.unit_mut(id).side = BattleSide::Neutral;
    assert_eq!(hurts(own(json!({})), neutral), (true, [0; 5], 0));
}

/// 27C1A0C-80: what the unit has against it counts only without force, and an invincible one is hurt by none.
#[test]
fn an_invincible_unit_loses_no_element() {
    let (mut b, id, source) = neighbours();
    let own = flagged("invincible", Flag::Invincible);
    b.add_buff(id, None, own).unwrap();
    let log = Log::default();
    hears(&mut b, "T", id, &BREAK, &log);
    let done = hurt(&mut b, Some(source), id, 2, false);
    assert_eq!(done, (false, CancelReason::Unhurtable, Fp::from(0)));
    let done = hurt(&mut b, Some(source), id, 2, true);
    assert_eq!(done, (true, CancelReason::None, Fp::from(-2)));
    assert_eq!(log.take(), "T68 T68");
}

/// 27BF4FC and 27C393C-A30: a point of each at a time, which is no modifier. A change of the maximum keeps the
/// share of the attribute, without what the level of an enemy adds (2B7AADC).
#[test]
fn the_elements_recover_and_keep_their_share() {
    let (mut b, _, _) = neighbours();
    let id = b.enemies().next().unwrap().0;
    let rate = |key, by| buff(key, &[(Attribute::EpRecovery, Operation::Addition, by)]);
    b.add_buff(id, None, rate("more", 4.)).unwrap();
    b.unit_mut(id).ep.set(Element::Water, Fp::from(100));
    let log = Log::default();
    let events = [BuffEvent::ApplyingModifier, BuffEvent::TakeEpDamage];
    hears(&mut b, "T", id, &events, &log);
    b.recover_ep(id, Fp::from_float(0.625));
    assert_eq!(left(&b, id), whole([1000, 102, 1000, 1000, 1000]));
    // The eighth of a second that has passed counts at the new rate too.
    b.add_buff(id, None, rate("less", -2.)).unwrap();
    b.recover_ep(id, Fp::from_float(0.25));
    assert_eq!(b.unit(id).ep.left(Element::Water), Fp::from(102));
    b.recover_ep(id, Fp::from_float(0.125));
    assert_eq!(b.unit(id).ep.left(Element::Water), Fp::from(103));
    assert_eq!(log.take(), "");

    for (extra, attribute, expected) in [(0, -600., 200), (1000, -500., 750)] {
        let (mut b, _, _) = neighbours();
        let id = b.enemies().next().unwrap().0;
        b.enemy_mut(id).extra_ep = Fp::from(extra);
        let most = b.max_ep(id);
        b.unit_mut(id).ep.left.fill(most);
        assert_eq!(b.unit(id).ep.left(Element::Fire), Fp::from(1000 + extra));
        b.unit_mut(id).ep.set(Element::Water, Fp::from(500));
        let less = [(Attribute::MaxEp, Operation::Addition, attribute)];
        b.add_buff(id, None, buff("less", &less)).unwrap();
        assert_eq!(b.unit(id).ep.left(Element::Water), Fp::from(expected));
    }
}

/// Croissant with these HP of 100 and this shield, of which it can have as much as it has HP.
fn shielded(hp: i32, es: i32) -> (BattleController, InstanceId, Log) {
    let (mut b, id, _) = neighbours();
    b.unit_mut(id).overwrite(Attribute::MaxHp, Fp::from(100));
    b.unit_mut(id).hp = Fp::from(hp);
    let node = json!({ "_targetType": "BUFF_OWNER", "_blackboardKey": "", "_maxEsRatio": 1. });
    assert!(run(&mut b, id, 0, &[act("SetCharacterMaxEs", node)]));
    b.unit_mut(id).es = Fp::from(es);
    let log = Log::default();
    hears(&mut b, "T", id, &[BuffEvent::EsOverZero], &log);
    (b, id, log)
}

/// What a change of the HP by a modifier with these `flags` comes to: the HP, the shield and the change.
fn changed(b: &mut BattleController, id: InstanceId, by: i32, flags: u32) -> [i32; 3] {
    let own = ObjectPtr::new(b, id);
    let amount = Fp::from(by.abs());
    let mut modifier = if by < 0 {
        let atk = AttackInfo::new(amount, DamageType::Pure, Fp::from(1));
        Modifier::damage(amount, &atk, None, own)
    } else {
        Modifier::heal(amount, None, own)
    };
    modifier.flags = flags;
    assert!(b.apply_modifier(id, &mut modifier, false));
    let unit = b.unit(id);
    [unit.hp, unit.es, modifier.real_delta].map(Fp::as_int)
}

/// H1, 27C23D8-28AC: a heal beyond the maximum becomes a shield if it can, and a loss takes that first. T 47
/// comes with every write that leaves any. There was no shield.
#[test]
fn a_shield_takes_a_loss_and_what_a_heal_has_left() {
    const SHIELDS: u32 = Modifier::HEAL_CAN_GENERAL_SHIELD;
    for (hp, es, by, flags, expected, heard) in [
        (90, 0, 30, SHIELDS, [100, 20, 30], "T47"),
        (90, 0, 30, 0, [100, 0, 10], ""),
        (90, 0, 10, SHIELDS, [100, 0, 10], ""),
        (90, 0, 300, SHIELDS, [100, 100, 110], "T47"),
        (100, 20, -7, 0, [100, 13, -7], "T47"),
        (100, 20, -25, 0, [95, 0, -25], ""),
        (100, 20, -20, 0, [100, 0, -20], ""),
        (100, 0, -20, 0, [80, 0, -20], ""),
    ] {
        let (mut b, id, log) = shielded(hp, es);
        assert_eq!(changed(&mut b, id, by, flags), expected, "{hp} {es} {by}");
        assert_eq!(log.take(), heard, "{hp} {es} {by}");
    }
    // The HP are read again after T 47, and the whole heal still goes on to them (27C2720).
    let (mut b, id, _) = shielded(90, 0);
    does(&mut b, id, BuffEvent::EsOverZero, |b, snapshot| {
        let id = snapshot.buff.unwrap().target;
        b.unit_mut(id).hp = Fp::from(50);
    });
    assert_eq!(changed(&mut b, id, 30, SHIELDS), [80, 20, 10]);
}

/// SetCharacterMaxEs 3216CD4: the entry `max_es_ratio` stands in for one that the node does not name. What is
/// there stays until the next write (2B6EF90). An enemy has none.
#[test]
fn a_node_sets_how_much_shield_an_operator_can_have() {
    let node = |key: &str| {
        let fields =
            json!({ "_targetType": "BUFF_OWNER", "_blackboardKey": key, "_maxEsRatio": 1. });
        act("SetCharacterMaxEs", fields)
    };
    let (mut b, id, _) = shielded(100, 40);
    let enemy = b.enemies().next().unwrap().0;
    assert!(!run(&mut b, enemy, 0, &[node("")]));
    let max = |b: &BattleController| b.max_es(id);
    assert_eq!(max(&b), Fp::from(100));
    assert!(run(&mut b, id, 0, &[node("").with("max_es_ratio", 0.5)]));
    assert_eq!(max(&b), Fp::from(50));
    assert!(run(&mut b, id, 0, &[node("own").with("own", 0.25)]));
    assert_eq!((max(&b), b.unit(id).es), (Fp::from(25), Fp::from(40)));
    assert_eq!(changed(&mut b, id, -5, 0), [100, 25, -15]);
    assert!(run(&mut b, id, 0, &[node("own").with("own", -1.)]));
    assert_eq!(max(&b), Fp::from(0));
}

/// Croissant with these HP of 100, which can owe as much, and this debt.
fn owing(hp: i32, debt: i32, ratio: Fp) -> (BattleController, InstanceId, Log) {
    let (mut b, id, _) = neighbours();
    b.unit_mut(id).overwrite(Attribute::MaxHp, Fp::from(100));
    b.unit_mut(id).hp = Fp::from(hp);
    b.unit_mut(id).max_minus_hp_ratio = ratio;
    b.unit_mut(id).minus_hp = Fp::from(debt);
    let log = Log::default();
    hears(&mut b, "T", id, &[BuffEvent::BeforeTrySetHpZero], &log);
    (b, id, log)
}

/// H4, 27BD630-950 and 27BDB08: beyond the last point of HP the unit owes them up to its limit, and only then
/// is it an attempt, which nothing but UNDEADABLE survives. What it gets pays the debt first. It died at once.
#[test]
fn a_unit_can_owe_hp() {
    let one = Fp::from(1);
    for (hp, debt, by, expected, heard) in [
        (10, 0, -13, [1, 3], ""),
        (1, 3, -2, [1, 5], ""),
        (1, 5, 7, [3, 0], ""),
        (1, 5, 2, [1, 3], ""),
        (50, 0, -49, [1, 0], ""),
        (1, 98, -1, [1, 99], ""),
        (1, 99, -1, [0, 100], "T27"),
        (10, 0, -500, [0, 100], "T27"),
    ] {
        let (mut b, id, log) = owing(hp, debt, one);
        changed(&mut b, id, by, 0);
        let unit = b.unit(id);
        assert_eq!(
            [unit.hp, unit.minus_hp].map(Fp::as_int),
            expected,
            "{hp} {debt} {by}"
        );
        assert_eq!(log.take(), heard, "{hp} {debt} {by}");
        assert_eq!(b.alive_or_reborn(id), expected[0] > 0, "{hp} {debt} {by}");
    }
    let (mut b, id, log) = owing(1, 99, one);
    let own = flagged("undead", Flag::Undeadable);
    b.add_buff(id, None, own).unwrap();
    assert_eq!(changed(&mut b, id, -1, 0)[0], 1);
    assert_eq!(
        (b.unit(id).minus_hp, log.take()),
        (Fp::from(99), "T27".into())
    );
    // 27BD4F4: a limit within the tolerance of zero is none, so that a buff can avert the end.
    for (ratio, survives) in [(429, true), (430, false)] {
        let (mut b, id, _) = owing(10, 0, Fp::from_raw(ratio));
        let node = consume();
        b.put(
            id,
            None,
            passive("consumes", BuffEvent::BeforeTrySetHpZero, vec![node]),
        );
        changed(&mut b, id, -13, 0);
        assert_eq!(b.alive_or_reborn(id), survives, "{ratio}");
    }
}

/// SetMaxMinusHpRatio 3332824.
#[test]
fn a_node_sets_how_much_hp_a_unit_can_owe() {
    let node = act(
        "SetMaxMinusHpRatio",
        json!({ "_targetType": "BUFF_OWNER", "_value": 0.5 }),
    );
    let (mut b, id, _) = owing(10, 0, Fp::from(0));
    let enemy = b.enemies().next().unwrap().0;
    for (id, node, ratio) in [
        (id, node.clone(), 0.5),
        (enemy, node.clone().with("max_minus_hp_ratio", 0.25), 0.25),
    ] {
        assert!(run(&mut b, id, 0, &[node]));
        assert_eq!(b.unit(id).max_minus_hp_ratio, Fp::from_float(ratio));
    }
    assert_eq!(b.unit(id).max_minus_hp(), Fp::from(50));
}

/// 27BD158-94 and 2B7AADC: every unit comes with full elements, whatever a talent has made of its maximum, and an
/// enemy with those of its level.
#[test]
fn a_unit_comes_with_full_elements() {
    assert_eq!(
        [-1, 0, 1, 2, 3].map(extra_ep),
        [None, Some(0), Some(0), Some(1000), None]
    );
    let less = [(Attribute::MaxEp, Operation::Addition, -600.)];
    let (b, _, rangers) = edited_neighbours(|run| {
        let op = &mut run.squad[1];
        let talent = op
            .combat
            .passive_talent(None, true, vec![with(buff("less", &less), &[])]);
        op.talents.push(talent);
        learn(run);
        for own in &mut run.stage.enemies.0 {
            Arc::make_mut(&mut own.data).extra_ep = 1000;
        }
    });
    assert_eq!(left(&b, rangers), whole([400; 5]));
    let enemy = b.enemies().next().unwrap().0;
    assert_eq!(left(&b, enemy), whole([2000; 5]));
}
