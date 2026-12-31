//! The edges of the rules of a projectile, and what stands right beside each of them.
use super::Reason;
use super::ability_component_tests::{animated, install, spec};
use super::buff_tests::{keys, run_for};
use super::event_tests::{costs, heard};
use super::modifier_tests::{Log, does, doing};
use super::node_tests::learn;
use super::projectile_repair_tests::{Feels, attached, motion, owner, part, round};
use super::projectile_rule_tests::*;
use super::projectile_tests::*;
use super::projectile_user_tests::{flying, slow};
use super::*;
use crate::engine::ability::BehaviourClass;
use crate::engine::action::ActionList;
use crate::engine::projectile::{Launch, Origin, ProjectilePart};
use crate::engine::{
    Arg, Blackboard, BlackboardValue, BuffEvent, Fp, InstanceId, ObjectPtr, UnitEvent,
};
use crate::entity::{
    AbilityRef, Aim, Attachment, Attribute, Controller, FinishReason, MountKind, PartRef,
    ProjectileData, ProjectileEvent,
};
use crate::parts::ability::heal::{Heal, RangedHeal};
use crate::parts::ability::passive::Passive;
use crate::parts::ability::ranged::Lost;
use crate::parts::projectile::action::Adds;
use crate::parts::projectile::aura::AuraHit;
use crate::parts::projectile::class::{self, LifeType};
use crate::parts::projectile::hit::Hit;
use crate::parts::projectile::movement::{
    Advanced, AttachTo, Call, Flight, Motion, MoveType, Moving, Paracurve,
};
use crate::parts::projectile::selector::{Plain, Selected, Selects};
use crate::stage::prefab::shipped::Shipped;
use std::sync::Arc;

fn gone_after(b: &mut BattleController, id: InstanceId, most: u32) -> u32 {
    let own = ObjectPtr::new(b, id);
    let ticks = (1..=most).find(|_| {
        run_for(b, 1);
        own.lock(b).is_none()
    });
    ticks.unwrap_or_else(|| panic!("it is still there after {most}"))
}

/// 29E6F8C: over at `time >= life`, to the last raw unit.
#[test]
fn a_life_is_over_in_the_step_that_fills_it() {
    let shot = Arc::new(made("test", piercing(9.), vec![]));
    let (mut b, a, _) = field(shot.clone());
    let three = FIXED_DELTA_TIME_FP * Fp::from(3);
    let raw = |by| Fp::from_raw(three.raw_value() + by);
    for (life, ticks) in [
        (three, 3),
        (raw(-1), 3),
        (raw(1), 4),
        (Fp::from_float(0.1), 4),
        (Fp::from(0), 1),
        (Fp::from(-1), 1),
    ] {
        let id = fire_at(&mut b, &a, &shot, Aim::Fixed([9., 2., 0.]));
        b.shot_mut(id).life = life;
        assert_eq!(gone_after(&mut b, id, 5), ticks, "{life:?}");
    }
}

/// `CheckDistance` 0.1 with the height (2ED1ECC), and that of a curve without it (2EEFCD8).
#[test]
fn a_shot_is_there_within_a_tenth_and_only_a_curve_overlooks_the_height() {
    let next = f32::from_bits(0.1f32.to_bits() + 1);
    let curve = || Paracurve {
        speed: 0.0001,
        raise: 0.,
        threshold: 0.,
        delay: None,
        once: false,
        comes_back: false,
        back_scale: 0.,
        inverse: false,
        random_inverse: false,
        random_raise: None,
    };
    for ((x, z), straight, curved) in [
        ((0.1, 0.), true, true),
        ((next, 0.), false, false),
        ((0., 0.1), true, true),
        ((0., next), false, true),
        ((0., 0.2), false, true),
        ((0.08, 0.08), false, true),
    ] {
        for (moves, expected) in [
            (part(flight(), advanced(0.)), straight),
            (part(flight(), curve()), curved),
        ] {
            let shot = Arc::new(made("test", piercing(9.), vec![moves]));
            let (mut b, a, _) = field(shot.clone());
            let id = fire_at(&mut b, &a, &shot, Aim::Fixed([9., 2., 0.]));
            let index = b.shot(id).movement.unwrap();
            let me = PartRef {
                projectile: id,
                index,
            };
            b.shot_part_mut::<Motion>(me).target = [x, 0., z];
            b.shot_mut(id).position = [0.; 3];
            let own = ObjectPtr::new(&b, id);
            run_for(&mut b, 1);
            assert_eq!(own.lock(&b).is_none(), expected, "{x} {z}");
        }
    }
}

/// It tells how much time it gets, and can stop its projectile.
#[derive(Debug)]
struct Ticks(Log, bool);
impl ProjectilePart for Ticks {
    fn tick(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        self.0.say(format!("{}:{}", me.index, dt.raw_value()));
        if self.1 {
            b.stop_shot(me.projectile);
        }
    }
}
/// A movement that no class of today is.
#[derive(Debug)]
struct Climbs(Log);
impl Moving for Climbs {
    fn tick(&self, b: &mut BattleController, c: Call<'_>, dt: Fp) {
        self.0.say(format!("moves:{}", dt.raw_value()));
        b.shot_mut(c.me.projectile).position[2] -= dt.as_float();
    }
}
/// Only the movement and the clock of the projectile are slowed (29E6F8C, v14), and the parts after one that stops it
/// have their turn all the same.
#[test]
fn a_new_movement_is_slowed_by_itself_and_later_parts_tick_after_a_stop() {
    let log = Log::default();
    let shot = |stops| {
        let ticks = |stops| Arc::new(Ticks(log.clone(), stops)) as _;
        let parts = vec![
            ticks(stops),
            part(flight(), Climbs(log.clone())),
            ticks(false),
        ];
        Arc::new(made("test", piercing(9.), parts))
    };
    let (mut b, a, _) = field(shot(false));
    let id = fire_at(&mut b, &a, &shot(false), Aim::Fixed([9., 2., 0.]));
    // OnInitPose.
    assert_eq!(log.take(), "moves:0");
    let height = b.shot(id).position[2];
    let half = Fp::from_float(0.5);
    assert!(b.add_move_scale(id, half));
    run_for(&mut b, 2);
    let (step, slow) = (FIXED_DELTA_TIME_FP, half * FIXED_DELTA_TIME_FP);
    let [step, own] = [step, slow].map(|dt| dt.raw_value());
    let once = format!("0:{step} moves:{own} 2:{step}");
    assert_eq!(log.take(), format!("{once} {once}"));
    assert_eq!(b.shot(id).time, slow + slow);
    assert!((height - b.shot(id).position[2] - 2. * slow.as_float()).abs() < 1e-6);
    b.stop_shot(id);
    let mut other = ProjectileData::clone(&shot(true));
    other.key = "other".into();
    let id = fire_at(&mut b, &a, &Arc::new(other), Aim::Fixed([9., 2., 0.]));
    log.take();
    let ptr = ObjectPtr::new(&b, id);
    run_for(&mut b, 2);
    assert!(ptr.lock(&b).is_none());
    assert_eq!(log.take(), format!("0:{step} moves:{step} 2:{step}"));
}

/// `projectile_chr_cqbw_s3`: half a second to live, three to wait. It arrives anew in every step, which puts its clock
/// back below zero (2ED7BD0), so the wait of its first arrival is what ends it. It hits only as it stops.
#[test]
fn a_bomb_is_ended_by_its_wait_and_not_by_its_clock() {
    let log = Log::default();
    let shot = Shipped::open()
        .projectile("projectile_chr_cqbw_s3")
        .unwrap();
    let (mut b, a, [one, _, three]) = field(shot.clone());
    let id = fire(&mut b, &a, &shot, one);
    tells(&mut b, id, &log);
    let uid = b.instance_uid(id);
    run_for(&mut b, 1);
    assert_eq!(log.take(), "REACHED");
    assert_eq!(b.shot(id).time, Fp::from_float(0.5) - Fp::from(3));
    run_for(&mut b, 45);
    assert_eq!(b.shot(id).time, Fp::from_float(0.5) - Fp::from(3));
    assert!(impacts(&b, uid).is_empty());
    // It is where its target is: the third is out of its reach from the old place.
    b.set_position(one, (4.5, 2.));
    assert_eq!(45 + gone_after(&mut b, id, 60), 89);
    // The three of the field, and the one that has come up behind them meanwhile.
    assert_eq!(log.take(), "STOP HIT HIT HIT HIT");
    let near = |&(id, _): &(InstanceId, _)| {
        let [x, y, _] = b.root_position(id);
        (x - 4.5).hypot(y - 2.) < 1.2
    };
    let hit = b
        .enemies()
        .filter(near)
        .map(|(id, _)| (b.instance_uid(id), 0, 1));
    let hit: Vec<_> = hit.collect();
    assert!(hit.contains(&(b.instance_uid(three), 0, 1)));
    assert_eq!(impacts(&b, uid), hit);
}

/// 29EB6D4 tells of every arrival, 29EB61C hits by force once, and neither asks for the other.
#[test]
fn two_arrivals_are_told_and_run_their_list_and_their_hit_once() {
    let log = Log::default();
    let class = class::Simple {
        forces_on_reach: true,
        forces_at_end: true,
        ..piercing(5.)
    };
    let mut data = made("test", class, vec![]);
    data.base.reached_event = true;
    let shot = Arc::new(data);
    let (b, a, [one, ..]) = field(shot.clone());
    for hit_before in [false, true] {
        let mut b = b.clone();
        let own = owner(&b);
        let told = [(UnitEvent::ProjectileReached, 4)];
        heard(&mut b, own, &[], &told, &[]);
        let id = fire(&mut b, &a, &shot, one);
        tells(&mut b, id, &log);
        let uid = b.instance_uid(id);
        let paid = costs(&mut b, |b| {
            if hit_before {
                assert!(b.hit_with(id, one, false));
            }
            b.reach(id);
            b.reach(id);
            assert!(!b.hit_with(id, one, false));
            b.stop_shot(id);
        });
        assert_eq!(paid.iter().filter(|&&by| by == 14).count(), 2);
        let target = b.instance_uid(one);
        // The one by force is refused after an ordinary one, and is not tried again.
        let (expected, rows) = match hit_before {
            false => ("REACHED HIT STOP", vec![(1, 1), (0, 0)]),
            true => ("HIT REACHED STOP", vec![(0, 1), (1, 0), (0, 0)]),
        };
        assert_eq!(log.take(), expected);
        let rows = rows.into_iter().map(|(force, hit)| (target, force, hit));
        assert_eq!(impacts(&b, uid), rows.collect::<Vec<_>>());
    }
}

/// 29EBFC0 and 29E7718: until later than now, or for ever below zero.
#[test]
fn a_record_holds_for_its_time_and_one_of_no_time_for_none() {
    for (keep, again) in [
        (-1., [false; 3]),
        (0., [true; 3]),
        (0.05, [false, false, true]),
    ] {
        let mut data = made("test", piercing(50.), vec![]);
        data.base.keep = keep;
        let shot = Arc::new(data);
        let (mut b, a, [one, ..]) = field(shot.clone());
        let id = fire(&mut b, &a, &shot, one);
        assert!(b.hit_with(id, one, false));
        let found = [0, 1, 1].map(|ticks| {
            run_for(&mut b, ticks);
            !b.was_hit(id, one)
        });
        assert_eq!(found, again, "{keep}");
    }
}
/// 29F03A0 with LimitMaxNumToBlockCnt 2BF911C.
#[test]
fn the_most_hits_go_by_the_board_or_by_the_block_count() {
    let limit = |hits, key: Option<&str>, least, block, given| {
        let class = class::Simple {
            hits,
            hits_key: key.map(Into::into),
            block_limit: least,
            ..simple(5.)
        };
        let shot = Arc::new(made("test", class, vec![]));
        let (mut b, a, [one, ..]) = field(shot.clone());
        let own = owner(&b);
        b.overwrite_raw(own, Attribute::BlockCnt, Fp::from(block), true);
        if let Some(given) = given {
            b.assign_ability_board(&a, "max_target", BlackboardValue::Number(given));
        }
        let id = fire(&mut b, &a, &shot, one);
        b.shot(id).limit
    };
    let (five, all) = ((LifeType::Limited, 5), (LifeType::Infinity, 5));
    let key = Some("max_target");
    for (found, expected) in [
        (limit(five, None, None, 3, None), 5),
        (limit(five, None, Some(1), 3, None), 3),
        (limit((LifeType::Limited, 2), None, Some(1), 3, None), 2),
        (limit(all, None, None, 3, None), 128),
        (limit(all, None, Some(1), 2, None), 2),
        (limit(five, None, Some(1), 0, None), 1),
        // `_allowZeroBlockCntLimit`.
        (limit(five, None, Some(0), 0, None), 0),
        // The board has the last word.
        (limit(five, key, Some(1), 3, Some(7.)), 7),
        (limit(five, key, Some(1), 3, None), 5),
    ] {
        assert_eq!(found, expected);
    }
}

/// 29EB028: the list, the source and then the parts. What comes to the list later is too late.
#[test]
fn a_birth_runs_its_list_before_the_source_and_the_parts_hear() {
    let log = Log::default();
    let mut data = made("test", piercing(9.), vec![Spy::quiet(&log)]);
    data.base.delay = 0.5;
    let shot = Arc::new(data);
    let (mut b, a, [one, ..]) = field(shot.clone());
    let own = owner(&b);
    let hears = log.clone();
    does(&mut b, own, BuffEvent::ProjectileBorn, move |b, s| {
        let id = s.projectile.unwrap();
        hears.say(format!("107:{}", b.borned(id)));
    });
    let id = fire(&mut b, &a, &shot, one);
    b.register_actions(id, ProjectileEvent::Born, &says(&log, "BORN"), true, false);
    while !b.borned(id) {
        run_for(&mut b, 1);
    }
    b.register_actions(id, ProjectileEvent::Born, &says(&log, "LATE"), true, false);
    run_for(&mut b, 3);
    assert_eq!(log.take(), "BORN 107:false born");
}

/// ActionController.OnHitTarget 29EC244 with its four switches, and 29EEDE8 for a miss.
#[test]
fn electric_laser_links_once_then_dispatches_without_a_source_hit() {
    let mut shipped = Shipped::open();
    for (key, immediate) in [
        ("projectile_chr_electric_shock", false),
        ("projectile_enemy_mpprme_ray", true),
    ] {
        if immediate {
            // Isolate the class from the ray's unsupported tracking and periodic box resize.
            for part in ["HarpoonMovement", "LaserHitBehaviour"] {
                shipped.drop(crate::stage::AssetKind::Projectile, key, part);
            }
        }
        let real = shipped.projectile(key).unwrap();
        let log = Log::default();
        let mut data = made(key, piercing(9.), vec![Spy::quiet(&log)]);
        data.class = real.class.clone();
        data.base = real.base.clone();
        let shot = Arc::new(data);
        let (mut b, a, [one, two, _]) = field(shot.clone());
        let own = owner(&b);
        let hears = log.clone();
        does(&mut b, own, BuffEvent::ProjectileHitTarget, move |_, _| {
            hears.say("source".into());
        });
        let id = fire(&mut b, &a, &shot, one);
        tells(&mut b, id, &log);
        log.take();
        assert_eq!(b.shot(id).limit, 128);
        assert!(b.hit_with(id, one, false));
        assert_eq!(class::Link::own(&b, id).attached, !immediate);
        assert_eq!(log.take(), if immediate { "hit HIT" } else { "" });
        assert!(b.hit_with(id, two, false));
        assert_eq!(log.take(), "hit HIT");
        assert_eq!(b.hit_with(id, two, false), immediate);
        assert_eq!(log.take(), if immediate { "hit HIT" } else { "" });
    }
}

#[test]
fn a_hit_tells_its_source_and_then_gives_buffs_before_its_list_runs() {
    let log = Log::default();
    let given = |b: &mut BattleController, a: &AbilityRef, log: &Log| {
        let says = |word: &'static str| {
            let hears = log.clone();
            let own = doing(BuffEvent::BuffStart, move |_, _| hears.say(word.into()));
            let mut data = own.data;
            Arc::make_mut(&mut data).key = word.into();
            data
        };
        let (mut plain, more) = (says("plain"), says("more"));
        Arc::make_mut(&mut plain).damage_missable = true;
        learn(Arc::make_mut(&mut b.running_game().run));
        let board = b.boards.insert(Blackboard::default());
        let own = b.ability_owner(a);
        b.unit_mut(own).register_attachment(Attachment::buffs(
            a,
            !0,
            1.,
            vec![more].into(),
            board,
            None,
        ));
        plain
    };
    type Edit = fn(&mut Controller);
    let all = [true, true];
    let cases: [(Edit, bool, [[bool; 2]; 2]); 6] = [
        (|_| {}, false, [all, all]),
        (|own| own.only_trace = true, false, [all, [false; 2]]),
        (|own| own.once = true, false, [all, [false; 2]]),
        (|own| own.no_buffs = true, false, [[false; 2]; 2]),
        (|own| own.no_attachments = true, false, [[true, false]; 2]),
        (|_| {}, true, [[false, true]; 2]),
    ];
    for (edit, missed, expected) in cases {
        let mut data = made("test", piercing(9.), vec![Spy::quiet(&log)]);
        edit(&mut data.base.controller);
        let shot = Arc::new(data);
        let (mut b, a, [one, two, _]) = field(shot.clone());
        let own = owner(&b);
        let hears = log.clone();
        does(&mut b, own, BuffEvent::ProjectileHitTarget, move |_, _| {
            hears.say("108".into());
        });
        let id = fire(&mut b, &a, &shot, one);
        // 29E459C retains the family list itself, including additions during flight.
        let plain = given(&mut b, &a, &log);
        b.shot_mut(id).missed = missed;
        b.register_buffs(id, &[plain], false);
        b.register_actions(
            id,
            ProjectileEvent::HitObject,
            &says(&log, "HIT"),
            false,
            false,
        );
        log.take();
        for target in [one, two] {
            assert!(b.hit_with(id, target, false));
        }
        let word = |[plain, more]: [bool; 2]| {
            let own = [
                ("hit", true),
                ("108", true),
                ("plain", plain),
                ("more", more),
                ("HIT", true),
            ];
            let own = own.into_iter().filter(|(_, is)| *is);
            own.map(|(word, _)| word).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(log.take(), expected.map(word).join(" "));
        let has = [one, two].map(|id| ["plain", "more"].map(|key| keys(&b, id).contains(&key)));
        assert_eq!(has, expected);
    }
}

#[test]
fn a_spell_and_its_shot_share_the_live_order_of_component_attachments() {
    let shot = Arc::new(made("test", piercing(9.), vec![]));
    let (mut b, a, [one, two, ..]) = field(shot.clone());
    let own = owner(&b);
    let id = fire(&mut b, &a, &shot, one);
    let effects = b.ability_effects(&a);
    let log = Log::default();
    let entry = |slot, families, name: &'static str| {
        let log = log.clone();
        Attachment {
            by: a.clone(),
            behaviour: slot,
            families,
            apply: Arc::new(move |b, by, target, source, attack, _| {
                assert_eq!(source, Some(own));
                assert_eq!(attack.unwrap().lock(b), Some(by));
                assert!(target == one || target == two);
                log.say(name.into());
            }),
        }
    };
    let mask = 1 << b.ability(&a).family as u32;
    b.unit_mut(own)
        .register_attachment(entry(Some(0), !0, "old"));
    b.unit_mut(own)
        .register_attachment(entry(None, mask, "talent"));
    b.unit_mut(own)
        .register_attachment(entry(Some(1), !mask, "other"));
    b.unit_mut(own)
        .register_attachment(entry(Some(0), mask, "behaviour"));
    let mut fork = b.clone();
    b.unit_mut(own).unregister_attachment(&a, None);
    assert!(b.hit_with(id, one, false));
    assert_eq!(log.take(), "behaviour");
    fork.standard_target_hit(&a, Some(two), &effects);
    assert_eq!(log.take(), "talent behaviour");
}

/// `_createNewBlackboard`: without it the ability reads what a projectile writes, 99 before all.
#[test]
fn a_shot_writes_to_the_board_of_its_ability_unless_it_has_its_own() {
    for own_board in [false, true] {
        let mut data = made("test", piercing(9.), vec![]);
        data.base.controller.own_board = own_board;
        let shot = Arc::new(data);
        let (mut b, a, [one, ..]) = field(shot.clone());
        b.assign_ability_board(&a, "mark", BlackboardValue::Number(5.));
        let id = fire(&mut b, &a, &shot, one);
        let twin = fire(&mut b, &a, &shot, one);
        // Nobody listens to 99, and it writes all the same.
        b.shot_selects(id, 3);
        let ability = b.ability(&a).board.clone();
        let count = |b: &BattleController, board| {
            let board = b.board(Some(&board));
            (board.int("mark"), board.int("projectile_targets_count"))
        };
        let of = |id| b.shot(id).payload.board.clone();
        let shared = (Some(5), (!own_board).then_some(3));
        assert_eq!(count(&b, of(id)), (Some(5), Some(3)));
        assert_eq!(count(&b, of(twin)), shared);
        assert_eq!(count(&b, ability), shared);
    }
}

/// 29EA680 with a heal, whose list it takes anew, and with an ability that has no scale at all: there the list stays,
/// and the parts add theirs once more (29EAB24).
#[test]
fn a_heal_is_scaled_too_and_a_list_without_a_scale_only_grows() {
    let log = Log::default();
    let adds = |additive| Adds {
        event: ProjectileEvent::HitObject,
        actions: says(&log, "EXTRA"),
        additive,
        caches: false,
        again: true,
    };
    let shot = |key: &str, additive| {
        let parts = vec![Arc::new(adds(additive)) as Arc<dyn ProjectilePart>];
        Arc::new(made(key, piercing(9.), parts))
    };
    let (mut b, _, [one, ..]) = field(arrow("none", 1., 1.));
    let own = owner(&b);
    let length = |b: &BattleController, id| {
        b.shot(id).payload.actions[ProjectileEvent::HitObject as usize].len()
    };
    let heal = shot("heal", true);
    let class = RangedHeal {
        base: Heal {
            base: animated(),
            hp_ratio: false,
            continuous: false,
            ignore_free: false,
            no_node: false,
            ep: false,
            scale_ep: false,
            force_cached: false,
        },
        shot: heal.clone(),
        mount: MountKind(2),
    };
    let a = install(&mut b, own, spec(class));
    let id = fire(&mut b, &a, &heal, own);
    let before = length(&b, id);
    b.scale_damage(id, Fp::from(3), OVER);
    let node = Heal::main_node(&b, &a).unwrap();
    assert_eq!(b.hit_state(&node).scale, Fp::from(3));
    // Taken anew it has the extra one of the part once, as before.
    assert_eq!(length(&b, id), before);
    b.overwrite_raw(own, Attribute::Atk, Fp::from(100), true);
    b.unit_mut(own).hp = Fp::from(1000);
    // The list of the projectile keeps the attack that it was given anew.
    b.scale_damage(id, Fp::from(2), OVER);
    assert!(b.hit_with(id, own, false));
    assert_eq!(b.unit(own).hp, Fp::from(1200));
    assert_eq!(log.take(), "EXTRA");
    for (additive, expected) in [(true, 3), (false, 1)] {
        let shot = shot(&format!("none{additive}"), additive);
        let a = install(&mut b, own, spec(Passive));
        let id = fire(&mut b, &a, &shot, one);
        assert_eq!(length(&b, id), 1);
        b.scale_damage(id, Fp::from(3), OVER);
        b.scale_damage(id, Fp::from(3), OVER);
        assert_eq!(length(&b, id), expected);
    }
}

/// 29EB3E8 and 29DD628: `_alwaysReachInTheEnd` arrives before the list of the stop, and then the movement has nothing
/// left to make up for.
#[test]
fn an_arrival_in_the_end_is_not_made_up_for_a_second_time() {
    let log = Log::default();
    let class = class::Simple {
        reaches_at_end: true,
        forces_at_end: false,
        ..simple(9.)
    };
    let shot = Arc::new(made("test", class, vec![moves(0.1), Spy::quiet(&log)]));
    let (mut b, a, [one, ..]) = field(shot.clone());
    let id = fire(&mut b, &a, &shot, one);
    tells(&mut b, id, &log);
    log.take();
    let place = b.shot(id).position;
    b.stop_shot(id);
    assert_eq!(log.take(), "REACHED reached STOP stopped");
    // The movement still goes where it should have been (29DD904).
    assert_ne!(b.shot(id).position, place);
    let id = fire(&mut b, &a, &shot, one);
    tells(&mut b, id, &log);
    log.take();
    assert!(b.eliminate(id));
    assert_eq!(log.take(), "ELIMINATE stopped");
}

/// It tells how a cast ends.
#[derive(Debug)]
struct Hears(Log);
impl BehaviourClass for Hears {
    fn cast_finish(&self, _: &mut BattleController, _: &AbilityRef, _: usize, why: FinishReason) {
        self.0.say(format!("{why:?}"));
    }
}
/// char_253_greyy: the target dies in the pre-delay, and whoever stands half a tile beside it is hit. The cast goes on
/// without anybody (302DF04), unless it has to have a target.
#[test]
fn a_shot_at_a_lost_target_hits_who_stands_there() {
    let log = Log::default();
    for (lost, empty, damage, ends) in [
        (Lost::Nowhere, true, 0, "Normal"),
        (Lost::Point, true, 200, "Normal"),
        (Lost::Point, false, 0, "TargetDead"),
    ] {
        let at_end = Hit {
            on_reach: true,
            ..hit(1.)
        };
        let class = class::Simple {
            forces_at_end: false,
            ..piercing(9.)
        };
        let shot = Arc::new(made("slow", class, vec![moves(20.), hits(at_end)]));
        let (mut b, _, [one, two, three]) = field(shot.clone());
        let mut own = slow(shot);
        own.own.lost = lost;
        own.base.base.empty = empty;
        let mut own = spec(own);
        own.behaviours.push(Arc::new(Hears(log.clone())));
        let shooter = owner(&b);
        b.overwrite_raw(shooter, Attribute::Atk, Fp::from(100), true);
        let a = install(&mut b, shooter, own);
        b.set_position(two, (3.5, 2.));
        let hp = [two, three].map(|id| b.unit(id).hp);
        assert!(b.cast_on(&a, Some(one), None, false));
        b.finish_me(one, Reason::Withdraw);
        run_for(&mut b, 70);
        assert_eq!(log.take(), ends);
        let lost = [two, three].map(|id| b.unit(id).hp);
        let lost = [hp[0] - lost[0], hp[1] - lost[1]];
        assert_eq!(lost, [damage, 0].map(Fp::from));
    }
}
/// 29E5B10: a place is no target, so it stays where it was.
#[test]
fn a_blast_at_a_place_misses_who_has_walked_away() {
    let at_end = Hit {
        on_reach: true,
        ..hit(0.3)
    };
    let shot = Arc::new(made("test", piercing(9.), vec![moves(3.), hits(at_end)]));
    let (b, a, [one, two, _]) = field(shot.clone());
    let own = ObjectPtr::new(&b, two);
    for (aim, found) in [
        (Aim::Fixed(b.root_position(two)), Some(one)),
        (Aim::Mount(own, MountKind::HIT), Some(two)),
    ] {
        let mut b = b.clone();
        let id = fire_at(&mut b, &a, &shot, aim);
        let uid = b.instance_uid(id);
        // They change places.
        b.set_position(one, (4., 2.));
        b.set_position(two, (3., 2.));
        run_for(&mut b, 40);
        let found = found.map(|id| (b.instance_uid(id), 0, 1));
        assert_eq!(impacts(&b, uid), Vec::from_iter(found), "{aim:?}");
    }
}

/// 2B65CC0 ends them like any stop: one that hits by force in the end still does, and one that does not is just gone.
#[test]
fn a_shot_that_goes_with_its_source_hits_only_by_force() {
    for (clears, forces, lost) in [(false, false, 200), (true, false, 0), (true, true, 200)] {
        let class = class::Simple {
            forces_at_end: forces,
            forces_on_reach: true,
            ..simple(9.)
        };
        let flight = Flight {
            reaches_at_end: false,
            ..flight()
        };
        let shot = Arc::new(made("slow", class, vec![part(flight, advanced(1.))]));
        let (mut b, _, [one, ..]) = field(shot.clone());
        let own = owner(&b);
        b.overwrite_raw(own, Attribute::Atk, Fp::from(100), true);
        Arc::make_mut(&mut b.unit_mut(own).combat).clears_shots = clears;
        let a = install(&mut b, own, spec(slow(shot)));
        assert!(b.cast_on(&a, Some(one), None, false));
        run_for(&mut b, 20);
        let hp = b.unit(one).hp;
        b.finish_me(own, Reason::Withdraw);
        run_for(&mut b, 60);
        assert_eq!(hp - b.unit(one).hp, Fp::from(lost), "{clears} {forces}");
    }
}

/// Trigger callbacks follow the pair table, before TrigOrQueueFixedPtrEvent orders hits by UID.
#[test]
fn a_contact_begins_once_goes_on_and_ends_once() {
    let log = Log::default();
    let parts = vec![Arc::new(Feels(log.clone(), round(0.3))) as Arc<dyn ProjectilePart>];
    let shot = Arc::new(made("test", piercing(60.), parts));
    let (mut b, a, [one, two, three]) = field(shot.clone());
    assert!(b.places.root(one).unwrap().index < b.places.root(two).unwrap().index);
    // The later one stands nearer.
    for (enemy, x) in [(one, 3.2), (two, 3.), (three, 5.)] {
        b.set_position(enemy, (x, 2.));
    }
    // 58CB64: the old range contacts leave holes for the two new contacts, last first.
    // If they go a step earlier, the new contacts keep their original leaf order.
    let mut settled = b.clone();
    settled.enter_contacts();
    for (mut b, order) in [(b, [two, one]), (settled, [one, two])] {
        let id = fire_at(&mut b, &a, &shot, Aim::Fixed([9., 2., 0.]));
        b.shot_mut(id).position = [3., 2., 0.];
        log.take();
        let [first, second] = order.map(|id| b.instance_uid(id));
        let step = |b: &mut BattleController| {
            run_for(b, 1);
            log.take()
        };
        assert_eq!(step(&mut b), format!("{first}+ {second}+"));
        assert_eq!(step(&mut b), format!("{first}= {second}="));
        b.shot_mut(id).position = [3.9, 2., 0.];
        assert_eq!(step(&mut b), format!("{first}- {second}-"));
        assert_eq!(step(&mut b), "");
    }
}

/// `_waitForAnimEndWhenProjectileInvalid`: up to what is left of the cast, and at least
/// `_minPostDelayWhenProjectileInvalid` (3035C50).
#[test]
fn a_cast_waits_for_the_end_of_its_animation_after_its_shot() {
    use super::side_tests::{advance_until, events};
    use crate::trace::Event;

    for (least, told_at, ticks) in [
        // Half a second before the shot, a quarter for it, and 2 in all.
        (0., None, 0..46),
        (3., None, 88..93),
        (3., Some(10), 10..12),
    ] {
        let shot = Arc::new(made("slow", simple(0.25), vec![moves(0.01)]));
        let (mut b, _, [one, ..]) = field(shot.clone());
        let mut own = slow(shot);
        own.own.waits = true;
        own.own.anim_end = Some(least);
        let shooter = owner(&b);
        let a = install(&mut b, shooter, spec(own));
        assert!(b.cast_on(&a, Some(one), None, false));
        advance_until(&mut b, |b| !flying(b, "slow").is_empty());
        advance_until(&mut b, |b| flying(b, "slow").is_empty());
        let mut passed = 0;
        while b.ability(&a).cast.active {
            assert!(passed < 200);
            if Some(passed) == told_at {
                b.emit(UnitEvent::AnimationEnd, shooter, Arg::Nothing);
            }
            run_for(&mut b, 1);
            passed += 1;
        }
        assert!(ticks.contains(&passed), "{least} {told_at:?} {passed}");
        b.emit(UnitEvent::AnimationEnd, shooter, Arg::Nothing);
        let received = events(&b)
            .filter(|e| matches!(e, Event::AnimEvent { class, .. } if class == b.ability(&a).name))
            .count();
        assert_eq!(received, usize::from(told_at.is_some()));
        if least == 0. {
            // 2 seconds from its start on.
            assert!(passed > 30, "{passed}");
        }
    }
}

/// The pool hands out the same parts, and Init leaves nothing of the last flight in them.
#[test]
fn the_parts_from_the_pool_begin_anew() {
    let own = Selects {
        on_reach: false,
        passing: true,
        interval: 0.1,
        times: 3,
        stops_when_used: true,
        tolerant: true,
        ..selects(&[])
    };
    let arrives = AttachTo {
        checks: true,
        at_once: true,
        ..attached()
    };
    let parts: Vec<Arc<dyn ProjectilePart>> = vec![
        Arc::new(Selected { own, kind: Plain }),
        part(flight(), Climbs(Log::default())),
        part(flight(), arrives),
    ];
    let shot = Arc::new(made("test", piercing(60.), parts));
    let (mut b, a, [one, two, _]) = field(shot.clone());
    let mut uids = Vec::new();
    for target in [one, two] {
        let id = fire(&mut b, &a, &shot, target);
        let own = b.shot(id);
        // The last of the movements is the one that counts (29E6148).
        assert_eq!(own.movement, Some(2));
        uids.push(own.parts.iter().map(|part| part.uid).collect::<Vec<_>>());
        assert!(!motion(&b, id).reached);
        run_for(&mut b, 1);
        assert!(motion(&b, id).reached);
        // It chooses three times, a tenth of a second apart.
        assert_eq!(gone_after(&mut b, id, 9), 6);
    }
    assert!(uids[0].iter().all(|uid| !uids[1].contains(uid)));
}

/// 29E54EC: whether a child misses is asked of the ability as it is now.
#[test]
fn a_child_misses_as_the_ability_does_and_not_as_its_parent() {
    let shot = |key| arrow(key, 0.01, 9.);
    for (parent, now) in [(true, false), (false, true)] {
        let (mut b, a, [one, ..]) = field(shot("mother"));
        b.ability_mut(&a).missed = parent;
        let id = fire(&mut b, &a, &shot("mother"), one);
        b.ability_mut(&a).missed = now;
        let child = b
            .launch(Launch {
                data: &shot("child"),
                from: Origin::Projectile(id),
                start: Aim::None,
                target: Aim::None,
            })
            .unwrap();
        assert_eq!([id, child].map(|id| b.shot(id).missed), [parent, now]);
    }
}

/// The list that an ability hands out is that of an attack, and the two of a basic one stay the same nodes.
#[test]
fn what_a_shot_is_given_outlives_a_new_list_of_its_ability() {
    let shot = arrow("test", 0.01, 9.);
    let (mut b, a, [one, ..]) = field(shot.clone());
    let own = owner(&b);
    b.overwrite_raw(own, Attribute::Atk, Fp::from(100), true);
    let id = fire(&mut b, &a, &shot, one);
    assert!(b.borned(id));
    let list = |b: &BattleController| -> ActionList { b.basic_actions(&a).unwrap() };
    let first = list(&b);
    b.scale_shot(&a, Fp::from(3), OVER);
    let second = list(&b);
    let kept = b.shot(id).payload.actions[ProjectileEvent::HitObject as usize].clone();
    let last = kept.len() - 1;
    assert!(Arc::ptr_eq(&kept.shared(last), &first.shared(last)));
    assert!(!Arc::ptr_eq(&kept.shared(last), &second.shared(last)));
    for withdraw in [false, true] {
        let mut b = b.clone();
        if withdraw {
            b.finish_me(own, Reason::Withdraw);
            assert!(!b.alive(own));
        }
        let hp = b.unit(one).hp;
        assert!(b.hit_with(id, one, false));
        assert_eq!(hp - b.unit(one).hp, Fp::from(200));
    }
}

/// From one place to another, with the ability `a`.
fn between(
    b: &mut BattleController,
    a: &AbilityRef,
    data: &Arc<ProjectileData>,
    [start, target]: [[f32; 3]; 2],
) -> InstanceId {
    b.launch(Launch {
        data,
        from: Origin::Ability(a.clone()),
        start: Aim::Fixed(start),
        target: Aim::Fixed(target),
    })
    .unwrap()
}
/// 2ED077C: the way that is left over the time that is left, of which the step itself has already gone. Over three
/// tiles in a second that is 3/29 a step, whatever its speed is.
#[test]
fn a_shot_that_flies_by_its_lifetime_is_there_just_before_it_ends() {
    let way = Advanced {
        way: MoveType::TraceInLifetime,
        ..advanced(50.)
    };
    let class = class::Simple {
        forces_on_reach: true,
        ..piercing(1.)
    };
    let shot = Arc::new(made("test", class, vec![part(flight(), way)]));
    let (mut b, a, [one, ..]) = field(shot.clone());
    let id = between(&mut b, &a, &shot, [[2., 2., 0.], [5., 2., 0.]]);
    for ticks in 1..=28 {
        run_for(&mut b, 1);
        let x = b.shot(id).position[0];
        assert!(
            (x - 2. - 3. * ticks as f32 / 29.).abs() < 0.002,
            "{ticks} {x}"
        );
    }
    assert!(!motion(&b, id).reached);
    assert_eq!(gone_after(&mut b, id, 1), 1);
    // The way is counted anew for a target that walks away.
    let id = fire(&mut b, &a, &shot, one);
    let uid = b.instance_uid(id);
    run_for(&mut b, 14);
    b.set_position(one, (8., 2.));
    assert_eq!(gone_after(&mut b, id, 30), 15);
    assert_eq!(impacts(&b, uid)[0].0, b.instance_uid(one));
}

#[test]
fn a_landing_aura_meets_an_already_overlapping_target_on_arrival_and_reuse() {
    let shot = Shipped::open()
        .projectile("projectile_chr_tinman_s1_logic")
        .unwrap();
    let (mut b, a, [one, ..]) = field(shot.clone());
    let mut previous = None;
    for _ in 0..2 {
        let at = Aim::Fixed(b.root_position(one));
        let id = fire_at(&mut b, &a, &shot, at);
        let host = b.shot(id).host;
        assert_eq!(*previous.get_or_insert(host), host);
        let uid = b.instance_uid(id);
        for _ in 0..60 {
            run_for(&mut b, 1);
            if b.shot(id).reached {
                break;
            }
            assert!(impacts(&b, uid).is_empty());
        }
        assert!(b.shot(id).reached);
        assert!(
            impacts(&b, uid)
                .iter()
                .any(|hit| hit.0 == b.instance_uid(one))
        );
        b.stop_shot(id);
        run_for(&mut b, 1);
    }
}

/// `_hitTargetNoDamage` 2E98390: the hit has a scale of zero, and is one all the same.
#[test]
fn a_harmless_aura_hits_without_a_damage() {
    for (harmless, damage) in [(false, 200), (true, 0)] {
        let within = AuraHit {
            options: enemies(),
            check: None,
            around: hit(0.2).around,
            enable_on_reach: None,
            harmless,
            ticks: 10,
        };
        let shot = Arc::new(made("test", piercing(60.), vec![Arc::new(within)]));
        let (mut b, a, [one, ..]) = field(shot.clone());
        let own = owner(&b);
        b.overwrite_raw(own, Attribute::Atk, Fp::from(100), true);
        let id = fire(&mut b, &a, &shot, one);
        let uid = b.instance_uid(id);
        b.shot_mut(id).position = b.root_position(one);
        let hp = b.unit(one).hp;
        run_for(&mut b, 2);
        assert_eq!(impacts(&b, uid), [(b.instance_uid(one), 0, 1)]);
        assert_eq!(hp - b.unit(one).hp, Fp::from(damage), "{harmless}");
    }
}

fn curve() -> Paracurve {
    Paracurve {
        speed: 3.,
        raise: 1.,
        threshold: 0.,
        delay: None,
        once: false,
        comes_back: false,
        back_scale: 0.,
        inverse: false,
        random_inverse: false,
        random_raise: None,
    }
}
const WAY: [[f32; 3]; 2] = [[2., 2., 0.], [5., 2., 0.]];
/// 2EEDAC4: a second for three tiles and one of height make a gravity of 8 and a start of 4 upwards. An inverse curve
/// begins with 4 downwards. Chance decides first about that and then about the height.
#[test]
fn a_curve_can_be_flat_inverse_or_by_chance() {
    let up = -4. * FIXED_DELTA_TIME_FP.as_float();
    let first = |b: &BattleController, a: &AbilityRef, kind: Paracurve| {
        let mut b = b.clone();
        let shot = Arc::new(made("test", piercing(9.), vec![part(flight(), kind)]));
        let id = between(&mut b, a, &shot, WAY);
        let draw = b.random_imp().value();
        run_for(&mut b, 1);
        (b.shot(id).position[2], draw)
    };
    let (b, a, _) = field(arrow("none", 1., 1.));
    let none = b.clone().random_imp().value();
    let flat = |threshold| Paracurve {
        threshold,
        ..curve()
    };
    let inverse = Paracurve {
        inverse: true,
        ..curve()
    };
    for (kind, height) in [
        (curve(), up),
        (flat(2.9), up),
        (flat(3.), 0.),
        (inverse, -up),
    ] {
        let (z, draw) = first(&b, &a, kind.clone());
        assert!((z - height).abs() < 0.0001, "{kind:?} {z}");
        assert_eq!(draw, none);
    }
    let mut seen = Vec::new();
    for _ in 0..8 {
        let (mut b, mut draws) = (b.clone(), b.clone());
        for _ in 0..seen.len() {
            b.random_imp().value();
            draws.random_imp().value();
        }
        let turned = draws.dice(0.5);
        let raise = draws.random_imp().range_float(0.5, 1.5);
        let kind = Paracurve {
            random_inverse: true,
            random_raise: Some((0.5, 1.5)),
            ..curve()
        };
        let (z, draw) = first(&b, &a, kind);
        let height = if turned { -raise * up } else { raise * up };
        assert!((z - height).abs() < 0.0001, "{turned} {raise} {z}");
        assert_eq!(draw, draws.random_imp().value());
        seen.push(turned);
    }
    assert!(seen.contains(&true) && seen.contains(&false));
}
/// 2EEF5CC and 2EEF830: it stays for its delay. After that alone it flies back to its source, at another speed.
#[test]
fn a_curve_stays_where_it_lands_or_comes_back() {
    let scene = |kind, board: Option<f32>| {
        let shot = Arc::new(made("test", piercing(9.), vec![part(flight(), kind)]));
        let (mut b, a, _) = field(shot.clone());
        if let Some(delay) = board {
            b.assign_ability_board(&a, "projectile_delay_time", BlackboardValue::Number(delay));
        }
        let id = between(&mut b, &a, &shot, WAY);
        (b, id)
    };
    let delayed = Paracurve {
        delay: Some(0.5),
        ..curve()
    };
    // 0.1 a step: after 29 it is a tenth away.
    let landed = |b: &mut BattleController, id| {
        run_for(b, 28);
        assert!(!motion(b, id).reached);
    };
    let (mut b, id) = scene(curve(), None);
    landed(&mut b, id);
    let steps = gone_after(&mut b, id, 2);
    for (board, wait) in [(None, 14), (Some(0.2), 5), (Some(0.), 0)] {
        let (mut b, id) = scene(delayed.clone(), board);
        landed(&mut b, id);
        assert_eq!(gone_after(&mut b, id, 40), steps + wait, "{board:?}");
    }
    let back = |delay| Paracurve {
        delay,
        comes_back: true,
        back_scale: 0.5,
        ..curve()
    };
    let (mut b, id) = scene(back(None), None);
    landed(&mut b, id);
    assert_eq!(
        gone_after(&mut b, id, 2),
        steps,
        "without a delay it just ends"
    );
    let shot = Arc::new(made(
        "test",
        piercing(9.),
        vec![part(flight(), back(Some(0.2)))],
    ));
    let (mut b, a, _) = field(shot.clone());
    let id = fire_at(&mut b, &a, &shot, Aim::Fixed([5., 2., 0.]));
    let [x, y, _] = b.mount_point(owner(&b), MountKind::HIT);
    let own = ObjectPtr::new(&b, id);
    let mut way = Vec::new();
    while own.lock(&b).is_some() && way.len() < 200 {
        let [x, y, _] = b.shot(id).position;
        way.push((x, y));
        run_for(&mut b, 1);
    }
    let long = |(ax, ay): (f32, f32), (bx, by): (f32, f32)| (ax - bx).hypot(ay - by);
    let steps: Vec<_> = way.windows(2).map(|at| long(at[0], at[1])).collect();
    assert!((steps[10] - 0.1).abs() < 0.0003, "{steps:?}");
    // It rests at both ends for its delay, and flies half as fast in between.
    let rests: Vec<_> = steps.split(|&step| step > 0.0001).collect();
    let rests: Vec<_> = rests
        .iter()
        .map(|own| own.len())
        .filter(|&own| own > 0)
        .collect();
    assert_eq!(rests.len(), 2, "{steps:?}");
    assert!(rests.iter().all(|rest| (4..=6).contains(rest)), "{rests:?}");
    let slow = steps[steps.len() - rests[1] - 3];
    assert!((slow - 0.05).abs() < 0.0003, "{steps:?}");
    assert!(long(*way.last().unwrap(), (x, y)) <= 0.1);
}
