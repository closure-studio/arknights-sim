use super::ability_tests::{SPOT, load};
use super::recovery_tests::{gains, hurt};
use super::side_tests::{advance_until, start};
use super::*;
use crate::engine::{Attribute, Buff, Flag, InstanceId, Modifier, Operation, Panel};
use crate::entity::DamageType;
use Attribute::*;
use Operation::*;

pub(super) fn buff(key: &str, modifiers: &[(Attribute, Operation, f32)]) -> Buff {
    let modifiers = modifiers.iter();
    Buff {
        key: key.into(),
        lifetime: None,
        modifiers: modifiers
            .map(|&(attribute, operation, value)| Modifier {
                attribute,
                operation,
                value: Fp::from_float(value),
            })
            .collect(),
        flags: vec![],
    }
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
    b.add_buff(id, None, buff).unwrap()
}

fn run_for(b: &mut BattleController, ticks: u32) {
    for _ in 0..ticks {
        b.on_tick(|_, _| {});
    }
}

fn raw(b: &BattleController, id: InstanceId, slot: usize) -> i64 {
    b.unit(id).panel.0[slot]
}

/// The buffs of `id` by key.
fn keys(b: &BattleController, id: InstanceId) -> Vec<&str> {
    b.unit(id).buffs().map(|buff| buff.key.as_str()).collect()
}

const ONE: i64 = 1 << 32;

#[test]
fn multipliers_add_up_in_binary32_and_leave_one_by_one() {
    let (mut b, id) = hurt(&[(Panel::ATK, Fp::from(1000))], 10);
    let half = add(&mut b, id, buff("half", &[(Atk, Multiplier, 0.5)]));
    assert_eq!(raw(&b, id, Panel::ATK), 6_442_450_944_000);
    let rest = add(&mut b, id, buff("rest", &[(Atk, Multiplier, 0.3)]));
    assert_eq!(raw(&b, id, Panel::ATK), 7_730_941_184_000);
    assert!(b.remove_buff(half));
    assert_eq!(raw(&b, id, Panel::ATK), 5_583_457_536_000);
    assert!(b.remove_buff(rest) && !b.remove_buff(rest));
    assert_eq!(raw(&b, id, Panel::ATK), 1000 * ONE);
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
        let (mut b, id) = hurt(&[(Panel::ATK, Fp::from(100))], 10);
        add(&mut b, id, buff("all", modifiers));
        assert_eq!(raw(&b, id, Panel::ATK), expected, "{modifiers:?}");
        assert!(b.remove_buff_by_key(id, "all"));
        assert_eq!(raw(&b, id, Panel::ATK), 100 * ONE);
    }
}

#[test]
fn modified_attributes_keep_to_their_native_limits() {
    let (mut b, id) = hurt(&[(Panel::BASE_ATTACK_TIME, Fp::from(1))], 1000);
    // 1 s at 20 and at 600; the panel keeps 1000.
    for (change, speed, period) in [(-95., 20, 21_474_836_485), (900., 1000, 715_827_883)] {
        let slow = add(
            &mut b,
            id,
            buff("speed", &[(AttackSpeed, Addition, change)]),
        );
        assert_eq!(raw(&b, id, Panel::ATTACK_SPEED), speed * ONE);
        let playback = &b.unit(id).abilities[0].playback;
        assert_eq!(playback.period.raw_value(), period);
        assert!(b.remove_buff(slow));
    }
    let hit = |b: &BattleController, damage| {
        let mut unit = b.unit(id).clone();
        unit.settle(Fp::from(100), damage).calculated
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
    run.stage.waves[0][0].pre_delay = 1000.;
    run.squad[0].panel.0[Panel::BASE_ATTACK_TIME] = base.raw_value();
    let mut b = start(run);
    b.on_tick(|_, _| {});
    let (id, _) = b.operators().next().unwrap();
    assert!(b.switch_mode(id, 1).unwrap());
    b.unit_mut(id).hp = Fp::from(500);
    advance_until(&mut b, |b| b.unit(id).abilities[1].cast.is_some());
    (b, id)
}

fn cooldown(b: &BattleController, id: InstanceId, ability: usize) -> i64 {
    b.unit(id).abilities[ability].cooldown.raw_value()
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
        let a = &mut b.unit_mut(id).abilities[1];
        assert_eq!(a.playback.period.raw_value(), 10_737_418_240);
        a.cooldown = a.playback.period;
        run_for(&mut b, ticks);
        assert_eq!(cooldown(&b, id, 1), before);
        assert_eq!(b.unit(id).abilities[1].cast.is_some(), ticks == 17);
        assert!(b.remove_buff_by_key(id, "skill"));
        assert_eq!(cooldown(&b, id, 1), after);
    }
    // Half of 2 s stays half.
    let (mut b, id) = healing(Fp::from(2));
    b.unit_mut(id).abilities[1].cooldown = Fp::from(1);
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
    let slots = [(Panel::HP, Fp::from(100))];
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
        (Panel::HP, Fp::from(100_000)),
        (Panel::HP_RECOVERY_PER_SEC, Fp::from(150)),
    ];
    let (mut b, id) = hurt(&slots, 1);
    let min = lasting(0.01, buff("min", &[(MaxHp, Addition, -99_999.)]));
    add(&mut b, id, min);
    assert_eq!(b.unit(id).hp, Fp::EN5);
    run_for(&mut b, 5);
    assert!(keys(&b, id).is_empty());
    assert_eq!(b.unit(id).max_hp(), Fp::from(100_000));
    assert_eq!(b.unit(id).hp, Fp::EN5);
    assert!(!b.valid_target(id) && b.operators().count() == 1);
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
        let (mut battle, id) = hurt(&[(Panel::ATK, Fp::from(1000))], 10);
        for &(key, modifier) in first {
            add(&mut battle, id, buff(key, &[modifier]));
        }
        for key in gone {
            assert!(battle.remove_buff_by_key(id, key));
        }
        for &(key, modifier) in then {
            add(&mut battle, id, buff(key, &[modifier]));
        }
        assert_eq!(raw(&battle, id, Panel::ATK), expected, "{first:?}");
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
        assert!(b.unit(id).abilities[1].ready());
        add(&mut b, id, buff);
        assert_eq!(cooldown(&b, id, 1), 0);
    }
    let period = |b: &BattleController, i: usize| b.unit(id).abilities[i].playback.period;
    assert_eq!(period(&b, 1), Fp::from(2));
    // Ability 0 has been detached since F1.
    b.unit_mut(id).abilities[0].cooldown = Fp::from(1);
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
    let atk = raw(&b, id, Panel::ATK);
    add(&mut b, id, buff("atk", &[(Atk, Multiplier, 0.5)]));
    assert_eq!(cooldown(&b, id, 1), cooldown(&plain, id, 1));
    // Nothing touches these again, or they would be computed anew.
    let mark = |b: &mut BattleController| {
        b.unit_mut(id).panel.0[Panel::ATK] = 7 * ONE;
        b.unit_mut(id).panel.0[Panel::DEF] = 9 * ONE;
    };
    mark(&mut b);
    mark(&mut plain);
    let count = b.trace().unwrap().len();
    let from = plain.trace().unwrap().len();
    run_for(&mut b, 100);
    run_for(&mut plain, 100);
    assert_eq!(b.trace().unwrap()[count..], plain.trace().unwrap()[from..]);
    assert_eq!(raw(&b, id, Panel::ATK), 7 * ONE);
    // Its own attribute alone comes back from the base.
    assert!(b.remove_buff_by_key(id, "atk"));
    assert_eq!(raw(&b, id, Panel::ATK), atk);
    assert_eq!(raw(&b, id, Panel::DEF), 9 * ONE);
}

#[test]
fn a_change_of_the_maximum_keeps_the_share_of_hp() {
    let (mut b, id) = hurt(&[(Panel::HP, Fp::from(1000))], 250);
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
    let rows = events(&b).filter_map(|e| match e {
        Event::BuffOn { hp, .. } | Event::BuffOff { hp, .. } => Some(*hp),
        _ => None,
    });
    assert!(rows.eq([400 * ONE, 250 * ONE]));
}

fn events(b: &BattleController) -> impl Iterator<Item = &Event> {
    super::side_tests::events(b)
}

#[test]
fn a_change_of_the_recovery_keeps_the_time_that_has_passed() {
    const RATE: usize = Panel::HP_RECOVERY_PER_SEC;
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
    let slots = [(Panel::HP, Fp::from(100)), (RATE, Fp::from(1))];
    let (mut b, id) = hurt(&slots, 10);
    run_for(&mut b, 23);
    let both = [
        (HpRecovery, Addition, 1.),
        (HpRecoveryByMaxHp, Addition, 0.01),
    ];
    add(&mut b, id, buff("both", &both));
    assert_eq!(b.unit(id).hp, Fp::from(11));
    // A share of the maximum is a rate too, and follows the maximum.
    let (mut b, id) = hurt(&[(Panel::HP, Fp::from(100))], 10);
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
    let atk = raw(&b, id, Panel::ATK);
    let [first, second] = ["a", "b"].map(|key| add(&mut b, id, buff(key, &same)));
    assert!(b.remove_buff(first));
    assert_eq!(
        (keys(&b, id), raw(&b, id, Panel::ATK)),
        (vec!["b"], atk + 5 * ONE)
    );
    assert!(!b.remove_buff(first) && !b.remove_buff_by_key(id, "a"));
    let again = add(&mut b, id, buff("a", &same));
    assert_ne!(again, first);
    assert!(b.remove_buff_by_key(id, "a") && !b.remove_buff(again));
    assert_eq!(keys(&b, id), ["b"]);
    assert!(b.remove_buff(second));
    assert_eq!(raw(&b, id, Panel::ATK), atk);
}

#[test]
fn a_refused_buff_changes_nothing() {
    let (mut b, id) = hurt(&[], 10);
    add(&mut b, id, buff("held", &[(Atk, Addition, 5.)]));
    let count = b.trace().unwrap().len();
    let atk = raw(&b, id, Panel::ATK);
    let change = [(Atk, Addition, 1.)];
    for (refused, message) in [
        (
            buff("held", &change),
            "buff \"held\": key: require a key that",
        ),
        (buff("", &change), "buff \"\": key: require one word"),
        (
            buff("two words", &change),
            "buff \"two words\": key: require one word",
        ),
        (
            lasting(0., buff("x", &change)),
            "buff \"x\": lifetime: require more than 0",
        ),
        (
            lasting(-1., buff("x", &change)),
            "buff \"x\": lifetime: require more than 0",
        ),
    ] {
        let error = b.add_buff(id, None, refused).unwrap_err().to_string();
        assert!(error.starts_with(message), "{error}");
    }
    assert_eq!((keys(&b, id), raw(&b, id, Panel::ATK)), (vec!["held"], atk));
    assert_eq!(b.trace().unwrap().len(), count);
}

#[test]
fn buffs_that_end_in_one_tick_leave_the_next_one_its_turn() {
    let (mut b, id) = hurt(&[], 10);
    let atk = |key, change| buff(key, &[(Atk, Addition, change)]);
    let base = raw(&b, id, Panel::ATK);
    add(&mut b, id, lasting(0.1, atk("a", 1.)));
    add(&mut b, id, lasting(0.1, atk("b", 2.)));
    add(&mut b, id, lasting(1., atk("c", 4.)));
    // 0.1f is three ticks and a bit.
    run_for(&mut b, 3);
    assert_eq!(keys(&b, id), ["a", "b", "c"]);
    run_for(&mut b, 1);
    assert_eq!(keys(&b, id), ["c"]);
    assert_eq!(raw(&b, id, Panel::ATK), base + 4 * ONE);
    let left = b.unit(id).buffs().next().unwrap().lifetime;
    assert_eq!(left, Some(Fp::from_raw(ONE - 4 * 143_165_440)));
    // 4096 raw are left after 30 ticks: no tolerance, unlike the recovery.
    run_for(&mut b, 26);
    assert_eq!(keys(&b, id), ["c"]);
    run_for(&mut b, 1);
    assert!(keys(&b, id).is_empty());
}

#[test]
fn a_buff_ends_at_zero_and_before_the_cooldown_counts() {
    // A lifetime of 31 steps ends with the 31st. As captured (60-p53 battle 0 #81698-81702), the
    // cooldown of 30 steps is rescaled then, and the rest counts down in the same tick.
    let (mut b, id) = healing(Fp::from_float(1.2));
    run_for(&mut b, 1);
    let step = b.delta_play_time_fp().raw_value();
    let skill = Buff {
        lifetime: Some(Fp::from_raw(31 * step)),
        ..buff("skill", &[(BaseAttackTime, Addition, 1.3)])
    };
    add(&mut b, id, skill);
    let a = &mut b.unit_mut(id).abilities[1];
    a.cooldown = a.playback.period;
    run_for(&mut b, 30);
    assert_eq!(keys(&b, id), ["skill"]);
    assert_eq!(cooldown(&b, id, 1), 6_442_455_040);
    run_for(&mut b, 1);
    assert!(keys(&b, id).is_empty());
    assert_eq!(cooldown(&b, id, 1), 3_092_378_543 - step);
}

#[test]
fn a_buff_goes_with_its_target_and_not_with_its_source() {
    let mut run = load(
        "main_00-01",
        &[(SPOT, 1, (2, 2), 1), ("char_381_bubble", 4, (2, 3), 1)],
    );
    run.initial = run.cap;
    run.stage.waves[0][0].pre_delay = 1000.;
    let mut b = start(run);
    advance_until(&mut b, |b| b.operators().count() == 2);
    let ids: Vec<_> = b.operators().map(|(id, _)| id).collect();
    let uids = [b.instance_uid(ids[0]), b.instance_uid(ids[1])];
    let base = raw(&b, ids[0], Panel::ATK);
    let atk = || lasting(1., buff("atk", &[(Atk, Addition, 5.)]));
    let kept = b.add_buff(ids[0], Some(ids[1]), atk()).unwrap();
    let lost = add(&mut b, ids[1], atk());
    b.finish_me(ids[1], Reason::Withdraw);
    assert!(!b.remove_buff(lost));
    let rows = events(&b).filter_map(|e| match e {
        Event::BuffOn {
            uid, buff, source, ..
        } => Some((*uid, *buff, Some(*source))),
        Event::BuffOff { uid, buff, .. } => Some((*uid, *buff, None)),
        _ => None,
    });
    let rows: Vec<_> = rows.collect();
    let on = [(uids[0], 1, Some(uids[1])), (uids[1], 2, Some(0))];
    assert_eq!(rows, [on[0], on[1], (uids[1], 2, None)]);

    // Another unit in the same slot has nothing to do with the old one.
    let next = b.character(ids[0]).clone();
    assert_eq!(b.allocate(PlayerSide::Default, Some(ids[1])), ids[1]);
    assert!(!b.remove_buff(lost));
    b.born_character(ids[1], next);
    assert!(b.remove_buff_by_key(ids[1], "atk"));
    add(&mut b, ids[1], atk());
    assert!(!b.remove_buff(lost));
    assert_eq!(keys(&b, ids[1]), ["atk"]);

    // 70-p54 battle 2: what F940 and F969 leave of 1 s, whose source withdraws at F950, before F970
    // ends it (#448010-449973).
    for (ticks, left) in [(1, 4_151_801_856), (29, 4096)] {
        run_for(&mut b, ticks);
        let lifetime = b.unit(ids[0]).buffs().next().unwrap().lifetime;
        assert_eq!(lifetime, Some(Fp::from_raw(left)));
    }
    assert_eq!(raw(&b, ids[0], Panel::ATK), base + 5 * ONE);
    run_for(&mut b, 1);
    assert_eq!(raw(&b, ids[0], Panel::ATK), base);
    assert!(!b.remove_buff(kept));

    // A dead unit still lies there.
    let late = add(&mut b, ids[0], atk());
    b.settle(0, ids[0], Fp::from(1_000_000), DamageType::Physical);
    assert!(keys(&b, ids[0]).is_empty() && !b.remove_buff(late));
    assert_eq!(raw(&b, ids[0], Panel::ATK), base);
}

#[test]
fn a_maximum_that_falls_can_kill_in_the_tick_of_the_unit() {
    // A 200000th of its HP is less than the tolerance once the maximum is 1 again.
    let (mut b, id) = hurt(
        &[
            (Panel::HP, Fp::from(1)),
            (Panel::HP_RECOVERY_PER_SEC, Fp::from(150)),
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
    let off = |buff| Event::BuffOff { uid, buff, hp: 0 };
    assert_eq!(rows[..2], [off(1), Event::HpZero { uid }]);
    assert!(rows.contains(&off(2)) && b.operators().count() == 0);
    // It neither recovers nor looks for someone to block (2B68C7C).
    let after = |e: &Event| matches!(e, Event::Recover { .. } | Event::Search { .. });
    assert!(!rows.iter().any(after));
    assert_eq!(b.unit(id).hp, Fp::from(0));
}
