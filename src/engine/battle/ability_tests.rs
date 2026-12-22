use super::side_tests::{DATA, advance_until, events, find, start, template};
use super::*;
use crate::engine::{EnemyState, InstanceId};
use crate::stage::{GridPosition, Input, Member, Operation};

const SLIME: &str = "enemy_1007_slime";
const MOCOCK: &str = "enemy_1028_mocock";
const SPOT: &str = "char_284_spot";
const RANG: &str = "char_503_rang";
const DURIN: &str = "char_501_durin";

/// Card `i + 1` is deployed at the `i`-th entry's frame, tile (row, col) and direction.
fn load(stage: &str, squad: &[(&str, u32, (i32, i32), u8)]) -> Run {
    let input = Input {
        squad: (1..)
            .zip(squad)
            .map(|(card, &(character, ..))| Member {
                card,
                character: character.into(),
                phase: 0,
                level: 1,
                favor: 0,
                potential: 0,
                skill: -1,
                skill_level: 0,
            })
            .collect(),
        operations: (1..)
            .zip(squad)
            .map(|(card, &(_, frame, (row, col), direction))| Operation {
                stamp: (frame as f32 / 30.).to_bits(),
                op: 0,
                card,
                tile: GridPosition { row, col },
                direction,
            })
            .collect(),
    };
    let (data, prefabs) = &*DATA;
    Run::load(data, stage, prefabs, &input).unwrap()
}

#[test]
fn slots_of_one_component_share_an_ability_and_the_selector_sets_the_rules() {
    let run = load(
        "main_01-01",
        &[
            (RANG, 30, (2, 6), 3),
            (SPOT, 500, (3, 5), 3),
            (DURIN, 900, (4, 6), 3),
        ],
    );
    let enemy = |run: &Run, key| run.enemies[template(run, key)].combat.clone().unwrap();
    let slime = enemy(&load("main_00-01", &[(SPOT, 160, (2, 2), 1)]), SLIME);
    assert_eq!(slime.abilities.len(), 1);
    assert!(slime.mode.combat.is_some() && slime.mode.attack.is_none());
    let mocock = enemy(&run, MOCOCK);
    assert_eq!(mocock.abilities.len(), 1);
    let (attack, _) = mocock.mode.attack.as_ref().unwrap();
    assert_eq!(mocock.mode.combat, Some(*attack));

    let rules = |i: usize| {
        let (_, trigger) = run.squad[i].combat.mode.attack.as_ref().unwrap();
        let s = trigger.search;
        (s.blocked_first, s.ground_only, s.air_first)
    };
    assert_eq!(
        [0, 1, 2].map(rules),
        [
            (false, false, true),
            (true, true, false),
            (false, false, false)
        ]
    );
}

#[test]
fn a_shared_ability_counts_down_once_per_frame() {
    let mut run = load("main_01-01", &[(RANG, 30, (2, 6), 3)]);
    run.stage.max_life_point = 1000;
    let mut battle = start(run);
    let ability = |b: &BattleController, id: InstanceId| {
        let [ability] = &b.unit(id).abilities[..] else {
            panic!("mocock has one ability");
        };
        (ability.cooldown, ability.cast.map(|c| c.frame))
    };
    let casting = |b: &BattleController| {
        find(b, MOCOCK).filter(|&id| ability(b, id).1 == Some(b.fixed_frame_cnt()))
    };
    advance_until(&mut battle, |b| casting(b).is_some());
    let id = casting(&battle).unwrap();
    // The cast frame itself does not count.
    let period = battle.unit(id).abilities[0].playback.period;
    let (mut left, _) = ability(&battle, id);
    assert_eq!(left, period);
    while left >= Fp::EN5 {
        battle.on_tick(|_, _| {});
        left = (left - FIXED_DELTA_TIME_FP).max(Fp::from(0));
        assert_eq!(ability(&battle, id).0, left);
    }
}

#[test]
fn a_released_enemy_finishes_its_cast_before_it_moves() {
    let mut battle = start(load("main_00-01", &[(SPOT, 160, (2, 2), 1)]));
    let slime = |b: &BattleController| {
        let uid = events(b).find_map(|e| match e {
            Event::Effect { uid, .. } => Some(*uid),
            _ => None,
        })?;
        b.enemies()
            .map(|(id, _)| id)
            .find(|&id| b.instance_uid(id) == uid)
    };
    advance_until(&mut battle, |b| slime(b).is_some());
    let id = slime(&battle).unwrap();
    let uid = battle.instance_uid(id);
    let operator = battle.enemy(id).blocker.unwrap();
    battle.finish_me(operator, Reason::Withdraw);
    assert!(battle.enemy(id).blocker.is_none());

    let ended = |b: &BattleController| {
        events(b).any(|e| matches!(e, Event::CastEnd { uid: u, reason: 0, .. } if *u == uid))
    };
    let position = battle.enemy(id).map_position();
    while !ended(&battle) {
        assert_eq!(battle.enemy(id).state(), Some(EnemyState::Combat));
        battle.on_tick(|_, _| {});
    }
    assert_eq!(battle.enemy(id).state(), Some(EnemyState::Combat));
    assert_eq!(battle.enemy(id).map_position(), position);
    battle.on_tick(|_, _| {});
    assert_eq!(battle.enemy(id).state(), Some(EnemyState::Move));
    battle.on_tick(|_, _| {});
    assert_ne!(battle.enemy(id).map_position(), position);
}
