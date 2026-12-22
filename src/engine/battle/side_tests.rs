use super::*;
use crate::engine::{InstanceId, Panel};
use crate::entity::{BattleSide, Search, TriggerId};
use crate::stage::level::{Action, ActionKind, Fragment};
use crate::stage::{GameData, GridPosition, Input, Member, Operation, PrefabData};
use std::path::Path;
use std::sync::LazyLock;

// The decoy shares the enemy's route and speed, spawns first and has the higher taunt.
const DECOY: &str = "enemy_1007_slime";
const ENEMY: &str = "enemy_1002_nsabr";
const MELEE: &str = "char_284_spot";
const RANGED: &str = "char_503_rang";
const MELEE_TILE: GridPosition = GridPosition { row: 3, col: 5 };
const RANGED_TILE: GridPosition = GridPosition { row: 4, col: 5 };

pub(super) static DATA: LazyLock<(GameData, PrefabData)> = LazyLock::new(|| {
    (
        GameData::open(Path::new("data")).unwrap(),
        PrefabData::open(Path::new("prefab_data")).unwrap(),
    )
});

/// Admission rejects non-enemy units, so tests change the imported side of a loaded run.
fn load(squad: &[(&str, GridPosition)], ops: &[(u32, u8, u32)], decoy: BattleSide) -> Run {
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
        kind: ActionKind::Spawn {
            key: key.into(),
            route_index: 2,
            count,
            interval: 60.,
            auto_preview_route: false,
        },
    };
    run.stage.waves = vec![vec![Fragment {
        pre_delay: 0.,
        actions: vec![spawn(DECOY, 0., 2), spawn(ENEMY, 0.05, 1)],
    }]];
    for (data, _) in run.stage.enemies.values_mut() {
        data.move_speed = 1.;
    }
    let decoy_index = template(&run, DECOY);
    let spec = &mut run.enemies[decoy_index];
    spec.side = decoy;
    spec.panel.0[Panel::TAUNT] = Fp::from(1).raw_value();
    run
}

pub(super) fn template(run: &Run, key: &str) -> usize {
    run.stage.enemies.keys().position(|k| k == key).unwrap()
}

pub(super) fn start(run: Run) -> BattleController {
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
    events(battle).any(|e| matches!(e, Event::Finish { uid, .. } if *uid == unit))
}

/// A melee operator with one block slot and a ranged operator, both beside the route.
pub(super) fn mixed(decoy: BattleSide) -> Run {
    let mut run = load(
        &[(MELEE, MELEE_TILE), (RANGED, RANGED_TILE)],
        &[(1, 0, 1), (2, 0, 2)],
        decoy,
    );
    run.squad[0].panel.0[Panel::BLOCK] = Fp::from(1).raw_value();
    // Even an incorrectly targeted decoy must survive to the exit.
    let decoy_index = template(&run, DECOY);
    run.enemies[decoy_index].panel.0[Panel::HP] = Fp::from(100_000).raw_value();
    run
}

fn uids(battle: &mut BattleController) -> ([u32; 2], [u32; 2]) {
    advance_until(battle, |b| {
        find(b, ENEMY).is_some() && b.game().unwrap().deployed().count() == 2
    });
    let units = [DECOY, ENEMY].map(|key| battle.instance_uid(find(battle, key).unwrap()));
    let ids: Vec<_> = battle.game().unwrap().deployed().collect();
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
    battle.unit_mut(id).side = BattleSide::Ally;
    let melee = operators[0];
    let before = targets(&battle, melee).len();
    advance_until(&mut battle, |b| targets(b, melee).len() > before);
    assert_eq!(targets(&battle, melee)[before], decoy);

    battle.release(id);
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
        let combat = run.enemies[decoy_index].combat.as_mut().unwrap();
        if !armed {
            combat.abilities.clear();
            combat.modes[0].slots = Ok(Default::default());
        }
        let mode = combat.modes[0].slots.as_ref().unwrap();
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

#[test]
fn moving_unit_attacks_operators_only_from_the_opposite_side() {
    for (side, attacks) in [(BattleSide::Enemy, true), (BattleSide::Neutral, false)] {
        let mut run = load(&[(RANGED, RANGED_TILE)], &[(1, 0, 1)], side);
        for spec in &mut run.enemies {
            // Both only have a Combat slot; put its ability in the Attack slot too.
            let combat = spec.combat.as_mut().unwrap();
            combat.triggers.push(Search {
                blocked_first: false,
                ground_only: true,
                air_first: false,
            });
            let mode = combat.modes[0].slots.as_mut().unwrap();
            mode.attack = mode.combat.map(|ability| (ability, TriggerId(0)));
            spec.radius = Some(1.5);
            spec.panel.0[Panel::HP] = Fp::from(100_000).raw_value();
        }
        run.squad[0].panel.0[Panel::HP] = Fp::from(100_000).raw_value();
        let mut battle = start(run);
        advance_until(&mut battle, |b| find(b, ENEMY).is_some());
        let [decoy, enemy] = [DECOY, ENEMY].map(|k| battle.instance_uid(find(&battle, k).unwrap()));
        advance_until(&mut battle, |b| leaked(b, decoy) && leaked(b, enemy));
        assert_eq!(!targets(&battle, decoy).is_empty(), attacks, "{side:?}");
        assert!(!targets(&battle, enemy).is_empty(), "{side:?}");
    }
}

#[test]
fn battle_side_is_independent_and_never_inherited() {
    let mut run = load(
        &[(MELEE, MELEE_TILE)],
        &[(1, 0, 1), (10, 1, 1), (50, 0, 1)],
        BattleSide::Neutral,
    );
    run.squad[0].panel.0[Panel::RESPAWN] = Fp::from(1).raw_value();
    let mut battle = start(run);
    let deployed = |b: &BattleController| b.game().unwrap().deployed().next();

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
    battle.unit_mut(decoy).side = BattleSide::Ally;
    battle.unit_mut(operator).side = BattleSide::Neutral;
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

    // Redeploy and the pooled second spawn of the same template take their configured side.
    advance_until(&mut battle, |b| deployed(b).is_none());
    advance_until(&mut battle, |b| deployed(b).is_some());
    let redeployed = deployed(&battle).unwrap();
    assert_eq!(side(&battle, redeployed), BattleSide::Ally);
    advance_until(&mut battle, |b| b.instance_uid(decoy) == 0);
    advance_until(&mut battle, |b| find(b, DECOY).is_some());
    let respawned = find(&battle, DECOY).unwrap();
    assert_eq!(side(&battle, respawned), BattleSide::Neutral);

    // Reusing the recycled object sets both facts anew.
    let panel = battle.unit(respawned).panel;
    assert_eq!(battle.allocate(PlayerSide::SideA, Some(decoy)), decoy);
    let unit = battle.new_unit(decoy, panel, BattleSide::Enemy, None);
    assert_eq!(
        (unit.player_side, unit.side),
        (PlayerSide::SideA, BattleSide::Enemy)
    );
}
