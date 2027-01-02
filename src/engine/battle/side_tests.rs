use super::buff_tests::{buff, flagged};
use super::node_tests::learn;
use super::search_tests::{Finder, selector, triggers};
use super::*;
use crate::engine::{Attribute, Flag, InstanceId, Operation as Op, OptionsData};
use crate::entity::{BattleSide, Character};
use crate::stage::map::MotionMode;
use crate::stage::schedule::{Action, Fragment, Wave};
use crate::stage::{GameData, GridPosition, Input, Member, Operation, PrefabData};
use serde_json::json;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, LazyLock};

// The decoy shares the enemy's route and speed, spawns first and has the higher taunt.
const DECOY: &str = "enemy_1007_slime";
const ENEMY: &str = "enemy_1002_nsabr";
const MELEE: &str = "char_284_spot";
const RANGED: &str = "char_503_rang";
const MELEE_TILE: GridPosition = GridPosition { row: 3, col: 5 };
const RANGED_TILE: GridPosition = GridPosition { row: 4, col: 5 };

pub(super) static DATA: LazyLock<(GameData, PrefabData)> = LazyLock::new(|| {
    (
        GameData::open(Path::new("data/gamedata")).unwrap(),
        PrefabData::open(Path::new("data/prefabs")).unwrap(),
    )
});

/// The decoy fixture supplies both the initial side and the matching root layer.
pub(super) fn load(
    squad: &[(&str, GridPosition)],
    ops: &[(u32, u8, u32)],
    decoy: BattleSide,
) -> Run {
    let input = Input {
        squad: (1..)
            .zip(squad)
            .map(|(card, &(character, _))| Member {
                card,
                character: character.into(),
                phase: 0,
                level: 1,
                favor: 0,
                potential: 0,
                skill: -1,
                skill_level: 0,
                skin: None,
                module: None,
            })
            .collect(),
        operations: ops
            .iter()
            .map(|&(frame, op, card)| Operation {
                stamp: (frame as f32 / 30.).to_bits(),
                op,
                card,
                tile: squad[card as usize - 1].1,
                direction: 2,
            })
            .collect(),
    };
    let (data, prefabs) = &*DATA;
    let mut run = Run::load(data, "main_00-01", prefabs, &input).unwrap();
    run.initial = run.cap;
    let spawn = |key: &str, pre_delay, count| Action {
        pre_delay,
        key: Some(key.into()),
        route_index: 2,
        count,
        interval: 60.,
        ..Action::default()
    };
    run.stage.waves = vec![Wave {
        fragments: vec![Fragment {
            pre_delay: 0.,
            actions: vec![spawn(DECOY, 0., 2), spawn(ENEMY, 0.05, 1)],
        }],
        ..Wave::default()
    }];
    for spec in &mut run.enemies {
        spec.panel.set(Attribute::MoveSpeed, Fp::from(2));
    }
    let decoy_index = template(&run, DECOY);
    let spec = &mut run.enemies[decoy_index];
    spec.side = decoy;
    spec.combat.root_layer = decoy.layer();
    spec.panel.set(Attribute::TauntLevel, Fp::from(1));
    run
}

pub(super) fn template(run: &Run, key: &str) -> usize {
    run.stage.enemies.position(key).unwrap()
}

pub(super) fn start(mut run: Run) -> BattleController {
    learn(&mut run);
    let mut battle = BattleController::new(0);
    battle.record_trace();
    battle.start_game(Arc::new(run));
    battle
}

pub(super) fn advance_until(
    battle: &mut BattleController,
    done: impl Fn(&BattleController) -> bool,
) {
    while !done(battle) {
        assert!(battle.fixed_frame_cnt() < 6000, "condition never held");
        battle.on_tick(|_, _| {});
    }
}

pub(super) fn find(battle: &BattleController, key: &str) -> Option<InstanceId> {
    battle
        .enemies()
        .find(|(_, e)| e.prefab_key() == key)
        .map(|(id, _)| id)
}

pub(super) fn events(battle: &BattleController) -> impl Iterator<Item = &Event> {
    battle.trace().unwrap().iter().map(|r| &r.event)
}

/// The source and the key of each buff by its number. That it stays says its `buff_on` alone.
pub(super) fn buffs(battle: &BattleController) -> BTreeMap<u32, (u32, &str)> {
    let new = events(battle).filter_map(|e| match e {
        Event::BuffNew {
            buff, source, key, ..
        } => Some((*buff, (*source, key.as_str()))),
        _ => None,
    });
    new.collect()
}

fn blocked(battle: &BattleController) -> Vec<u32> {
    events(battle)
        .filter_map(|e| match e {
            Event::Block { enemy, .. } => Some(*enemy),
            _ => None,
        })
        .collect()
}

/// Cast targets of `source`, in order.
pub(super) fn targets(battle: &BattleController, source: u32) -> Vec<u32> {
    events(battle)
        .filter_map(|e| match e {
            Event::Cast { uid, target, .. } if *uid == source => Some(*target),
            _ => None,
        })
        .collect()
}

fn leaked(battle: &BattleController, unit: u32) -> bool {
    events(battle).any(|e| matches!(e, Event::Log { log_type: 3, source, extra, .. } if source.uid == unit && extra == "1"))
}

/// A melee operator with one block slot and a ranged operator, both beside the route.
pub(super) fn mixed(decoy: BattleSide) -> Run {
    let mut run = load(
        &[(MELEE, MELEE_TILE), (RANGED, RANGED_TILE)],
        &[(1, 0, 1), (2, 0, 2)],
        decoy,
    );
    run.squad[0].panel.set(Attribute::BlockCnt, Fp::from(1));
    // Even an incorrectly targeted decoy must survive to the exit.
    let decoy_index = template(&run, DECOY);
    run.enemies[decoy_index]
        .panel
        .set(Attribute::MaxHp, Fp::from(100_000));
    run
}

fn uids(battle: &mut BattleController) -> ([u32; 2], [u32; 2]) {
    advance_until(battle, |b| {
        find(b, ENEMY).is_some() && b.operators().count() == 2
    });
    let units = [DECOY, ENEMY].map(|key| battle.instance_uid(find(battle, key).unwrap()));
    let ids: Vec<_> = battle.operators().map(|(id, _)| id).collect();
    (units, [ids[0], ids[1]].map(|id| battle.instance_uid(id)))
}

#[test]
fn melee_keeps_a_side_changed_target_only_until_release() {
    // Control: as an enemy, the decoy sorts first for blocking and for both searches.
    let mut battle = start(mixed(BattleSide::Enemy));
    let ([decoy, _], operators) = uids(&mut battle);
    advance_until(&mut battle, |b| {
        !blocked(b).is_empty() && operators.iter().all(|&op| !targets(b, op).is_empty())
    });
    assert_eq!(blocked(&battle)[0], decoy);
    for operator in operators {
        assert_eq!(targets(&battle, operator)[0], decoy);
    }

    // The blocker list bypasses side selection (2AC5EC0, 2B2608C).
    let id = find(&battle, DECOY).unwrap();
    battle.unit_mut(id).update_side_and_layer(BattleSide::Ally);
    let melee = operators[0];
    let before = targets(&battle, melee).len();
    advance_until(&mut battle, |b| targets(b, melee).len() > before);
    assert_eq!(targets(&battle, melee)[before], decoy);

    battle.release_from_blocker(id);
    let counts = operators.map(|op| targets(&battle, op).len());
    advance_until(&mut battle, |b| leaked(b, decoy));
    for (op, count) in operators.into_iter().zip(counts) {
        let casts = targets(&battle, op);
        assert!(casts.len() > count, "{op}: {casts:?}");
        assert!(!casts[count..].contains(&decoy));
    }
}

#[test]
fn operators_ignore_non_enemy_decoys_and_block_and_attack_the_enemy() {
    for (side, armed) in [
        (BattleSide::Neutral, false),
        (BattleSide::Neutral, true),
        (BattleSide::Ally, true),
    ] {
        let mut run = mixed(side);
        let decoy_index = template(&run, DECOY);
        let combat = &mut run.enemies[decoy_index].combat;
        if !armed {
            combat.abilities.clear();
            combat.modes[0] = combat.modes[0].empty(combat.modes[0].path_id);
        }
        let mode = &combat.modes[0];
        assert_eq!(mode.combat.is_some(), armed);
        let mut battle = start(run);
        let ([decoy, enemy], operators) = uids(&mut battle);
        advance_until(&mut battle, |b| {
            leaked(b, decoy) || blocked(b).contains(&decoy)
        });
        assert_eq!(blocked(&battle), [enemy], "{side:?} armed={armed}");
        for operator in operators {
            let targets = targets(&battle, operator);
            assert!(!targets.is_empty());
            assert!(
                targets.iter().all(|&t| t == enemy),
                "{side:?} armed={armed}: {targets:?}"
            );
        }
    }
}

/// Spawns the decoy without a Combat ability in its first mode, which leaves it one in a second.
fn ghost() -> Run {
    let mut run = mixed(BattleSide::Enemy);
    let index = template(&run, DECOY);
    let modes = &mut run.enemies[index].combat.modes;
    let mut second = modes[0].clone();
    second.path_id += 1;
    modes[0] = modes[0].empty(modes[0].path_id);
    modes.push(second);
    run
}

#[test]
fn an_enemy_without_a_combat_ability_is_shot_but_leaves_the_block_to_others() {
    // It comes first, and the operator has one block slot.
    let mut battle = start(ghost());
    let ([decoy, enemy], [melee, ranged]) = uids(&mut battle);
    let mut switched = battle.clone();
    advance_until(&mut battle, |b| leaked(b, decoy));
    assert_eq!(blocked(&battle), [enemy]);
    assert!(targets(&battle, ranged).contains(&decoy));
    assert!(targets(&battle, melee).contains(&enemy));

    // The current mode decides, not the first one.
    let id = find(&switched, DECOY).unwrap();
    assert!(switched.switch_mode(id, 1).unwrap());
    advance_until(&mut switched, |b| !blocked(b).is_empty());
    assert_eq!(blocked(&switched), [decoy]);
}

#[test]
fn whatever_cannot_be_blocked_uses_no_capacity_even_for_one_search() {
    // The decoy is the nearer one when the enemy comes within reach of the one block slot.
    let mut alone = mixed(BattleSide::Enemy);
    alone.stage.waves[0].fragments[0].actions.remove(0);
    let mut alone = start(alone);
    advance_until(&mut alone, |b| !blocked(b).is_empty());
    for (run, flies) in [
        (ghost(), false),
        (mixed(BattleSide::Neutral), false),
        (mixed(BattleSide::Enemy), true),
    ] {
        let mut battle = start(run);
        let ([decoy, enemy], [_, ranged]) = uids(&mut battle);
        let id = find(&battle, DECOY).unwrap();
        battle.enemy_mut(id).motion = if flies {
            MotionMode::Fly
        } else {
            MotionMode::Walk
        };
        advance_until(&mut battle, |b| !blocked(b).is_empty());
        assert_eq!(blocked(&battle), [enemy]);
        assert_eq!(battle.fixed_frame_cnt(), alone.fixed_frame_cnt());
        if flies {
            advance_until(&mut battle, |b| targets(b, ranged).contains(&decoy));
        }
    }
    // Nor does one with the flag, which is shot like any other.
    let mut battle = start(mixed(BattleSide::Enemy));
    let ([decoy, enemy], [_, ranged]) = uids(&mut battle);
    let id = find(&battle, DECOY).unwrap();
    let free = flagged("free", Flag::BlockFree);
    battle.add_buff(id, None, free).unwrap();
    advance_until(&mut battle, |b| !blocked(b).is_empty());
    assert_eq!(blocked(&battle), [enemy]);
    assert_eq!(battle.fixed_frame_cnt(), alone.fixed_frame_cnt());
    advance_until(&mut battle, |b| targets(b, ranged).contains(&decoy));
}

#[test]
fn an_operator_blocks_enemies_whatever_side_it_attacks() {
    let mut battle = start(mixed(BattleSide::Neutral));
    let ([decoy, enemy], [melee, _]) = uids(&mut battle);
    // On the side of the enemies its selector finds the decoy and not them. It takes the side as it is
    // reset (2B2513C).
    let ids: Vec<_> = battle.operators().map(|(id, _)| id).collect();
    battle
        .unit_mut(ids[0])
        .update_side_and_layer(BattleSide::Enemy);
    battle.set_up_searches(ids[0]);
    let unit = battle.unit(ids[0]);
    let trigger = unit.combat.modes[unit.mode].trigger.unwrap();
    let trigger = unit.triggers[trigger.0].clone();
    let attack = unit.modes[unit.mode].attack.clone().unwrap();
    battle.reset_trigger(&trigger, &battle.targeting(&attack));
    battle.unit_mut(ids[0]).modes[0].trigger = Some(trigger);
    // The ranged one stands on highland, where nobody can hold a walking enemy. Without a side to block the
    // melee one holds no one either.
    let mut other = battle.clone();
    other.unit_mut(ids[0]).block.sides = 0;
    advance_until(&mut other, |b| leaked(b, decoy));
    assert!(blocked(&other).is_empty());
    advance_until(&mut battle, |b| leaked(b, decoy));
    assert_eq!(targets(&battle, melee)[0], decoy);
    assert_eq!(blocked(&battle), [enemy]);
}

/// What a selector for one target finds.
fn one(b: &BattleController, id: InstanceId, finder: &Finder) -> Option<InstanceId> {
    let found = finder.found(b, id);
    assert!(found.len() <= 1);
    found.first().copied()
}

/// The plain selector of an enemy shooter.
fn circle(radius: f32) -> Finder {
    Finder::circle(radius, json!({}))
}

/// The same for a SelectorTrigger, which also asks its own Validator.
fn aims(b: &BattleController, id: InstanceId, finder: &Finder) -> Option<InstanceId> {
    let mut b = b.clone();
    let trigger = triggers(&mut b, id, |searches| {
        finder.trigger(searches, "SelectorTrigger", json!({}))
    });
    let found = b.search_trigger(&trigger, true);
    assert_eq!(found, b.trigger_target(&trigger).is_some());
    b.trigger_target(&trigger)
}

/// Both enemies only have a Combat slot; this puts its ability in the Attack slot too.
fn arm(run: &mut Run) {
    for spec in &mut run.enemies {
        let combat = &mut spec.combat;
        let searches = Arc::make_mut(&mut combat.searches);
        let trigger = circle(1.5).trigger(searches, "SelectorTrigger", json!({}));
        let mode = &mut combat.modes[0];
        mode.attack = mode.combat;
        mode.trigger = Some(trigger);
        spec.panel.set(Attribute::MaxHp, Fp::from(100_000));
    }
    run.squad[0].panel.set(Attribute::MaxHp, Fp::from(100_000));
}

#[test]
fn a_moving_unit_attacks_whatever_stands_on_the_opposite_side() {
    // Without an operator until long after both have left, and with one beside the route.
    for (side, deployed) in [
        (BattleSide::Neutral, 5000),
        (BattleSide::Enemy, 5000),
        (BattleSide::Neutral, 1),
        (BattleSide::Enemy, 1),
    ] {
        let mut run = load(&[(RANGED, RANGED_TILE)], &[(deployed, 0, 1)], side);
        arm(&mut run);
        let mut battle = start(run);
        advance_until(&mut battle, |b| find(b, ENEMY).is_some());
        let [decoy, enemy] = [DECOY, ENEMY].map(|k| battle.instance_uid(find(&battle, k).unwrap()));
        let operator = battle
            .operators()
            .next()
            .map(|(id, _)| battle.instance_uid(id));
        assert_eq!(operator.is_some(), deployed == 1);
        advance_until(&mut battle, |b| leaked(b, decoy) && leaked(b, enemy));
        let seen = |source| {
            let mut targets = targets(&battle, source);
            targets.sort();
            targets.dedup();
            targets
        };
        let operator: Vec<_> = operator.into_iter().collect();
        // A neutral unit does not attack the operator, and its taunt of 1 beats that of 0.
        let (by_decoy, by_enemy) = match side {
            BattleSide::Neutral => (vec![enemy], vec![decoy]),
            _ => (operator.clone(), operator),
        };
        assert_eq!(seen(decoy), by_decoy, "{side:?} {deployed}");
        assert_eq!(
            seen(enemy)[..by_enemy.len()],
            by_enemy,
            "{side:?} {deployed}"
        );
        let hit = |e: &Event| matches!(e, Event::Modify { target_type: 0, uid, source, .. } if (*uid, *source) == (decoy, enemy));
        assert_eq!(events(&battle).any(hit), side == BattleSide::Neutral);
    }
}

#[test]
fn a_side_written_mid_battle_keeps_uid_and_order_and_steers_the_next_search() {
    let mut run = load(
        &[(RANGED, RANGED_TILE)],
        &[(5000, 0, 1)],
        BattleSide::Neutral,
    );
    arm(&mut run);
    let mut battle = start(run);
    advance_until(&mut battle, |b| find(b, ENEMY).is_some());
    let [decoy, enemy] = [DECOY, ENEMY].map(|k| find(&battle, k).unwrap());
    let [decoy_uid, source] = [decoy, enemy].map(|id| battle.instance_uid(id));
    advance_until(&mut battle, |b| targets(b, source).len() == 2);
    let order = |b: &BattleController| b.units().map(|(id, _)| id).collect::<Vec<_>>();
    let before = order(&battle);
    battle
        .unit_mut(decoy)
        .update_side_and_layer(BattleSide::Enemy);
    assert_eq!(
        (order(&battle), battle.instance_uid(decoy)),
        (before, decoy_uid)
    );
    let mut other = battle.clone();
    advance_until(&mut battle, |b| leaked(b, decoy_uid));
    assert_eq!(targets(&battle, source), [decoy_uid; 2]);
    // Back on the other side it is found again.
    other
        .unit_mut(decoy)
        .update_side_and_layer(BattleSide::Ally);
    advance_until(&mut other, |b| targets(b, source).len() == 3);
}

/// Two operators, the decoy and the enemy, all present and on the field, with taunt 0.
pub(super) fn four() -> (BattleController, [InstanceId; 2], [InstanceId; 2]) {
    let run = mixed(BattleSide::Neutral);
    let mut battle = start(run);
    uids(&mut battle);
    advance_until(&mut battle, |b| b.fixed_frame_cnt() == 40);
    let ids: Vec<_> = battle.operators().map(|(id, _)| id).collect();
    let enemies = [DECOY, ENEMY].map(|key| find(&battle, key).unwrap());
    for id in [ids[0], ids[1], enemies[0], enemies[1]] {
        set_taunt(&mut battle, id, 0);
    }
    (battle, [ids[0], ids[1]], enemies)
}

fn set_taunt(battle: &mut BattleController, id: InstanceId, taunt: i32) {
    battle
        .unit_mut(id)
        .overwrite(Attribute::TauntLevel, Fp::from(taunt));
}

#[test]
fn a_search_admits_targets_by_side_motion_and_reach_whatever_their_type() {
    use BattleSide::{Ally, Enemy, Neutral};
    let (battle, [operator, other], [decoy, enemy]) = four();
    // ConvertSideType, table 9ED6DB0.
    // The searching unit is on its own side, but at full HP.
    let same = Finder::circle(100., json!({ "_targetSide": "ALLY", "_postFilter": 3 }));
    for (source, opposed) in [
        (Ally, [false, true, false]),
        (Enemy, [true, false, true]),
        (Neutral, [false, true, false]),
    ] {
        for (side, admitted) in [Ally, Enemy, Neutral].into_iter().zip(opposed) {
            for target in [operator, enemy] {
                let mut b = battle.clone();
                for id in [operator, other, enemy] {
                    b.unit_mut(id).hp = Fp::from(i32::from(id == target));
                }
                b.unit_mut(decoy).update_side_and_layer(source);
                b.unit_mut(target).update_side_and_layer(side);
                let found = one(&b, decoy, &circle(100.));
                assert_eq!(found, admitted.then_some(target), "{source:?} {side:?}");
                let found = one(&b, decoy, &same);
                let expected = (side == source).then_some(target);
                assert_eq!(found, expected, "{source:?} {side:?}");
            }
        }
    }

    // The circle must touch the body.
    let mut b = battle.clone();
    for id in [other, decoy] {
        b.unit_mut(id).hp = Fp::from(0);
    }
    let ((x, y), (c, r)) = (
        b.enemy(enemy).map_position(),
        b.character(operator).tile.center(),
    );
    let gap = (x - c).hypot(y - r) - b.unit(operator).body_radius();
    assert_eq!(one(&b, enemy, &circle(gap + 0.001)), Some(operator));
    assert_eq!(one(&b, enemy, &circle(gap - 0.001)), None);

    let mut b = battle.clone();
    for id in [operator, other] {
        b.unit_mut(id).hp = Fp::from(0);
    }
    assert_eq!(one(&b, enemy, &circle(100.)), Some(decoy));
    b.enemy_mut(decoy).motion = MotionMode::Fly;
    assert_eq!(one(&b, enemy, &circle(100.)), None);
    let everywhere = json!({ "_targetMotion": "ALL" });
    let all = Finder::circle(100., everywhere.clone());
    assert_eq!(one(&b, enemy, &all), Some(decoy));

    // Only the class decides whether flyers come first.
    b.unit_mut(decoy).update_side_and_layer(Enemy);
    b.unit_mut(operator).hp = Fp::from(1);
    set_taunt(&mut b, enemy, 1);
    let shapes = vec![Shape::Box {
        center: (0., 0.),
        size: (19., 19.),
    }];
    let all = Finder { shapes, ..all };
    assert_eq!(one(&b, operator, &all), Some(enemy));
    let class = selector("SecondaryFilterAdvancedSelector", everywhere);
    let air = Finder { class, ..all };
    assert_eq!(one(&b, operator, &air), Some(decoy));
}

#[test]
fn a_search_leaves_out_who_is_invincible_and_a_heal_who_is_heal_free() {
    let (battle, [operator, other], [decoy, enemy]) = four();
    let everyone = circle(100.);
    let heal = Finder {
        purpose: OptionsData::HEAL,
        ..Finder::circle(100., json!({ "_targetSide": "ALLY", "_postFilter": 3 }))
    };
    let with = |flag, on: &[InstanceId]| {
        let mut b = battle.clone();
        for id in [operator, other, enemy] {
            b.unit_mut(id).hp = Fp::from(1);
        }
        b.unit_mut(decoy).update_side_and_layer(BattleSide::Enemy);
        for &id in on {
            b.add_buff(id, None, flagged("flag", flag)).unwrap();
        }
        b
    };
    // Another side is asked by isTargetFree (27B5278), the own one by isHiddenToAlly (27B592C). The
    // decoy, at full HP, is no one to heal.
    let b = with(Flag::Stunned, &[operator, other, enemy]);
    assert_eq!(one(&b, enemy, &everyone), Some(other));
    assert_eq!(one(&b, enemy, &heal), Some(enemy));
    let b = with(Flag::Invincible, &[other, enemy]);
    assert_eq!(one(&b, enemy, &everyone), Some(operator));
    assert_eq!(one(&b, enemy, &heal), Some(enemy));
    assert_eq!(aims(&b, enemy, &heal), None);
    // The flag of 2B25820 counts for a heal only, and blocking asks for neither.
    let b = with(Flag::HealFree, &[other, enemy]);
    assert_eq!(one(&b, enemy, &everyone), Some(other));
    assert_eq!(one(&b, enemy, &heal), None);
    let b = with(Flag::BlockFree, &[other, enemy]);
    assert_eq!(one(&b, enemy, &everyone), Some(other));
    assert_eq!(one(&b, enemy, &heal), Some(enemy));
    // That of 2B2573C counts for the own side only.
    let b = with(Flag::AllyTargetFree, &[other, enemy]);
    assert_eq!(one(&b, enemy, &everyone), Some(other));
    assert_eq!(one(&b, enemy, &heal), None);

    // Of those it holds, an operator takes the first that is not invincible (2AC6464, 2ABDF1C); with
    // none left it searches its range, which has the same rule.
    let held = Finder {
        class: selector("BlockedOrAdvancedSelector", json!({})),
        ..circle(0.)
    };
    let pick = |flag, on: &[InstanceId]| {
        let mut b = with(flag, on);
        b.hold(operator, &[decoy, enemy]);
        one(&b, operator, &held)
    };
    assert_eq!(pick(Flag::HealFree, &[decoy]), Some(decoy));
    assert_eq!(pick(Flag::Invincible, &[decoy]), Some(enemy));
    assert_eq!(pick(Flag::Invincible, &[decoy, enemy]), None);
}

/// A siegesniper beside the route of both enemies, who survive her shots.
fn siege() -> (BattleController, InstanceId, [InstanceId; 2]) {
    let mut run = load(
        &[("char_363_toddi", RANGED_TILE)],
        &[(1, 0, 1)],
        BattleSide::Enemy,
    );
    for spec in &mut run.enemies {
        spec.panel.set(Attribute::MaxHp, Fp::from(100_000));
        spec.panel.set(Attribute::MoveSpeed, Fp::from_float(0.5));
    }
    let mut battle = start(run);
    advance_until(&mut battle, |b| find(b, ENEMY).is_some());
    let operator = battle.operators().next().unwrap().0;
    let enemies = [DECOY, ENEMY].map(|key| find(&battle, key).unwrap());
    (battle, operator, enemies)
}

fn set_mass(battle: &mut BattleController, id: InstanceId, mass: f32) {
    battle
        .unit_mut(id)
        .overwrite(Attribute::MassLevel, Fp::from_float(mass));
}

/// _Filter_MassDes 2B08048: by the rounded mass level, then by hatred.
#[test]
fn a_siegesniper_takes_the_heaviest_and_of_equal_ones_the_most_hated() {
    let (mut b, operator, [decoy, enemy]) = siege();
    let own = b.unit(operator).searches.selectors[0].class.clone();
    let selector = Finder {
        class: own,
        ..circle(100.)
    };
    // The decoy has the higher taunt.
    for (masses, expected) in [
        ([0., 0.], decoy),
        ([0., 1.], enemy),
        ([3., 1.], decoy),
        // GetValueRoundToInt 2700408 makes both 1, and of 1.4 and 1.6 only the second 2.
        ([0.75, 1.25], decoy),
        ([1.4, 1.6], enemy),
    ] {
        for (id, mass) in [decoy, enemy].into_iter().zip(masses) {
            set_mass(&mut b, id, mass);
        }
        assert_eq!(one(&b, operator, &selector), Some(expected), "{masses:?}");
    }
    set_mass(&mut b, decoy, 2.);
    set_taunt(&mut b, enemy, 2);
    assert_eq!(one(&b, operator, &selector), Some(enemy));
}

/// UpdateTargets 2693B44 at the event of a basic attack with `_selectTargetTiming` 1: the target of
/// the cast takes the place of what the search finds while it is alive.
#[test]
fn a_late_attack_keeps_its_living_target_and_chooses_again_without_it() {
    let (mut base, operator, [decoy, enemy]) = siege();
    for id in [decoy, enemy] {
        set_mass(&mut base, id, 1.);
    }
    let source = base.instance_uid(operator);
    let casts = |b: &BattleController| targets(b, source).len();
    // Its first cast after both are in the range.
    let range = base.unit(operator).ranges[0].clone();
    advance_until(&mut base, |b| {
        [decoy, enemy].iter().all(|&id| b.range_touches(&range, id))
    });
    let before = casts(&base);
    advance_until(&mut base, |b| casts(b) > before);
    let chosen = [decoy, enemy].map(|id| base.instance_uid(id));
    assert_eq!(targets(&base, source).last(), Some(&chosen[0]));
    let ability = base
        .channel(operator, super::ability::Channel::Attack)
        .unwrap();
    // What the cast reaches, how it ends, and what is left of its cooldown then.
    let cast = |mut b: BattleController| {
        let from = b.trace().unwrap().len();
        let ends = |b: &BattleController| {
            let mut events = b.trace().unwrap()[from..].iter().map(|r| &r.event);
            events.find_map(|e| match e {
                Event::CastEnd {
                    uid, reason, after, ..
                } if *uid == source => Some((*reason, *after)),
                _ => None,
            })
        };
        advance_until(&mut b, |b| ends(b).is_some());
        assert!(!b.ability(&ability).cast.active);
        let reached = events(&b).skip(from).filter_map(|e| match e {
            Event::Effect { uid, target, .. } if *uid == source => Some(*target),
            _ => None,
        });
        (reached.collect::<Vec<_>>(), ends(&b).unwrap())
    };
    let (reached, end) = cast(base.clone());
    assert_eq!((reached, end.0), (vec![chosen[0]], 0));
    // The other one would come first now.
    let mut heavier = base.clone();
    set_mass(&mut heavier, enemy, 5.);
    assert_eq!(cast(heavier).0, [chosen[0]]);
    // It is no target of the search any more, but alive.
    let mut hidden = base.clone();
    hidden
        .add_buff(decoy, None, flagged("hidden", Flag::Invincible))
        .unwrap();
    assert_eq!(cast(hidden.clone()).0, [chosen[0]]);
    // It is dead.
    let mut dead = base.clone();
    dead.finish_me(decoy, Reason::HpZero);
    assert_eq!(cast(dead.clone()), (vec![chosen[1]], end));
    // With no one else the cast is lost (2694854-68, 269675C), and the next can follow at once.
    dead.add_buff(enemy, None, flagged("hidden", Flag::Invincible))
        .unwrap();
    assert_eq!(cast(dead), (vec![], (3, 0)));
}

#[test]
fn hatred_decides_with_the_native_weights() {
    let (mut b, [first, second], [decoy, enemy]) = four();
    let pick = |b: &BattleController| one(b, enemy, &circle(100.));
    // Built in F1 and F2: 1000 per second and 1 for the count, which starts again.
    let time = Fp::from_raw(b.character(first).built_hatred.raw_value());
    assert_eq!(time, Fp::from(1) + FIXED_DELTA_TIME_FP * Fp::from(1000));
    let time = FIXED_DELTA_TIME_FP + FIXED_DELTA_TIME_FP;
    let built = b.character(second).built_hatred;
    assert_eq!(built, Fp::from(1) + time * Fp::from(1000));

    // -(count + 1000 t) is below any distance to the exit; of two operators the later one leads.
    assert_eq!(pick(&b), Some(second));
    set_taunt(&mut b, first, 1);
    assert_eq!(pick(&b), Some(first));
    set_taunt(&mut b, first, 0);
    // An enemy gets 1e8 for a level, an operator 3e8. No level is above 2 in the range of the data.
    b.override_range(
        decoy,
        Attribute::TauntLevel,
        Some((None, Some(4.into()))),
        false,
    );
    for (operator, neutral, expected) in
        [(0, 1, decoy), (1, 2, second), (1, 3, second), (1, 4, decoy)]
    {
        set_taunt(&mut b, second, operator);
        set_taunt(&mut b, decoy, neutral);
        assert_eq!(pick(&b), Some(expected), "{operator} {neutral}");
    }
    b.override_range(decoy, Attribute::TauntLevel, None, false);
    // The level is the nearest integer, and of two the even one (99E9BB8).
    let levels = [(0.75, 1), (0.5, 0), (1.5, 2), (2.5, 2)];
    for (taunt, level) in levels {
        b.unit_mut(decoy)
            .overwrite(Attribute::TauntLevel, Fp::from_float(taunt));
        assert_eq!(b.unit(decoy).taunt(), level);
    }
    // Equal weights leave the lower UID, also of operators.
    set_taunt(&mut b, decoy, 0);
    set_taunt(&mut b, second, 0);
    b.character_mut(second).built_hatred = b.character(first).built_hatred;
    assert_eq!(pick(&b), Some(first));
    // 300000 s after the start the cap is reached.
    let late = Character::built_hatred(1, Fp::from(300_000));
    assert_eq!(late, Fp::from(300_000_000));
}

#[test]
fn operators_built_in_one_frame_count_up() {
    let mut run = mixed(BattleSide::Enemy);
    run.operations[1].stamp = run.operations[0].stamp;
    let mut battle = start(run);
    advance_until(&mut battle, |b| b.operators().count() == 2);
    assert_eq!(battle.fixed_frame_cnt(), 1);
    let ids = battle.operators().map(|(id, _)| id);
    let hatred: Vec<_> = ids.map(|id| battle.character(id).hatred()).collect();
    assert_eq!(hatred[1] - hatred[0], Fp::from(1));
}

/// Character.UpdateHatred reads the count of the running frame again, which starts with 0.
#[test]
fn a_change_of_the_taunt_level_counts_the_operators_of_its_own_frame() {
    let (mut b, [first, _], _) = four();
    let time = b.character(first).built_at * Fp::from(1000);
    assert_eq!(b.character(first).hatred(), Fp::from(1) + time);
    let taunt = buff("taunt", &[(Attribute::TauntLevel, Op::Addition, 1.)]);
    let own = b.add_buff(first, None, taunt).unwrap().unwrap();
    assert_eq!(b.character(first).hatred(), Fp::from(300_000_000) + time);
    b.remove_buff(own);
    assert_eq!(b.character(first).hatred(), time);
}

#[test]
fn of_two_enemies_in_one_step_of_distance_the_older_comes_first() {
    let mut run = mixed(BattleSide::Enemy);
    let decoy_index = template(&run, DECOY);
    run.enemies[decoy_index]
        .panel
        .set(Attribute::TauntLevel, Fp::from(0));
    // It overtakes the decoy before they reach an operator.
    let enemy = template(&run, ENEMY);
    run.enemies[enemy]
        .panel
        .set(Attribute::MoveSpeed, Fp::from(3));
    run.operations.truncate(0);
    let mut battle = start(run);
    advance_until(&mut battle, |b| find(b, ENEMY).is_some());
    let [decoy, enemy] = [DECOY, ENEMY].map(|k| find(&battle, k).unwrap());
    let mut searcher = battle.clone();
    let distance = |b: &BattleController, id| -b.enemy_hatred(id).as_float();
    let mut nearer = Vec::new();
    while nearer.last() != Some(&enemy) {
        battle.on_tick(|_, _| {});
        searcher.clone_from(&battle);
        if distance(&battle, enemy) < distance(&battle, decoy) {
            // A neutral bystander searches: the second decoy has not come yet.
            let source = searcher.allocate(PlayerSide::Default, None, "Enemy");
            let mut unit = searcher.enemy(decoy).clone();
            unit.unit.update_side_and_layer(BattleSide::Neutral);
            searcher.born(source, |b, id| b.place_enemy(id, unit));
            nearer.push(one(&searcher, source, &circle(100.)).unwrap());
        }
    }
    assert!(nearer.len() > 1 && nearer[..nearer.len() - 1].iter().all(|&id| id == decoy));
}

#[test]
fn searches_draw_no_random_numbers() {
    let mut battle = start(mixed(BattleSide::Enemy));
    let (_, operators) = uids(&mut battle);
    let mut drawn = battle.game().unwrap().map_random.clone();
    advance_until(&mut battle, |b| {
        operators.iter().all(|&op| targets(b, op).len() > 3)
    });
    let game = battle.game.as_mut().unwrap();
    assert_eq!(
        game.map_random.range_float(0., 1.),
        drawn.range_float(0., 1.)
    );
    for random in [&mut battle.random_imp, &mut battle.random_trivial] {
        let mut fresh = LegacyRandom::new(0);
        assert_eq!(random.range_float(0., 1.), fresh.range_float(0., 1.));
    }
}

#[test]
fn battle_side_is_independent_and_never_inherited() {
    let mut run = load(
        &[(MELEE, MELEE_TILE)],
        &[(1, 0, 1), (10, 1, 1), (50, 0, 1)],
        BattleSide::Neutral,
    );
    run.squad[0].panel.set(Attribute::RespawnTime, Fp::from(1));
    let combat = run.enemies[template(&run, DECOY)].combat.clone();
    let mut battle = start(run);
    let deployed = |b: &BattleController| b.operators().next().map(|(id, _)| id);

    advance_until(&mut battle, |b| {
        find(b, ENEMY).is_some() && deployed(b).is_some()
    });
    let operator = deployed(&battle).unwrap();
    let [decoy, enemy] = [DECOY, ENEMY].map(|key| find(&battle, key).unwrap());
    let side = |b: &BattleController, id| b.unit(id).side;
    assert_eq!(side(&battle, operator), BattleSide::Ally);
    assert_eq!(side(&battle, enemy), BattleSide::Enemy);
    assert_eq!(side(&battle, decoy), BattleSide::Neutral);

    // A side change leaves implementation type, player side and UID alone.
    let uid = battle.instance_uid(decoy);
    // 2BCF8AC-D4.
    for (id, side) in [(decoy, BattleSide::Ally), (operator, BattleSide::Neutral)] {
        battle.switch_side(id, side);
    }
    assert!(battle.is_enemy(decoy) && !battle.is_enemy(operator));
    assert_eq!(battle.instance_uid(decoy), uid);
    for id in [operator, enemy, decoy] {
        assert_eq!(battle.unit(id).player_side, PlayerSide::Default);
    }

    // Pausing follows the player side only.
    let ticked = |b: &mut BattleController| {
        let mut ids = Vec::new();
        b.on_tick(|_, event| {
            if let crate::engine::TickEvent::Tick(id) = event {
                ids.push(id);
            }
        });
        ids
    };
    battle.mark_player_active(PlayerSide::Default, false);
    assert!(ticked(&mut battle).is_empty());
    battle.mark_player_active(PlayerSide::Default, true);
    let active = ticked(&mut battle);
    assert!(
        [operator, enemy, decoy]
            .iter()
            .all(|id| active.contains(id))
    );

    // 273BC60 reinitializes allegiance, not the pooled object's layer.
    advance_until(&mut battle, |b| deployed(b).is_none());
    advance_until(&mut battle, |b| deployed(b).is_some());
    let redeployed = deployed(&battle).unwrap();
    assert_eq!(side(&battle, redeployed), BattleSide::Ally);
    assert_eq!(
        battle.unit(redeployed).root_layer,
        BattleSide::Neutral.layer()
    );
    advance_until(&mut battle, |b| b.instance_uid(decoy) == 0);
    advance_until(&mut battle, |b| find(b, DECOY).is_some());
    let respawned = find(&battle, DECOY).unwrap();
    assert_eq!(side(&battle, respawned), BattleSide::Neutral);
    assert_eq!(battle.unit(respawned).root_layer, BattleSide::Ally.layer());

    // Reusing the recycled object sets both facts anew.
    let panel = battle.unit(respawned).attributes.raw;
    assert_eq!(
        battle.allocate(PlayerSide::SideA, Some(decoy), "Enemy"),
        decoy
    );
    let class = battle.unit(respawned).class.clone();
    let unit = battle.new_unit(
        decoy,
        class,
        panel,
        BattleSide::Enemy,
        combat,
        crate::entity::Kept::default(),
    );
    assert_eq!(
        (unit.player_side, unit.side),
        (PlayerSide::SideA, BattleSide::Enemy)
    );
}
