use super::super::ability_tests::{SLIME, input, load};
use super::super::side_tests::{DATA, advance_until, find, start};
use super::super::skill_tests::{only, run_to};
use crate::engine::{Blackboard, PlayerSide, RangeOptions};
use crate::stage::Run;

fn pushed_contacts(pusher: &str, level: i32, skill: i32, frame: u32, exit: bool) -> Vec<u32> {
    use crate::engine::Attribute;
    use crate::stage::Operation;
    use crate::trace::Event;
    let mut setup = if exit {
        input(&[
            (pusher, 60, (3, 5), 1),
            ("char_393_toledo", 400, (2, 7), 1),
            ("char_4079_haini", 700, (4, 7), 1),
        ])
    } else {
        input(&[
            (pusher, 60, (3, 4), 1),
            ("char_213_mostma", 90, (2, 7), 1),
            ("char_373_lionhd", 120, (4, 7), 1),
        ])
    };
    for (m, level) in setup
        .squad
        .iter_mut()
        .zip([level, if exit { 80 } else { 90 }, 80])
    {
        (m.phase, m.level, m.skill, m.skill_level) = (2, level, 0, 7);
    }
    setup.squad[0].skill = skill;
    for op in setup.operations.clone() {
        let first = f32::from_bits(op.stamp);
        setup.operations.extend((1..=frame / 30).map(|s| Operation {
            stamp: (first + s as f32).to_bits(),
            op: 2,
            ..op
        }));
    }
    setup.operations.sort_by_key(|op| op.stamp);
    let mut run = Run::load(&DATA.0, "main_01-07", &DATA.1, &setup).unwrap();
    run.initial = run.cap;
    let mut b = start(run);
    for _ in 0..=frame {
        b.on_tick(|_, _| {});
        if !exit {
            let ids: Vec<_> = b
                .enemies()
                .map(|(id, _)| id)
                .filter(|&id| b.alive(id))
                .collect();
            for id in ids {
                b.unit_mut(id).hp = b.unit(id).get(Attribute::MaxHp);
            }
        }
    }
    b.trace()
        .unwrap()
        .iter()
        .filter(|row| row.frame == frame)
        .filter_map(|row| match row.event {
            Event::Touch {
                uid, target: 46, ..
            }
            | Event::Untouch {
                uid, target: 46, ..
            } if !exit => Some(uid),
            Event::Untouch {
                uid, target: 176, ..
            } if exit => Some(uid),
            _ => None,
        })
        .collect()
}

#[test]
fn a_static_non_trigger_aura_wakes_a_sleeping_trap_only_when_it_moves() {
    use crate::trace::Event;
    let mut b = start(load("act26side_04", &[]));
    run_to(&mut b, 300);
    let rock = find(&b, "enemy_1343_ltrock").unwrap();
    let owner = b.instance_uid(rock);
    let host = b.enemy(rock).host_uid;
    let trap = b
        .units()
        .find(|&(id, _)| b.instance_uid(id) == host)
        .unwrap()
        .0;
    let first = |mut b: crate::engine::BattleController, target| {
        run_to(&mut b, 302);
        b.trace().unwrap().iter().find_map(|r| match r.event {
            Event::Touch {
                uid, target: hit, ..
            } if uid == owner && hit == target => Some(r.frame),
            _ => None,
        })
    };
    assert_eq!(first(b.clone(), owner), Some(301));
    let mut awake = b.clone();
    awake.wake_sleeping_root(trap);
    assert_eq!(first(awake, host), Some(301));
    assert_eq!(first(b, host), Some(302));
}

#[test]
fn a_box_root_is_found_touched_and_reactivated_as_a_box() {
    use super::super::projectile_rule_tests::{hit, hits, impacts, piercing};
    use super::super::projectile_tests::{fire, made};
    use std::sync::Arc;
    let mut run = load("act18d3_09", &[("char_208_melan", 300, (4, 9), 3)]);
    run.initial = run.cap;
    let mut b = start(run);
    run_to(&mut b, 301);
    let boss = find(&b, "enemy_1521_dslily").unwrap();
    assert_eq!(b.unit(boss).body_radius(), 0.);
    let owner = only(&b);
    let selector = b.mode_selector(owner).unwrap();
    assert!(b.find_targets(&selector).unwrap().contains(&boss));

    let attack = b.unit(owner).modes[0].attack.clone().unwrap();
    let hit = hit(0.1);
    let circle = hit.around.own[0];
    let data = Arc::new(made("test", piercing(2.), vec![hits(hit)]));
    let shot = fire(&mut b, &attack, &data, boss);
    // The box is centred a tile above the root and covers the upper, not the lower corner.
    b.shot_mut(shot).position = [8., 2., 0.];
    assert!(!b.shot_touches(shot, &circle, boss));
    b.shot_mut(shot).position = [8., 6., 0.];
    assert!(b.shot_touches(shot, &circle, boss));
    let uid = b.instance_uid(shot);
    run_to(&mut b, 302);
    assert!(impacts(&b, uid).iter().any(|r| r.0 == b.instance_uid(boss)));
    let root = b.places.root(boss).unwrap();
    b.rejoin_auras(boss);
    assert_ne!(b.places.root(boss).unwrap(), root);
}

#[test]
fn a_new_aura_keeps_its_activation_bounds_until_motion_escapes_them() {
    use crate::trace::Event;
    let mut b = start(load("main_17-11", &[]));
    let key = "enemy_10205_mufly";
    advance_until(&mut b, |b| find(b, key).is_some());
    let owner = find(&b, key).unwrap();
    let (left, right) = {
        let mut targets = b
            .enemies()
            .filter(|(_, e)| e.prefab_key() == "enemy_10208_mucow")
            .map(|(id, _)| id);
        (targets.next().unwrap(), targets.next().unwrap())
    };
    b.set_position(owner, (5., 1.));
    b.set_position(left, (4.48, 1.));
    b.set_position(right, (5.58, 1.));
    b.enter_contacts();
    assert!(b.switch_ability_mode(owner, 1, false, false, false));
    // Only the left root is in the initial fat bounds; after a refit only the right is.
    let order = |dx: f32| {
        let mut b = b.clone();
        b.set_position(owner, (5. + dx, 1.));
        b.enter_contacts();
        let from = b.trace().unwrap().len();
        for id in [left, right] {
            b.set_position(id, (5., 1.));
        }
        b.enter_contacts();
        b.trace().unwrap()[from..]
            .iter()
            .filter_map(|row| match row.event {
                Event::Touch { uid, target, .. } if uid == b.instance_uid(owner) => Some(target),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let (l, r) = (b.instance_uid(left), b.instance_uid(right));
    assert_eq!(order(0.12), [r, l]);
    assert_eq!(order(0.06), [l, r]);
}

#[test]
fn a_push_can_end_two_aura_contacts_in_the_same_step() {
    assert_eq!(
        pushed_contacts("char_277_sqrrel", 70, 0, 3624, true),
        [22, 35]
    );
}

#[test]
fn a_push_changes_existing_sensor_contacts_newest_first() {
    assert_eq!(
        [
            pushed_contacts("char_277_sqrrel", 70, 0, 1932, false),
            pushed_contacts("char_277_sqrrel", 70, 1, 1885, false),
            pushed_contacts("char_241_panda", 80, 0, 1978, false),
        ],
        [[18, 15], [18, 15], [15, 18]]
    );
}

#[test]
fn a_fresh_enemy_borrows_a_place_for_its_capsule_but_a_recycled_one_does_not() {
    let mut b = start(load("main_00-01", &[]));
    let first = *b.places.stack.free.last().unwrap();
    advance_until(&mut b, |b| find(b, SLIME).is_some());
    let id = find(&b, SLIME).unwrap();
    let before = b.places.root(id).unwrap();
    assert_eq!(before.index, first.index);
    b.rejoin_auras(id);
    let after = b.places.root(id).unwrap();
    assert_eq!(before.index, after.index);
    assert_ne!(before, after);
    let mut other = b.clone();
    other.recycle_unit(id);
    assert_eq!(other.places.stack.free.last(), Some(&after));
    assert_eq!(b.places.root(id), Some(after));
    let capsule = *b.places.stack.free.last().unwrap();
    advance_until(&mut b, |b| b.enemies().count() == 2);
    let second = b.enemies().find(|&(i, _)| i != id).unwrap().0;
    assert_ne!(b.places.root(second).unwrap().index, capsule.index);
    assert_eq!(b.places.stack.free.last().unwrap().index, capsule.index);
    advance_until(&mut other, |b| find(b, SLIME).is_some());
    let reused = other.places.root(find(&other, SLIME).unwrap()).unwrap();
    assert_eq!(reused.index, first.index);
    assert_ne!(reused, after);
}

#[test]
fn a_push_leaves_a_static_child_in_place_and_recycling_keeps_its_offset() {
    use super::super::{Reason, push_tests::FORCES};
    use crate::engine::{BattleController, InstanceId, scheduler::MAIN};
    const KEY: &str = "enemy_1209_sfden";
    let aura = |b: &BattleController, id: InstanceId| {
        b.unit(id)
            .attached
            .iter()
            .find_map(|a| b.ability(a).collider.clone())
    };
    let mut b = start(load("act15side_08", &[]));
    advance_until(&mut b, |b| find(b, KEY).is_some());
    let id = find(&b, KEY).unwrap();
    advance_until(&mut b, |b| aura(b, id).is_some());
    let range = aura(&b, id).unwrap();
    let object = b.unit(id).object;
    b.set_position(id, (2., 6.));
    assert!(b.range_holds(&range, (2., 6.)));
    let mut other = b.clone();
    b.knock_back(id, (1., 0.), FORCES[4], true);
    for _ in 0..20 {
        b.simulate_physics(b.delta_play_time());
    }
    let at = b.enemy(id).map_position();
    assert!(at.0 > 4.5, "{at:?}");
    assert!(b.range_holds(&range, (2., 6.)));
    assert!(!b.range_holds(&range, at));
    other.set_position(id, at);
    assert!(other.range_holds(&range, at));

    b.finish_me(id, Reason::Other);
    advance_until(&mut b, |b| b.instance_uid(id) == 0);
    let route = b.stage().routes.level[3].clone();
    let next = b
        .spawn_enemy(MAIN, KEY, route, false, Default::default())
        .unwrap();
    assert_eq!(b.unit(next).object, object);
    advance_until(&mut b, |b| aura(b, next).is_some());
    let range = aura(&b, next).unwrap();
    b.set_position(next, (at.0 + 1., 6.));
    assert!(b.range_holds(&range, (3., 6.)));
    assert!(!b.range_holds(&range, b.enemy(next).map_position()));
}

#[test]
fn unbalance_enables_only_the_solid_circle_on_the_root_body() {
    let tree = crate::stage::prefab::colliders::enemy_tree("enemy_1236_bouncy");
    let mut b = start(load("main_00-01", &[]));
    advance_until(&mut b, |b| find(b, SLIME).is_some());
    let id = find(&b, SLIME).unwrap();
    b.places.recycle(id);
    b.places.allocate(id, &tree, &[], None, true);
    let root = b.places.root(id).unwrap();
    assert_eq!(b.places.part(id, 0), [root]);
    b.register_physics(id);
    assert_eq!(b.places.part(id, 0).len(), 2);
    b.reset_physics(id);
    assert_eq!(b.places.part(id, 0), [root]);
}

#[test]
fn a_module_has_its_own_boxes_in_each_mode() {
    let mut setup = input(&[("char_213_mostma", 1, (3, 2), 1)]);
    let m = &mut setup.squad[0];
    (m.phase, m.level, m.skill, m.skill_level) = (2, 90, 2, 7);
    m.module = Some(crate::stage::Module {
        id: "uniequip_002_mostma".into(),
        level: 3,
    });
    let mut run = Run::load(&DATA.0, "main_00-01", &DATA.1, &setup).unwrap();
    let tree = &run.squad[0].combat.modules[0];
    let &[path] = tree.boxes.as_slice() else {
        panic!()
    };
    let expected = [0, 1].map(|mode| {
        let t = run.squad[0]
            .talents
            .iter()
            .find(|t| t.mode == Some(mode) && tree.paths.contains_key(&t.path.id))
            .unwrap();
        let key = t.data.range.id.clone().unwrap();
        let boxes = run.ranges[&*key].boxes.clone();
        (key, boxes)
    });
    assert_ne!(expected[0].1, expected[1].1);
    run.initial = run.cap;
    let mut b = start(run);
    run_to(&mut b, 1);
    let id = only(&b);
    for mode in [0, 1, 0] {
        if b.unit(id).mode != mode {
            assert!(b.switch_ability_mode(id, mode, false, false, false));
        }
        let objects = &b.places.bodies[&id].modules;
        assert_eq!(objects.len(), 2);
        for (i, obj) in objects.iter().enumerate() {
            assert_eq!(obj.loaded[&path], expected[i].0);
            let live = obj.under(0).filter(|f| f.place.is_some()).count();
            assert_eq!(live, if mode == i { expected[i].1.len() } else { 0 });
        }
        let ranges = b
            .unit(id)
            .ranges
            .iter()
            .map(|r| b.ranges.get(r))
            .filter(|r| r.path().id == path)
            .collect::<Vec<_>>();
        assert_eq!(ranges.len(), 2);
        assert_eq!(ranges[mode].shapes, &*expected[mode].1);
    }
}

#[test]
fn modules_take_places_before_the_skill_and_return_them_in_forward_order() {
    // Use a prefab with an enabled circle in each slot to make each allocation observable.
    let (_, [id, _], _) = super::super::side_tests::four();
    let tree = crate::stage::prefab::colliders::enemy_tree(SLIME);
    let mut places = super::Places::default();
    places.allocate(id, &tree, &[tree.clone(), tree.clone()], Some(&tree), false);
    let body = &places.bodies[&id];
    let first = |o: &super::Object| o.under(0).find_map(|f| f.place).unwrap();
    let [a, b] = [first(&body.modules[0]), first(&body.modules[1])];
    let skill = first(body.skill.as_ref().unwrap());
    assert!(a.index < b.index && b.index < skill.index);
    places.recycle(id);
    let released = |p| {
        places
            .stack
            .free
            .iter()
            .position(|&slot| slot == p)
            .unwrap()
    };
    assert!(released(skill) < released(a) && released(a) < released(b));
}

#[test]
fn a_module_aura_borrows_places_before_the_next_operator() {
    let mut setup = input(&[
        ("char_325_bison", 30, (3, 4), 1),
        ("char_201_moeshd", 60, (2, 3), 1),
        ("char_123_fang", 120, (3, 3), 1),
    ]);
    for m in &mut setup.squad[..2] {
        (m.phase, m.level) = (2, 80);
    }
    setup.squad[0].module = Some(crate::stage::Module {
        id: "uniequip_002_bison".into(),
        level: 3,
    });
    let mut run = Run::load(&DATA.0, "main_00-01", &DATA.1, &setup).unwrap();
    run.initial = run.cap;
    let mut b = start(run);
    let card = b.find_card(PlayerSide::Default, 1).unwrap();
    let dummy = b.make_dummy(card);
    let modules = &b.places.bodies[&dummy].modules;
    assert_eq!(modules[0].tree.key.as_ref(), "bison_equip_1_3_p2");
    assert_eq!(modules[1].tree.key.as_ref(), "bison_equip_1_3_p1");
    let &[talent] = modules[0].tree.talents.as_slice() else {
        panic!()
    };
    assert!(!modules[0].active[talent]);
    b.release_dummy(dummy);
    run_to(&mut b, 30);
    let first = only(&b);
    let path = b.unit(first).talents[0].spec.path;
    assert!(!b.places.colliders(first, path).is_empty());
    run_to(&mut b, 120);
    let uid = b.instance_uid(first);
    let mut owners = b.trace().unwrap().iter().filter_map(|row| match row.event {
        crate::trace::Event::Touch { uid, target, .. } if row.frame == 120 && uid != target => {
            Some(uid)
        }
        _ => None,
    });
    assert_eq!(owners.next(), Some(uid));
    assert!(owners.any(|u| u != uid));
    b.suicide(first, false, true);
    assert!(b.places.colliders(first, path).is_empty());
    let key = b.places.bodies[&first].modules[0].tree.key.clone();
    b.recycle_unit(first);
    assert_eq!(b.places.pools[&key].spare.len(), 1);
    let card = b.find_card(PlayerSide::Default, 1).unwrap();
    let dummy = b.make_dummy(card);
    assert!(b.places.pools[&key].spare.is_empty());
    assert!(b.places.colliders(dummy, path).is_empty());
    b.release_dummy(dummy);
}

#[test]
fn a_child_skill_range_first_takes_a_place_at_birth() {
    let mut setup = input(&[("char_294_ayer", 1, (2, 2), 1)]);
    let m = &mut setup.squad[0];
    (m.phase, m.skill, m.skill_level) = (1, 1, 1);
    let mut run = Run::load(&DATA.0, "main_00-01", &DATA.1, &setup).unwrap();
    run.initial = run.cap;
    let mut b = start(run);
    let card = b.find_card(PlayerSide::Default, 1).unwrap();
    let dummy = b.make_dummy(card);
    let skill = b.places.bodies[&dummy].skill.as_ref().unwrap();
    let &[path] = skill.tree.boxes.as_slice() else {
        panic!("expected HitBlockee's x-4")
    };
    let path = path.into();
    assert!(b.places.colliders(dummy, path).is_empty());
    b.release_dummy(dummy);
    run_to(&mut b, 1);
    let id = only(&b);
    assert_eq!(b.places.colliders(id, path).len(), 1);
}

#[test]
fn dummy_skill_boxes_and_live_mode_auras_have_separate_lifetimes() {
    let mut setup = input(&[
        ("char_201_moeshd", 1, (2, 2), 1),
        ("char_252_bibeak", 500, (2, 3), 1),
    ]);
    for m in &mut setup.squad {
        (m.phase, m.skill, m.skill_level) = (1, 0, 1);
    }
    let mut run = Run::load(&DATA.0, "main_00-01", &DATA.1, &setup).unwrap();
    run.initial = run.cap;
    let mut b = start(run);
    let card = b.find_card(PlayerSide::Default, 2).unwrap();
    let dummy = b.make_dummy(card);
    let skill = b.places.bodies[&dummy].skill.as_ref().unwrap();
    // ReplacementSkill._rangeToShow is the only initialization of these two boxes in a preview.
    assert_eq!(skill.under(0).filter(|c| c.place.is_some()).count(), 2);
    b.release_dummy(dummy);
    let card = b.find_card(PlayerSide::Default, 1).unwrap();
    let dummy = b.make_dummy(card);
    let obj = &b.places.bodies[&dummy].main;
    assert!(!obj.tree.talents.is_empty());
    assert!(obj.tree.talents.iter().all(|&n| !obj.active[n]));
    b.release_dummy(dummy);
    run_to(&mut b, 1);
    let id = only(&b);
    let talent = &b.unit(id).talents[0].spec;
    let path = talent.path;
    let a = b.unit(id).parts[talent.ability.unwrap().0].clone();
    let range = b.ability(&a).collider.clone().unwrap();
    let old = b.places.colliders(id, path);
    assert!(old.len() > 1);
    b.detach_ability(&a);
    assert!(b.places.stack.free.ends_with(&old));
    b.attach_ability(&a, id, false);
    assert_eq!(
        b.places
            .colliders(id, path)
            .iter()
            .map(|p| p.index)
            .collect::<Vec<_>>(),
        old.iter().rev().map(|p| p.index).collect::<Vec<_>>()
    );
    let options = RangeOptions {
        id: Some("1-1".into()),
        radius: -1.,
    };
    b.reset_range(&range, &options, &Blackboard::default());
    let new = b.places.colliders(id, path);
    assert_eq!(new.len(), 1);
    b.reset_range(&range, &options, &Blackboard::default());
    assert_eq!(b.places.colliders(id, path), new);
    assert!(b.switch_ability_mode(id, 1, false, false, false));
    assert!(b.places.colliders(id, path).is_empty());
    let next = b.unit(id).talents[1].spec.path;
    assert!(!b.places.colliders(id, next).is_empty());
}

#[test]
fn a_skill_checking_its_parent_stays_on_below_an_inactive_mode() {
    let key = "enemy_3002_ftrtal";
    let mut run = load("main_08-03", &[]);
    let index = run.stage.enemies.position(key).unwrap();
    let combat = &mut run.enemies[index].combat;
    let mode = combat.default_mode;
    assert_eq!(combat.enemy_skills.len(), 4);
    let mut current = combat
        .enemy_skills
        .iter_mut()
        .filter(|s| s.mode == Some(mode));
    let first = std::sync::Arc::get_mut(current.next().unwrap()).unwrap();
    first.asks_parents = true;
    let paths = [first.path, current.next().unwrap().path];
    run.stage.waves[0].fragments[0].actions[0].key = Some(key.into());
    let mut b = start(run);
    advance_until(&mut b, |b| find(b, key).is_some_and(|id| b.alive(id)));
    let id = find(&b, key).unwrap();
    let nodes = paths.map(|p| b.places.bodies[&id].main.tree.paths[&p]);
    assert!(b.switch_ability_mode(id, 1 - mode, false, false, false));
    let obj = &b.places.bodies[&id].main;
    assert_eq!(nodes.map(|n| obj.active[n]), [true, false]);
    assert!(nodes.iter().all(|&n| !obj.live(n)));
    assert!(b.switch_ability_mode(id, mode, false, false, false));
    assert!(nodes.iter().all(|&n| b.places.bodies[&id].main.live(n)));
}

#[test]
fn death_returns_the_enemy_skill_circles_in_priority_order_before_recycle() {
    let key = "enemy_1173_duspfr";
    let mut run = load("main_09-11", &[]);
    run.stage.waves[0].fragments[0].actions[0].key = Some(key.into());
    let mut b = start(run);
    advance_until(&mut b, |b| find(b, key).is_some_and(|id| b.alive(id)));
    let id = find(&b, key).unwrap();
    let skills = &b.enemy(id).skills;
    assert_eq!(skills.len(), 2);
    assert!(skills[0].spec.priority > skills[1].spec.priority);
    let paths = [skills[0].spec.path, skills[1].spec.path];
    let circles = paths.map(|p| b.places.colliders(id, p.into()));
    assert!(circles.iter().all(|c| !c.is_empty()));
    b.suicide(id, false, true);
    assert!(b.places.root(id).is_some());
    assert!(b.places.stack.free.ends_with(&circles.concat()));
}

#[test]
fn a_child_selector_loads_its_boxes_after_the_aura_collects_colliders() {
    let mut setup = input(&[("char_101_sora", 30, (3, 2), 1)]);
    let m = &mut setup.squad[0];
    (m.phase, m.level, m.skill, m.skill_level) = (2, 80, 0, 7);
    let mut run = Run::load(&DATA.0, "main_00-01", &DATA.1, &setup).unwrap();
    run.initial = run.cap;
    let mut b = start(run);
    run_to(&mut b, 60);
    let id = only(&b);
    let [default, skill] = [0, 1].map(|i| b.unit(id).modes[i].attack.clone().unwrap());
    let selector = b.ability_selector(&skill).unwrap();
    let range = b.selector(&selector).range.clone().unwrap();
    assert!(b.range_shapes(&range).is_empty());

    // Default has already run in previews; the other mode has never attached.
    let path = b.ability(&default).path.into();
    assert_eq!(b.places.colliders(id, path).len(), 3);
    assert!(b.switch_ability_mode(id, 1, false, false, false));
    assert!(b.places.colliders(id, path).is_empty());
    let path = b.ability(&skill).path.into();
    let boxes = b.places.colliders(id, path);
    assert!(!boxes.is_empty());
    assert_eq!(boxes.len(), b.range_shapes(&range).len());
    b.detach_ability(&skill);
    assert_eq!(b.places.colliders(id, path), boxes);
}

#[test]
fn an_aura_also_counts_the_boxes_of_the_selector_below_it() {
    let mut setup = input(&[("char_4045_heidi", 30, (3, 2), 1)]);
    let m = &mut setup.squad[0];
    (m.phase, m.level, m.skill, m.skill_level) = (2, 80, 1, 7);
    let mut run = Run::load(&DATA.0, "main_00-01", &DATA.1, &setup).unwrap();
    run.initial = run.cap;
    let mut b = start(run);
    run_to(&mut b, 60);
    let me = b.instance_uid(only(&b));
    let mut own = [0; 2];
    for row in b.trace().unwrap().iter() {
        match row.event {
            crate::trace::Event::Touch {
                uid, target, index, ..
            } if uid == me && target == me => own[index as usize] += 1,
            _ => {}
        }
    }
    // Three boxes each. The object of the first aura has the rigidbody, and the selector on its child has three boxes
    // more; the second aura has no child.
    assert_eq!(own, [6, 3]);
}

/// 3149A24 and 3149DE8, without a step between them.
#[test]
fn boxes_that_a_range_gets_take_their_places_at_once_and_give_them_back() {
    use crate::entity::Toucher;
    let (mut b, owner, other) = crate::engine::battle::talent_tests::neighbours();
    let range = b.contacts.iter().find_map(|watch| match &watch.owner {
        Toucher::Aura(a, range) if b.ability_owner(a) == owner => Some(range.clone()),
        _ => None,
    });
    let range = range.unwrap();
    let next = |b: &crate::engine::BattleController, n: usize| -> Vec<usize> {
        let mut stack = b.places.stack.clone();
        (0..n).map(|_| stack.take().index).collect()
    };
    let free = next(&b, 3);
    let tile = b.grid(other);
    b.replace_range_tiles(&range, owner, vec![tile]);
    assert_eq!(next(&b, 2), free[1..]);
    b.replace_range_tiles(&range, owner, vec![tile]);
    assert_eq!(next(&b, 1), free[2..]);
    b.destroy_pending(&range, true);
    assert_eq!(next(&b, 3), [free[1], free[0], free[2]]);
    crate::engine::battle::buff_tests::run_for(&mut b, 1);
    assert_eq!(next(&b, 3), [free[1], free[0], free[2]]);
}
