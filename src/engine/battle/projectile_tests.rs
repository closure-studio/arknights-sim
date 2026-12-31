//! The rules of chapter 27 and 36 (T9), each on a projectile that is made for it and flies in a battle.
use super::ability_tests::{MAIN_01_01, captured_battle};
use super::turn_tests::turning;
use crate::engine::ability::Channel;
use crate::engine::projectile::{Launch, Origin, ProjectileClass, ProjectilePart, Scaling};
use crate::engine::{BattleController, InstanceId};
use crate::entity::{AbilityRef, BaseFields, Controller, MountKind, PartRef, Pose, ProjectileData};
use crate::math::round4;
use crate::parts::ability::hit::BasicAttack;
use crate::parts::ability::ranged::{Destination, Lost, Plain, Ranged, Shooting};
use crate::parts::projectile::class::{Life, LifeType, Simple};
use crate::parts::projectile::movement::{
    Advanced, Flight, Heading, Motion, MoveType, Movement, Paracurve, Reset, Turn,
};
use crate::stage::prefab::shipped::Shipped;
use std::sync::Arc;

pub(super) const OVER: Scaling = Scaling {
    element: false,
    overwrite: true,
    once: false,
};
pub(super) fn flight() -> Flight {
    Flight {
        heading: Heading::StartFace,
        flat: false,
        keeps_heading: false,
        turns: Some(Turn::Flat),
        reaches_at_end: true,
        reset_always: false,
        reset_without_target: false,
        reset: Reset::Plane,
        keeps_place: false,
        checks_when_reached: false,
        only_in_time: 0.,
    }
}
pub(super) fn advanced(speed: f32) -> Advanced {
    Advanced {
        way: MoveType::Trace,
        speed,
        speed_key: None,
        distance: 0.,
        comes_back: false,
        back_scale: 0.25,
        delay_to_start: 0.,
        delay_after: 0.,
        untrace: true,
        once: false,
        sharp: false,
        inertia: false,
        turn_speed: 0.,
        dynamic: None,
        force_mount: false,
        turns_early: false,
        stops_when_reached: false,
    }
}
pub(super) fn simple(life: f32) -> Simple {
    Simple {
        life: Life {
            kind: LifeType::Limited,
            time: life,
            from_board: false,
        },
        hits: (LifeType::Limited, 1),
        hits_key: None,
        block_limit: None,
        stops_at_max: true,
        stops_at_first: false,
        needs_source: false,
        forces_at_end: true,
        forces_on_reach: false,
        reaches_at_end: false,
    }
}
pub(super) fn base_fields() -> BaseFields {
    BaseFields {
        kind: 0,
        delay: 0.,
        delay_key: None,
        keep: -1.,
        main: Some("main".into()),
        fix_left: true,
        reached_event: false,
        stops_graphic: false,
        clears_on_reach: false,
        eliminatable: None,
        adjustable: None,
        managed: false,
        repeat: false,
        controller: Controller {
            detach_on_leave: false,
            detach_on_stop: false,
            only_trace: false,
            once: false,
            no_buffs: false,
            no_attachments: false,
            own_board: false,
            closing: Arc::default(),
            closing_on_hit: false,
            closing_on_reach: false,
            detach_closing: false,
        },
    }
}
pub(super) fn made(
    key: &str,
    class: impl ProjectileClass + 'static,
    parts: Vec<Arc<dyn ProjectilePart>>,
) -> ProjectileData {
    ProjectileData {
        name: "TestProjectile",
        tree: Arc::default(),
        key: key.into(),
        class: Arc::new(class),
        has_body: true,
        base: base_fields(),
        shape_nodes: vec![0; parts.len()],
        parts: parts.into_iter().map(|part| ("TestPart", part)).collect(),
    }
}
pub(super) fn moves(speed: f32) -> Arc<dyn ProjectilePart> {
    Arc::new(Movement {
        flight: flight(),
        kind: advanced(speed),
    })
}
/// As `projectile_arrow`, but straight.
pub(super) fn arrow(key: &str, speed: f32, life: f32) -> Arc<ProjectileData> {
    Arc::new(made(key, simple(life), vec![moves(speed)]))
}
pub(super) fn shooter(base: BasicAttack, shot: Arc<ProjectileData>) -> Ranged<Plain> {
    Ranged {
        base,
        own: Shooting {
            shot,
            mount: MountKind(2),
            group: None,
            to: Destination::Target,
            lost: Lost::Nowhere,
            cached: Some(true),
            waits: false,
            keeps: false,
            tells_end: false,
            anim_end: None,
            tells_start: false,
        },
        kind: Plain,
    }
}
pub(super) fn fire(
    b: &mut BattleController,
    a: &AbilityRef,
    data: &Arc<ProjectileData>,
    target: InstanceId,
) -> InstanceId {
    let owner = b.ability(a).owner.lock(b).unwrap();
    let (start, target) = (
        b.aim_at(owner, MountKind(2)),
        b.aim_at(target, MountKind::HIT),
    );
    b.launch(Launch {
        data,
        from: Origin::Ability(a.clone()),
        start,
        target,
    })
    .unwrap()
}

#[test]
fn a_shot_reads_the_baked_socket_and_tweens_in_world_space() {
    use crate::engine::{Fp, Tween};
    let data = arrow("test", 1., 5.);
    let (mut b, a, [enemy, ..]) = super::projectile_rule_tests::field(data.clone());
    let shot = fire(&mut b, &a, &data, enemy);
    let id = b.ability_owner(&a);
    let aim = b.aim_at(id, MountKind(2));
    let unit = b.unit_mut(id);
    unit.clips = Shipped::clips("enemy_2037_sygirl");
    unit.playback = None;
    unit.mount_sample = None;
    b.play_at_speed(id, "Attack", 1.).unwrap();
    b.tick_animation(id, 0.);
    let v = [1., 0., 0.];
    let [x, y, z] = b.mount_direction(&aim, v).unwrap().unwrap();
    assert!(x.abs() > 0.94 && y < -0.25 && z > 0.14, "{x} {y} {z}");
    let [u, ..] = b.mount_vector(&aim, v).unwrap().unwrap();
    assert!(u / x > 0. && u / x < 1.);
    assert_eq!(b.mount_direction(&crate::entity::Aim::None, v), Ok(None));
    let (a, c) = b.stage().map.anchor();
    let [x, y, z] = b.shot(shot).position;
    assert_eq!(b.shot_world_position(shot), [x + a, y + c, z]);
    let start = 0.126789;
    b.start_tween(
        Tween::new(Fp::from(0), Fp::from(1), Fp::from(2), move |b, t| {
            b.set_shot_world_position(shot, [start, t.as_float(), 0.]);
        })
        .ease_out_expo(),
    );
    let mut copy = b.clone();
    copy.tick_tweens(Fp::from(1));
    assert_eq!(copy.shot(shot).position, [start - a, 0.96875 - c, 0.]);
    assert_eq!(b.shot(shot).position, [start - a, -c, 0.]);
    copy.tick_tweens(Fp::from(1));
    assert_eq!(copy.shot(shot).position, [start - a, 1. - c, 0.]);
}

#[test]
fn mesh_mount_is_checked_when_the_projectile_reads_it_not_at_cast() {
    let run = super::ability_tests::load("main_01-08", &[]);
    let mut b = super::side_tests::start(run);
    let id = b
        .bottom(crate::stage::GridPosition { row: 4, col: 4 })
        .unwrap();
    assert_eq!(b.unit_key(id), "trap_002_emp");
    let a = b.main_skill(id);
    let hit = b.aim_at(id, MountKind::HIT);
    let ground = b.aim_at(id, MountKind::GROUND);
    assert!(b.play_at_speed(id, "NoSuchKey", 1.).is_none());
    let initial = b.aim_point(&hit).unwrap().unwrap();
    assert_ne!(initial, b.root_position(id));
    assert_eq!(
        b.clip_time(id, "Skill"),
        Some((f32::from_bits(0x4028_8889), 1.))
    );
    assert_eq!(b.aim_point(&hit), Ok(Some(initial)));
    let shot = arrow("test", 1., 5.);
    let shoot = |b: &mut BattleController, start, target| {
        b.launch(Launch {
            data: &shot,
            from: Origin::Ability(a.clone()),
            start,
            target,
        })
    };
    let mut untouched = b.clone();
    assert!(b.cast_direct(&a, None, true));
    assert!(shoot(&mut b, ground, ground).is_some());
    // SetTraceTarget (29E5E40) alone reads the root, not the mount's position.
    let mut stationary = arrow("stationary", 1., 5.);
    Arc::make_mut(&mut stationary).parts.clear();
    let tracer = b
        .launch(Launch {
            data: &stationary,
            from: Origin::Ability(a.clone()),
            start: ground,
            target: hit,
        })
        .unwrap();
    assert_eq!(b.shot_target(tracer), Some(id));
    b.game().unwrap().checked_result().unwrap();
    assert!(shoot(&mut b, ground, hit).is_none());
    let error = b.game().unwrap().checked_result().unwrap_err().to_string();
    assert!(
        error.contains(&format!("uid {} ", b.instance_uid(id))),
        "{error}"
    );
    for what in ["trap_002_emp", "HIT", "Take 001"] {
        assert!(error.contains(what), "{error}");
    }
    let active = shoot(&mut untouched, ground, hit).unwrap();
    assert!(untouched.cast_direct(&a, None, true));
    untouched.game().unwrap().checked_result().unwrap();
    let before = untouched.shot(active).position;
    untouched.common_tick_shot(active, crate::engine::FIXED_DELTA_TIME_FP);
    assert_eq!(untouched.shot(active).position, before);
    assert!(untouched.game().unwrap().checked_result().is_err());
}

// F182 is the first flying sample of the F181 shell in battles 58 and 59.
#[test]
fn mesh_mount_follows_the_cannon_before_the_first_flight_tick() {
    for (stage, x, y) in [
        ("act39side_04", 0x40ff_14e4, 4.),
        ("act39side_02", 0x3f83_ac71, 3.),
    ] {
        let mut b = super::side_tests::start(super::ability_tests::load(stage, &[]));
        for _ in 0..182 {
            b.on_tick(|_, _| {});
            b.game().unwrap().checked_result().unwrap();
        }
        let shots = super::projectile_user_tests::flying(&b, "projectile_trap_cnnon_small_death");
        let [a, c, _] = b.shot(shots[0]).position;
        assert_eq!((a.to_bits(), c), (x, y));
    }
}

#[test]
fn mesh_mount_turns_the_same_cannon_muzzle_in_place() {
    let mut b = super::side_tests::start(super::ability_tests::load("act39side_02", &[]));
    let id = b
        .bottom(crate::stage::GridPosition { row: 3, col: 1 })
        .unwrap();
    let muzzle = b.aim_at(id, MountKind(2));
    for (to, x, y) in [
        ((0., 1.), 1., 2.862),
        ((1., 0.), 0.862, 3.),
        ((0., -1.), 1., 3.138),
        ((-1., 0.), 1.138, 3.),
        ((0.05, 1.), 1., 2.862),
        ((0.051, 1.), 0.862, 3.),
        ((0., 0.), 1., 2.862),
    ] {
        b.face_to(id, to, true, false);
        let at = b.aim_point(&muzzle).unwrap().unwrap();
        assert_eq!(at.map(round4), [x, y, -0.456]);
    }
    // Counterexample: a missing prefab mount is still refused after rotation.
    let missing = b.aim_at(id, MountKind(6));
    assert!(b.aim_point(&missing).is_err());
    let error = b.game().unwrap().checked_result().unwrap_err().to_string();
    assert!(
        error.contains("SPECIAL_1") && error.contains("missing prefab transform"),
        "{error}"
    );
}

#[test]
fn a_trap_with_a_fixed_rotation_is_born_without_the_lean_to_the_routes() {
    // 2B698C4: isFixedRotation skips TryGetInitialLOrR; act13d5_06 has two UP ballistas right of all starts.
    let mut b = super::side_tests::start(super::ability_tests::load("act13d5_06", &[]));
    for _ in 0..3 {
        b.on_tick(|_, _| {});
    }
    let mut seen = Vec::new();
    for col in [8, 9] {
        let id = b
            .bottom(crate::stage::GridPosition { row: 2, col })
            .unwrap();
        let muzzle = b.aim_at(id, MountKind(2));
        let ([x, y, _], [u, v, _]) = (b.aim_point(&muzzle).unwrap().unwrap(), b.root_position(id));
        seen.push((
            b.unit(id).face_to,
            [x - u, y - v].map(|v| (v * 1e4).round() as i32),
        ));
    }
    assert_eq!(seen, [((0., 1.), [-692, 1588]); 2]);
}

#[test]
fn mesh_mount_distinguishes_the_fixed_muzzle_from_the_moving_special_point() {
    let mut b = super::side_tests::start(super::ability_tests::load("main_01-08", &[]));
    let id = b
        .bottom(crate::stage::GridPosition { row: 4, col: 4 })
        .unwrap();
    let a = b.main_skill(id);
    b.unit_mut(id).clips = Shipped::clips("trap_007_ballis");
    let muzzle = b.aim_at(id, MountKind(2));
    let special = b.aim_at(id, MountKind(5));
    let initial = b.aim_point(&muzzle).unwrap().unwrap();
    assert!(b.aim_point(&special).unwrap().is_some());
    b.play_at_speed(id, "Attack", 1.).unwrap();
    let data = arrow("test", 1., 5.);
    let shoot = |b: &mut BattleController, start| {
        b.launch(Launch {
            data: &data,
            from: Origin::Ability(a.clone()),
            start,
            target: b.aim_at(id, MountKind::GROUND),
        })
    };
    b.face_to(id, (0., 1.), true, false);
    let pid = shoot(&mut b, muzzle).unwrap();
    assert_eq!(b.shot(pid).position, initial.map(round4));
    let mut turned = b.clone();
    assert!(shoot(&mut b, special).is_none());
    let error = b.game().unwrap().checked_result().unwrap_err().to_string();
    assert!(
        error.contains("SPECIAL_0") && error.contains("bolt_shot"),
        "{error}"
    );
    turned.face_to(id, (1., 0.), true, false);
    let pid = shoot(&mut turned, muzzle).unwrap();
    assert_ne!(turned.shot(pid).position, initial.map(round4));
    assert!(shoot(&mut turned, special).is_none());
    let error = turned
        .game()
        .unwrap()
        .checked_result()
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("SPECIAL_0") && error.contains("bolt_shot"),
        "{error}"
    );
}

/// 94-p56c battle 3: the 16 molotovs that hit Meteor on (3,3) while she faced right end at
/// x = 2.97 (impacts 1721818-2133441). To the left her FaceSwitcher moves the other way, as in the
/// launch of 94-p56c battle 4 (seq 2475249). Her back has the point 2 ulp above that of her front.
#[test]
fn the_point_of_a_hit_follows_the_face_and_the_side() {
    let mut b = captured_battle(573, super::target_tests::C4);
    while b.fixed_frame_cnt() < 1445 {
        b.on_tick(|_, _| {});
    }
    let found = b.operators().find(|&(id, _)| b.instance_uid(id) == 580);
    let id = found.unwrap().0;
    let baked = b.unit(id).body.as_ref().unwrap().mounts[1].unwrap();
    assert_eq!(
        baked.map(|[_, y, _]| y.to_bits()),
        [0x3fd8_2d86, 0x3fd8_2d88]
    );
    let (x, _) = b.character(id).tile.center();
    let at = |b: &mut BattleController, back, left| {
        let unit = b.unit_mut(id);
        (unit.back, unit.left) = (back, left);
        b.mount_point(id, MountKind::HIT)
    };
    let [right, left] = [false, true].map(|left| at(&mut b, false, left));
    assert_eq!([right, left].map(|[at, ..]| round4(at - x)), [-0.03, 0.03]);
    // Hers alone lies off the plane of the graphic, 0.0963 behind it, which a turn of 180° about y
    // brings before it (26B0C94-B8). The camera sees it lower by 0.026 then.
    assert_eq!(
        [0, 1].map(|i| round4([right, left][i][1] - right[1])),
        [0., -0.026]
    );
    // On her tile those 2 ulp are rounded away, so here the two points lie further apart.
    // Stopping alone keeps the baked point (2705910). Exercise the static body before the first clip.
    let unit = b.unit_mut(id);
    unit.playback = None;
    unit.mount_sample = None;
    unit.body.as_mut().unwrap().mounts[1] = Some([[0., 1., 0.], [0., 2., 0.]]);
    let [front, back] = [false, true].map(|back| at(&mut b, back, false));
    assert!(back[1] > front[1] + 0.1);
}

fn found(b: &BattleController, uid: u32) -> InstanceId {
    let mut units = b.units().map(|(id, _)| id);
    units.find(|&id| b.instance_uid(id) == uid).unwrap()
}

/// What the shots 91 and, at F1433, 96 aim at (aim56 of 95-p56d battle 2). Specter turns under a
/// shot too (12, battle 0): her point is in the axis but for the roll of her skin.
#[test]
fn a_shot_follows_its_target_through_a_turn() {
    let (mut b, id) = turning(1311);
    for (frame, point) in [
        (1312, [0x407e_147b, 0x400e_09ba, 0xbf03_1812_u32]),
        (1313, [0x407d_0435, 0x400d_d88a, 0xbf04_6cd8]),
        (1314, [0x407c_7014, 0x400d_571a, 0xbf07_ed9c]),
        (1315, [0x4080_20c5, 0x400d_34bc, 0xbf08_dbb9]),
        (1316, [0x4080_51f4, 0x400c_ac99, 0xbf0c_8ae9]),
        (1317, [0x4080_d364, 0x400c_6288, 0xbf0e_8c0a]),
        (1433, [0x4080_f5c3, 0x400c_5fbe, 0xbf0e_9f60]),
    ] {
        while b.fixed_frame_cnt() < frame {
            b.on_tick(|_, _| {});
        }
        assert_eq!(
            b.mount_point(id, MountKind::HIT).map(f32::to_bits),
            point,
            "{frame}"
        );
    }
    let mut b = captured_battle(
        7,
        "stage main_04-02
run seed=78182649
member 2147483801 char_143_ghost 1 1 0 0 1 1
op 413ffff4 0 2147483801 4 7 3
op 422d554a 2 2147483801 4 7 0
",
    );
    for (frame, z) in [(1391, 0xbe7f_97d0_u32), (1392, 0xbe7f_97d1)] {
        while b.fixed_frame_cnt() < frame {
            b.on_tick(|_, _| {});
        }
        assert_eq!(
            b.mount_point(found(&b, 12), MountKind::HIT)[2].to_bits(),
            z,
            "{frame}"
        );
    }
}

/// The first P3 sample after launch, checking the clip playing at the end of the launch frame.
fn first_flight(b: &mut BattleController, frame: u32, uid: u32, clip: &str) -> (u32, u32) {
    use super::skill_tests::run_to;
    use crate::engine::Phase;
    use crate::trace::Event;
    run_to(b, frame - 1);
    let source = b.trace().unwrap().iter().rev().find_map(|r| match r.event {
        Event::Launch {
            uid: shot, source, ..
        } if r.frame == frame - 1 && shot == uid => Some(source),
        _ => None,
    });
    let unit = b.unit(found(b, source.unwrap()));
    let play = unit.playback.as_ref().unwrap();
    assert_eq!(&*play.face.name, clip);
    assert!(!unit.pose().back);
    run_to(b, frame);
    b.trace()
        .unwrap()
        .iter()
        .rev()
        .find_map(|r| match r.event {
            Event::Fly {
                uid: shot,
                position,
                ..
            } if r.frame == frame && r.phase == Some(Phase::ObjectFixedUpdate) && shot == uid => {
                Some(position)
            }
            _ => None,
        })
        .unwrap()
}

// 120-r1b.3: the first officer walks vertically and shoots before turning sideways.
#[test]
fn the_shown_side_of_a_new_enemy_is_not_its_first_face_front() {
    let mut b = captured_battle(
        100,
        "stage main_08-03
run seed=78182649
member 2147483864 char_149_scave 2 70 0 5 0 7
member 2147483869 char_133_mm 2 70 0 5 1 7
op 3f7ffff0 0 2147483864 1 2 1
op 412ffff5 0 2147483869 1 1 1
",
    );
    let point = first_flight(&mut b, 580, 118, "Attack");
    let id = found(&b, 101);
    assert!(b.unit(id).left);
    b.face_front(id, false);
    assert!(b.unit(id).face_to.0 < 0.);
    let pose = b.unit(id).pose();
    assert!(pose.left && pose.turn.is_none());
    assert_eq!(point, (0x4104_aace, 0x405f_5dcc));
}

// 120-cla.3: Loop's zero-time marker is checked after the first blended sample, before P7 launches.
#[test]
fn spine_mix_moves_the_first_lasso_before_the_attack_marker() {
    let mut b = captured_battle(
        100,
        "stage main_04-08
run seed=78182649
member 2147483825 char_017_huang 2 90 0 5 0 10
member 2147483826 char_4011_lessng 2 90 0 5 0 10
member 2147483827 char_1031_slent2 2 90 0 5 1 10
member 2147483828 char_4234_pedro 2 80 0 5 1 10
member 2147483829 char_265_sophia 2 80 0 5 1 10
member 2147483823 char_4172_xingzh 2 80 0 5 1 10
member 2147483830 char_194_leto 2 80 0 5 0 10
op 416ffff1 0 2147483825 3 2 1
op 420ffff7 0 2147483826 4 2 1
op 424bfff3 0 2147483827 5 2 2
op 4279fff0 2 2147483827 5 2 0
op 4285fff8 0 2147483828 4 4 1
op 428efff7 2 2147483828 4 4 0
op 42a9fff5 0 2147483829 3 1 1
",
    );
    let point = first_flight(&mut b, 2874, 158, "Skill_Loop");
    assert_eq!(point, (0x40b1_fbe7, 0x405d_8fc5));
}

// 120-r2a.5: the two skeletons have zero crossfade, not zero explicit transitions.
#[test]
fn spine_mix_zero_keeps_the_ranged_mode_marker_and_launch() {
    let mut b = captured_battle(
        100,
        "stage wk_armor_2
run seed=78182649
member 2147483847 char_479_sleach 2 90 0 0 0 7
member 2147483848 char_493_firwhl 2 80 0 0 1 7
member 2147483849 char_271_spikes 2 70 50 0 1 7 uniequip_002_spikes 3
op 403ffff4 0 2147483847 2 3 1
op 41c9ddd1 2 2147483847 2 3 0
op 41effff1 0 2147483848 1 3 1
op 423ffff4 0 2147483849 1 2 1
op 424ffff3 1 2147483849 1 2 0
op 426ceee0 2 2147483848 1 3 0
",
    );
    super::skill_tests::run_to(&mut b, 1787);
    b.game().unwrap().checked_result().unwrap();
    let point = first_flight(&mut b, 1803, 126, "Skill_2_Loop");
    assert_eq!(point, (0x406a_f4f1, 0x3f9b_404f));
}

#[test]
fn spine_mix_explicit_zero_skips_a_nonzero_default_on_the_first_pose() {
    let (mut b, a, _) = super::projectile_rule_tests::field(arrow("test", 1., 5.));
    let id = b.ability_owner(&a);
    b.unit_mut(id).clips = Shipped::clips("char_010_chen");
    b.unit_mut(id).playback = None;
    let mut direct = b.clone();
    let point = |b: &BattleController| b.mount_point(id, MountKind(5));
    b.play_at_speed(id, "Skill_3", 1.).unwrap();
    b.tick_animation(id, 0.4);
    let old = point(&b);
    for battle in [&mut b, &mut direct] {
        battle.play_at_speed(id, "Skill_3_End", 1.).unwrap();
        battle.tick_animation(id, battle.delta_play_time());
    }
    assert_ne!(point(&b), old);
    assert_eq!(point(&b), point(&direct));
}

#[test]
fn spine_mix_uses_the_last_applied_clip_then_expires_on_the_seventh_step() {
    let (mut b, a, _) = super::projectile_rule_tests::field(arrow("test", 1., 5.));
    let id = b.ability_owner(&a);
    b.unit_mut(id).clips = Shipped::clips("enemy_1022_dmage");
    b.unit_mut(id).playback = None;
    let dt = b.delta_play_time();
    let point = |b: &BattleController| b.mount_point(id, MountKind(2));
    b.play_at_speed(id, "Skill_Begin", 1.).unwrap();
    b.tick_animation(id, 0.4);
    let mut interrupted = b.clone();
    interrupted.play_at_speed(id, "Idle", 1.).unwrap();
    let mut direct = b.clone();
    direct.unit_mut(id).playback = None;
    for battle in [&mut b, &mut interrupted, &mut direct] {
        battle.play_at_speed(id, "Skill_Loop", 1.).unwrap();
    }
    for step in 1..=7 {
        for battle in [&mut b, &mut interrupted, &mut direct] {
            battle.tick_animation(id, dt);
        }
        assert_eq!(point(&b), point(&interrupted));
        assert_eq!(point(&b) == point(&direct), step == 7);
    }
}

// 120-r2a.6: P7 starts the loop and launches before P9 can move the muzzle off the start clip.
#[test]
fn a_channel_launch_uses_the_last_muzzle_update_before_the_loop() {
    let mut b = captured_battle(
        100,
        "stage main_09-11
run seed=78182649
member 2147483854 char_130_doberm 2 70 0 0 0 7
member 2147483815 char_147_shining 2 90 0 0 1 7
member 2147483817 char_136_hsguma 2 90 0 0 1 7
member 2147483840 char_265_sophia 2 80 0 0 0 7
member 2147483834 char_402_tuye 2 80 0 0 0 7
op 3ffffff0 0 2147483854 5 6 3
op 417ffff0 0 2147483815 4 8 3
op 421bfff6 0 2147483817 4 7 3
op 4263fff2 0 2147483840 5 7 3
op 429bfff6 0 2147483834 3 8 3
",
    );
    let point = first_flight(&mut b, 2454, 129, "Skill_Front_Loop");
    assert_eq!(point, (0x40ad_5810, 0x4092_f909));
}

#[test]
fn an_attack_event_launches_from_the_fresh_muzzle_and_default_refreshes_at_once() {
    use crate::engine::{Listener, UnitEvent};

    let shot = arrow("test", 1., 5.);
    let (mut b, a, [target, ..]) = super::projectile_rule_tests::field(shot.clone());
    let id = b.ability_owner(&a);
    b.unit_mut(id).clips = Shipped::clips("token_10036_lasher_mcbird");
    let muzzle = |b: &BattleController| b.mount_point(id, MountKind(2)).map(round4);
    b.play_at_speed(id, "Idle", 1.).unwrap();
    b.tick_animation(id, b.delta_play_time());
    let initial = muzzle(&b);
    let launch: Listener = Arc::new(move |b, _| {
        fire(b, &a, &shot, target);
    });
    b.unit_mut(id)
        .events
        .listen(UnitEvent::Attack, true, &launch);
    let duration = b.play_at_speed(id, "Attack", 1.).unwrap();
    assert_eq!(muzzle(&b), initial);
    b.tick_animation(id, duration);
    let fired = b.projectile_ids().pop().unwrap();
    assert_ne!(muzzle(&b), initial);
    assert_eq!(b.shot(fired).position, muzzle(&b));
    assert_eq!(b.play_at_speed(id, "Default", 1.), Some(0.));
    assert_eq!(muzzle(&b), initial);
}

#[test]
fn a_front_intro_delays_the_attack_but_a_turn_resumes_the_back_track() {
    use super::modifier_tests::brought;
    use crate::engine::UnitEvent;
    for key in [
        "char_225_haak",
        "char_4219_yukari",
        "char_2012_typhon",
        "char_4125_rdoc",
    ] {
        let (mut b, id) = super::ability_component_tests::owner();
        b.unit_mut(id).clips = Shipped::clips(key);
        b.unit_mut(id).playback = None;
        b.face_to(id, (0., 1.), true, false);
        b.play_at_speed(id, "Idle", 1.).unwrap();
        b.tick_animation(id, 0.125);
        b.face_front(id, true);
        let events = brought(&mut b, id, &[UnitEvent::Attack]);
        let target = "Attack_Down_Loop";
        let length = b.clip_time(id, target).unwrap().0;
        assert_eq!(b.play_at_speed(id, target, 1.), Some(length));
        let play = b.unit(id).playback.as_ref().unwrap();
        assert_eq!(&*play.face.name, "Attack_Down_Begin", "{key}");
        let intro = play.face.duration;
        let check_turn = |mut turn: BattleController| {
            turn.face_to(id, (0., 1.), true, false);
            assert!(turn.game().unwrap().checked_result().is_ok());
            let play = turn.unit(id).playback.as_ref().unwrap();
            assert_eq!((play.spine_name(), play.elapsed), ("Idle", 0.125), "{key}");
            assert!(play.queued.is_none() && play.handoff_from.is_none());
        };
        check_turn(b.clone());
        b.tick_animation(id, intro);
        let play = b.unit(id).playback.as_ref().unwrap();
        assert_eq!(&*play.face.name, target);
        assert_eq!(play.elapsed, 0.);
        assert!(events.lock().unwrap().is_empty());
        b.tick_animation(id, play.face.markers[0].0 + 0.001);
        assert_eq!(events.lock().unwrap().len(), 1);
        b.play_at_speed(id, "Idle", 1.).unwrap();
        let play = b.unit(id).playback.as_ref().unwrap();
        assert_eq!(&*play.face.name, "Attack_Down_End");
        check_turn(b.clone());
        b.tick_animation(id, play.face.duration);
        check_turn(b);
    }
}

/// 26A5198, 26B8408: neither a turn nor stopping the front clears the hidden back track.
#[test]
fn a_hidden_skeleton_keeps_its_queued_idle_and_survives_stop_on_the_other_face() {
    for key in ["char_4125_rdoc", "char_4219_yukari"] {
        let (mut b, id) = super::ability_component_tests::owner();
        b.unit_mut(id).clips = Shipped::clips(key);
        b.unit_mut(id).playback = None;
        let name = |b: &BattleController| {
            b.unit(id)
                .playback
                .as_ref()
                .unwrap()
                .spine_name()
                .to_owned()
        };
        let settle = |b: &mut BattleController| {
            b.tick_animation(id, 0.5);
            b.tick_animation(id, 0.02);
        };
        b.face_to(id, (0., 1.), true, false);
        b.play_at_speed(id, "Idle", 1.).unwrap();
        for stopped in [false, true] {
            let mut b = b.clone();
            if !stopped {
                b.play_at_speed(id, "Attack_Loop", 1.).unwrap();
                settle(&mut b);
                b.play_at_speed(id, "Idle", 1.).unwrap();
                assert_eq!(name(&b), "Attack_End");
            }
            b.face_front(id, true);
            b.play_at_speed(id, "Attack_Down_Loop", 1.).unwrap();
            if stopped {
                let (clip, speed) = b.unit_mut(id).stop_animation().unwrap();
                b.play_at_speed(id, &clip, speed).unwrap();
            }
            settle(&mut b);
            b.play_at_speed(id, "Idle", 1.).unwrap();
            assert_eq!(name(&b), "Attack_Down_End");
            b.face_to(id, (0., 1.), true, false);
            assert_eq!(name(&b), if stopped { "Idle" } else { "Attack_End" });
            if !stopped {
                let mut early = b.clone();
                early.tick_animation(id, 0.083);
                assert_eq!(name(&early), "Attack_End");
                early.face_front(id, true);
                assert_eq!(name(&early), "Idle");
                assert_eq!(early.unit(id).playback.as_ref().unwrap().elapsed, 0.);
                early.play_at_speed(id, "Attack_Down_Loop", 1.).unwrap();
                assert_eq!(name(&early), "Attack_Down_Begin");
            }
            settle(&mut b);
            assert_eq!(name(&b), "Idle");
            b.face_front(id, true);
            assert_eq!(name(&b), "Idle");
            b.play_at_speed(id, "Attack_Down_Loop", 1.).unwrap();
            assert_eq!(name(&b), "Attack_Down_Begin");
        }
    }
}

#[test]
fn a_turn_to_a_cached_queued_attack_does_not_repeat_its_marker() {
    use super::modifier_tests::brought;
    use crate::engine::UnitEvent;
    let (mut b, id) = super::ability_component_tests::owner();
    b.unit_mut(id).clips = Shipped::clips("char_4219_yukari");
    b.unit_mut(id).playback = None;
    b.face_to(id, (0., 1.), true, false);
    b.play_at_speed(id, "Attack_Loop", 1.).unwrap();
    b.tick_animation(id, 0.125);
    b.face_front(id, true);
    b.play_at_speed(id, "Default", 1.).unwrap();
    b.play_at_speed(id, "Idle", 1.).unwrap();
    b.play_at_speed(id, "Attack_Loop", 1.).unwrap();
    assert_eq!(
        b.unit(id).playback.as_ref().unwrap().spine_name(),
        "Attack_Begin"
    );
    let events = brought(&mut b, id, &[UnitEvent::Attack]);
    b.face_to(id, (0., 1.), true, false);
    b.tick_animation(id, 0.125);
    assert!(events.lock().unwrap().is_empty());
}

#[test]
fn the_handoff_tick_still_has_the_intro_on_the_skeleton() {
    let (mut b, id) = super::ability_component_tests::owner();
    b.unit_mut(id).clips = Shipped::clips("char_2012_typhon");
    b.face_to(id, (0., -1.), true, false);
    b.play_at_speed(id, "Idle", 1.).unwrap();
    b.play_at_speed(id, "Attack_Loop", 1.).unwrap();
    let intro = &b.unit(id).playback.as_ref().unwrap().face;
    assert_eq!(&*intro.name, "Attack_Begin");
    b.tick_animation(id, intro.duration + 0.01);
    let mut turned = b.clone();
    let mut later = b.clone();
    later.tick_animation(id, b.delta_play_time());
    for (battle, expected) in [(&mut b, "Idle"), (&mut later, "Attack_End")] {
        battle.play_at_speed(id, "Idle", 1.).unwrap();
        assert_eq!(
            &*battle.unit(id).playback.as_ref().unwrap().face.name,
            expected
        );
    }
    turned.face_to(id, (0., 1.), true, false);
    assert_eq!(turned.unit(id).playback.as_ref().unwrap().elapsed, 0.);
}

#[test]
fn a_transition_queues_by_raw_name_even_when_the_key_differs() {
    for (key, to, via) in [
        ("enemy_10124_uashld", "Move", "Move_Begin"),
        ("char_4134_cetsyr", "Stun", "Stun_Begin"),
        ("char_4193_lemuen", "Idle", "Attack_Down_End"),
    ] {
        let (mut b, id) = super::ability_component_tests::owner();
        b.unit_mut(id).clips = Shipped::clips(key);
        let from = if to == "Idle" {
            "Attack_Down_Loop"
        } else {
            "Idle"
        };
        b.play_at_speed(id, from, 1.).unwrap();
        b.play_at_speed(id, to, 1.).unwrap();
        let play = b.unit(id).playback.as_ref().unwrap();
        assert_eq!(&*play.face.name, via, "{key}");
        let name = play.queued.as_ref().unwrap().faces[0]
            .as_ref()
            .unwrap()
            .name
            .clone();
        b.tick_animation(id, play.face.duration);
        assert_eq!(b.unit(id).playback.as_ref().unwrap().face.name, name);
    }
}

#[test]
fn a_queued_crossfade_shortens_the_intro_but_only_its_entry_blends_mounts() {
    let (mut b, id) = super::ability_component_tests::owner();
    b.unit_mut(id).clips = Shipped::clips("char_1012_skadi2");
    b.play_at_speed(id, "Idle", 1.).unwrap();
    b.tick_animation(id, 0.25);
    b.play_at_speed(id, "Stun", 1.).unwrap();
    b.tick_animation(id, 0.0625);
    let unit = b.unit(id);
    assert_eq!(&*unit.playback.as_ref().unwrap().face.name, "Stun_Begin");
    assert!(unit.mount_sample.as_ref().unwrap().from.is_some());
    b.tick_animation(id, 0.8125);
    assert!(b.unit(id).playback.as_ref().unwrap().queued.is_some());
    // 1.0 - 0.1: cross the queue delay before the end of the intro.
    b.tick_animation(id, 0.0625);
    let unit = b.unit(id);
    let play = unit.playback.as_ref().unwrap();
    assert_eq!(&*play.face.name, "Stun");
    assert_eq!(play.elapsed, 0.9375 - 0.9);
    assert_eq!(unit.mount_sample.as_ref().unwrap().time, 0.9375);
    b.tick_animation(id, 0.03125);
    let sample = b.unit(id).mount_sample.as_ref().unwrap();
    assert!(sample.from.is_none());
    assert_eq!(sample.time, 0.03125);
}

#[test]
fn a_queued_muzzle_changes_on_face_sync_or_the_next_tick_not_at_handoff() {
    let (mut b, id) = super::ability_component_tests::owner();
    b.unit_mut(id).clips = Shipped::clips("char_4051_akkord");
    let muzzle = |b: &BattleController| b.mount_point(id, MountKind(2));
    b.play_at_speed(id, "Idle", 1.).unwrap();
    b.play_at_speed(id, "Skill_2_Loop", 1.).unwrap();
    let half = b.clip_time(id, "Skill_2_Begin").unwrap().0 / 2.;
    b.tick_animation(id, half);
    let intro = muzzle(&b);
    let mut skipped = b.clone();
    skipped.face_to(id, (0., 1.), true, false);
    assert!(skipped.unit(id).pose().back);
    b.tick_animation(id, half);
    assert!(b.unit(id).playback.as_ref().unwrap().handoff_from.is_some());
    assert_eq!(muzzle(&b), intro);
    let mut turned = b.clone();
    turned.face_to(id, (0., 1.), true, false);
    let synced = muzzle(&turned);
    turned.tick_animation(id, 0.);
    assert_eq!(muzzle(&turned), synced);
    // Skipping the intro samples the same first frame on the back (26B42E8, 26B4448).
    assert_eq!(muzzle(&skipped), synced);
    skipped.tick_animation(id, 0.);
    assert_eq!(muzzle(&skipped), synced);
    b.tick_animation(id, b.delta_play_time());
    assert_ne!(muzzle(&b), intro);
}

#[test]
fn replaying_a_loop_keeps_the_track_and_past_markers_even_from_a_callback() {
    use crate::engine::{Listener, UnitEvent};
    use crate::entity::Marker;
    let (mut b, a, _) = super::projectile_rule_tests::field(arrow("test", 1., 5.));
    let id = b.ability_owner(&a);
    let mut clips = Shipped::clips("enemy_1156_hymhr");
    let clip = Arc::make_mut(Arc::make_mut(&mut clips).0.get_mut("Move").unwrap());
    assert!(clip.looping);
    for face in clip.faces.iter_mut().flatten() {
        Arc::make_mut(face).markers = [(0.01, Marker::Start), (0.05, Marker::End)].into();
    }
    b.unit_mut(id).clips = clips;
    b.unit_mut(id).playback = None;
    b.play_at_speed(id, "Move", 1.).unwrap();
    let dt = b.delta_play_time();
    b.tick_animation(id, dt);
    let applied = b.unit(id).playback.as_ref().unwrap().elapsed;
    let mut direct = b.clone();
    let mut repeated = b.clone();
    let replay: Listener = Arc::new(move |b, _| {
        b.play_at_speed(id, "Move", 1.).unwrap();
    });
    repeated
        .unit_mut(id)
        .events
        .listen(UnitEvent::AnimationEnd, true, &replay);
    repeated.tick_animation(id, dt);
    assert_eq!(
        repeated.unit(id).playback.as_ref().unwrap().elapsed,
        applied
    );
    let again = a.clone();
    let replay: Listener = Arc::new(move |b, _| b.play_ability_clip(&again, "Move", 2.));
    b.unit_mut(id)
        .events
        .listen(UnitEvent::AnimationEnd, true, &replay);
    b.tick_animation(id, dt);
    let play = b.unit(id).playback.as_ref().unwrap();
    assert_eq!(play.by.as_ref(), Some(&a));
    assert_eq!((play.elapsed, play.loop_time), (applied, applied));
    assert_eq!((play.speed, play.next), (2., 2));
    b.play_at_speed(id, "Move", 2.).unwrap();
    b.tick_animation(id, dt);
    for _ in 0..4 {
        direct.tick_animation(id, dt);
    }
    assert!(b.unit(id).mount_sample.as_ref().unwrap().from.is_none());
    assert_eq!(
        b.mount_point(id, MountKind(2)),
        direct.mount_point(id, MountKind(2))
    );
}

#[test]
fn a_zero_length_state_pose_is_not_a_missing_clip() {
    use crate::entity::Character;
    let (mut b, id) = super::ability_component_tests::owner();
    b.unit_mut(id).clips = Shipped::clips("trap_049_candle");
    b.request_state(id, Character::BORN);
    assert_eq!(b.character(id).state(), Character::BORN);
    assert_eq!(&*b.unit(id).playback.as_ref().unwrap().face.name, "Start");
    b.tick_state(id, b.delta_play_time_fp());
    assert_eq!(b.character(id).state(), Character::IDLE);
    b.unit_mut(id).clips = Shipped::clips("token_10012_rosmon_shield");
    b.request_state(id, Character::STUN);
    let face = &b.unit(id).playback.as_ref().unwrap().face;
    assert_eq!((&*face.name, face.duration), ("Idle", 0.));
}

#[test]
fn a_face_sync_checks_markers_since_the_previous_application_immediately() {
    use super::modifier_tests::brought;
    use crate::engine::UnitEvent;
    for (last, count) in [(0.39, 1), (0.41, 0)] {
        let (mut b, id) = super::ability_component_tests::owner();
        b.unit_mut(id).clips = Shipped::clips("char_241_panda");
        b.face_to(id, (0., -1.), true, false);
        b.play_at_speed(id, "Attack", 1.).unwrap();
        let events = brought(&mut b, id, &[UnitEvent::Attack]);
        b.tick_animation(id, last);
        b.tick_animation(id, 0.43 - last);
        assert!(events.lock().unwrap().is_empty());
        // Front 0.46667, back 0.4. Only a crossing of the latter counts.
        b.face_to(id, (0., 1.), true, false);
        assert_eq!(events.lock().unwrap().len(), count);
        b.tick_animation(id, 0.1);
        assert_eq!(events.lock().unwrap().len(), count);
    }
}

#[test]
fn a_loop_turn_rearms_the_first_attack_when_sync_wraps_to_zero() {
    let (mut b, id) = super::ability_component_tests::owner();
    b.unit_mut(id).clips = Shipped::clips("char_449_glider");
    b.face_to(id, (0., -1.), true, false);
    b.play_at_speed(id, "skill_2_Loop", 1.).unwrap();
    let events = super::modifier_tests::brought(&mut b, id, &[crate::engine::UnitEvent::Attack]);
    for _ in 0..45 {
        b.tick_animation(id, b.delta_play_time());
    }
    assert_eq!(events.lock().unwrap().len(), 2);
    b.face_to(id, (0., 1.), true, false);
    assert_eq!(b.unit(id).playback.as_ref().unwrap().elapsed, 0.);
    b.tick_animation(id, 0.32);
    assert_eq!(events.lock().unwrap().len(), 2);
    b.tick_animation(id, 0.02);
    assert_eq!(events.lock().unwrap().len(), 3);
}

#[test]
fn a_loop_turn_that_wraps_finishes_the_destination_attack_timeline_first() {
    use super::modifier_tests::brought;
    use crate::engine::UnitEvent;
    let (mut b, id) = super::ability_component_tests::owner();
    b.unit_mut(id).clips = Shipped::clips("char_391_rosmon");
    b.face_to(id, (0., -1.), true, false);
    b.play_at_speed(id, "Skill_3_Loop", 1.).unwrap();
    let events = brought(&mut b, id, &[UnitEvent::Attack]);
    b.tick_animation(id, 0.02);
    b.tick_animation(id, 0.02);
    assert_eq!(events.lock().unwrap().len(), 1);
    // Front 4s -> back 1s: 0.01 < animationLast 0.02 < attack 0.03333.
    b.face_to(id, (0., 1.), true, false);
    assert_eq!(events.lock().unwrap().len(), 2);
    b.tick_animation(id, 0.03);
    assert_eq!(events.lock().unwrap().len(), 3);

    // Only the destination still has an OnAttack to finish.
    let (mut b, id) = super::ability_component_tests::owner();
    let mut clips = Shipped::clips("char_391_rosmon");
    let clip = Arc::make_mut(Arc::make_mut(&mut clips).0.get_mut("Skill_3_Loop").unwrap());
    Arc::make_mut(clip.faces[0].as_mut().unwrap()).markers = Arc::default();
    b.unit_mut(id).clips = clips;
    b.face_to(id, (0., -1.), true, false);
    b.play_at_speed(id, "Skill_3_Loop", 1.).unwrap();
    b.tick_animation(id, 0.02);
    b.tick_animation(id, 0.02);
    let events = brought(&mut b, id, &[UnitEvent::Attack]);
    b.face_to(id, (0., 1.), true, false);
    assert_eq!(events.lock().unwrap().len(), 1);
}

#[test]
fn a_turn_syncs_the_unwrapped_loop_track_before_clamping() {
    let (mut b, id) = super::ability_component_tests::owner();
    b.unit_mut(id).clips = Shipped::clips("char_010_chen");
    b.unit_mut(id).playback = None;
    b.face_to(id, (0., -1.), true, false);
    let duration = b.play_at_speed(id, "Idle", 1.).unwrap();
    b.tick_animation(id, duration + 0.125);
    let sample = |b: &BattleController| b.unit(id).mount_sample.as_ref().unwrap().time;
    assert_eq!(sample(&b), 0.125);
    b.face_to(id, (0., 1.), true, false);
    assert_eq!(sample(&b), 1.);
}

#[test]
fn turning_back_to_the_same_loop_does_not_mix_it_with_itself() {
    let (mut b, id) = super::ability_component_tests::owner();
    b.unit_mut(id).clips = Shipped::clips("char_010_chen");
    b.unit_mut(id).playback = None;
    b.face_to(id, (0., -1.), true, false);
    b.play_at_speed(id, "Idle", 1.).unwrap();
    b.tick_animation(id, b.delta_play_time());
    let front = b.unit(id).playback.as_ref().unwrap().face.clone();
    b.face_to(id, (0., 1.), true, false);
    assert!(!Arc::ptr_eq(
        &b.unit(id).playback.as_ref().unwrap().face,
        &front
    ));
    b.face_to(id, (0., -1.), true, false);
    let p = b.unit(id).playback.as_ref().unwrap();
    assert!(p.clip.looping && Arc::ptr_eq(&p.face, &front));
    assert!(b.unit(id).mount_sample.as_ref().unwrap().from.is_none());
}

#[test]
fn a_loop_checks_the_wrapped_clock_before_firing_attack_markers() {
    use crate::engine::{Listener, UnitEvent};
    use std::sync::atomic::{AtomicU32, Ordering};
    let (mut b, id) = super::ability_component_tests::owner();
    b.unit_mut(id).clips = Shipped::clips("char_134_ifrit");
    b.unit_mut(id).playback = None;
    b.face_to(id, (0., -1.), true, false);
    let count = Arc::new(AtomicU32::default());
    let seen = count.clone();
    let attack: Listener = Arc::new(move |_, _| {
        seen.fetch_add(1, Ordering::Relaxed);
    });
    b.unit_mut(id)
        .events
        .listen(UnitEvent::Attack, false, &attack);
    // The second OnAttack is at the exact end, which the wrapped clock never passes.
    b.play_at_speed(id, "Skill_Down_2_Loop", 1.).unwrap();
    for _ in 0..1800 {
        b.tick_animation(id, b.delta_play_time());
    }
    assert_eq!(count.load(Ordering::Relaxed), 150);
}

#[test]
fn a_looping_muzzle_wraps_at_equality_and_survives_a_skipped_default_and_stop() {
    let (mut b, id) = super::ability_component_tests::owner();
    b.unit_mut(id).clips = Shipped::clips("enemy_1173_duspfr");
    let muzzle = |b: &BattleController| b.mount_point(id, MountKind(2));
    let duration = b.play_at_speed(id, "Move", 1.).unwrap();
    b.tick_animation(id, 0.);
    let start = muzzle(&b);
    b.tick_animation(id, duration);
    assert_eq!(muzzle(&b), start);
    b.tick_animation(id, b.delta_play_time());
    let moved = muzzle(&b);
    assert_ne!(moved, start);
    assert_eq!(b.play_at_speed(id, "Default", 1.), Some(0.));
    assert_eq!(muzzle(&b), moved);
    let face = b.unit(id).playback.as_ref().unwrap().face.clone();
    b.stop_state(id);
    assert!(Arc::ptr_eq(
        &b.unit(id).playback.as_ref().unwrap().face,
        &face
    ));
    assert_eq!(muzzle(&b), moved);
    b.face_to(id, (1., 0.), true, false);
    assert_ne!(muzzle(&b), moved);
}

#[test]
fn stun_without_a_clip_stops_the_enemy_but_keeps_its_muzzle() {
    use super::side_tests::{advance_until, start};
    use crate::engine::EnemyState;

    let mut run = super::ability_tests::load("main_09-11", &[]);
    run.stage.waves[0].fragments[0].actions[0].key = Some("enemy_1173_duspfr".into());
    let mut b = start(run);
    advance_until(&mut b, |b| b.enemies().next().is_some());
    let id = b.enemies().next().unwrap().0;
    advance_until(&mut b, |b| b.enemy(id).state() == Some(EnemyState::Move));
    let muzzle = b.mount_point(id, MountKind(2));
    b.request_state(id, EnemyState::Stun as i32);
    assert_eq!(b.enemy(id).state(), Some(EnemyState::Stun));
    assert!(b.unit(id).playback.is_none());
    assert_eq!(b.mount_point(id, MountKind(2)), muzzle);
}

#[test]
fn a_queued_loop_ignores_the_intro_excess_until_a_turn_syncs_its_clock() {
    let (mut b, id) = super::ability_component_tests::owner();
    b.unit_mut(id).clips = Shipped::clips("char_4051_akkord");
    // SPECIAL_0 moves on both faces of Skill_2_Idle; its muzzle is fixed.
    let point = |b: &BattleController| b.mount_point(id, MountKind(5));
    let fresh = |b: &BattleController, time| {
        let mut copy = b.clone();
        copy.unit_mut(id).playback = None;
        copy.play_at_speed(id, "Skill_2_Idle", 1.).unwrap();
        copy.tick_animation(id, time);
        point(&copy)
    };
    b.play_at_speed(id, "Idle", 1.).unwrap();
    b.play_at_speed(id, "Skill_2_Idle", 1.).unwrap();
    let intro = b.clip_time(id, "Skill_2_Begin").unwrap().0;
    let dt = b.delta_play_time();
    b.tick_animation(id, intro + dt);
    let play = b.unit(id).playback.as_ref().unwrap();
    assert!(play.handoff_from.is_some() && play.elapsed > 0.);
    b.tick_animation(id, dt);
    assert_eq!(point(&b), fresh(&b, dt));

    b.face_to(id, (0., 1.), true, false);
    let synced = b.unit(id).playback.as_ref().unwrap().elapsed;
    b.tick_animation(id, dt);
    assert_eq!(point(&b), fresh(&b, synced + dt));
}

#[test]
fn a_front_only_attack_and_a_two_face_attack_use_their_own_muzzles() {
    // 120-r2b:3, seq 343679 and 345278. Same shooter and target, different directions.
    let mut b = captured_battle(
        337,
        "stage main_04-02
run seed=78182649
member 2147483881 char_4109_baslin 2 80 0 0 0 7
member 2147483870 char_136_hsguma 2 90 0 0 1 7
member 2147483882 char_135_halo 2 80 0 0 1 7
member 2147483883 char_431_ashlok 2 80 0 0 0 7
member 2147483869 char_108_silent 2 80 50 0 1 7 uniequip_002_silent 3
member 2147483884 char_194_leto 2 80 50 0 0 7 uniequip_002_leto 3
op 413ffff4 0 2147483881 5 6 3
op 420bfff7 0 2147483870 4 8 3
op 4289fff7 0 2147483882 4 6 0
op 42bffff4 0 2147483883 4 4 0
op 42c4776b 2 2147483882 4 6 0
op 42e5fff2 0 2147483869 5 8 3
op 42fc7768 2 2147483883 4 4 0
op 4305fff8 0 2147483884 3 7 3
",
    );
    let down = first_flight(&mut b, 4382, 469, "Attack_Down");
    let play = b.unit(found(&b, 446)).playback.as_ref().unwrap();
    assert!(play.clip.faces[1].is_none());
    assert!(play.clip.mounts[&MountKind(2)].faces[1].is_none());
    let normal = first_flight(&mut b, 4460, 476, "Attack");
    assert_eq!(normal, (0x40bf6944, 0x4041f55a));
    assert_eq!(down, (0x40c5212d, 0x401a7a10));
}

#[test]
fn a_front_only_attack_launches_from_its_muzzle_at_the_moving_target() {
    // 120-r2a:8, seq 1053264.
    let mut b = captured_battle(
        1477,
        "stage main_04-02
run seed=78182649
member 2147483823 char_496_wildmn 2 80 0 0 1 7
member 2147483852 char_431_ashlok 2 80 0 0 0 7
member 2147483819 char_230_savage 2 80 0 0 0 7
member 2147483845 char_108_silent 2 80 50 0 1 7 uniequip_002_silent 3
member 2147483838 char_358_lisa 2 90 50 0 0 7 uniequip_002_lisa 3
member 2147483857 char_194_leto 2 80 50 0 0 7 uniequip_002_leto 3
op 409ffff6 0 2147483823 1 2 3
op 41c9ddd1 2 2147483823 1 2 0
op 41fffff0 0 2147483852 4 8 3
op 4257fff2 0 2147483819 4 4 0
op 4278eedf 2 2147483852 4 8 0
op 4291fff7 0 2147483845 4 3 1
op 42b1fff5 0 2147483838 5 8 3
op 42b6776c 2 2147483823 1 2 0
op 42d7fff2 0 2147483857 3 7 3
",
    );
    let down = first_flight(&mut b, 3464, 1544, "Attack_Down");
    assert_eq!(down, (0x40c52f1b, 0x401a680a));
}

#[test]
fn a_holder_tween_starts_from_the_last_height_and_recycling_cancels_it() {
    use crate::engine::Fp;
    let (mut b, id) = super::ability_component_tests::owner();
    let root = b.root_position(id);
    let foot = |b: &BattleController| b.mount_point(id, MountKind(0));
    let [x, y, z] = foot(&b);
    b.set_graphic_holder_height(id, Fp::from(1), Fp::from(2));
    b.tick_tweens(Fp::from(1));
    assert_eq!(foot(&b), [x, y, z - 0.75]);
    let mut copy = b.clone();
    b.set_graphic_holder_height(id, Fp::from(0), Fp::from(2));
    for battle in [&mut b, &mut copy] {
        battle.tick_tweens(Fp::from(1));
    }
    assert_eq!(foot(&b), [x, y, z - 0.1875]);
    assert_eq!(foot(&copy), [x, y, z - 1.]);
    assert_eq!(b.root_position(id), root);
    b.recycle_unit(id);
    assert!(b.unit(id).holder_tween.is_none());
    let reset = b.unit(id).holder_position;
    b.tick_tweens(Fp::from(1));
    assert_eq!(b.unit(id).holder_position, reset);
}

#[test]
fn a_holder_offset_does_not_replace_an_enemys_spine_or_root_height() {
    use crate::engine::Fp;
    let (mut b, id) = super::push_tests::hound();
    let root = b.root_position(id);
    let spine = b.enemy(id).height.spine;
    let [x, y, z] = b.mount_point(id, MountKind(1));
    b.set_graphic_holder_height(id, Fp::from(1), Fp::from(0));
    let [u, v, raised] = b.mount_point(id, MountKind(1));
    assert_eq!([u, v], [x, y]);
    assert!(raised < z);
    b.set_graphic_holder_height(id, Fp::from(0), Fp::from(0));
    assert_eq!(b.mount_point(id, MountKind(1)), [x, y, z]);
    assert_eq!(b.enemy(id).height.spine, spine);
    assert_eq!(b.root_position(id), root);
}

#[test]
fn a_holder_height_node_moves_the_muzzle_but_not_the_unit_or_ground() {
    use super::{
        buff_service_tests::alone,
        node_tests::{run, shipped_act},
    };
    use crate::engine::Fp;
    let (mut b, id) = turning(1311);
    let uid = b.put(id, None, alone("flight"));
    let rise = shipped_act("ctrail_height_ctrl[tween]", "ModifyGraphicHolderHeight")
        .with("height_offset", 1.)
        .with("height_duration", 2.);
    let root = b.root_position(id);
    let ground = b.mount_point(id, MountKind::GROUND);
    let muzzle = |b: &BattleController| b.mount_point(id, MountKind(2));
    let [x, y, z] = muzzle(&b);
    assert!(run(&mut b, id, uid, &[rise]));
    b.tick_tweens(Fp::from(1));
    assert_eq!(muzzle(&b), [x, y, z - 0.75]);
    let land = shipped_act("ctrail_height_ctrl[finish]", "ModifyGraphicHolderHeight");
    assert!(run(&mut b, id, uid, &[land]));
    assert_eq!(muzzle(&b), [x, y, z]);
    assert_eq!(b.root_position(id), root);
    assert_eq!(b.mount_point(id, MountKind::GROUND), ground);
}

#[test]
fn a_muzzle_turns_and_a_point_in_the_axis_stays() {
    let (mut b, id) = turning(1314);
    let target = b.enemies().next().unwrap().0;
    let slot = b.channel(id, Channel::Attack).unwrap();
    let key = b.anim_key(&slot).unwrap();
    b.play_ability_clip(&slot, &key, 1.);
    b.tick_animation(id, 0.5); // 27039E8: advancing the cursor alone does not move the muzzle.
    let playback = b.unit(id).playback.as_ref().unwrap();
    let muzzle = &playback.clip.mounts[&MountKind(2)];
    let root = b.root_position(id)[0];
    // She stands almost edge-on.
    let pose = b.unit(id).pose();
    let still = Pose { turn: None, ..pose };
    let muzzle_x = |pose| muzzle.point(0.5, pose, false).unwrap()[0];
    assert!(muzzle_x(still).abs() > 0.16 && muzzle_x(pose).abs() < 0.01);
    let expected = muzzle_x(pose) + root;
    let shot = fire(&mut b, &slot, &arrow("test", 1., 5.), target);
    assert!((b.shot(shot).position[0] - expected).abs() < 2e-4);
    // 57-refs battle 0: the slime 155 turns at F3332 under the arrow 166, whose aim it does not
    // change, for its point is in the axis.
    let mut b = captured_battle(12, MAIN_01_01);
    let mut turned = 0;
    while b.fixed_frame_cnt() < 3340 {
        b.on_tick(|_, _| {});
        if b.fixed_frame_cnt() < 3332 {
            continue;
        }
        let id = found(&b, 155);
        let body = b.unit(id).body.as_ref().unwrap();
        let pose = b.unit(id).pose();
        turned += u32::from(pose.turn.is_some());
        let still = Pose { turn: None, ..pose };
        let points = [pose, still].map(|pose| {
            let graphic = body.graphic.as_ref();
            graphic.unwrap().point(body.mounts[1].unwrap()[0], pose)
        });
        assert_eq!(points[0], points[1]);
    }
    assert_eq!(turned, 6);
}

/// The step of this frame on a copy with the target it had in that frame, before round4 hides low bits.
fn before_rounding(b: &mut BattleController, frame: u32, uid: u32) -> [u32; 3] {
    while b.fixed_frame_cnt() < frame - 1 {
        b.on_tick(|_, _| {});
    }
    let mut ids = b.projectile_ids().into_iter();
    let projectile = ids.find(|&id| b.instance_uid(id) == uid).unwrap();
    let index = b.shot(projectile).movement.unwrap();
    let me = PartRef { projectile, index };
    let mut old = b.clone();
    b.on_tick(|_, _| {});
    let target = b.shot_part::<Motion>(me).target;
    Paracurve::step_to(&mut old, me, target, &flight()).map(f32::to_bits)
}

#[test]
fn raised_left_arrow() {
    let mut b = captured_battle(274, MAIN_01_01);
    // 41-p51-b battle 2, F4086 and F4088, UID 479: rise and retimed descent.
    assert_eq!(
        before_rounding(&mut b, 4086, 479),
        [1084899907, 1068829025, 3208876400]
    );
    assert_eq!(
        before_rounding(&mut b, 4088, 479),
        [1084472800, 1065940993, 3205292191]
    );
}

#[test]
fn short_mocock_shot() {
    // 41-p51-b battle 2, F2687, UID 397: below the raise threshold, targeting a skin.
    assert_eq!(
        before_rounding(&mut captured_battle(274, MAIN_01_01), 2687, 397),
        [1084025522, 1079030772, 3197237101]
    );
}

#[test]
fn flipped_muzzle() {
    // 41-p51-b battle 2, F4595, UID 504: back face, left.
    assert_eq!(
        before_rounding(&mut captured_battle(274, MAIN_01_01), 4595, 504),
        [1084855828, 1075786062, 3208339801]
    );
}

#[test]
fn skin_roll() {
    // 19-sB battle 2, F387, UID 282: FaceSwitcher roll changes the launch point.
    let mut b = captured_battle(
        274,
        "stage main_01-09
run seed=78182649
member 2147483652 char_503_rang 0 1 0 0 -1 0
member 2147483667 char_501_durin 0 1 19 0 -1 0
op 3f7ffff0 0 2147483652 2 6 0
op 411ffff6 0 2147483667 2 5 0
",
    );
    assert_eq!(
        before_rounding(&mut b, 387, 282),
        [1085526252, 1076575917, 3209082410]
    );
}
