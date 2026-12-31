//! Who launches projectiles and who does something with them: RangedAttack, the abilities that have a projectile as
//! their target, and the nodes.
use super::Reason;
use super::ability_component_tests::{assignment, basic, install, spec};
use super::buff_tests::{buff, run_for, struck};
use super::event_tests::{costs, heard};
use super::modifier_tests::Log;
use super::node_tests::{act, refused, run, run_as};
use super::projectile_rule_tests::{Spy, field, fire_at, impacts, listed};
use super::projectile_tests::*;
use super::skill_tests::{alone, fill, only, run_to};
use crate::engine::action::{ActionList, FROM_PROJECTILE};
use crate::engine::context::Snapshot;
use crate::engine::{
    BattleController, Fp, InstanceId, Listener, ObjectPtr, RangeClass, RangeData, RangeOptions,
    RangeTable, Shape, UnitEvent,
};
use crate::entity::{
    AbilityRef, Aim, Attribute, DamageType, MELEE, MountKind, NORMAL, PartRef, ProjectileData,
    ProjectileEvent, TargetSource,
};
use crate::math::round4;
use crate::parts::ability::attack::{MultiAttack, Several};
use crate::parts::ability::hit::BasicAttack;
use crate::parts::ability::projectile_aura::{
    Check, Eliminate, MoveScale, ProbEliminate, ProjectileAura,
};
use crate::parts::ability::ranged::{Destination, Lost, MountGroup, Plain, Ranged};
use crate::parts::node::hit::Damage;
use crate::parts::projectile::class::Simple;
use crate::parts::projectile::movement::{Flight, Motion, Movement};
use serde_json::{Value, json};
use std::sync::Arc;

/// Its spell comes half a second after the cast begins, which lasts two.
pub(super) fn slow(shot: Arc<ProjectileData>) -> Ranged<Plain> {
    let mut base = BasicAttack {
        kind: DamageType::Pure,
        ..basic()
    };
    base.base.source = TargetSource::Input;
    base.base.include = true;
    base.base.delay = 0.5;
    shooter(base, shot)
}
/// It only ends by its time or its arrival, and nothing makes up for either.
pub(super) fn plain(key: &str, speed: f32, life: f32) -> Arc<ProjectileData> {
    let class = Simple {
        forces_at_end: false,
        forces_on_reach: true,
        ..simple(life)
    };
    let flight = Flight {
        reaches_at_end: false,
        ..flight()
    };
    let kind = advanced(speed);
    Arc::new(made(key, class, vec![Arc::new(Movement { flight, kind })]))
}
/// What flies now, but for the arrows of others.
pub(super) fn flying(b: &BattleController, key: &str) -> Vec<InstanceId> {
    let shots = b.shots().into_iter().filter_map(|shot| shot.lock(b));
    shots.filter(|&id| *b.shot(id).data.key == *key).collect()
}

#[test]
fn a_cast_waits_for_its_projectile_and_takes_it_along_if_it_is_cut() {
    let shot = plain("slow", 0.01, 4.);
    for (waits, keeps) in [(false, false), (true, false), (true, true)] {
        let (mut b, _, [one, ..]) = field(shot.clone());
        let owner = b.operators().next().unwrap().0;
        let mut own = slow(shot.clone());
        (own.own.waits, own.own.keeps) = (waits, keeps);
        (own.own.tells_end, own.own.tells_start) = (true, true);
        let a = install(&mut b, owner, spec(own));
        let told = [
            (UnitEvent::ProjectileCreated, 3),
            (UnitEvent::AttackFinished, 5),
        ];
        heard(&mut b, owner, &[], &told, &[]);
        assert!(b.cast_on(&a, Some(one), None, false));
        let told = |b: &mut BattleController, ticks, by| {
            let paid = costs(b, |b| run_for(b, ticks));
            paid.iter().filter(|&&own| own == 10 + by).count()
        };
        let mut started = b.clone();
        assert_eq!(told(&mut started, 40, 3), 1);
        run_for(&mut b, 40);
        assert_eq!(flying(&b, "slow").len(), 1);
        let mut cut = b.clone();
        // 302CF4C: only one that waits for them takes them along, unless `_notClearProjectileWhenCastEnd`.
        cut.interrupt_ability(&a);
        assert_eq!(flying(&cut, "slow").len(), usize::from(!waits || keeps));
        run_for(&mut b, 50);
        assert_eq!(b.ability(&a).cast.active, waits);
        // The event of the unit comes once, and only from here (3035C50).
        assert_eq!(told(&mut b, 60, 5), usize::from(waits));
        assert!(!b.ability(&a).cast.active && flying(&b, "slow").is_empty());
    }
}

#[test]
fn a_tile_cast_interrupts_its_shot_and_waits_for_time_not_animation() {
    use crate::parts::ability::tile::{Projectile, Tiles};
    let shot = Arc::new(made("tile", simple(0.5), vec![moves(0.01)]));
    let (mut b, _, [one, ..]) = field(shot.clone());
    let owner = b.operators().next().unwrap().0;
    let mut base = slow(shot);
    base.own.waits = true;
    base.own.anim_end = Some(3.);
    base.own.to = Destination::TargetTile;
    let a = install(
        &mut b,
        owner,
        spec(Tiles {
            base: Projectile {
                base,
                clear: false,
                keep: false,
            },
            face: None,
            include: true,
            root: false,
        }),
    );
    assert!(b.cast_on(&a, Some(one), None, false));
    run_for(&mut b, 20);
    assert_eq!(flying(&b, "tile").len(), 1);
    // 304DF00 clears a waiting projectile even before its natural end.
    let mut cut = b.clone();
    cut.interrupt_ability(&a);
    assert!(!cut.ability(&a).cast.active && flying(&cut, "tile").is_empty());
    super::side_tests::advance_until(&mut b, |b| flying(b, "tile").is_empty());
    run_for(&mut b, 10);
    b.emit(UnitEvent::AnimationEnd, owner, crate::engine::Arg::Nothing);
    // 305127C: the three-second minimum is fixed even when AnimationEnd arrives early.
    run_for(&mut b, 77);
    assert!(b.ability(&a).cast.active);
    run_for(&mut b, 6);
    assert!(!b.ability(&a).cast.active);
}

#[test]
fn a_shot_tracks_the_flying_hit_transform_separately_from_the_baked_socket() {
    use crate::stage::map::MotionMode;
    let shot = arrow("slow", 0.01, 5.);
    let (mut b, _, _) = field(shot.clone());
    let owner = b.operators().next().unwrap().0;
    let a = install(&mut b, owner, spec(slow(shot)));
    b.change_block_mode(owner, Some(MotionMode::Fly));
    assert!(b.cast_on(&a, Some(owner), None, false));
    run_for(&mut b, 20);
    let id = flying(&b, "slow")[0];
    let me = PartRef {
        projectile: id,
        index: b.shot(id).movement.unwrap(),
    };
    let at = |b: &BattleController| b.shot_part::<Motion>(me).target;
    let baked = b.mount_point(owner, MountKind::HIT);
    let raised = at(&b);
    assert!(raised[1] > baked[1]);
    b.change_block_mode(owner, None);
    run_for(&mut b, 1);
    assert_eq!(at(&b), raised); // Movement ran before the animator's late tick.
    run_for(&mut b, 1);
    assert_eq!(at(&b), baked);
}

#[test]
fn a_shot_keeps_aiming_low_after_a_flying_operator_falls() {
    use crate::stage::map::MotionMode;
    let shot = arrow("slow", 0.01, 5.);
    let (mut b, _, [enemy, ..]) = field(shot.clone());
    let target = b.operators().next().unwrap().0;
    let a = install(&mut b, enemy, spec(slow(shot.clone())));
    b.change_block_mode(target, Some(MotionMode::Fly));
    run_for(&mut b, 1);
    let aim = b.hit_mount(target);
    let projectile = fire_at(&mut b, &a, &shot, aim);
    let me = PartRef {
        projectile,
        index: b.shot(projectile).movement.unwrap(),
    };
    let at = |b: &BattleController| b.shot_part::<Motion>(me).target;
    let raised = at(&b);
    let mut fallen = b.clone();
    struck(
        &mut fallen,
        Some(enemy),
        target,
        Fp::from(1_000_000),
        DamageType::Pure,
    );
    assert!(!fallen.unfinished(target));
    assert_eq!(fallen.block_mode(target), MotionMode::Fly);
    let lowered = fallen.aim_point(&aim).unwrap().unwrap();
    assert!(lowered[1] < raised[1]);
    // The shot reads the result of the first late tick on the second tick.
    run_for(&mut b, 2);
    run_for(&mut fallen, 2);
    assert!(b.alive(target));
    assert_eq!(at(&b), raised);
    assert_eq!(at(&fallen), lowered);
}

#[test]
fn a_projectile_goes_where_its_ability_sends_it() {
    let shot = arrow("slow", 0.01, 5.);
    for (to, traced) in [
        (Destination::Target, true),
        (Destination::Input, false),
        (Destination::TargetPlace, false),
        (Destination::TargetTile, false),
        (Destination::OverTile, false),
    ] {
        let (mut b, _, [one, ..]) = field(shot.clone());
        let owner = b.operators().next().unwrap().0;
        b.set_position(one, (3.25, 2.125));
        let mut own = slow(shot.clone());
        own.own.to = to;
        let a = install(&mut b, owner, spec(own));
        assert!(b.cast_on(&a, Some(one), None, false));
        run_for(&mut b, 20);
        let [id] = flying(&b, "slow")[..] else {
            panic!("{to:?}");
        };
        assert_eq!(b.shot(id).trace.is_some(), traced);
        let index = b.shot(id).movement.unwrap();
        let me = PartRef {
            projectile: id,
            index,
        };
        let place = b.shot_part::<Motion>(me).target;
        let expected = match to {
            Destination::Target => b.mount_point(one, MountKind::HIT),
            Destination::Input | Destination::TargetPlace | Destination::OverTile => {
                [3.25, 2.125, 0.]
            }
            Destination::TargetTile => [3., 2., 0.],
        };
        assert_eq!(place, expected, "{to:?}");
    }
}

/// char_253_greyy: `_emitToInputPosWhenTargetIsInvalid`, and what lies near is hit at the arrival.
#[test]
fn a_lost_target_still_draws_a_projectile_to_where_it_was() {
    for (lost, place) in [
        (Lost::Nowhere, None),
        (Lost::Point, Some([3.25, 2., 0.])),
        (Lost::Tile, Some([3., 2., 0.])),
    ] {
        let shot = arrow("slow", 0.01, 5.);
        let (mut b, _, [one, ..]) = field(shot.clone());
        let owner = b.operators().next().unwrap().0;
        b.set_position(one, (3.25, 2.));
        let mut own = slow(shot.clone());
        own.own.lost = lost;
        own.base.base.empty = true;
        let a = install(&mut b, owner, spec(own));
        assert!(b.cast_on(&a, Some(one), None, false));
        struck(&mut b, None, one, Fp::from(1_000_000), DamageType::Pure);
        run_for(&mut b, 20);
        let shots = flying(&b, "slow");
        assert_eq!(shots.len(), usize::from(place.is_some()), "{lost:?}");
        for id in shots {
            assert!(b.shot(id).trace.is_none());
            let index = b.shot(id).movement.unwrap();
            let me = PartRef {
                projectile: id,
                index,
            };
            assert_eq!(Some(b.shot_part::<Motion>(me).target), place);
        }
    }
}

/// GetNextMountPoint 27C8628.
#[test]
fn a_group_of_mount_points_goes_round_or_draws_and_one_alone_does_neither() {
    let shot = arrow("slow", 0.01, 5.);
    let (mut b, _, [one, ..]) = field(shot.clone());
    let owner = b.operators().next().unwrap().0;
    let mounts = &mut b.unit_mut(owner).body.as_mut().unwrap().mounts;
    for (kind, up) in [(5, 1.), (6, 2.)] {
        mounts[kind] = Some([[0., up, 0.]; 2]);
    }
    let [low, high] = [5, 6].map(|kind| b.mount_point(owner, MountKind(kind))[1]);
    let middle = (low + high) / 2.;
    let start = |b: &mut BattleController, random, points: &[u8]| {
        let mut own = slow(shot.clone());
        own.own.group = Some(MountGroup {
            random,
            points: points.iter().map(|&kind| MountKind(kind)).collect(),
        });
        let a = install(b, owner, spec(own));
        let mut found = Vec::new();
        for _ in 0..3 {
            assert!(b.cast_on(&a, Some(one), None, false));
            run_for(b, 20);
            let id = flying(b, "slow")[0];
            found.push(b.shot(id).position[1] > middle);
            b.stop_shot(id);
            b.interrupt_ability(&a);
            b.reset_cooldown(&a, false);
        }
        found
    };
    assert_eq!(start(&mut b.clone(), false, &[5, 6]), [false, true, false]);
    let next = |b: &BattleController| b.clone().random_imp().range_int(0, 1_000_000);
    let (mut alone, mut drawn) = (b.clone(), b.clone());
    assert_eq!(start(&mut alone, true, &[6]), [true; 3]);
    let mut plain = b.clone();
    start(&mut plain, false, &[5, 6]);
    assert_eq!(next(&alone), next(&plain));
    start(&mut drawn, true, &[5, 6]);
    assert_ne!(next(&drawn), next(&plain));
}

/// MultiRangedAttack 30314A0 and 3030FE4: which one and from where, spell by spell.
#[test]
fn each_spell_of_a_multiple_shot_has_its_own_projectile_and_point() {
    let shot = |key| arrow(key, 0.01, 20.);
    let (mut b, _, [one, ..]) = field(shot("first"));
    let owner = b.operators().next().unwrap().0;
    b.unit_mut(owner).body.as_mut().unwrap().mounts[5] = Some([[0., 2., 0.]; 2]);
    let [low, high] = [2, 5].map(|kind| b.mount_point(owner, MountKind(kind))[1]);
    let Ranged { base, mut own, .. } = slow(shot("first"));
    own.tells_start = true;
    let kind = Several {
        later: vec![shot("second"), shot("third")],
        last: Some(shot("last")),
        mounts: vec![MountKind(5), MountKind(5)],
        first_places: false,
    };
    let a = install(
        &mut b,
        owner,
        spec(MultiAttack {
            refresh_target: None,
            base: Arc::new(Ranged { base, own, kind }),
            additional: 4,
            delta: 0.1,
            events: false,
            first_actions: false,
            first_buffs: false,
            last_buffs: false,
            single_after_first: false,
            refresh_times: false,
            refresh_check: false,
            wait_attack: false,
            min_post: Fp::from(0),
        }),
    );
    let log = Log::default();
    let hears = log.clone();
    let events = &mut b.unit_mut(owner).events;
    let told: Listener = Arc::new(move |_, _| hears.say("told".into()));
    events.listen(UnitEvent::ProjectileCreated, false, &told);
    assert!(b.cast_on(&a, Some(one), None, false));
    run_for(&mut b, 50);
    let found = ["first", "second", "third", "last"].map(|key| {
        let shots = flying(&b, key).into_iter();
        shots
            .map(|id| b.shot(id).position[1] > (low + high) / 2.)
            .collect::<Vec<_>>()
    });
    // The third stays for the fourth spell, and the fifth is the last.
    let expected = [vec![true], vec![true], vec![false; 2], vec![false]];
    assert_eq!(found, expected);
    // 302D0CC tells of those alone that have no point of their own.
    assert_eq!(log.take(), "told told told");
}

/// `_clearProjectileWhenDead`, which only char_4004_pudd has (2B65D2C).
#[test]
fn whoever_leaves_may_take_his_projectiles_along() {
    for clears in [false, true] {
        let shot = plain("slow", 0.5, 5.);
        let (mut b, _, [one, ..]) = field(shot.clone());
        let owner = b.operators().next().unwrap().0;
        Arc::make_mut(&mut b.unit_mut(owner).combat).clears_shots = clears;
        let a = install(&mut b, owner, spec(slow(shot)));
        assert!(b.cast_on(&a, Some(one), None, false));
        run_for(&mut b, 20);
        let shot = ObjectPtr::new(&b, flying(&b, "slow")[0]);
        b.finish_me(owner, Reason::Withdraw);
        run_for(&mut b, 2);
        assert_eq!(shot.lock(&b).is_none(), clears);
    }
}

#[test]
fn an_attack_that_goes_faster_tells_its_projectiles() {
    let log = Log::default();
    let shot = Arc::new(made(
        "slow",
        simple(5.),
        vec![moves(0.01), Spy::quiet(&log)],
    ));
    let (mut b, _, [one, ..]) = field(shot.clone());
    let owner = b.operators().next().unwrap().0;
    let a = install(&mut b, owner, spec(slow(shot)));
    assert!(b.cast_on(&a, Some(one), None, false));
    run_for(&mut b, 20);
    assert_eq!(log.take(), "born");
    b.attack_time_changed(&a, Fp::from(1));
    assert_eq!(log.take(), "time");
}

#[derive(Debug)]
struct Round(f32);
impl RangeClass for Round {
    fn init(&self, range: &mut crate::engine::Range, _: &RangeOptions, _: &RangeTable) {
        range.shapes = vec![Shape::Circle {
            center: (0., 0.),
            radius: self.0,
        }];
        range.origin = Some(range.shapes.clone());
    }
}
/// An aura of Spot for projectiles of his side, one tile wide.
pub(super) fn aura(
    b: &mut BattleController,
    check: Check,
    behaviour: impl crate::engine::ability::BehaviourClass + 'static,
) -> AbilityRef {
    let owner = b.operators().next().unwrap().0;
    let mut own = spec(ProjectileAura(check));
    own.behaviours.push(Arc::new(behaviour));
    let a = b.make_abilities(owner, &[own]).pop().unwrap();
    let data = RangeData {
        path: 0.into(),
        class: Arc::new(Round(1.)),
        frames: None,
        turns: false,
        reads_board: false,
        solid: None,
    };
    let range = b.make_range(data, ObjectPtr::new(b, owner));
    b.ability_mut(&a).collider = Some(range);
    b.give_ability(&a, owner, &assignment());
    b.attach_ability(&a, owner, false);
    a
}
pub(super) fn any() -> Check {
    Check {
        graphic_exclude: false,
        side: 1,
        kind: None,
        keys: Vec::new(),
        own_only: false,
    }
}

#[test]
fn a_projectile_aura_checks_the_last_slot_first_on_both_crossings() {
    #[derive(Debug)]
    struct Watch(Log);
    impl crate::engine::ability::BehaviourClass for Watch {
        fn projectile(
            &self,
            b: &mut BattleController,
            _: &AbilityRef,
            _: usize,
            id: InstanceId,
            entered: bool,
        ) {
            self.0.say(format!(
                "{}{}",
                if entered { '+' } else { '-' },
                b.instance_uid(id)
            ));
        }
    }
    let mut data = made("slow", simple(9.), vec![moves(1.)]);
    data.base.main = Some("main".into());
    let shot = Arc::new(data);
    let (mut b, a, _) = field(shot.clone());
    let log = Log::default();
    let aura = aura(&mut b, any(), Watch(log.clone()));
    let far = [6., 2., 0.];
    let ids = [(); 2].map(|_| fire_at(&mut b, &a, &shot, Aim::Fixed(far)));
    let [first, last] = ids.map(|id| b.instance_uid(id));
    b.tick_ability(&aura, Fp::from(0));
    for id in ids {
        b.shot_mut(id).position = far;
    }
    b.tick_ability(&aura, Fp::from(0));
    assert_eq!(log.take(), format!("+{last} +{first} -{last} -{first}"));
    // Unregister swaps the tail into the hole, so the second slot now comes first.
    let third = fire_at(&mut b, &a, &shot, Aim::Fixed(far));
    b.stop_shot(ids[0]);
    b.shot_mut(ids[1]).position = b.shot(third).position;
    b.tick_ability(&aura, Fp::from(0));
    assert_eq!(log.take(), format!("+{last} +{}", b.instance_uid(third)));
}

/// 308B830, 314733C.
#[test]
fn an_aura_slows_a_projectile_with_a_main_effect_as_long_as_it_is_within() {
    let shot = |shown: bool| {
        let mut data = made("slow", simple(9.), vec![moves(1.)]);
        data.base.main = shown.then(|| "main".into());
        Arc::new(data)
    };
    let far = Aim::Fixed([6., 2., 0.]);
    for (shown, check, slows) in [
        (true, any(), true),
        (false, any(), false),
        (true, Check { side: 2, ..any() }, false),
        (
            true,
            Check {
                keys: vec!["other".into()],
                ..any()
            },
            false,
        ),
        (
            true,
            Check {
                keys: vec!["slow".into()],
                own_only: true,
                ..any()
            },
            true,
        ),
    ] {
        let (mut b, a, _) = field(shot(shown));
        let aura = aura(&mut b, check, MoveScale(0.5));
        let id = fire_at(&mut b, &a, &shot(shown), far);
        // The first step may come before the aura has seen it.
        run_for(&mut b, 2);
        let (time, [x, ..]) = (b.shot(id).time, b.shot(id).position);
        run_for(&mut b, 10);
        let expected = if slows { 0.5 } else { 1. };
        let passed = (b.shot(id).time - time).as_float();
        assert!((passed - expected / 3.).abs() < 0.001, "{passed}");
        assert!((b.shot(id).position[0] - x - expected / 3.).abs() < 0.01);
        assert_eq!(b.shot(id).scales.len(), usize::from(slows));
        let mut left = b.clone();
        run_for(&mut left, 60);
        assert!(left.shot(id).position[0] > 3. && left.shot(id).scales.is_empty());
        // 308B110.
        b.detach_ability(&aura);
        assert!(b.shot(id).scales.is_empty());
    }
}

#[test]
fn a_projectile_is_eliminated_by_an_aura_or_an_ability_unless_it_cannot_be() {
    for (shown, on_enter, gone) in [
        (true, true, true),
        (false, true, false),
        (true, false, false),
    ] {
        let mut data = made("slow", simple(9.), vec![moves(0.01)]);
        data.base.main = shown.then(|| "main".into());
        let shot = Arc::new(data);
        let (mut b, a, [one, ..]) = field(shot.clone());
        aura(&mut b, any(), ProbEliminate { on_enter });
        let id = fire(&mut b, &a, &shot, one);
        let own = ObjectPtr::new(&b, id);
        run_for(&mut b, 3);
        assert_eq!(own.lock(&b).is_none(), gone);
    }
    let shot = arrow("slow", 0.01, 9.);
    let (mut b, a, [one, ..]) = field(shot.clone());
    let owner = b.ability_owner(&a);
    let mut own = super::ability_component_tests::animated();
    own.source = TargetSource::Input;
    let catcher = install(&mut b, owner, spec(Eliminate(own)));
    let hp = b.unit(one).hp;
    let id = fire(&mut b, &a, &shot, one);
    let made = b.reset_shot_selector(id, None, &listed(&[]));
    b.ability_mut(&catcher).selector = Some(made);
    let own = ObjectPtr::new(&b, id);
    assert!(b.cast_on(&catcher, Some(one), None, false));
    run_for(&mut b, 5);
    assert!(own.lock(&b).is_none());
    assert_eq!(b.unit(one).hp, hp, "an eliminated one hits nobody");
}

/// A node with an attack of its own, whose source is gone when it hits (29E65BC, E8 NO-CACHE).
#[test]
fn an_attack_that_no_registration_has_kept_is_gone_with_its_source() {
    for (caches, lost) in [(true, 100), (false, 0)] {
        let shot = arrow("slow", 1., 5.);
        let (mut b, a, [one, ..]) = field(shot.clone());
        let owner = b.ability_owner(&a);
        b.overwrite_raw(owner, Attribute::Atk, Fp::from(100), true);
        let node = Damage {
            state: b.make_hit(Fp::from(1)),
            kind: DamageType::Pure,
            cached: Some(false),
            way: MELEE,
            attack: NORMAL,
            dynamic: false,
        };
        let id = fire(&mut b, &a, &shot, one);
        let list = ActionList::new(vec![Box::new(node)]);
        b.register_actions(id, ProjectileEvent::HitObject, &list, false, caches);
        let hp = b.unit(one).hp;
        b.finish_me(owner, Reason::Withdraw);
        run_for(&mut b, 60);
        assert_eq!(hp - b.unit(one).hp, Fp::from(lost));
    }
}

pub(super) fn emit(fields: Value) -> super::node_tests::Act {
    let mut all = json!({
        "_mountPoint": "MUZZLE", "_emitOnRootTile": false, "_ev": "ON_HIT_OBJECT", "_actions": [],
        "_overwriteActions": false, "_buffDataList": [], "_overwriteBuffs": false,
        "_sourceType": "BUFF_OWNER", "_targetType": "TARGET", "_targetPosFromBB": false,
        "_projectileKey": "projectile_arrow", "_useSourceAsProjectileSource": false,
        "_useProjectileAsTarget": false, "_useTargetAsStartPoint": false,
        "_useSourceProjectileAsStartPoint": false, "_startPosFromBB": false, "_startPosRowKey": "",
        "_startPosColKey": "", "_checkPosAsTile": true, "_extraBlackboard": false,
        "_overwriteBlackboard": false, "_useTileAsTarget": false, "_cacheAtkToActions": false,
        "_useSnapshotAbilityWhenFromBuff": false, "_useTargetRootTile": false,
        "_useAbilityTileSelector": false, "_abilityName": "", "_useAbilityFromOther": false,
        "_abilityOwner": "SOURCE", "_dealHitTargetAfterCreate": false, "_forceDealHitTarget": true,
    });
    for (name, value) in fields.as_object().unwrap() {
        all[name] = value.clone();
    }
    act("EmitProjectile", all)
}
/// Spot with a buff of his ability, and `projectile_arrow` as one that his units manage.
pub(super) fn carrier() -> (BattleController, InstanceId, u32, [InstanceId; 3]) {
    let mut data = made("projectile_arrow", simple(9.), vec![moves(0.01)]);
    data.base.managed = true;
    let shot = Arc::new(data);
    let (mut b, a, all) = field(shot.clone());
    let owner = b.ability_owner(&a);
    let game_run = Arc::make_mut(&mut b.running_game().run);
    game_run.shots.insert("projectile_arrow".into(), shot);
    let own = b.give_ability_buff(&a, owner, &Arc::new(buff("carrier", &[]).into()));
    (b, owner, own.unwrap().uid, all)
}

#[test]
fn a_node_launches_with_the_ability_of_its_buff_and_the_given_source() {
    let (mut b, owner, own, _) = carrier();
    let known = |b: &BattleController| flying(b, "projectile_arrow");
    assert!(run(&mut b, owner, own, &[emit(json!({}))]));
    let [id] = known(&b)[..] else { panic!() };
    let me = ObjectPtr::new(&b, owner);
    assert_eq!((b.shot(id).source, b.shot(id).trace), (me, Some(me)));
    let own_ptr = ObjectPtr::new(&b, id);
    assert_eq!(*b.managed_shots(owner), [own_ptr]);
    // 29E4B34 does not put it into the list of its source.
    let given = emit(json!({ "_useSourceAsProjectileSource": true }));
    assert!(run(&mut b, owner, own, &[given]));
    assert_eq!((known(&b).len(), b.managed_shots(owner).len()), (2, 1));
    // The board names another place, which has to be on the map if the node says so.
    for (checks, row, found) in [(true, 2, true), (true, 99, false), (false, 99, true)] {
        let mut b = b.clone();
        let place = emit(json!({ "_targetPosFromBB": true, "_checkPosAsTile": checks }));
        let place = place.with("row", row as f32).with("col", 4.);
        assert_eq!(run(&mut b, owner, own, &[place]), found);
        assert_eq!(known(&b).len(), 2 + usize::from(found));
        if found {
            assert!(b.shot(known(&b)[2]).trace.is_none());
        }
    }
    // A buff that no ability has brought launches nothing.
    let buff = b
        .add_buff(owner, None, buff("alone", &[]))
        .unwrap()
        .unwrap();
    assert!(!run(&mut b, owner, buff.uid, &[emit(json!({}))]));
}

/// 26DF3B8 allocates the pair before running Init on either part.
#[test]
fn a_skin_launches_the_logic_then_an_independent_graphic() {
    let (mut b, owner, buff, [enemy, ..]) = carrier();
    let data = b.character(owner).data;
    b.unit_mut(owner).body.as_mut().unwrap().mounts[5] = Some([[0., 3., 0.]; 2]);
    let high = crate::math::round4(b.mount_point(owner, MountKind(5))[1]);
    let input = Arc::make_mut(&mut b.running_game().run);
    for key in ["logic", "graphic"] {
        input.shots.insert(
            key.into(),
            Arc::new(made(key, simple(9.), vec![moves(0.01)])),
        );
    }
    input.squad[data].replacements.insert(
        "projectile_arrow".into(),
        crate::entity::card::ShotPair {
            logic: "logic".into(),
            graphic: "graphic".into(),
            muzzle: MountKind(5),
            skin_logic: false,
        },
    );
    assert!(run(
        &mut b,
        owner,
        buff,
        &[emit(json!({"_emitOnRootTile":true}))]
    ));
    let main = flying(&b, "logic")[0];
    let graphic = flying(&b, "graphic")[0];
    assert_eq!(b.instance_uid(main) + 1, b.instance_uid(graphic));
    assert_eq!(b.shot(main).graphic.lock(&b), Some(graphic));
    assert!(b.shot(graphic).only_graphic && !b.shot(main).only_graphic);
    let launched = b.trace().unwrap().iter().filter_map(|r| match r.event {
        crate::trace::Event::Launch {
            uid, launch_type, ..
        } => Some((uid, launch_type)),
        _ => None,
    });
    let [own, visual] = [main, graphic].map(|id| b.instance_uid(id));
    assert!(launched.eq([(own, 1), (visual, 2)]));
    assert!(flying(&b, "projectile_arrow").is_empty());
    assert_eq!(b.shot(main).position[1], high);
    assert_ne!(b.shot(graphic).position[1], high);
    Arc::make_mut(&mut b.running_game().run).squad[data]
        .replacements
        .get_mut("projectile_arrow")
        .unwrap()
        .skin_logic = true;
    assert!(run(
        &mut b,
        owner,
        buff,
        &[emit(json!({"_emitOnRootTile":true}))]
    ));
    let actual = flying(&b, "graphic")[1];
    assert_eq!(
        b.shot(actual).position,
        b.shot(flying(&b, "logic")[1]).position
    );
    assert_ne!(b.shot(actual).position[1], high);
    assert!(run(&mut b, owner, buff, &[emit(json!({}))]));
    assert_eq!(b.shot(flying(&b, "logic")[2]).position[1], high);

    // 26DF698/6C4: the skin's graphic does not participate in the volley.
    let volley =
        super::node_tests::shipped_act("oxi_s_3_wave", "EmitDirectionalMapEdgeProjectileVolley")
            .but("_projectileKey", json!("projectile_arrow"))
            .with("wave_half_width", 0.);
    assert!(run(&mut b, owner, buff, &[volley]));
    let logic = flying(&b, "logic")[3];
    let graphic = b.shot(logic).graphic.lock(&b).unwrap();
    assert!(b.shot(logic).shared_board.is_some());
    assert!(b.shot(graphic).shared_board.is_none());
    // DealHitTarget 29E23A8 of the graphic has its row, though it gives nothing.
    let (visual, target) = (b.instance_uid(graphic), b.instance_uid(enemy));
    assert!(b.hit_with(graphic, enemy, true));
    assert_eq!(impacts(&b, visual), [(target, 1, 1)]);
    b.stop_shot(logic);
    assert!(b.shot(logic).shared_board.is_none());
}

/// Like a harpoon (29D84C4): notes at the end of the base stop whether the graphic half is gone.
#[derive(Debug)]
struct Releases(Simple, Arc<std::sync::Mutex<Vec<bool>>>);
impl crate::engine::projectile::ProjectileClass for Releases {
    fn base(&self) -> Option<&dyn crate::engine::projectile::ProjectileClass> {
        Some(&self.0)
    }
    fn stopped(&self, b: &mut BattleController, me: InstanceId) {
        self.0.stopped(b, me);
        let gone = b.shot(me).graphic.lock(b).is_none();
        self.1.lock().unwrap().push(gone);
    }
}

/// OnProjectileReached 29EB7E8 and OnProjectileStop 29EB570 clear the main effect; only
/// `_stopGraphicProjectileWhenClearMainEffect` makes that stop the graphic half (29EBD00).
#[test]
fn a_logic_projectile_stops_its_graphic_only_with_the_flags_of_its_prefab() {
    let shipped = crate::stage::prefab::shipped::Shipped::open();
    // (key, stopped when the logic half arrives, stopped when it ends)
    for (key, reached, ended) in [
        ("projectile_snsant_s2_logic", true, true),
        ("projectile_snsant_s1_logic", false, true),
        ("projectile_chr_almond_s1_logic", false, true),
        ("projectile_arrow", false, false),
    ] {
        let own = shipped.projectile(key).unwrap().base.clone();
        let flies = || Simple {
            stops_at_max: false,
            forces_at_end: false,
            ..simple(9.)
        };
        let released = Arc::default();
        let class = Releases(flies(), Arc::clone(&released));
        let mut data = made("logic", class, vec![moves(9.)]);
        (data.base.stops_graphic, data.base.clears_on_reach) =
            (own.stops_graphic, own.clears_on_reach);
        let (mut b, owner, buff, _) = carrier();
        let index = b.character(owner).data;
        let input = Arc::make_mut(&mut b.running_game().run);
        input.shots.insert("logic".into(), Arc::new(data));
        let visual = made("graphic", flies(), vec![moves(0.01)]);
        input.shots.insert("graphic".into(), Arc::new(visual));
        input.squad[index].replacements.insert(
            "projectile_arrow".into(),
            crate::entity::card::ShotPair {
                logic: "logic".into(),
                graphic: "graphic".into(),
                muzzle: MountKind(5),
                skin_logic: false,
            },
        );
        let act = emit(json!({"_emitOnRootTile":true}));
        assert!(run(&mut b, owner, buff, &[act]), "{key}");
        let (logic, graphic) = (flying(&b, "logic")[0], flying(&b, "graphic")[0]);
        let [own, visual] = [logic, graphic].map(|id| b.instance_uid(id));
        for _ in 0..90 {
            // Its movement ends it as soon as it is there.
            if !b.shot(logic).stopped {
                b.common_tick_shot(logic, crate::engine::FIXED_DELTA_TIME_FP);
            }
        }
        // 29DD998 is before Reached 29DD9FC, 29EB570 in the base stop.
        let rows = b.trace().unwrap().iter().filter_map(|r| match r.event {
            crate::trace::Event::ProjStop { uid, .. } if uid == visual => Some("graphic"),
            crate::trace::Event::ProjStop { uid, .. } if uid == own => Some("logic"),
            crate::trace::Event::ProjReached { uid } if uid == own => Some("reached"),
            _ => None,
        });
        let expected: &[_] = match (reached, ended) {
            (true, _) => &["graphic", "reached", "logic"],
            (_, true) => &["reached", "logic", "graphic"],
            _ => &["reached", "logic"],
        };
        assert_eq!(rows.collect::<Vec<_>>(), expected, "{key}");
        assert_eq!(*released.lock().unwrap(), [ended], "{key} released");
    }
}

#[test]
fn an_ability_tile_request_respects_the_root_and_the_previous_aim() {
    let (mut b, owner, buff, _) = carrier();
    let tile = emit(json!({"_useTileAsTarget":true,"_useAbilityTileSelector":true}));
    assert!(!run(&mut b, owner, buff, std::slice::from_ref(&tile)));
    assert!(run(
        &mut b,
        owner,
        buff,
        &[tile.clone().but("_useTargetRootTile", true.into())]
    ));
    assert!(run(
        &mut b,
        owner,
        buff,
        &[tile.but("_abilityName", "missing".into())]
    ));
    let ids = flying(&b, "projectile_arrow");
    assert_eq!(ids.len(), 2);
    assert_eq!(b.shot(ids[1]).trace, Some(ObjectPtr::new(&b, owner)));
}

#[test]
fn the_nodes_for_managed_projectiles_emit_from_each_and_end_them() {
    let (mut b, owner, own, _) = carrier();
    for given in [false, false, true] {
        let node = emit(json!({ "_useSourceAsProjectileSource": given }));
        assert!(run(&mut b, owner, own, &[node]));
    }
    let first = flying(&b, "projectile_arrow");
    assert_eq!((first.len(), b.managed_shots(owner).len()), (3, 2));
    let each = act(
        "EmitProjectileFromManagedProjectiles",
        json!({ "_targetType": "BUFF_OWNER", "_projectileKey": "projectile_arrow",
            "_useProjectileAsSource": true, "_addBbKeyForEachProjectile": "turn", "_addBbValue": 2.0,
            "_addBbDefaultValue": 5.0, "_copyBb": false }),
    );
    assert!(run(&mut b, owner, own, &[each]));
    let all = flying(&b, "projectile_arrow");
    assert_eq!(all.len(), 5);
    let children: Vec<_> = all[3..].iter().map(|&id| b.shot(id).position).collect();
    assert_eq!(children, [0, 1].map(|i| b.shot(first[i]).position));
    // They share the board of the ability, which has what the last one was given.
    let board = b.shot(first[1]).payload.board.clone();
    assert_eq!(b.board(Some(&board)).int("turn"), Some(7));
    let ends = act(
        "FinishManagedProjectiles",
        json!({ "_targetType": "BUFF_OWNER" }),
    );
    assert!(run(&mut b, owner, own, &[ends]));
    assert!(b.managed_shots(owner).is_empty());
    assert_eq!(flying(&b, "projectile_arrow"), [first[2], all[3], all[4]]);
}

#[test]
fn a_projectile_emits_another_beside_it() {
    let (mut b, owner, own, _) = carrier();
    assert!(run(&mut b, owner, own, &[emit(json!({}))]));
    let id = flying(&b, "projectile_arrow")[0];
    let node = act(
        "EmitProjectileFromProjectile",
        json!({ "_projectileKey": "projectile_arrow", "_emitOffsetBbKey": "off" }),
    );
    let snapshot = Snapshot {
        projectile: Some(id),
        ..b.snapshot()
    };
    // RandomDirectionV2 3B38D10 takes two of randomImp, x and then y, and none without an offset (327E544).
    for offset in [0.5, 0.] {
        let (mut b, mut draws) = (b.clone(), b.clone());
        let node = node.clone().with("off", offset);
        assert!(run_as(
            &mut b,
            &[node],
            FROM_PROJECTILE,
            &mut snapshot.clone()
        ));
        let child = flying(&b, "projectile_arrow")[1];
        let mut draw = || match offset > 0. {
            true => 2. * draws.random_imp().value() - 1.,
            false => 1.,
        };
        let [x, y] = [draw(), draw()];
        let long = (x * x + y * y).sqrt();
        let [px, py, pz] = b.shot(id).position;
        let place = [px + x / long * offset, py + y / long * offset, pz];
        assert_eq!(b.shot(child).position, place.map(round4), "{offset}");
        let next = |b: &mut BattleController| {
            let own = b.random_imp().value();
            (own, b.random_trivial().value())
        };
        assert_eq!(next(&mut b), next(&mut draws));
    }
}

/// TriggerAutoSkill 32AA9AC: if there is no input target, `_fallbackToProjectileSource` takes whom the projectile is
/// from.
#[test]
fn an_automatic_skill_falls_back_to_the_source_of_a_projectile() {
    let mut b = alone(super::ability_tests::SPOT, &[], |_| {});
    run_to(&mut b, 40);
    let owner = only(&b);
    fill(&mut b, owner);
    b.skill_mut(owner).kind = crate::stage::SkillType::Auto;
    let shot = arrow("test", 0.01, 9.);
    let a = install(&mut b, owner, spec(shooter(basic(), shot.clone())));
    let id = fire(&mut b, &a, &shot, owner);
    for (falls_back, projectile, expected) in [
        (false, Some(id), None),
        (true, None, None),
        (true, Some(id), Some(owner)),
    ] {
        let mut b = b.clone();
        let node = act(
            "TriggerAutoSkill",
            json!({
                "_targetType": "TARGET", "_checkBeforeTrigger": true, "_useInputTarget": true,
                "_inputTargetType": "MODIFIER_SOURCE", "_fallbackToProjectileSource": falls_back,
            }),
        );
        let mut snapshot = Snapshot {
            target: Some(owner),
            projectile,
            ..b.snapshot()
        };
        let ran = run_as(&mut b, &[node], FROM_PROJECTILE, &mut snapshot);
        let input = b.input_target(&b.main_skill(owner));
        assert_eq!((ran, input), (true, expected), "{falls_back}");
    }
}

#[test]
fn what_nobody_builds_yet_is_refused_by_its_field() {
    let field = "_startPosFromBB";
    assert_eq!(refused(emit(json!({ field: true }))).0, field);
    let missing = emit(json!({ "_projectileKey": "projectile_nobody" }));
    assert_eq!(refused(missing).0, "_projectileKey projectile_nobody");
}
