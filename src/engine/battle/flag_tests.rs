//! Chapter 12 and appendix C.2 of P5_BATTLE_FRAMEWORK.md: the flags of a unit, what keeps them away and what
//! resists them.
use super::BattleController;
use super::buff_group_tests::object;
use super::buff_service_tests::alone;
use super::buff_tests::{crowd, flagged, run_for};
use super::event_tests::{costs, heard, pays};
use super::lifecycle::Reason;
use super::modifier_tests::brought;
use super::node_tests::{act, run};
use super::side_tests::advance_until;
use super::talent_tests::neighbours;
use crate::engine::{
    Arg, BuffEvent, EnemyState, FIXED_DELTA_TIME_FP, Flag, Fp, InstanceId, UnitEvent,
};
use crate::entity::{AbilityBuff, Attribute, Character, FLAGS, Flags, Masks, Provider, Spared};
use crate::stage::map::MotionMode;
use serde_json::json;
use std::sync::Arc;

fn bits(flags: &[Flag]) -> u64 {
    flags.iter().fold(0, |all, flag| all | flag.bit())
}

/// A buff without a group and with these flags.
pub(super) fn gives(key: &str, flags: &[Flag]) -> AbilityBuff {
    let mut own = alone(key);
    own.edit().masks.flags = bits(flags);
    own
}

pub(super) fn masked(key: &str, masks: Masks) -> AbilityBuff {
    let mut own = alone(key);
    own.edit().masks = masks;
    own
}

const SLEEPING: u64 = 1;
const SHELTERING: u64 = 1 << 1;
const NIGHTMARE: u64 = 1 << 3;

/// 2700480 for each of the 46: two layers of it and one immunity, which go one by one.
#[test]
fn every_flag_has_its_own_counts() {
    for row in &FLAGS {
        let own = Masks {
            flags: row.flag.bit(),
            ..Masks::default()
        };
        let immune = Masks {
            immunes: row.flag.bit(),
            ..Masks::default()
        };
        let mut flags = Flags::new(&Masks::default());
        let by = [1, 2, 3].map(Provider::Buff);
        let others = |flags: &Flags| FLAGS.iter().filter(|other| flags.has(other.flag)).count();
        flags.add(by[0], &own);
        flags.add(by[1], &own);
        assert_eq!(
            (flags.has(row.flag), others(&flags)),
            (true, 1),
            "{}",
            row.name
        );
        flags.add(by[2], &immune);
        assert_eq!(others(&flags), 0, "{}", row.name);
        flags.remove(by[0], &own);
        flags.remove(by[2], &immune);
        assert_eq!(
            (flags.has(row.flag), others(&flags)),
            (true, 1),
            "{}",
            row.name
        );
        flags.remove(by[1], &own);
        assert_eq!(others(&flags), 0, "{}", row.name);
    }
}

/// 2700480 and 26FC9AC: an immunity hides a flag as long as there is one, whatever it is, but not what a
/// combination brings. Only a stun had an immunity, and no combination was there.
#[test]
fn nightmare_counts_as_sleep_only_for_the_non_strict_query() {
    use super::node_tests::shipped_act;
    let (mut b, _, id) = neighbours();
    let sleep = shipped_act("erato_t_1", "CheckAbnormalCombo");
    let immune = shipped_act("dctmst_sleep_heal", "CheckAbnormalComboImmune")
        .but("_abnormalCombo", json!("NIGHTMARE"));
    let f = b.put(
        id,
        None,
        masked(
            "nightmare",
            Masks {
                combos: 8,
                ..Masks::default()
            },
        ),
    );
    assert!(run(&mut b, id, f, std::slice::from_ref(&sleep)));
    assert!(!run(
        &mut b,
        id,
        f,
        &[sleep.clone().but("_strictCombo", json!(true))]
    ));
    let mut fork = b.clone();
    let ward = fork.put(
        id,
        None,
        masked(
            "ward",
            Masks {
                combo_immunes: 8,
                ..Masks::default()
            },
        ),
    );
    assert!(run(&mut fork, id, f, std::slice::from_ref(&immune)));
    assert!(!run(&mut b, id, f, &[immune]));
    assert!(!run(&mut fork, id, f, std::slice::from_ref(&sleep)));
    fork.end_buff(id, ward);
    fork.finish_buffs(id);
    assert!(run(&mut fork, id, f, &[sleep]));
}

#[test]
fn an_immunity_hides_a_flag_but_not_what_a_combination_brings() {
    let (mut b, _, rangers) = neighbours();
    let combo = |combos| Masks {
        combos,
        ..Masks::default()
    };
    let all = [Flag::Invincible, Flag::BlockFree, Flag::HealFree];
    let has = |b: &BattleController| all.map(|flag| b.unit(rangers).has(flag));
    let own = [1, 2].map(|_| b.put(rangers, None, gives("own", &all)));
    let immune = Masks {
        immunes: bits(&[Flag::Invincible, Flag::BlockFree]),
        ..Masks::default()
    };
    let immune = [1, 2].map(|_| b.put(rangers, None, masked("immune", immune)));
    assert_eq!(has(&b), [false, false, true]);
    b.end_buff(rangers, own[0]);
    b.end_buff(rangers, immune[0]);
    assert_eq!(has(&b), [false, false, true], "one of each is left");
    let sleep = b.put(rangers, None, masked("sleep", combo(SLEEPING)));
    assert_eq!(has(&b), [true; 3]);
    assert!(b.unit(rangers).stunned() && !b.unit(rangers).has(Flag::Stunned));
    let awake = Masks {
        combo_immunes: SLEEPING,
        ..Masks::default()
    };
    let awake = b.put(rangers, None, masked("awake", awake));
    assert_eq!(has(&b), [false, false, true]);
    b.put(rangers, None, masked("shelter", combo(SHELTERING)));
    assert_eq!(has(&b), [true; 3], "another combination");
    assert!(!b.unit(rangers).stunned() && !b.unit(rangers).can_attack());
    for uid in [awake, sleep, immune[1]] {
        b.end_buff(rangers, uid);
    }
    assert!(!b.unit(rangers).stunned());
    b.put(rangers, None, masked("nightmare", combo(NIGHTMARE)));
    assert!(b.unit(rangers).stunned());
}

/// D7, 26FE084: each bit of the four masks is a notice of its own, whether or not anything has changed, and
/// a combination is none for the pool (27C3F1C). `retouch` (engine/battle/buff.rs) gave [13, 3] for any
/// buff with flags, and nothing for one without.
#[test]
fn each_flag_of_a_buff_is_heard_by_itself() {
    let (mut b, croissant, _) = neighbours();
    let dirty = (BuffEvent::AbnormalFlagDirty, 3);
    let pool = (UnitEvent::AbnormalFlagDirty, 3);
    heard(&mut b, croissant, &[dirty], &[pool], &[]);
    let all = masked(
        "all",
        Masks {
            flags: bits(&[Flag::HealFree, Flag::Undeadable]),
            immunes: bits(&[Flag::Doze, Flag::HealFree, Flag::Silenced]),
            antis: bits(&[Flag::Palsy]),
            combos: NIGHTMARE,
            combo_immunes: SLEEPING | NIGHTMARE,
        },
    );
    let flags = [13, 3, 13, 3, 3];
    let expected = [&flags[..], &[13, 3, 13, 3, 13, 3, 3, 3]].concat();
    let mut uid = 0;
    let start = costs(&mut b, |b| uid = b.put(croissant, None, all));
    assert_eq!(start, expected);
    let end = costs(&mut b, |b| _ = b.end_buff(croissant, uid));
    assert_eq!(end, expected);
}

/// 27C3F1C precedes the combination callback. A flag never fires that callback.
#[test]
fn only_combinations_notify_the_checker_after_the_buff() {
    let (mut b, id, _) = neighbours();
    heard(
        &mut b,
        id,
        &[(BuffEvent::AbnormalFlagDirty, 3)],
        &[(UnitEvent::AbnormalComboDirty, 4)],
        &[],
    );
    let masks = Masks {
        flags: Flag::BlockFree.bit(),
        combos: SLEEPING | NIGHTMARE,
        combo_immunes: SLEEPING,
        ..Masks::default()
    };
    let mut uid = 0;
    let expected = [3, 3, 14, 3, 14, 3, 14];
    assert_eq!(
        costs(&mut b, |b| uid = b.put(id, None, masked("all", masks))),
        expected
    );
    assert_eq!(costs(&mut b, |b| _ = b.end_buff(id, uid)), expected);
}

/// 27C3E00: the pool of the unit is told which flag it is, also as a buff goes and another one still gives it.
#[test]
fn the_unit_is_told_which_flag_has_changed() {
    let (mut b, _, rangers) = neighbours();
    let own = [Flag::BlockFree, Flag::Disarmed];
    b.put(rangers, None, gives("other", &own[1..]));
    let all = brought(&mut b, rangers, &[UnitEvent::AbnormalFlagDirty]);
    let uid = b.put(rangers, None, gives("own", &own));
    assert!(b.end_buff(rangers, uid));
    assert!(b.unit(rangers).has(Flag::Disarmed));
    let twice = [own, own].concat().into_iter().map(Arg::Flag);
    assert_eq!(*all.lock().unwrap(), twice.collect::<Vec<_>>());
}

/// 2B97918, 2B97CEC and 2B97D10: UNBALANCE is a modifier with BLOCK_FREE like any other, whose end is heard
/// before the event of the exit. The end changed no flag (`tick_enemy` in engine/battle/attack.rs), and an
/// immunity did not help against it.
#[test]
fn a_push_brings_a_flag_and_takes_it_away() {
    let (mut b, spot) = crowd();
    let slime = b.blocked_by(spot)[0];
    let buffs = [
        (BuffEvent::AbnormalFlagDirty, 3),
        (BuffEvent::BeforeExitUnbalancedState, 4),
    ];
    heard(
        &mut b,
        slime,
        &buffs,
        &[(UnitEvent::AbnormalFlagDirty, 3)],
        &[],
    );
    let push = |b: &mut BattleController| b.knock_back(slime, (1., 0.), 450., true);
    assert_eq!(costs(&mut b, push), [13, 3]);
    assert!(b.enemy(slime).unit.block_free());
    assert_eq!(costs(&mut b, push), [0; 0], "it is in the state already");
    let mut immune = b.clone();
    let masks = Masks {
        immunes: Flag::BlockFree.bit(),
        ..Masks::default()
    };
    immune.put(slime, None, masked("immune", masks));
    assert!(!immune.enemy(slime).unit.block_free());
    let mut dead = b.clone();
    let end = |b: &BattleController| b.enemy(slime).state() != Some(EnemyState::Unbalance);
    assert_eq!(costs(&mut b, |b| advance_until(b, end)), [13, 3, 4]);
    assert!(!b.enemy(slime).unit.block_free());
    assert_eq!(
        costs(&mut dead, |b| b.finish_me(slime, Reason::HpZero)),
        [13, 3, 4]
    );
}

/// 27B1714: a unit that is invincible has no arms that DISARMED could take, but FORCE_DISARMED does. No buff
/// had the flag.
#[test]
fn a_disarmed_unit_attacks_only_while_it_is_invincible() {
    let (mut b, _, rangers) = neighbours();
    let mut attacks = |flag| {
        b.put(rangers, None, gives("own", &[flag]));
        b.unit(rangers).can_attack()
    };
    assert!(!attacks(Flag::Disarmed));
    assert!(attacks(Flag::Invincible));
    assert!(!attacks(Flag::ForceDisarmed));
}

/// 27B1394: STUNNED_NO_AMPLIFY_DAMAGE stuns like STUNNED, also for a buff with `isStunnable`. The state
/// machine and the buff asked for STUNNED alone.
#[test]
fn both_flags_of_a_stun_stun() {
    for flag in [Flag::Stunned, Flag::StunnedNoAmplifyDamage] {
        let (mut b, _, rangers) = neighbours();
        advance_until(&mut b, |b| b.character(rangers).state() != Character::BORN);
        let mut own = alone("own");
        own.edit().stoppers = Flag::Stunned.bit();
        let own = b.put(rangers, None, own);
        let stun = b.put(rangers, None, gives("stun", &[flag]));
        run_for(&mut b, 1);
        assert_eq!(b.character(rangers).state(), Character::STUN, "{flag:?}");
        assert!(!b.unit(rangers).buffs.acts(own));
        b.end_buff(rangers, stun);
        run_for(&mut b, 1);
        assert!(b.unit(rangers).buffs.acts(own));
    }
}

/// 273E59C: each of the five states stops the buffs that ask for it, and no others.
#[test]
fn a_buff_does_not_act_in_the_states_that_its_data_name() {
    let states = [
        Flag::Silenced,
        Flag::Stunned,
        Flag::Frozen,
        Flag::Levitate,
        Flag::GroundBound,
    ];
    for state in states {
        let (mut b, spot) = crowd();
        let slime = b.blocked_by(spot)[0];
        let own = states.map(|state| {
            let mut own = alone("own");
            own.edit().stoppers = state.bit();
            b.put(slime, None, own)
        });
        // Only what flies or is off the ground can be bound to it.
        if state == Flag::GroundBound {
            b.put(slime, None, gives("up", &[Flag::Levitate]));
        }
        assert_ne!(b.put(slime, None, gives("state", &[state])), 0);
        run_for(&mut b, 1);
        let acts = own.map(|own| b.unit(slime).buffs.acts(own));
        assert_eq!(acts, states.map(|other| other != state), "{state:?}");
    }
}

/// 274DE1C, 274E00C and 27AFE8C-FF34: an enemy that walks can leave the ground, and only then be bound to it.
/// The state that has come last is the one that holds, until it ends, while the flags are both there.
#[test]
fn a_unit_off_the_ground_can_be_bound_to_it_and_leave_it_again() {
    let (mut b, spot) = crowd();
    let slime = b.blocked_by(spot)[0];
    let (up, down) = (&[Flag::Levitate][..], &[Flag::GroundBound][..]);
    let forced = &[Flag::Levitate, Flag::ForceLevitate][..];
    let put = |b: &mut BattleController, id, flags| b.put(id, None, gives("own", flags));
    let state = |b: &BattleController| {
        let flags = &b.unit(slime).attributes.flags;
        (flags.levitates(), flags.is_ground_bound())
    };
    assert_eq!([put(&mut b, spot, up), put(&mut b, spot, down)], [0; 2]);
    assert_eq!(put(&mut b, slime, down), 0);
    let first = put(&mut b, slime, up);
    assert_eq!((state(&b), put(&mut b, slime, up)), ((true, false), 0));
    let bound = put(&mut b, slime, down);
    assert_eq!((state(&b), put(&mut b, slime, down)), ((false, true), 0));
    assert!(b.unit(slime).has(Flag::Levitate) && b.unit(slime).has(Flag::GroundBound));
    // More of the same does not come before the other (27C3EE8).
    let second = put(&mut b, slime, forced);
    assert!(second != 0 && state(&b) == (false, true));
    b.end_buff(slime, first);
    assert_eq!(state(&b), (false, true));
    b.end_buff(slime, second);
    let last = put(&mut b, slime, up);
    assert_eq!(state(&b), (true, false));
    b.end_buff(slime, last);
    assert_eq!(state(&b), (false, true));
    b.end_buff(slime, bound);
    assert_eq!(state(&b), (false, false));

    // One that flies by itself.
    b.enemy_mut(slime).motion = MotionMode::Fly;
    assert_eq!(put(&mut b, slime, up), 0);
    let bound = put(&mut b, slime, down);
    assert!(bound != 0 && put(&mut b, slime, up) != 0);
}

/// 2700D20 and 27B5530: what is spared hides nothing, but the flag still comes from a combination and the
/// combination from another.
#[test]
fn what_is_spared_does_not_hide() {
    let (b, spot) = crowd();
    let slime = b.blocked_by(spot)[0];
    let hides = |masks: Masks, spared| {
        let mut b = b.clone();
        b.put(slime, None, masked("own", masks));
        b.unit(slime).is_target_free(spared)
    };
    let flag = |flag: Flag| Masks {
        flags: flag.bit(),
        ..Masks::default()
    };
    let combo = |combos| Masks {
        combos,
        ..Masks::default()
    };
    let but = |flag, combos| Spared { flag, combos };
    let free = Some(Flag::TargetFree);
    let invincible = Some(Flag::Invincible);
    for (masks, spared, expected) in [
        (flag(Flag::TargetFree), Spared::NONE, true),
        (flag(Flag::Invisible), Spared::NONE, true),
        (flag(Flag::TowerTargetFree), Spared::NONE, true),
        (flag(Flag::Hidden), Spared::NONE, false),
        (flag(Flag::TargetFree), but(free, 0), false),
        (flag(Flag::TargetFree), but(invincible, SLEEPING), true),
        (combo(SLEEPING), Spared::NONE, true),
        (combo(SLEEPING), Spared::SLEEP, false),
        (combo(SLEEPING), but(invincible, 0), true),
        (combo(SLEEPING | SHELTERING), Spared::SLEEP, true),
    ] {
        // Nothing gives HIDDEN yet, but it can be asked for.
        assert_eq!(hides(masks, spared), expected, "{masks:?} {spared:?}");
    }
}

/// 32E4850 asks isTargetFree 27B5118 and 32E4870 isMotionTargetFree. Before, only an invincible unit was free
/// for the node, and an enemy always counted as located.
#[test]
fn a_node_asks_for_everything_that_makes_a_target_free() {
    let (b, spot) = crowd();
    let slime = b.blocked_by(spot)[0];
    let takes = |b: &BattleController, free: bool, motion_free: bool| {
        let fields = json!({
            "_targetType": "TARGET",
            "_motionMask": "ALL",
            "_checkTargetAlive": false,
            "_checkApplyWay": false,
            "_checkTargetUnitType": false,
            "_unitType": "ENEMY",
            "_applyWay": "NONE",
            "_checkTargetFree": free,
            "_checkMotionTargetFree": motion_free,
        });
        run(&mut b.clone(), slime, 0, &[act("IfTarget", fields)])
    };
    let checks = |b: &BattleController| [takes(b, true, false), takes(b, false, true)];
    let with = |flag| {
        let mut b = b.clone();
        b.put(slime, None, gives("own", &[flag]));
        checks(&b)
    };
    assert_eq!(checks(&b), [true, true]);
    assert_eq!(with(Flag::TargetFree), [false, true]);
    assert_eq!(with(Flag::Invincible), [false, true]);
    assert_eq!(with(Flag::MotionTargetFree), [true, false]);
    let mut absent = b.clone();
    absent.unit_mut(slime).located = false;
    assert_eq!(checks(&absent), [false, true]);
}

/// 273FF20: an enemy with a mass level of 4 or more is off the ground for half the time.
#[test]
fn a_heavy_enemy_comes_down_after_half_the_time() {
    let (b, spot) = crowd();
    let slime = b.blocked_by(spot)[0];
    let time = |mass, flag| {
        let mut b = b.clone();
        b.unit_mut(slime)
            .overwrite(Attribute::MassLevel, Fp::from(mass));
        let own = b.put(slime, None, gives("own", &[flag]).lasts(2.));
        let own = object(&b, slime, own);
        assert_eq!(own.lifetime, own.remaining);
        own.lifetime
    };
    assert_eq!(time(3, Flag::Levitate), Fp::from(2));
    assert_eq!(time(4, Flag::Levitate), Fp::from(1));
    assert_eq!(time(4, Flag::Stunned), Fp::from(2));
}

/// 274DC2C and 274E29C: an anti ends what is there with one of its flags, acting or not, and lets none in as
/// long as it acts. It does not spare its own buff.
#[test]
fn an_anti_ends_the_buffs_with_its_flags_and_lets_none_in() {
    let (mut b, _, rangers) = neighbours();
    let there = |b: &BattleController, uid| !b.unit(rangers).buffs.is_finished(uid);
    let mut stops = gives("stops", &[Flag::Stunned]);
    stops.edit().stoppers = Flag::Stunned.bit();
    let idle = b.put(rangers, None, stops);
    run_for(&mut b, 1);
    assert!(!b.unit(rangers).buffs.acts(idle));
    let stun = b.put(
        rangers,
        None,
        gives("stun", &[Flag::Stunned, Flag::HealFree]),
    );
    let free = b.put(rangers, None, gives("free", &[Flag::HealFree]));
    let against = |flags: &[Flag]| {
        let mut against = pays(
            "against",
            &[(BuffEvent::BuffStart, 1), (BuffEvent::BuffFinish, 2)],
        );
        against.edit().masks = Masks {
            flags: bits(flags),
            antis: Flag::Stunned.bit(),
            ..Masks::default()
        };
        against
    };
    let anti = b.put(rangers, None, against(&[]));
    assert_eq!(
        [idle, stun, free, anti].map(|uid| there(&b, uid)),
        [false, false, true, true]
    );
    let last = b.buff_counter;
    assert_eq!(b.put(rangers, None, gives("next", &[Flag::Stunned])), 0);
    assert_eq!(b.buff_counter, last, "it never was a buff");
    b.end_buff(rangers, anti);
    assert_ne!(b.put(rangers, None, gives("next", &[Flag::Stunned])), 0);
    let mut own = 1;
    let paid = costs(&mut b, |b| {
        own = b.put(rangers, None, against(&[Flag::Stunned]))
    });
    assert_eq!((own, paid), (0, vec![1, 2]));
}

/// 274D59C-EC and 274E1E4: the two pairs of flags that let a unit refuse a buff. One that is resistable has
/// taken its UID by then (274D608).
#[test]
fn a_unit_can_refuse_the_buffs_of_a_source_and_those_that_it_could_resist() {
    let (mut b, croissant, rangers) = neighbours();
    let from = |b: &mut BattleController, source| b.put(rangers, source, alone("own")) != 0;
    b.put(
        croissant,
        None,
        gives("can", &[Flag::BuffAddCanBeCanceledIfDefense]),
    );
    assert!(from(&mut b, Some(croissant)));
    b.put(
        rangers,
        None,
        gives("does", &[Flag::DefenseBuffAddIfCancelableBuff]),
    );
    assert!(!from(&mut b, Some(croissant)));
    assert!(from(&mut b, Some(rangers)) && from(&mut b, None));

    b.put(rangers, None, gives("anti", &[Flag::AntiStatusResistable]));
    for (flags, resistable, taken) in [
        (&[Flag::Stunned][..], None, false),
        (&[Flag::Stunned], Some(false), true),
        (&[Flag::StunnedNoAmplifyDamage], None, true),
        (&[], None, true),
        (&[], Some(true), false),
    ] {
        let mut own = gives("own", flags);
        own.edit().resistable = resistable;
        let last = b.buff_counter;
        assert_eq!(
            b.put(rangers, None, own) != 0,
            taken,
            "{flags:?} {resistable:?}"
        );
        assert_eq!(b.buff_counter, last + 1);
    }
}

/// How many updates a buff of ten lasts on `id`.
fn updates(b: &BattleController, id: InstanceId, given: AbilityBuff) -> u32 {
    let mut b = b.clone();
    let time = FIXED_DELTA_TIME_FP * Fp::from(10);
    let mut given = given.lasts(1.);
    given.edit().lifetime = time;
    let own = b.put(id, None, given);
    let mut updates = 0;
    while !b.unit(id).buffs.is_finished(own) {
        run_for(&mut b, 1);
        updates += 1;
    }
    updates
}

/// D45, 31C11EC, 2700A14 and 27448A0: UpdateAbnormalResistanceModifier gives its unit a resistance to a flag,
/// for each of its stack and while it acts. The resistances add up, and of the flags of a buff the highest
/// one counts. `tick_buff` (engine/battle/buff.rs) knew only the attribute, and no such node.
#[test]
fn a_resistance_to_a_flag_shortens_the_buffs_with_it() {
    let (mut b, _, rangers) = neighbours();
    let node = |flag: &str, value: f32| {
        let node = act(
            "UpdateAbnormalResistanceModifier",
            json!({ "_abnormalFlag": flag }),
        );
        node.with("abnormal_resistance", value)
    };
    let stun = || gives("stun", &[Flag::Stunned]);
    assert_eq!(updates(&b, rangers, stun()), 10);
    let [first, second] = [1, 2].map(|_| b.put(rangers, None, alone("own")));
    assert!(run(&mut b, rangers, first, &[node("STUNNED", 0.5)]));
    assert_eq!(updates(&b, rangers, stun()), 5);
    assert!(run(&mut b, rangers, second, &[node("STUNNED", 0.3)]));
    assert_eq!(updates(&b, rangers, stun()), 2);
    let other = |flags: &[Flag], resistable| {
        let mut other = gives("other", flags);
        other.edit().resistable = resistable;
        other
    };
    assert_eq!(
        updates(&b, rangers, other(&[Flag::Stunned], Some(false))),
        10
    );
    assert_eq!(updates(&b, rangers, other(&[], Some(true))), 10);
    let both = [Flag::Stunned, Flag::HealFree];
    assert_eq!(updates(&b, rangers, other(&both, None)), 2);
    // The entry comes before the field.
    let heal = node("STUNNED", 0.95).says("abnormal_flag", "heal_free");
    assert!(run(&mut b, rangers, second, &[heal]));
    assert_eq!(updates(&b, rangers, stun()), 2);
    assert_eq!(updates(&b, rangers, other(&both, None)), 1);
    b.end_buff(rangers, second);
    assert_eq!(updates(&b, rangers, stun()), 5);
    // Below zero it counts as none, and there is no way to last for ever.
    for (value, expected) in [(-3., 10), (1., 1), (4., 1)] {
        assert!(run(&mut b, rangers, first, &[node("STUNNED", value)]));
        assert_eq!(updates(&b, rangers, stun()), expected, "{value}");
    }
}

/// 2740A64 and 2744B34: what slows a unit down also slows down what it could resist, but for the slowing
/// itself.
#[test]
fn a_slow_unit_is_stunned_for_longer() {
    let (mut b, _, rangers) = neighbours();
    b.unit_mut(rangers)
        .overwrite(Attribute::SlowDown, Fp::from_float(0.5));
    let mut own = pays("own", &[]).like(flagged("own", Flag::Stunned));
    assert_eq!(updates(&b, rangers, own.clone()), 20);
    own.edit().resistable = Some(false);
    assert_eq!(updates(&b, rangers, own.clone()), 10);
    own.edit().resistable = None;
    let slowing = own.data.template.clone().unwrap();
    let stage = &mut Arc::make_mut(&mut b.running_game().run).stage;
    // `slowDownTemplateKey` of the table.
    assert_eq!(std::mem::replace(&mut stage.slowing, slowing), "slow_down");
    assert_eq!(updates(&b, rangers, own), 10);
}

/// Nothing is silent about a flag that nobody reads. What keeps it away waits for nothing.
#[test]
fn a_buff_has_no_flag_that_nothing_reads() {
    let (mut b, _, rangers) = neighbours();
    let disabled = flagged("own", Flag::DisableCombat);
    b.add_buff(rangers, None, disabled).unwrap().unwrap();
    assert!(b.unit(rangers).has(Flag::DisableCombat));
    b.add_buff(rangers, None, flagged("skill", Flag::SkillNotActivatable))
        .unwrap()
        .unwrap();
    assert!(b.unit(rangers).has(Flag::SkillNotActivatable));
}

/// 31C3B34 and 275032C ask each buff for the bit of the combination (275055C): not the unit, which can be
/// immune or count a nightmare as sleep, and not the flags that a combination brings.
#[test]
fn a_nightmare_that_ends_takes_the_sleep_with_it() {
    use super::node_tests::{refused, shipped_act};
    let end = || shipped_act("nightmare", "FinishAllBuffsWithCertainAbnormalCombo");
    let left = |node, immunes| {
        let (mut b, giver, id) = neighbours();
        let combos = |combos| Masks {
            combos,
            ..Masks::default()
        };
        let own = [1, 8, 4, 5].map(|bits| b.put(id, Some(giver), masked("own", combos(bits))));
        let hidden = b.put(
            id,
            None,
            gives("hidden", &[Flag::BlockFree, Flag::Invincible]),
        );
        let ward = Masks {
            combo_immunes: immunes,
            ..Masks::default()
        };
        b.put(id, None, masked("ward", ward));
        assert!(run(&mut b, id, own[1], &[node]));
        let ends = |uid| b.unit(id).buffs.is_finished(uid);
        assert!(!ends(hidden));
        own.map(|uid| !ends(uid))
    };
    for immunes in [0, 1] {
        assert_eq!(left(end(), immunes), [false, true, true, false]);
        let other = end().but("_abnormalCombo", json!("ISOLATE"));
        assert_eq!(left(other, immunes), [true, true, false, false]);
    }
    let (_, rule) = refused(end().but("_abnormalCombo", json!("E_NUM")));
    assert_eq!(rule, "require an AbnormalCombo");
}
