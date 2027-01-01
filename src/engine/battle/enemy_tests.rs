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

mod services;

const HOUND: &str = "enemy_1000_gopro_2";
const RIGHT: Vec2 = (1., 0.);

fn at(row: i32, col: i32) -> GridPosition {
    GridPosition { row, col }
}
/// How many numbers the battle has taken from its stream from `before` to `now`.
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

/// The hound of [`hound`] in a run that `edit` changes, which is told its place there.
fn hound_as(edit: impl FnOnce(&mut Run, usize)) -> (BattleController, InstanceId) {
    let mut run = load("main_01-01", &[]);
    let own = template(&run, HOUND);
    edit(&mut run, own);
    let mut b = start(run);
    advance_until(&mut b, |b| find(b, HOUND).is_some());
    let id = find(&b, HOUND).unwrap();
    (b, id)
}

/// Gives the enemy `own` the class and the root of the prefab `key`. It strikes as before.
fn turn_into(run: &mut Run, own: usize, key: &str) {
    let prefab = shipped(key);
    run.enemies[own].class = Arc::clone(&prefab.class);
    run.stage.enemies.0[own].prefab = Arc::new(prefab);
}

/// Spot and the first slime of main_00-01, which it has just blocked.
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

/// Two slimes of main_00-01, the first one ahead.
fn slimes(edit: impl FnOnce(&mut Run, usize)) -> (BattleController, [InstanceId; 2]) {
    let mut run = load("main_00-01", &[]);
    let own = template(&run, SLIME);
    edit(&mut run, own);
    let mut b = start(run);
    advance_until(&mut b, |b| b.enemies().count() == 2);
    let ids: Vec<_> = b.enemies().map(|(id, _)| id).collect();
    (b, [ids[0], ids[1]])
}

/// The first two enemies of main_00-01, of which only the second one is of the class of the prefab `key`.
fn pair(key: &str) -> (BattleController, [InstanceId; 2]) {
    let (mut b, ids) = slimes(|_, _| {});
    let prefab = shipped(key);
    b.unit_mut(ids[1]).class = Arc::clone(&prefab.class);
    b.enemy_mut(ids[1]).prefab = Arc::new(prefab);
    (b, ids)
}

/// Says which of these events the buffs of `id` hear.
fn watch(b: &mut BattleController, id: InstanceId, log: &Log, events: &[BuffEvent]) {
    for &event in events {
        let log = log.clone();
        does(b, id, event, move |_, _| log.say(format!("{event:?}")));
    }
}

/// 2B7CA2C, 2B912B8, 2B91114: its delay counts down before it is asked for, a start tile can spare it, and by
/// the switch of the server it is one of the enemies of its tile at once or only afterwards. Fifteen steps are a
/// little less than half a second.
#[test]
fn an_enemy_waits_to_be_born_and_comes_onto_its_tile_then() {
    for (spared, later, expected) in [(false, true, 16), (true, true, 1), (false, false, 16)] {
        let mut run = load("main_01-01", &[]);
        let own = template(&run, HOUND);
        let prefab = Arc::make_mut(&mut run.stage.enemies.0[own].prefab);
        (prefab.delay, prefab.only_on_start) = (0.5, spared);
        learn(&mut run);
        let mut b = BattleController::new(0);
        b.set_remote(Remote {
            delay_tile_update: later,
            ..Remote::default()
        });
        b.record_trace();
        b.start_game(Arc::new(run));
        advance_until(&mut b, |b| find(b, HOUND).is_some());
        let id = find(&b, HOUND).unwrap();
        let mut ticks = 0;
        while state(&b, id) == EnemyState::Born {
            assert_eq!(b.enemies_on(at(3, 0)).contains(&id), !later);
            run_for(&mut b, 1);
            ticks += 1;
        }
        assert_eq!(ticks, expected, "{spared} {later}");
        assert!(b.enemies_on(at(3, 0)).contains(&id));
    }
}

/// A belt that gives everybody this velocity.
#[derive(Debug)]
struct Flow(Vec2);
impl TileHandler for Flow {
    fn carry(&self, _: &mut BattleController, _: InstanceId, _: GridPosition, velocity: &mut Vec2) {
        velocity.0 += self.0.0;
        velocity.1 += self.0.1;
    }
}

/// 29D53EC, 29D56D8, 29D5B54.
#[test]
fn a_belt_carries_by_half_tiles_up_to_what_stops_it() {
    let (b, id) = hound();
    let carried = |b: &BattleController, from: Vec2, flow: Vec2, dt: f32| {
        let mut b = b.clone();
        let tile = GridPosition::from_vector_position(from.0, from.1);
        let belt: Arc<dyn TileHandler> = Arc::new(Flow(flow));
        b.set_position(id, from);
        b.update_current_tile(id, false);
        b.tile_handler(tile, &belt, true);
        b.ride_belt(id, Fp::from_float(dt));
        let end = place(&b, id);
        b.set_position(id, from);
        b.update_current_tile(id, false);
        b.tile_handler(tile, &belt, false);
        b.ride_belt(id, Fp::from_float(dt));
        assert_eq!(place(&b, id), from);
        end
    };
    // The third skill of char_4235_thumpy, locked to the right, over the edge of a tile.
    assert_eq!(carried(&b, (0.6, 3.), (-0.8, 0.), 0.25), (0.4, 3.));
    // Over open ground it is one way, and before a wall the steps up to it stay.
    assert_eq!(carried(&b, (4., 3.), (0., 1.1), 1.), (4., 4.1));
    assert_eq!(carried(&b, (3., 3.), (0., 1.1), 1.), (3., 3.3667));
    // To the side it is the edge of its body that stops.
    assert_eq!(carried(&b, (4., 4.), (0.8, 0.), 1.), (4.3, 4.));
    // A hole takes everybody.
    let mut b = b;
    let hole = b.running_game().stage.map.tile_mut(at(4, 3));
    hole.kinds |= 2;
    assert_eq!(carried(&b, (3., 3.), (0., 1.1), 1.), (3., 4.1));
}

/// 2B8D86C, and 2B8D4C0 before it asks who is alive.
#[test]
fn the_way_is_sampled_by_its_chord_and_the_height_goes_on_after_death() {
    let (mut b, id) = hound();
    let dt = Fp::from_float(1. / 30.);
    let mut go = |xs: [f32; 5]| {
        for x in xs {
            b.set_position(id, (x, 3.));
            b.enemy_mut(id).sample_travel(dt);
        }
        let travel = b.enemy(id).travel;
        (travel.distance, travel.invalid)
    };
    assert_eq!(go([1., 2., 3., 1., 0.]), (0., 0));
    assert_eq!(go([1., 2., 3., 4., 5.]), (5., 1));
    run_for(&mut b, 1);
    let from = b.enemy(id).high;
    b.enemy_mut(id).height.target = -1.;
    let rises = |b: &mut BattleController| {
        run_for(b, 2);
        round4(b.enemy(id).high - from)
    };
    assert_eq!(rises(&mut b), 0.2);
    b.suicide(id, false, true);
    assert_eq!(rises(&mut b), 0.4);
}

/// An ability that lasts a second and does nothing.
fn idle(escape: f32) -> AbilitySpec {
    let mut own = animated();
    (own.period, own.escape) = (1., Fp::from_float(escape));
    spec(own)
}

/// Gives the enemy `own` such a skill, for its combat and ready at first but for what `edit` changes.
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
/// A trigger with a range of `radius`.
fn within(run: &mut Run, own: usize, radius: f32) -> crate::entity::TriggerId {
    let searches = Arc::make_mut(&mut run.enemies[own].combat.searches);
    Finder::circle(radius, json!({})).trigger(searches, "SelectorTrigger", json!({}))
}

/// 2B94E20 and 2B9E378: the first skill that triggers settles the priority, not the first one of all, and
/// DISABLE_COMBAT only stops the strike without a skill. From afar one without a trigger of its own asks that
/// of the attack in the first round, and the second one brings those for the combat as well.
#[test]
fn the_first_skill_that_triggers_settles_the_priority() {
    let skills = |run: &mut Run, own: usize| {
        let nobody = within(run, own, 0.01);
        let kinds = [(1, Some(nobody), true), (0, None, true), (0, None, false)];
        for (priority, trigger, ranged) in kinds {
            teach(run, own, idle(0.), |skill| {
                (skill.priority, skill.trigger, skill.ranged) = (priority, trigger, ranged);
                skill.limit = Some(1);
            });
        }
        let trigger = within(run, own, 1.5);
        let mode = &mut run.enemies[own].combat.modes[0];
        (mode.attack, mode.trigger) = (mode.combat, Some(trigger));
    };
    let mut run = load("main_00-01", &[(SPOT, 160, (2, 6), 1)]);
    let own = template(&run, SLIME);
    skills(&mut run, own);
    let mut b = start(run);
    advance_until(&mut b, |b| {
        let mut skills = b.enemies().flat_map(|(_, enemy)| &enemy.skills);
        skills.any(|own| own.used > 0)
    });
    run_for(&mut b, 30);
    let id = b.enemies().next().unwrap().0;
    // As if nothing had been cast yet.
    let ready = |b: &mut BattleController, used| {
        for skill in &mut b.enemy_mut(id).skills {
            (skill.used, skill.timer.remaining) = (used, Fp::from(0));
        }
        let main = b.raw_channel(id, super::ability::Channel::Combat).unwrap();
        b.ability_mut(&main).cooldown.remaining = Fp::from(0);
    };
    ready(&mut b, 0);
    let picks = |b: &BattleController, melee: bool| {
        // What each seed takes, by its first draw from the stream, and how often it draws.
        [0; 8].map({
            let mut b = b.clone();
            move |_| {
                let mut now = b.clone();
                let which = b.random_imp().range_int(0, 2) as usize;
                let before = now.clone();
                let pick = if melee {
                    now.pick_combat(id)
                } else {
                    now.pick_attack(id);
                    now.enemy_mut(id).pick.take()
                };
                (which, pick.map(|pick| pick.skill), drawn(&before, &now))
            }
        })
    };
    // One draw of the two, in their order. A single one takes nothing from the stream (2B9E934, 2B9FE58).
    for melee in [true, false] {
        let all = picks(&b, melee);
        for (which, pick, draws) in all {
            assert_eq!((pick, draws), (Some(Some(1 + which)), 1), "{melee}");
        }
        assert!(
            [0, 1]
                .iter()
                .all(|which| all.iter().any(|own| own.0 == *which))
        );
    }
    let takes = |b: &BattleController, melee, pick: Option<Option<usize>>| {
        for own in picks(b, melee) {
            assert_eq!((own.1, own.2), (pick, 0), "{melee}");
        }
    };
    // The last one for the combat alone does not begin an attack.
    b.enemy_mut(id).skills[1].used = 1;
    takes(&b, false, Some(None));
    b.enemy_mut(id).skills[0].trigger = None;
    takes(&b, true, Some(Some(0)));
    takes(&b, false, Some(Some(0)));
    b.add_buff(id, None, flagged("weary", Flag::DisarmedCombat))
        .unwrap();
    takes(&b, true, Some(Some(0)));
    ready(&mut b, 1);
    takes(&b, true, None);
}

/// 27AC698: `_ignoreSilence` spares it the stun as well, and nothing spares it the rest.
#[test]
fn a_skill_that_ignores_silence_ignores_a_stun() {
    let (b, _, id) = fight(|run, own| {
        for ignores in [true, false] {
            teach(run, own, idle(0.), |skill| skill.ignores_silence = ignores);
        }
        teach(run, own, idle(0.), |skill| skill.cost = 1);
    });
    let ready = |flag| {
        let mut b = b.clone();
        if let Some(flag) = flag {
            b.add_buff(id, None, flagged("held", flag)).unwrap();
        }
        [0, 1, 2].map(|i| b.enemy_skill_triggers(id, i, true, false))
    };
    assert_eq!(ready(None), [true, true, false]);
    assert_eq!(ready(Some(Flag::Silenced)), [true, false, false]);
    assert_eq!(ready(Some(Flag::Stunned)), [true, false, false]);
    assert_eq!(ready(Some(Flag::SkillNotActivatable)), [false; 3]);
}

/// 2B9F4D8 before OnAfterAttack: the time after which it may leave is that of the ability that has just ended,
/// to the tick. Without anybody to strike it does not even come in (2B94C24).
#[test]
fn an_enemy_stays_in_combat_until_its_last_strike_lets_it_go() {
    let (mut b, spot, id) = fight(|run, own| teach(run, own, idle(7.8), |_| {}));
    let skill = |b: &BattleController| b.enemy(id).skills[0].clone();
    let over = |b: &BattleController| {
        let own = skill(b);
        own.used == 1 && !b.ability(&own.ability).cast.active
    };
    advance_until(&mut b, over);
    b.suicide(spot, false, true);
    let mut ticks = 0;
    while state(&b, id) == EnemyState::Combat {
        run_for(&mut b, 1);
        ticks += 1;
    }
    assert_eq!(ticks, 235);
    assert_eq!(state(&b, id), EnemyState::Move);
    b.request_state(id, EnemyState::Combat as i32);
    assert_eq!(state(&b, id), EnemyState::Move);
}

/// TriggerEnemySkill 2B7FA98.
#[test]
fn a_skill_that_is_asked_for_is_cast_in_its_state_or_with_the_next_attack() {
    let teaches = |run: &mut Run, own: usize| {
        for ranged in [true, false] {
            teach(run, own, idle(0.), |skill| {
                (skill.ranged, skill.melee) = (ranged, !ranged);
                skill.key = if ranged { "far" } else { "near" }.into();
                // By itself it casts neither.
                skill.initial = 1000.;
            });
        }
    };
    let index = |b: &BattleController, id, key: &str| {
        let mut skills = b.enemy(id).skills.iter();
        skills.position(|own| &*own.spec.key == key).unwrap()
    };
    let active = |b: &BattleController, id, i: usize| {
        let own = &b.enemy(id).skills[i];
        b.ability(&own.ability).cast.active
    };
    let (mut b, id) = hound_as(teaches);
    run_for(&mut b, 2);
    assert_eq!(state(&b, id), EnemyState::Move);
    let (far, near) = (index(&b, id, "far"), index(&b, id, "near"));
    assert!(!b.trigger_enemy_skill(id, near, None, false));
    let mut held = b.clone();
    held.add_buff(id, None, stunning()).unwrap();
    run_for(&mut held, 1);
    assert!(!held.trigger_enemy_skill(id, far, None, false));
    // From here it only says that it has asked, whatever becomes of the cast.
    let ability = b.enemy(id).skills[far].ability.clone();
    let mut cools = b.clone();
    cools.ability_mut(&ability).cooldown.restart();
    assert!(cools.trigger_enemy_skill(id, far, Some(id), false));
    assert_eq!(state(&cools, id), EnemyState::Move);
    assert!(b.trigger_enemy_skill(id, far, Some(id), false));
    assert_eq!(state(&b, id), EnemyState::Attack);
    assert!(active(&b, id, far));
    assert!(!b.trigger_enemy_skill(id, far, Some(id), false));

    let (mut b, spot, id) = fight(teaches);
    advance_until(&mut b, |b| state(b, id) == EnemyState::Combat);
    assert!(b.trigger_enemy_skill(id, near, Some(spot), true));
    assert!(active(&b, id, near));
    let own = b.enemy(id).skills[near].ability.clone();
    assert!(b.enemy(id).casted[1] == Some(own));
    assert!(!b.trigger_enemy_skill(id, near, Some(spot), true));
}

/// Like Flame: the target dies during the pre-delay while the ability's period is overridden.
#[test]
fn losing_the_target_preserves_the_skill_and_main_periods() {
    let (mut b, spot, id) = fight(|run, own| {
        let mut attack = animated();
        attack.delay = 0.5;
        attack.source = crate::entity::TargetSource::Input;
        attack.include = true;
        teach(run, own, spec(attack), |_| {});
    });
    let skill = b.enemy(id).skills[0].ability.clone();
    let main = b.raw_channel(id, super::ability::Channel::Combat).unwrap();
    advance_until(&mut b, |b| b.ability(&skill).cast.predelay);
    b.update_cooldown(&skill, Fp::from(0), true, false);
    b.update_cooldown(&main, Fp::from(7), true, false);
    b.suicide(spot, false, true);
    advance_until(&mut b, |b| !b.ability(&skill).cast.active);
    assert_eq!(
        b.ability(&skill).cast.reason,
        Some(crate::entity::FinishReason::TargetDead)
    );
    for (a, period) in [(skill, 0), (main, 7)] {
        let timer = &b.ability(&a).cooldown;
        assert_eq!(
            (timer.period, timer.remaining),
            (Fp::from(period), Fp::from(0))
        );
    }
}

/// 27AC364, 27AE778 and 27ADF10: the period after each cast, how often it can be cast, and whether its end
/// keeps the strike waiting once more.
#[test]
fn a_cast_sets_the_next_period_and_its_end_can_reset_the_strike() {
    let mut board = Blackboard::default();
    // The list ends at the gap.
    for (key, value) in [("cooldown_0", 2.), ("cooldown_1", 3.), ("cooldown_3", 9.)] {
        board.put(key, BlackboardValue::Number(value));
    }
    let (mut b, _, id) = fight(|run, own| {
        teach(run, own, idle(0.), |skill| {
            skill.class = class("EnemySkillWithCooldownVariable");
            (skill.initial, skill.cooldown, skill.limit) = (0.5, 4., Some(3));
            skill.board = Arc::new(board);
        });
    });
    let period = |b: &BattleController| b.enemy(id).skills[0].timer.period;
    let mut periods = vec![period(&b)];
    for used in 1..=3 {
        advance_until(&mut b, |b| b.enemy(id).skills[0].used == used);
        periods.push(period(&b));
    }
    assert_eq!(periods, [0.5, 2., 3., 4.].map(Fp::from_float));
    b.enemy_mut(id).skills[0].timer.remaining = Fp::from(0);
    assert!(!b.enemy_skill_available(id, 0));

    let left = |resets| {
        let (mut b, _, id) = fight(|run, own| {
            teach(run, own, idle(0.), |skill| {
                (skill.resets_main, skill.waits_first) = (resets, true);
            });
        });
        let over = |b: &BattleController| {
            let own = &b.enemy(id).skills[0];
            own.used == 1 && !b.ability(&own.ability).cast.active
        };
        advance_until(&mut b, over);
        let main = b.raw_channel(id, super::ability::Channel::Combat).unwrap();
        b.ability(&main).cooldown.remaining.as_float()
    };
    // Its strikes are 1.7 seconds apart, and the skill takes one of them.
    assert!((left(false) - 0.7).abs() < 0.05);
    assert!((left(true) - 1.7).abs() < 0.05);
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

/// 2978940, 2975B48: a patrol goes back to its first point, and a route can lead through the centre of each
/// tile.
#[test]
fn an_enemy_patrols_and_goes_through_the_centres_that_its_route_asks_for() {
    let (mut b, id) = hound();
    let points = [(0, 1), (8, 2), (8, 3)];
    let points = points.map(|(kind, col)| point(kind, at(3, col), 0.));
    let route = b.generate_route(along(points.to_vec()));
    let mut patrol = b.clone();
    patrol.reassign_route(id, route, 0);
    let mut order = vec![0];
    while order.len() < 6 {
        run_for(&mut patrol, 1);
        let next = patrol.enemy(id).cursor_index();
        if order.last() != Some(&next) {
            order.push(next);
        }
        assert!(patrol.fixed_frame_cnt() < 6000);
    }
    assert_eq!(order, [0, 1, 2, 1, 2, 1]);

    // How near to the centre of (3, 1) it comes from the edge of the road.
    let nearest = |every_tile_center| {
        let mut b = b.clone();
        let route = b.generate_route(RouteData {
            every_tile_center,
            ..along(Vec::new())
        });
        b.set_position(id, (0., 3.2));
        b.reassign_route(id, route, 0);
        let mut least = f32::MAX;
        while b.enemy(id).map_position().0 < 1.5 {
            run_for(&mut b, 1);
            let (x, y) = b.enemy(id).map_position();
            least = least.min(((x - 1.).powi(2) + (y - 3.).powi(2)).sqrt());
        }
        least
    };
    assert!(nearest(true) < 0.06 && nearest(false) > 0.1);
}

/// 29D4AC4 and 29D4180: it shuns what it can walk over but does not like to, and a level can switch off that it
/// steers.
#[test]
fn an_enemy_shuns_a_hole_and_starts_at_once_without_steering() {
    let (mut b, id) = hound();
    let mut force = |cost| {
        let map = &mut b.running_game().stage.map;
        map.tile_mut(at(3, 5)).cost = cost;
        let from = (4.2, 3.);
        crate::entity::obstacle_force(map, MotionMode::Walk, 0.2, from, from)
    };
    assert_eq!(force(1), (0., 0.));
    assert_eq!(force(1_000_000), (-1., 0.));
    b.unit_mut(id).overwrite(Attribute::MoveSpeed, Fp::from(1));
    let first = |b: &BattleController, steering| {
        let mut b = b.clone();
        b.running_game().stage.steering = steering;
        b.move_delta(id, RIGHT, 0.0625).0
    };
    assert_eq!((first(&b, false), first(&b, true)), (0.03125, 0.015_625));
}

#[test]
fn a_moving_enemy_picks_up_slow_down_without_reentering_move() {
    let (mut b, id) = hound();
    advance_until(&mut b, |b| state(b, id) == EnemyState::Move);
    let speed = b.unit(id).playback.as_ref().unwrap().speed;
    b.overwrite_raw(id, Attribute::SlowDown, Fp::from_float(0.5), true);
    assert_eq!(state(&b, id), EnemyState::Move);
    assert_eq!(b.unit(id).playback.as_ref().unwrap().speed, speed * 0.5);
}

// 29D3C70 samples both multipliers again on the next step, not just at spawn.
#[test]
fn movement_reads_the_live_speed_and_stage_multiplier_on_each_step() {
    let (mut b, id) = hound();
    b.running_game().stage.steering = false;
    for (speed, scale, expected) in [(1, 1., 1.), (2, 1., 2.), (2, 1.5, 3.)] {
        b.unit_mut(id)
            .overwrite(Attribute::MoveSpeed, Fp::from(speed));
        b.running_game().stage.move_multiplier = Fp::from_float(scale);
        let dt = 0.0625;
        assert_eq!(b.move_delta(id, RIGHT, dt), (expected * dt, 0.));
    }
}

#[test]
fn changing_path_before_the_main_cursor_still_changes_motion() {
    let (mut b, id) = hound();
    b.enemy_mut(id).cursors[Slot::Main as usize] = None;
    b.change_path(id, MotionMode::Fly);
    assert_eq!(b.enemy(id).motion(), MotionMode::Fly);
    assert_eq!(b.enemy(id).path, MotionMode::Fly);
    assert!(!b.has_cursor(main_of(id)));
}

/// 2B86D84 and TransportInternal 2B83B00: another cursor begins its first point and only takes over the number,
/// so that nothing is left of the time that the old one still had to wait.
#[test]
fn another_way_keeps_the_number_of_the_point_but_not_its_time() {
    let (mut b, id) = hound();
    let log = Log::default();
    watch(&mut b, id, &log, &[BuffEvent::MotionModeChanged]);
    let points = vec![point(0, at(3, 1), 0.), point(1, at(0, 0), 5.)];
    let route = b.generate_route(along(points));
    b.reassign_route(id, route.clone(), 0);
    advance_until(&mut b, |b| b.enemy(id).cursor_index() == 1);
    run_for(&mut b, 30);
    assert_eq!(b.enemy(id).cursor_index(), 1);
    let mut other = b.clone();
    b.change_path(id, MotionMode::Fly);
    let own = b.cursor(main_of(id));
    assert!(own.index == 1 && own.data.every_checkpoint);
    assert_eq!(log.take(), "MotionModeChanged");
    run_for(&mut b, 1);
    assert_eq!(b.enemy(id).cursor_index(), 2);

    let there = (5., 3.);
    other.transport(id, (route, 1), there, (-1., 0.));
    assert_eq!((place(&other, id), other.unit(id).left), (there, true));
    assert_eq!(other.enemies_on(at(3, 5)), [id]);
    run_for(&mut other, 1);
    assert_eq!(other.enemy(id).cursor_index(), 2);
}

/// 2B981B8, 2B98348, 2B98410: two bounds for two events, and one that rises while it slides changes over at once.
#[test]
fn an_enemy_that_slides_hears_of_the_tiles_beside_it_by_two_bounds() {
    let (mut b, id) = hound();
    run_for(&mut b, 1);
    let log = Log::default();
    let events = [
        BuffEvent::EnterUnbalancedState,
        BuffEvent::CollideWithHighland,
        BuffEvent::EnterLevitateState,
    ];
    watch(&mut b, id, &log, &events);
    // The place at which it would touch the wall at (4, 2).
    let (mut low, mut high) = (3., 3.5);
    for _ in 0..20 {
        let y = (low + high) / 2.;
        b.set_position(id, (2., y));
        let map = b.map();
        if b.enemy(id).beside_highland(map, 0.) {
            high = y;
        } else {
            low = y;
        }
    }
    let slides = |away: f32, rises: bool| {
        let mut b = b.clone();
        b.set_position(id, (2., low - away));
        let beside = brought(&mut b, id, &[UnitEvent::BesideHighland]);
        b.knock_back(id, RIGHT, FORCES[4], true);
        if rises {
            b.add_buff(id, None, flagged("up", Flag::Levitate)).unwrap();
        }
        run_for(&mut b, 1);
        let count = beside.lock().unwrap().len();
        (log.take(), count, state(&b, id))
    };
    let near = "EnterUnbalancedState CollideWithHighland".to_owned();
    assert_eq!(slides(0.003, false), (near, 1, EnemyState::Unbalance));
    let far = "EnterUnbalancedState".to_owned();
    assert_eq!(slides(0.007, false), (far, 1, EnemyState::Unbalance));
    assert_eq!(slides(0.02, false).1, 0);
    let (log, _, next) = slides(0.02, true);
    assert_eq!(log, "EnterUnbalancedState EnterLevitateState");
    assert_eq!(next, EnemyState::Levitate);
}

/// 2BA4918, 2BA4A38: a push fills the count of the hits of EnemyRistar, however far it was, and nothing moves it.
/// 2B59FE8, 2B5A0C8: BounceEnemy has no material while something pulls it.
#[test]
fn a_class_answers_a_push_and_a_pull_in_its_own_way() {
    let (mut b, id) = hound_as(|run, own| turn_into(run, own, "enemy_1334_ristar"));
    run_for(&mut b, 2);
    let mut counter = with(buff("enemy_ristar_hit_counter", &[]), &[]);
    let board = Arc::make_mut(&mut counter.board);
    for (key, value) in [("hit_count", 3.), ("max_hit_count", 20.)] {
        board.put(key, BlackboardValue::Number(value));
    }
    let uid = b.put(id, None, counter);
    let source = ObjectPtr::new(&b, id);
    assert!(!b.begin_pull(id, source, RIGHT, 100.));
    b.knock_back(id, RIGHT, 1., true);
    let board = b.unit(id).buffs.board(uid).cloned();
    assert_eq!(b.board(board.as_ref()).int("hit_count"), Some(20));
    assert_eq!(state(&b, id), EnemyState::Move);

    // The material of its shipped prefab is not exported.
    let coat = Material {
        friction: 0.,
        bounce: 1.,
    };
    let (mut b, id) = hound_as(|run, own| {
        let name = "Torappu.Battle.BounceEnemy";
        let (.., read) = UNITS.iter().find(|(known, ..)| *known == name).unwrap();
        run.enemies[own].class = super::search_tests::part(&json!({}), read);
        let prefab = Arc::make_mut(&mut run.stage.enemies.0[own].prefab);
        prefab.body.solid.as_mut().unwrap().material = coat;
    });
    run_for(&mut b, 2);
    let bounce = |b: &BattleController| b.enemy(id).body.solid.unwrap().material.bounce;
    let source = ObjectPtr::new(&b, id);
    assert!(b.begin_pull(id, source, RIGHT, 100.));
    assert_eq!((bounce(&b), state(&b, id)), (0., EnemyState::Unbalance));
    b.end_pull(id, source);
    assert_eq!(bounce(&b), 1.);
}

/// 2B91F88, 2BA07A0, 2B92280: fear draws among the tiles that can be reached within five steps and drops the
/// others, and attraction asks for no distance. Without either it stays on its tile, and a way that is not at
/// its end is kept.
#[test]
fn what_leads_an_enemy_away_is_a_way_of_its_own() {
    let (mut b, id) = hound();
    run_for(&mut b, 1);
    b.set_position(id, (2., 3.));
    let ends = |b: &BattleController, slot| b.cursor(At { id, slot }).data.end;
    let add = |b: &mut BattleController, flag| {
        let own = b.add_buff(id, None, flagged("leads", flag)).unwrap();
        own.unwrap()
    };
    for seed in 0..4 {
        let mut b = b.clone();
        for _ in 0..seed {
            b.random_imp().range_int(0, 2);
        }
        let own = add(&mut b, Flag::Feared);
        b.add_fear(id, own, &[at(3, 8), at(3, 5), at(5, 1)]);
        assert_eq!(ends(&b, Slot::Fear), at(3, 5));
        let fear = At {
            id,
            slot: Slot::Fear,
        };
        let route = b.cursor(fear).route.clone();
        b.update_fear(id, false);
        assert!(b.cursor(fear).route == route);
        b.update_fear(id, true);
        assert!(b.cursor(fear).route != route);
        run_for(&mut b, 30);
        assert!(b.enemy(id).map_position().0 > 2.5);
    }
    let mut lost = b.clone();
    let own = add(&mut lost, Flag::Feared);
    lost.add_fear(id, own, &[at(3, 8), at(5, 1)]);
    assert_eq!(ends(&lost, Slot::Fear), at(3, 2));

    let own = add(&mut b, Flag::Attracted);
    b.attract(id, own, at(3, 8));
    assert_eq!(ends(&b, Slot::Attract), at(3, 8));
    b.attract(id, own, at(5, 1));
    assert_eq!(ends(&b, Slot::Attract), at(3, 2));
}

// 2771FF8 returns false without listeners; 27721FC returns true after the walk.
#[test]
fn overflow_combines_the_replies_but_walks_every_stack() {
    let (mut b, id) = hound();
    let added = b.stage().palsy.0 + 2;
    assert!(!b.overflow_palsy(id, added));
    let log = Log::default();
    watch(&mut b, id, &log, &[BuffEvent::PalsyOverflow]);
    assert!(!b.overflow_palsy(id, added - 2));
    assert!(b.overflow_palsy(id, added));
    assert_eq!(log.take(), "PalsyOverflow PalsyOverflow");
}

// 2B97158 checks stun on landing, but 2B95894 leaves palsy to the next state.
#[test]
fn a_palsied_enemy_that_comes_down_first_walks() {
    let (mut b, id) = hound();
    run_for(&mut b, 1);
    let log = Log::default();
    let events = [
        BuffEvent::EnterLevitateState,
        BuffEvent::BeforeExitLevitateState,
        BuffEvent::EnterGroundBoundState,
        BuffEvent::BeforeExitGroundBoundState,
        BuffEvent::TriggerPalsy,
        BuffEvent::PalsyOverflow,
    ];
    watch(&mut b, id, &log, &events);
    let up = b.add_buff(id, None, flagged("up", Flag::Levitate));
    let up = up.unwrap().unwrap();
    run_for(&mut b, 1);
    assert_eq!(state(&b, id), EnemyState::Levitate);
    assert_eq!(log.take(), "EnterLevitateState");
    for (flag, states) in [
        (Flag::Palsying, [EnemyState::Move, EnemyState::Palsy]),
        (Flag::Stunned, [EnemyState::Stun, EnemyState::Stun]),
    ] {
        let mut b = b.clone();
        b.add_buff(id, None, flagged("held", flag)).unwrap();
        b.end_buff(id, up.uid);
        run_for(&mut b, 1);
        let first = state(&b, id);
        let walks = b.unit(id).playback.is_some();
        run_for(&mut b, 1);
        assert_eq!([first, state(&b, id)], states);
        // Stop 2B959B0. There is no Stun clip.
        let plays = [walks, b.unit(id).playback.is_some()];
        assert_eq!(plays, [flag == Flag::Palsying, false]);
        let shakes = if flag == Flag::Palsying {
            " TriggerPalsy"
        } else {
            ""
        };
        assert_eq!(log.take(), format!("BeforeExitLevitateState{shakes}"));
    }
    // What binds it later wins, and it hears of that as well (2BB02A4).
    let down = b.add_buff(id, None, flagged("down", Flag::GroundBound));
    run_for(&mut b, 1);
    assert_eq!(state(&b, id), EnemyState::Move);
    // 2B91AF8 sees the bind before the first step updates the blackboard (2B7BE04).
    assert!(b.moves_by_itself(id));
    assert!(plays(&b, id, "Idle"));
    b.end_buff(id, down.unwrap().unwrap().uid);
    run_for(&mut b, 1);
    let heard = "EnterGroundBoundState BeforeExitLevitateState BeforeExitGroundBoundState";
    assert_eq!(log.take(), format!("{heard} EnterLevitateState"));

    for _ in 0..3 {
        b.put(id, None, stacking("palsy[stack]"));
    }
    // One too many is found as it changes sides.
    let mut other = b.clone();
    other.put(id, None, stacking("palsy[stack]"));
    other.switch_side(id, BattleSide::Enemy);
    assert_eq!(log.take(), "PalsyOverflow");
    let limit = b.add_buff(id, None, buff("limit", &[])).unwrap().unwrap();
    b.limit_palsy(id, limit, true);
    assert_eq!(log.take(), "PalsyOverflow");
    b.limit_palsy(id, limit, false);
    b.overflow_palsy(id, 2);
    assert_eq!(log.take(), "PalsyOverflow");
}

/// 2B82DA4, 2B825EC, 2B829FC, 2B9B3E0: only where it can stand does a blink let go of anybody, and one with a time
/// lands while it is hidden.
#[test]
fn an_enemy_blinks_only_to_where_it_can_stand() {
    let (b, spot, id) = fight(|_, _| {});
    let blocker = |b: &BattleController| b.blocker(id);
    let mut stays = b.clone();
    assert!(!stays.blink_to_tile(id, at(1, 5), true));
    assert_eq!(blocker(&stays), Some(spot));
    let mut tile = b.clone();
    assert!(tile.blink_to_tile(id, at(3, 4), true));
    assert_eq!((blocker(&tile), place(&tile, id)), (None, (4., 3.)));
    // It asks for no tile here.
    let mut any = b.clone();
    any.force_position(id, (5., 1.));
    assert_eq!((blocker(&any), place(&any, id)), (None, (5., 1.)));

    let (mut b, id) = hound();
    run_for(&mut b, 2);
    let from = b.enemy(id).map_position();
    let mut now = b.clone();
    assert!(now.blink(id, 2., None, false));
    assert_eq!(state(&now, id), EnemyState::Move);
    assert!((now.enemy(id).map_position().0 - from.0 - 2.).abs() < 0.01);
    let time = BlinkTime {
        hidden: 0.5,
        whole_clips: false,
    };
    assert!(b.blink(id, 2., Some(time), false));
    assert_eq!(state(&b, id), EnemyState::Blink);
    // The hound has no clip for it, so it is there at once, and hidden for its time.
    let there = b.enemy(id).map_position();
    assert!((there.0 - from.0 - 2.).abs() < 0.01);
    assert!(b.unit(id).has(Flag::Invincible));
    run_for(&mut b, 14);
    let now = (state(&b, id), b.enemy(id).map_position());
    assert_eq!(now, (EnemyState::Blink, there));
    run_for(&mut b, 1);
    assert_eq!(state(&b, id), EnemyState::Move);
}

/// 2B9D8B4.
#[test]
fn an_enemy_takes_its_step_in_the_update_that_ends_its_dialog() {
    let (mut b, id) = hound();
    run_for(&mut b, 2);
    b.enemy_mut(id).dialog = true;
    run_for(&mut b, 1);
    assert_eq!(state(&b, id), EnemyState::Dialog);
    let step = |b: &mut BattleController| {
        let from = b.enemy(id).map_position().0;
        run_for(b, 1);
        b.enemy(id).map_position().0 > from
    };
    assert!(step(&mut b));
    // A rest of one update holds it for that one.
    b.unit_mut(id).dialog_left = Fp::from_raw(1);
    assert_eq!([step(&mut b), step(&mut b)], [false, true]);
    b.enemy_mut(id).dialog = false;
    assert!(step(&mut b));
    assert_eq!(state(&b, id), EnemyState::Move);
}

/// 2BA128C and 2B80204: what else a blocker needs, and that its reach is a question of its own.
#[test]
fn a_blocker_is_asked_for_its_buffs_and_apart_from_that_for_its_reach() {
    let (mut b, spot, id) = fight(|_, _| {});
    b.release_block(id);
    let pair = || vec![["own".to_owned(), "by".to_owned()]];
    let asks = |condition: BlockCondition, own: bool, by: bool| {
        let mut b = b.clone();
        b.enemy_mut(id).block_condition = condition;
        for (has, unit, key) in [(own, id, "own"), (by, spot, "by")] {
            if has {
                b.add_buff(unit, None, buff(key, &[])).unwrap();
            }
        }
        b.blockable(spot, id)
    };
    let each = [(true, true), (true, false), (false, true), (false, false)];
    let any = each.map(|(own, by)| asks(BlockCondition::AnyPair(pair()), own, by));
    assert_eq!(any, [true, false, false, false]);
    let same = each.map(|(own, by)| asks(BlockCondition::SamePairs(pair()), own, by));
    assert_eq!(same, [true, false, false, true]);
    assert!(asks(BlockCondition::AnyPair(Vec::new()), false, false));

    assert!(b.takes_blocker(spot, id));
    let [x, y, _] = b.root_position(spot);
    b.set_position(id, (x + 2., y));
    assert!(b.blockable(spot, id) && !b.takes_blocker(spot, id));
}

#[test]
fn fear_and_attraction_break_a_hold_and_prevent_a_new_one_but_private_fear_does_not() {
    let (b, spot, enemy) = fight(|_, _| {});
    for flag in [Flag::Feared, Flag::Attracted, Flag::FearedPrivate] {
        let expected = (flag == Flag::FearedPrivate).then_some(spot);
        for who in [enemy, spot] {
            let mut b = b.clone();
            b.add_buff(who, None, flagged("control", flag)).unwrap();
            run_for(&mut b, 1);
            assert_eq!(b.blocker(enemy), expected, "tick: {flag:?} on {who:?}");
            b.release_from_blocker(enemy);
            b.search_blockee_at_once(spot);
            assert_eq!(b.blocker(enemy), expected, "search: {flag:?} on {who:?}");
        }
    }
}

// 2BB14B0 stops before considering a candidate even when its volume would fit.
#[test]
fn a_zero_volume_enemy_still_needs_one_free_slot_to_be_found() {
    let (mut b, spot, id) = fight(|_, _| {});
    b.release_from_blocker(id);
    b.enemy_mut(id).volume = 0;
    assert_eq!(b.enemy(id).block_volume(), 0);
    for capacity in [0, 1] {
        b.unit_mut(spot)
            .overwrite(Attribute::BlockCnt, Fp::from(capacity));
        b.search_blockee_at_once(spot);
        assert_eq!(b.blocker(id), (capacity == 1).then_some(spot));
    }
}

// 2B89CD4 stops the slide after both notices; 2BB24D0 and 2BB2ACC do not stop it.
#[test]
fn only_self_release_stops_the_block_slide_after_both_notices() {
    let (mut b, spot, id) = fight(|_, _| {});
    b.release_from_blocker(id);
    let (x, y) = b.character(spot).tile.center();
    b.set_position(id, (x + 0.1, y));
    b.add_blockee(spot, id);
    let target = b.enemy(id).slide.unwrap().1;
    b.tick_tweens(Fp::from_float(0.1));
    let dt = Fp::from_float(0.05);
    let before = b.enemy(id).map_position();
    assert_ne!(before, target);
    for how in ["kick", "clear", "self"] {
        let mut b = b.clone();
        let log = Log::default();
        for (who, name) in [(id, "enemy"), (spot, "owner")] {
            let log = log.clone();
            does(&mut b, who, BuffEvent::OwnerBlockeeChanged, move |b, _| {
                assert!(b.enemy(id).slide.is_some());
                if how == "clear" && who == id {
                    assert_eq!(b.blocked_by(spot), [id]);
                } else {
                    assert!(b.blocked_by(spot).is_empty());
                }
                log.say(name.into());
            });
        }
        match how {
            "kick" => {
                b.unit_mut(spot).overwrite(Attribute::BlockCnt, Fp::from(0));
                b.limit_blockees(spot);
            }
            "clear" => b.clear_blockees(spot),
            _ => b.release_from_blocker(id),
        }
        assert_eq!(log.take(), "enemy owner");
        assert_eq!(b.blocker(id), None);
        assert!(b.blocked_by(spot).is_empty());
        assert_eq!(b.enemy(id).slide.is_some(), how != "self");
        b.tick_tweens(dt);
        assert_eq!(b.enemy(id).map_position() == before, how == "self");
        b.tick_tweens(dt);
        assert!(b.enemy(id).slide.is_none());
        let end = if how == "self" { before } else { target };
        assert_eq!(place(&b, id), (round4(end.0), round4(end.1)));
    }
}

/// The rows of AddBlockee 2BB1FD4 and RemoveBlockee 2BB2630 are those of their return, after what their
/// listeners did, with the volume that is left then (120-r1c0.3, seq 128475-128490).
#[test]
fn the_buffs_of_a_block_come_before_its_row() {
    let (mut b, spot, id) = fight(|_, _| {});
    b.release_from_blocker(id);
    does(&mut b, spot, BuffEvent::OwnerBlockeeChanged, move |b, _| {
        b.add_buff(spot, None, buff("heard", &[])).unwrap();
    });
    let from = b.trace().unwrap().len();
    b.search_blockee_at_once(spot);
    b.release_from_blocker(id);
    let buffs = super::side_tests::buffs(&b);
    let rows = b.trace().unwrap()[from..].iter();
    let rows: Vec<_> = rows
        .filter_map(|r| match &r.event {
            Event::BuffOn {
                buff: buff @ 1.., ..
            } => Some((buffs[buff].1, 0)),
            Event::Block { volume, .. } => Some(("block", *volume)),
            Event::Unblock { volume, .. } => Some(("unblock", *volume)),
            _ => None,
        })
        .collect();
    assert_eq!(
        rows,
        [("heard", 0), ("block", 1), ("heard", 0), ("unblock", 0)]
    );
}

/// AddBlockee 2BB1FD4 and RemoveBlockee 2BB2630 have their rows as well when they change nothing.
#[test]
fn a_refused_block_and_an_idle_release_have_their_rows() {
    let (mut b, spot, id) = fight(|_, _| {});
    let [uid, enemy] = [spot, id].map(|id| b.instance_uid(id));
    let from = b.trace().unwrap().len();
    // It has a blocker already.
    b.add_blockee(spot, id);
    b.remove_blockee(spot, id);
    b.remove_blockee(spot, id);
    let rows = b.trace().unwrap()[from..].iter().map(|r| r.event.clone());
    let released = Event::Unblock {
        uid,
        enemy,
        volume: 0,
        count: 0,
    };
    let refused = Event::Block {
        uid,
        enemy,
        volume: 1,
        count: 1,
    };
    let expected = [refused, released.clone(), released];
    assert_eq!(rows.collect::<Vec<_>>(), expected);
}

/// 2BB2630, 2B67FC4, 2BB2ACC, 2B8097C: whoever is let go of is told of it, listed or not; a check goes from the
/// first and a release from the last; and the end of an older way forgets the newer one.
#[test]
fn a_blocker_lets_go_from_the_last_and_checks_from_the_first() {
    let (mut b, spot, id) = fight(|run, _| {
        run.squad[0].panel.set(Attribute::BlockCnt, Fp::from(3));
    });
    advance_until(&mut b, |b| b.blocked_by(spot).len() == 3);
    let list = b.blocked_by(spot);
    assert_eq!(list[0], id);
    let log = Log::default();
    for (&enemy, name) in list.iter().zip(["a", "b", "c"]) {
        let log = log.clone();
        does(
            &mut b,
            enemy,
            BuffEvent::OwnerBlockeeChanged,
            move |_, _| {
                log.say(name.into());
            },
        );
    }
    let own = log.clone();
    let told = [
        (BuffEvent::OwnerBlockeeChanged, "spot"),
        (BuffEvent::OwnerBlockModeChanged, "mode"),
    ];
    for (event, name) in told {
        let own = own.clone();
        does(&mut b, spot, event, move |_, _| own.say(name.into()));
    }
    let mut mode = b.clone();
    mode.change_block_mode(spot, Some(MotionMode::Fly));
    assert_eq!(log.take(), "c b a spot mode");
    assert!(mode.blocked_by(spot).is_empty());
    mode.clear_blockees(spot);
    assert_eq!(log.take(), "spot");
    // None can be blocked by one who blocks already, so a check in the air leaves none.
    let mut air = b.clone();
    air.unit_mut(spot).block.mode = MotionMode::Fly;
    air.recheck_blockees(spot);
    assert_eq!(log.take(), "a spot b spot c spot");
    b.recheck_blockees(spot);
    assert_eq!(b.blocked_by(spot), list);
    b.remove_blockee(spot, id);
    b.remove_blockee(spot, id);
    assert_eq!(log.take(), "a spot spot");
    // The room is asked for before each one, and one that dies of the news is not in the list.
    type Told = fn(&mut BattleController, InstanceId, InstanceId);
    let less: Told = |b, spot, _| {
        let less = buff(
            "less",
            &[(Attribute::BlockCnt, crate::entity::Operation::Addition, -2.)],
        );
        b.add_buff(spot, None, less).unwrap();
    };
    let dies: Told = |b, _, own| {
        b.unit_mut(own).hp = Fp::from(0);
        b.finish_me(own, Reason::HpZero);
    };
    for (told, expected) in [(less, 1), (dies, 0)] {
        let mut b = b.clone();
        for &other in &list {
            b.remove_blockee(spot, other);
            does(
                &mut b,
                other,
                BuffEvent::OwnerBlockeeChanged,
                move |b, _| {
                    if b.blocker(other).is_some() {
                        told(b, spot, other);
                    }
                },
            );
        }
        b.search_blockee_at_once(spot);
        assert_eq!(b.blocked_by(spot).len(), expected);
    }
    // One that lets go of itself as it hears that it is blocked is not blocked.
    does(&mut b, id, BuffEvent::OwnerBlockeeChanged, move |b, _| {
        if b.blocker(id).is_some() {
            b.release_from_blocker(id);
        }
    });
    b.add_blockee(spot, id);
    assert_eq!(b.blocker(id), None);

    let [first, second] = [(6., 2.2), (6.2, 2.)];
    let other = list[1];
    b.slide(other, first);
    run_for(&mut b, 3);
    b.slide(other, second);
    run_for(&mut b, 4);
    assert!(b.enemy(other).slide.is_none());
    assert_ne!(place(&b, other), second);
    run_for(&mut b, 4);
    assert_eq!(place(&b, other), second);
}

/// 2BA545C → 2B8AE48: the follower can tick before the host's first grounded step.
#[test]
fn a_follower_sees_the_bind_before_its_host_takes_a_step() {
    let (mut b, [host, id]) = pair("enemy_1370_bmbcar2");
    b.enemy_mut(id).host_uid = b.instance_uid(host);
    run_for(&mut b, 3);
    assert!(b.moves_by_itself(id));
    // 274E00C: a walker can be bound only while off the ground. Neither flag ticks the host.
    for (key, flag) in [("up", Flag::Levitate), ("down", Flag::GroundBound)] {
        assert!(
            b.add_buff(host, None, flagged(key, flag))
                .unwrap()
                .is_some()
        );
    }
    assert!(b.unit(host).attributes.flags.is_ground_bound());
    b.tick_state(id, b.delta_play_time_fp());
    assert!(b.moves_by_itself(host));
    assert!(b.enemy(id).hanging);
}

/// 2BA5128, 2B58FA0: one that belongs to an enemy hangs as that does, the other one if it is there already.
#[test]
fn a_follower_is_where_its_host_is_and_dies_with_it_once() {
    for (key, by_uid) in [("enemy_1370_bmbcar2", true), ("enemy_7084_xbbles", false)] {
        let (mut b, [host, id]) = pair(key);
        if by_uid {
            b.enemy_mut(id).host_uid = b.instance_uid(host);
        } else {
            let own = Host(ObjectPtr::new(&b, host));
            b.unit_mut(id).own.add(own);
        }
        run_for(&mut b, 3);
        for _ in 0..3 {
            run_for(&mut b, 1);
            assert_eq!(place(&b, id), place(&b, host), "{key}");
            assert!(!b.enemy(id).hanging);
        }
        b.add_buff(host, None, stunning()).unwrap();
        run_for(&mut b, 2);
        assert_eq!(b.enemy(id).hanging, !by_uid, "{key}");
        b.suicide(host, false, true);
        assert!(b.alive(id));
        let uid = b.instance_uid(id);
        while b.enemies().any(|(other, _)| other == host) {
            run_for(&mut b, 1);
        }
        run_for(&mut b, 2);
        assert!(!b.alive(id), "{key}");
        let deaths = super::side_tests::events(&b);
        let deaths = deaths.filter(|e| matches!(e, Event::Log { log_type: 3, source, extra, .. } if source.uid == uid && extra == "2"));
        assert_eq!(deaths.count(), 1, "{key}");
    }
}

/// 2BBD2B0, 2BBD60C with the numbers of enemy_9027_acfnca: 500, .05 and .5.
#[test]
fn any_damage_moves_an_enemy_back_by_its_share() {
    let (mut b, id) = hound_as(|run, own| turn_into(run, own, "enemy_9027_acfnca"));
    run_for(&mut b, 1);
    b.set_position(id, (2., 3.));
    b.add_buff(id, None, stunning()).unwrap();
    run_for(&mut b, 1);
    assert_eq!(place(&b, id), (2., 3.));
    for _ in 0..2 {
        struck(&mut b, None, id, Fp::from(250), DamageType::Pure);
    }
    // The first one leaves half a threshold, which counts again with the second: .025 and .05 (less by the
    // rounding of the numbers of its place).
    run_for(&mut b, 1);
    assert_eq!(place(&b, id), (1.9833, 3.));
    run_for(&mut b, 5);
    assert_eq!(place(&b, id), (1.9249, 3.));
}

/// 2BA6F1C, 2BA718C.
#[test]
fn a_ball_acts_on_whoever_it_runs_into_while_that_lives() {
    let log = Log::default();
    let told = log.clone();
    let list = acts(move |b, given| {
        let uid = |id: Option<InstanceId>| b.instance_uid(id.unwrap());
        told.say(format!("{} {}", uid(given.source), uid(given.target)));
    });
    let (mut b, [ball, other]) = slimes(|run, own| {
        turn_into(run, own, "enemy_4015_musucr");
        run.enemies[own].combat.actions = list;
    });
    b.collision_enter(ball, other);
    let uids = [ball, other].map(|id| b.instance_uid(id));
    assert_eq!(log.take(), format!("{} {}", uids[0], uids[1]));
    b.suicide(other, false, true);
    b.collision_enter(ball, other);
    assert_eq!(log.take(), "");
}

/// 327A3D8: along the direction of the source only from farther away than a quarter tile, else straight away
/// and so many levels weaker.
#[test]
fn a_push_by_the_direction_of_its_source_is_weaker_from_too_near() {
    let (b, spot, id) = fight(|_, _| {});
    let node = knockback(1)
        .but("_useSourceDirection", json!(true))
        .but("_decreaseForceLevelWhenNotInDirection", json!(2));
    let [x, y, _] = b.root_position(spot);
    let speed = |away: f32| {
        let mut b = b.clone();
        b.release_block(id);
        b.unit_mut(spot).direction = 1;
        b.set_position(id, (x + away, y));
        let mut snapshot = Snapshot {
            source: Some(spot),
            target: Some(id),
            ..b.snapshot()
        };
        run_as(&mut b, &[node.clone()], BUFF, &mut snapshot);
        b.enemy(id).forced.velocity.0 / (0.5 * 0.02) * b.enemy(id).body.mass
    };
    assert_eq!([0.25, 0.26].map(|away| speed(away).round()), [200., 450.]);
}

/// A tile-derived block mode is rechecked on every character tick, not only after an action changes the raw mode.
#[test]
fn a_risen_tile_releases_blockees_and_raises_block_mode_changed() {
    let (mut b, spot, enemy) = fight(|_, _| {});
    let log = Log::default();
    does(&mut b, spot, BuffEvent::OwnerBlockModeChanged, {
        let log = log.clone();
        move |_, _| log.say("changed".into())
    });
    let tile = b.root_tile(spot).unwrap();
    b.tile_mut(tile).rise = 0.2;
    run_for(&mut b, 10);
    assert!(b.blocked_by(spot).is_empty());
    assert_eq!(log.take(), "changed");
    assert_eq!(b.block_mode(spot), MotionMode::Fly);
    assert!(b.blocker(enemy).is_none());
    log.take();
    b.change_block_mode(spot, Some(MotionMode::Walk));
    b.change_block_mode(spot, None);
    assert_eq!(log.take(), "");
}
/// 2BA1CF0 with the prefab of enemy_10153_nsblon_2: a flier takes on a quarter of what its tile rises.
#[test]
fn a_flier_that_leans_goes_up_with_its_tile_in_part() {
    let spine = |key: &str| {
        let (mut b, id) = hound_as(|run, own| turn_into(run, own, key));
        b.change_path(id, MotionMode::Fly);
        for tile in [at(3, 0), at(3, 1)] {
            b.running_game().stage.map.tile_mut(tile).rise = 0.4;
        }
        run_for(&mut b, 2);
        let own = b.enemy(id);
        (own.prefab.height, own.prefab.spine, own.height.spine)
    };
    let (own, ratio, place) = spine("enemy_10153_nsblon_2");
    assert_eq!((own, ratio), (1.6, Some(0.25)));
    // 1.5 up, seen from its lean of 30°.
    assert_eq!(place[1], round4(1.5 * 30_f32.to_radians().cos()));
    assert_eq!(spine(HOUND).2, [0.; 3]);
}

/// 2AABE30, 2AA5510: the circle by the list and by the tree.
#[test]
fn an_area_by_its_radius_finds_the_same_with_and_without_the_tree() {
    for tree in [false, true] {
        let mut run = load("main_00-01", &[(SPOT, 1, (3, 5), 1)]);
        run.initial = run.cap;
        learn(&mut run);
        let mut b = BattleController::new(0);
        b.set_remote(Remote {
            dynamic_tree: tree,
            ..Remote::default()
        });
        b.record_trace();
        b.start_game(Arc::new(run));
        advance_until(&mut b, |b| b.enemies().count() == 2);
        let spot = b.operators().next().unwrap().0;
        let ids: Vec<_> = b.enemies().map(|(id, _)| id).collect();
        let [x, y, _] = b.root_position(spot);
        for (&id, away) in ids.iter().zip([1.4, 1.6]) {
            b.set_position(id, (x + away, y));
        }
        let node = area(1.)
            .but("_rangeId", json!(null))
            .but("_useRadius", json!(true))
            .but("_radius", json!(1.5))
            .but("_useDynamicTreeForRadius", json!(tree));
        let own = b.put(spot, Some(spot), with(buff("own", &[]), &[]));
        super::node_tests::run(&mut b, spot, own, &[node]);
        let hurt = |id: InstanceId| b.unit(id).hp < b.unit(id).max_hp();
        assert_eq!([hurt(ids[0]), hurt(ids[1])], [true, false], "{tree}");
    }
}

/// 2990D84, 2B81DDC and 2B9923C with the class of tile_hole: it takes who walks onto it and nobody who flies, and
/// lets nobody out of its fall.
#[test]
fn a_hole_takes_who_walks_onto_it() {
    let (mut b, id) = hound();
    let hole = DATA
        .1
        .tile(&crate::read::Log::default(), "tile_hole")
        .unwrap()
        .unwrap()
        .as_ref()
        .unwrap();
    b.running_game().stage.map.tile_mut(at(3, 2)).class = Arc::clone(&hole.class);
    let life = b.game().unwrap().life_point();
    let log = Log::default();
    watch(&mut b, id, &log, &[BuffEvent::BeforeFalldown]);
    let mut flier = b.clone();
    flier.change_path(id, MotionMode::Fly);
    advance_until(&mut flier, |b| b.enemy(id).map_position().0 > 2.6);
    assert!(flier.alive(id));
    let mut falls = b.clone();
    assert!(
        !falls.fall_down(id, at(3, 2), MotionMode::Walk),
        "it is not there"
    );
    falls.play_state_clip(id, "Attack", false).unwrap();
    falls.request_state(id, EnemyState::FallDown as i32);
    // Stop 2B98B28.
    assert!(falls.unit(id).playback.is_none());
    for next in 1..=16 {
        falls.request_state(id, next);
        assert_eq!(state(&falls, id), EnemyState::FallDown, "{next}");
    }
    falls.stop_state(id);
    assert_eq!(falls.enemy(id).state(), None);
    assert_eq!(log.take(), "");
    advance_until(&mut b, |b| !b.alive(id));
    assert!(b.enemy(id).map_position().0 < 1.6);
    assert_eq!(b.unit(id).finish_reason, Some(Reason::Falldown));
    assert_eq!(b.game().unwrap().life_point(), life);
    assert_eq!(log.take(), "BeforeFalldown");
}

/// 2BA3364, 2BA396C, 2BA3AD0: a giant boss waits for others and then for its time. It is alive all the while.
#[test]
fn a_giant_boss_waits_for_others_before_its_own_time_runs() {
    let (mut b, id) = hound_as(|run, own| {
        turn_into(run, own, "enemy_1521_dslily");
        let data = Arc::make_mut(&mut run.stage.enemies.0[own].data);
        let board = &mut data.parameters.talent.blackboard;
        for (key, value) in [("delay_to_appear", 0.5), ("wait_other_finish", 1.)] {
            board.put(key, BlackboardValue::Number(value));
        }
    });
    let unborn = |b: &BattleController| b.enemy(id).state().is_none();
    let around = Finder::circle(0.1, json!({"_targetSide": "ALLY"}));
    let sees = |b: &BattleController| around.found(b, id).contains(&id);
    let mut waiting = b.clone();
    waiting.set_position(id, (0.1, 3.));
    waiting.simulate_physics(waiting.delta_play_time());
    assert_eq!(waiting.enemy(id).map_position().0, 0.1);
    assert!(!sees(&waiting));
    advance_until(&mut b, |b| b.enemies().any(|(other, _)| other != id));
    run_for(&mut b, 30);
    assert!(unborn(&b) && b.alive(id));
    let other = b.enemies().find(|(other, _)| *other != id).unwrap().0;
    b.suicide(other, false, true);
    let mut ticks = 0;
    while unborn(&b) {
        run_for(&mut b, 1);
        ticks += 1;
    }
    assert_eq!(ticks, 16);
    assert!(sees(&b));
    assert_eq!(b.unit(id).class.max_es(&b, id), b.unit(id).max_hp());
}

mod pulls;
mod rules;
