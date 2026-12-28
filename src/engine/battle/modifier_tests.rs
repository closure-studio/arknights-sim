//! What a modifier goes through: ApplyModifier 27A9F3C, SetHpInternal 27BD378 and the services that make it.
use super::buff_tests::{buff, flagged, run_for, strike};
use super::event_tests::{costs, pays};
use super::flag_tests::masked;
use super::modifier::HpSwitches;
use super::node_tests::{
    Act, act, always_next, area, consume, cost, damage, give, named, new, run_as,
};
use super::push_tests::held;
use super::talent_tests::{keyed, neighbours, passive};
use super::*;
use crate::engine::action::{ALL, ActionList, ActionNode, BUFF, BoardRef, NodeRef, SourceType};
use crate::engine::context::{AttackInfo, Snapshot};
use crate::engine::modifier::{CancelReason, Modifier, TargetType};
use crate::engine::{Arg, Attribute, Flag, Listener, ObjectPtr, Operation, UnitEvent};
use crate::entity::{AbilityBuff, DamageType, Masks, Recovery};
use serde_json::json;
use std::panic::AssertUnwindSafe;
use std::sync::Mutex;

/// A part of no class, which does what the test wants with the snapshot.
struct Does<F>(AssertUnwindSafe<F>);

impl<F> std::fmt::Debug for Does<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Does")
    }
}

impl<F: Fn(&mut BattleController, &mut Snapshot) + Send + Sync> ActionNode for Does<F> {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        (self.0)(battle, snapshot);
        true
    }
}

/// Puts a buff on `id` that does this at `event`.
pub(super) fn does(
    b: &mut BattleController,
    id: InstanceId,
    event: BuffEvent,
    act: impl Fn(&mut BattleController, &mut Snapshot) + Send + Sync + 'static,
) -> u32 {
    b.put(id, None, doing(event, act))
}

/// A list that only does `act`.
pub(super) fn acts(
    act: impl Fn(&mut BattleController, &mut Snapshot) + Send + Sync + 'static,
) -> ActionList {
    ActionList::new(vec![Box::new(Does(AssertUnwindSafe(act)))])
}

/// A buff that does `act` at `event`.
pub(super) fn doing(
    event: BuffEvent,
    act: impl Fn(&mut BattleController, &mut Snapshot) + Send + Sync + 'static,
) -> AbilityBuff {
    let mut own = passive("does", BuffEvent::BuffStart, vec![]);
    own.edit().template = named(Arc::new([(event, acts(act))].into()));
    own.edit().alone = true;
    own
}

/// What these events of the pool of `id` bring from now on.
pub(super) fn brought(
    b: &mut BattleController,
    id: InstanceId,
    events: &[UnitEvent],
) -> Arc<Mutex<Vec<Arg>>> {
    let all = Arc::new(Mutex::new(Vec::new()));
    let own = Arc::clone(&all);
    let hears: Listener = Arc::new(move |_, (_, given)| own.lock().unwrap().push(given));
    for &event in events {
        b.unit_mut(id).events.listen(event, false, &hears);
    }
    all
}

/// Every step that something hears of, in order: the number of a buff event with T for the target, S for
/// the source and O for another unit, `e` before one of the pool of the unit and `g` before one of that of
/// the battle, and the two questions to the mode.
#[derive(Clone, Debug, Default)]
pub(super) struct Log(Arc<Mutex<Vec<String>>>);

impl Log {
    pub(super) fn say(&self, what: String) {
        self.0.lock().unwrap().push(what);
    }
    pub(super) fn take(&self) -> String {
        std::mem::take(&mut *self.0.lock().unwrap()).join(" ")
    }
}

/// What a test changes, by the name of the step.
type Edit = fn(&str, &mut BattleController, &mut Modifier, [InstanceId; 3]);

struct Mode(Log, Edit, [InstanceId; 3]);

impl GameMode for Mode {
    fn on_finalize_entity_damage(
        &self,
        battle: &mut BattleController,
        unit: InstanceId,
        modifier: &mut Modifier,
    ) {
        assert_eq!(unit, self.2[0]);
        self.0.say("finalize".into());
        (self.1)("finalize", battle, modifier, self.2);
    }
    /// It refuses what takes exactly 13.
    fn on_entity_apply_modifier(
        &self,
        battle: &mut BattleController,
        unit: InstanceId,
        modifier: &mut Modifier,
    ) -> bool {
        assert_eq!(unit, self.2[0]);
        self.0.say("apply".into());
        (self.1)("apply", battle, modifier, self.2);
        modifier.value() != Fp::from(13)
    }
}

/// Croissant as the target, who gets a point of SP from each hit, Rangers as the source, and an enemy.
fn told(edit: Edit) -> (BattleController, [InstanceId; 3], Log) {
    let (mut b, target, source) = neighbours();
    let ids = [target, source, b.enemies().next().unwrap().0];
    let log = Log::default();
    b.unit_mut(target).hp = Fp::from(500);
    b.unit_mut(target).start_sp(&Recovery {
        cost: 9,
        charges: 1,
        initial: 0,
        kinds: 4,
        increments: [Fp::from(1); 4],
        recovers_during_effect: false,
    });
    use BuffEvent::*;
    for (who, id) in ["T", "S", "O"].into_iter().zip(ids) {
        for event in [
            BeforeApplyingModifier,
            ApplyingModifier,
            AppliedModifier,
            OutputModifier,
            TakeDamage,
            OutputDamage,
            AfterOutputDamage,
            BeforeTrySetHpZero,
            ApplyingSkippedModifier,
            BeforeTargetApplyModifier,
            AfterOutputHeal,
        ] {
            let (log, name) = (log.clone(), format!("{who}{}", event as u32));
            does(&mut b, id, event, move |b, snapshot| {
                log.say(name.clone());
                edit(&name, b, &mut snapshot.modifier, ids);
            });
        }
        let hears = |name: String| -> Listener {
            let log = log.clone();
            Arc::new(move |_, _| log.say(name.clone()))
        };
        for (event, name) in [
            (UnitEvent::BeforeApplyingModifier, "5"),
            (UnitEvent::ApplyingModifier, "6"),
            (UnitEvent::AppliedModifier, "7"),
            (UnitEvent::OutputModifier, "8"),
            (UnitEvent::TakeDamage, "10"),
            (UnitEvent::OutputDamage, "11"),
            (UnitEvent::TakeHeal, "heal"),
        ] {
            let pool = &mut b.unit_mut(id).events;
            pool.listen(event, false, &hears(format!("e{who}{name}")));
        }
    }
    for (event, name) in [
        (BattleEvent::BeforeApplyingModifier, "g5"),
        (BattleEvent::ApplyingModifier, "g6"),
        (BattleEvent::AppliedModifier, "g7"),
    ] {
        let log = log.clone();
        let listener: Listener = Arc::new(move |_, _| log.say(name.into()));
        b.events.listen(event, false, &listener);
    }
    b.mode = Arc::new(Mode(log.clone(), edit, ids));
    (b, ids, log)
}

/// The modifier of a hit of 8, by nobody without a `source`.
fn eight(b: &BattleController, source: Option<InstanceId>, target: InstanceId) -> Modifier {
    let mut hit = damage(b, source, target, DamageType::Physical);
    hit.set_value(Fp::from(8));
    hit
}

/// The rows of `run`: the amount and what the HP change by, or the reason of a modifier that fails.
fn rows(b: &mut BattleController, run: impl FnOnce(&mut BattleController)) -> Vec<(i64, i64)> {
    let from = b.trace().unwrap().len();
    run(b);
    let rows = b.trace().unwrap()[from..].iter();
    let rows = rows.filter_map(|row| match row.event {
        Event::Modify {
            target_type,
            amount,
            real,
            applied,
            reason,
            ..
        } => Some([
            (target_type == 0).then_some((amount, real)),
            (applied == 0).then_some((-1, i64::from(reason))),
        ]),
        _ => None,
    });
    rows.flatten().flatten().collect()
}

const WHOLE: &str = "T5 eT5 g5 S8 eS8 S11 eS11 T6 eT6 g6 T10 finalize eT10 S61 apply T7 eT7 g7 S21";

/// Steps 1 to 7. D1: one that is zero on the way still goes through the part of the target, and one that is
/// zero at the start through nothing. An amount of zero at S 11 once left out T 10 (66ae21b
/// attack.rs:801). A change of the type counts from the next question on.
#[test]
fn a_hit_goes_through_every_step_that_its_state_allows() {
    const ZERO: Fp = Fp::from_raw(0);
    let cases: [(&str, Edit, &str, i32, i32); 14] = [
        ("nothing", |_, _, _, _| {}, WHOLE, 8, 1),
        (
            "zero at S11",
            |at, _, m, _| {
                if at == "S11" {
                    m.set_value(ZERO);
                }
            },
            "T5 eT5 g5 S8 eS8 S11 eS11 T6 eT6 g6 T10 finalize eT10",
            0,
            0,
        ),
        // The SP of a hit are gone, but it is one again.
        (
            "zero until T10",
            |at, _, m, _| match at {
                "S11" => m.set_value(ZERO),
                "T10" => m.set_value(Fp::from(8)),
                _ => {}
            },
            WHOLE,
            8,
            0,
        ),
        (
            "zero until T6",
            |at, _, m, _| match at {
                "S11" => m.set_value(ZERO),
                "T6" => m.set_value(Fp::from(8)),
                _ => {}
            },
            WHOLE,
            8,
            1,
        ),
        (
            "interrupted at T5",
            |at, _, m, _| {
                if at == "T5" {
                    m.cancel(CancelReason::Interrupt);
                }
            },
            "T5 eT5 g5",
            0,
            0,
        ),
        (
            "cancelled at T5",
            |at, _, m, _| {
                if at == "T5" {
                    m.cancel(CancelReason::Blocked);
                }
            },
            "T5 eT5 g5 S8 eS8 S11 eS11 T6 eT6 g6 T10 finalize eT10",
            0,
            0,
        ),
        (
            "interrupted at T6",
            |at, _, m, _| {
                if at == "T6" {
                    m.cancel(CancelReason::Interrupt);
                }
            },
            "T5 eT5 g5 S8 eS8 S11 eS11 T6 eT6 g6 T10 finalize eT10",
            0,
            0,
        ),
        // The SP that came before stay.
        (
            "cancelled by the mode",
            |at, _, m, _| {
                if at == "finalize" {
                    m.cancel(CancelReason::None);
                }
            },
            "T5 eT5 g5 S8 eS8 S11 eS11 T6 eT6 g6 T10 finalize eT10",
            0,
            1,
        ),
        (
            "refused by the mode",
            |at, _, m, _| {
                if at == "finalize" {
                    m.set_value(Fp::from(13));
                }
            },
            "T5 eT5 g5 S8 eS8 S11 eS11 T6 eT6 g6 T10 finalize eT10 S61 apply",
            0,
            1,
        ),
        // Nobody asks after that whether it is cancelled.
        (
            "cancelled at S61",
            |at, _, m, _| {
                if at == "S61" {
                    m.cancel(CancelReason::None);
                }
            },
            WHOLE,
            0,
            1,
        ),
        (
            "a heal from S8 on",
            |at, _, m, _| {
                if at == "S8" {
                    m.damage = Some(DamageType::Heal);
                }
            },
            "T5 eT5 g5 S8 eS8 T6 eT6 g6 eTheal S61 apply T7 eT7 g7 S85",
            8,
            0,
        ),
        (
            "a heal from T10 on",
            |at, _, m, _| {
                if at == "T10" {
                    m.damage = Some(DamageType::Heal);
                }
            },
            "T5 eT5 g5 S8 eS8 S11 eS11 T6 eT6 g6 T10 finalize eT10 eTheal S61 apply T7 eT7 g7 S85",
            8,
            1,
        ),
        // Whoever began it hears of it until the write, and whoever has it now of what it has done.
        (
            "of another at T5",
            |at, b, m, ids| {
                if at == "T5" {
                    m.source = Some(ObjectPtr::new(b, ids[2]));
                }
            },
            "T5 eT5 g5 S8 eS8 S11 eS11 T6 eT6 g6 T10 finalize eT10 S61 apply T7 eT7 g7 O21",
            8,
            1,
        ),
        (
            "of nobody at T7",
            |at, _, m, _| {
                if at == "T7" {
                    m.source = None;
                }
            },
            "T5 eT5 g5 S8 eS8 S11 eS11 T6 eT6 g6 T10 finalize eT10 S61 apply T7 eT7 g7",
            8,
            1,
        ),
    ];
    for (case, edit, expected, loss, sp) in cases {
        let (mut b, [target, source, _], log) = told(edit);
        let mut hit = eight(&b, Some(source), target);
        let before = b.unit(target).hp;
        let applied = b.apply_modifier(target, &mut hit, false);
        assert_eq!(log.take(), expected, "{case}");
        assert_eq!(applied, expected.contains("eT7"), "{case}");
        assert_eq!(before - b.unit(target).hp, Fp::from(loss), "{case}");
        assert_eq!(hit.real_delta, -Fp::from(loss), "{case}");
        assert_eq!(b.unit(target).sp.value(), Fp::from(sp), "{case}");
    }
}

/// 27AA018-044: nobody hears of one for a unit that is not alive, of one within the tolerance or of one that
/// is cancelled, forced or not. A hit on a dead unit once brought T 5 and T 10 (attack.rs settle). Each
/// leaves its two rows.
#[test]
fn a_modifier_that_changes_nothing_from_the_start_is_refused() {
    let (mut b, [target, source, _], log) = told(|_, _, _, _| {});
    for force in [false, true] {
        for (value, refused) in [(42_949, true), (42_950, false)] {
            let mut hit = eight(&b, Some(source), target);
            hit.set_value(Fp::from_raw(value));
            let rows = rows(&mut b, |b| {
                assert_eq!(b.apply_modifier(target, &mut hit, force), !refused);
            });
            assert_eq!(log.take().is_empty(), refused);
            let expected: &[_] = if refused {
                &[(value, 0), (-1, 0)]
            } else {
                &[(value, -value)]
            };
            assert_eq!(rows, expected);
        }
        let mut cancelled = eight(&b, Some(source), target);
        cancelled.cancel(CancelReason::Miss);
        assert!(!b.apply_modifier(target, &mut cancelled, force));
        assert_eq!(log.take(), "");
    }
    b.unit_mut(target).hp = Fp::from_raw(42_950);
    let mut hit = eight(&b, Some(source), target);
    let whole = Fp::from(8).raw_value();
    let rows = rows(&mut b, |b| {
        assert!(!b.apply_modifier(target, &mut hit, true));
    });
    assert_eq!((log.take().as_str(), rows), ("", vec![(whole, 0), (-1, 0)]));
}

/// 27AA080-90 and 27AA218-4C: SKIP_MODIFIER_EVENT is asked for twice.
#[test]
fn a_modifier_can_skip_its_events() {
    const SKIP: u32 = Modifier::SKIP_MODIFIER_EVENT;
    let quiet = "T41 S61 apply";
    let cases: [(u32, Edit, &str); 3] = [
        (SKIP, |_, _, _, _| {}, quiet),
        (
            SKIP,
            |at, _, m, _| {
                if at == "T41" {
                    m.flags = 0;
                }
            },
            "T41 S61 apply T7 eT7 g7 S21",
        ),
        (
            0,
            |at, _, m, _| {
                if at == "S61" {
                    m.flags = SKIP;
                }
            },
            "T5 eT5 g5 S8 eS8 S11 eS11 T6 eT6 g6 T10 finalize eT10 S61 apply",
        ),
    ];
    for (flags, edit, expected) in cases {
        let (mut b, [target, source, _], log) = told(edit);
        let mut hit = eight(&b, Some(source), target);
        hit.flags = flags;
        assert!(b.apply_modifier(target, &mut hit, false));
        assert_eq!(log.take(), expected);
    }
    // 27C12F8: only bit 15 lets it fail, whatever its type and though it is forced, but it ignores that if
    // it says so.
    const ASKS: u32 = SKIP | Modifier::SKIP_MODIFIER_CONSIDER_UNHURTABLE;
    for (flags, ignores, expected) in [
        (SKIP, 0, quiet),
        (ASKS, 0, "T41"),
        (ASKS, 1 << CancelReason::None as u32, quiet),
    ] {
        let (mut b, [target, source, _], log) = told(|_, _, _, _| {});
        let safe = flagged("safe", Flag::Invincible);
        b.add_buff(target, None, safe).unwrap();
        let source = Some(ObjectPtr::new(&b, source));
        let mut heal = Modifier::heal(Fp::from(4), source, ObjectPtr::new(&b, target));
        (heal.flags, heal.ignore_cancel) = (flags, ignores);
        assert_eq!(b.apply_modifier(target, &mut heal, true), expected == quiet);
        assert_eq!(log.take(), expected);
    }
}

/// Without a source nobody hears of S 8, 11, 61 and 21, and the mode is asked all the same (27AA17C).
#[test]
fn a_modifier_of_nobody_still_asks_the_mode() {
    let (mut b, [target, ..], log) = told(|_, _, _, _| {});
    let mut hit = eight(&b, None, target);
    assert!(b.apply_modifier(target, &mut hit, false));
    let expected = "T5 eT5 g5 T6 eT6 g6 T10 finalize eT10 apply T7 eT7 g7";
    assert_eq!(log.take(), expected);
}

/// IsUnhurtableWithModifier 27C0D44: one that is invincible, by a flag or a combination. A modifier with bit 8
/// passes over its sleep, but not if anything else hides it, even another combination.
#[test]
fn only_a_sleeper_can_be_hurt_though_it_is_invincible() {
    const SLEEPING: u64 = 1;
    const SHELTERING: u64 = 1 << 1;
    let combos = |combos| Masks {
        combos,
        ..Masks::default()
    };
    let safe = Masks {
        flags: Flag::Invincible.bit(),
        ..Masks::default()
    };
    for (masks, bare, waking) in [
        (Masks::default(), true, true),
        (safe, false, false),
        (combos(SLEEPING), false, true),
        (combos(SHELTERING), false, false),
        (combos(SLEEPING | SHELTERING), false, false),
    ] {
        for (flags, hurts) in [
            (0, bare),
            (Modifier::DAMAGE_CAN_HURT_SLEEPING_ENTITY, waking),
        ] {
            for force in [false, true] {
                let (mut b, target, _) = neighbours();
                b.put(target, None, masked("hides", masks));
                let mut hit = eight(&b, None, target);
                hit.flags = flags;
                let applied = b.apply_modifier(target, &mut hit, force);
                assert_eq!(applied, hurts || force, "{masks:?} {flags} {force}");
                let reason = match applied {
                    true => CancelReason::None,
                    false => CancelReason::Unhurtable,
                };
                assert_eq!(hit.cancel_reason(), reason);
            }
        }
    }
}

/// OnTakeHeal 27C186C: the flag cancels a heal, of which the pool hears all the same, unless it is forced.
#[test]
fn a_heal_can_be_forced_on_whom_nobody_heals() {
    for (force, expected) in [
        (false, "T5 eT5 g5 T6 eT6 g6 eTheal"),
        (true, "T5 eT5 g5 T6 eT6 g6 eTheal apply T7 eT7 g7"),
    ] {
        let (mut b, [target, ..], log) = told(|_, _, _, _| {});
        let free = flagged("free", Flag::HealFree);
        b.add_buff(target, None, free).unwrap();
        let fields = json!({
            "_healTarget": "BUFF_OWNER",
            "_getMaxHpFromTarget": false,
            "_ignoreHealFree": force,
            "_skipModifierEvent": false,
        });
        let node = act("HealViaMaxHpRatio", fields).with("hp_ratio", 0.01);
        let own = passive("heals", BuffEvent::BuffStart, vec![node]);
        b.put(target, None, own);
        assert_eq!(log.take(), expected);
    }
}

/// 27AA068-178: the source is asked for once. One that is recycled as the target hears of the modifier (5) still
/// tells that it puts it out, but is nobody any more once that has been written (27C170C).
#[test]
fn a_source_that_is_recycled_still_tells_of_its_modifier() {
    let (mut b, croissant, rangers) = neighbours();
    let log = Log::default();
    for event in [UnitEvent::OutputModifier, UnitEvent::OutputDamage] {
        let own = log.clone();
        let hears: Listener = Arc::new(move |b, _| {
            own.say(format!("{event:?}:{}", b.instance_uid(rangers)));
        });
        b.unit_mut(rangers).events.listen(event, false, &hears);
    }
    does(&mut b, rangers, BuffEvent::AfterOutputDamage, {
        let own = log.clone();
        move |_, _| own.say("21".to_owned())
    });
    does(
        &mut b,
        croissant,
        BuffEvent::BeforeApplyingModifier,
        move |b, _| {
            b.finish_me(rangers, Reason::Other);
        },
    );
    let hp = b.unit(croissant).hp;
    let info = AttackInfo::new(Fp::from(5000), DamageType::Physical, Fp::from(1));
    strike(&mut b, Some(rangers), croissant, &info);
    assert_eq!(log.take(), "OutputModifier:0 OutputDamage:0");
    assert!(b.unit(croissant).hp < hp);
}

/// 27B30E4: the share of the HP is 1 at most, so one HP of a maximum of a half is full. It was 2, which is not.
#[test]
fn more_hp_than_the_maximum_are_full() {
    let (mut b, _, rangers) = neighbours();
    b.add_buff(rangers, None, flagged("undeadable", Flag::Undeadable))
        .unwrap();
    let log = Log::default();
    let own = log.clone();
    does(&mut b, rangers, BuffEvent::OwnerHpFull, move |b, _| {
        own.say(b.unit(rangers).hp.as_int().to_string());
    });
    let half = Some((None, Some(Fp::from_float(0.5))));
    b.override_range(rangers, Attribute::MaxHp, half, true);
    assert_eq!(log.take(), "1");
}

/// The first reason stays, and a modifier can ignore one: bits by the CancelReason and, for a miss, by the
/// DamageType (29D0300-5A8).
#[test]
fn a_modifier_keeps_its_first_reason_and_can_ignore_some() {
    let (b, target, _) = neighbours();
    let hit = eight(&b, None, target);
    let mut twice = hit.clone();
    assert!(twice.cancel(CancelReason::Miss));
    assert!(!twice.cancel(CancelReason::Blocked));
    assert_eq!(twice.cancel_reason(), CancelReason::Miss);
    // The value is still there, but nothing brings the direction back.
    twice.set_value(Fp::from(9));
    assert!(twice.is_cancelled());
    assert_eq!(
        (twice.value(), twice.final_delta()),
        (Fp::from(9), Fp::from(0))
    );

    let mut sure = hit.clone();
    sure.ignore_miss = DamageType::mask(Some(DamageType::Physical));
    assert!(!sure.cancel(CancelReason::Miss));
    assert!(sure.clone().cancel(CancelReason::HitFailed));
    sure.damage = Some(DamageType::Arts);
    assert!(sure.cancel(CancelReason::Miss));
    let mut sure = hit.clone();
    sure.ignore_cancel = 1 << CancelReason::Blocked as u32;
    assert!(!sure.cancel(CancelReason::Blocked));
    assert!(sure.cancel(CancelReason::Miss));

    // 29D0104 and 29D0010.
    let mut fixed = hit.clone();
    fixed.flags = Modifier::IS_NOT_CHANGEABLE_VALUE_MODIFIER;
    fixed.set_value(Fp::from(4));
    assert_eq!(fixed.value(), Fp::from(8));
    let mut wrapped = hit;
    wrapped.set_value(Fp::from(-3));
    assert!(!wrapped.is_cancelled());
    assert_eq!(wrapped.final_delta(), Fp::from(0));
}

fn spot_strikes(
    b: &mut BattleController,
    spot: InstanceId,
    target: InstanceId,
    rate: i32,
) -> CancelReason {
    let attack = b.unit(spot).modes[0].attack.clone().unwrap();
    b.interrupt_ability(&attack);
    b.reset_cooldown(&attack, false);
    b.overwrite_raw(spot, Attribute::HitratePhysical, Fp::from(rate), true);
    let taken = brought(b, target, &[UnitEvent::TakeDamage]);
    assert!(b.cast_on(&attack, Some(target), None, true));
    assert!(b.spell(&attack));
    let Some(Arg::Modifier(hit)) = taken.lock().unwrap().pop() else {
        panic!("expected a melee hit");
    };
    hit.cancel_reason()
}

/// 27C46C8 cancels before Evade can roll or notify the target (31D8CDC–31D8EAC).
#[test]
fn accuracy_failure_is_not_an_evasion() {
    let (mut b, spot) = super::buff_tests::crowd();
    let target = b.blocked_by(spot)[0];
    let evade = super::node_tests::shipped_act("evade_physical", "Evade").with("prob", 1.);
    b.put(
        target,
        None,
        passive("evade", BuffEvent::TakeDamage, vec![evade]),
    );
    for (rate, reason, evades) in [(1, CancelReason::Miss, 1), (0, CancelReason::HitFailed, 0)] {
        let mut b = b.clone();
        let evaded = brought(&mut b, target, &[UnitEvent::EvadeDamage]);
        let hp = b.unit(target).hp;
        let before = b.random_imp().drawn;
        assert_eq!(spot_strikes(&mut b, spot, target, rate), reason);
        assert_eq!(b.unit(target).hp, hp);
        assert_eq!(b.random_imp().drawn - before, evades);
        assert_eq!(evaded.lock().unwrap().len(), evades as usize);
    }
}

/// 29D0578 checks ignoreMissFlag only for MISS; 29D04E8 checks the reason mask independently.
#[test]
fn accuracy_failure_is_bypassed_by_its_reason_mask_but_not_ignore_miss() {
    let (b, spot) = super::buff_tests::crowd();
    let target = b.blocked_by(spot)[0];
    let physical = DamageType::mask(Some(DamageType::Physical));
    let failed = 1 << CancelReason::HitFailed as u32;
    for (miss, cancel, reason) in [
        (physical, 0, CancelReason::HitFailed),
        (0, 0, CancelReason::HitFailed),
        (0, failed, CancelReason::None),
    ] {
        let mut b = b.clone();
        does(&mut b, target, BuffEvent::ApplyingModifier, move |_, s| {
            s.modifier.ignore_miss = miss;
            s.modifier.ignore_cancel = cancel;
        });
        let hp = b.unit(target).hp;
        assert_eq!(spot_strikes(&mut b, spot, target, 0), reason);
        assert_eq!(b.unit(target).hp < hp, reason == CancelReason::None);
    }
}

/// 31D8E68: an evasion of a hit that ignores its misses is none, and nobody hears of one.
#[test]
fn a_hit_that_ignores_its_misses_is_not_evaded() {
    for (ignored, expected) in [
        (0, true),
        (DamageType::mask(Some(DamageType::Physical)), false),
    ] {
        let (mut b, target, source) = neighbours();
        b.put(target, None, pays("hears", &[(BuffEvent::EvadeDamage, 1)]));
        let mut hit = eight(&b, Some(source), target);
        hit.ignore_miss = ignored;
        let mut snapshot = Snapshot {
            target: Some(target),
            modifier: hit,
            ..b.snapshot()
        };
        let from = b.trace().unwrap().len();
        let evade = super::node_tests::evade("PHYSICAL", 1.);
        assert_eq!(run_as(&mut b, &[evade], BUFF, &mut snapshot), expected);
        let mut rows = b.trace().unwrap()[from..].iter();
        let paid = rows.any(|row| matches!(row.event, Event::CostMod { .. }));
        assert_eq!(paid, expected);
        assert_eq!(snapshot.modifier.is_cancelled(), expected);
    }
}

/// It takes everything that is no heal, with no number.
#[test]
fn shields_sum_dynamic_by_source_not_damage_mask() {
    use super::node_tests::{run, shipped_act, with};
    let (mut b, a, id) = neighbours();
    let shield = |key, value, mask| {
        with(
            buff(key, &[]),
            &[(
                BuffEvent::TakeDamage,
                vec![
                    block().but("_showShieldUI", json!(false)),
                    block()
                        .but("_damageMask", json!(mask))
                        .with("dynamic", value),
                    block(),
                ],
            )],
        )
    };
    let first = b.put(id, Some(id), shield("one", 7., "MAGICAL"));
    b.put(id, Some(a), shield("two", 11., "PHYSICAL"));
    assert_eq!(b.unit(id).buffs.state(first).unwrap().shield_mask, Some(4));
    let filter = shipped_act("mcnist_t_2", "FilterByShieldValue")
        .but("_condType", json!("EQUALS"))
        .but("_filterHostOrToken", json!(false))
        .but("_shieldValue", json!(7.));
    assert!(run(&mut b, id, first, std::slice::from_ref(&filter)));
    let mut fork = b.clone();
    fork.end_buff(id, first);
    assert!(run(
        &mut fork,
        id,
        first,
        &[filter.clone().but("_shieldValue", json!(0.))]
    ));
    assert!(run(
        &mut b,
        id,
        first,
        &[filter
            .but("_enableFilterSource", json!(false))
            .but("_shieldValue", json!(18.))]
    ));
}

fn block() -> Act {
    let fields = json!({
        "_filterDamageType": false,
        "_damageMask": "NONE",
        "_useDynamicVar": false,
        "_allowNegativeDynamicVar": false,
        "_useFixedValue": false,
        "_showDamageNumber": false,
        "_specifyBlockEffect": null,
        "_useSource": false,
        "_sourceType": "SOURCE",
        "_filterApplyWay": false,
        "_applyWayFilter": "NONE",
        "_showShieldUI": true,
    });
    act("BlockDamage", fields)
}

/// 322A834-322AD18: what three hits of 8 take of the HP, or the reason for nothing, and the entry `dynamic`
/// after each. Only the buffs hear of one that leaves nothing. What a shield may owe comes on top of the next.
#[test]
fn a_shield_takes_what_it_has_left() {
    let with = |flags: &[&str], key, amount| {
        let shield = block().with(key, amount);
        flags
            .iter()
            .fold(shield, |shield, flag| shield.but(flag, json!(true)))
    };
    let (dynamic, below) = ("_useDynamicVar", "_allowNegativeDynamicVar");
    let (fixed, number) = ("_useFixedValue", "_showDamageNumber");
    use CancelReason::{Blocked, BlockedWithDamageNumber};
    for (node, after) in [
        (
            with(&[dynamic], "dynamic", 10.),
            [(Err(Blocked), 2), (Ok(6), 0), (Ok(8), 0)],
        ),
        (
            with(&[dynamic, below], "dynamic", 10.),
            [(Err(Blocked), 2), (Ok(6), -6), (Ok(14), -14)],
        ),
        // Without an entry nothing is left.
        (with(&[dynamic, fixed], "value", 3.), [(Ok(8), 0); 3]),
        (with(&[fixed], "value", 3.), [(Ok(5), 0); 3]),
        (with(&[fixed, below], "value", 3.), [(Ok(5), -5); 3]),
        (
            with(&[fixed, number], "value", 8.),
            [(Err(BlockedWithDamageNumber), 0); 3],
        ),
        (block(), [(Err(Blocked), 0); 3]),
    ] {
        let (mut b, target, _) = neighbours();
        let left = cost(0).but("_blackboardKey", json!("dynamic"));
        let mut own = passive("shield", BuffEvent::TakeDamage, vec![node, left]);
        own.edit().alone = true;
        b.put(target, None, own);
        b.put(
            target,
            None,
            pays("hears", &[(BuffEvent::BlockDamage, 100)]),
        );
        for (taken, left) in after {
            let mut hit = eight(&b, None, target);
            let mut changes = Vec::new();
            let paid = costs(&mut b, |b| {
                changes = rows(b, |b| {
                    b.apply_modifier(target, &mut hit, false);
                });
            });
            let amount = Fp::from(8).raw_value();
            let (seen, heard) = match taken {
                Ok(hp) => (vec![(amount, Fp::from(-hp).raw_value())], vec![left]),
                Err(reason) => (vec![(amount, 0), (-1, reason as i64)], vec![100, left]),
            };
            assert_eq!((changes, paid), (seen, heard));
        }
    }
}

/// 322A6DC-322A778 and 322A8DC: what a shield lets through, and 27C206C: what hears that it has taken a hit
/// can still change the modifier.
#[test]
fn a_shield_takes_only_damage_of_its_types_that_can_be_blocked() {
    let (mut b, target, _) = neighbours();
    does(&mut b, target, BuffEvent::BlockDamage, |_, snapshot| {
        snapshot.modifier.flags |= Modifier::IS_CONTINUOUS;
    });
    let physical = || {
        let shield = block().but("_filterDamageType", json!(true));
        shield.but("_damageMask", json!("PHYSICAL"))
    };
    let numbered = || block().but("_showDamageNumber", json!(true));
    let hit = eight(&b, None, target);
    let [mut arts, mut sure] = [(); 2].map(|_| hit.clone());
    arts.damage = Some(DamageType::Arts);
    sure.ignore_cancel = 1 << CancelReason::Blocked as u32;
    let mut gone = hit.clone();
    gone.cancel(CancelReason::Miss);
    let heal = Modifier::heal(Fp::from(8), None, ObjectPtr::new(&b, target));
    for (node, modifier, takes) in [
        (physical(), &hit, true),
        (physical(), &arts, false),
        (block(), &arts, true),
        (block(), &sure, false),
        (numbered(), &sure, true),
        (block(), &gone, false),
        (block(), &heal, false),
    ] {
        let mut snapshot = Snapshot {
            modifier: modifier.clone(),
            ..b.snapshot()
        };
        assert_eq!(run_as(&mut b, &[node], BUFF, &mut snapshot), takes);
        let after = snapshot.modifier;
        if takes {
            assert!(after.is_cancelled() && after.has(Modifier::IS_CONTINUOUS));
            assert_eq!(after.value(), Fp::from(0));
        } else {
            assert_eq!(after, *modifier);
        }
    }
}

/// Finding 15 and 29D26FC: the source of an attempt to leave no HP is the unit itself, and it has no target.
/// It was the other way round (context.rs action_target).
#[test]
fn an_attempt_comes_from_its_unit_and_has_no_target() {
    let (mut b, target, source) = neighbours();
    let mark = |of: &str| give(of, new(of, BuffEvent::TakeDamage, vec![]));
    b.unit_mut(target).hp = Fp::from(500);
    let marks = vec![
        mark("MODIFIER_SOURCE"),
        mark("MODIFIER_TARGET"),
        always_next(),
        consume(),
    ];
    b.put(
        target,
        None,
        passive("marks", BuffEvent::BeforeTrySetHpZero, marks),
    );
    let mut hit = eight(&b, Some(source), target);
    hit.set_value(Fp::from(500));
    assert!(b.apply_modifier(target, &mut hit, false));
    let marked = |id, key| keyed(&b, id, key).len();
    assert_eq!(marked(target, "MODIFIER_SOURCE"), 1);
    assert_eq!(marked(source, "MODIFIER_SOURCE"), 0);
    assert_eq!(marked(target, "MODIFIER_TARGET"), 0);
    assert_eq!(b.unit(target).hp, Fp::from(1));
}

/// 29CF6F0: whom a modifier comes from at first is another entry than its source, and nobody unless something
/// has written it. No part does so yet.
#[test]
fn a_node_can_mean_whom_a_modifier_came_from_at_first() {
    let (mut b, target, source) = neighbours();
    let first = give(
        "MODIFIER_ORIGINAL_SOURCE",
        new("first", BuffEvent::TakeDamage, vec![]),
    );
    let marks = passive("marks", BuffEvent::AppliedModifier, vec![first]);
    b.put(target, None, marks);
    for (original, marked) in [(None, [0, 0]), (Some(source), [0, 1])] {
        let mut hit = eight(&b, Some(target), target);
        hit.original_source = original.map(|id| ObjectPtr::new(&b, id));
        assert!(b.apply_modifier(target, &mut hit, false));
        assert_eq!(
            [target, source].map(|id| keyed(&b, id, "first").len()),
            marked
        );
    }
}

/// Finding 16 and 29CF638: a source that is no object any more is nobody. The number of the unit once stayed
/// in the modifier.
#[test]
fn a_source_that_has_gone_is_nobody_at_the_end() {
    let (mut b, target, source) = neighbours();
    let seen = Arc::new(Mutex::new(vec![]));
    let sees = Arc::clone(&seen);
    does(
        &mut b,
        target,
        BuffEvent::AppliedModifier,
        move |b, snapshot| {
            let source = crate::engine::context::ActionTargetType::ModifierSource;
            sees.lock().unwrap().push(b.action_target(snapshot, source));
        },
    );
    for expected in [Some(source), None] {
        let mut hit = eight(&b, Some(source), target);
        if expected.is_none() {
            b.finish_me(source, Reason::Withdraw);
            while hit.source(&b).is_some() {
                b.on_tick(|_, _| {});
            }
        }
        assert!(b.apply_modifier(target, &mut hit, false));
        assert_eq!(seen.lock().unwrap().pop(), Some(expected));
    }
}

/// F8, 2745714-630C: a buff finds the whole modifier as the one before has left it in the events that give it
/// back, and one of its own in the others. Pools have a copy.
#[test]
fn a_list_changes_the_modifier_of_the_next_only_where_the_event_gives_it_back() {
    use BuffEvent::*;
    for (event, skips, back) in [
        (BeforeApplyingModifier, false, true),
        (ApplyingModifier, false, true),
        (AppliedModifier, false, true),
        (TakeDamage, false, true),
        (ApplyingSkippedModifier, true, true),
        (OutputModifier, false, true),
        (OutputDamage, false, true),
        (BeforeTargetApplyModifier, false, true),
        (AfterOutputDamage, false, false),
    ] {
        for listed in [false, true] {
            let (mut b, target, source) = neighbours();
            let owner = match event {
                OutputModifier | OutputDamage | BeforeTargetApplyModifier | AfterOutputDamage => {
                    source
                }
                _ => target,
            };
            does(&mut b, owner, event, |_, snapshot| {
                let own = &mut snapshot.modifier;
                own.set_value(Fp::from(5));
                own.ignore_miss = 2;
                own.add_key("b");
            });
            let seen = Arc::new(Mutex::new(None));
            let sees = Arc::clone(&seen);
            does(&mut b, owner, event, move |_, snapshot| {
                *sees.lock().unwrap() = Some(snapshot.modifier.clone());
            });
            let mut hit = eight(&b, Some(source), target);
            if listed {
                hit.add_key("a");
            }
            if skips {
                hit.flags = Modifier::SKIP_MODIFIER_EVENT;
            }
            b.apply_modifier(target, &mut hit, false);
            let next = seen.lock().unwrap().take().unwrap();
            for own in [&next, &hit] {
                assert_eq!(own.value(), Fp::from(if back { 5 } else { 8 }), "{event:?}");
                assert_eq!(own.ignore_miss, if back { 2 } else { 0 }, "{event:?}");
                // A list that is there already is the same one for all copies (29D0C44-78).
                assert_eq!(own.has_key("b"), back || listed, "{event:?}");
                assert_eq!(own.has_key("a"), listed, "{event:?}");
            }
        }
    }
}

/// CheckModifierContainsKey 3279518 with the two keys of AOEDamage 322F34C and 322F360, of which one that is
/// empty is none. No case of the letters is another one.
#[test]
fn a_list_hears_the_keys_of_an_area() {
    let run = |own: &str, board: Option<&str>, asked: &str| {
        let (mut b, spot, enemy) = held();
        let fields = json!({ "_customKey": asked });
        let marks = vec![
            act("CheckModifierContainsKey", fields),
            give("TARGET", new("found", BuffEvent::TakeDamage, vec![])),
        ];
        b.put(enemy, None, passive("asks", BuffEvent::TakeDamage, marks));
        let mut node = area(1.).but("_modifierKey", own.into());
        if let Some(key) = board {
            node = node.says("modifier_custom_key", key);
        }
        b.put(
            spot,
            Some(spot),
            passive("hits", BuffEvent::BuffStart, vec![node]),
        );
        run_for(&mut b, 2);
        keyed(&b, enemy, "found").len()
    };
    assert_eq!(run("iberia_p_damage", None, "iberia_p_damage"), 1);
    assert_eq!(run("iberia_p_damage", Some("other"), "iberia_p_damage"), 1);
    assert_eq!(run("iberia_p_damage", Some("other"), "other"), 1);
    assert_eq!(run("iberia_p_damage", Some("other"), "OTHER"), 0);
    assert_eq!(run("", Some(""), ""), 0);
}

/// M4: BattleUtil.CalculateDamageBySource 2BF8654 and CalculateCachedAtkDamageFromProjectile 2BF8A2C: the
/// value, the attack behind it, whether it has a source, and who hears of the calculation. The second T 73
/// was missing, and a shot with a source had no penetration.
#[test]
fn each_service_calculates_with_its_own_source_and_events() {
    for (base, there, value, atk, sourced, events) in [
        (None, true, 340, 380, true, "S14 T73 S31 T73"),
        // By the attack that it had, once the source is gone.
        (None, false, 120, 200, false, "T73"),
        (Some(false), true, 120, 200, false, "S40 T73"),
        (Some(true), true, 160, 200, true, "S40 T73"),
        (Some(true), false, 120, 200, false, "T73"),
    ] {
        let (mut b, target, source) = neighbours();
        b.unit_mut(source).overwrite(Attribute::Atk, Fp::from(190));
        let half = Fp::from_float(0.5);
        b.unit_mut(source).overwrite(Attribute::DefPenetrate, half);
        b.unit_mut(target).overwrite(Attribute::Def, Fp::from(80));
        let log = Log::default();
        use BuffEvent::*;
        for (who, id) in [("S", source), ("T", target)] {
            for event in [
                CalculateDamage,
                CalculateCachedProjectileDamage,
                AfterCalculateDamage,
                BeingCalculateDamage,
            ] {
                let (log, name) = (log.clone(), format!("{who}{}", event as u32));
                does(&mut b, id, event, move |_, _| log.say(name.clone()));
            }
        }
        let own = there.then_some(source);
        let hit = b.test_damage(
            own,
            target,
            DamageType::Physical,
            base,
            Fp::from(100),
            Fp::from(2),
        );
        assert_eq!(hit.value(), Fp::from(value), "{base:?}");
        assert_eq!(hit.origin_atk(), Fp::from(atk), "{base:?}");
        assert_eq!(hit.source(&b), own.filter(|_| sourced), "{base:?}");
        assert_eq!(log.take(), events, "{base:?}");
    }
}

/// 2734C08: the type that the lists leave decides, of the formula, of the penetration and of the modifier. They
/// give back all five numbers of the attack (2746084-90).
#[test]
fn a_change_of_the_type_comes_before_the_formula() {
    let (mut b, target, source) = neighbours();
    for (own, value) in [(Attribute::DefPenetrate, 1), (Attribute::Atk, 100)] {
        b.unit_mut(source).overwrite(own, Fp::from(value));
    }
    b.unit_mut(target).overwrite(Attribute::Res, Fp::from(20));
    does(
        &mut b,
        target,
        BuffEvent::BeingCalculateDamage,
        |_, snapshot| {
            snapshot.atk_info.damage = Some(DamageType::Arts);
            snapshot.atk_info.atk = Fp::from(50);
        },
    );
    does(
        &mut b,
        target,
        BuffEvent::BeingCalculateDamage,
        |_, snapshot| {
            let info = snapshot.atk_info;
            assert_eq!(info.damage, Some(DamageType::Arts));
            assert_eq!((info.origin_atk, info.atk), (Fp::from(100), Fp::from(50)));
        },
    );
    // Too late, and without the attack (2745F28).
    does(
        &mut b,
        source,
        BuffEvent::AfterCalculateDamage,
        |battle, snapshot| {
            assert_eq!(snapshot.atk_info.damage, None);
            snapshot.atk_info.damage = Some(DamageType::Pure);
            battle.modify_cost(None, 1);
        },
    );
    let mut hit = Modifier::default();
    let told = costs(&mut b, |b| {
        hit = b.test_damage(
            Some(source),
            target,
            DamageType::Physical,
            None,
            Fp::from(0),
            Fp::from(2),
        );
    });
    assert_eq!(told, [1]);
    assert_eq!(hit.value(), Fp::from_raw(100 * 80 * 42_949_672));
    assert_eq!(hit.damage, Some(DamageType::Arts));
}

/// F1 and F6: a node applies another modifier at once and with all its steps. The outer one then writes
/// nothing to a unit that has died of the inner one, but counts as written. Its buffs are gone by then, and
/// whoever listens to it is not.
#[test]
fn a_modifier_within_another_one_goes_through_on_its_own() {
    let (mut b, [target, source, other], log) = told(|at, b, m, ids| {
        if at == "T10" && m.value() == Fp::from(2) {
            let mut inner = eight(b, Some(ids[2]), ids[0]);
            inner.flags = Modifier::SKIP_MODIFIER_EVENT;
            assert!(b.apply_modifier(ids[0], &mut inner, false));
            assert_eq!(inner.real_delta, Fp::from(-5));
            assert!(!b.alive_or_reborn(ids[0]));
        }
    });
    b.unit_mut(target).hp = Fp::from(5);
    let mut outer = eight(&b, Some(source), target);
    outer.set_value(Fp::from(2));
    let rows = rows(&mut b, |b| {
        assert!(b.apply_modifier(target, &mut outer, false));
    });
    let expected = "T5 eT5 g5 S8 eS8 S11 eS11 T6 eT6 g6 T10 T41 O61 apply T27 finalize eT10 S61 apply \
                    eT7 g7 S21";
    assert_eq!(log.take(), expected);
    let whole = |value: i32| Fp::from(value).raw_value();
    assert_eq!(rows, [(whole(8), whole(-5)), (whole(2), 0)]);
    assert_eq!(outer.real_delta, Fp::from(0));
    assert!(b.alive_or_reborn(other));
}

/// 29EC340: a hit first gives its buffs, whatever they change, and reads its target after that. Loading let one
/// change only ATK, DEF, RES and the taunt level (stage/prefab/skill.rs `hit_buff`).
#[test]
fn a_hit_gives_its_buffs_before_it_takes_anything() {
    let (mut b, target, source) = neighbours();
    let unit = b.unit_mut(target);
    unit.overwrite(Attribute::MaxHp, Fp::from(1000));
    unit.hp = Fp::from(500);
    // The share is that of the value that was read last.
    assert_eq!(unit.max_hp(), Fp::from(1000));
    let half = buff("half", &[(Attribute::MaxHp, Operation::FinalScaler, 0.5)]);
    let half = AbilityBuff {
        data: Arc::new(half.into()),
        board: Arc::default(),
    };
    // A half of 500 is left, and a quarter of the new maximum goes.
    let done = rows(&mut b, |b| {
        b.new_buff(target, Some(source), &half, None);
        let hp = b.unit(target).max_hp();
        let mut hit = b.test_damage(
            Some(source),
            target,
            DamageType::Pure,
            Some(true),
            hp,
            Fp::from_float(0.25),
        );
        b.apply_modifier(target, &mut hit, false);
    });
    let lost = Fp::from(125).raw_value();
    assert_eq!(done, [(lost, -lost)]);
    assert_eq!(b.unit(target).hp, Fp::from(125));
}

/// H2: three things keep the last HP. Bit 3 keeps the request itself above zero, and no buff hears of an
/// attempt; a buff that consumes the attempt gives it another change; UNDEADABLE limits what is written.
#[test]
fn three_things_keep_the_last_hp() {
    let run = |flags: u32, undeadable: bool, blocks: Option<bool>| {
        let (mut b, target, _) = neighbours();
        b.unit_mut(target).hp = Fp::from(171);
        if undeadable {
            let own = flagged("undead", Flag::Undeadable);
            b.add_buff(target, None, own).unwrap();
        }
        let log = Log::default();
        for event in [BuffEvent::BeforeTrySetHpZero, BuffEvent::PostTrySetHpZero] {
            let (log, name) = (log.clone(), format!("T{}", event as u32));
            does(&mut b, target, event, move |_, _| log.say(name.clone()));
        }
        if let Some(blocks) = blocks {
            let node = consume().but("_blockThisHpSet", blocks.into());
            let event = BuffEvent::BeforeTrySetHpZero;
            b.put(target, None, passive("consumes", event, vec![node]));
        }
        let mut hit = eight(&b, None, target);
        hit.set_value(Fp::from_float(469.9));
        hit.flags = flags;
        assert!(b.apply_modifier(target, &mut hit, true));
        (b.unit(target).hp, log.take())
    };
    let last = Fp::from(1);
    let one = Modifier::DAMAGE_IS_UNDEADABLE_THIS_TIME;
    assert_eq!(run(one, false, None), (last, String::new()));
    assert_eq!(run(0, true, None), (last, "T27".into()));
    assert_eq!(run(0, false, Some(false)), (last, "T27 T82".into()));
    assert_eq!(run(0, false, Some(true)), (Fp::from(171), "T27 T82".into()));
    // `_dontConsumeWhenUndeadable`.
    assert_eq!(run(0, true, Some(false)), (last, "T27".into()));
    assert_eq!(run(0, false, None), (Fp::from(0), "T27".into()));
}

/// 276BB90-A0: every buff hears of the attempt, and the first at whose turn it is cancelled is the consumer.
/// If a later one makes a new attempt of it the unit dies, and nobody hears of a consumer (27BDB24).
#[test]
fn the_state_at_the_end_decides_and_the_first_consumer_stays() {
    for revives in [false, true] {
        let (mut b, target, _) = neighbours();
        let seen = Arc::new(Mutex::new(vec![]));
        let event = BuffEvent::BeforeTrySetHpZero;
        let consumes = |b: &mut BattleController| {
            b.put(target, None, {
                let mut own = passive("consumes", event, vec![consume()]);
                own.edit().alone = true;
                own
            })
        };
        let first = consumes(&mut b);
        consumes(&mut b);
        if revives {
            does(&mut b, target, event, |b, snapshot| {
                let unit = snapshot.modifier.source.unwrap();
                assert_eq!(snapshot.modifier.target_type(), TargetType::TrySetHpZero);
                snapshot.modifier = Modifier::zero_hp(Fp::from(-1), unit);
                assert!(unit.lock(b).is_some());
            });
        }
        let sees = Arc::clone(&seen);
        does(
            &mut b,
            target,
            BuffEvent::PostTrySetHpZero,
            move |_, snapshot| {
                sees.lock().unwrap().push(snapshot.main_buff.unwrap().uid);
            },
        );
        let mut hit = eight(&b, None, target);
        hit.set_value(Fp::from(5000));
        b.apply_modifier(target, &mut hit, false);
        assert_eq!(b.alive_or_reborn(target), !revives);
        let heard = if revives { vec![] } else { vec![first] };
        assert_eq!(*seen.lock().unwrap(), heard);
    }
}

/// H3, 27BD518 and 27BDA70: both comparisons with zero have the tolerance, and exactly the tolerance is
/// neither. T 98 comes with every write that leaves the ratio within it, not only with the one that fills.
#[test]
fn a_write_compares_with_the_tolerance() {
    let written = |hp: Fp| {
        let (mut b, target, _) = neighbours();
        b.unit_mut(target)
            .overwrite(Attribute::MaxHp, Fp::from(100));
        b.unit_mut(target).hp = Fp::from(2);
        let log = Log::default();
        for event in [BuffEvent::BeforeTrySetHpZero, BuffEvent::OwnerHpFull] {
            let (log, name) = (log.clone(), format!("T{}", event as u32));
            does(&mut b, target, event, move |_, _| log.say(name.clone()));
        }
        b.set_hp(target, hp, HpSwitches::default());
        (b.unit(target).hp.raw_value(), log.take())
    };
    assert_eq!(written(Fp::from_raw(42_949)), (0, "T27".into()));
    assert_eq!(written(Fp::from_raw(42_950)), (42_950, String::new()));
    assert_eq!(written(Fp::from_raw(42_951)), (42_951, String::new()));
    let full = Fp::from(100);
    let near = |less: f32| written(full - Fp::from_float(less)).1;
    assert_eq!(written(Fp::from(200)), (full.raw_value(), "T98".into()));
    assert_eq!([near(0.0005), near(0.002)], ["T98", ""]);
}

/// _UpdateHpRecovery 27BF374 writes each point on its own, at full HP too: four in a second, as after a loss
/// of three.
#[test]
fn each_point_of_a_recovery_is_a_write() {
    for (missing, expected) in [(0, 4), (3, 2)] {
        let (mut b, target, _) = neighbours();
        let fast = buff("fast", &[(Attribute::HpRecovery, Operation::Addition, 4.)]);
        b.add_buff(target, None, fast).unwrap();
        let unit = b.unit_mut(target);
        unit.hp = unit.max_hp() - Fp::from(missing);
        let log = Log::default();
        let told = log.clone();
        does(&mut b, target, BuffEvent::OwnerHpFull, move |_, _| {
            told.say("T98".into())
        });
        run_for(&mut b, 31);
        assert_eq!(log.take().split(' ').count(), expected);
    }
}

/// A clone of the battle that a list makes is in none of the calls, and finds no modifier whose keys it could
/// share.
#[test]
fn a_clone_within_an_event_has_no_modifier() {
    let (mut b, target, source) = neighbours();
    does(&mut b, target, BuffEvent::TakeDamage, |b, snapshot| {
        assert!(snapshot.modifier.has_key("own"));
        assert!(b.snapshot().modifier.has_key("own"));
        assert!(!b.clone().snapshot().modifier.has_key("own"));
    });
    let mut hit = eight(&b, Some(source), target);
    hit.add_key("own");
    assert!(b.apply_modifier(target, &mut hit, false));
}
