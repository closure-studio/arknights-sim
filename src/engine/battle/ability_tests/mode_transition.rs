//! Mode changes, animation queues and the first cast of a new mode.
use super::captured_battle;
use crate::engine::battle::skill_tests::{rows, run_to};
use crate::engine::{BattleController, InstanceId, Phase, TickEvent};
use crate::entity::{Marker, Playback};
use crate::trace::Event;

fn operator(b: &BattleController, key: &str) -> InstanceId {
    b.operators().find(|(_, m)| m.character == key).unwrap().0
}

fn playing(b: &BattleController, id: InstanceId) -> &Playback {
    b.unit(id).playback.as_ref().unwrap()
}

fn second_skill(key: &str, tile: (i32, i32), direction: u8) -> (BattleController, InstanceId) {
    let mut input = super::input(&[(key, 1, tile, direction)]);
    let member = &mut input.squad[0];
    (member.phase, member.skill, member.skill_level) = (1, 1, 7);
    let (data, prefabs) = &*super::DATA;
    let mut run = crate::stage::Run::load(data, "main_00-01", prefabs, &input).unwrap();
    run.initial = run.cap;
    let mut b = super::start(run);
    run_to(&mut b, 50);
    let id = operator(&b, key);
    assert_eq!(&*playing(&b, id).face.name, "Idle");
    (b, id)
}

fn akkord(direction: u8) -> (BattleController, InstanceId) {
    let (mut b, id) = second_skill("char_4051_akkord", (4, 5), direction);
    assert!(b.switch_mode(id, 1).unwrap());
    (b, id)
}

#[test]
fn grabds_keeps_the_skill_intro_and_its_muzzle_across_the_mode_restart() {
    use crate::engine::battle::skill_tests::fill;
    use crate::entity::MountKind;
    let (mut b, id) = second_skill("char_4122_grabds", (1, 2), 1);
    run_to(&mut b, 60);
    let idle = b.mount_point(id, MountKind(2));
    fill(&mut b, id);
    assert!(b.use_skill(id));
    run_to(&mut b, 66);
    assert_eq!(b.unit(id).mode_index(), 1);
    assert_eq!(&*playing(&b, id).face.name, "Skill_2_Begin");
    assert_ne!(b.mount_point(id, MountKind(2)), idle);
}

#[test]
fn down_melee_forces_front_and_carries_both_mode_transitions_into_the_hit() {
    use crate::engine::UnitEvent;
    use crate::engine::battle::modifier_tests::brought;

    let (mut b, id) = akkord(2);
    b.face_to(id, (0., 1.), true, false);
    assert!(b.unit(id).pose().back);
    let dt = b.delta_play_time();
    assert_eq!(dt.to_bits(), 0x3d08_8880);
    for (mode, intro, target, handoff, hit) in [
        (1, "Skill_2_Begin", "Skill_Down_2_Loop", 9, 29),
        (0, "Skill_2_End", "Attack_Down", 8, 28),
    ] {
        let attack = b.unit(id).modes[mode].attack.clone().unwrap();
        let events = brought(&mut b, id, &[UnitEvent::Attack]);
        assert!(b.cast_direct(&attack, None, true));
        assert!(!b.unit(id).pose().back);
        assert_eq!(&*playing(&b, id).face.name, intro);
        assert!(playing(&b, id).queued.as_ref().unwrap().faces[1].is_none());
        for tick in 1..=hit + 1 {
            b.tick_animation(id, dt);
            let play = playing(&b, id);
            assert_eq!(
                &*play.face.name,
                if tick < handoff { intro } else { target }
            );
            assert_eq!(events.lock().unwrap().len(), usize::from(tick >= hit));
        }
        assert!(b.interrupt_ability(&attack));
        if mode == 1 {
            b.play_at_speed(id, "Idle", 1.).unwrap();
            assert_eq!(&*playing(&b, id).face.name, "Skill_2_Idle");
            assert!(b.switch_mode(id, 0).unwrap());
        }
    }
    assert!(b.game().unwrap().checked_result().is_ok());
}

/// 3116A60 uses facing for a targeted attack, 3116A98 uses deployment otherwise.
#[test]
fn a_direct_down_mix_checks_the_target_face_only_when_requested() {
    let (mut b, id) = akkord(1);
    let attack = b.unit(id).modes[1].attack.clone().unwrap();
    let path = b.ability(&attack).path;
    b.unit_mut(id).modes[1].combat = Some(attack.clone());
    b.unit_mut(id).modes[1].attack = None;
    let key = "Skill_Down_2_Loop";
    for (targeted, aimed_down, accepted) in [
        (true, true, true),
        (true, false, false),
        (false, true, false),
    ] {
        let mut b = b.clone();
        let edges = &mut std::sync::Arc::make_mut(&mut b.unit_mut(id).clips).2;
        let edge = edges
            .iter_mut()
            .find(|e| e.to == key && e.attack.is_some())
            .unwrap();
        edge.attack = Some((path, targeted));
        if aimed_down {
            b.face_to(id, (0., -1.), true, false);
        }
        b.play_ability_clip(&attack, key, 1.);
        assert_eq!(b.game().unwrap().checked_result().is_ok(), accepted);
        if accepted {
            assert_eq!(playing(&b, id).spine_name(), "Skill_2_Begin");
            assert!(playing(&b, id).queued.is_some());
        }
    }
}

#[test]
fn down_melee_refuses_a_back_turn_only_during_its_mix_and_target() {
    let (mut b, id) = akkord(2);
    let attack = b.unit(id).modes[1].attack.clone().unwrap();
    assert!(b.cast_direct(&attack, None, true));
    let dt = b.delta_play_time();
    for ticks in [1, 9] {
        let mut turned = b.clone();
        for _ in 0..ticks {
            turned.tick_animation(id, dt);
        }
        assert_eq!(playing(&turned, id).queued.is_some(), ticks == 1);
        turned.face_to(id, (0., 1.), true, false);
        let crate::engine::BattleError::Mode(error) =
            turned.game().unwrap().checked_result().unwrap_err()
        else {
            panic!("expected a refused animation turn");
        };
        assert_eq!((error.uid, error.mode), (b.instance_uid(id), 1));
        assert!(error.reason().to_string().contains("_mixSettings"));
        assert!(turned.unit(id).playback.is_none());
        turned.tick_animation(id, dt);
    }
    let mut turning = b.clone();
    turning.face_to(id, (0., 1.), false, false);
    assert!(turning.unit(id).back && !turning.unit(id).pose().back);
    turning.tick_animation(id, dt);
    assert!(playing(&turning, id).queued.is_some());
    assert!(turning.game().unwrap().checked_result().is_ok());
    let mut cancelled = turning.clone();
    cancelled.play_at_speed(id, "Idle", 1.).unwrap();
    for _ in 0..3 {
        for battle in [&mut turning, &mut cancelled] {
            battle.tick_tweens(crate::engine::FIXED_DELTA_TIME_FP);
            battle.tick_animation(id, dt);
        }
    }
    assert!(turning.unit(id).pose().back);
    assert!(turning.game().unwrap().checked_result().is_err());
    assert!(turning.unit(id).playback.is_none());
    assert!(cancelled.game().unwrap().checked_result().is_ok());
    assert_eq!(&*playing(&cancelled, id).face.name, "Skill_2_Idle");
    b.face_to(id, (-1., 0.), true, false);
    assert!(playing(&b, id).queued.is_some());
    b.play_at_speed(id, "Idle", 1.).unwrap();
    b.face_to(id, (0., 1.), true, false);
    b.tick_animation(id, 1.);
    assert_eq!(&*playing(&b, id).face.name, "Skill_2_Idle");
    assert!(playing(&b, id).queued.is_none());
    assert!(b.game().unwrap().checked_result().is_ok());
}

#[test]
fn down_melee_checks_the_marker_only_after_handoff_and_replaces_the_queue_on_reentry() {
    let (mut b, id) = akkord(2);
    let attack = b.unit(id).modes[1].attack.clone().unwrap();
    let mut reentry = b.clone();
    reentry.play_at_speed(id, "Idle", 1.).unwrap();
    assert_eq!(&*playing(&reentry, id).face.name, "Skill_2_Begin");
    assert!(reentry.cast_direct(&attack, None, true));
    assert_eq!(&*playing(&reentry, id).face.name, "Skill_Down_2_Loop");
    assert!(playing(&reentry, id).queued.is_none());
    reentry.face_to(id, (0., 1.), true, false);
    assert!(reentry.game().unwrap().checked_result().is_ok());

    assert!(b.cast_direct(&attack, None, true));
    let intro = playing(&b, id).face.duration;
    let mut over = b.clone();
    b.tick_animation(id, intro);
    assert_eq!(playing(&b, id).elapsed, 0.);
    let marker = playing(&b, id).face.markers[0].0;
    b.tick_animation(id, marker);
    assert_eq!(playing(&b, id).next, 0);
    b.tick_animation(id, b.delta_play_time());
    assert_eq!(playing(&b, id).next, 1);
    over.tick_animation(id, intro + marker + over.delta_play_time());
    assert!(playing(&over, id).elapsed > marker);
    assert_eq!(playing(&over, id).next, 0);
    over.tick_animation(id, over.delta_play_time());
    assert_eq!(playing(&over, id).next, 1);
}

#[test]
fn down_melee_uses_the_intro_as_source_on_the_handoff_tick() {
    let (mut b, id) = akkord(2);
    let attack = b.unit(id).modes[1].attack.clone().unwrap();
    assert!(b.cast_direct(&attack, None, true));
    for tick in 1..=10 {
        b.tick_animation(id, b.delta_play_time());
        if tick < 8 {
            continue;
        }
        let mut reverse = b.clone();
        reverse.play_at_speed(id, "Attack", 1.).unwrap();
        assert!(reverse.game().unwrap().checked_result().is_ok());
        assert_eq!(
            &*playing(&reverse, id).face.name,
            if tick <= 9 { "Attack" } else { "Skill_2_End" }
        );
    }
}

#[test]
fn down_melee_does_not_change_the_upward_two_face_attack() {
    let (mut b, id) = akkord(0);
    let attack = b.unit(id).modes[1].attack.clone().unwrap();
    assert!(b.cast_direct(&attack, None, true));
    assert!(b.unit(id).pose().back);
    assert_eq!(&*playing(&b, id).face.name, "Skill_2_Begin");
    b.face_front(id, true);
    let play = playing(&b, id);
    assert_eq!(&*play.face.name, "Skill_2_Loop");
    assert!(play.queued.is_none());
    assert_eq!(play.elapsed, 0.);
    assert!(b.game().unwrap().checked_result().is_ok());
}

// 120-r2a:8. The only mixed attacks belong to S1, read before S2.
#[test]
fn wildmn_uses_the_second_range_and_marker_after_the_board_switch() {
    let mut b = captured_battle(
        1477,
        "stage main_04-02
run seed=78182649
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
            "758 7 cast_end 1481 ActiveBuffAbility 0 85756180480 85756180480",
            "818 3 cast 1481 MeleeAttack 1484 4294967296",
            "818 3 unit_state 1481 1 2",
            "830 9 anim_event 1481 MeleeAttack",
            "831 7 effect 1481 MeleeAttack 1484",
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
            Event::Modify {
                uid: 1484,
                source: 1481,
                target_type: 0,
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
    // The sample is from P3, before the next P6 world-space round trip.
    let mut sample = [0.; 3];
    b.on_tick(|b, event| {
        if event == TickEvent::Phase(Phase::BattleSystems) {
            sample = b.root_position(pushed);
        }
    });
    assert_eq!(
        b.enemy(pushed).state(),
        Some(crate::engine::EnemyState::Move)
    );
    assert_eq!(
        sample[..2].iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        [0xbeca3d71, 0x3f800000]
    );
}

// 120-r2b:3. Re-entering IDLE interrupts or replaces the old attack before the new cast.
const HALO: &str = "stage main_04-02
run seed=78182649
member 2147483881 char_4109_baslin 2 80 0 0 0 7
member 2147483870 char_136_hsguma 2 90 0 0 1 7
member 2147483882 char_135_halo 2 80 0 0 1 7
member 2147483883 char_431_ashlok 2 80 0 0 0 7
member 2147483869 char_108_silent 2 80 50 0 1 7 uniequip_002_silent 3
op 413ffff4 0 2147483881 5 6 3
op 420bfff7 0 2147483870 4 8 3
op 4289fff7 0 2147483882 4 6 0
op 42bffff4 0 2147483883 4 4 0
op 42c4776b 2 2147483882 4 6 0
op 42e5fff2 0 2147483869 5 8 3
";

#[test]
fn halo_returns_to_idle_before_searching_when_the_previous_target_is_gone() {
    let mut b = captured_battle(337, HALO);
    run_to(&mut b, 3699);
    // seq 331428–445: no search or cast between the restart and IDLE.
    assert_eq!(
        rows(&b, 357, 3698),
        [
            "3698 3 buff_off 357 34",
            "3698 3 unit_state 357 2 -1",
            "3698 3 unit_state 357 -1 2",
            "3698 3 unit_state 357 2 1",
            "3699 3 cast 357 RangedAttack 390 8820021942",
            "3699 3 unit_state 357 1 2",
        ]
    );
}

#[test]
fn halo_restarts_before_the_grant_and_casts_without_a_second_intro() {
    let mut b = captured_battle(337, HALO);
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
            "2947 5 cast_end 357 RangedAttack 1 4917191089 4917191089",
            "2947 5 cast 357 ActiveBuffAbility 0 107374182400",
            "2947 5 sp 357 171798691840 0",
            "2947 5 unit_state 357 2 4",
            "2947 7 buff_new 357 34 357 halo_s_2",
            "2947 7 cast_end 357 ActiveBuffAbility 1 107374182400 107374182400",
            "2947 7 unit_state 357 4 -1",
            "2947 7 unit_state 357 -1 4",
            "2947 7 unit_state 357 4 1",
            "2947 7 buff_on 357 34",
            "2948 3 cast 357 RangedAttack 354 9498485169",
            "2948 3 unit_state 357 1 2",
            "2969 9 anim_event 357 RangedAttack",
            "2970 7 effect 357 RangedAttack 354",
            "2970 7 effect 357 RangedAttack 359",
        ]
    );
    let launches = b.trace().unwrap().iter().filter_map(|r| match &r.event {
        Event::Launch {
            source: 357,
            uid,
            key,
            ..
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
        82,
        "stage main_08-12
run seed=78182649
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
            "1753 3 unit_state 98 3 -1",
            "1753 3 cast 98 MeleeAttack 83 4294967296",
            "1753 3 unit_state 98 -1 3",
            "1775 9 anim_event 98 MeleeAttack",
            "1775 9 anim_event 98 MeleeAttack",
            "1776 7 effect 98 MeleeAttack 83",
        ]
    );
}

// 120-r2a.1 F2707: the new mode has no combat, even though both blockees remain.
#[test]
fn thorns_leaves_combat_during_the_mode_restart() {
    let mut b = captured_battle(
        82,
        "stage main_08-12
run seed=78182649
member 2147483822 char_4026_vulpis 2 90 0 0 0 7
member 2147483823 char_496_wildmn 2 80 0 0 1 7
member 2147483824 char_4208_wintim 2 70 0 0 1 7
member 2147483825 char_187_ccheal 2 70 0 0 1 7
member 2147483826 char_293_thorns 2 90 0 0 1 7
member 2147483827 char_204_platnm 2 80 0 0 1 7
op 409ffff6 0 2147483822 6 3 1
op 4197fff6 0 2147483823 1 4 1
op 41dffff2 0 2147483824 1 9 0
op 421ceee5 2 2147483823 1 4 0
op 4237fff4 0 2147483825 2 8 1
op 4244eee3 2 2147483824 1 9 0
op 4283fff8 0 2147483826 6 4 1
op 428e776f 2 2147483825 2 8 0
op 429dfff6 0 2147483827 5 3 0
op 42b4776c 2 2147483826 6 4 0
",
    );
    run_to(&mut b, 2707);
    let id = operator(&b, "char_293_thorns");
    assert_eq!(b.blocked_by(id).len(), 2);
    let events = rows(&b, b.instance_uid(id), 2707);
    let start = events.iter().position(|r| r.contains("buff_new")).unwrap();
    assert_eq!(
        &events[start..start + 5],
        [
            "2707 7 buff_new 135 112 135 thorns_s_2",
            "2707 7 unit_state 135 3 -1",
            "2707 7 unit_state 135 -1 3",
            "2707 7 unit_state 135 3 1",
            "2707 7 buff_on 135 112",
        ]
    );
}

// 120-r1c0:4. Front and back have different times for the same heal.
#[test]
fn xingzh_heals_on_the_front_marker_and_returns_through_idle() {
    let mut b = captured_battle(
        525,
        "stage wk_armor_2
run seed=78182649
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
            "2541 3 cast 562 RangedHeal 538 4805557886",
            "2541 3 unit_state 562 1 2",
            "2551 9 anim_event 562 RangedHeal",
            "2552 7 effect 562 RangedHeal 538",
        ]
    );
    run_to(&mut b, 3321);
    assert_eq!(b.unit(id).mode_index(), 0);
    assert_eq!(&*playing(&b, id).face.name, "Skill_2_End");
}

#[test]
fn a_turn_skips_the_intro_but_an_interruption_discards_its_target() {
    let mut b = captured_battle(337, HALO);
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
fn a_marked_intro_fires_only_past_its_end_before_the_queued_attack() {
    use crate::engine::UnitEvent;
    use crate::engine::battle::modifier_tests::brought;

    let (mut b, id) = second_skill("char_4041_chnut", (4, 5), 1);
    b.play_at_speed(id, "Skill2_Down_Attack", 1.).unwrap();
    let intro = playing(&b, id);
    assert_eq!(&*intro.face.name, "Skill2_Down_Start");
    let end = intro.face.duration;
    let events = brought(&mut b, id, &[UnitEvent::Attack]);
    let mut exact = b.clone();
    exact.tick_animation(id, end);
    assert_eq!(&*playing(&exact, id).face.name, "Skill2_Down_Attack");
    assert!(events.lock().unwrap().is_empty());
    b.tick_animation(id, end + b.delta_play_time());
    assert_eq!(events.lock().unwrap().len(), 1);
    assert_eq!(&*playing(&b, id).face.name, "Skill2_Down_Attack");
    b.tick_animation(id, b.delta_play_time());
    b.play_at_speed(id, "Idle", 1.).unwrap();
    assert_eq!(&*playing(&b, id).face.name, "Skill2_Down_End");
    b.tick_animation(id, b.delta_play_time());
    b.tick_animation(id, b.delta_play_time());
    assert_eq!(events.lock().unwrap().len(), 2);
}

#[test]
fn a_marker_listener_can_replace_the_intro_on_the_handoff_tick() {
    use crate::engine::{Listener, UnitEvent};
    use std::sync::Arc;

    let (mut b, id) = second_skill("char_4041_chnut", (4, 5), 1);
    b.play_at_speed(id, "Skill2_Down_Attack", 1.).unwrap();
    let end = playing(&b, id).face.duration;
    let replace: Listener = Arc::new(move |b, _| {
        assert!(b.unit(id).mount_sample.as_ref().unwrap().time > end);
        assert!(playing(b, id).queued.is_some());
        assert!(b.play_animation(id, "Die", true));
    });
    b.unit_mut(id)
        .events
        .listen(UnitEvent::Attack, true, &replace);
    b.tick_animation(id, end + b.delta_play_time());
    assert_eq!(&*playing(&b, id).face.name, "Die");
    assert!(playing(&b, id).queued.is_none());
}

#[test]
fn crossing_a_marker_with_excess_time_waits_for_the_next_update() {
    let mut b = captured_battle(337, HALO);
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

#[test]
fn a_missing_intro_keeps_the_track_queue_and_bake_and_copies_request_loop_on_turn() {
    let (mut b, id, _) = crate::engine::edited_neighbours(|_| {});
    let mut clips = (*crate::stage::prefab::shipped::Shipped::clips("char_322_lmlee")).clone();
    clips.2.push(crate::entity::Transition {
        from: "Skill_3_Loop".into(),
        to: "Idle".into(),
        intro: None,
        attack: None,
        front: None,
    });
    clips.2.push(crate::entity::Transition {
        from: "Skill_3_Loop".into(),
        to: "Attack".into(),
        intro: None,
        attack: None,
        front: None,
    });
    b.unit_mut(id).clips = std::sync::Arc::new(clips);
    b.play_at_speed(id, "Skill_3_Loop", 1.).unwrap();
    b.tick_animation(id, 0.01);
    let old = b.unit(id).playback.clone().unwrap();
    let idle = b.clip_time(id, "Idle").unwrap().0;
    assert_eq!(b.play_at_speed(id, "Idle", 2.), Some(idle / 2.));
    let u = b.unit(id);
    let p = u.playback.as_ref().unwrap();
    assert!(std::sync::Arc::ptr_eq(&p.face, &old.face));
    assert_eq!((p.elapsed, p.next, p.speed), (old.elapsed, old.next, 2.));
    assert!(p.queued.is_none() && !p.clip.looping);
    assert_eq!(u.animator_state, Some((std::sync::Arc::from("Idle"), 2.)));
    assert_eq!(u.mount_sample.as_ref().unwrap().time, old.elapsed);

    // 26B42D4: turning to the other face copies SkeletonAnimation.loop (+138), not TrackEntry.loop;
    // the event clock keeps its own loop (2702674), so the marker comes once.
    let mut turned = b.clone();
    turned.face_to(id, (0., 1.), true, false);
    let tp = turned.unit(id).playback.as_ref().unwrap();
    assert_eq!(tp.spine_name(), "Skill_3_Loop");
    assert!(tp.spine_clip().looping && !tp.clip.looping);
    for _ in 0..250 {
        turned.tick_animation(id, 0.01);
    }
    assert_eq!(turned.unit(id).playback.as_ref().unwrap().next, 1);

    // Old marker still fires at the new speed; forced target also keeps the track (26B8E58).
    b.tick_animation(id, old.face.markers[0].0 / 2.);
    assert_eq!(b.unit(id).playback.as_ref().unwrap().next, 1);
    assert!(b.play_animation(id, "Attack", true));
    let p = b.unit(id).playback.as_ref().unwrap();
    assert_eq!((p.spine_name(), p.next), ("Skill_3_Loop", 1));
    assert!(!p.clip.looping);
}
