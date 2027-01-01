//! What a projectile does from its birth to its end (chapter 27), each rule on one made for it. The slimes that
//! Spot blocks are its targets.
use super::ability_component_tests::{basic, install, spec};
use super::buff_tests::{buff, crowd, keys, run_for};
use super::event_tests::costs;
use super::modifier_tests::Log;
use super::options_tests::asks;
use super::projectile_tests::*;
use super::search_tests::part;
use crate::engine::ability::Channel;
use crate::engine::action::{ALL, ActionList, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::Snapshot;
use crate::engine::projectile::{Launch, Origin, ProjectileClass, ProjectilePart, Scaling, Touch};
use crate::engine::{
    BattleController, BlackboardValue, BuffEvent, Fp, Given, InstanceId, ObjectPtr, RangeData,
    Search, Selector, SelectorClass, SelectorRef, Shape, Validator, ValidatorClass,
};
use crate::entity::{
    AbilityRef, Aim, BuffData, DamageType, MountKind, PartRef, ProjectileData, ProjectileEvent,
};
use crate::math::Vec2;
use crate::parts::ability::hit::BasicAttack;
use crate::parts::projectile::action::Adds;
use crate::parts::projectile::aura::AuraHit;
use crate::parts::projectile::bounce::{Bounce, Fading};
use crate::parts::projectile::class::{self, Lasso, Life, LifeType, Link};
use crate::parts::projectile::hit::{Around, Hit, Hits, Multi, Plain, Scaled};
use crate::parts::projectile::movement::{
    Advanced, AttachTo, Bounced, Flight, Heading, MoveType, Movement,
};
use crate::parts::projectile::selector::{Scattered, Selected, Selects, Tiles};
use crate::parts::target::range::Colliders;
use crate::parts::{RANGES, find};
use crate::trace::Event;
use serde_json::json;
use std::sync::Arc;

/// It tells what it hears, and can do something then.
#[derive(Debug)]
pub(super) struct Spy(pub Log, pub fn(&mut BattleController, PartRef, &str));
impl Spy {
    pub(super) fn quiet(log: &Log) -> Arc<dyn ProjectilePart> {
        Arc::new(Self(log.clone(), |_, _, _| {}))
    }
    fn hears(&self, b: &mut BattleController, me: PartRef, what: &str) {
        self.0.say(what.into());
        (self.1)(b, me, what);
    }
}
impl ProjectilePart for Spy {
    fn born(&self, b: &mut BattleController, me: PartRef) {
        self.hears(b, me, "born");
    }
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        self.hears(b, me, "stopped");
    }
    fn reached(&self, b: &mut BattleController, me: PartRef) {
        self.hears(b, me, "reached");
    }
    fn hit(&self, b: &mut BattleController, me: PartRef, _: InstanceId) {
        self.hears(b, me, "hit");
    }
    fn attack_time_changed(&self, b: &mut BattleController, me: PartRef, _: Fp) {
        self.hears(b, me, "time");
    }
    fn register_extra(&self, b: &mut BattleController, me: PartRef) {
        self.hears(b, me, "again");
    }
    fn touched(&self, b: &mut BattleController, me: PartRef, what: Touch) {
        let word = match what {
            Touch::Border => "border".into(),
            Touch::Enter(id) => format!("{}:{}+", me.index, b.instance_uid(id)),
            Touch::Exit(id) => format!("{}:{}-", me.index, b.instance_uid(id)),
            Touch::Stay(id) => format!("{}:{}=", me.index, b.instance_uid(id)),
        };
        self.hears(b, me, &word);
    }
}
/// A node that only tells its name.
#[derive(Debug)]
pub(super) struct Says(pub Log, pub &'static str);
impl ActionNode for Says {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        _: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        self.0.say(self.1.into());
        true
    }
}
pub(super) fn says(log: &Log, word: &'static str) -> ActionList {
    ActionList::new(vec![Box::new(Says(log.clone(), word))])
}
/// Every list of the projectile tells its name in capitals.
pub(super) fn tells(b: &mut BattleController, id: InstanceId, log: &Log) {
    for (event, word) in [
        (ProjectileEvent::HitObject, "HIT"),
        (ProjectileEvent::Reached, "REACHED"),
        (ProjectileEvent::Stop, "STOP"),
        (ProjectileEvent::Eliminate, "ELIMINATE"),
    ] {
        b.register_actions(id, event, &says(log, word), false, false);
    }
}

/// Spot with an ability that shoots, and the three whom he blocks, one tile apart from each other.
pub(super) fn field(shot: Arc<ProjectileData>) -> (BattleController, AbilityRef, [InstanceId; 3]) {
    let (mut b, id) = crowd();
    let pure = BasicAttack {
        kind: DamageType::Pure,
        ..basic()
    };
    let a = install(&mut b, id, spec(shooter(pure, shot)));
    let own = b.channel(id, Channel::Attack).unwrap();
    b.activate_ability(&own, false);
    let mut enemies: Vec<_> = b.blocked_by(id);
    enemies.sort_by_key(|&id| b.instance_uid(id));
    // Until the last one stands where it is blocked.
    run_for(&mut b, 10);
    for (i, &enemy) in enemies.iter().enumerate() {
        b.set_position(enemy, (3. + i as f32, 2.));
        b.update_current_tile(enemy, false);
    }
    (b, a, enemies.try_into().unwrap())
}
/// To a fixed place, or whatever else it is.
pub(super) fn fire_at(
    b: &mut BattleController,
    a: &AbilityRef,
    data: &Arc<ProjectileData>,
    target: Aim,
) -> InstanceId {
    let owner = b.ability(a).owner.lock(b).unwrap();
    let start = b.aim_at(owner, MountKind(2));
    b.launch(Launch {
        data,
        from: Origin::Ability(a.clone()),
        start,
        target,
    })
    .unwrap()
}
pub(super) fn enemies() -> Arc<crate::engine::OptionsData> {
    asks(2, (true, true))
}
pub(super) fn hit(radius: f32) -> Hit {
    Hit {
        options: enemies(),
        around: Around {
            range: None,
            own: vec![Shape::Circle {
                center: (0., 0.),
                radius,
            }],
        },
        on_reach: false,
        on_stop: false,
        own_purpose: true,
        ignores_scale: false,
        merges_motion: false,
        passes_border: false,
        takes_camouflaged: false,
        only_trace: false,
        except_trace: false,
        except_source: false,
        except_fliers: false,
        only_marks: false,
        ignores_leaving: false,
        checks_range: false,
    }
}
pub(super) fn hits(hit: Hit) -> Arc<dyn ProjectilePart> {
    Arc::new(Hits { hit, kind: Plain })
}
/// One that never ends by its hits.
pub(super) fn piercing(life: f32) -> class::Simple {
    class::Simple {
        hits: (LifeType::Infinity, 0),
        stops_at_max: false,
        forces_at_end: false,
        ..simple(life)
    }
}
pub(super) fn grants(key: &str) -> Arc<BuffData> {
    Arc::new(buff(key, &[]).into())
}
/// All that it has hit or tried to, by its UID, as its place in the table is free after it.
pub(super) fn impacts(b: &BattleController, own: u32) -> Vec<(u32, u8, u8)> {
    let rows = b.trace().unwrap().iter();
    let rows = rows.filter_map(|row| match row.event {
        Event::Impact {
            uid,
            target,
            force,
            result,
        } if uid == own => Some((target, force, result)),
        _ => None,
    });
    rows.collect()
}

#[test]
fn splash_except_flying_characters_checks_block_mode_at_the_hit() {
    let splash = Hit {
        options: asks(7, (true, true)),
        on_reach: true,
        except_fliers: true,
        ..hit(0.1)
    };
    let shot = Arc::new(made("test", piercing(5.), vec![hits(splash)]));
    let (mut b, a, [enemy, ..]) = field(shot.clone());
    let target = b.ability(&a).owner.lock(&b).unwrap();
    for (mode, count) in [(Some(crate::stage::map::MotionMode::Fly), 0), (None, 1)] {
        let id = fire(&mut b, &a, &shot, enemy);
        b.shot_mut(id).position = b.root_position(target);
        b.change_block_mode(target, mode);
        b.reach(id);
        assert_eq!(impacts(&b, b.instance_uid(id)).len(), count);
    }
}

#[test]
fn a_shots_damage_hits_are_the_bound_nodes_even_after_ability_replacement() {
    let shot = arrow("test", 1., 5.);
    let (mut b, a, [enemy, ..]) = field(shot.clone());
    let owner = b.ability(&a).owner.lock(&b).unwrap();
    let double = BasicAttack {
        extra: Some(DamageType::Pure),
        kind: DamageType::Pure,
        ..basic()
    };
    let a = install(&mut b, owner, spec(shooter(double, shot.clone())));
    b.overwrite_raw(owner, crate::entity::Attribute::Atk, Fp::from(100), true);
    let id = fire(&mut b, &a, &shot, enemy);
    b.change_damage_kind(&a, DamageType::Arts);
    let actions = b.shot(id).payload.actions[ProjectileEvent::HitObject as usize].clone();
    let hits: Vec<_> = actions.nodes().filter_map(|n| n.damage_hit()).collect();
    assert_eq!(hits.len(), 2); // Not the AlwaysNext between them.
    for hit in hits {
        b.hit_states.get_mut(hit).scale = Fp::from(1);
    }
    let hp = b.unit(enemy).hp;
    assert!(b.hit_with(id, enemy, false));
    assert_eq!(hp - b.unit(enemy).hp, Fp::from(200));
    assert_eq!(b.hit_state(&b.damage_node(&a).unwrap()).scale, Fp::from(2));
}

#[test]
fn an_arrival_a_late_one_and_one_in_the_end_come_in_their_own_order() {
    let log = Log::default();
    let run = |class: class::Simple, speed| {
        let shot = Arc::new(made("test", class, vec![moves(speed), Spy::quiet(&log)]));
        let (mut b, a, [enemy, ..]) = field(shot.clone());
        let id = fire(&mut b, &a, &shot, enemy);
        tells(&mut b, id, &log);
        run_for(&mut b, 20);
        assert!(!b.shots().iter().any(|own| own.lock(&b) == Some(id)));
        log.take()
    };
    assert_eq!(
        run(simple(5.), 10.),
        "born REACHED reached hit HIT STOP stopped"
    );
    // 100-p57-m F4048, uid 99: its time is over on the way, and its movement makes up for the arrival.
    let late = "born hit HIT STOP REACHED reached stopped";
    assert_eq!(run(simple(0.1), 0.1), late);
    // 110-p5x-reborn F1099: `_alwaysReachInTheEnd` arrives before that.
    let class = class::Simple {
        reaches_at_end: true,
        forces_at_end: false,
        ..simple(0.1)
    };
    assert_eq!(run(class, 0.1), "born REACHED reached STOP stopped");
}

#[test]
fn only_a_unit_is_traced_and_hit_by_force() {
    let shot = arrow("test", 10., 5.);
    let (b, a, [enemy, ..]) = field(shot.clone());
    let place = b.root_position(enemy);
    let own = ObjectPtr::new(&b, enemy);
    for (aim, traced, placed) in [
        (Aim::Unit(own), true, true),
        (Aim::Mount(own, MountKind::HIT), true, true),
        (Aim::Tile(b.grid(enemy)), false, true),
        (Aim::Fixed(place), false, false),
    ] {
        let mut b = b.clone();
        let id = fire_at(&mut b, &a, &shot, aim);
        let uid = b.instance_uid(id);
        let known = b.shot(id);
        assert_eq!(
            (known.trace.is_some(), known.trace_at.is_some()),
            (traced, placed),
            "{aim:?}"
        );
        run_for(&mut b, 20);
        assert_eq!(impacts(&b, uid).len(), usize::from(traced), "{aim:?}");
    }
}

/// `random_birth_delay`: one draw of randomTrivial, and until then it neither moves nor grows older.
#[test]
fn a_birth_can_wait_and_does_not_come_once_it_was_interrupted() {
    let log = Log::default();
    let mut data = made("test", simple(5.), vec![moves(1.), Spy::quiet(&log)]);
    data.base.delay = 2.;
    let shot = Arc::new(data);
    let (mut b, a, [enemy, ..]) = field(shot.clone());
    let delay = b.clone().random_trivial().range_float(0., 2.);
    let id = fire(&mut b, &a, &shot, enemy);
    let mut cut = b.clone();
    let start = b.shot(id).position;
    // The wait counts whole frames.
    let ticks = (delay * 30.).round() as u32;
    run_for(&mut b, ticks - 1);
    assert!(!b.borned(id));
    assert_eq!(log.take(), "");
    assert_eq!((b.shot(id).time, b.shot(id).position), (Fp::from(0), start));
    run_for(&mut b, 1);
    assert!(b.borned(id));
    assert_eq!(log.take(), "born");
    cut.stop_shot(id);
    run_for(&mut cut, 70);
    // It ends like any other (29E22F4 asks for no birth), and then the wait finds nobody.
    assert_eq!(log.take(), "hit reached stopped");
    // Without a delay nothing is drawn.
    let shot = arrow("other", 1., 5.);
    let mut fork = b.clone();
    fire(&mut b, &a, &shot, enemy);
    assert_eq!(
        b.random_trivial().range_float(0., 2.),
        fork.random_trivial().range_float(0., 2.)
    );
}

#[test]
fn records_and_the_most_hits_refuse_all_but_a_first_one() {
    let class = class::Simple {
        hits: (LifeType::Limited, 2),
        stops_at_max: false,
        forces_at_end: false,
        ..simple(50.)
    };
    let mut data = made("test", class, vec![]);
    data.base.keep = 0.1;
    let shot = Arc::new(data);
    let (mut b, a, [one, two, three]) = field(shot.clone());
    let id = fire(&mut b, &a, &shot, one);
    let hit = |b: &mut BattleController, target, force| b.hit_with(id, target, force);
    assert!(hit(&mut b, one, false) && !hit(&mut b, one, false));
    assert!(!hit(&mut b, one, true), "force does not forget");
    run_for(&mut b, 4);
    assert!(hit(&mut b, one, false), "the record has ended");
    assert!(!hit(&mut b, two, false), "these were the most");
    // The question itself has made a record (29EC924).
    assert!(!hit(&mut b, two, true));
    assert!(hit(&mut b, three, true));
    assert_eq!(b.shot(id).count, 3);
}

#[test]
fn a_hit_may_hit_again_and_stop_its_projectile_and_a_list_may_grow_while_it_runs() {
    #[derive(Debug)]
    struct Grows(Log);
    impl ActionNode for Grows {
        fn allowed_source(&self) -> SourceType {
            ALL
        }
        fn execute(
            &self,
            b: &mut BattleController,
            _: NodeRef<'_>,
            _: Option<&BoardRef>,
            _: SourceType,
            s: &mut Snapshot,
        ) -> bool {
            self.0.say("GROWS".into());
            // Once it is recycled nobody knows it any more.
            if let Some(id) = s.projectile {
                let more = says(&self.0, "MORE");
                b.register_actions(id, ProjectileEvent::HitObject, &more, true, false);
            }
            true
        }
    }
    let log = Log::default();
    let spy = Spy(log.clone(), |b, me, what| {
        let id = me.projectile;
        if what == "hit" && b.shot(id).count == 0 && b.shot(id).hits.len() == 1 {
            let next = b.enemies().map(|(id, _)| id).filter(|&own| b.alive(own));
            let next = next.max_by_key(|&own| b.instance_uid(own)).unwrap();
            assert!(b.hit_with(id, next, true));
            b.stop_shot(id);
        }
    });
    let shot = Arc::new(made("test", piercing(5.), vec![Arc::new(spy)]));
    let (mut b, a, [one, ..]) = field(shot.clone());
    let id = fire(&mut b, &a, &shot, one);
    let list = ActionList::new(vec![Box::new(Grows(log.clone()))]);
    b.register_actions(id, ProjectileEvent::HitObject, &list, false, false);
    log.take();
    assert!(b.hit_with(id, one, false));
    // The inner hit runs what its first node adds; the outer one goes on with that list after the stop.
    assert_eq!(log.take(), "hit hit GROWS MORE stopped GROWS MORE");
}

/// `_extraBuffsInTheEnd` with neither switch, with that of a hit and with that of the arrival, and the switches
/// that take back what it gave.
#[test]
fn closing_buffs_come_at_the_stop_at_a_late_hit_or_at_the_arrival() {
    let scene = |on_hit, on_reach, back| {
        let late = Hit {
            on_stop: true,
            ..hit(0.1)
        };
        let mut data = made("test", piercing(5.), vec![hits(late)]);
        let controller = &mut data.base.controller;
        controller.closing = vec![grants("closing")].into();
        (controller.closing_on_hit, controller.closing_on_reach) = (on_hit, on_reach);
        (controller.detach_closing, controller.detach_on_stop) = (back, back);
        let shot = Arc::new(data);
        let (mut b, a, targets) = field(shot.clone());
        let id = fire(&mut b, &a, &shot, targets[0]);
        b.register_buffs(id, &[grants("plain")], false);
        b.shot_mut(id).position = [0.; 3];
        (b, id, targets)
    };
    let has = |b: &BattleController, id| ["plain", "closing"].map(|key| keys(b, id).contains(&key));
    // Neither: whom it traces has it at the stop, also without a hit.
    let (mut b, id, [one, two, _]) = scene(false, false, false);
    b.hit_with(id, two, false);
    b.stop_shot(id);
    assert_eq!([has(&b, one), has(&b, two)], [[false, true], [true, false]]);
    // At a hit: only one after the stop, whoever it is.
    let (mut b, id, [one, two, three]) = scene(true, false, false);
    b.hit_with(id, two, false);
    let [x, y, z] = b.root_position(three);
    b.shot_mut(id).position = [x, y, z];
    b.stop_shot(id);
    assert_eq!(has(&b, one), [false, false]);
    assert_eq!(
        [has(&b, two), has(&b, three)],
        [[true, false], [true, true]]
    );
    // At the arrival: whom it traces, and no more at the stop.
    let (mut b, id, [one, _, _]) = scene(false, true, false);
    b.reach(id);
    assert_eq!(has(&b, one), [false, true]);
    // What is taken back at the stop is not given after it.
    let (mut b, id, [one, two, _]) = scene(false, true, true);
    b.reach(id);
    b.hit_with(id, two, false);
    assert!(has(&b, one)[1] && has(&b, two)[0]);
    b.stop_shot(id);
    run_for(&mut b, 1);
    assert_eq!(
        [has(&b, one), has(&b, two)],
        [[false, false], [false, false]]
    );
}

#[test]
fn an_eliminated_projectile_ends_with_its_own_list_alone() {
    let log = Log::default();
    let shot = Arc::new(made("test", simple(5.), vec![moves(1.), Spy::quiet(&log)]));
    let (mut b, a, [enemy, ..]) = field(shot.clone());
    let id = fire(&mut b, &a, &shot, enemy);
    tells(&mut b, id, &log);
    log.take();
    let uid = b.instance_uid(id);
    assert!(b.eliminate(id));
    assert_eq!(log.take(), "ELIMINATE stopped");
    assert!(impacts(&b, uid).is_empty());
    // Without a main effect nobody can (29E5F7C), unless the prefab says so itself.
    for (own, can) in [(None, false), (Some(true), true)] {
        let mut data = made("other", simple(5.), vec![moves(1.)]);
        (data.base.main, data.base.eliminatable) = (None, own);
        let id = fire(&mut b, &a, &Arc::new(data), enemy);
        assert_eq!((b.eliminate(id), b.shot(id).stopped), (can, can));
    }
}

/// ScaleableHitBehaviour 2EBB688 with 29EA680: each target has its own scale of the one of the prefab, 2.
#[test]
fn a_hit_is_scaled_for_each_target_and_an_extra_list_is_registered_again() {
    let log = Log::default();
    let scaled = Hits {
        hit: Hit {
            on_reach: true,
            ..hit(1.2)
        },
        kind: Scaled {
            extra: None,
            valid_key: None,
            trace: Some("own".into()),
            others: Some("others".into()),
            number: None,
        },
    };
    let adds = Adds {
        event: ProjectileEvent::HitObject,
        actions: says(&log, "EXTRA"),
        additive: true,
        caches: false,
        again: true,
    };
    let parts: Vec<Arc<dyn ProjectilePart>> = vec![moves(20.), Arc::new(scaled), Arc::new(adds)];
    let shot = Arc::new(made("test", piercing(5.), parts));
    let (mut b, a, [one, two, three]) = field(shot.clone());
    let owner = b.ability_owner(&a);
    let attack = BasicAttack {
        kind: DamageType::Pure,
        element: Some(crate::entity::Element::Dark),
        ratio: 0.25,
        ..basic()
    };
    let a = install(&mut b, owner, spec(shooter(attack, shot.clone())));
    let ep = |b: &BattleController| {
        [one, two].map(|id| b.unit(id).ep.left(crate::entity::Element::Dark))
    };
    let before = ep(&b);
    b.overwrite_raw(owner, crate::entity::Attribute::Atk, Fp::from(100), true);
    for (key, scale) in [("own", 3.), ("others", 5.)] {
        b.assign_ability_board(&a, key, BlackboardValue::Number(scale));
    }
    let hp = [one, two, three].map(|id| b.unit(id).hp);
    fire(&mut b, &a, &shot, one);
    run_for(&mut b, 10);
    let lost = [0, 1, 2].map(|i| hp[i] - b.unit([one, two, three][i]).hp);
    assert_eq!(lost, [600, 1000, 0].map(Fp::from));
    assert_eq!(ep(&b), before.map(|value| value - Fp::from(25)));
    assert_eq!(log.take(), "EXTRA EXTRA");
    // For one hit alone: the ability gets its own scale back, and without `overwrite` once more on top of it.
    for (overwrite, own, left) in [(true, 3, 2), (false, 6, 4)] {
        let mut b = b.clone();
        let shot = arrow("arrow", 20., 5.);
        b.scale_shot(&a, Fp::from(2), OVER);
        let id = fire(&mut b, &a, &shot, three);
        let how = Scaling {
            overwrite,
            once: true,
            ..OVER
        };
        b.scale_damage(id, Fp::from(3), how);
        let node = b.damage_node(&a).unwrap();
        assert_eq!(b.hit_state(&node).scale, Fp::from(left));
        run_for(&mut b, 10);
        assert_eq!(hp[2] - b.unit(three).hp, Fp::from(100 * own));
    }
}

fn detaching_shot() -> Arc<ProjectileData> {
    let mut data = made("test", piercing(5.), vec![]);
    data.base.fix_left = true;
    data.base.controller.detach_on_leave = true;
    data.base.controller.detach_on_stop = true;
    Arc::new(data)
}

#[test]
fn a_target_leaving_during_projectile_stop_invalidates_the_enumerator() {
    let leave = super::buff_group_tests::looks("leave", BuffEvent::BuffDisable, |b, own| {
        let id = b.buff_projectile(own).unwrap().lock(b).unwrap();
        b.hit_target_left(id, own.target);
    });
    let shot = detaching_shot();
    let (mut b, a, [one, ..]) = field(shot.clone());
    let id = fire(&mut b, &a, &shot, one);
    let uid = b.instance_uid(id);
    b.register_buffs(id, &[leave.data], false);
    assert!(b.hit_with(id, one, false));
    b.stop_shot(id);
    b.assert_enumeration_error("ActionController.OnProjectileStop", uid);
}

/// 29EC500 frees a slot that 29EB8D0 later enumerates on stop.
#[test]
fn projectile_recipient_slots_survive_a_target_leaving() {
    let shot = detaching_shot();
    let (mut b, a, [one, two, three]) = field(shot.clone());
    let id = fire(&mut b, &a, &shot, one);
    b.register_buffs(id, &[grants("plain")], false);
    assert!(b.hit_with(id, one, false));
    assert!(b.hit_with(id, two, false));
    b.hit_target_left(id, one);
    assert!(b.hit_with(id, three, false));
    let at = b.trace().unwrap().len();
    b.stop_shot(id);
    let off = b.trace().unwrap()[at..]
        .iter()
        .filter_map(|r| match r.event {
            Event::BuffOff { uid, .. } => Some(uid),
            _ => None,
        });
    assert_eq!(
        off.collect::<Vec<_>>(),
        [three, two].map(|i| b.instance_uid(i))
    );
}

/// `_fixDealHitTargetLeft` 29E7668.
#[test]
fn whoever_leaves_loses_the_record_or_only_the_buffs_of_a_hit_that_failed() {
    for fixes in [true, false] {
        let mut data = made("test", piercing(5.), vec![]);
        data.base.fix_left = fixes;
        data.base.controller.detach_on_leave = true;
        let shot = Arc::new(data);
        let (mut b, a, [one, ..]) = field(shot.clone());
        let id = fire(&mut b, &a, &shot, one);
        b.register_buffs(id, &[grants("plain")], false);
        assert!(b.hit_with(id, one, false));
        b.hit_target_left(id, one);
        run_for(&mut b, 1);
        assert_eq!(keys(&b, one).contains(&"plain"), !fixes);
        assert_eq!(b.hit_with(id, one, false), fixes);
    }
}

/// 2A9AB60: the box of 3 by 1 lies along the flight, and the search takes its bounds in the world.
#[test]
fn a_selector_below_the_body_searches_as_the_flight_turns_it() {
    let shipped = crate::stage::prefab::shipped::Shipped::open();
    let shot = shipped.projectile("projectile_trap_bonore").unwrap();
    let (mut b, a, _) = field(shot.clone());
    let mut found = |(dx, dy): (f32, f32)| {
        let [x, y, _] = b.root_position(b.ability_owner(&a));
        let id = b
            .launch(Launch {
                data: &shot,
                from: Origin::Ability(a.clone()),
                start: Aim::Directed([x, y, 0.], (dx, dy)),
                target: Aim::Directed([x + 4. * dx, y + 4. * dy, 0.], (dx, dy)),
            })
            .unwrap();
        b.enter_contacts();
        run_for(&mut b, 1);
        let range = crate::parts::projectile::selector::range_of(&b, id, 1);
        let range = b.grid_range(&range).clone();
        let shapes = b.searched(&range);
        let reaches = |at: (f32, f32)| shapes.iter().any(|s| s.touches(at, 0.));
        [(1.2, 0.), (0., 1.2)].map(reaches)
    };
    assert_eq!(found((1., 0.)), found((0., 1.)).map(|on| !on));
}

#[test]
fn a_turning_search_reads_mount_up_not_the_units_walking_direction() {
    use crate::stage::prefab::shipped::Shipped;
    let shipped = Shipped::open();
    let mut found = Vec::new();
    for (unit, key, kind, offset) in [
        ("enemy_1520_empgrd", "projectile_enemy_empgrd", 0, (1., 2.)),
        ("enemy_1517_xi", "projectile_enemy_xi_s", 2, (1., 1.)),
    ] {
        let shot = shipped.projectile(key).unwrap();
        let (mut b, a, _) = field(shot.clone());
        let owner = b.ability_owner(&a);
        let u = b.unit_mut(owner);
        u.clips = Shipped::clips(unit);
        u.playback = None;
        u.mount_sample = None;
        u.face_to = (-2., 1.);
        let clip = if kind == 0 { "Idle" } else { "Skill_01" };
        b.play_at_speed(owner, clip, 1.).unwrap();
        b.tick_animation(owner, 0.);
        let id = b
            .launch(Launch {
                data: &shot,
                from: Origin::Ability(a),
                start: b.aim_at(owner, MountKind(kind)),
                target: Aim::Fixed([4., 4., 0.]),
            })
            .unwrap();
        for _ in 0..60 {
            b.common_tick_shot(id, crate::engine::FIXED_DELTA_TIME_FP);
            if b.shot(id).reached {
                break;
            }
        }
        let range = crate::parts::projectile::selector::range_of(&b, id, 1);
        let shapes = b.searched(b.grid_range(&range));
        assert!(shapes.iter().any(|s| s.touches((0., 0.), 0.25)));
        found.push(shapes.iter().any(|s| s.touches(offset, 0.25)));
    }
    assert_eq!(found, [false, false]);
}

/// 2BFEA1C: up the camera leaves its x axis in the plane, to the right it tilts that by its own angle.
#[test]
fn a_box_that_turns_with_the_camera_is_searched_by_its_bounds() {
    let shipped = crate::stage::prefab::shipped::Shipped::open();
    let shot = shipped.projectile("projectile_enemy_xi_s").unwrap();
    let (mut b, a, [one, ..]) = field(shot.clone());
    b.unit_mut(one).body.as_mut().unwrap().radius = 0.1;
    let mut launched = |way: (f32, f32)| {
        let id = b
            .launch(Launch {
                data: &shot,
                from: Origin::Ability(a.clone()),
                start: Aim::Directed([4., 4., 0.], way),
                target: Aim::Directed([4., 4., 0.], way),
            })
            .unwrap();
        let range = crate::parts::projectile::selector::range_of(&b, id, 1);
        let range = b.grid_range(&range).clone();
        let sizes: Vec<_> = b
            .searched(&range)
            .iter()
            .map(|shape| match *shape {
                Shape::Box { size, .. } => size,
                Shape::Circle { .. } => unreachable!(),
            })
            .collect();
        // The hit of the same box.
        let long = Shape::Box {
            center: (0., 0.),
            size: (5., 1.),
        };
        let [x, y, _] = b.shot(id).position;
        let hits = [(0., 2.1), (0., 2.4)].map(|(dx, dy)| {
            b.set_position(one, (x + dx, y + dy));
            b.shot_touches(id, &long, one)
        });
        (sizes, hits)
    };
    let near = |own: Vec<(f32, f32)>, sizes: [(f32, f32); 2]| {
        let mut pairs = own.iter().zip(sizes);
        own.len() == 2 && pairs.all(|(a, b)| (a.0 - b.0).abs() + (a.1 - b.1).abs() < 1e-5)
    };
    let (up, across) = launched((0., 1.));
    assert!(near(up, [(1., 5.), (5., 1.)]));
    assert_eq!(across, [false, false]);
    let tilted = 0.75f32.sqrt();
    let (right, across) = launched((1., 0.));
    assert!(near(right, [(5., tilted), (1., 5. * tilted)]));
    assert_eq!(across, [true, false]);
}

/// 2BFEB20: x is the direction across the forward axis of the camera, and both leave the plane in a flight that rises.
#[test]
fn a_flight_that_rises_leaves_the_axes_of_its_body_slanted() {
    let key = "projectile_portlexi";
    let mut own = crate::stage::prefab::shipped::Shipped::open();
    crate::stage::prefab::shipped::silence(&mut own, key);
    let record: serde_json::Value = serde_json::from_str(own.record(key)).unwrap();
    let kind = crate::stage::AssetKind::Projectile;
    let body = serde_json::json!([0, record[1][0]]);
    own.set(kind, key, ("SimpleProjectile", "_bodyTransform"), body);
    let beside = serde_json::json!(["3f000000", "00000000"]);
    own.set(kind, key, ("CircleCollider2D", "m_Offset"), beside);
    let traces = serde_json::json!(1);
    own.set(kind, key, ("AdvancedMovement", "_moveType"), traces);
    let shot = own.projectile(key).unwrap();
    let (mut b, a, _) = field(shot.clone());
    let id = b
        .launch(Launch {
            data: &shot,
            from: Origin::Ability(a),
            start: Aim::Fixed([2., 2., 0.]),
            target: Aim::Fixed([5., 2., 4.]),
        })
        .unwrap();
    run_for(&mut b, 2);
    let shot = b.shot(id);
    let near = |a: (f32, f32), b| crate::math::within(a, b, 1e-3);
    assert!(near(shot.facing, (0., -1.)), "{:?}", shot.facing);
    assert!((shot.tilt - 0.6).abs() < 1e-3, "{}", shot.tilt);
    assert!(near(shot.across, (0.7206, -0.5547)), "{:?}", shot.across);
}

#[test]
fn a_loaded_circle_touches_the_border_at_its_offset_not_its_query_center() {
    let shipped = crate::stage::prefab::shipped::Shipped::open();
    let shot = shipped.projectile("projectile_chr_rdoc_s2_logic").unwrap();
    let (mut b, a, _) = field(shot.clone());
    let top = b.game().unwrap().stage().map.height as f32 - 0.5;
    let id = b
        .launch(Launch {
            data: &shot,
            from: Origin::Ability(a),
            start: Aim::Fixed([2., top - 0.1, 0.]),
            target: Aim::Fixed([2., top + 2., 0.]),
        })
        .unwrap();
    let range = b.grid_range(&b.shot(id).ranges[0].1);
    assert_eq!(
        range.projected(0).next(),
        Some(Shape::Circle {
            center: (0., 0.),
            radius: 0.2,
        })
    );
    b.enter_contacts();
    assert!(!b.shot(id).stopped);
    b.shot_mut(id).position[1] = top + 0.1;
    b.enter_contacts();
    assert!(b.shot(id).stopped);
}

#[test]
fn a_collider_hits_whom_it_enters_and_ends_at_the_border() {
    let scene = |passes| {
        let contact = Hit {
            passes_border: passes,
            ..hit(0.2)
        };
        let shot = Arc::new(made("test", piercing(5.), vec![moves(5.), hits(contact)]));
        let (mut b, a, targets) = field(shot.clone());
        let end = 30.;
        let id = fire_at(&mut b, &a, &shot, Aim::Fixed([end, 2., 0.]));
        let mut far = 0.;
        let (own, uid) = (ObjectPtr::new(&b, id), b.instance_uid(id));
        for _ in 0..140 {
            b.on_tick(|_, _| {});
            if own.lock(&b).is_some() {
                far = b.shot(id).position[0];
            }
        }
        let width = b.game().unwrap().stage().map.width as f32;
        let uids = targets.map(|id| b.instance_uid(id));
        let found: Vec<_> = impacts(&b, uid).into_iter().map(|(uid, ..)| uid).collect();
        assert!(found.starts_with(&uids), "{found:?} {uids:?}");
        let rows = b.trace().unwrap().iter().filter_map(|r| match &r.event {
            Event::Touch {
                uid: own,
                class,
                index: 1,
                target,
            } if *own == uid && class == "TestPart" => Some(Some(*target)),
            Event::ProjStop { uid: own, .. } if *own == uid => Some(None),
            _ => None,
        });
        let rows: Vec<_> = rows.collect();
        assert!(rows.starts_with(&uids.map(Some)), "{rows:?} {uids:?}");
        // The border is a contact with nobody (29EE8F8), right before the stop.
        assert_eq!(rows.ends_with(&[Some(0), None]), !passes, "{rows:?}");
        (far, width)
    };
    let (far, width) = scene(false);
    // The frame around the map begins with its last tile.
    assert!(far < width && far > width - 1.5, "{far} {width}");
    let (far, width) = scene(true);
    assert!(far > width + 1.);
}

#[test]
fn a_shot_gets_one_exit_with_zero_uid_when_the_target_is_recycled() {
    use super::lifecycle::Reason;
    use crate::engine::Phase;

    let shot = Arc::new(made("test", piercing(5.), vec![hits(hit(0.2))]));
    let (mut b, a, [one, ..]) = field(shot.clone());
    let id = fire_at(&mut b, &a, &shot, Aim::Fixed([9., 2., 0.]));
    b.shot_mut(id).position = b.root_position(one);
    let (uid, target) = (b.instance_uid(id), b.instance_uid(one));
    run_for(&mut b, 1);
    assert!(b.was_hit(id, one));
    b.finish_me(one, Reason::HpZero);
    super::side_tests::advance_until(&mut b, |b| b.instance_uid(one) == 0);
    run_for(&mut b, 1);
    let rows = b.trace().unwrap();
    let recycled = rows
        .iter()
        .find(|r| matches!(r.event, Event::Recycle { uid } if uid == target))
        .unwrap();
    let exits: Vec<_> = rows
        .iter()
        .filter_map(|r| match r.event {
            Event::Untouch {
                uid: own, target, ..
            } if own == uid => Some((r.frame, r.phase, target)),
            _ => None,
        })
        .collect();
    assert_eq!(
        exits,
        [(recycled.frame, Some(Phase::CoroutineSimulateTick), 0)]
    );
    // 49FD058 → 2A36DDC, then 49FD074: the listeners of OnRecycle run before the colliders go off.
    let place = |found: &dyn Fn(&Event) -> bool| rows.iter().position(|r| found(&r.event));
    let ledger = place(&|e| matches!(e, Event::Ledger { .. })).expect("the scheduler listens");
    let exit = place(&|e| matches!(e, Event::Untouch { target: 0, .. })).unwrap();
    assert!(ledger < exit, "ledger {ledger}, exit {exit}");
}

/// TrigOrQueueFixedPtrEvent: the UID of the target, then that of the part, then the weight, the heavier first.
#[test]
fn contacts_come_by_the_target_then_the_part_then_the_weight() {
    let log = Log::default();
    let shot = Arc::new(made(
        "test",
        piercing(5.),
        vec![Spy::quiet(&log), Spy::quiet(&log)],
    ));
    let (mut b, a, [one, two, _]) = field(shot.clone());
    let projectile = fire(&mut b, &a, &shot, one);
    log.take();
    let [first, second] = [0, 1].map(|index| PartRef { projectile, index });
    b.queue_touch(second, Touch::Enter(two), two, 1000);
    b.queue_touch(second, Touch::Enter(one), one, 1000);
    b.queue_touch(first, Touch::Enter(one), one, 1000);
    b.queue_touch(first, Touch::Exit(one), one, 2000);
    // One that ends in between still hears the rest.
    b.stop_shot(projectile);
    assert_eq!(log.take(), "stopped stopped");
    run_for(&mut b, 1);
    let [one, two] = [one, two].map(|id| b.instance_uid(id));
    assert_eq!(log.take(), format!("0:{one}- 0:{one}+ 1:{one}+ 1:{two}+"));
}

/// `range_scale` and `projectile_range` make a `_rangeToLoad` larger, `_ignoreRangeScale` only the latter.
#[test]
fn the_board_makes_a_loaded_range_larger() {
    let circle = || {
        let fields = json!({ "_scaleble": true, "_extendable": false });
        let own = Colliders {
            validators: Default::default(),
            shapes: vec![Shape::Circle {
                center: (0., 0.),
                radius: 0.6,
            }],
            offset: (0., 0.),
            plain: true,
        };
        let read = find(RANGES, "CircleRange").unwrap();
        RangeData {
            path: 0.into(),
            class: part(&fields, |f| read(f, own)),
            frames: None,
            turns: false,
            reads_board: false,
            solid: None,
        }
    };
    for (ignores_scale, found) in [(false, 2), (true, 1)] {
        let loads = Hit {
            around: Around {
                range: Some(circle()),
                own: vec![],
            },
            on_reach: true,
            ignores_scale,
            ..hit(0.)
        };
        let shot = Arc::new(made("test", piercing(5.), vec![moves(20.), hits(loads)]));
        let (mut b, a, [one, ..]) = field(shot.clone());
        b.assign_ability_board(&a, "range_scale", BlackboardValue::Number(2.));
        let id = fire(&mut b, &a, &shot, one);
        let (uid, board) = (b.instance_uid(id), b.shot(id).payload.board.clone());
        run_for(&mut b, 10);
        assert_eq!(impacts(&b, uid).len(), found);
        // Entity.OnProjectileSelectTargets writes how many, whether or not somebody listens.
        let count = b.board(Some(&board)).int("projectile_targets_count");
        assert_eq!(count, Some(found as i32));
    }
}

#[test]
fn a_selection_of_nobody_is_no_event() {
    let at_end = Hit {
        on_reach: true,
        ..hit(0.1)
    };
    let shot = Arc::new(made("test", piercing(5.), vec![moves(20.), hits(at_end)]));
    let (mut b, a, [one, ..]) = field(shot.clone());
    let owner = b.ability_owner(&a);
    super::event_tests::heard(
        &mut b,
        owner,
        &[(BuffEvent::ProjectileSelectTargets, 7)],
        &[],
        &[],
    );
    let [x, y, z] = b.root_position(one);
    for (at, heard) in [([x, y + 5., z], 0), ([x, y, z], 1)] {
        let paid = costs(&mut b, |b| {
            let id = fire_at(b, &a, &shot, Aim::Fixed(at));
            b.shot_mut(id).position = at;
            b.reach(id);
            b.stop_shot(id);
        });
        assert_eq!(paid.iter().filter(|&&by| by == 7).count(), heard);
    }
}

/// A link of `duration` once it has hit, for as many hits as there are.
pub(super) fn link(duration: f32, keeps_hitting: bool) -> Link {
    Link {
        life: Life {
            kind: LifeType::Infinity,
            time: 0.,
            from_board: false,
        },
        duration,
        times: -1,
        silenced: false,
        keeps_hitting,
        spares_invincible: false,
    }
}
/// It is at its target at once, and hits it as it comes there.
pub(super) fn attached() -> Arc<dyn ProjectilePart> {
    let kind = AttachTo {
        keeps: false,
        mount: Some(MountKind::HIT),
        flat_mount: false,
        checks: true,
        delay: None,
        once: false,
        delay_to_start: 0.,
        at_once: true,
        ends_with_target: false,
        ends_when_gone: false,
        follows: false,
        looks_from_source: false,
    };
    let flight = flight();
    Arc::new(Movement { flight, kind })
}

/// 56-b battle 2, `projectile_enemy_dmech_charge` uid 301: it arrives at F172, is there every frame until F773
/// and hits every 31 frames, 20 times.
#[test]
fn a_lasso_holds_its_target_for_its_duration() {
    let class = Lasso {
        base: link(20., true),
        keeps_after_switch: false,
    };
    let mut data = made("test", class, vec![attached()]);
    data.base.keep = 1.;
    let shot = Arc::new(data);
    let (mut b, a, [one, ..]) = field(shot.clone());
    let id = fire(&mut b, &a, &shot, one);
    let (own, uid) = (ObjectPtr::new(&b, id), b.instance_uid(id));
    // It is there in its first step, and hits as it arrives.
    run_for(&mut b, 1);
    assert_eq!(impacts(&b, uid).len(), 1);
    let start = b.fixed_frame_cnt();
    let mut hits = vec![start];
    let mut known = 1;
    while own.lock(&b).is_some() {
        b.on_tick(|_, _| {});
        let frame = b.fixed_frame_cnt() - start;
        assert!(frame <= 601, "it does not end");
        let all = impacts(&b, uid);
        // It tries in every frame but the last.
        assert_eq!(all.len() - known, usize::from(frame < 601), "{frame}");
        known = all.len();
        if all.iter().filter(|row| row.2 == 1).count() > hits.len() {
            hits.push(b.fixed_frame_cnt());
        }
    }
    assert_eq!(b.fixed_frame_cnt() - start, 601);
    assert_eq!(hits.len(), 20);
    assert!(hits.windows(2).all(|pair| pair[1] - pair[0] == 31));
}

pub(super) fn listed(found: &[InstanceId]) -> Search {
    Search {
        class: Arc::new(Listed(found.to_vec())),
        my_tile: None,
        range: None,
        children: Vec::new(),
    }
}
/// A selector of these, whoever they are.
#[derive(Debug)]
pub(super) struct Listed(pub Vec<InstanceId>);
impl SelectorClass for Listed {
    fn read_board(&self, _: &crate::engine::Blackboard) -> Given {
        Given {
            most: 99,
            options: None,
            ratios: (None, None),
        }
    }
    fn find_targets(
        &self,
        _: &mut BattleController,
        _: &SelectorRef,
        _: Vec2,
    ) -> Option<Vec<InstanceId>> {
        Some(self.0.clone())
    }
    fn find_projectiles(&self, b: &BattleController, _: &Selector) -> Vec<ObjectPtr> {
        b.shots()
    }
}
pub(super) fn selects(found: &[InstanceId]) -> Selects {
    Selects {
        search: Some(listed(found)),
        resets_range: false,
        ignores_scale: true,
        interval: 1.,
        interval_key: "interval".into(),
        waits_first: false,
        first: -1.,
        on_reach: true,
        on_stop: false,
        except_trace: false,
        except_source: false,
        passing: false,
        tolerant: false,
        times: -1,
        times_key: "".into(),
        stops_when_used: false,
    }
}

/// 2E9F0C4, 3018424: the scale of a jump replaces the last one, not the original EP ratio.
#[test]
fn each_chain_jump_scales_element_damage_from_the_original_ratio() {
    use crate::entity::{Attribute, Element};
    use crate::parts::projectile::selector::Chain;
    let (mut b, id) = crowd();
    let targets: [InstanceId; 3] = b.blocked_by(id).try_into().unwrap();
    let chain = Selected {
        own: selects(&targets),
        kind: Chain {
            factor: 0.85,
            prefix: false,
        },
    };
    let shot = Arc::new(made("chain", piercing(5.), vec![Arc::new(chain)]));
    let attack = BasicAttack {
        kind: DamageType::Pure,
        element: Some(Element::Dark),
        ratio: 0.3,
        ..basic()
    };
    let a = install(&mut b, id, spec(shooter(attack, shot.clone())));
    let atk = Fp::from(20);
    b.overwrite_raw(id, Attribute::Atk, atk, true);
    let read = |b: &BattleController, target| {
        let u = b.unit(target);
        (u.hp, u.ep.left(Element::Dark))
    };
    let old = fire(&mut b, &a, &arrow("old", 1., 5.), targets[0]);
    let (ratio, rate) = (Fp::from_float(0.3), Fp::from_float(0.85));
    for _ in 0..2 {
        let start = targets.map(|target| read(&b, target));
        let projectile = fire(&mut b, &a, &shot, targets[0]);
        b.reach(projectile);
        for (i, factor) in [Fp::from(1), rate, rate * rate].into_iter().enumerate() {
            let (hp, ep) = read(&b, targets[i]);
            assert_eq!(start[i].0 - hp, atk * (Fp::from(2) * factor));
            assert_eq!(start[i].1 - ep, atk * (ratio * factor), "jump {i}");
        }
    }
    let (_, ep) = read(&b, targets[0]);
    assert!(b.hit_with(old, targets[0], false));
    assert_eq!(ep - read(&b, targets[0]).1, atk * ratio);
}

#[test]
fn a_bounce_goes_from_one_to_the_next_with_a_scale_of_its_own() {
    let log = Log::default();
    let shot = |key: &str, targets: &[InstanceId]| {
        let flight = Flight {
            reaches_at_end: false,
            ..flight()
        };
        let moves = Movement {
            flight,
            kind: Bounced {
                follow: false,
                base: advanced(20.),
                later_speed: 10.,
                delay: 0.,
            },
        };
        let kind = Bounce {
            key: "times".into(),
            interval: 0.,
            repeats: false,
            rate: 0.5,
            from_board: false,
            fading: Some(Fading {
                once: false,
                key: Some("now".into()),
                overwrite: true,
            }),
            only_last: false,
            again: None,
            hits_last: false,
            from_last: false,
            check: None,
            by_count: false,
            marks: true,
            only_alive: false,
        };
        let own = selects(targets);
        let life = Life {
            kind: LifeType::Limited,
            time: 5.,
            from_board: false,
        };
        let parts: Vec<Arc<dyn ProjectilePart>> = vec![
            Arc::new(moves),
            Arc::new(Selected { own, kind }),
            Spy::quiet(&log),
        ];
        Arc::new(made(key, class::Bounce(life), parts))
    };
    let (mut b, a, all) = field(arrow("none", 1., 1.));
    let owner = b.ability_owner(&a);
    b.overwrite_raw(owner, crate::entity::Attribute::Atk, Fp::from(100), true);
    b.assign_ability_board(&a, "times", BlackboardValue::Number(3.));
    let hp = all.map(|id| b.unit(id).hp);
    let id = fire(&mut b, &a, &shot("three", &all), all[1]);
    let (uid, board) = (b.instance_uid(id), b.shot(id).payload.board.clone());
    let flag = |b: &BattleController| b.board(Some(&board)).int("first_bounce_flag");
    assert_eq!(flag(&b), Some(0));
    run_for(&mut b, 40);
    assert_eq!(flag(&b), Some(1));
    // From the second to the first, which the selector names before the third.
    let uids = [all[1], all[0], all[2]].map(|id| (b.instance_uid(id), 0, 1));
    assert_eq!(impacts(&b, uid), uids);
    let lost = [0, 1, 2].map(|i| hp[i] - b.unit(all[i]).hp);
    assert_eq!(lost, [50, 100, 25].map(Fp::from));
    // It has arrived three times, and stops only once.
    let told = log.take();
    assert_eq!(told.matches("reached").count(), 3);
    assert_eq!(told.matches("stopped").count(), 1);
    // It stops within the last arrival.
    assert!(told.ends_with("hit stopped reached"), "{told}");
    // Alone it finds nobody else and ends.
    let id = fire(&mut b, &a, &shot("alone", &all[..1]), all[0]);
    let (own, uid) = (ObjectPtr::new(&b, id), b.instance_uid(id));
    run_for(&mut b, 10);
    assert_eq!(impacts(&b, uid).len(), 1);
    assert!(own.lock(&b).is_none());
}

#[test]
fn a_child_shares_the_lists_and_a_scattered_one_has_its_own_hit() {
    let child = arrow("child", 20., 5.);
    let mother = |targets: &[InstanceId]| {
        let own = selects(targets);
        let kind = Scattered(child.clone());
        let parts: Vec<Arc<dyn ProjectilePart>> =
            vec![moves(20.), Arc::new(Selected { own, kind })];
        Arc::new(made("test", simple(5.), parts))
    };
    let (mut b, a, all) = field(arrow("none", 1., 1.));
    let owner = b.ability_owner(&a);
    b.overwrite_raw(owner, crate::entity::Attribute::Atk, Fp::from(100), true);
    for (key, value) in [("atk_scale_2", 0.5), ("max_target", 2.)] {
        b.assign_ability_board(&a, key, BlackboardValue::Number(value));
    }
    let hp = all.map(|id| b.unit(id).hp);
    let id = fire(&mut b, &a, &mother(&all), all[0]);
    // 29E5980: the very nodes of its parent.
    let twin = b
        .launch(Launch {
            data: &child,
            from: Origin::Projectile(id),
            start: Aim::None,
            target: Aim::None,
        })
        .unwrap();
    for event in ProjectileEvent::ALL {
        let [own, other] = [id, twin].map(|id| b.shot(id).payload.actions[event as usize].clone());
        assert_eq!(own.len(), other.len());
        assert!((0..own.len()).all(|i| Arc::ptr_eq(&own.shared(i), &other.shared(i))));
    }
    assert_eq!(b.shot(twin).position, b.shot(id).position);
    // Its attack is of the launch, not of the hit; that of the scattered one also, with `atk_scale_2`.
    b.overwrite_raw(owner, crate::entity::Attribute::Atk, Fp::from(1), true);
    run_for(&mut b, 20);
    let lost = [0, 1, 2].map(|i| hp[i] - b.unit(all[i]).hp);
    assert_eq!(lost, [200, 50, 0].map(Fp::from));
}

/// The pool keeps what nothing resets: whether it misses is as before if its source is given.
#[test]
fn the_next_of_a_key_starts_anew_but_for_the_miss() {
    let shot = arrow("test", 1., 5.);
    let (mut b, a, [one, ..]) = field(shot.clone());
    let owner = b.ability_owner(&a);
    b.ability_mut(&a).missed = true;
    let id = fire(&mut b, &a, &shot, one);
    assert!(b.shot(id).missed);
    run_for(&mut b, 3);
    b.add_move_scale(id, Fp::from(3));
    b.stop_shot(id);
    b.ability_mut(&a).missed = false;
    let given = |b: &mut BattleController| {
        let start = b.aim_at(owner, MountKind(2));
        let target = b.aim_at(one, MountKind::HIT);
        b.launch(Launch {
            data: &shot,
            from: Origin::Unit(one, a.clone()),
            start,
            target,
        })
        .unwrap()
    };
    let again = given(&mut b);
    let own = b.shot(again);
    assert!(own.missed && !own.stopped && !own.reached);
    assert_eq!(
        (own.time, own.scales.len(), own.hits.len()),
        (Fp::from(0), 0, 0)
    );
    assert_eq!(own.source, ObjectPtr::new(&b, one));
    let own = fire(&mut b, &a, &shot, one);
    assert!(!b.shot(own).missed);
    // A child has the source of its parent.
    let child = b
        .launch(Launch {
            data: &shot,
            from: Origin::Projectile(again),
            start: Aim::None,
            target: Aim::None,
        })
        .unwrap();
    assert_eq!(b.shot(child).source, ObjectPtr::new(&b, one));
}

/// A class, a movement and a part that only a prefab would have to name.
#[test]
fn a_new_class_needs_no_change_of_the_engine() {
    #[derive(Debug)]
    struct Twice(class::Simple);
    impl ProjectileClass for Twice {
        fn base(&self) -> Option<&dyn ProjectileClass> {
            Some(&self.0)
        }
        fn hit(&self, b: &mut BattleController, me: InstanceId, target: InstanceId) {
            self.0.hit(b, me, target);
            b.common_shot_hit(me, target);
        }
    }
    let log = Log::default();
    let shot = Arc::new(made(
        "test",
        Twice(simple(5.)),
        vec![moves(20.), Spy::quiet(&log)],
    ));
    let (mut b, a, [one, ..]) = field(shot.clone());
    fire(&mut b, &a, &shot, one);
    run_for(&mut b, 10);
    assert_eq!(log.take(), "born reached hit hit stopped");
}

/// AuraHitBehaviour: whoever is within is hit at once, is asked again every ten ticks while it is refused, and
/// can be hit anew once it has left.
#[test]
fn an_aura_of_a_projectile_takes_refused_ones_later_and_forgets_those_who_leave() {
    #[derive(Debug)]
    struct Hurt;
    impl ValidatorClass for Hurt {
        fn validates(&self, b: &BattleController, id: InstanceId) -> bool {
            b.unit(id).hp < b.unit(id).max_hp()
        }
    }
    #[derive(Debug)]
    struct Both;
    impl ValidatorClass for Both {
        fn combine(&self) -> Option<bool> {
            Some(true)
        }
    }
    // The validator asks for allies, and nobody listens (2E99F7C).
    let hurt = Validator {
        class: Arc::new(Hurt),
        options: asks(1, (true, true)),
        children: Vec::new(),
    };
    let within = AuraHit {
        options: enemies(),
        check: Some(Validator {
            class: Arc::new(Both),
            options: enemies(),
            children: vec![(false, hurt)],
        }),
        around: hit(0.2).around,
        enable_on_reach: None,
        harmless: false,
        ticks: 10,
    };
    let shot = Arc::new(made("test", piercing(60.), vec![Arc::new(within)]));
    let (mut b, a, [one, two, three]) = field(shot.clone());
    for id in [one, two, three] {
        let most = b.unit(id).max_hp();
        b.unit_mut(id).hp = most;
    }
    let id = fire(&mut b, &a, &shot, one);
    let uid = b.instance_uid(id);
    b.shot_mut(id).position = b.root_position(one);
    run_for(&mut b, 5);
    assert!(impacts(&b, uid).is_empty());
    b.unit_mut(one).hp = b.unit(one).max_hp() - Fp::from(1);
    // It stands still and nobody asks before the tenth tick.
    run_for(&mut b, 4);
    assert!(impacts(&b, uid).is_empty());
    run_for(&mut b, 10);
    assert_eq!(impacts(&b, uid).len(), 1);
    assert_eq!(b.shot(id).hits.len(), 1);
    b.shot_mut(id).position = [0.; 3];
    run_for(&mut b, 2);
    assert!(b.shot(id).hits.is_empty(), "it has left");
    b.shot_mut(id).position = b.root_position(one);
    run_for(&mut b, 2);
    assert_eq!(impacts(&b, uid).len(), 2);
}

/// 2A9B254: the first check at ten does nothing while the target is awake.
#[test]
fn a_multiple_hit_without_a_body_wakes_a_sleeping_target_every_ten_ticks() {
    let part = Hits {
        hit: Hit {
            options: asks(1, (true, true)),
            ..hit(0.2)
        },
        kind: Multi {
            once_reached: false,
            wake: None,
        },
    };
    let mut data = made("test", piercing(60.), vec![Arc::new(part)]);
    data.has_body = false;
    data.base.repeat = true;
    let shot = Arc::new(data);
    let (mut b, a, _) = field(shot.clone());
    let owner = b.ability(&a).owner.lock(&b).unwrap();
    let id = fire(&mut b, &a, &shot, owner);
    b.shot_mut(id).position = b.root_position(owner);
    let uid = b.instance_uid(id);
    run_for(&mut b, 15);
    assert_eq!(impacts(&b, uid).len(), 15);
    run_for(&mut b, 4);
    assert_eq!(impacts(&b, uid).len(), 15);
    run_for(&mut b, 1);
    assert_eq!(impacts(&b, uid).len(), 16);
}

#[test]
fn a_mutable_shot_box_rebuilds_contacts_without_reentering_survivors() {
    let part = Arc::new(Hits {
        hit: hit(0.1),
        kind: Plain,
    });
    let mut data = made("box", piercing(60.), vec![part.clone(), part]);
    data.tree = crate::stage::prefab::shipped::Shipped::open()
        .projectile("projectile_chr_bobb_s2")
        .unwrap()
        .tree
        .clone();
    let node = data
        .tree
        .nodes
        .iter()
        .position(|n| !n.colliders.is_empty())
        .unwrap();
    data.shape_nodes.fill(node);
    let data = Arc::new(data);
    let (mut b, a, [one, ..]) = field(data.clone());
    let id = fire(&mut b, &a, &data, one);
    b.shot_mut(id).position = b.root_position(one);
    let me = PartRef {
        projectile: id,
        index: 0,
    };
    let uid = b.instance_uid(id);
    let mut step = |enabled, width| {
        b.set_shot_box(me, (0., 0.), (width, 0.4), enabled);
        let at = b.trace().unwrap().len();
        b.enter_contacts();
        b.trace().unwrap()[at..]
            .iter()
            .filter_map(|row| match row.event {
                Event::Touch {
                    uid: from, index, ..
                } if from == uid => Some((index, true)),
                Event::Untouch {
                    uid: from, index, ..
                } if from == uid => Some((index, false)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert!(step(false, 0.4).is_empty());
    let enter = [(0, true), (1, true)];
    assert_eq!(step(true, 0.4), enter);
    assert_eq!(step(true, 2.), enter);
    assert_eq!(step(true, 0.4), [(0, false), (1, false)]);
    assert!(step(true, 0.4).is_empty());
}

#[test]
fn laser_box_stretches_at_reach_and_narrows_with_its_width() {
    let mut shipped = crate::stage::prefab::shipped::Shipped::open();
    let key = "projectile_enemy_lrwzrd_right";
    let wide = shipped.projectile(key).unwrap();
    shipped.set(
        crate::stage::AssetKind::Projectile,
        key,
        ("LaserHitBehaviour", "_laserWidth"),
        json!(format!("{:08x}", 0.1_f32.to_bits())),
    );
    let mut narrow = shipped.projectile(key).unwrap();
    Arc::make_mut(&mut narrow).tree = wide.tree.clone();
    shipped.set(
        crate::stage::AssetKind::Projectile,
        key,
        ("LaserHitBehaviour", "_updateBoxColliderInterval"),
        json!(format!("{:08x}", 0.3_f32.to_bits())),
    );
    let why = shipped.projectile(key).unwrap_err();
    assert!(
        why.to_string().contains("_updateBoxColliderInterval"),
        "{why}"
    );
    for (data, hit) in [(wide, true), (narrow, false)] {
        let (mut b, a, [one, ..]) = field(data.clone());
        let [x, y, _] = b.root_position(b.ability_owner(&a));
        b.set_position(one, (x + 2., y + 0.35));
        let id = b
            .launch(Launch {
                data: &data,
                from: Origin::Ability(a),
                start: Aim::Directed([x, y, -0.], (1., 0.)),
                target: Aim::Directed([x + 4., y, -0.], (1., 0.)),
            })
            .unwrap();
        let uid = b.instance_uid(id);
        let target_uid = b.instance_uid(one);
        let has_touch = |b: &BattleController, at: usize| {
            b.trace().unwrap()[at..].iter().any(|row| {
                matches!(
                    row.event,
                    Event::Touch {
                        uid: from,
                        target: who,
                        ..
                    } if from == uid && who == target_uid
                )
            })
        };
        let at = b.trace().unwrap().len();
        b.enter_contacts();
        assert!(!has_touch(&b, at));
        let at = b.trace().unwrap().len();
        b.common_tick_shot(id, crate::engine::FIXED_DELTA_TIME_FP);
        assert!(b.shot(id).reached);
        b.enter_contacts();
        assert_eq!(has_touch(&b, at), hit);
    }
}

/// MultiHitBehaviour hits those who stay in every physics step, once it has arrived if it says so.
#[test]
fn a_multiple_hit_goes_on_as_long_as_somebody_is_within() {
    let scene = |once_reached| {
        let kind = Multi {
            once_reached,
            wake: None,
        };
        let part = Hits {
            hit: hit(0.2),
            kind,
        };
        let mut data = made("test", piercing(60.), vec![Arc::new(part)]);
        data.base.repeat = true;
        let shot = Arc::new(data);
        let (mut b, a, [one, ..]) = field(shot.clone());
        let id = fire(&mut b, &a, &shot, one);
        b.shot_mut(id).position = b.root_position(one);
        let uid = b.instance_uid(id);
        run_for(&mut b, 5);
        let before = impacts(&b, uid).len();
        b.reach(id);
        run_for(&mut b, 5);
        (before, impacts(&b, uid).len() - before)
    };
    assert_eq!(scene(false), (5, 5));
    assert_eq!(scene(true), (0, 5));
}

/// 2EBE74C: a choice of nobody counts too, and 0.1 seconds are three frames only for one that is tolerant.
#[test]
fn a_periodic_selection_ends_after_its_number_of_choices() {
    for (tolerant, waits, ticks) in [(true, false, 7), (false, false, 9), (true, true, 9)] {
        let own = Selects {
            on_reach: false,
            passing: true,
            interval: 0.1,
            times: 3,
            stops_when_used: true,
            waits_first: waits,
            tolerant,
            ..selects(&[])
        };
        let kind = crate::parts::projectile::selector::Plain;
        let shot = Arc::new(made(
            "test",
            piercing(60.),
            vec![Arc::new(Selected { own, kind })],
        ));
        let (mut b, a, [one, ..]) = field(shot.clone());
        let id = fire(&mut b, &a, &shot, one);
        let own = ObjectPtr::new(&b, id);
        let mut passed = 0;
        while own.lock(&b).is_some() {
            run_for(&mut b, 1);
            passed += 1;
        }
        assert_eq!(passed, ticks, "{tolerant} {waits}");
    }
}

#[test]
fn a_tile_is_where_the_projectile_is_and_whoever_was_the_target_stays_it() {
    #[derive(Debug)]
    struct Where(Log);
    impl ActionNode for Where {
        fn allowed_source(&self) -> SourceType {
            ALL
        }
        fn execute(
            &self,
            b: &mut BattleController,
            _: NodeRef<'_>,
            _: Option<&BoardRef>,
            _: SourceType,
            s: &mut Snapshot,
        ) -> bool {
            let tile = s.tile.unwrap();
            let (target, main) = (s.target, s.main_target);
            let [target, main] = [target, main].map(|own| own.map_or(0, |id| b.instance_uid(id)));
            self.0
                .say(format!("{},{} {target} {main}", tile.row, tile.col));
            true
        }
    }
    let log = Log::default();
    let own = Selects {
        search: None,
        ..selects(&[])
    };
    let kind = Tiles(true);
    let parts: Vec<Arc<dyn ProjectilePart>> = vec![moves(20.), Arc::new(Selected { own, kind })];
    let shot = Arc::new(made("test", piercing(5.), parts));
    let (mut b, a, [one, two, _]) = field(shot.clone());
    let id = fire_at(&mut b, &a, &shot, Aim::Fixed([4.25, 1.75, 0.]));
    let list = ActionList::new(vec![Box::new(Where(log.clone()))]);
    b.register_actions(id, ProjectileEvent::HitTile, &list, false, false);
    run_for(&mut b, 20);
    assert_eq!(log.take(), "2,4 0 0");
    // Within the event of another, only the main target is that of the projectile (29ED344).
    let id = fire(&mut b, &a, &shot, one);
    b.register_actions(id, ProjectileEvent::HitTile, &list, false, false);
    let outer = Some(ObjectPtr::new(&b, two));
    let tile = crate::stage::GridPosition { row: 1, col: 5 };
    b.within(
        |top| (top.target, top.main_target) = (outer, Some(two)),
        |b| b.run_shot_actions_on(id, ProjectileEvent::HitTile, tile),
    );
    let [one, two] = [one, two].map(|id| b.instance_uid(id));
    assert_eq!(log.take(), format!("1,5 {two} {one}"));
}

/// AdvancedMovement (2ED036C, 2ED12F0, 2ED2110) on a straight way of two tiles.
#[test]
fn a_movement_waits_flies_its_distance_and_comes_back() {
    let run = |kind: Advanced, heading| {
        let flight = Flight {
            heading,
            ..flight()
        };
        let parts: Vec<Arc<dyn ProjectilePart>> = vec![Arc::new(Movement { flight, kind })];
        let shot = Arc::new(made("test", piercing(2.), parts));
        let (mut b, a, _) = field(shot.clone());
        let owner = b.ability_owner(&a);
        let [x, y, z] = b.mount_point(owner, MountKind(2));
        let id = fire_at(&mut b, &a, &shot, Aim::Fixed([x + 2., y, z]));
        let own = ObjectPtr::new(&b, id);
        let mut way = Vec::new();
        while own.lock(&b).is_some() && way.len() < 200 {
            run_for(&mut b, 1);
            if own.lock(&b).is_some() {
                way.push(b.shot(id).position[0] - x);
            }
        }
        way
    };
    let far = |way: &[f32], at: usize, expected: f32| {
        assert!((way[at] - expected).abs() < 0.01, "{at} {expected} {way:?}");
    };
    let start = Heading::StartToTarget;
    // 0.1 seconds before the first step, and 6 tiles in a second.
    let waits = Advanced {
        delay_to_start: 0.1,
        ..advanced(6.)
    };
    let way = run(waits, start);
    let moved = way.iter().position(|&x| x > 0.01).unwrap();
    // It asks before it counts, and a remainder of the third step is none.
    assert_eq!(moved, 3, "{way:?}");
    far(&way, moved, 0.2);
    // The distance is flown in the whole life of 2 seconds, whatever its speed.
    let line = Advanced {
        way: MoveType::Distance,
        distance: 1.,
        ..advanced(6.)
    };
    let way = run(line, start);
    far(&way, 29, 0.5);
    // By its direction it never arrives and ends with its time; 3 tiles in a second more, up to 9.
    let direction = Advanced {
        way: MoveType::Direction,
        dynamic: Some((3., 9.)),
        ..advanced(3.)
    };
    let way = run(direction, start);
    assert_eq!(way.len(), 60);
    far(&way, 29, 3. + 1.55);
    // Half a second at the end, and then home at a quarter of its speed.
    let back = Advanced {
        comes_back: true,
        delay_after: 0.5,
        ..advanced(6.)
    };
    let way = run(back, start);
    let most = way.iter().copied().fold(0., f32::max);
    assert!((most - 2.).abs() < 0.11, "{way:?}");
    let turn = way.iter().rposition(|&x| x == most).unwrap();
    far(&way, turn + 10, most - 0.5);
}
