use super::ability_tests::{SPOT, load};
use super::buff_service_tests::alone;
use super::flag_tests::masked;
use super::push_tests::{push, put};
use super::recovery_tests::{gains, hurt};
use super::side_tests::{advance_until, start};
use super::*;
use crate::engine::context::AttackInfo;
use crate::engine::{
    Attribute, AttributeModifier, Buff, EnemyState, Flag, InstanceId, Modifier, ObjectPtr,
    Operation, TickEvent,
};
use crate::entity::{Character, DamageType, Masks};
use crate::math::nds;
use crate::stage::map::MotionMode;
use Attribute::*;
use Operation::*;

pub(super) fn buff(key: &str, modifiers: &[(Attribute, Operation, f32)]) -> Buff {
    let modifiers = modifiers.iter();
    Buff {
        key: key.into(),
        lifetime: None,
        modifiers: modifiers
            .map(|&(attribute, operation, value)| AttributeModifier {
                attribute,
                operation,
                value: Fp::from_float(value),
            })
            .collect(),
        flags: vec![],
    }
}

/// A hit with this final attack.
pub(super) fn struck(
    b: &mut BattleController,
    source: Option<InstanceId>,
    id: InstanceId,
    atk: Fp,
    damage: DamageType,
) {
    strike(b, source, id, &AttackInfo::new(atk, damage, Fp::from(1)));
}

/// A hit or a heal with this attack and without its calculation events.
pub(super) fn strike(
    b: &mut BattleController,
    source: Option<InstanceId>,
    id: InstanceId,
    info: &AttackInfo,
) -> bool {
    let value = b.unit(id).calculate(info, None);
    let source = source.map(|id| ObjectPtr::new(b, id));
    let target = ObjectPtr::new(b, id);
    let mut modifier = match info.damage {
        Some(DamageType::Heal) => Modifier::heal(value, source, target),
        _ => Modifier::damage(value, info, source, target),
    };
    b.apply_modifier(id, &mut modifier, false)
}

pub(super) fn stunning() -> Buff {
    flagged("stun", Flag::Stunned)
}

pub(super) fn flagged(key: &str, flag: Flag) -> Buff {
    Buff {
        flags: vec![flag],
        ..buff(key, &[])
    }
}

fn lasting(seconds: f32, buff: Buff) -> Buff {
    Buff {
        lifetime: Some(Fp::from_float(seconds)),
        ..buff
    }
}

fn add(b: &mut BattleController, id: InstanceId, buff: Buff) -> BuffId {
    b.add_buff(id, None, buff).unwrap().unwrap()
}

pub(super) fn run_for(b: &mut BattleController, ticks: u32) {
    for _ in 0..ticks {
        b.on_tick(|_, _| {});
    }
}

fn raw(b: &BattleController, id: InstanceId, attribute: Attribute) -> i64 {
    b.unit(id).get(attribute).raw_value()
}

/// The buffs of `id` by key.
pub(super) fn keys(b: &BattleController, id: InstanceId) -> Vec<&str> {
    b.unit(id)
        .buffs
        .iter()
        .map(|buff| buff.data.key.as_str())
        .collect()
}

const ONE: i64 = 1 << 32;

#[test]
fn multipliers_add_up_in_binary32_and_leave_one_by_one() {
    let (mut b, id) = hurt(&[(Attribute::Atk, Fp::from(1000))], 10);
    let half = add(&mut b, id, buff("half", &[(Atk, Multiplier, 0.5)]));
    assert_eq!(raw(&b, id, Attribute::Atk), 6_442_450_944_000);
    let rest = add(&mut b, id, buff("rest", &[(Atk, Multiplier, 0.3)]));
    assert_eq!(raw(&b, id, Attribute::Atk), 7_730_941_184_000);
    assert!(b.remove_buff(half));
    assert_eq!(raw(&b, id, Attribute::Atk), 5_583_457_536_000);
    assert!(b.remove_buff(rest) && !b.remove_buff(rest));
    assert_eq!(raw(&b, id, Attribute::Atk), 1000 * ONE);
}

#[test]
fn the_four_operations_apply_in_the_native_order() {
    for (modifiers, expected) in [
        // ((100 + 10) * 1.5 + 5) * 2.
        (
            &[
                (Atk, FinalScaler, 2.),
                (Atk, FinalAddition, 5.),
                (Atk, Multiplier, 0.5),
                (Atk, Addition, 10.),
            ][..],
            340 * ONE,
        ),
        // A scaler below zero is what it takes away (41559CC), and two are a product.
        (&[(Atk, FinalScaler, -0.25)], 75 * ONE),
        (
            &[(Atk, FinalScaler, -0.25), (Atk, FinalScaler, 0.5)],
            75 * ONE / 2,
        ),
        // The sum of multipliers stops at zero, before the last addition.
        (&[(Atk, Multiplier, -3.), (Atk, FinalAddition, 7.)], 7 * ONE),
    ] {
        let (mut b, id) = hurt(&[(Attribute::Atk, Fp::from(100))], 10);
        add(&mut b, id, buff("all", modifiers));
        assert_eq!(raw(&b, id, Attribute::Atk), expected, "{modifiers:?}");
        assert!(b.remove_buff_by_key(id, "all"));
        assert_eq!(raw(&b, id, Attribute::Atk), 100 * ONE);
    }
}

#[test]
fn modified_attributes_keep_to_their_native_limits() {
    let (mut b, id) = hurt(&[(Attribute::BaseAttackTime, Fp::from(1))], 1000);
    // 1 s at 20 and at 600; the panel keeps 1000.
    for (change, speed, period) in [(-95., 20, 21_474_836_485), (900., 1000, 715_827_883)] {
        let slow = add(
            &mut b,
            id,
            buff("speed", &[(AttackSpeed, Addition, change)]),
        );
        assert_eq!(raw(&b, id, Attribute::AttackSpeed), speed * ONE);
        let cooldown = b.part(id, 0).cooldown;
        assert_eq!(cooldown.period.raw_value(), period);
        assert!(b.remove_buff(slow));
    }
    let hit = |b: &BattleController, damage| {
        let info = AttackInfo::new(Fp::from(100), damage, Fp::from(1));
        b.unit(id).calculate(&info, None)
    };
    let floor = Fp::from(100) * Fp::from_float(0.05);
    for (key, change, physical, arts) in [
        ("more", 1e6, floor, floor),
        ("less", -1e6, 100.into(), 100.into()),
    ] {
        add(
            &mut b,
            id,
            buff(key, &[(Def, Addition, change), (Res, Addition, change)]),
        );
        assert_eq!(hit(&b, DamageType::Physical), physical, "{key}");
        // A hundredth in binary32 is a little less.
        let off = hit(&b, DamageType::Arts) - arts;
        assert!(off.raw_value().abs() < ONE / 1000, "{key}");
        assert!(b.remove_buff_by_key(id, key));
    }
    b.unit_mut(id).hp = b.unit(id).max_hp();
    add(&mut b, id, buff("max", &[(MaxHp, FinalScaler, 0.)]));
    assert_eq!((b.unit(id).max_hp(), b.unit(id).hp), (1.into(), 1.into()));
}

/// Spot, who heals itself in mode 1 with this attack time, in the frame of its first cast.
fn healing(base: Fp) -> (BattleController, InstanceId) {
    let mut run = load("main_00-01", &[(SPOT, 1, (2, 2), 1)]);
    run.initial = run.cap;
    run.stage.waves[0].fragments[0].pre_delay = 1000.;
    run.squad[0].panel.set(Attribute::BaseAttackTime, base);
    let mut b = start(run);
    b.on_tick(|_, _| {});
    let (id, _) = b.operators().next().unwrap();
    assert!(b.switch_mode(id, 1).unwrap());
    b.unit_mut(id).hp = Fp::from(500);
    advance_until(&mut b, |b| b.part(id, 1).cast.active);
    (b, id)
}

fn cooldown(b: &BattleController, id: InstanceId, ability: usize) -> i64 {
    b.part(id, ability).cooldown.remaining.raw_value()
}

#[test]
fn a_cooldown_keeps_its_progress_as_captured() {
    // The end of a skill that adds 1.3 s to 1.2 s: 60-p53 battle 0 #81701, 30 ticks after the cast,
    // and 55-a battle 3 #775207, 64 ticks after it. 70-p54 battle 0 #81438 has it 17 ticks after
    // the cast, which still runs.
    for (ticks, before, after) in [
        (17, 8_303_605_760, 3_985_730_924),
        (30, 6_442_455_040, 3_092_378_543),
        (64, 1_574_830_080, 755_918_469),
    ] {
        let (mut b, id) = healing(Fp::from_float(1.2));
        run_for(&mut b, 1);
        // Before the first cast of the skill, whose cooldown is then a full one.
        add(
            &mut b,
            id,
            buff("skill", &[(BaseAttackTime, Addition, 1.3)]),
        );
        let a = b.part_mut(id, 1);
        assert_eq!(a.cooldown.period.raw_value(), 10_737_418_240);
        a.cooldown.restart();
        run_for(&mut b, ticks);
        assert_eq!(cooldown(&b, id, 1), before);
        assert_eq!(b.part(id, 1).cast.active, ticks == 17);
        assert!(b.remove_buff_by_key(id, "skill"));
        assert_eq!(cooldown(&b, id, 1), after);
    }
    // Half of 2 s stays half.
    let (mut b, id) = healing(Fp::from(2));
    b.part_mut(id, 1).cooldown.remaining = Fp::from(1);
    add(&mut b, id, buff("fast", &[(AttackSpeed, Addition, 100.)]));
    assert_eq!(cooldown(&b, id, 1), ONE / 2);
}

#[test]
fn each_changed_attribute_rescales_the_cooldown_before_the_next_one_changes() {
    // From 1.2 s to 1.2 s at speed 150 and then to 1.3 s at that speed, 3435973973 and 3722305131
    // raw. After one tick a single step to the last period leaves 1 raw less, and after four two
    // steps to it leave 1 raw more.
    for (ticks, left) in [(1, 3_618_907_870), (4, 3_308_716_084)] {
        let (mut b, id) = healing(Fp::from_float(1.2));
        run_for(&mut b, ticks);
        let before = 5_153_960_960 - i64::from(ticks) * 143_165_440;
        assert_eq!(cooldown(&b, id, 1), before);
        let time = [
            (BaseAttackTime, Addition, 0.1),
            (AttackSpeed, Addition, 50.),
        ];
        add(&mut b, id, buff("time", &time));
        assert_eq!(cooldown(&b, id, 1), left, "{ticks}");
    }
}

#[test]
fn a_changed_rate_sees_the_old_share_until_that_changes_too() {
    let slots = [(Attribute::MaxHp, Fp::from(100))];
    let (mut b, id) = hurt(&slots, 10);
    add(
        &mut b,
        id,
        buff("share", &[(HpRecoveryByMaxHp, Addition, 0.01)]),
    );
    run_for(&mut b, 23);
    assert_eq!(b.unit(id).hp, Fp::from(10));
    // The flat rate comes first: at almost 2 a second 23 ticks are more than a period. The share
    // then takes the point that is due and leaves a rate of 1.
    let swap = [
        (HpRecovery, Addition, 1.),
        (HpRecoveryByMaxHp, Addition, -0.01),
    ];
    add(&mut b, id, buff("swap", &swap));
    assert_eq!(b.unit(id).hp, Fp::from(11));
}

#[test]
fn a_unit_that_is_not_alive_takes_no_hp_from_its_maximum() {
    // The ratio of 1 / 100000 is 42950 raw, which neither kills nor counts as alive.
    let slots = [
        (Attribute::MaxHp, Fp::from(100_000)),
        (Attribute::HpRecovery, Fp::from(150)),
    ];
    let (mut b, id) = hurt(&slots, 1);
    let min = lasting(0.01, buff("min", &[(MaxHp, Addition, -99_999.)]));
    add(&mut b, id, min);
    assert_eq!(b.unit(id).hp, Fp::EN5);
    run_for(&mut b, 5);
    assert!(keys(&b, id).is_empty());
    assert_eq!(b.unit(id).max_hp(), Fp::from(100_000));
    assert_eq!(b.unit(id).hp, Fp::EN5);
    assert!(!b.alive(id) && b.operators().count() == 1);
}

#[test]
fn scalers_multiply_in_the_order_of_the_native_set() {
    // 1000 * 1.1 * 1.2 * 1.3 truncates to 7370164061000 raw, and with 1.3 before 1.2 to 7370164062000.
    let [a, b, c] = [1.1, 1.2, 1.3].map(|value| (Atk, FinalScaler, value));
    let (twice, more) = ((Atk, FinalScaler, 2.), (Atk, Addition, 5.));
    for (first, gone, then, expected) in [
        // C takes the place of X, before A and B.
        (
            &[("x", twice), ("a", a), ("b", b)][..],
            &["x"][..],
            &[("c", c)][..],
            7_370_164_062_000,
        ),
        // B takes the place that was freed last, behind C. Any buff of the attribute has a place.
        (
            &[("a", a), ("x", more), ("y", more)],
            &["x", "y"],
            &[("b", b), ("c", c)],
            7_370_164_062_000,
        ),
        // An empty set forgets which places were freed.
        (
            &[("x", more), ("y", more), ("z", more)],
            &["x", "y", "z"],
            &[("c", c), ("a", a), ("b", b)],
            7_370_164_062_000,
        ),
        (&[], &[], &[("a", a), ("b", b), ("c", c)], 7_370_164_061_000),
    ] {
        let (mut battle, id) = hurt(&[(Attribute::Atk, Fp::from(1000))], 10);
        for &(key, modifier) in first {
            add(&mut battle, id, buff(key, &[modifier]));
        }
        for key in gone {
            assert!(battle.remove_buff_by_key(id, key));
        }
        for &(key, modifier) in then {
            add(&mut battle, id, buff(key, &[modifier]));
        }
        assert_eq!(raw(&battle, id, Attribute::Atk), expected, "{first:?}");
    }
}

#[test]
fn the_end_of_a_cast_compares_its_own_duration_with_the_current_period() {
    // A cast of 0.9 s, as long as its period then. With 0.92 s from its 13th tick on 44544024 raw
    // are left in its last one, less than half a tick, which only a cast of the current period
    // would drop (306E368-B8).
    let (mut b, id) = healing(Fp::from_float(0.9));
    let mut plain = b.clone();
    run_for(&mut b, 13);
    add(
        &mut b,
        id,
        buff("slow", &[(BaseAttackTime, Addition, 0.02)]),
    );
    run_for(&mut b, 14);
    run_for(&mut plain, 27);
    let end = |b: &BattleController| {
        let last = b.trace().unwrap().iter().rev();
        let mut ends = last.filter_map(|r| match r.event {
            Event::CastEnd { reason, after, .. } => Some((r.frame, reason, after)),
            _ => None,
        });
        ends.next()
    };
    let frame = b.fixed_frame_cnt();
    assert_eq!(end(&b), Some((frame, 0, 44_544_024)));
    // Dropped, the cooldown lets the next cast follow at once, with a full one.
    let period = Fp::from_float(0.9).raw_value();
    assert_eq!(end(&plain), Some((frame, 0, period)));
}

#[test]
fn a_change_of_the_attack_time_leaves_a_ready_ability_ready_and_a_detached_one_alone() {
    let (mut b, id) = healing(Fp::from(2));
    let fast = buff("fast", &[(AttackSpeed, Addition, 100.)]);
    let slow = buff("slow", &[(BaseAttackTime, Addition, 2.)]);
    b.unit_mut(id).hp = b.unit(id).max_hp();
    run_for(&mut b, 65);
    for buff in [fast, slow] {
        assert!(b.ready(&b.unit(id).parts[1]));
        add(&mut b, id, buff);
        assert_eq!(cooldown(&b, id, 1), 0);
    }
    let period = |b: &BattleController, i: usize| b.part(id, i).cooldown.period;
    assert_eq!(period(&b, 1), Fp::from(2));
    // Ability 0 has been detached since F1.
    b.part_mut(id, 0).cooldown.remaining = Fp::from(1);
    assert!(b.remove_buff_by_key(id, "fast"));
    assert_eq!((cooldown(&b, id, 0), period(&b, 0)), (ONE, Fp::from(2)));
    assert!(b.switch_mode(id, 0).unwrap());
    assert_eq!((cooldown(&b, id, 0), period(&b, 0)), (0, Fp::from(4)));
}

#[test]
fn a_buff_updates_only_what_depends_on_its_attributes() {
    let (mut b, id) = healing(Fp::from_float(0.9));
    run_for(&mut b, 1);
    let mut plain = b.clone();
    add(&mut b, id, buff("atk", &[(Atk, Multiplier, 0.5)]));
    assert_eq!(cooldown(&b, id, 1), cooldown(&plain, id, 1));
    // Both strike alike from here on, and have as many buffs.
    add(&mut plain, id, buff("none", &[]));
    b.unit_mut(id).overwrite(Attribute::Atk, Fp::from(4));
    plain.unit_mut(id).overwrite(Attribute::Atk, Fp::from(6));
    let count = b.trace().unwrap().len();
    let from = plain.trace().unwrap().len();
    run_for(&mut b, 100);
    run_for(&mut plain, 100);
    assert_eq!(b.trace().unwrap()[count..], plain.trace().unwrap()[from..]);
    assert_eq!(raw(&b, id, Attribute::Atk), 6 * ONE);
    assert!(b.remove_buff_by_key(id, "atk"));
    assert_eq!(raw(&b, id, Attribute::Atk), 4 * ONE);
}

#[test]
fn a_change_of_the_maximum_keeps_the_share_of_hp() {
    let (mut b, id) = hurt(&[(Attribute::MaxHp, Fp::from(1000))], 250);
    add(&mut b, id, buff("max", &[(MaxHp, Addition, 600.)]));
    assert_eq!(
        (b.unit(id).max_hp(), b.unit(id).hp),
        (1600.into(), 400.into())
    );
    assert!(b.remove_buff_by_key(id, "max"));
    assert_eq!(
        (b.unit(id).max_hp(), b.unit(id).hp),
        (1000.into(), 250.into())
    );
    // The change comes while the buff starts, before NewBuff returns, and after MarkFinish begins.
    let rows = events(&b).filter_map(|e| match *e {
        Event::Hp { before, after, .. } => Some((before / ONE, after / ONE)),
        Event::BuffOn { buff: 1.., .. } => Some((1, 1)),
        Event::BuffOff { .. } => Some((0, 0)),
        _ => None,
    });
    let rows: Vec<_> = rows.collect();
    assert_eq!(rows, [(250, 400), (1, 1), (0, 0), (400, 250)]);
}

fn events(b: &BattleController) -> impl Iterator<Item = &Event> {
    super::side_tests::events(b)
}

#[test]
fn a_change_of_the_recovery_keeps_the_time_that_has_passed() {
    const RATE: Attribute = Attribute::HpRecovery;
    let rate = |change| buff("rate", &[(HpRecovery, Addition, change)]);
    // 0.75 s are more than the half second of the new period, so the point comes with the next tick.
    let (mut b, id) = hurt(&[(RATE, Fp::from(1))], 10);
    assert_eq!(gains(&mut b, id, 23), [0; 23]);
    add(&mut b, id, rate(1.));
    assert_eq!(b.unit(id).hp, Fp::from(10));
    // 15 steps leave 2048 raw of half a second.
    let mut expected = [0; 15];
    (expected[0], expected[14]) = (1, 1);
    assert_eq!(gains(&mut b, id, 15), expected);

    // Without a rate the timer is invalid, and a new one waits a full period.
    let (mut b, id) = hurt(&[(RATE, Fp::from(1))], 10);
    run_for(&mut b, 23);
    add(&mut b, id, rate(-1.));
    assert_eq!(gains(&mut b, id, 40), [0; 40]);
    assert!(b.remove_buff_by_key(id, "rate"));
    let mut expected = [0; 30];
    expected[29] = 1;
    assert_eq!(gains(&mut b, id, 30), expected);

    // Each changed attribute takes what is due first (27C3BA0): the first one makes a point due.
    let slots = [(Attribute::MaxHp, Fp::from(100)), (RATE, Fp::from(1))];
    let (mut b, id) = hurt(&slots, 10);
    run_for(&mut b, 23);
    let both = [
        (HpRecovery, Addition, 1.),
        (HpRecoveryByMaxHp, Addition, 0.01),
    ];
    add(&mut b, id, buff("both", &both));
    assert_eq!(b.unit(id).hp, Fp::from(11));
    // A share of the maximum is a rate too, and follows the maximum.
    let (mut b, id) = hurt(&[(Attribute::MaxHp, Fp::from(100))], 10);
    add(
        &mut b,
        id,
        buff("share", &[(HpRecoveryByMaxHp, Addition, 0.5)]),
    );
    run_for(&mut b, 1);
    assert_eq!(b.unit(id).hp, Fp::from(11));
    add(&mut b, id, buff("max", &[(MaxHp, Addition, 200.)]));
    // 11 / 100 is rounded before it is multiplied.
    assert_eq!(b.unit(id).hp.raw_value(), 141_733_920_900);
    // 150 a second, five a tick, and the one that the change makes due.
    assert_eq!(gains(&mut b, id, 3), [6, 5, 5]);
}

#[test]
fn one_buff_leaves_by_its_id_or_key_and_the_others_stay() {
    let (mut b, id) = hurt(&[], 10);
    let same = [(Atk, Addition, 5.)];
    let atk = raw(&b, id, Attribute::Atk);
    let [first, second] = ["a", "b"].map(|key| add(&mut b, id, buff(key, &same)));
    assert!(b.remove_buff(first));
    assert_eq!(
        (keys(&b, id), raw(&b, id, Attribute::Atk)),
        (vec!["b"], atk + 5 * ONE)
    );
    assert!(!b.remove_buff(first) && !b.remove_buff_by_key(id, "a"));
    let again = add(&mut b, id, buff("a", &same));
    assert_ne!(again, first);
    assert!(b.remove_buff_by_key(id, "a") && !b.remove_buff(again));
    assert_eq!(keys(&b, id), ["b"]);
    assert!(b.remove_buff(second));
    assert_eq!(raw(&b, id, Attribute::Atk), atk);
}

#[test]
fn a_refused_buff_changes_nothing() {
    let (mut b, id) = hurt(&[], 10);
    add(&mut b, id, buff("held", &[(Atk, Addition, 5.)]));
    let count = b.trace().unwrap().len();
    let atk = raw(&b, id, Attribute::Atk);
    let change = [(Atk, Addition, 1.)];
    for (refused, message) in [
        (buff("", &change), "buff \"\": key: require one word"),
        (
            buff("two words", &change),
            "buff \"two words\": key: require one word",
        ),
    ] {
        let error = b.add_buff(id, None, refused).unwrap_err().to_string();
        assert!(error.starts_with(message), "{error}");
    }
    assert_eq!(
        (keys(&b, id), raw(&b, id, Attribute::Atk)),
        (vec!["held"], atk)
    );
    assert_eq!(b.trace().unwrap().len(), count);
}

/// NewBuff 274D45C asks the antis of its target before it resets the buff, and AntiStatusResistable after that.
#[test]
fn a_buff_that_its_target_refuses_has_the_rows_until_then() {
    let (b, id) = hurt(&[], 10);
    let uid = b.instance_uid(id);
    let stun = Masks {
        flags: Flag::Stunned.bit(),
        ..Masks::default()
    };
    let rows = |masks| {
        let mut b = b.clone();
        let held = b.bring(id, None, masked("held", masks)).unwrap();
        let from = b.trace().unwrap().len();
        assert_eq!(b.bring(id, None, masked("stun", stun)), None);
        let rows = b.trace().unwrap()[from..].iter().map(|r| r.event.clone());
        (held.uid + 1, rows.collect::<Vec<_>>())
    };
    let none = Event::BuffOn { uid, buff: 0 };
    let (_, found) = rows(Masks {
        antis: Flag::Stunned.bit(),
        ..Masks::default()
    });
    assert_eq!(found, [none.clone()]);
    let (buff, found) = rows(Masks {
        flags: Flag::AntiStatusResistable.bit(),
        ..Masks::default()
    });
    let new = Event::BuffNew {
        uid,
        buff,
        source: 0,
        key: "stun".into(),
    };
    assert_eq!(found, [new, none]);
}

#[test]
fn buffs_that_end_in_one_tick_leave_the_next_one_its_turn() {
    let (mut b, id) = hurt(&[], 10);
    let atk = |key, change| buff(key, &[(Atk, Addition, change)]);
    let base = raw(&b, id, Attribute::Atk);
    add(&mut b, id, lasting(0.1, atk("a", 1.)));
    add(&mut b, id, lasting(0.1, atk("b", 2.)));
    add(&mut b, id, lasting(1., atk("c", 4.)));
    // 0.1f is three ticks and a bit.
    run_for(&mut b, 3);
    assert_eq!(keys(&b, id), ["a", "b", "c"]);
    run_for(&mut b, 1);
    assert_eq!(keys(&b, id), ["c"]);
    assert_eq!(raw(&b, id, Attribute::Atk), base + 4 * ONE);
    let left = b.unit(id).buffs.iter().next().unwrap().remaining;
    assert_eq!(left, Fp::from_raw(ONE - 4 * 143_165_440));
    // 4096 raw are left after 30 ticks: no tolerance, unlike the recovery.
    run_for(&mut b, 26);
    assert_eq!(keys(&b, id), ["c"]);
    run_for(&mut b, 1);
    assert!(keys(&b, id).is_empty());
}

#[test]
fn a_buff_ends_at_zero_and_before_the_cooldown_counts() {
    // A lifetime of 31 steps ends with the 31st. As captured (60-p53 battle 0 #81698-81702), the
    // cooldown of 30 steps is rescaled to 3092378543 raw then. The finish, which finds another
    // ability there after the switch of the skill, makes it 1 more here, and the rest counts down.
    let (mut b, id) = healing(Fp::from_float(1.2));
    run_for(&mut b, 1);
    let step = b.delta_play_time_fp().raw_value();
    let skill = Buff {
        lifetime: Some(Fp::from_raw(31 * step)),
        ..buff("skill", &[(BaseAttackTime, Addition, 1.3)])
    };
    add(&mut b, id, skill);
    let a = b.part_mut(id, 1);
    a.cooldown.restart();
    run_for(&mut b, 30);
    assert_eq!(keys(&b, id), ["skill"]);
    assert_eq!(cooldown(&b, id, 1), 6_442_455_040);
    run_for(&mut b, 1);
    assert!(keys(&b, id).is_empty());
    assert_eq!(cooldown(&b, id, 1), 3_092_378_544 - step);
}

#[test]
fn a_buff_that_ends_rescales_the_cooldown_once_more_after_the_others_have_ticked() {
    // Bubble casts at F822 and ends her cast at F858. A slowness of raw -214604151500 is over in
    // F824: 10157838887 of 10301004327 become 5082330169 and then 5082330170 of 5153960960
    // (3E6EDCC), which one tick shortens. After 34 more this is exactly half a tick less the
    // tolerance, which does not count as over, and 1 raw less would.
    let squad = [(SPOT, 180, (2, 2), 1), ("char_381_bubble", 700, (2, 3), 1)];
    let mut b = start(load("main_00-01", &squad));
    run_for(&mut b, 822);
    let id = b.operators().nth(1).unwrap().0;
    let mut slow = lasting(0.05, buff("slow", &[(AttackSpeed, Addition, 0.)]));
    slow.modifiers[0].value = Fp::from_raw(-214_604_151_500);
    add(&mut b, id, slow);
    for (ticks, left) in [(1, 10_157_838_887), (1, 4_939_164_730)] {
        run_for(&mut b, ticks);
        assert_eq!(cooldown(&b, id, 0), left);
    }
    run_for(&mut b, 34);
    let uid = b.instance_uid(id);
    let casts = b.trace().unwrap().iter().filter_map(|r| match r.event {
        Event::Cast { uid: u, .. } if u == uid => Some((r.frame, None)),
        Event::CastEnd {
            uid: u,
            before,
            after,
            ..
        } if u == uid => Some((r.frame, Some((before, after)))),
        _ => None,
    });
    let casts: Vec<_> = casts.filter(|&(frame, _)| frame >= 822).collect();
    let end = (71_539_770, 71_539_770);
    assert_eq!(casts, [(822, None), (858, Some(end))]);
}

#[test]
fn a_removed_buff_is_finished_by_the_next_tick_or_the_next_buff() {
    // Its key, its flags and its values are gone at once. The second rescaling to 1.2 s adds 1 raw.
    let skill = || Buff {
        flags: vec![Flag::Stunned],
        ..buff("skill", &[(BaseAttackTime, Addition, 1.3)])
    };
    let (mut b, id) = healing(Fp::from_float(1.2));
    run_for(&mut b, 1);
    let first = add(&mut b, id, skill());
    b.part_mut(id, 1).cooldown.remaining = Fp::from_raw(6_442_455_040);
    assert!(b.remove_buff(first) && !b.remove_buff(first));
    assert!(!b.remove_buff_by_key(id, "skill"));
    assert!(keys(&b, id).is_empty() && !b.unit(id).stunned());
    assert_eq!(cooldown(&b, id, 1), 3_092_378_543);
    let mut next = b.clone();
    run_for(&mut b, 1);
    let step = b.delta_play_time_fp().raw_value();
    assert_eq!(cooldown(&b, id, 1), 3_092_378_544 - step);
    run_for(&mut b, 1);
    assert_eq!(cooldown(&b, id, 1), 3_092_378_544 - 2 * step);

    // A refused buff finishes nothing, an accepted one everything before it starts.
    assert!(next.add_buff(id, None, buff("two words", &[])).is_err());
    assert_eq!(cooldown(&next, id, 1), 3_092_378_543);
    let second = add(&mut next, id, buff("skill", &[]));
    assert!(second != first && !next.remove_buff(first));
    assert_eq!(cooldown(&next, id, 1), 3_092_378_544);
    run_for(&mut next, 1);
    assert_eq!(cooldown(&next, id, 1), 3_092_378_544 - step);
}

#[test]
fn buffs_that_end_together_finish_after_the_last_of_them_has_ended() {
    // Three ticks after the cast of 1.2 s, for one tick. Both ends come first, over 1.5 s, and then
    // two more updates at 1.2 s: 4724464645 raw. Finishing the first one before the second ends
    // would leave 1 raw less.
    let (mut b, id) = healing(Fp::from_float(1.2));
    run_for(&mut b, 3);
    let step = b.delta_play_time_fp();
    let short = |buff| Buff {
        lifetime: Some(step),
        ..buff
    };
    let fast = buff("fast", &[(AttackSpeed, Addition, 40.)]);
    let slow = buff("slow", &[(BaseAttackTime, Addition, 0.3)]);
    add(&mut b, id, short(fast));
    add(&mut b, id, short(slow));
    run_for(&mut b, 1);
    assert_eq!(cooldown(&b, id, 1), 4_724_464_645 - step.raw_value());
}

#[test]
fn a_removed_buff_that_waits_for_its_finish_does_not_end_again() {
    let (mut b, id) = hurt(&[], 10);
    let short = || lasting(0.01, buff("short", &[(Atk, Addition, 5.)]));
    let count = |b: &BattleController| {
        let off = events(b).filter(|e| matches!(e, Event::BuffOff { .. }));
        off.count()
    };
    add(&mut b, id, short());
    assert!(b.remove_buff_by_key(id, "short"));
    let mut dead = b.clone();
    // Its lifetime would be over in this tick.
    run_for(&mut b, 2);
    assert_eq!(count(&b), 1);
    struck(
        &mut dead,
        None,
        id,
        Fp::from(1_000_000),
        DamageType::Physical,
    );
    assert_eq!(count(&dead), 1);
}

#[test]
fn a_mode_switch_before_the_finish_keeps_what_the_first_pass_left() {
    // 70-p54 battle 0, F1414 (#81434-81453): the first pass, the switch, and then a second pass for
    // the ability that is attached now, whose cooldown stays at zero.
    let (mut b, id) = healing(Fp::from_float(1.2));
    run_for(&mut b, 1);
    let skill = [(Atk, Multiplier, 0.15), (BaseAttackTime, Addition, 1.3)];
    let skill = add(&mut b, id, buff("skill", &skill));
    b.part_mut(id, 1).cooldown.remaining = Fp::from_raw(8_303_605_760);
    assert!(b.remove_buff(skill) && b.switch_mode(id, 0).unwrap());
    run_for(&mut b, 1);
    let period = |i: usize| b.part(id, i).cooldown.period.raw_value();
    assert_eq!(
        (cooldown(&b, id, 1), period(1)),
        (3_985_730_924, 5_153_960_960)
    );
    assert_eq!((cooldown(&b, id, 0), period(0)), (0, 5_153_960_960));

    // 70-p54 battle 2, F950 (#448768-448774): +100 speed ends on an ability that is ready.
    let fast = add(&mut b, id, buff("fast", &[(AttackSpeed, Addition, 100.)]));
    let left = |b: &BattleController| {
        let period = b.part(id, 0).cooldown.period.raw_value();
        (period, cooldown(b, id, 0))
    };
    assert_eq!(left(&b), (2_576_980_480, 0));
    assert!(b.remove_buff(fast));
    assert_eq!(left(&b), (5_153_960_960, 0));
    run_for(&mut b, 1);
    assert_eq!(left(&b), (5_153_960_960, 0));
}

#[test]
fn the_finish_pays_the_point_that_the_first_pass_made_due() {
    // 23 ticks at 1 a second are more than the half second that comes back, but not more than the
    // second of the buff.
    let slots = [(Attribute::HpRecovery, Fp::from(2))];
    let (mut b, id) = hurt(&slots, 10);
    let slow = add(&mut b, id, buff("slow", &[(HpRecovery, Addition, -1.)]));
    run_for(&mut b, 23);
    assert!(b.remove_buff(slow));
    assert_eq!(b.unit(id).hp, Fp::from(10));
    let mut next = b.clone();
    let count = b.trace().unwrap().len();
    // The point leaves half a second, of which this tick takes one step.
    assert_eq!(
        gains(&mut b, id, 16),
        [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0]
    );
    let row = Event::Hp {
        uid: b.instance_uid(id),
        before: 10 * ONE,
        after: 11 * ONE,
    };
    assert_eq!(
        b.trace().unwrap()[count..]
            .iter()
            .filter(|r| r.event == row)
            .count(),
        1
    );
    add(&mut next, id, buff("other", &[]));
    assert_eq!(next.unit(id).hp, Fp::from(11));
}

#[test]
fn ended_buffs_finish_from_the_last_one_added_to_the_first() {
    // The maximum of 1 goes back to 1.5, and the recovery to 2 a second with a point due after 23
    // ticks at 1. The later one finishes first (GetInversedEnumerator 8C9C8FC, 86C471C). The first
    // pass leaves 300000001 raw. The ratio of 1.5 rounds it, with or without the point.
    let slots = [
        (Attribute::MaxHp, Fp::from_float(1.5)),
        (Attribute::HpRecovery, Fp::from(2)),
    ];
    let low = Fp::from_raw(200_000_001);
    for (keys, expected) in [
        (["max", "rate"], 4_594_967_296),
        (["rate", "max"], 4_594_967_297),
    ] {
        let (mut b, id) = hurt(&slots, 1);
        for key in keys {
            let modifiers = match key {
                "max" => [(MaxHp, Addition, -0.5)],
                _ => [(HpRecovery, Addition, -1.)],
            };
            add(&mut b, id, buff(key, &modifiers));
        }
        run_for(&mut b, 23);
        b.unit_mut(id).hp = low;
        for key in ["max", "rate"] {
            assert!(b.remove_buff_by_key(id, key));
        }
        run_for(&mut b, 1);
        assert_eq!(b.unit(id).hp.raw_value(), expected, "{keys:?}");
    }
}

#[test]
fn a_buff_goes_with_its_target_and_not_with_its_source() {
    let mut run = load(
        "main_00-01",
        &[(SPOT, 1, (2, 2), 1), ("char_381_bubble", 4, (2, 3), 1)],
    );
    run.initial = run.cap;
    run.stage.waves[0].fragments[0].pre_delay = 1000.;
    let mut b = start(run);
    advance_until(&mut b, |b| b.operators().count() == 2);
    let ids: Vec<_> = b.operators().map(|(id, _)| id).collect();
    let uids = [b.instance_uid(ids[0]), b.instance_uid(ids[1])];
    let base = raw(&b, ids[0], Attribute::Atk);
    let atk = || lasting(1., buff("atk", &[(Atk, Addition, 5.)]));
    let kept = b.add_buff(ids[0], Some(ids[1]), atk()).unwrap().unwrap();
    let lost = add(&mut b, ids[1], atk());
    b.finish_me(ids[1], Reason::Withdraw);
    assert!(!b.remove_buff(lost));
    let buffs = super::side_tests::buffs(&b);
    let rows = events(&b).filter_map(|e| match e {
        Event::BuffOn {
            uid,
            buff: buff @ 1..,
        } => Some((*uid, *buff, Some(buffs[buff].0))),
        Event::BuffOff { uid, buff, .. } => Some((*uid, *buff, None)),
        _ => None,
    });
    let rows: Vec<_> = rows.collect();
    let on = [(uids[0], 1, Some(uids[1])), (uids[1], 2, Some(0))];
    assert_eq!(rows, [on[0], on[1], (uids[1], 2, None)]);

    // Another unit in the same slot has nothing to do with the old one.
    let next = b.character(ids[0]).clone();
    assert_eq!(
        b.allocate(PlayerSide::Default, Some(ids[1]), "Character"),
        ids[1]
    );
    assert!(!b.remove_buff(lost));
    b.born(ids[1], |b, id| b.place_character(id, next));
    assert!(b.remove_buff_by_key(ids[1], "atk"));
    add(&mut b, ids[1], atk());
    assert!(!b.remove_buff(lost));
    assert_eq!(keys(&b, ids[1]), ["atk"]);

    // 70-p54 battle 2: what F940 and F969 leave of 1 s, whose source withdraws at F950, before F970
    // ends it (#448010-449973).
    for (ticks, left) in [(1, 4_151_801_856), (29, 4096)] {
        run_for(&mut b, ticks);
        let lifetime = b.unit(ids[0]).buffs.iter().next().unwrap().remaining;
        assert_eq!(lifetime, Fp::from_raw(left));
    }
    assert_eq!(raw(&b, ids[0], Attribute::Atk), base + 5 * ONE);
    run_for(&mut b, 1);
    assert_eq!(raw(&b, ids[0], Attribute::Atk), base);
    assert!(!b.remove_buff(kept));

    // A dead unit still lies there.
    let late = add(&mut b, ids[0], atk());
    struck(
        &mut b,
        None,
        ids[0],
        Fp::from(1_000_000),
        DamageType::Physical,
    );
    assert!(keys(&b, ids[0]).is_empty() && !b.remove_buff(late));
    assert_eq!(raw(&b, ids[0], Attribute::Atk), base);
}

#[test]
fn a_maximum_that_falls_can_kill_in_the_tick_of_the_unit() {
    // A 200000th of its HP is less than the tolerance once the maximum is 1 again.
    let (mut b, id) = hurt(
        &[
            (Attribute::MaxHp, Fp::from(1)),
            (Attribute::HpRecovery, Fp::from(150)),
        ],
        1,
    );
    let max = lasting(0.01, buff("max", &[(MaxHp, Addition, 199_999.)]));
    add(&mut b, id, max);
    add(&mut b, id, stunning());
    b.unit_mut(id).hp = Fp::from(1);
    let (count, uid) = (b.trace().unwrap().len(), b.instance_uid(id));
    run_for(&mut b, 1);
    let rows: Vec<_> = b.trace().unwrap()[count..]
        .iter()
        .map(|r| r.event.clone())
        .collect();
    let off = |buff| Event::BuffOff { uid, buff };
    let before = ONE;
    let zero = Event::HpZero {
        uid,
        no_source: 0,
        skip_reborn: 0,
    };
    assert_eq!(rows[..2], [off(1), zero]);
    assert!(rows.contains(&off(2)) && b.operators().count() == 0);
    // It neither recovers nor looks for someone to block (2B68C7C).
    let after = |e: &&Event| matches!(e, Event::Hp { .. } | Event::Search { .. });
    let lost = Event::Hp {
        uid,
        before,
        after: 0,
    };
    assert!(rows.iter().filter(after).eq([&lost]));
    assert_eq!(b.unit(id).hp, Fp::from(0));
}

#[test]
fn an_enemy_that_its_own_buff_kills_leaves_its_cursor_alone() {
    // Native asks whether it is alive before it ticks the cursor (2B8D5D8, 2B8D6D0).
    let mut b = start(load("main_00-01", &[]));
    advance_until(&mut b, |b| b.enemies().next().is_some());
    let (id, _) = b.enemies().next().unwrap();
    // The last tick before the one that passes the first checkpoint.
    let mut ahead = b.clone();
    run_for(&mut ahead, 1);
    while ahead.enemy(id).cursor_index() == 0 {
        b.clone_from(&ahead);
        run_for(&mut ahead, 1);
    }
    let max = lasting(0.01, buff("max", &[(MaxHp, Addition, 1e7)]));
    add(&mut b, id, max);
    b.unit_mut(id).hp = Fp::from_raw(100_000);
    run_for(&mut b, 1);
    assert_eq!(b.fixed_frame_cnt(), ahead.fixed_frame_cnt());
    let uid = b.instance_uid(id);
    let row = events(&b).filter_map(|e| match e {
        Event::UnitEnd {
            uid: u,
            state,
            cursor,
            position,
            ..
        } if *u == uid => Some((*state, *cursor, *position)),
        _ => None,
    });
    let (x, y) = ahead.enemy(id).map_position();
    assert_eq!(row.last(), Some((-1, 0, (x.to_bits(), y.to_bits()))));
    // It has no OnOwnerDying (2B88870). Clear finds the buff before its mark (2741AA4-AAC), and ends it as well.
    let off = events(&b).filter(|e| matches!(e, Event::BuffOff { .. }));
    assert_eq!(off.count(), 2);
}

#[test]
fn a_unit_at_the_tolerance_still_has_buffs_and_modes() {
    // It is no target, but neither dead nor gone.
    let (mut b, id) = hurt(&[], 10);
    let held = add(&mut b, id, buff("held", &[]));
    b.unit_mut(id).hp = Fp::EN5;
    assert!(!b.alive(id));
    add(&mut b, id, buff("more", &[(MaxHp, Addition, 100.)]));
    assert!(b.remove_buff(held) && b.remove_buff_by_key(id, "more"));
    assert!(b.switch_mode(id, 1).unwrap());
    assert_eq!(b.unit(id).hp, Fp::EN5);
}

#[test]
fn a_change_of_the_maximum_can_kill_in_the_call() {
    // A 200000th of the HP is no share of a maximum of 1.
    let slots = [(Attribute::MaxHp, Fp::from(200_000))];
    let (mut b, id) = hurt(&slots, 1);
    let kills = add(&mut b, id, buff("max", &[(MaxHp, FinalScaler, 0.)]));
    assert!(b.operators().count() == 0 && !b.remove_buff(kills));
    let rows: Vec<_> = events(&b)
        .filter_map(|e| match *e {
            Event::BuffNew { .. } => Some("new"),
            Event::BuffOn { .. } => Some("on"),
            Event::BuffOff { .. } => Some("off"),
            Event::HpZero { .. } => Some("zero"),
            _ => None,
        })
        .collect();
    assert_eq!(rows, ["new", "zero", "off", "on"]);

    let (mut b, id) = hurt(&[(Attribute::MaxHp, Fp::from(1))], 1);
    let grown = add(&mut b, id, buff("max", &[(MaxHp, Addition, 199_999.)]));
    b.unit_mut(id).hp = Fp::from(1);
    assert!(b.remove_buff(grown) && b.operators().count() == 0);
}

/// The modifiers of the HP as `(before, delta, after)`, with the HP of the write right before.
fn damage(b: &BattleController) -> Vec<(i64, i64, i64)> {
    let mut hp = (0, 0);
    let rows = events(b).filter_map(|e| match *e {
        Event::Hp { before, after, .. } => {
            hp = (before, after);
            None
        }
        Event::Modify {
            target_type: 0,
            real,
            ..
        } => {
            let (before, after) = std::mem::take(&mut hp);
            Some((before, real, after))
        }
        _ => None,
    });
    rows.collect()
}

fn deadly(b: &BattleController) -> bool {
    let mut events = events(b);
    events.any(|e| matches!(e, Event::HpZero { .. } | Event::Modify { applied: 0, .. }))
}

/// SetHpInternal 27BD968-D8: each value below 1 becomes 1, whatever writes it.
#[test]
fn an_undeadable_unit_never_gets_less_than_one_hp() {
    let slots = [
        (Attribute::MaxHp, Fp::from(300)),
        (Attribute::Def, Fp::from(0)),
    ];
    let (mut b, id) = hurt(&slots, 300);
    let keep = add(&mut b, id, flagged("keep", Flag::Undeadable));
    let other = add(&mut b, id, flagged("other", Flag::Undeadable));
    let hit = |b: &mut BattleController, amount: Fp| {
        struck(b, None, id, amount, DamageType::Physical);
    };
    let half = Fp::from_float(0.5);
    let mut left = Vec::new();
    for (hp, amount) in [
        (Fp::from(300), Fp::from(500)),
        (Fp::from(300), Fp::from(300)),
        (Fp::from(300), Fp::from(300) - half),
        (Fp::from(300), Fp::from(299) - half),
        (Fp::from(1), Fp::from(500)),
        // What is below 1 already rises to it.
        (half, Fp::from(500)),
    ] {
        b.unit_mut(id).hp = hp;
        hit(&mut b, amount);
        left.push(b.unit(id).hp.raw_value());
    }
    let full = 300 * ONE;
    let expected = [
        (full, -299 * ONE, ONE),
        (full, -299 * ONE, ONE),
        (full, -299 * ONE, ONE),
        (full, -299 * ONE + ONE / 2, ONE + ONE / 2),
        // 1 stays 1, which is no change.
        (0, 0, 0),
        (ONE / 2, ONE / 2, ONE),
    ];
    assert_eq!(damage(&b), expected);
    assert_eq!(left, [ONE, ONE, ONE, ONE + ONE / 2, ONE, ONE]);
    assert!(!deadly(&b));

    // One flag of two is enough, and after the last the next hit kills once.
    assert!(b.remove_buff(keep));
    hit(&mut b, Fp::from(500));
    assert_eq!(b.unit(id).hp, Fp::from(1));
    assert!(b.remove_buff(other));
    assert_eq!(b.unit(id).hp, Fp::from(1));
    hit(&mut b, Fp::from(500));
    let dead = events(&b).filter(|e| matches!(e, Event::HpZero { .. }));
    assert_eq!((dead.count(), b.operators().count()), (1, 0));
}

/// The flags change before the attributes (26FD3E0-434 and 26FD794, 26FED98-DEC and 26FF14C).
#[test]
fn a_change_of_the_maximum_leaves_one_hp_while_the_flag_is_there() {
    let maximum = |key: &str, value, flags| Buff {
        flags,
        ..buff(key, &[(MaxHp, Addition, value)])
    };
    // A 200th of the HP is half a point of a maximum of 100, and the ratio is truncated.
    let half = Fp::from_raw(2_147_483_600);
    let (mut b, id) = hurt(&[(Attribute::MaxHp, Fp::from(100))], 1);
    let max = add(&mut b, id, maximum("max", 100., vec![]));
    let keep = add(&mut b, id, flagged("keep", Flag::Undeadable));
    b.unit_mut(id).hp = Fp::from(1);
    assert!(b.remove_buff(max));
    assert_eq!(b.unit(id).hp, Fp::from(1));
    assert!(b.remove_buff(keep));

    // One buff has both: the flag is there for its start and gone for its end.
    let own = vec![Flag::Undeadable];
    let less = add(&mut b, id, maximum("less", -99., own.clone()));
    assert_eq!((b.unit(id).max_hp(), b.unit(id).hp), (1.into(), 1.into()));
    assert!(b.remove_buff(less));
    let more = add(&mut b, id, maximum("more", 100., own));
    b.unit_mut(id).hp = Fp::from(1);
    assert!(b.remove_buff(more));
    assert_eq!(b.unit(id).hp, half);

    // The flag alone writes nothing; the next point of recovery adds to what is left.
    add(&mut b, id, flagged("keep", Flag::Undeadable));
    assert_eq!(b.unit(id).hp, half);
    add(&mut b, id, buff("rate", &[(HpRecovery, Addition, 30.)]));
    run_for(&mut b, 1);
    assert_eq!(b.unit(id).hp, half + Fp::from(1));
    assert!(!deadly(&b));
}

#[test]
fn an_undeadable_enemy_keeps_its_place_until_the_flag_is_gone() {
    let mut b = start(load("main_00-01", &[]));
    advance_until(&mut b, |b| b.enemies().next().is_some());
    let (id, _) = b.enemies().next().unwrap();
    add(&mut b, id, lasting(1., flagged("keep", Flag::Undeadable)));
    let hit = |b: &mut BattleController| {
        struck(b, None, id, Fp::from(1_000_000), DamageType::Arts);
        b.alive(id)
    };
    assert!(hit(&mut b) && !deadly(&b));
    run_for(&mut b, 30);
    assert!(hit(&mut b) && !deadly(&b));
    run_for(&mut b, 1);
    assert!(!hit(&mut b) && deadly(&b));
}

#[test]
fn a_buff_with_a_lifetime_within_the_tolerance_of_zero_does_not_stay() {
    // Native takes a buff off before it enables it if MathUtil.IsZero accepts its lifetime
    // (273E870-8A4, 274D72C). `add_buff` refused it before.
    let (mut b, id) = hurt(&[], 10);
    let stun = |raw| Buff {
        lifetime: Some(Fp::from_raw(raw)),
        ..stunning()
    };
    let from = b.trace().unwrap().len();
    for raw in [0, 42_949, -42_949] {
        assert_eq!(b.add_buff(id, None, stun(raw)), Ok(None));
    }
    let rows = b.trace().unwrap()[from..].iter().map(|r| match r.event {
        Event::BuffNew { .. } => "new",
        Event::BuffOff { .. } => "off",
        Event::BuffOn { buff: 0, .. } => "none",
        ref other => panic!("{other:?}"),
    });
    assert_eq!(rows.collect::<Vec<_>>(), ["new", "off", "none"].repeat(3));
    assert!(keys(&b, id).is_empty() && !b.unit(id).stunned());
    let short = add(&mut b, id, stun(42_950));
    assert!(b.unit(id).stunned() && b.remove_buff(short));

    // Only a remaining time from zero up counts down (2744640).
    add(&mut b, id, stun(-42_950));
    run_for(&mut b, 60);
    assert!(b.unit(id).stunned());
}

/// Lets `id` recover a point each second instead of two, for the next 16 to 28 ticks. The end of
/// that makes a point due, which only the finish of the buff pays ([`speed_up`]).
fn slow_down(b: &mut BattleController, id: InstanceId) {
    let base = 2. - Fp::from_raw(raw(b, id, Attribute::HpRecovery)).as_float();
    add(b, id, buff("base", &[(HpRecovery, Addition, base)]));
    add(b, id, buff("slow", &[(HpRecovery, Addition, -1.)]));
}

fn speed_up(b: &mut BattleController, id: InstanceId) {
    let before = b.unit(id).hp;
    assert!(b.remove_buff_by_key(id, "slow"));
    assert_eq!(b.unit(id).hp, before);
}

/// The points that each of `ids` has recovered from row `from` on.
fn paid<const N: usize>(b: &BattleController, from: usize, ids: [InstanceId; N]) -> [usize; N] {
    let payers = payers(b, from);
    let uids = ids.map(|id| b.instance_uid(id));
    uids.map(|uid| payers.iter().filter(|&&own| own == uid).count())
}

#[test]
fn a_cast_finishes_the_ended_buffs_of_its_unit_and_an_impact_those_of_both() {
    // 18 ticks after the cast comes the effect (OnAbilitySpellOn 2769688), 21 the impact, which
    // finishes those of the target (OnBeforeApplyingModifier 275E61C) and of the source
    // (OnOutputModifier 275F82C), and 30 the end (OnAbilityFinish 2768A28).
    for (tick, expected) in [
        (17, [0, 0]),
        (18, [1, 0]),
        (19, [0, 0]),
        (21, [1, 1]),
        (22, [0, 0]),
        (30, [1, 0]),
    ] {
        let (mut b, spot, bubble, _) = super::heal_tests::cast_at_bubble();
        for id in [spot, bubble] {
            b.unit_mut(id).hp = Fp::from(100);
        }
        run_for(&mut b, 1);
        slow_down(&mut b, spot);
        slow_down(&mut b, bubble);
        run_for(&mut b, tick - 2);
        let mut from = 0;
        // Both units have ticked, and the ball has not.
        b.on_tick(|b, event| {
            if event == TickEvent::Tick(bubble) {
                [spot, bubble].map(|id| speed_up(b, id));
                from = b.trace().unwrap().len();
            }
        });
        // 16 ticks are what it takes: before that no point can be due.
        assert_eq!(paid(&b, from, [spot, bubble]), expected, "{tick}");
    }
}

#[test]
fn the_end_of_a_cast_finishes_ended_buffs_before_it_looks_at_the_cooldown() {
    // Bubble casts at F822. Slower by 5961226347 raw she has 72546684 of 5226502524 raw left in
    // F858. The end of the slowness leaves 71539769 and its finish 71539770, and from that on it is
    // not over within half a tick (306E2D8), so she does not cast again in that frame.
    let squad = [(SPOT, 180, (2, 2), 1), ("char_381_bubble", 700, (2, 3), 1)];
    let mut b = start(load("main_00-01", &squad));
    run_for(&mut b, 822);
    let id = b.operators().nth(1).unwrap().0;
    let mut slow = buff("slow", &[(AttackSpeed, Addition, 0.)]);
    slow.modifiers[0].value = Fp::from_raw(-5_961_226_347);
    add(&mut b, id, slow);
    run_for(&mut b, 35);
    let from = b.trace().unwrap().len();
    b.on_tick(|b, event| {
        if event == TickEvent::Phase(Phase::BattleSystems) {
            assert_eq!(cooldown(b, id, 0), 72_546_684);
            assert!(b.remove_buff_by_key(id, "slow"));
            assert_eq!(cooldown(b, id, 0), 71_539_769);
        }
    });
    let uid = b.instance_uid(id);
    let rows = b.trace().unwrap()[from..]
        .iter()
        .filter_map(|r| match r.event {
            Event::CastEnd {
                uid: u,
                before,
                after,
                ..
            } if u == uid => Some((before, after)),
            Event::Cast { uid: u, .. } if u == uid => Some((0, 0)),
            _ => None,
        });
    assert!(rows.eq([(71_539_769, 71_539_770)]));
}

#[test]
fn a_hit_finishes_the_ended_buffs_of_its_target_first() {
    for (atk, cancels, pays, delta, cancel) in [
        (100, false, true, -100 * ONE, None),
        (100, true, true, 0, Some(1)),
        // An amount of zero is cancelled before anything asks the target (27AA040).
        (0, false, false, 0, Some(0)),
        (0, true, false, 0, Some(0)),
    ] {
        let (mut b, id) = hurt(
            &[
                (Attribute::Def, Fp::from(0)),
                (Attribute::MaxHp, Fp::from(1000)),
            ],
            500,
        );
        slow_down(&mut b, id);
        run_for(&mut b, 20);
        if cancels {
            let flags = vec![Flag::Invincible];
            add(
                &mut b,
                id,
                Buff {
                    flags,
                    ..buff("shield", &[])
                },
            );
        }
        speed_up(&mut b, id);
        let from = b.trace().unwrap().len();
        struck(&mut b, None, id, Fp::from(atk), DamageType::Physical);
        let (uid, amount) = (b.instance_uid(id), i64::from(atk) * ONE);
        let (before, after) = (500 * ONE, 501 * ONE);
        let point = Event::Hp { uid, before, after };
        let mut expected = vec![point; usize::from(pays)];
        let before = if pays { after } else { before };
        expected.extend(struck_rows(uid, before, amount, delta, cancel));
        let rows = b.trace().unwrap()[from..].iter().map(|r| r.event.clone());
        assert_eq!(rows.collect::<Vec<_>>(), expected, "{atk} {cancels}");
    }
}

/// The rows of a physical hit by nobody: the write, if it changes anything, and the end of the modifier.
fn struck_rows(uid: u32, before: i64, amount: i64, real: i64, cancel: Option<i32>) -> Vec<Event> {
    let write = Event::Hp {
        uid,
        before,
        after: before + real,
    };
    let end = Event::Modify {
        uid,
        source: 0,
        target_type: 0,
        damage_type: DamageType::Physical as i32,
        amount,
        real,
        applied: cancel.is_none().into(),
        reason: cancel.unwrap_or(0),
    };
    (real != 0)
        .then_some(write)
        .into_iter()
        .chain([end])
        .collect()
}

#[test]
fn an_amount_within_the_tolerance_of_zero_does_nothing() {
    // The floor of 5 % (raw factor 214748368) of 858993 raw is 42949 raw, of 859014 it is 42950.
    let slots = [
        (Attribute::Def, Fp::from(500)),
        (Attribute::MaxHp, Fp::from(1000)),
    ];
    for (atk, amount, delta, cancel) in [
        (858_993, 42_949, 0, Some(0)),
        (859_014, 42_950, -42_950, None),
    ] {
        let (mut b, id) = hurt(&slots, 500);
        let from = b.trace().unwrap().len();
        struck(&mut b, None, id, Fp::from_raw(atk), DamageType::Physical);
        let uid = b.instance_uid(id);
        let expected = struck_rows(uid, 500 * ONE, amount, delta, cancel);
        let rows = b.trace().unwrap()[from..].iter().map(|r| r.event.clone());
        assert_eq!(rows.collect::<Vec<_>>(), expected, "{atk}");
    }
    // A heal of nothing too.
    let (mut b, id) = hurt(&slots, 500);
    struck(&mut b, None, id, Fp::from_raw(42_949), DamageType::Heal);
    assert_eq!(b.unit(id).hp, Fp::from(500));
}

#[test]
fn the_end_of_a_flag_finishes_the_buffs_that_ended_before() {
    // RemoveModifier reports each flag (26FE084), before the buff itself counts as ended
    // (2741AA4, 2741AAC, 276CFB8).
    let (mut b, id) = hurt(&[], 10);
    slow_down(&mut b, id);
    add(&mut b, id, buff("plain", &[]));
    add(&mut b, id, stunning());
    run_for(&mut b, 20);
    speed_up(&mut b, id);
    assert!(b.remove_buff_by_key(id, "plain"));
    assert_eq!(b.unit(id).hp, Fp::from(10));
    assert!(b.remove_buff_by_key(id, "stun"));
    assert_eq!(b.unit(id).hp, Fp::from(11));
}

/// A buff that doubles the maximum and ends in the update after `ticks` others.
fn doubled(b: &BattleController, id: InstanceId, ticks: i32) -> Buff {
    let step = b.delta_play_time_fp();
    Buff {
        lifetime: Some(step * Fp::from(ticks + 1)),
        ..buff("max", &[(MaxHp, Addition, b.unit(id).max_hp().as_float())])
    }
}

#[test]
fn a_new_cast_and_the_end_of_the_birth_finish_ended_buffs_before_others_tick() {
    // With 20 HP the point comes before the maximum halves, 21 / 2, and not after, 20 / 2 + 1.
    let half = 10.5;
    // OnOwnerLocate 275D01C and OnOwnerBornExit 275D3D0, in F32.
    let (mut b, id) = hurt(&[], 10);
    run_for(&mut b, 9);
    slow_down(&mut b, id);
    let max = doubled(&b, id, 21);
    add(&mut b, id, max);
    run_for(&mut b, 21);
    speed_up(&mut b, id);
    assert_eq!((b.fixed_frame_cnt(), b.character(id).state()), (31, 7));
    run_for(&mut b, 1);
    assert_eq!(
        (b.character(id).state(), b.unit(id).hp.as_float()),
        (1, half)
    );

    // OnBeforeAttack 276B3CC and OnAbilityStart 27652D0, in the state poll.
    let (mut b, spot, bubble, frame) = super::heal_tests::cast_at_bubble();
    b.unit_mut(bubble).hp = Fp::from(1);
    let mut ahead = b.clone();
    let casting = |b: &BattleController| {
        let cast = &b.part(spot, 1).cast;
        cast.active && cast.frame > frame
    };
    advance_until(&mut ahead, casting);
    let next = ahead.fixed_frame_cnt();
    while b.fixed_frame_cnt() < next - 22 {
        run_for(&mut b, 1);
    }
    slow_down(&mut b, spot);
    b.unit_mut(spot).hp = Fp::from(10);
    let max = doubled(&b, spot, 21);
    add(&mut b, spot, max);
    run_for(&mut b, 21);
    speed_up(&mut b, spot);
    run_for(&mut b, 1);
    assert!(casting(&b) && b.fixed_frame_cnt() == next);
    assert_eq!(b.unit(spot).hp.as_float(), half);
}

#[test]
fn a_block_that_begins_or_ends_finishes_the_ended_buffs_of_both() {
    // The slime spawns before Spot and so ticks before him.
    let mut b = start(load("main_00-01", &[(SPOT, 300, (2, 2), 1)]));
    advance_until(&mut b, |b| b.operators().next().is_some());
    let (spot, _) = b.operators().next().unwrap();
    let mut ahead = b.clone();
    let held = |b: &BattleController| b.blocked_by(spot).first().copied();
    advance_until(&mut ahead, |b| held(b).is_some());
    let slime = held(&ahead).unwrap();
    let frame = ahead.fixed_frame_cnt();
    let ready = |b: &mut BattleController, frame: u32| {
        while b.fixed_frame_cnt() < frame - 20 {
            run_for(b, 1);
        }
        for id in [spot, slime] {
            b.unit_mut(id).hp = b.unit(id).max_hp() - Fp::from(20);
            slow_down(b, id);
        }
        run_for(b, 19);
    };
    // OnOwnerBlockeeChanged 276D36C, from RegisterBlocker 2B8084C. Its own update has finished
    // those of Spot in this tick.
    let mut begins = b.clone();
    ready(&mut begins, frame);
    let from = begins.trace().unwrap().len();
    begins.on_tick(|b, event| {
        if event == TickEvent::Tick(slime) {
            speed_up(b, slime);
        }
    });
    assert_eq!(
        (held(&begins), paid(&begins, from, [slime])),
        (Some(slime), [1])
    );

    // From UnregisterBlocker 2B80EAC and Character.OnBlockeeChanged 2B67FBC: of whom stays.
    ready(&mut b, frame + 21);
    [spot, slime].map(|id| speed_up(&mut b, id));
    let ends = |b: &BattleController, gone: InstanceId, reason| {
        let mut b = b.clone();
        let from = b.trace().unwrap().len();
        if let Reason::HpZero = reason {
            b.unit_mut(gone).hp = Fp::from(0);
        }
        b.finish_me(gone, reason);
        paid(&b, from, [spot, slime])
    };
    assert_eq!(ends(&b, slime, Reason::HpZero), [1, 0]);
    assert_eq!(ends(&b, spot, Reason::Withdraw), [0, 1]);
}

/// A block count out of the range of its number lets every enemy go, and there is none left to look for.
#[test]
fn a_block_count_out_of_range_releases_everyone() {
    let (mut b, spot) = crowd();
    let mut most = buff("most", &[(BlockCnt, Addition, 0.)]);
    most.modifiers[0].value =
        Fp::from_raw(i64::MAX) - Fp::from(b.unit(spot).int(Attribute::BlockCnt));
    b.add_buff(spot, None, most).unwrap();
    assert!(b.unit(spot).int(Attribute::BlockCnt) < 0);
    assert!(b.blocked_by(spot).is_empty());
}

/// Spot in the way of slimes, all with many HP, as he blocks three of them.
pub(super) fn crowd() -> (BattleController, InstanceId) {
    let mut run = load("main_00-01", &[(SPOT, 300, (2, 2), 1)]);
    let enemies = run.enemies.iter_mut().map(|enemy| &mut enemy.panel);
    for panel in enemies.chain([&mut run.squad[0].panel]) {
        panel.set(Attribute::MaxHp, Fp::from(100_000));
    }
    run.squad[0].panel.set(Attribute::BlockCnt, Fp::from(3));
    let mut b = start(run);
    advance_until(&mut b, |b| b.operators().next().is_some());
    let (spot, _) = b.operators().next().unwrap();
    advance_until(&mut b, |b| b.blocked_by(spot).len() == 3);
    (b, spot)
}

/// The rows of `id` from row `from` on that tell of its casts and its state.
fn acts(b: &BattleController, from: usize, id: InstanceId) -> Vec<(u32, String)> {
    let own = b.instance_uid(id);
    let rows = b.trace().unwrap()[from..].iter();
    let rows = rows.filter_map(|r| {
        let word = match r.event {
            Event::Cast { uid, .. } if uid == own => "cast".into(),
            Event::Effect { uid, .. } if uid == own => "effect".into(),
            Event::CastEnd { uid, reason, .. } if uid == own => format!("end {reason}"),
            Event::UnitState { uid, from, to } if uid == own => format!("{from}>{to}"),
            _ => return None,
        };
        Some((r.frame, word))
    });
    rows.collect()
}

/// Character.States.AttackState.OnTick 2B738C8 (100-p57-k #87732-87740) and Enemy.CombatWrapper 2B9EE50.
#[test]
fn a_disarmed_unit_starts_no_attack_and_only_an_operator_stops_its_own() {
    let (mut b, spot) = crowd();
    let slime = b.blocked_by(spot)[0];
    let casting = |b: &BattleController, id: InstanceId| {
        let mut abilities = b.unit(id).parts.iter().map(|a| b.ability(a));
        abilities.any(|a| a.cast.active)
    };
    for (id, stops) in [(spot, true), (slime, false)] {
        advance_until(&mut b, |b| !casting(b, id));
        advance_until(&mut b, |b| casting(b, id));
        let mut b = b.clone();
        let from = b.trace().unwrap().len();
        let next = b.fixed_frame_cnt() + 1;
        let disarm = add(&mut b, id, flagged("disarm", Flag::ForceDisarmed));
        run_for(&mut b, 120);
        let rows = acts(&b, from, id);
        if stops {
            let expected = [(next, "end 1".to_owned()), (next, "2>1".to_owned())];
            assert_eq!(rows, expected);
        } else {
            let words: Vec<_> = rows.iter().map(|(_, word)| &**word).collect();
            assert_eq!(words, ["effect", "end 0"]);
        }
        assert_eq!(b.blocked_by(spot).len(), 3);
        assert!(b.remove_buff(disarm));
        let from = b.trace().unwrap().len();
        run_for(&mut b, 5);
        assert!(acts(&b, from, id).iter().any(|(_, word)| word == "cast"));
    }
}

/// Attributes.GetAbnormalFlag 2700480 asks for the immunity (+28) before the flag (+20).
#[test]
fn an_immunity_hides_a_stun_that_counts_down_all_the_same() {
    let (mut b, spot) = crowd();
    let mut plain = b.clone();
    let mut immune = alone("immune");
    immune.edit().masks.immunes = Flag::Stunned.bit();
    let immune = b.bring(spot, None, immune).unwrap();
    for b in [&mut b, &mut plain] {
        add(b, spot, lasting(1., stunning()));
        run_for(b, 10);
    }
    let stunned = |b: &BattleController| b.character(spot).state() == Character::STUN;
    assert!(!stunned(&b) && b.blocked_by(spot).len() == 3);
    // It hides no other flag.
    let free = add(&mut b, spot, flagged("free", Flag::HealFree));
    assert!(b.unit(spot).has(Flag::HealFree) && b.remove_buff(free));
    assert!(stunned(&plain) && b.remove_buff(immune));
    for b in [&mut b, &mut plain] {
        run_for(b, 1);
        assert!(stunned(b));
        advance_until(b, |b| !stunned(b));
    }
    assert_eq!(b.fixed_frame_cnt(), plain.fixed_frame_cnt());
}

/// BlockManager.UpdateBlockees 2BB24D0: Kazemaru lets go of what she blocks as the buff starts to act, and
/// blocks nothing as it ends (100-p57-k #87678, #166664).
#[test]
fn a_lower_block_count_releases_the_last_enemies_at_once() {
    let (mut b, spot) = crowd();
    let held = |b: &BattleController| b.blocked_by(spot);
    let all = held(&b);
    let after = |operation, value| {
        let mut b = b.clone();
        let from = b.trace().unwrap().len();
        let count = add(&mut b, spot, buff("count", &[(BlockCnt, operation, value)]));
        let rows = b.trace().unwrap()[from..].iter();
        let released = rows.filter_map(|r| match r.event {
            Event::Unblock { enemy, volume, .. } => Some((enemy, volume)),
            _ => None,
        });
        let released: Vec<_> = released.collect();
        (b, count, released)
    };
    let uids: Vec<_> = all.iter().map(|&enemy| b.instance_uid(enemy)).collect();
    let (less, _, released) = after(Addition, -1.);
    assert_eq!(
        (held(&less), released),
        (all[..2].to_vec(), vec![(uids[2], 2)])
    );
    // 1.5 is 2 (2700408), and more changes nothing yet.
    let (half, ..) = after(FinalScaler, 0.5);
    assert_eq!(held(&half), all[..2]);
    let (more, _, released) = after(Addition, 1.);
    assert_eq!((held(&more), released), (all.clone(), vec![]));

    let (mut none, count, released) = after(FinalScaler, 0.);
    assert_eq!(held(&none), []);
    assert_eq!(released, [(uids[2], 2), (uids[1], 1), (uids[0], 0)]);
    // It searches in each third update.
    let mut kept = none.clone();
    run_for(&mut kept, 3);
    assert_eq!(held(&kept), []);
    assert!(none.remove_buff(count));
    assert_eq!(held(&none), []);
    run_for(&mut none, 3);
    assert_eq!(held(&none).len(), 3);

    // The volume of an enemy is another number, but one that can hold nobody itself is let go (2B887A0-C4).
    add(&mut b, all[2], buff("more", &[(BlockCnt, Addition, 1.)]));
    assert_eq!(held(&b), all);
    add(&mut b, all[1], buff("none", &[(BlockCnt, FinalScaler, 0.)]));
    assert_eq!(held(&b), [all[0], all[2]]);
}

#[test]
fn a_push_and_its_end_finish_the_ended_buffs_of_the_enemy() {
    // A slime on its way to Spot, who neither blocks nor strikes it yet.
    let mut run = load("main_00-01", &[(SPOT, 1, (3, 3), 1)]);
    run.initial = run.cap;
    let mut b = start(run);
    let near = |b: &BattleController| b.enemies().any(|(_, e)| e.map_position().0 < 6.);
    advance_until(&mut b, near);
    let spot = b.operators().next().unwrap().0;
    let id = b.enemies().next().unwrap().0;
    let hurt = |b: &mut BattleController| {
        b.unit_mut(id).hp = Fp::from(10);
        slow_down(b, id);
    };
    // OnOwnerAbnormalFlagDirty 276CFB8, for the BLOCK_FREE that UNBALANCE adds.
    let mut begins = b.clone();
    hurt(&mut begins);
    run_for(&mut begins, 20);
    speed_up(&mut begins, id);
    let from = begins.trace().unwrap().len();
    push(&mut begins, spot, id, 1);
    assert_eq!(paid(&begins, from, [id]), [1]);

    // The ended buffs of the next update finish before the others tick, as at the end of the birth.
    let slides = |b: &BattleController| b.enemy(id).state() == Some(EnemyState::Unbalance);
    let wound = |b: &mut BattleController| {
        hurt(b);
        let max = doubled(b, id, 21);
        add(b, id, max);
    };
    let halves = |b: &mut BattleController| {
        speed_up(b, id);
        let (before, max) = (b.unit(id).hp.as_float(), b.unit(id).max_hp().as_float());
        run_for(b, 1);
        assert_eq!(b.unit(id).max_hp().as_float() * 2., max);
        b.unit(id).hp.as_float() == (before + 1.) / 2.
    };
    // OnCollideWithHighLand 276D82C: along the tiles below, but not beside low tiles, nor in the air,
    // nor without a push.
    let down = |down: f32| Some((1., -down));
    for (y, push, ground, finishes) in [
        (1.9, down(0.3), true, true),
        (2.45, down(0.), true, false),
        (1.9, down(0.3), false, false),
        (1.8, None, true, false),
    ] {
        let mut b = b.clone();
        put(&mut b, id, (6.5, y));
        b.change_path(
            id,
            if ground {
                MotionMode::Walk
            } else {
                MotionMode::Fly
            },
        );
        if push.is_none() {
            b.add_buff(id, None, stunning()).unwrap();
        }
        wound(&mut b);
        run_for(&mut b, 15);
        if let Some(direction) = push {
            b.knock_back(id, nds(direction), 450., true);
        }
        run_for(&mut b, 6);
        assert_eq!(halves(&mut b), finishes, "{y} {push:?} {ground}");
        assert_eq!(slides(&b), push.is_some());
    }
    // OnBeforeExitUnbalancedState 276DBE0.
    push(&mut b, spot, id, 1);
    let mut ahead = b.clone();
    advance_until(&mut ahead, |b| !slides(b));
    let end = ahead.fixed_frame_cnt();
    while b.fixed_frame_cnt() < end - 22 {
        run_for(&mut b, 1);
    }
    wound(&mut b);
    run_for(&mut b, 21);
    assert!(slides(&b));
    assert!(halves(&mut b));
    assert!(!slides(&b));
}

#[test]
fn the_end_of_the_game_finishes_ended_buffs() {
    // BattleController._DoFinishGame 26D36F4 for each unit that is alive.
    let (mut b, id) = hurt(&[], 10);
    slow_down(&mut b, id);
    run_for(&mut b, 20);
    speed_up(&mut b, id);
    b.finish_game(GameResult::Lose, false, None);
    assert_eq!(b.unit(id).hp, Fp::from(11));
}

#[test]
fn every_buff_ticks_once_whatever_the_end_of_another_takes_off_the_list() {
    // The end of the stun finishes the plain one that ended before it (276CFB8). Tick walks a copy
    // of the list (8C9C588-61C), so the shield behind them has its turn all the same.
    let (mut b, id) = hurt(&[], 10);
    let step = b.delta_play_time_fp();
    let lifetimes = [
        ("plain", None, 1),
        ("stun", Some(Flag::Stunned), 1),
        ("shield", Some(Flag::Invincible), 1),
        ("last", None, 3),
    ];
    for (key, flag, ticks) in lifetimes {
        let lasting = Buff {
            lifetime: Some(step * Fp::from(ticks)),
            flags: flag.into_iter().collect(),
            ..buff(key, &[])
        };
        add(&mut b, id, lasting);
    }
    run_for(&mut b, 1);
    assert_eq!(keys(&b, id), ["last"]);
    let left = b.unit(id).buffs.iter().next().unwrap().remaining;
    assert_eq!(left, step * Fp::from(2));
}

#[test]
fn a_refund_finishes_the_ended_buffs_of_the_operator_before_the_cost_changes() {
    // Withdraw 2B608AC gives the operator as the source of the cost, whose OnOutputModifier
    // (26ED2F4, 275F82C) comes before SetCost 26ED414 and FinishMe: 70-p54 #448759-448763.
    let mut run = load("main_00-01", &[(SPOT, 1, (2, 2), 1)]);
    run.initial = run.cap - 10;
    run.period = Fp::from(1000);
    run.operations.push(crate::stage::squad::OpLog {
        stamp: 2.,
        command: crate::stage::squad::Command::Withdraw,
        ..run.operations[0].clone()
    });
    let mut b = start(run);
    run_for(&mut b, 40);
    let (id, _) = b.operators().next().unwrap();
    let uid = b.instance_uid(id);
    b.unit_mut(id).hp = Fp::from(10);
    slow_down(&mut b, id);
    run_for(&mut b, 19);
    let mut from = 0;
    b.on_tick(|b, event| {
        if event == TickEvent::Phase(Phase::PlayerOrReplayInput) {
            speed_up(b, id);
            from = b.trace().unwrap().len();
        }
    });
    let rows = b.trace().unwrap()[from..].iter();
    let words = rows.filter_map(|r| match &r.event {
        Event::Hp { uid: u, after, .. } if *u == uid => Some(("hp", *after)),
        Event::Log { log_type: 9, .. } => Some(("cost", 0)),
        Event::CostMod { uid: u, .. } if *u == uid => Some(("cost_mod", 0)),
        Event::Log {
            log_type: 3,
            source,
            extra,
            ..
        } if source.uid == uid && extra == "4" => Some(("finish", 0)),
        _ => None,
    });
    let expected = [
        ("cost_mod", 0),
        ("hp", 11 * ONE),
        ("cost", 0),
        ("finish", 0),
    ];
    assert!(words.eq(expected));
}

/// The UIDs of the points of recovery from row `from` on, which are all that anything but a modifier writes.
fn payers(b: &BattleController, from: usize) -> Vec<u32> {
    let mut writes = Vec::new();
    for r in &b.trace().unwrap()[from..] {
        match r.event {
            Event::Hp { uid, before, after } => writes.push((uid, after - before)),
            // Its own write is the last one before its end.
            Event::Modify {
                uid,
                target_type: 0,
                real,
                ..
            } if real != 0 => assert_eq!(writes.pop(), Some((uid, real))),
            _ => {}
        }
    }
    assert!(writes.iter().all(|&(_, by)| by == ONE), "{writes:?}");
    writes.into_iter().map(|(uid, _)| uid).collect()
}

#[test]
fn a_heal_finishes_the_ended_buffs_of_its_target_and_then_of_its_source() {
    // CalculateHeal leaves the events of the calculation out (2735BE8-F0), and an amount of zero
    // reaches neither unit (27AA040). The others are 27AA09C and 27AA114.
    for (atk, hit) in [(42_949, false), (42_950, true)] {
        let (mut b, spot, bubble, _) = super::heal_tests::cast_at_bubble();
        for id in [spot, bubble] {
            b.unit_mut(id).hp = Fp::from(100);
        }
        run_for(&mut b, 1);
        slow_down(&mut b, spot);
        slow_down(&mut b, bubble);
        let mut weak = buff("weak", &[(Atk, Addition, 0.)]);
        weak.modifiers[0].value = Fp::from_raw(atk) - b.unit(spot).atk();
        add(&mut b, spot, weak);
        run_for(&mut b, 19);
        let mut from = 0;
        // The ball hits after both units have ticked.
        b.on_tick(|b, event| {
            if event == TickEvent::Tick(bubble) {
                [spot, bubble].map(|id| speed_up(b, id));
                from = b.trace().unwrap().len();
            }
        });
        let uids = [bubble, spot].map(|id| b.instance_uid(id));
        let mut rows = b.trace().unwrap()[from..].iter();
        assert!(rows.any(
            |r| matches!(r.event, Event::Modify { target_type: 0, amount, .. } if amount == atk)
        ));
        assert_eq!(payers(&b, from), if hit { &uids[..] } else { &[] }, "{atk}");
    }
}

#[test]
fn damage_finishes_the_ended_buffs_of_its_source_in_the_calculation() {
    // OnCalculateDamage 2764548 comes before the amount is known, and so for one of zero too, which
    // then reaches nobody. After it the target finishes its own.
    for (atk, damage, target_pays) in [
        (0, DamageType::Physical, false),
        (0, DamageType::Arts, false),
        (100, DamageType::Physical, true),
        (100, DamageType::Arts, true),
    ] {
        let (mut b, spot, bubble, _) = super::heal_tests::cast_at_bubble();
        for id in [spot, bubble] {
            b.unit_mut(id).hp = Fp::from(500);
            slow_down(&mut b, id);
        }
        // Not in a tick with an event of the cast.
        run_for(&mut b, 25);
        [spot, bubble].map(|id| speed_up(&mut b, id));
        let from = b.trace().unwrap().len();
        let mut hit = b.test_damage(
            Some(spot),
            bubble,
            damage,
            Some(true),
            Fp::from(atk),
            Fp::from(1),
        );
        b.apply_modifier(bubble, &mut hit, false);
        let uids = [spot, bubble].map(|id| b.instance_uid(id));
        assert_eq!(
            payers(&b, from),
            uids[..1 + usize::from(target_pays)],
            "{atk}"
        );
    }
}

/// Buff._PreprocessDeltaTime 27448A0: only a status (274A910) runs out faster on a unit that resists,
/// here twice as fast.
#[test]
fn resistance_shortens_a_stun_and_no_other_buff() {
    for (share, ticks) in [(1., 60), (0.5, 30)] {
        let slot = Attribute::OneMinusStatusResistance;
        let (mut b, id) = hurt(&[(slot, Fp::from_float(share))], 10);
        add(&mut b, id, lasting(2., stunning()));
        add(
            &mut b,
            id,
            lasting(2., buff("slow", &[(Def, Multiplier, -0.5)])),
        );
        run_for(&mut b, ticks - 1);
        assert_eq!(keys(&b, id), ["stun", "slow"], "{share}");
        // The time step in raw is a little less than a thirtieth.
        run_for(&mut b, 2);
        let left: &[_] = if share < 1. { &["slow"] } else { &[] };
        assert_eq!(keys(&b, id), left, "{share}");
    }
}
