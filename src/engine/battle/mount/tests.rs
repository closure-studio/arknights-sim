use super::*;
use crate::engine::ability::Channel;
use crate::engine::battle::ability_tests::{SPOT, load};
use crate::engine::battle::side_tests::{advance_until, find, start};
use crate::entity::{AbilityRef, Marker, SpineMix};
use crate::math::round4;
use std::sync::Arc;

const MUZZLE: MountKind = MountKind(2);

fn dmage() -> (BattleController, InstanceId) {
    let mut run = load("main_04-08", &[(SPOT, 1, (2, 9), 3)]);
    run.initial = run.cap;
    let mut fragment = run.stage.waves[0].fragments.remove(1);
    fragment.actions = vec![fragment.actions.remove(2)];
    fragment.actions[0].pre_delay = 2.;
    run.stage.waves[0].fragments = vec![fragment];
    let mut b = start(run);
    let mage = |b: &BattleController| find(b, "enemy_1022_dmage");
    advance_until(&mut b, |b| mage(b).is_some());
    let id = mage(&b).unwrap();
    (b, id)
}

fn mix(b: &mut BattleController, id: InstanceId, default: f32, pair: Option<(&str, &str, f32)>) {
    let pairs = pair
        .into_iter()
        .map(|(from, to, time)| (from.into(), [(to.into(), time)].into()))
        .collect();
    let mix = Arc::new(SpineMix { default, pairs });
    Arc::make_mut(&mut b.unit_mut(id).clips).3 = [Some(mix.clone()), Some(mix), None];
}

#[test]
fn lasso_mixes_the_first_launch_but_not_the_next_loop() {
    let (b, id) = dmage();
    let dt = b.delta_play_time();
    let launch = |mut b: BattleController| {
        let shot = |b: &BattleController| {
            b.projectile_ids()
                .into_iter()
                .find(|&p| b.shot_source(p) == Some(id))
        };
        let fire = |b: &mut BattleController, a: &AbilityRef| {
            let target = b.operators().next().unwrap().0;
            let before = b.projectile_ids().len();
            b.cast_on_target(a, Some(target), &Default::default());
            let shots = b.projectile_ids();
            assert_eq!(shots.len(), before + 1);
            b.shot(shots[before]).position
        };
        for _ in 0..300 {
            let muzzle = b.mount_point(id, MUZZLE).map(round4);
            b.on_tick(|_, _| {});
            if let Some(p) = shot(&b) {
                assert_eq!(b.shot(p).data.key.as_ref(), "projectile_dmage");
                let play = b.unit(id).playback.as_ref().unwrap();
                assert_eq!(&*play.face.name, "Skill_Loop");
                let first = b.shot(p).position;
                assert_eq!(first, muzzle);
                // Reuse the same shooter at the next loop marker without waiting for the link to end.
                let lasso = play.by.clone().unwrap();
                let duration = play.face.duration;
                b.tick_animation(id, duration);
                let second = fire(&mut b, &lasso);
                let basic = b.channel(id, Channel::Combat).unwrap();
                b.play_at_speed(id, "Attack", 1.).unwrap();
                let markers = &b.unit(id).playback.as_ref().unwrap().face.markers;
                let &(at, _) = markers.iter().find(|(_, m)| *m == Marker::Attack).unwrap();
                b.tick_animation(id, at + dt);
                return (first, second, fire(&mut b, &basic));
            }
        }
        panic!("no launch: {:?}", b.game().unwrap().checked_result());
    };
    let mut plain = b.clone();
    mix(&mut plain, id, 0., None);
    let (first, later, attack) = launch(plain);
    let mut mixed = b.clone();
    let duration = if let Some(table) = &b.unit(id).clips.3[0] {
        assert!(table.default > dt && table.pairs.is_empty());
        table.default
    } else {
        // With a pre-export manifest, keep the same tracks and vary just the duration.
        assert_eq!(launch(b.clone()), (first, later, attack));
        mix(&mut mixed, id, dt * 4., None);
        dt * 4.
    };
    let (blended, next, basic) = launch(mixed);
    assert_eq!((next, basic), (later, attack));
    assert_ne!(blended, first);
    let mut zero = b;
    mix(
        &mut zero,
        id,
        duration,
        Some(("Skill_Begin", "Skill_Loop", 0.)),
    );
    assert_eq!(launch(zero), (first, later, attack));
}

#[test]
fn a_recycled_shooter_leaves_its_mix_only_in_the_fork() {
    use crate::engine::scheduler::{MAIN, Options};
    let (mut b, id) = dmage();
    let dt = b.delta_play_time();
    let route = b.cursor(b.common_move_cursor(id)).route.clone();
    let key = "enemy_1022_dmage";
    mix(&mut b, id, dt * 4., None);
    b.play_at_speed(id, "Skill_Begin", 1.).unwrap();
    b.tick_animation(id, dt);
    b.play_at_speed(id, "Skill_Loop", 1.).unwrap();
    let before = b.mount_point(id, MUZZLE);
    let fork = b.clone();
    let old = ObjectPtr::new(&b, id);
    b.suicide(id, false, true);
    advance_until(&mut b, |b| old.lock(b).is_none());
    let next = b
        .spawn_enemy(MAIN, key, Some(route), true, Options::default())
        .unwrap();
    mix(&mut b, next, dt * 4., None);
    b.play_at_speed(next, "Skill_Loop", 1.).unwrap();
    let unit = b.unit(next);
    let p = unit.playback.as_ref().unwrap();
    let offset = p.clip.mounts[&MUZZLE]
        .point(0., unit.pose(), false)
        .unwrap();
    assert_eq!(b.mount_point(next, MUZZLE), b.mount(next, offset));
    assert_eq!(fork.mount_point(id, MUZZLE), before);
}

#[test]
fn a_marker_replacing_an_unapplied_track_sees_the_previous_pose() {
    use crate::engine::{Listener, UnitEvent};
    let (mut b, id) = dmage();
    let dt = b.delta_play_time();
    mix(&mut b, id, dt * 4., None);
    b.play_at_speed(id, "Skill_Begin", 1.).unwrap();
    b.tick_animation(id, dt);
    let before = b.mount_point(id, MUZZLE);
    let replace: Listener = Arc::new(move |b, _| {
        b.play_at_speed(id, "Attack", 1.).unwrap();
        assert_eq!(b.mount_point(id, MUZZLE), before);
    });
    b.unit_mut(id)
        .events
        .listen(UnitEvent::Attack, false, &replace);
    b.play_at_speed(id, "Skill_Loop", 1.).unwrap();
    b.tick_animation(id, dt);
    let play = b.unit(id).playback.as_ref().unwrap();
    assert_eq!(&*play.face.name, "Attack");
    assert_eq!(play.elapsed, 0.);
    let offset = play.clip.mounts[&MUZZLE]
        .point(dt, b.unit(id).pose(), false)
        .unwrap();
    b.play_at_speed(id, "Skill_End", 1.).unwrap();
    assert_eq!(b.mount_point(id, MUZZLE), b.mount(id, offset));
}

#[test]
fn a_turn_uses_the_shown_skeleton_without_carrying_over_the_front_mix() {
    let (mut b, id) = crate::engine::battle::ability_component_tests::owner();
    let dt = b.delta_play_time();
    b.face_to(id, (1., 0.), true, false);
    mix(&mut b, id, dt * 8., None);
    Arc::make_mut(&mut b.unit_mut(id).clips).3[1] = None;
    b.play_at_speed(id, "Idle", 1.).unwrap();
    b.tick_animation(id, dt);
    b.play_at_speed(id, "Attack", 1.).unwrap();
    b.tick_animation(id, dt);
    let mut turned = b.clone();
    turned.face_to(id, (0., 1.), true, false);
    let unit = turned.unit(id);
    assert!(unit.pose().back);
    let p = unit.playback.as_ref().unwrap();
    let offset = p.clip.mounts[&MUZZLE]
        .point(p.elapsed, unit.pose(), false)
        .unwrap();
    assert_eq!(turned.mount_point(id, MUZZLE), turned.mount(id, offset));
    assert!(b.unit(id).playback.as_ref().unwrap().mix(0).is_some());
}

#[test]
fn a_mix_uses_the_last_applied_timeline_and_expires_at_its_duration() {
    let (mut b, id) = dmage();
    let dt = b.delta_play_time();
    mix(&mut b, id, 0., Some(("Skill_Begin", "Skill_Loop", dt * 4.)));
    let alias = b.unit(id).clips.0["Skill_Loop"].clone();
    Arc::make_mut(&mut b.unit_mut(id).clips)
        .0
        .insert("alias".into(), alias);
    b.play_at_speed(id, "Skill_Begin", 1.).unwrap();
    b.tick_animation(id, dt);
    let old = b.mount_point(id, MUZZLE);
    let mut applied = b.clone();
    b.play_at_speed(id, "Idle", 1.).unwrap();
    b.play_at_speed(id, "alias", 2.).unwrap();
    assert_eq!(b.mount_point(id, MUZZLE), old);
    applied.play_at_speed(id, "Idle", 1.).unwrap();
    applied.tick_animation(id, dt);
    applied.play_at_speed(id, "alias", 2.).unwrap();
    assert_ne!(applied.mount_point(id, MUZZLE), old);
    b.tick_animation(id, dt);
    let clips = &b.unit(id).clips.0;
    let source = &clips["Skill_Begin"].mounts[&MUZZLE];
    let target = &clips["Skill_Loop"].mounts[&MUZZLE];
    let a = source.faces[0].as_ref().unwrap().at(dt * 3.);
    let z = target.faces[0].as_ref().unwrap().at(dt * 2.);
    let half = [0, 1, 2].map(|i| a[i] + (z[i] - a[i]) * 0.5);
    let expected = target.graphic.point(half, b.unit(id).pose());
    assert_eq!(b.mount_point(id, MUZZLE), b.mount(id, expected));
    let mut fork = b.clone();
    fork.unit_mut(id).playback = None;
    fork.play_at_speed(id, "alias", 2.).unwrap();
    fork.tick_animation(id, dt);
    assert_ne!(fork.mount_point(id, MUZZLE), b.mount_point(id, MUZZLE));
    b.tick_animation(id, dt);
    applied.tick_animation(id, 2. * dt);
    assert_eq!(b.mount_point(id, MUZZLE), applied.mount_point(id, MUZZLE));
}
