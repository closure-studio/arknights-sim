//! Captured openings through the relevant cast, with the original StartGame counters.
use super::captured_battle;
use crate::engine::battle::skill_tests::{rows, run_to};
use crate::engine::{BattleController, InstanceId, Phase};
use crate::entity::{Marker, Playback};
use crate::trace::Event;

fn operator(b: &BattleController, key: &str) -> InstanceId {
    b.operators().find(|(_, m)| m.character == key).unwrap().0
}

fn playing(b: &BattleController, id: InstanceId) -> &Playback {
    b.unit(id).playback.as_ref().unwrap()
}

// 120-r2a:8. The only mixed attacks belong to S1, read before S2.
#[test]
fn wildmn_uses_the_second_range_and_marker_after_the_board_switch() {
    let mut b = captured_battle(
        "stage main_04-02
run seed=78182649 counter=1477
member 2147483823 char_496_wildmn 2 80 0 0 1 7
op 409ffff6 0 2147483823 1 2 3
op 41c9ddd1 2 2147483823 1 2 0
",
    );
    run_to(&mut b, 756);
    let id = operator(&b, "char_496_wildmn");
    assert_eq!(b.unit(id).mode_index(), 0);
    run_to(&mut b, 757);
    assert_eq!(b.unit(id).mode_index(), 2);
    run_to(&mut b, 818);
    let play = playing(&b, id);
    assert_eq!(&*play.face.name, "Skill_2");
    assert_eq!(&*play.face.markers, &[(0.5, Marker::Attack)]);
    run_to(&mut b, 831);
    assert_eq!(
        rows(&b, 1481, 758),
        [
            "758 7 cast_end 1481 0 85756180480 85756180480",
            "818 3 char_state 1481 1 2",
            "818 3 cast 1481 1484 4294967296",
            "830 9 anim_event 1481",
            "831 7 effect 1481 1484",
        ]
    );
    let (pushed, enemy) = b
        .enemies()
        .find(|&(id, _)| b.instance_uid(id) == 1484)
        .unwrap();
    assert_eq!(enemy.state(), Some(crate::engine::EnemyState::Unbalance));
    assert!(b.trace().unwrap().iter().any(|r| r.frame == 831
        && matches!(
            r.event,
            Event::Damage {
                uid: 1484,
                source: 1481,
                amount: 3405050129408,
                ..
            }
        )));
    // seq 1015847–8: the push meets the left border, not a tile wall.
    run_to(&mut b, 837);
    assert_eq!(
        b.enemy(pushed).state(),
        Some(crate::engine::EnemyState::Unbalance)
    );
    run_to(&mut b, 838);
    assert_eq!(
        b.enemy(pushed).state(),
        Some(crate::engine::EnemyState::Move)
    );
    // The sample is from P3, before the next P6 world-space round trip.
    assert!(b.trace().unwrap().iter().any(|r| r.frame == 838
        && matches!(
            r.event,
            Event::Tick {
                uid: 1484,
                state: 1,
                position: (0xbeca3d71, 0x3f800000),
                ..
            }
        )));
}

// 120-r2b:3. Re-entering IDLE interrupts or replaces the old attack before the new cast.
const HALO: &str = "stage main_04-02
run seed=78182649 counter=337
member 2147483881 char_4109_baslin 2 80 0 0 0 7
member 2147483870 char_136_hsguma 2 90 0 0 1 7
member 2147483882 char_135_halo 2 80 0 0 1 7
member 2147483883 char_431_ashlok 2 80 0 0 0 7
member 2147483869 char_108_silent 2 80 10070 0 1 7 uniequip_002_silent 3
op 413ffff4 0 2147483881 5 6 3
op 420bfff7 0 2147483870 4 8 3
op 4289fff7 0 2147483882 4 6 0
op 42bffff4 0 2147483883 4 4 0
op 42c4776b 2 2147483882 4 6 0
op 42e5fff2 0 2147483869 5 8 3
";

#[test]
fn halo_returns_to_idle_before_searching_when_the_previous_target_is_gone() {
    let mut b = captured_battle(HALO);
    run_to(&mut b, 3699);
    // seq 331428–445: no search or cast between the restart and IDLE.
    assert_eq!(
        rows(&b, 357, 3698),
        [
            "3698 3 buff_off 357 30",
            "3698 3 char_state 357 2 -1",
            "3698 3 char_state 357 -1 2",
            "3698 3 char_state 357 2 1",
            "3699 3 char_state 357 1 2",
            "3699 3 cast 357 390 8820021942",
        ]
    );
}

#[test]
fn halo_restarts_before_the_grant_and_casts_without_a_second_intro() {
    let mut b = captured_battle(HALO);
    run_to(&mut b, 2947);
    let id = operator(&b, "char_135_halo");
    assert_eq!(b.unit(id).mode_index(), 1);
    assert!(matches!(
        &*playing(&b, id).face.name,
        "Skill_2_Begin" | "Skill_2_Idle"
    ));
    run_to(&mut b, 2948);
    assert_eq!(&*playing(&b, id).face.name, "Skill_2_Loop");
    run_to(&mut b, 2970);
    assert_eq!(
        rows(&b, 357, 2947),
        [
            "2947 5 cast_end 357 1 4917191089 4917191089",
            "2947 5 char_state 357 2 4",
            "2947 5 skill 357 171798691840",
            "2947 7 cast_end 357 1 107374182400 107374182400",
            "2947 7 char_state 357 4 -1",
            "2947 7 char_state 357 -1 4",
            "2947 7 char_state 357 4 1",
            "2947 7 buff_on 357 30 357 halo_s_2",
            "2948 3 char_state 357 1 2",
            "2948 3 cast 357 354 9498485169",
            "2969 9 anim_event 357",
            "2970 7 effect 357 354",
            "2970 7 effect 357 359",
        ]
    );
    let launches = b.trace().unwrap().iter().filter_map(|r| match &r.event {
        Event::Launch {
            source: 357,
            uid,
            key,
        } if r.frame == 2970 && r.phase == Some(Phase::CoroutineSimulateTick) => {
            Some((*uid, key.as_str()))
        }
        _ => None,
    });
    assert_eq!(
        launches.collect::<Vec<_>>(),
        [
            (388, "projectile_chr_halo_s2"),
            (389, "projectile_chr_halo_s2")
        ]
    );
}

// 120-r2a:1, before the later members deploy. COMBAT restarts directly into another cast.
#[test]
fn wintim_restarts_in_combat_and_carries_the_exit_remainder() {
    let mut b = captured_battle(
        "stage main_08-12
run seed=78182649 counter=82
member 2147483822 char_4026_vulpis 2 90 0 0 0 7
member 2147483823 char_496_wildmn 2 80 0 0 1 7
member 2147483824 char_4208_wintim 2 70 0 0 1 7
member 2147483825 char_187_ccheal 2 70 0 0 1 7
op 409ffff6 0 2147483822 6 3 1
op 4197fff6 0 2147483823 1 4 1
op 41dffff2 0 2147483824 1 9 0
op 421ceee5 2 2147483823 1 4 0
op 4237fff4 0 2147483825 2 8 1
op 4244eee3 2 2147483824 1 9 0
",
    );
    run_to(&mut b, 1752);
    let id = operator(&b, "char_4208_wintim");
    assert_eq!(b.unit(id).mode_index(), 1);
    assert_eq!(b.character(id).state(), 3);
    run_to(&mut b, 1753);
    assert_eq!(b.unit(id).mode_index(), 0);
    assert_eq!(&*playing(&b, id).face.name, "Skill_2_End");
    run_to(&mut b, 1776);
    assert_eq!(&*playing(&b, id).face.name, "Combat");
    assert_eq!(
        rows(&b, 98, 1753),
        [
            "1753 3 buff_off 98 50",
            "1753 3 buff_off 98 51",
            "1753 3 char_state 98 3 -1",
            "1753 3 char_state 98 -1 3",
            "1753 3 cast 98 83 4294967296",
            "1775 9 anim_event 98",
            "1775 9 anim_event 98",
            "1776 7 effect 98 83",
        ]
    );
}

// 120-r1c0:4. Front and back have different times for the same heal.
#[test]
fn xingzh_heals_on_the_front_marker_and_returns_through_idle() {
    let mut b = captured_battle(
        "stage wk_armor_2
run seed=78182649 counter=525
member 2147483813 char_102_texas 2 80 0 5 0 7
member 2147483828 char_293_thorns 2 90 0 5 0 7
member 2147483814 char_129_bluep 2 80 0 5 0 7
member 2147483816 char_333_sidero 2 80 0 5 0 7
member 2147483829 char_347_jaksel 2 70 0 5 1 7
member 2147483830 char_4172_xingzh 2 80 0 5 1 7
member 2147483817 char_363_toddi 2 80 0 5 0 7
member 2147483815 char_148_nearl 2 80 0 5 0 7
member 2147483818 char_1502_crosly 2 90 0 5 1 7
op 3ffffff0 0 2147483813 2 2 1
op 415ffff2 0 2147483829 1 2 1
op 41c7fff4 0 2147483814 3 2 2
op 41e7fff2 0 2147483828 2 3 1
op 4247fff4 0 2147483815 1 3 1
op 426ffff1 0 2147483830 3 1 2
op 4283fff8 0 2147483818 2 1 1
op 42a8fff5 2 2147483830 3 1 0
op 42bffff4 1 2147483818 2 1 0
op 42c1fff4 0 2147483816 2 1 1
op 42c3fff4 1 2147483814 3 2 0
op 42c5fff4 0 2147483817 3 2 2
",
    );
    run_to(&mut b, 2541);
    let id = operator(&b, "char_4172_xingzh");
    assert_eq!(b.unit(id).mode_index(), 1);
    let play = playing(&b, id);
    assert_eq!(&*play.face.name, "Skill_2_Loop");
    assert_eq!(play.face.markers[0].0, 0.5);
    assert_eq!(
        play.clip.faces[1].as_ref().unwrap().markers[0].0.to_bits(),
        0x3f088889
    );
    run_to(&mut b, 2552);
    assert_eq!(
        rows(&b, 562, 2541),
        [
            "2541 3 char_state 562 1 2",
            "2541 3 cast 562 538 4805557886",
            "2551 9 anim_event 562",
            "2552 7 effect 562 538",
        ]
    );
    run_to(&mut b, 3321);
    assert_eq!(b.unit(id).mode_index(), 0);
    assert_eq!(&*playing(&b, id).face.name, "Skill_2_End");
}

#[test]
fn a_turn_skips_the_intro_but_an_interruption_discards_its_target() {
    let mut b = captured_battle(HALO);
    run_to(&mut b, 2150);
    let id = operator(&b, "char_135_halo");
    b.face_front(id, true);
    b.play_at_speed(id, "Idle", 1.).unwrap();
    b.play_at_speed(id, "Skill_2_Loop", 1.).unwrap();
    let play = playing(&b, id);
    assert_eq!(&*play.face.name, "Skill_2_Begin");
    assert_eq!(play.face.duration, 1.5);
    let mut turned = b.clone();
    assert!(play.clip.mounts.contains_key(&crate::entity::MountKind(2)));
    turned.tick_animation(id, 0.1);
    turned.face_to(id, (0., 1.), true, false);
    let p = playing(&turned, id);
    assert_eq!(&*p.face.name, "Skill_2_Loop");
    assert!(std::sync::Arc::ptr_eq(
        &p.face,
        p.clip.faces[1].as_ref().unwrap()
    ));
    assert_eq!((p.elapsed, p.next), (0., 0));
    assert!(p.clip.mounts.contains_key(&crate::entity::MountKind(2)));
    assert!(p.queued.is_none());
    let mut cut = b.clone();
    cut.play_at_speed(id, "Attack", 1.).unwrap();
    cut.tick_animation(id, 1.6);
    assert_eq!(&*playing(&cut, id).face.name, "Attack");
    b.tick_animation(id, 1.5);
    let p = playing(&b, id);
    assert_eq!(&*p.face.name, "Skill_2_Loop");
    assert_eq!(p.elapsed, 0.);
    let marker = p.face.markers[0].0;
    b.tick_animation(id, marker);
    assert_eq!(playing(&b, id).next, 0);
    b.tick_animation(id, 0.01);
    assert_eq!(playing(&b, id).next, 1);
}

#[test]
fn crossing_a_marker_with_excess_time_waits_for_the_next_update() {
    let mut b = captured_battle(HALO);
    run_to(&mut b, 2150);
    let id = operator(&b, "char_135_halo");
    b.play_at_speed(id, "Attack", 1.).unwrap();
    b.play_at_speed(id, "Skill_2_Loop", 1.).unwrap();
    let mut first = b.clone();
    let play = first.unit_mut(id).playback.as_mut().unwrap();
    let target = std::sync::Arc::make_mut(play.queued.as_mut().unwrap());
    for face in target.faces.iter_mut().flatten() {
        std::sync::Arc::make_mut(face).markers = [(0., Marker::Attack)].into();
    }
    first.tick_animation(id, 1.51);
    assert_eq!(playing(&first, id).next, 0);
    first.tick_animation(id, 0.01);
    assert_eq!(playing(&first, id).next, 1);
    b.tick_animation(id, 2.25);
    let p = playing(&b, id);
    assert_eq!(&*p.face.name, "Skill_2_Loop");
    assert_eq!(p.next, 0);
    assert_eq!(p.elapsed, 0.75);
    b.tick_animation(id, 0.01);
    assert_eq!(playing(&b, id).next, 1);
}
