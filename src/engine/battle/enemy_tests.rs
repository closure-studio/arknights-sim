//! Where enemies go, what holds them, what they cast and who blocks them (chapter 18 of
//! P5_BATTLE_FRAMEWORK.md).
use super::ability_component_tests::{animated, spec};
use super::ability_tests::{SLIME, SPOT, load};
use super::buff_service_tests::stacking;
use super::buff_tests::{buff, flagged, run_for, struck, stunning};
use super::lifecycle::Reason;
use super::modifier_tests::{Log, acts, brought, does};
use super::node_tests::{area, knockback, learn, run_as, with};
use super::push_tests::{FORCES, hound};
use super::search_tests::Finder;
use super::side_tests::{DATA, advance_until, find, start, template};
use super::*;
use crate::engine::action::BUFF;
use crate::engine::context::Snapshot;
use crate::engine::{
    Attribute, Blackboard, BlackboardValue, Flag, InstanceId, ObjectPtr, UnitEvent,
};
use crate::entity::cursor::{At, Slot};
use crate::entity::{AbilitySpec, ComponentKey, DamageType, EnemySkillSpec, EnemyState, Material};
use crate::math::{Vec2, round4};
use crate::parts::ENEMY_SKILLS;
use crate::parts::tile::TileHandler;
use crate::parts::unit::UNITS;
use crate::parts::unit::followers::Host;
use crate::stage::GridPosition;
use crate::stage::map::MotionMode;
use crate::stage::prefab::{BlockCondition, EnemyPrefab};
use crate::stage::route::{CheckpointData, RouteData};
use serde_json::json;
use std::sync::Arc;

const HOUND: &str = "enemy_1000_gopro_2";
const RIGHT: Vec2 = (1., 0.);

fn at(row: i32, col: i32) -> GridPosition {
    GridPosition { row, col }
}
fn drawn(before: &BattleController, now: &BattleController) -> usize {
    let next = |b: &BattleController, skipped| {
        let mut b = b.clone();
        for _ in 0..skipped {
            b.random_imp().value();
        }
        [0; 3].map(|_| b.random_imp().range_int(0, i32::MAX))
    };
    let own = next(now, 0);
    let mut all = 0..99;
    all.find(|&n| next(before, n) == own)
        .expect("the same stream")
}
fn main_of(id: InstanceId) -> At {
    let slot = Slot::Main;
    At { id, slot }
}
fn place(b: &BattleController, id: InstanceId) -> Vec2 {
    let (x, y) = b.enemy(id).map_position();
    (round4(x), round4(y))
}
fn state(b: &BattleController, id: InstanceId) -> EnemyState {
    b.enemy(id).state().unwrap()
}

fn plays(b: &BattleController, id: InstanceId, key: &str) -> bool {
    let unit = b.unit(id);
    let clip = unit.playback.as_ref().map(|p| &p.clip);
    clip.is_some_and(|clip| Arc::ptr_eq(clip, &unit.clips.0[key]))
}

fn shipped(key: &str) -> EnemyPrefab {
    crate::read::Log::load(|log| DATA.1.enemy(log, key).cloned()).unwrap()
}

fn hound_as(edit: impl FnOnce(&mut Run, usize)) -> (BattleController, InstanceId) {
    let mut run = load("main_01-01", &[]);
    let own = template(&run, HOUND);
    edit(&mut run, own);
    let mut b = start(run);
    advance_until(&mut b, |b| find(b, HOUND).is_some());
    let id = find(&b, HOUND).unwrap();
    (b, id)
}

fn turn_into(run: &mut Run, own: usize, key: &str) {
    let prefab = shipped(key);
    run.enemies[own].class = Arc::clone(&prefab.class);
    run.stage.enemies.0[own].prefab = Arc::new(prefab);
}

fn fight(edit: impl FnOnce(&mut Run, usize)) -> (BattleController, InstanceId, InstanceId) {
    let mut run = load("main_00-01", &[(SPOT, 160, (2, 6), 1)]);
    let own = template(&run, SLIME);
    // Neither dies of the other.
    for panel in [&mut run.squad[0].panel, &mut run.enemies[own].panel] {
        panel.set(Attribute::MaxHp, Fp::from(100_000));
    }
    edit(&mut run, own);
    let mut b = start(run);
    advance_until(&mut b, |b| {
        b.enemies().any(|(id, _)| b.blocker(id).is_some())
    });
    let (id, _) = b
        .enemies()
        .find(|&(id, _)| b.blocker(id).is_some())
        .unwrap();
    let spot = b.blocker(id).unwrap();
    (b, spot, id)
}

fn slimes(edit: impl FnOnce(&mut Run, usize)) -> (BattleController, [InstanceId; 2]) {
    let mut run = load("main_00-01", &[]);
    let own = template(&run, SLIME);
    edit(&mut run, own);
    let mut b = start(run);
    advance_until(&mut b, |b| b.enemies().count() == 2);
    let ids: Vec<_> = b.enemies().map(|(id, _)| id).collect();
    (b, [ids[0], ids[1]])
}

fn pair(key: &str) -> (BattleController, [InstanceId; 2]) {
    let (mut b, ids) = slimes(|_, _| {});
    let prefab = shipped(key);
    b.unit_mut(ids[1]).class = Arc::clone(&prefab.class);
    b.enemy_mut(ids[1]).prefab = Arc::new(prefab);
    (b, ids)
}

fn watch(b: &mut BattleController, id: InstanceId, log: &Log, events: &[BuffEvent]) {
    for &event in events {
        let log = log.clone();
        does(b, id, event, move |_, _| log.say(format!("{event:?}")));
    }
}

#[derive(Debug)]
struct Flow(Vec2);
impl TileHandler for Flow {
    fn carry(&self, _: &mut BattleController, _: InstanceId, _: GridPosition, velocity: &mut Vec2) {
        velocity.0 += self.0.0;
        velocity.1 += self.0.1;
    }
}

fn idle(escape: f32) -> AbilitySpec {
    let mut own = animated();
    (own.period, own.escape) = (1., Fp::from_float(escape));
    spec(own)
}

fn teach(run: &mut Run, own: usize, ability: AbilitySpec, edit: impl FnOnce(&mut EnemySkillSpec)) {
    let combat = &mut run.enemies[own].combat;
    let key = ComponentKey(combat.abilities.len());
    combat.abilities.push(ability);
    let mode = combat.modes[combat.default_mode].data.clone();
    combat.assigned.push((key, mode));
    let mut skill = EnemySkillSpec {
        path: 0,
        class: class("EnemySkill"),
        behaviours: Vec::new(),
        key: "Skill".into(),
        ability: key,
        trigger: None,
        mode: None,
        ranged: false,
        melee: true,
        asks_parents: false,
        limit: None,
        resets_main: false,
        waits_first: false,
        initial: 0.,
        ignores_silence: false,
        immune_stun: false,
        priority: 0,
        cooldown: 100.,
        cost: 0,
        board: Arc::default(),
    };
    edit(&mut skill);
    combat.enemy_skills.push(Arc::new(skill));
}
fn class(name: &str) -> Arc<dyn crate::entity::EnemySkillClass> {
    let read = crate::parts::find(ENEMY_SKILLS, name).unwrap();
    super::search_tests::part(&json!({}), read)
}
fn within(run: &mut Run, own: usize, radius: f32) -> crate::entity::TriggerId {
    let searches = Arc::make_mut(&mut run.enemies[own].combat.searches);
    Finder::circle(radius, json!({})).trigger(searches, "SelectorTrigger", json!({}))
}

fn point(kind: i32, position: GridPosition, time: f32) -> CheckpointData {
    CheckpointData {
        kind,
        time,
        position,
        reach_offset: (0., 0.),
        random_offset: false,
        reach_distance: 0.,
    }
}
fn along(checkpoints: Vec<CheckpointData>) -> RouteData {
    RouteData {
        checkpoints,
        ..RouteData::new(MotionMode::Walk, at(3, 0), at(3, 8))
    }
}

// 29D3C70 samples both multipliers again on the next step, not just at spawn.

// 2771FF8 returns false without listeners; 27721FC returns true after the walk.

// 2B97158 checks stun on landing, but 2B95894 leaves palsy to the next state.

// 2BB14B0 stops before considering a candidate even when its volume would fit.

// 2B89CD4 stops the slide after both notices; 2BB24D0 and 2BB2ACC do not stop it.

mod pulls;
