//! Where the listing decides against what a reader expects of a projectile: each test has the case in which the two
//! part.
use super::Reason;
use super::ability_component_tests::{basic, install, spec};
use super::ability_tests::{SPOT, input};
use super::buff_tests::{buff, run_for};
use super::modifier_tests::{Log, doing};
use super::node_tests::{act, execute, learn, read, refused, run};
use super::projectile_rule_tests::*;
use super::projectile_tests::*;
use super::projectile_user_tests::{any, aura, carrier, emit, flying, slow};
use super::side_tests::{DATA, advance_until, start};
use crate::engine::action::{ActionList, BUFF};
use crate::engine::context::Snapshot;
use crate::engine::projectile::{Launch, Origin, ProjectilePart, Touch};
use crate::engine::{
    Arg, BattleController, Blackboard, BlackboardValue, BuffEvent, BuffId, Fp, Given, InstanceId,
    ObjectPtr, SelectorClass, SelectorRef, Shape, UnitEvent,
};
use crate::entity::{
    AbilityRef, Aim, Attribute, BattleSide, DamageType, MELEE, MountKind, NORMAL, PartRef,
    ProjectileData, ProjectileEvent, TargetSource,
};
use crate::math::{EPS, Vec2, round4};
use crate::parts::ability::attack::{MultiAttack, Several};
use crate::parts::ability::projectile_aura::ProbEliminate;
use crate::parts::ability::ranged::Ranged;
use crate::parts::node::hit::Damage;
use crate::parts::projectile::bounce::Bounce;
use crate::parts::projectile::class::{self, LifeType};
use crate::parts::projectile::movement::{
    Advanced, AttachTo, Bounced, Flight, Heading, Motion, MoveType, Movement, Moving, Turn,
};
use crate::parts::projectile::selector::{Selected, Selects};
use crate::stage::prefab::AssetKind;
use crate::stage::prefab::shipped::{Shipped, silence};
use crate::stage::{Operation, Run};
use serde_json::json;
use std::sync::Arc;

pub(super) const SHOT: AssetKind = AssetKind::Projectile;

pub(super) fn part(flight: Flight, kind: impl Moving) -> Arc<dyn ProjectilePart> {
    Arc::new(Movement { flight, kind })
}
/// One that stays where its target is, and ends with it.
pub(super) fn attached() -> AttachTo {
    AttachTo {
        keeps: false,
        mount: Some(MountKind::HIT),
        flat_mount: false,
        checks: false,
        delay: None,
        once: false,
        delay_to_start: 0.,
        at_once: false,
        ends_with_target: false,
        ends_when_gone: false,
        follows: false,
        looks_from_source: false,
    }
}
pub(super) fn owner(b: &BattleController) -> InstanceId {
    b.operators().next().unwrap().0
}
pub(super) fn motion(b: &BattleController, id: InstanceId) -> &Motion {
    let index = b.shot(id).movement.unwrap();
    let projectile = id;
    b.shot_part(PartRef { projectile, index })
}
fn taunts(b: &mut BattleController, id: InstanceId, level: i32) {
    b.overwrite_raw(id, Attribute::TauntLevel, Fp::from(level), true);
}

/// What an ability of a shipped prefab launches: each key with its mount point, and where it flies to.
fn launches(
    own: &Shipped,
    skill: &str,
    meanwhile: fn(&mut BattleController, InstanceId),
) -> Vec<(String, u8, [f32; 3])> {
    let made = own.ability(AssetKind::Skill, skill, "MultiRangedAttack");
    let mut spec = made.unwrap().specs.pop().unwrap();
    (spec.selector, spec.range, spec.active) = (None, None, true);
    spec.children.clear();
    let (mut b, a, [one, ..]) = field(arrow("none", 1., 1.));
    let owner = owner(&b);
    // Every mount point has a height of its own.
    for (kind, mount) in (1u8..).zip(&mut b.unit_mut(owner).body.as_mut().unwrap().mounts) {
        *mount = Some([[0., f32::from(kind), 0.]; 2]);
    }
    let shot = fire(&mut b, &a, &arrow("none", 1., 1.), one);
    let selector = b.reset_shot_selector(shot, None, &listed(&[one]));
    b.stop_shot(shot);
    let a = install(&mut b, owner, spec);
    b.ability_mut(&a).selector = Some(selector);
    let known = b.shots();
    assert!(b.cast_on(&a, Some(one), None, false));
    let mut found: Vec<(ObjectPtr, _)> = Vec::new();
    for tick in 0..150 {
        // The clips of Spot have no such animation with its events.
        if tick % 10 == 9 {
            b.emit(UnitEvent::Attack, owner, Arg::Nothing);
        }
        b.on_tick(|_, _| {});
        for ptr in b.shots() {
            let id = ptr.lock(&b).unwrap();
            let new = !known.contains(&ptr) && found.iter().all(|(own, _)| *own != ptr);
            if !new || b.shot(id).ability.as_ref().and_then(|own| own.lock(&b)) != Some(&a) {
                continue;
            }
            let Motion { origin, target, .. } = *motion(&b, id);
            // The muzzle moves on with the clip, far below the others.
            let far = |kind| (b.mount_point(owner, MountKind(kind))[1] - origin[1]).abs();
            let mount = (0..7).min_by(|&a, &c| far(a).total_cmp(&far(c)));
            let key = b.shot(id).data.key.to_string();
            found.push((ptr, (key, mount.unwrap(), target)));
            if found.len() == 1 {
                meanwhile(&mut b, one);
            }
        }
    }
    found.into_iter().map(|(_, row)| row).collect()
}
/// MultiRangedAttack of four skills as they are shipped: 30314A0 for the key, 3030FE4 for the mount point and
/// 30301AC for the places of the first round.
#[test]
fn a_shipped_multiple_shot_launches_what_its_fields_name() {
    let mut own = Shipped::open();
    let keys = |rows: &[(String, u8, [f32; 3])]| {
        let rows = rows.iter().map(|(key, mount, _)| (key.clone(), *mount));
        rows.collect::<Vec<_>>()
    };
    let named = |rows: &[(&str, u8)]| {
        let rows = rows.iter().map(|(key, mount)| (key.to_string(), *mount));
        rows.collect::<Vec<_>>()
    };
    let quiet = |_: &mut BattleController, _| {};
    // Nothing but its own key, `_additionalTimes` 1.
    let found = launches(&own, "skchr_kroos_1", quiet);
    assert_eq!(keys(&found), named(&[("projectile_crossbow", 2); 2]));
    // `_additionalProjectile` for each after the first, and `_hookTheLastProjectile` before that for the last.
    // The trigger has no active list; the sound-only buff has already ended.
    silence(&mut own, "projectile_chr_yukari_s1_final");
    own.drop(AssetKind::Skill, "skchr_yukari_1", "BuffToOwner");
    let found = launches(&own, "skchr_yukari_1", quiet);
    let (each, last) = ("projectile_chr_yukari_s1", "projectile_chr_yukari_s1_final");
    assert_eq!(
        keys(&found),
        named(&[(each, 2), (each, 2), (each, 2), (last, 2)])
    );
    // `_additionalProjectiles` one by one, each from its place in `_mountPointGroup`. Those of the prefab need a
    // movement without baked mount points, so others stand for them.
    let all = [
        "projectile_crossbow",
        "projectile_angel",
        "projectile_toolgun",
        "projectile_chr_archet_s1_2",
        "projectile_yuki_s2",
        "projectile_chr_cqbw_s3",
    ];
    let aigis = "skchr_aigis_2";
    let class = |field| ("MultiRangedAttack", field);
    own.set(
        AssetKind::Skill,
        aigis,
        class("_projectileKey"),
        json!(all[0]),
    );
    let more = json!([all[1..]]);
    own.set(
        AssetKind::Skill,
        aigis,
        class("_additionalProjectiles"),
        more[0].clone(),
    );
    let group = json!([5, 6, 3, 5, 6, 3]);
    own.set(AssetKind::Skill, aigis, class("_mountPointGroup"), group);
    let found = launches(&own, aigis, quiet);
    let mounts = [5, 6, 3, 5, 6, 3];
    assert_eq!(
        keys(&found),
        named(&[0, 1, 2, 3, 4, 5].map(|i| (all[i], mounts[i])))
    );
    // The second one flies to where its target was as the first was launched.
    silence(&mut own, "projectile_chr_rosmon_s1");
    let rosmon = (AssetKind::Skill, "skchr_rosmon_1");
    own.set(rosmon.0, rosmon.1, class("_activeBuffs"), json!([]));
    let found = launches(&own, "skchr_rosmon_1", |b, one| {
        b.set_position(one, (3.5, 2.25));
    });
    let after = "projectile_chr_rosmon_after_shock";
    assert_eq!(
        found
            .iter()
            .map(|(key, ..)| key.as_str())
            .collect::<Vec<_>>(),
        ["projectile_chr_rosmon_s1", after]
    );
    assert_eq!(found[1].2, [3., 2., 0.]);
}

/// Spot on (2,2), and once more a second after he has left.
fn twice() -> (BattleController, InstanceId) {
    let mut input = input(&[(SPOT, 1, (2, 2), 1)]);
    let again = Operation {
        stamp: 20f32.to_bits(),
        ..input.operations[0]
    };
    input.operations.push(again);
    let (data, prefabs) = &*DATA;
    let mut run = Run::load(data, "main_00-01", prefabs, &input).unwrap();
    run.initial = run.cap;
    run.squad[0].panel.set(Attribute::RespawnTime, Fp::from(1));
    let mut b = start(run);
    advance_until(&mut b, |b| {
        b.operators().count() == 1 && b.enemies().count() > 0
    });
    let id = owner(&b);
    (b, id)
}

/// 2EB9B78 resolves the current operator by card UID, not the original object or a saved range ID.
#[test]
fn a_respawn_aura_uses_the_active_operators_current_tiles() {
    use crate::engine::{RangeClass, RangeData};
    use crate::parts::projectile::aura::{AuraHit, Respawn};
    use crate::parts::projectile::hit::Around;
    #[derive(Debug)]
    struct Empty;
    impl RangeClass for Empty {}
    let range = RangeData {
        path: 0.into(),
        class: Arc::new(Empty),
        frames: None,
        turns: false,
        reads_board: false,
        solid: None,
    };
    let aura = Respawn {
        base: AuraHit {
            options: enemies(),
            check: None,
            around: Around {
                range: Some(range.clone()),
                own: vec![],
            },
            enable_on_reach: Some(0.into()),
            harmless: true,
            ticks: 10,
        },
        range: Some(range),
        direction: "direction".into(),
        track: true,
        verify: false,
        buffs: Arc::default(),
    };
    let data = Arc::new(made("respawn", piercing(900.), vec![Arc::new(aura)]));
    let (mut b, first) = twice();
    let a = install(&mut b, first, spec(shooter(basic(), data.clone())));
    let id = fire_at(&mut b, &a, &data, Aim::Fixed([9., 2., 0.]));
    let r = b.shot(id).ranges[0].1.clone();
    let covered = |b: &BattleController| {
        let [x, y, _] = b.shot(id).position;
        let at = crate::stage::GridPosition::from_vector_position(x, y);
        b.find_tiles_in_range(&r, at.center())
    };
    let original = covered(&b);
    assert!(!original.is_empty());
    assert_eq!(original, &*b.attack_range_tiles(first, false));
    b.finish_me(first, Reason::Withdraw);
    advance_until(&mut b, |b| b.operators().next().is_none());
    assert!(covered(&b).is_empty());
    advance_until(&mut b, |b| b.operators().next().is_some());
    let next = owner(&b);
    assert_ne!(ObjectPtr::new(&b, next), b.shot(id).source);
    let extra = b.all_tiles().find(|g| !original.contains(g)).unwrap();
    let s = b.mode_selector(next).unwrap();
    let live = b.selector(&s).range.clone().unwrap();
    b.replace_range_tiles(&live, next, vec![extra]);
    let tiles = covered(&b);
    assert!(tiles.contains(&extra));
    assert!(!b.attack_range_tiles(next, true).contains(&extra));
    assert_eq!(tiles, &*b.attack_range_tiles(next, false));
}

#[test]
fn extra_birth_retires_only_the_current_shot_of_the_shared_card() {
    use crate::engine::projectile::ProjectileClass;
    use crate::parts::projectile::extra::Tiles;
    #[derive(Debug)]
    struct Single(class::Simple);
    impl ProjectileClass for Single {
        fn base(&self) -> Option<&dyn ProjectileClass> {
            Some(&self.0)
        }
        fn born(&self, b: &mut BattleController, id: InstanceId) {
            let ptr = ObjectPtr::new(b, id);
            let key = b.shared(b.shot_source(id).unwrap()).extra.clone().unwrap();
            let tiles = b
                .extra_data
                .get_mut(&key)
                .as_mut()
                .write()
                .downcast_mut::<Tiles>()
                .unwrap();
            assert!(tiles.lines.iter().any(|line| !line.is_empty()));
            if let Some(old) = tiles.current.replace(ptr).and_then(|p| p.lock(b)) {
                b.stop_shot(old);
            }
            self.0.born(b, id);
        }
        fn stopped(&self, b: &mut BattleController, id: InstanceId) {
            let ptr = ObjectPtr::new(b, id);
            let key = b.shared(b.shot_source(id).unwrap()).extra.clone().unwrap();
            let tiles = b
                .extra_data
                .get_mut(&key)
                .as_mut()
                .write()
                .downcast_mut::<Tiles>()
                .unwrap();
            if tiles.current == Some(ptr) {
                tiles.current = None;
            }
            self.0.stopped(b, id);
        }
    }
    assert!(crate::parts::find(crate::parts::PROJECTILES, "Thorn2ExtraProjectile").is_none());
    let (mut b, id) = twice();
    let card = b.card_of(id).unwrap();
    let talent =
        super::deck_tests::card_talent("Thorn2CardTalent", json!({"_motion":0,"_passableCnt":1}));
    talent.class.hold(&mut b, card, &talent);
    let handle = b.shared(id).extra.clone().unwrap();
    let current = |b: &BattleController| {
        b.extra_data
            .get(&handle)
            .as_ref()
            .read()
            .downcast_ref::<Tiles>()
            .unwrap()
            .current
    };
    let shot = Arc::new(made("single", Single(simple(30.)), vec![]));
    let a = install(&mut b, id, spec(shooter(basic(), shot.clone())));
    let launch = |b: &mut BattleController| fire_at(b, &a, &shot, Aim::Fixed([3., 2., 0.]));
    let first = launch(&mut b);
    let old = ObjectPtr::new(&b, first);
    assert_eq!(current(&b), Some(old));
    b.reach(first);
    let mut fork = b.clone();
    let second = launch(&mut b);
    assert_eq!(current(&b), Some(ObjectPtr::new(&b, second)));
    assert!(old.lock(&b).is_none() || b.shot(first).stopped);
    assert_eq!(current(&fork), Some(old));
    fork.stop_shot(first);
    assert_eq!(current(&fork), None);
    assert!(current(&b).is_some());
    b.finish_me(id, Reason::Withdraw);
    advance_until(&mut b, |b| b.operators().next().is_none());
    advance_until(&mut b, |b| b.operators().next().is_some());
    assert_eq!(b.shared(owner(&b)).extra.as_ref(), Some(&handle));
}

/// 2B5D570: the list of an operator is with the data that all its deployments share, 2B7A4F4: an enemy has its own.
#[test]
fn a_managed_projectile_belongs_to_the_next_deployment_too() {
    let mut data = made("slow", piercing(900.), vec![moves(0.001)]);
    data.base.managed = true;
    let shot = Arc::new(data);
    let (mut b, id) = twice();
    let a = install(&mut b, id, spec(shooter(basic(), shot.clone())));
    let shot = fire_at(&mut b, &a, &shot, Aim::Fixed([9., 2., 0.]));
    let own = ObjectPtr::new(&b, shot);
    let enemy = b.enemies().next().unwrap().0;
    assert!(b.managed_shots(enemy).is_empty());
    b.finish_me(id, Reason::Withdraw);
    advance_until(&mut b, |b| b.operators().next().is_none());
    advance_until(&mut b, |b| b.operators().next().is_some());
    let next = owner(&b);
    assert_ne!(ObjectPtr::new(&b, next), b.shot(shot).source);
    assert_eq!(*b.managed_shots(next), [own]);
    let ends = act(
        "FinishManagedProjectiles",
        json!({ "_targetType": "BUFF_OWNER" }),
    );
    let uid = b.add_buff(next, None, buff("carrier", &[])).unwrap();
    assert!(run(&mut b, next, uid.unwrap().uid, &[ends]));
    assert!(own.lock(&b).is_none() && b.managed_shots(next).is_empty());
}

/// 29E600C: AUTOMATIC asks for a movement with movementAdjustable, which AttachToTarget is not, and 29ED928 takes
/// the answer over. Whoever cannot be eliminated costs no draw (31475DC).
#[test]
fn only_a_shot_that_moves_by_itself_can_be_slowed_or_eliminated_unless_it_says_so() {
    let still = || part(flight(), attached());
    for (parts, adjustable, eliminatable, expected) in [
        (vec![moves(0.01)], None, None, (true, true)),
        (vec![], None, None, (false, false)),
        (vec![still()], None, None, (false, false)),
        (vec![], Some(true), None, (false, false)),
        (vec![still()], None, Some(true), (false, true)),
        (vec![moves(0.01)], None, Some(false), (true, false)),
        (vec![moves(0.01)], Some(false), None, (false, false)),
    ] {
        let mut data = made("slow", simple(9.), parts);
        (data.base.adjustable, data.base.eliminatable) = (adjustable, eliminatable);
        let shot = Arc::new(data);
        let (mut b, a, [one, ..]) = field(shot.clone());
        aura(&mut b, any(), ProbEliminate { on_enter: true });
        let mut without = b.clone();
        let place = b.root_position(owner(&b));
        let id = fire(&mut b, &a, &shot, one);
        b.shot_mut(id).position = place;
        let own = b.shot(id);
        assert_eq!((own.adjustable, own.eliminatable), expected);
        let own = ObjectPtr::new(&b, id);
        for b in [&mut b, &mut without] {
            run_for(b, 3);
        }
        assert_eq!(own.lock(&b).is_none(), expected.1);
        let [with, without] = [&mut b, &mut without].map(|b| b.random_imp().value());
        assert_eq!(with != without, expected.1, "a draw for {expected:?}");
    }
}

/// A selector that tells around what it is asked, and finds nobody.
#[derive(Debug)]
struct Around(Log);
impl SelectorClass for Around {
    fn read_board(&self, board: &Blackboard) -> Given {
        listed(&[]).class.read_board(board)
    }
    fn find_targets(
        &self,
        _: &mut BattleController,
        _: &SelectorRef,
        (x, y): Vec2,
    ) -> Option<Vec<InstanceId>> {
        self.0.say(format!("{x} {y}"));
        Some(Vec::new())
    }
}
fn bounce() -> Bounce {
    Bounce {
        key: "times".into(),
        interval: 0.,
        repeats: false,
        rate: 1.,
        from_board: false,
        fading: None,
        only_last: false,
        again: None,
        hits_last: false,
        from_last: true,
        check: None,
        by_count: false,
        marks: false,
        only_alive: false,
    }
}
fn bouncing(key: &str, own: Selects, kind: Bounce) -> Arc<ProjectileData> {
    let life = class::Life {
        kind: LifeType::Limited,
        time: 9.,
        from_board: false,
    };
    let moves = Bounced {
        follow: false,
        base: advanced(3.),
        later_speed: 3.,
        delay: 0.,
    };
    let flight = Flight {
        reaches_at_end: false,
        ..flight()
    };
    let parts = vec![part(flight, moves), Arc::new(Selected { own, kind }) as _];
    Arc::new(made(key, class::Bounce(life), parts))
}
/// 29E5EC0 and 29E5E40: of a mount point it keeps the place of the unit, and a bounce looks there once that is gone
/// (2E9B5BC).
#[test]
fn a_bounce_looks_around_the_place_of_a_lost_target_and_not_of_its_mount_point() {
    let log = Log::default();
    let mut search = listed(&[]);
    search.class = Arc::new(Around(log.clone()));
    let own = Selects {
        search: Some(search),
        ..selects(&[])
    };
    let shot = bouncing("test", own, bounce());
    let (mut b, a, [one, two, _]) = field(shot.clone());
    b.assign_ability_board(&a, "times", BlackboardValue::Number(3.));
    for id in [one, two] {
        b.unit_mut(id).body.as_mut().unwrap().mounts[1] = Some([[0.75, 0.5, 0.]; 2]);
        assert_ne!(b.mount_point(id, MountKind::HIT)[0], b.root_position(id)[0]);
    }
    let id = fire(&mut b, &a, &shot, one);
    assert_eq!(b.shot(id).trace_at, Some((3., 2.)));
    // ChangeTraceTarget 2ED990C goes the same way.
    b.bounce_to(id, Some(two));
    assert_eq!(b.shot(id).trace_at, Some((4., 2.)));
    b.finish_me(two, Reason::Withdraw);
    run_for(&mut b, 60);
    assert_eq!(log.take(), "4 2");
}

/// 2ED19E8: with `_useSourceToTargetArcAngleWithRatio` an inertia starts with the heading of its source, and turns
/// by a sixth of the way in each tick (2ED0968).
#[test]
fn an_inertia_keeps_the_heading_of_its_source() {
    for keeps in [true, false] {
        let flight = Flight {
            heading: Heading::Source(None),
            keeps_heading: keeps,
            ..flight()
        };
        let kind = Advanced {
            inertia: true,
            turn_speed: 5.,
            sharp: true,
            ..advanced(6.)
        };
        let shot = Arc::new(made("test", simple(9.), vec![part(flight, kind)]));
        let (mut b, a, _) = field(shot.clone());
        let own = owner(&b);
        // UP.
        b.unit_mut(own).direction = 0;
        let [x, y, z] = b.mount_point(own, MountKind(2));
        let id = fire_at(&mut b, &a, &shot, Aim::Fixed([x + 50., y, z]));
        let start = b.shot(id).position;
        assert_eq!(
            motion(&b, id).direction,
            [[1., 0., 0.], [0., 1., 0.]][usize::from(keeps)]
        );
        let mut way = Vec::new();
        for _ in 0..2 {
            run_for(&mut b, 1);
            let at = b.shot(id).position;
            way.push([0, 1].map(|i| at[i] - start[i]));
        }
        // 0.2 in a tick: a sixth of it to the side, then a sixth of what is left.
        let expected = match keeps {
            true => [[0.0333, 0.1667], [0.0944, 0.3056]],
            false => [[0.2, 0.], [0.4, 0.]],
        };
        for (at, expected) in way.iter().flatten().zip(expected.iter().flatten()) {
            assert!((at - expected).abs() < 0.0005, "{way:?}");
        }
    }
}

/// 2ED8774: true is that it goes.
#[test]
fn an_attached_shot_ends_as_its_target_goes_and_not_as_it_comes() {
    let kind = AttachTo {
        ends_when_gone: true,
        ..attached()
    };
    let shot = Arc::new(made("test", piercing(9.), vec![part(flight(), kind)]));
    let (mut b, a, [one, ..]) = field(shot.clone());
    let id = fire(&mut b, &a, &shot, one);
    let own = ObjectPtr::new(&b, id);
    run_for(&mut b, 1);
    b.emit(UnitEvent::BeforeAppearOrDisappear, one, Arg::On(false));
    assert!(own.lock(&b).is_some());
    b.set_disappeared(one, true);
    assert!(own.lock(&b).is_none(), "in the same call");
    // cqbw_s3 has it, and hits whoever is around as it stops.
    let shot = Shipped::open()
        .projectile("projectile_chr_cqbw_s3")
        .unwrap();
    let (mut b, a, [one, two, _]) = field(shot.clone());
    let id = fire(&mut b, &a, &shot, one);
    let uid = b.instance_uid(id);
    run_for(&mut b, 1);
    b.set_disappeared(one, true);
    // It is told before he is gone, so he is still among them.
    let hit = [one, two].map(|id| (b.instance_uid(id), 0, 1));
    assert_eq!(impacts(&b, uid), hit);
}

/// 29DE250-584 turns a body and never makes it larger. FaceTo2d 2BFE8A8 points its y along the flight.
#[test]
fn the_way_of_a_shot_turns_its_colliders_and_lengthens_none() {
    let long = Shape::Box {
        center: (0., 0.),
        size: (0.2, 2.),
    };
    let round = Shape::Circle {
        center: (0., 0.),
        radius: 1.,
    };
    let touches = |turns, (dx, dy, dz): (f32, f32, f32), shape: &Shape, beside: Vec2| {
        let flight = Flight {
            heading: Heading::StartToTarget,
            turns,
            ..flight()
        };
        // It stays where it is and looks where it would fly to.
        let kind = Advanced {
            way: MoveType::None,
            ..advanced(1.)
        };
        let shot = Arc::new(made("test", piercing(9.), vec![part(flight, kind)]));
        let (mut b, a, [one, ..]) = field(shot.clone());
        let [x, y, z] = b.mount_point(owner(&b), MountKind(2));
        let to = Aim::Fixed([x + dx, y + dy, z + dz]);
        let id = fire_at(&mut b, &a, &shot, to);
        b.unit_mut(one).body.as_mut().unwrap().radius = 0.1;
        let [x, y, _] = b.shot(id).position;
        b.set_position(one, (x + beside.0, y + beside.1));
        b.shot_touches(id, shape, one)
    };
    let (flat, rising) = (Some(Turn::Flat), Some(Turn::Rising));
    let right = (5., 0., 0.);
    for (turns, way, shape, beside, expected) in [
        // On the way down its direction is shorter in the plane, 0.6 of 1.
        (None, (3., 0., 4.), &round, (1.5, 0.), false),
        (flat, (3., 0., 4.), &round, (1.5, 0.), false),
        (None, (0., 0., 4.), &round, (1.5, 0.), false),
        (flat, (0., 0., 4.), &round, (1.05, 0.), true),
        // A box lies along the flight, however steep that is.
        (flat, right, &long, (1.05, 0.), true),
        (flat, right, &long, (0., 0.5), false),
        (flat, (0., 5., 0.), &long, (0., 1.05), true),
        (flat, (3., 0., 4.), &long, (1.05, 0.), true),
        // Straight down its angle is zero, less a right one.
        (flat, (0., 0., 4.), &long, (1.05, 0.), true),
        (flat, (0., 0., 4.), &long, (0., 0.5), false),
        // FaceTo3dUpwardMajor 2BFE90C tilts it, and the plane sees 0.6 of its length.
        (rising, right, &long, (1.05, 0.), true),
        (rising, (3., 0., 4.), &long, (0.65, 0.), true),
        (rising, (3., 0., 4.), &long, (0.75, 0.), false),
        // Without a turn it stays as it is.
        (None, right, &long, (1.05, 0.), false),
        (None, right, &long, (0., 1.05), true),
    ] {
        let found = touches(turns, way, shape, beside);
        assert_eq!(found, expected, "{turns:?} {way:?} {shape:?} {beside:?}");
    }
}

/// 29E6F68 makes a new board, also where nothing is added to another.
#[test]
fn a_board_that_takes_the_place_of_another_is_a_copy() {
    let (b, owner, own, _) = carrier();
    for overwrites in [false, true] {
        let mut b = b.clone();
        let node = emit(json!({ "_extraBlackboard": true, "_overwriteBlackboard": overwrites }));
        assert!(run(&mut b, owner, own, &[node.with("mark", 1.)]));
        let id = flying(&b, "projectile_arrow")[0];
        let given = b.shot(id).payload.board.clone();
        assert_eq!(b.board(Some(&given)).int("mark"), Some(1));
        // The other way round: the one that registers it goes on writing to its own.
        let board = b.boards.insert(Blackboard::default());
        b.write(Some(&board), "mark", BlackboardValue::Number(2.));
        b.register_board(id, &board, !overwrites);
        b.write(Some(&board), "mark", BlackboardValue::Number(3.));
        let given = b.shot(id).payload.board.clone();
        assert_eq!(b.board(Some(&given)).int("mark"), Some(2));
        b.write(Some(&given), "mark", BlackboardValue::Number(4.));
        assert_eq!(b.board(Some(&board)).int("mark"), Some(3));
    }
}

/// 27B6EE0: GROUND is the entity, and the offset of its graphic is no part of it.
#[test]
fn the_ground_of_an_enemy_is_not_that_of_its_graphic() {
    let (mut b, _, [one, ..]) = field(arrow("none", 1., 1.));
    let mut at = |holder| {
        b.enemy_mut(one).holder = holder;
        [MountKind::GROUND, MountKind::HIT].map(|kind| b.mount_point(one, kind))
    };
    let ([ground, hit], [lower_ground, lower_hit]) = (at((0., 0.)), at((0., -0.2)));
    assert_eq!((ground, lower_ground), ([3., 2., 0.], [3., 2., 0.]));
    assert!((hit[1] - lower_hit[1] - 0.2).abs() < 0.0001);
    // FOOT without a track of its own is a point of the graphic.
    assert_eq!(b.mount_point(one, MountKind(0))[1], 1.8);
}

type Impacts = Vec<(u32, u8, u8)>;
/// A shot as `projectile_chr_archet_s1` and `_s2` have it, with 100 of attack and `BasicAttack` twice that.
fn archetto(key: &str, board: &[(&str, f32)]) -> (Vec<Fp>, Impacts, [u32; 3]) {
    let shot = Shipped::open().projectile(key).unwrap();
    let (mut b, a, all) = field(arrow("none", 1., 1.));
    let own = owner(&b);
    b.overwrite_raw(own, Attribute::Atk, Fp::from(100), true);
    for &(key, value) in board {
        b.assign_ability_board(&a, key, BlackboardValue::Number(value));
    }
    // The first two are as far from the third, whom it flies to. Of those the more hated one comes first.
    b.set_position(all[2], (3.5, 2.));
    taunts(&mut b, all[1], 1);
    let hp = all.map(|id| b.unit(id).hp);
    let from = b.trace().unwrap().len();
    let id = fire(&mut b, &a, &shot, all[2]);
    let uid = b.instance_uid(id);
    run_for(&mut b, 90);
    use crate::trace::Event;
    let rows = &b.trace().unwrap()[from..];
    let launches: Vec<_> = rows
        .iter()
        .filter_map(|row| match &row.event {
            Event::Launch {
                uid,
                source,
                launch_type: 0,
                key,
            } => Some((*uid, *source, key.as_str())),
            _ => None,
        })
        .collect();
    let split = board.iter().find(|(k, _)| *k == "max_target");
    let count = split.map_or(1, |&(_, count)| count as u32);
    // The `_projectileKey` of the part that splits it.
    let next = format!("{key}_2");
    let keys = std::iter::once(key).chain(std::iter::repeat(&*next));
    let shots = (uid..uid + count).zip(keys);
    let expected = shots.map(|(uid, key)| (uid, b.instance_uid(own), key));
    assert_eq!(launches, expected.collect::<Vec<_>>());
    if split.is_some() {
        for child in uid + 1..uid + count {
            let mut events = rows.iter().map(|row| &row.event);
            assert!(events.any(|e| matches!(e, Event::Allocate { uid, .. } if *uid == child)));
            assert!(events.any(|e| matches!(e, Event::Fly { uid, .. } if *uid == child)));
            assert!(events.any(|e| matches!(e, Event::Impact { uid, .. } if *uid == child)));
        }
    }
    let lost = [0, 1, 2].map(|i| hp[i] - b.unit(all[i]).hp).to_vec();
    (lost, impacts(&b, uid), all.map(|id| b.instance_uid(id)))
}
/// NearestRangeSelector 2B1163C with its two users.
#[test]
fn a_split_and_a_bounce_of_archetto_go_to_the_nearest_and_then_the_most_hated() {
    // ScatteredProjectileHitBehaviour: `max_target` counts the first one too.
    let board = [("max_target", 2.), ("atk_scale_2", 0.5)];
    let (lost, own, [_, _, third]) = archetto("projectile_chr_archet_s1", &board);
    assert_eq!(own, [(third, 1, 1)]);
    assert_eq!(lost, [0, 50, 200].map(Fp::from));
    let board = [("max_target", 3.), ("atk_scale_2", 0.5)];
    let (lost, ..) = archetto("projectile_chr_archet_s1", &board);
    assert_eq!(lost, [50, 50, 200].map(Fp::from));
    // BounceHitBehaviour with `_bounceTimesAsDamageTimes`: everyone is hit once more for each bounce that is left,
    // 0.15 seconds apart.
    let (lost, own, [first, second, third]) =
        archetto("projectile_chr_archet_s2", &[("times", 3.)]);
    let count = [third, second, first].map(|uid| own.iter().filter(|row| row.0 == uid).count());
    assert_eq!(count, [3, 2, 1], "{own:?}");
    assert_eq!(own[0].0, third);
    let first_hits = [third, second, first].map(|uid| own.iter().position(|row| row.0 == uid));
    assert!(first_hits.is_sorted(), "{own:?}");
    assert_eq!(lost, [200, 400, 600].map(Fp::from));
}

/// 2B186E8: a selector keeps the entity itself. Its shooter has left and its object is in the pool, but the choice
/// goes on by the hatred or by chance as before.
#[test]
fn a_shot_without_its_shooter_chooses_as_it_did_with_him() {
    let key = "projectile_toolgun";
    let mut own = Shipped::open();
    // It arrives after a second and a half.
    own.set(
        SHOT,
        key,
        ("AttachToTarget", "_delayToStart"),
        json!("3fc00000"),
    );
    for (sort, draws) in [(14, true), (4, false)] {
        own.set(SHOT, key, ("AdvancedSelector", "_postFilter"), json!(sort));
        let shot = own.projectile(key).unwrap();
        let (mut b, a, all) = field(arrow("none", 1., 1.));
        taunts(&mut b, all[2], 1);
        let id = fire(&mut b, &a, &shot, all[0]);
        let uid = b.instance_uid(id);
        let shooter = owner(&b);
        b.finish_me(shooter, Reason::Withdraw);
        let mut before = b.clone();
        while impacts(&b, uid).is_empty() {
            for enemy in all {
                b.set_position(enemy, (4., 2.));
            }
            before = b.clone();
            run_for(&mut b, 1);
        }
        assert_eq!(b.instance_uid(shooter), 0, "he is gone");
        // `x-2` around them, with whoever has walked into it.
        let near = |&(id, _): &(InstanceId, _)| {
            let (x, y) = before.ability_position(id);
            (x - 4.).abs() < 2.5 && (y - 2.).abs() < 2.5
        };
        let count = before.enemies().filter(near).count();
        assert!(count >= 3);
        let next = b.random_imp().value();
        let drawn = (0..9).position(|_| before.random_imp().value() == next);
        assert_eq!(drawn, Some(if draws { count } else { 0 }));
        if sort == 4 {
            // The one that it has flown to gets its hit by force as it stops, within that of the choice.
            let [first, .., last] = all.map(|id| b.instance_uid(id));
            assert_eq!(impacts(&b, uid), [(first, 1, 1), (last, 0, 1)]);
        }
    }
}
/// The entity is in the pool with its last state, until it is another unit.
#[test]
fn the_owner_of_a_selector_is_whatever_its_object_is_now() {
    let shot = Arc::new(made("slow", piercing(900.), vec![]));
    let (mut b, id) = twice();
    let a = install(&mut b, id, spec(shooter(basic(), shot.clone())));
    let shot = fire_at(&mut b, &a, &shot, Aim::Fixed([9., 2., 0.]));
    let selector = b.reset_shot_selector(shot, None, &listed(&[]));
    let known = |b: &BattleController| {
        let own = b.selector_owner(b.selector(&selector)).unwrap();
        (own.id, own.side, own.at)
    };
    let at = b.ability_position(id);
    assert_eq!(known(&b), (Some(id), BattleSide::Ally, at));
    b.finish_me(id, Reason::Withdraw);
    advance_until(&mut b, |b| b.operators().next().is_none());
    assert_eq!(known(&b), (None, BattleSide::Ally, at));
    advance_until(&mut b, |b| b.operators().next().is_some());
    let next = owner(&b);
    b.unit_mut(next).side = BattleSide::Enemy;
    assert_eq!(known(&b), (Some(next), BattleSide::Enemy, at));
}

/// 2E9BBF8: List.Sort by the number of hits, and only then the last one leaves the list. Of 17 with one that was hit
/// the ninth is the first after it.
#[test]
fn a_bounce_by_the_number_of_hits_goes_to_whom_the_runtime_puts_first() {
    let kind = Bounce {
        by_count: true,
        ..bounce()
    };
    let (mut b, a, [one, two, three]) = field(arrow("none", 1., 1.));
    b.assign_ability_board(&a, "times", BlackboardValue::Number(2.));
    let mut found = vec![two; 17];
    (found[0], found[8]) = (one, three);
    let shot = bouncing("test", selects(&found), kind);
    let id = fire(&mut b, &a, &shot, one);
    let uid = b.instance_uid(id);
    run_for(&mut b, 60);
    let hit = [one, three].map(|id| (b.instance_uid(id), 0, 1));
    assert_eq!(impacts(&b, uid), hit);
}

/// 327C418: a board can name another projectile as the node runs. Loading refuses a node that writes such a name,
/// and one that nobody has read launches nothing.
#[test]
fn a_key_that_nobody_has_read_launches_nothing() {
    let writes = act(
        "AssignBuffBlackboard",
        json!({
            "_targetType": "BUFF_OWNER", "_blackboardKey": "projectile", "_valueKey": "other",
            "_buffKey": "", "_useBlackboardBuffKey": false, "_buffKeyAssignFrom": null,
            "_useCurBuffBB": true, "_assignString": true, "_defaultValue": 0.0,
            "_assignFirstBuff": true, "_checkAssignToBuffSource": false,
            "_assignToBuffSourceType": "TARGET", "_assignMode": "OVERRIDE",
            "_assignToMainBuff": false, "_includeDisableBuffs": false,
        }),
    );
    let launches = emit(json!({}));
    let field = refused(writes.says("other", "projectile_crossbow")).0;
    assert_eq!(field, "_blackboardKey");
    let (b, owner, own, _) = carrier();
    let (_, template) = read(&[(BuffEvent::TakeDamage, vec![launches])]);
    for (key, found) in [("projectile_arrow", true), ("projectile_nobody", false)] {
        let mut b = b.clone();
        let mut snapshot = Snapshot {
            buff: Some(BuffId {
                target: owner,
                uid: own,
            }),
            source: Some(owner),
            target: Some(owner),
            ..b.snapshot()
        };
        let mut board = Blackboard::default();
        board.put("projectile", BlackboardValue::String(key.into()));
        let made = (Arc::new(board), template.clone());
        assert_eq!(execute(&mut b, made, BUFF, &mut snapshot), found, "{key}");
        assert_eq!(flying(&b, "projectile_arrow").len(), usize::from(found));
    }
}

#[test]
fn a_delayed_shot_needs_the_earlier_effect_draws_of_the_whole_battle() {
    let (data, prefabs) = &*DATA;
    let load = |stage, squad| {
        let trace = format!("trace 4 test\nstage {stage}\nrun seed=78182649\n{squad}");
        let header = crate::trace::Trace::parse(&trace).unwrap().header;
        Run::load(data, stage, prefabs, &header.input)
    };
    load(
        "main_04-02",
        "member 2147483813 char_102_texas 2 80 0 5 1 7
member 2147483814 char_476_blkngt 2 80 0 5 0 7
member 2147483815 char_148_nearl 2 80 0 5 0 7
member 2147483816 char_108_silent 2 80 50 5 1 7 uniequip_002_silent 3
member 2147483817 char_129_bluep 2 80 0 5 0 7
",
    )
    .unwrap();
    let early = "member 2147483814 char_4121_zuole 2 80 0 5 0 7\n";
    load("main_04-02", early).unwrap();
    let mixed = format!("{early}member 2147483813 char_102_texas 2 80 0 5 1 7\n");
    let why = load("main_04-02", &mixed)
        .err()
        .expect("an indexed rotation still draws")
        .to_string();
    assert!(why.contains("zuole_skill_01_hit_01"), "{why}");
    load("act35side_07", "").unwrap();
}

#[test]
fn a_refused_mode_does_not_contribute_its_delayed_shot_or_effects() {
    let prefabs = without_action_effects(&["heyak_skill_02_trail_01", "logos_talent_trail_01"]);
    let load = |other: &str| {
        let text = format!(
            "trace 4 test\nstage main_00-01\nrun seed=78182649\nmember 2147483813 char_4027_heyak 2 60 100 0 2 10\n{other}"
        );
        let h = crate::trace::Trace::parse(&text).unwrap().header;
        Run::load(&DATA.0, &h.stage_id, &prefabs, &h.input)
    };
    let run = load("").unwrap();
    let why = &run.squad[0].combat.modes[2].refusal.as_ref().unwrap().0;
    assert!(why.to_string().contains("projectile_chr_heyak_s3"), "{why}");
    let why = load("member 2147483814 char_102_texas 2 80 0 5 1 7\n")
        .err()
        .unwrap()
        .to_string();
    assert!(why.contains("heyak_skill_02_trail_01"), "{why}");
    assert!(!why.contains("heyak_skill_03_trail_01_end"), "{why}");
    let why = load("member 2147483814 char_4133_logos 2 60 100 0 0 10 uniequip_002_logos 3\n")
        .err()
        .unwrap()
        .to_string();
    assert!(why.contains("projectile_chr_logos_t"), "{why}");
    assert!(why.contains("logos_talent_trail_01"), "{why}");
    assert!(!why.contains("heyak_skill_02_trail_01"), "{why}");
}

fn without_action_effects(keys: &[&str]) -> crate::stage::PrefabData {
    let mut missing = crate::stage::PrefabData::open(std::path::Path::new("prefab_data")).unwrap();
    let file = std::path::Path::new("prefab_data/actions/effect_index.json");
    let index = crate::read::Log::load(|log| {
        let mut v = log.json(file)?;
        for &key in keys {
            assert!(v["effects"].as_object_mut().unwrap().remove(key).is_some());
        }
        crate::parts::effect::Index::read(crate::read::Field::root(log, file, &v))
    })
    .unwrap();
    missing.action_effects = Some(Arc::new(index));
    missing
}

#[test]
fn a_delayed_shot_needs_proof_for_the_other_units_visual_effects() {
    let (data, prefabs) = &*DATA;
    let mut h = crate::trace::Trace::parse(
        "trace 4 test
stage main_14-01
run seed=78182649
member 2147483813 char_102_texas 2 80 0 5 1 7
member 2147483820 char_332_archet 2 90 0 5 0 7
",
    )
    .unwrap()
    .header;
    Run::load(data, &h.stage_id, prefabs, &h.input).unwrap();
    let key = "enemy_lrmm_range_01";
    let missing = without_action_effects(&[key]);
    let why = Run::load(data, &h.stage_id, &missing, &h.input)
        .err()
        .unwrap()
        .to_string();
    assert!(
        why.contains(key) && why.contains("_randomDelayToBorn"),
        "{why}"
    );
    h.input.squad[0].skill = 0; // Texas S1 has no delayed shot.
    Run::load(data, &h.stage_id, &missing, &h.input).unwrap();
}

#[test]
fn a_gem_spawn_draws_before_the_sword_rain_delay() {
    use crate::trace::{Event, Trace};
    let (data, prefabs) = &*DATA;
    let h = Trace::parse(
        "trace 4 test
stage act35side_07
run seed=78182649
member 2147483813 char_1028_texas2 2 90 0 5 2 7
op 40c22216 0 2147483813 5 10 0
",
    )
    .unwrap()
    .header;
    let run = Run::load(data, &h.stage_id, prefabs, &h.input).unwrap();
    // The same battle with the index from before the gem export must still fail closed.
    let missing = without_action_effects(&["trap_sglink_00"]);
    let why = Run::load(data, &h.stage_id, &missing, &h.input)
        .err()
        .unwrap()
        .to_string();
    for field in [".json", "overrideEffectKey", "trap_sglink_00"] {
        assert!(why.contains(field), "{why}");
    }
    Run::load(data, &h.stage_id, &missing, &input(&[])).unwrap();
    let mut b = BattleController::new(h.seed);
    b.record_trace();
    b.start_replay(Arc::new(run), true);
    super::skill_tests::run_to(&mut b, 235);
    let records = b.trace().unwrap();
    let first: Vec<_> = records
        .iter()
        .filter_map(|r| match &r.event {
            Event::Launch { uid, key, .. } if key == "projectile_chr_texas2_s3_sword_rain" => {
                Some(*uid)
            }
            _ => None,
        })
        .take(3)
        .map(|shot| {
            records.iter().find_map(|r| match r.event {
                Event::Fly { uid, .. } if uid == shot => Some(r.frame),
                _ => None,
            })
        })
        .collect();
    assert_eq!(first, [Some(231), Some(228), Some(234)]);
}

/// 273BCA0 precedes _InitInline; behaviour initialization (29E48F0) follows its entry.
#[test]
fn snsant_net_catcher_draws_before_launch_but_a_movement_draws_after_it() {
    use crate::trace::Event;
    let shipped = Shipped::open();
    for (key, expected) in [("projectile_snsant_s2", "DL"), ("projectile_amiya", "LDD")] {
        let shot = shipped.projectile(key).unwrap();
        let (mut b, a, [enemy, ..]) = field(shot.clone());
        b.ability_mut(&a).cast.input = Some(ObjectPtr::new(&b, enemy));
        let from = b.trace().unwrap().len();
        fire(&mut b, &a, &shot, enemy);
        let order: String = b.take_trace().unwrap()[from..]
            .iter()
            .filter_map(|r| match r.event {
                Event::Launch { .. } => Some('L'),
                Event::Draw { .. } => Some('D'),
                _ => None,
            })
            .collect();
        assert_eq!(order, expected, "{key}");
    }
}

#[test]
fn a_delayed_shot_with_only_visual_effects_draws_once_from_the_replay_stream() {
    let mut own = Shipped::open();
    let key = "projectile_sword_rain";
    for name in [
        key,
        "projectile_chr_texas2_s3",
        "projectile_chr_texas2_s3_sword_rain",
    ] {
        let shot = own.projectile(name).unwrap();
        let (mut b, a, [one, ..]) = field(shot.clone());
        let before = (b.random_imp().drawn, b.random_trivial().drawn);
        let id = fire(&mut b, &a, &shot, one);
        assert!(!b.borned(id));
        assert_eq!(b.random_imp().drawn, before.0);
        assert_eq!(b.random_trivial().drawn, before.1 + 1);
        advance_until(&mut b, |b| b.borned(id));
        assert_eq!(b.random_trivial().drawn, before.1 + 1);
    }
    let field = "_effectsToTargetWhenStart";
    for effect in ["unindexed", "enemy_dhtb_attack_1_hit_1"] {
        own.set(SHOT, key, ("EffectBehaviour", field), json!([effect]));
        let why = own.projectile(key).unwrap_err().to_string();
        assert!(why.contains(field) && why.contains(effect), "{why}");
    }
    own.set(SHOT, key, ("EffectBehaviour", field), json!([]));
    own.set(
        SHOT,
        key,
        ("SimpleProjectile", "_mainEffect"),
        json!("common_empty"),
    );
    own.projectile(key).unwrap();
    let draws = "enemy_dhtb_attack_1_hit_1";
    own.set(SHOT, key, ("SimpleProjectile", "_mainEffect"), json!(draws));
    let why = own.projectile(key).unwrap_err().to_string();
    assert!(
        why.contains(draws) && why.contains("_randomDelayToBorn"),
        "{why}"
    );
}

/// 29E6084: a limit below zero is zero, and a zero draws nothing (29E49C4).
#[test]
fn only_a_delay_above_zero_draws() {
    let next = f32::from_bits(EPS.to_bits() + 1);
    for (most, draws) in [(-1., 0), (0., 0), (EPS, 0), (next, 1), (0.5, 1)] {
        let mut data = made("test", simple(5.), vec![]);
        (data.base.delay, data.base.delay_key) = (0., Some("random_birth_delay".into()));
        let shot = Arc::new(data);
        let (mut b, a, [one, ..]) = field(shot.clone());
        b.assign_ability_board(&a, "random_birth_delay", BlackboardValue::Number(most));
        let mut other = b.clone();
        let id = fire(&mut b, &a, &shot, one);
        for _ in 0..draws {
            other.random_trivial().value();
        }
        let [own, other] = [&mut b, &mut other].map(|b| b.random_trivial().value());
        assert_eq!(own, other, "{most}");
        // One that is drawn within the tolerance is born at once all the same.
        assert_eq!(b.borned(id), most <= next, "{most}");
    }
}

/// Colliders of its own, and what they meet.
#[derive(Debug)]
pub(super) struct Feels(pub Log, pub Vec<Shape>);
impl ProjectilePart for Feels {
    fn init(&self, b: &mut BattleController, me: PartRef, _: &Aim, _: &Aim) {
        b.watch_part(me, None);
    }
    fn born(&self, _: &mut BattleController, _: PartRef) {
        self.0.say("born".into());
    }
    fn colliders(&self, _: &BattleController, _: PartRef) -> Vec<Shape> {
        self.1.clone()
    }
    fn touch(&self, b: &mut BattleController, _: PartRef, what: Touch) {
        self.0.say(match what {
            Touch::Border => "border".into(),
            Touch::Enter(id) => format!("{}+", b.instance_uid(id)),
            Touch::Exit(id) => format!("{}-", b.instance_uid(id)),
            Touch::Stay(id) => format!("{}=", b.instance_uid(id)),
        });
    }
}
pub(super) fn round(radius: f32) -> Vec<Shape> {
    let center = (0., 0.);
    vec![Shape::Circle { center, radius }]
}
#[test]
fn a_static_shot_can_meet_a_unit_but_not_the_static_border() {
    let log = Log::default();
    let mut shot = Shipped::open()
        .projectile("projectile_chr_firwhl_s2_burn")
        .unwrap();
    let data = Arc::make_mut(&mut shot);
    data.parts = vec![("probe", Arc::new(Feels(log.clone(), round(0.1))))];
    data.class = Arc::new(piercing(60.));
    let (mut b, a, [one, ..]) = field(shot.clone());
    let id = fire_at(&mut b, &a, &shot, Aim::Fixed([0.; 3]));
    b.shot_mut(id).position = b.root_position(one);
    run_for(&mut b, 1);
    assert!(log.take().contains(&format!("{}+", b.instance_uid(one))));
    b.shot_mut(id).position = [-1., 2., 0.];
    run_for(&mut b, 1);
    assert!(!log.take().contains("border"));
}

/// DeathArea 27ECA30: four boxes of thickness 1 around the map, and nothing behind them.
#[test]
fn a_shot_ends_at_a_wall_and_not_behind_it() {
    let log = Log::default();
    let shot = |shape| {
        Arc::new(made(
            "test",
            piercing(60.),
            vec![Arc::new(Feels(log.clone(), shape)) as _],
        ))
    };
    let round = shot(round(0.1));
    let (mut b, a, _) = field(round.clone());
    let map = &b.game().unwrap().stage().map;
    let (wide, high) = (map.width as f32, map.height as f32);
    let id = fire_at(&mut b, &a, &round, Aim::Fixed([0.; 3]));
    log.take();
    let meets = |b: &mut BattleController, id, (x, y): Vec2| {
        b.shot_mut(id).position = [0., high + 5., 0.];
        run_for(b, 1);
        log.take();
        b.shot_mut(id).position = [x, y, 0.];
        run_for(b, 1);
        log.take() == "border"
    };
    for (at, expected) in [
        ((wide, 2.), true),
        // From inside to beyond it in one step.
        ((wide + 1., 2.), false),
        ((wide - 0.55, 2.), true),
        ((wide - 0.65, 2.), false),
        ((-1., 2.), true),
        ((-1.65, 2.), false),
        ((2., high), true),
        ((2., high + 0.65), false),
        ((2., -1.), true),
        // The walls meet in the corners.
        ((wide, high), true),
        ((-1.4, -1.4), true),
        ((-1.65, -1.65), false),
    ] {
        assert_eq!(meets(&mut b, id, at), expected, "{at:?}");
    }
    // It tells once of each entrance.
    b.shot_mut(id).position = [wide, 2., 0.];
    run_for(&mut b, 3);
    assert_eq!(log.take(), "border");
    b.shot_mut(id).position = [wide + 2., 2., 0.];
    run_for(&mut b, 1);
    b.shot_mut(id).position = [wide, 2., 0.];
    run_for(&mut b, 1);
    assert_eq!(log.take(), "border");
    // A box that is turned reaches as far as its corner.
    let long = Shape::Box {
        center: (0., 0.),
        size: (0.2, 2.),
    };
    let long = shot(vec![long]);
    let mut data = ProjectileData::clone(&long);
    data.key = "long".into();
    let id = fire_at(&mut b, &a, &Arc::new(data), Aim::Fixed([0.; 3]));
    for (facing, x, expected) in [
        ((1., 0.), wide - 1.3, false),
        ((0., -1.), wide - 1.3, true),
        ((0., -1.), wide - 1.6, false),
        ((0.8, -0.6), wide - 1.1, true),
        ((0.8, -0.6), wide - 1.3, false),
    ] {
        b.shot_mut(id).facing = facing;
        assert_eq!(meets(&mut b, id, (x, 2.)), expected, "{facing:?} {x}");
    }
}

/// 29E2EE4: the quotient is one of FP, and only then a float.
#[test]
fn the_share_of_its_time_is_divided_before_it_is_rounded() {
    let line = |time| {
        let flight = Flight {
            heading: Heading::StartToTarget,
            ..flight()
        };
        let kind = Advanced {
            way: MoveType::Line,
            ..advanced(1.)
        };
        Arc::new(made("test", piercing(time), vec![part(flight, kind)]))
    };
    let shot = line(3.);
    let (mut b, a, _) = field(shot.clone());
    let id = fire_at(&mut b, &a, &shot, Aim::Fixed([9., 2., 0.]));
    let index = b.shot(id).movement.unwrap();
    let me = PartRef {
        projectile: id,
        index,
    };
    let own = b.shot_part_mut::<Motion>(me);
    (own.origin, own.target) = ([0.; 3], [17.276, 0., 0.]);
    // Eight steps of 0.7.
    let raw = 801_726_448;
    b.shot_mut(id).time = Fp::from_raw(raw);
    let floats = Fp::from_raw(raw).as_float() / 3.;
    assert_eq!(round4(17.276 * floats), 1.075);
    assert_eq!(round4(17.276 * b.shot(id).time_ratio()), 1.0749);
    // The same through its movement, half a second on.
    b.shot_mut(id).time = Fp::from(1);
    run_for(&mut b, 15);
    assert_eq!(b.shot(id).position[0], 8.638);
    // 29E2F10: without a life it is over from the start, so it begins at its end.
    let shot = line(0.);
    let (mut b, a, _) = field(shot.clone());
    let id = fire_at(&mut b, &a, &shot, Aim::Fixed([4.5, 2., 0.]));
    assert_eq!(
        (b.shot(id).time_ratio(), b.shot(id).position),
        (1., [4.5, 2., 0.])
    );
}

/// 29EBA04 looks again after everything that the stop has run.
#[test]
fn whoever_eliminates_a_shot_in_its_last_hit_changes_how_it_ends() {
    let log = Log::default();
    let spy = |eliminates| {
        let quiet: fn(&mut BattleController, PartRef, &str) = |_, _, _| {};
        let own: fn(&mut BattleController, PartRef, &str) = |b, me, what| {
            if what == "hit" {
                b.eliminate(me.projectile);
            }
        };
        Arc::new(Spy(log.clone(), if eliminates { own } else { quiet }))
    };
    for (eliminates, expected) in [
        (false, "hit HIT STOP stopped"),
        (true, "hit HIT ELIMINATE stopped"),
    ] {
        let mut data = made("test", simple(5.), vec![spy(eliminates) as _]);
        data.base.eliminatable = Some(true);
        data.base.controller.closing = vec![grants("closing")].into();
        let shot = Arc::new(data);
        let (mut b, a, [one, ..]) = field(shot.clone());
        let id = fire(&mut b, &a, &shot, one);
        tells(&mut b, id, &log);
        log.take();
        // The hit by force that its stop makes.
        b.stop_shot(id);
        assert_eq!(log.take(), expected);
        let has = super::buff_tests::keys(&b, one).contains(&"closing");
        assert_eq!(has, !eliminates);
    }
}

/// 29EF124: each buff is known as soon as it is there, so a stop within the next one takes it back.
#[test]
fn shot_origin_survives_inheritance_but_not_recycling() {
    use super::node_tests::{give, new, shipped_act};
    let shot = Arc::new(made("test", piercing(5.), vec![]));
    let (mut b, a, [one, ..]) = field(shot.clone());
    let id = fire(&mut b, &a, &shot, one);
    let ptr = ObjectPtr::new(&b, id);
    let board = b.shot(id).payload.board.clone();
    b.write(Some(&board), "cached_atk", BlackboardValue::Number(37.));
    b.register_buffs(id, &[grants("origin")], false);
    b.hit_with(id, one, false);
    let find = |b: &BattleController, key: &str| {
        b.enabled_buffs(one, key, crate::engine::By::Anyone)
            .next()
            .unwrap()
    };
    let parent = find(&b, "origin");
    let copy = shipped_act("thorn2_e_003[tr]", "AssignBBFromProjectile")
        .but("_useSnapshotProjectile", json!(false));
    let child = give(
        "BUFF_OWNER",
        new("child", BuffEvent::BuffStart, vec![copy.clone()]),
    )
    .but("_inherateSourceProjectileFromParentBuff", json!(true));
    assert!(run(&mut b, one, parent.uid, &[child]));
    let f = find(&b, "child");
    assert_eq!(
        b.fp(b.unit(one).buffs.board(f.uid), "cached_atk", 0.),
        Fp::from(37)
    );
    let mut fork = b.clone();
    fork.stop_shots(&[ptr]);
    let other = fire(&mut fork, &a, &shot, one);
    assert!(fork.buff_projectile(f).is_none());
    assert_ne!(ptr.lock(&fork), Some(other));
    assert!(run(&mut b, one, f.uid, &[copy]));
}

#[test]
fn a_buff_that_stops_its_shot_takes_those_before_it_along() {
    for detaches in [true, false] {
        let mut data = made("test", piercing(5.), vec![]);
        data.base.controller.detach_on_stop = detaches;
        let shot = Arc::new(data);
        let (mut b, a, [one, ..]) = field(shot.clone());
        let id = fire(&mut b, &a, &shot, one);
        let own = ObjectPtr::new(&b, id);
        let stops = doing(BuffEvent::BuffStart, move |b, _| b.stop_shots(&[own]));
        learn(Arc::make_mut(&mut b.running_game().run));
        b.register_buffs(id, &[grants("first"), stops.data, grants("last")], false);
        b.hit_with(id, one, false);
        assert!(own.lock(&b).is_none());
        run_for(&mut b, 1);
        let has = |key| super::buff_tests::keys(&b, one).contains(&key);
        assert_eq!([has("first"), has("last")], [!detaches, true]);
    }
}

/// 29E65BC asks every node, also without a source, and then that keeps no attack any more (3222AE4).
#[test]
fn a_list_that_is_registered_again_without_a_source_forgets_its_attack() {
    for (again, lost) in [(false, 100), (true, 0)] {
        let shot = arrow("slow", 1., 5.);
        let (mut b, a, [one, ..]) = field(shot.clone());
        let own = owner(&b);
        b.overwrite_raw(own, Attribute::Atk, Fp::from(100), true);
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
        b.register_actions(id, ProjectileEvent::HitObject, &list, false, true);
        b.finish_me(own, Reason::Withdraw);
        run_for(&mut b, 3);
        assert!(b.shot_source(id).is_none());
        if again {
            b.register_actions(id, ProjectileEvent::HitObject, &list, false, true);
        }
        let hp = b.unit(one).hp;
        b.hit_with(id, one, false);
        assert_eq!(hp - b.unit(one).hp, Fp::from(lost));
    }
}

/// `_onlyFeedActionToFirstProjectile`: 30300A4 gives the list to the first projectile of a cast and not to all of its
/// first spell, and 3030D60 begins anew.
#[test]
fn the_first_projectile_alone_gets_the_list_whatever_its_spell() {
    let shot = arrow("slow", 0.001, 20.);
    let (mut b, _, [one, two, _]) = field(shot.clone());
    let own = owner(&b);
    let Ranged {
        mut base,
        own: shooting,
        ..
    } = slow(shot);
    base.base.source = TargetSource::Input;
    base.base.include = false;
    let kind = Several {
        later: vec![],
        last: None,
        mounts: vec![],
        first_places: false,
    };
    let class = MultiAttack {
        refresh_target: None,
        base: Arc::new(Ranged {
            base,
            own: shooting,
            kind,
        }),
        additional: 1,
        delta: 0.1,
        events: false,
        first_actions: true,
        first_buffs: false,
        last_buffs: false,
        single_after_first: false,
        refresh_times: false,
        refresh_check: false,
        wait_attack: false,
        min_post: Fp::from(0),
    };
    let a = install(&mut b, own, spec(class));
    let selector = {
        let plain = arrow("none", 1., 1.);
        let id = fire(&mut b, &a, &plain, one);
        b.stop_shot(id);
        b.reset_shot_selector(id, None, &listed(&[one, two]))
    };
    b.ability_mut(&a).selector = Some(selector);
    for _ in 0..2 {
        assert!(b.cast_on(&a, Some(one), None, false));
        run_for(&mut b, 40);
        let shots = flying(&b, "slow");
        let lists = shots.iter().map(|&id| {
            let shot = b.shot(id);
            let list = &shot.payload.actions[ProjectileEvent::HitObject as usize];
            (shot.trace.unwrap().lock(&b).unwrap(), list.len())
        });
        assert_eq!(
            lists.collect::<Vec<_>>(),
            [(one, 1), (two, 0), (one, 0), (two, 0)]
        );
        for id in shots {
            b.stop_shot(id);
        }
        b.interrupt_ability(&a);
        b.reset_cooldown(&a, false);
    }
}

/// Its coroutines are on its own object, and go as that is off.
#[test]
fn what_a_shot_waits_for_ends_with_it() {
    let late = Advanced {
        delay_after: 30.,
        ..advanced(60.)
    };
    let shot = Arc::new(made("test", piercing(60.), vec![part(flight(), late)]));
    let (mut b, a, [one, ..]) = field(shot.clone());
    let id = fire(&mut b, &a, &shot, one);
    let host = b.shot(id).host;
    assert!(!b.host_running(host));
    run_for(&mut b, 10);
    assert!(b.host_running(host) && b.coroutine_host_active(host));
    b.stop_shot(id);
    assert!(!b.coroutine_host_active(host));
    run_for(&mut b, 1);
    assert!(!b.host_running(host));
    // The next one from the pool has the same object, on again and with nothing left of before.
    let id = fire(&mut b, &a, &shot, one);
    assert_eq!(b.shot(id).host, host);
    assert!(b.coroutine_host_active(host) && !b.host_running(host));
}

/// 29E4AA0: its object is off until its birth.
#[test]
fn a_shot_meets_nobody_before_its_birth() {
    let log = Log::default();
    let mut data = made(
        "test",
        piercing(60.),
        vec![Arc::new(Feels(log.clone(), round(0.2)))],
    );
    data.tree = Shipped::open()
        .projectile("projectile_frstar_s1")
        .unwrap()
        .tree
        .clone();
    data.base.delay = 9.;
    let shot = Arc::new(data);
    let (mut b, a, [one, ..]) = field(shot.clone());
    let wide = b.game().unwrap().stage().map.width as f32;
    let id = fire(&mut b, &a, &shot, one);
    for at in [b.root_position(one), [wide, 2., 0.]] {
        b.shot_mut(id).position = at;
        run_for(&mut b, 2);
        assert!(!b.borned(id));
        assert_eq!(log.take(), "");
    }
    let host = b.shot(id).host;
    assert!(!b.coroutine_host_active(host));
    assert!(b.places.part(id, 0).is_empty());
    b.shot_mut(id).position = b.root_position(one);
    while !b.borned(id) {
        run_for(&mut b, 1);
    }
    assert!(b.coroutine_host_active(host));
    assert_eq!(b.places.part(id, 0).len(), 1);
    run_for(&mut b, 1);
    let uid = b.instance_uid(one);
    assert!(log.take().starts_with(&format!("born {uid}+")));
}

/// 327E9E4 takes a Character alone, 327E060 anyone.
#[test]
fn an_enemy_has_no_managed_shots_to_emit_from() {
    let (mut b, owner, own, [one, ..]) = carrier();
    assert!(run(&mut b, owner, own, &[emit(json!({}))]));
    let shot = flying(&b, "projectile_arrow")[0];
    let ptr = ObjectPtr::new(&b, shot);
    b.managed_shots(one).push(ptr);
    let uid = b.add_buff(one, None, buff("enemy", &[])).unwrap().unwrap();
    let each = act(
        "EmitProjectileFromManagedProjectiles",
        json!({ "_targetType": "BUFF_OWNER", "_projectileKey": "projectile_arrow",
            "_useProjectileAsSource": true, "_addBbKeyForEachProjectile": "", "_addBbValue": 0.0,
            "_addBbDefaultValue": 0.0, "_copyBb": false }),
    );
    assert!(!run(&mut b, one, uid.uid, &[each.clone()]));
    assert_eq!(flying(&b, "projectile_arrow").len(), 1);
    assert!(run(&mut b, owner, own, &[each]));
    assert_eq!(flying(&b, "projectile_arrow").len(), 2);
    let ends = act(
        "FinishManagedProjectiles",
        json!({ "_targetType": "BUFF_OWNER" }),
    );
    assert!(run(&mut b, one, uid.uid, &[ends]));
    assert!(ptr.lock(&b).is_none());
}

#[test]
fn a_shot_keeps_its_unrounded_start_separate_from_source_and_flight() {
    let data = Arc::new(made("test", piercing(5.), vec![]));
    let (mut b, a, _) = field(data.clone());
    let start = [2.123456, 1.654321, 0.];
    let id = b
        .launch(Launch {
            data: &data,
            from: Origin::Ability(a),
            start: Aim::Fixed(start),
            target: Aim::None,
        })
        .unwrap();
    assert_ne!(b.shot(id).position, start);
    b.shot_mut(id).position = [4., 3., 0.];
    assert_eq!(b.shot(id).start_at, (start[0], start[1]));
    assert_ne!(b.shot(id).source_at, b.shot(id).start_at);
    let child = b
        .launch(Launch {
            data: &data,
            from: Origin::Projectile(id),
            start: Aim::None,
            target: Aim::None,
        })
        .unwrap();
    assert_eq!(b.shot(child).start_at, (4., 3.));
}

/// 29E55A4: a child takes the side of its parent as that is, and its source as it is now.
#[test]
fn a_child_has_the_side_of_its_parent_and_the_place_of_its_source() {
    let (mother, child) = (arrow("mother", 0.01, 9.), arrow("child", 0.01, 9.));
    let (mut b, a, [one, ..]) = field(mother.clone());
    let id = fire(&mut b, &a, &mother, one);
    let own = owner(&b);
    let launch = |b: &mut BattleController| {
        b.launch(Launch {
            data: &child,
            from: Origin::Projectile(id),
            start: Aim::None,
            target: Aim::None,
        })
        .unwrap()
    };
    b.unit_mut(own).side = BattleSide::Enemy;
    let next = launch(&mut b);
    assert_eq!(b.shot(next).side, BattleSide::Ally);
    assert_eq!(b.shot(next).player, b.shot(id).player);
    let [x, y, _] = b.root_position(own);
    assert_eq!(b.shot(next).source_at, (x, y));
    // Also of one that is gone.
    b.finish_me(own, Reason::Withdraw);
    run_for(&mut b, 3);
    let next = launch(&mut b);
    assert_eq!(
        (b.shot(next).side, b.shot(next).source_at),
        (BattleSide::Ally, (0., 0.))
    );
}

/// GenNextUniqueId 26897AC counts for the abilities and for the parts of projectiles alike.
#[test]
fn an_ability_and_a_part_count_on_from_each_other() {
    let shot = Arc::new(made(
        "test",
        simple(5.),
        vec![moves(1.), Spy::quiet(&Log::default())],
    ));
    let (mut b, a, [one, ..]) = field(shot.clone());
    let uids = |b: &BattleController, id| {
        let parts = b.shot(id).parts.iter().map(|part| part.uid);
        parts.collect::<Vec<_>>()
    };
    let id = fire(&mut b, &a, &shot, one);
    let first = uids(&b, id);
    let own = owner(&b);
    let ability: AbilityRef = install(&mut b, own, spec(basic()));
    let id = fire(&mut b, &a, &shot, one);
    let start = first[0];
    assert_eq!(first, [start, start + 1]);
    assert_eq!(b.ability(&ability).serial, start + 2);
    assert_eq!(uids(&b, id), [start + 3, start + 4]);
}

/// `projectile_frstar_s1` has a body that nobody turns and no movement at all: it stays, its time runs out, and then
/// it hits by force, arrives and hits all around.
#[test]
fn a_shot_without_a_movement_ends_by_its_time() {
    let shot = Shipped::open().projectile("projectile_frstar_s1").unwrap();
    let (mut b, a, [one, two, three]) = field(shot.clone());
    let id = fire(&mut b, &a, &shot, two);
    assert!(b.shot(id).movement.is_none());
    b.shot_mut(id).position = b.root_position(one);
    let (own, uid) = (ObjectPtr::new(&b, id), b.instance_uid(id));
    let mut ticks = 0;
    while own.lock(&b).is_some() {
        assert!(impacts(&b, uid).is_empty() && ticks < 9);
        run_for(&mut b, 1);
        ticks += 1;
    }
    let [one, two, three] = [one, two, three].map(|id| b.instance_uid(id));
    // Three steps are not quite 0.1f.
    assert_eq!(ticks, 4);
    assert_eq!(
        impacts(&b, uid),
        [(two, 1, 1), (one, 0, 1), (two, 0, 0), (three, 0, 1)]
    );
}
