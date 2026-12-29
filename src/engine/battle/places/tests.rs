use super::super::ability_tests::{SLIME, input, load};
use super::super::side_tests::{DATA, advance_until, find, start};
use super::super::skill_tests::{only, run_to};
use crate::engine::{Blackboard, PlayerSide, RangeOptions};
use crate::stage::Run;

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
    let circles = paths.map(|p| b.places.colliders(id, p));
    assert!(circles.iter().all(|c| !c.is_empty()));
    b.suicide(id, false, true);
    assert!(b.places.root(id).is_some());
    assert!(b.places.stack.free.ends_with(&circles.concat()));
}
