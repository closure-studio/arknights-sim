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

type Impacts = Vec<(u32, u8, u8)>;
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
