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

// F182 is the first flying sample of the F181 shell in battles 58 and 59.

fn found(b: &BattleController, uid: u32) -> InstanceId {
    let mut units = b.units().map(|(id, _)| id);
    units.find(|&id| b.instance_uid(id) == uid).unwrap()
}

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

// 120-cla.3: Loop's zero-time marker is checked after the first blended sample, before P7 launches.

// 120-r2a.5: the two skeletons have zero crossfade, not zero explicit transitions.

// 120-r2a.6: P7 starts the loop and launches before P9 can move the muzzle off the start clip.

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
