use super::buff_tests::{buff, run_for, stunning};
use super::side_tests::{DATA, advance_until, events, find, mixed, start, targets, template};
use super::*;
use crate::engine::{Attribute, EnemyState, InstanceId, Operation as Op, TickEvent};
use crate::entity::{BattleSide, Character, ComponentKey, DamageType, Marker, ModeSpec};
use crate::parts::ability::attack::MeleeAttack;
use crate::parts::ability::ranged::{Plain, Ranged};
use crate::stage::{GridPosition, Input, Member, Operation};

mod mode_transition;

pub(super) const SLIME: &str = "enemy_1007_slime";
const MOCOCK: &str = "enemy_1028_mocock";
pub(super) const SPOT: &str = "char_284_spot";
pub(super) const RANG: &str = "char_503_rang";
const DURIN: &str = "char_501_durin";

/// Card `i + 1` is deployed at the `i`-th entry's frame, tile (row, col) and direction.
pub(super) fn load(stage: &str, squad: &[(&str, u32, (i32, i32), u8)]) -> Run {
    let (data, prefabs) = &*DATA;
    Run::load(data, stage, prefabs, &input(squad)).unwrap()
}

/// The same without skills, as an input.
pub(super) fn input(squad: &[(&str, u32, (i32, i32), u8)]) -> Input {
    Input {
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
                skin: None,
                module: None,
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
    }
}

/// Enemy initialization (2B86B0C, 2B8CB60) uses its own components, even with no cards.
#[test]
fn main_06_01_attaches_the_same_enemy_abilities_with_or_without_a_squad() {
    use crate::stage::schedule::{Action, Fragment, Wave};

    let bindings = |mut run: Run| {
        // Spawn one of each before the stage can end or the first card is deployed.
        let actions = run
            .stage
            .enemies
            .0
            .iter()
            .map(|own| Action {
                key: Some(own.level_key.clone()),
                ..Action::default()
            })
            .collect();
        run.stage.waves = vec![Wave {
            fragments: vec![Fragment {
                pre_delay: 0.,
                actions,
            }],
            ..Wave::default()
        }];
        let mut b = BattleController::with_global_counter(78182649, 136);
        b.start_game(Arc::new(run));
        advance_until(&mut b, |b| b.enemies().count() == 6);
        assert!(b.operators().next().is_none());
        let bindings = b.enemies().map(|(id, enemy)| {
            let unit = b.unit(id);
            let key = enemy.prefab_key();
            let mut attached = unit.attached.iter();
            let ability = attached
                .next()
                .unwrap_or_else(|| panic!("{key} is unarmed"));
            assert!(attached.next().is_none(), "{key}");
            let class = &b.ability(ability).class;
            let shot = if let Some(shooter) = class.concrete().downcast_ref::<Ranged<Plain>>() {
                Some(shooter.own.shot.key.clone())
            } else {
                assert!(
                    class.concrete().is::<MeleeAttack>(),
                    "{key} has no damaging hit"
                );
                None
            };
            let slots = &unit.modes[unit.mode];
            let name = b.anim_key(ability).unwrap();
            let key_name = crate::entity::Clips::resolve_key(&name, unit, &b, None).unwrap();
            let clip = unit.clips.0[key_name].faces[0].as_ref().unwrap();
            (
                key.to_owned(),
                slots.combat.is_some(),
                slots.attack.is_some(),
                shot,
                clip.duration,
                clip.markers
                    .iter()
                    .find(|(_, m)| *m == Marker::Attack)
                    .unwrap()
                    .0,
            )
        });
        bindings.collect::<Vec<_>>()
    };
    let stage = "main_06-01";
    let squad = [("char_120_hibisc", 300, (1, 3), 1)];
    assert_eq!(bindings(load(stage, &[])), bindings(load(stage, &squad)));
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
    let enemy = |run: &Run, key| run.enemies[template(run, key)].combat.clone();
    let slime = enemy(&load("main_00-01", &[(SPOT, 160, (2, 2), 1)]), SLIME);
    assert_eq!(slime.abilities.len(), 1);
    let mode = |combat: &crate::entity::Combat| combat.modes[0].clone();
    assert!(mode(&slime).combat.is_some() && mode(&slime).attack.is_none());
    let mocock = enemy(&run, MOCOCK);
    assert_eq!(mocock.abilities.len(), 1);
    let attack = mode(&mocock).attack.unwrap();
    assert_eq!(mode(&mocock).combat, Some(attack));

    let rules = |i: usize| {
        let combat = &run.squad[i].combat;
        let trigger = mode(combat).trigger.unwrap();
        let selector = combat.searches.triggers[trigger.0].selector.unwrap();
        let selector = &combat.searches.selectors[selector.0].class;
        let options = selector
            .read_board(&crate::engine::Blackboard::default())
            .options;
        let class = format!("{selector:?}");
        let class = class.split('(').next().unwrap().split(' ').next().unwrap();
        (class.to_owned(), !options.unwrap().motion.1)
    };
    let named = |class: &str, ground| (class.to_owned(), ground);
    assert_eq!(
        [0, 1, 2].map(rules),
        [
            named("Preferring", false),
            named("Blocked", true),
            named("Plain", false)
        ]
    );
}

// 41-p51-b, battle 2.
pub(in crate::engine) const MAIN_01_01: &str = "stage main_01-01
run seed=78182649
member 2147483652 char_503_rang 0 1 0 0 -1 0
member 2147483784 char_381_bubble 0 1 8 0 0 1
member 2147483667 char_501_durin 0 1 19 0 -1 0
op 3f7ffff0 0 2147483652 2 6 3
op 4185554d 0 2147483784 3 5 3
op 41effff1 0 2147483667 4 6 3
";

pub(in crate::engine) fn captured_battle(counter: u32, header: &str) -> BattleController {
    let h = crate::trace::Trace::parse(&format!("trace 4 test\n{header}"))
        .unwrap()
        .header;
    let (data, prefabs) = &*DATA;
    let run = Run::load(data, &h.stage_id, prefabs, &h.input).unwrap();
    // Two deck previews per card and one allocation per enemy template precede state 0 1.
    let loading = 2 * run.squad.len() + run.enemies.len();
    let mut battle = BattleController::with_global_counter(h.seed, counter - loading as u32);
    battle.record_trace();
    battle.start_replay(Arc::new(run), true);
    assert!(battle.trace().unwrap().iter().any(|r| matches!(r.event,
        Event::State { from: 0, to: 1, objects, .. } if objects == counter)));
    battle
}

/// 120-r2b:2 seq 262767–72, 263021–23, 263192. The group inherits the attack clock,
/// not the 180000 s period of the first child.
#[test]
fn a_replacement_group_starts_on_the_period_it_borrowed() {
    use super::skill_tests::{rows, run_to};
    let mut b = captured_battle(
        188,
        "stage act25side_01
run seed=78182649
member 2147483875 char_401_elysm 2 80 0 0 0 7
member 2147483868 char_107_liskam 2 80 0 0 0 7
member 2147483871 char_204_platnm 2 80 0 0 0 7
member 2147483864 char_252_bibeak 2 80 0 0 0 7
op 3ffffff0 0 2147483875 4 4 1
op 41bffff4 0 2147483868 4 2 1
op 41c1ddd2 2 2147483875 4 4 0
op 4213fff7 0 2147483871 3 2 1
op 426bfff1 0 2147483864 3 3 2
op 4286776f 2 2147483875 4 4 0
op 4286aaa2 2 2147483871 3 2 0
",
    );
    run_to(&mut b, 2253);
    let rows = rows(&b, 222, 2213);
    assert!(
        rows.contains(
            &"2214 7 cast_end 222 ActiveBuffAbility 0 773093970114560 773093970114560".into()
        ),
        "{rows:?}"
    );
    assert!(
        rows.contains(&"2234 7 cast_end 222 AbilityParallelGroup 0 2576983040 0".into()),
        "{rows:?}"
    );
    assert!(
        rows.contains(&"2253 3 unit_state 222 2 1".into()),
        "{rows:?}"
    );
}

// R1 c2 through the first activation of skill 3.
const RANDOM_GROUP: &str = "stage main_02-10
run seed=78182649
member 2147483813 char_102_texas 2 80 0 5 0 7
member 2147483820 char_1028_texas2 2 90 0 5 0 7
member 2147483821 char_274_astesi 2 80 0 5 1 7 uniequip_002_astesi 1
member 2147483822 char_478_kirara 2 80 0 5 0 7
member 2147483823 char_158_milu 2 80 0 5 0 7
member 2147483824 char_332_archet 2 90 0 5 0 7
member 2147483825 char_298_susuro 2 70 0 5 0 7
member 2147483826 char_103_angel 2 90 0 5 0 7
member 2147483827 char_264_f12yin 2 90 0 5 2 7
op 3ffffff0 0 2147483813 2 4 0
op 415ffff2 0 2147483827 2 6 1
op 4209fff7 2 2147483827 2 6 0
";

/// The draws for a chance: the frame, the index, the value, the chance and the outcome.
fn talent_draws(b: &BattleController) -> impl DoubleEndedIterator<Item = [u32; 5]> + '_ {
    b.trace()
        .unwrap()
        .windows(2)
        .filter_map(|pair| match (&pair[0].event, &pair[1].event) {
            (Event::Draw { index, value }, Event::Dice { prob, hit }) => Some([
                pair[0].frame,
                *index as u32 - 1,
                (f64::from_bits(*value) as f32).to_bits(),
                *prob,
                (*hit).into(),
            ]),
            _ => None,
        })
}

#[test]
fn random_group_keeps_duplicate_weights_but_excludes_every_copy_of_the_last_pick() {
    let mut b = captured_battle(237, RANDOM_GROUP);
    super::skill_tests::run_to(&mut b, 701);
    // 120-r1c0 battle 2.
    let chance = 0x3e4c_cccd;
    assert_eq!(
        talent_draws(&b).collect::<Vec<_>>(),
        [
            [488, 0, 1049624946, chance, 0],
            [513, 2, 1061212173, chance, 0],
            [538, 4, 1032827630, chance, 1],
            [701, 5, 1065119773, chance, 0],
        ]
    );
}

#[test]
fn switching_mode_restarts_the_skill_and_queues_idle_after_the_exit_clip() {
    use super::skill_tests::run_to;
    let mut b = captured_battle(237, RANDOM_GROUP);
    run_to(&mut b, 1039);
    let id = b
        .operators()
        .find(|&(id, _)| b.instance_uid(id) == 245)
        .unwrap()
        .0;
    assert_eq!(b.unit(id).mode_index(), 2);
    let states: Vec<_> = b
        .trace()
        .unwrap()
        .iter()
        .filter_map(|r| match r.event {
            Event::UnitState { uid: 245, from, to } if r.frame == 1039 => Some((from, to)),
            _ => None,
        })
        .collect();
    assert_eq!(states, [(4, -1), (-1, 4), (4, 1)]);
    let name = |b: &BattleController| b.unit(id).playback.as_ref().unwrap().face.name.clone();
    run_to(&mut b, 1849);
    assert_eq!(&*name(&b), "Skill_3_Idle");
    run_to(&mut b, 1850);
    assert_eq!(b.unit(id).mode_index(), 0);
    assert_eq!(&*name(&b), "Skill_3_End");
    let mut interrupted = b.clone();
    interrupted.play_at_speed(id, "Attack_1", 1.);
    interrupted.tick_animation(id, 0.2);
    assert_eq!(&*name(&interrupted), "Attack_A");
    b.tick_animation(id, 0.2);
    assert_eq!(&*name(&b), "Idle");
    assert!(b.unit(id).playback.as_ref().unwrap().elapsed > 0.);
}

#[test]
fn random_group_remembers_the_previous_child_across_engagements() {
    use crate::engine::ability::Channel::Attack;
    let mut b = captured_battle(237, RANDOM_GROUP);
    super::skill_tests::run_to(&mut b, 1035);
    let id = b
        .operators()
        .find(|&(id, _)| b.instance_uid(id) == 245)
        .unwrap()
        .0;
    // Isolate c2's six talent rolls without group casts, then reattach the normal attack.
    for _ in 0..6 {
        assert!(b.before_channel(id, Attack));
    }
    assert!(b.switch_ability_mode(id, 0, true, false, false));
    let group = b.channel(id, Attack).unwrap();
    let trigger = b.attack_trigger(id).unwrap();
    for pick in [0, 1] {
        b.reset_cooldown(&group, false);
        assert!(b.search_trigger(&trigger, true));
        assert!(b.start_channel(id, Attack, true));
        assert!(b.ability(&b.ability(&group).children[pick].0).cast.active);
        b.interrupt_channel(id, Attack);
    }
    assert!(b.before_channel(id, Attack));
    // The next talent roll in c2 (F2120, seq 88556).
    let [_, roll @ ..] = talent_draws(&b).next_back().unwrap();
    assert_eq!(roll, [31, 1058673309, 0x3e4c_cccd, 0]);
}

#[test]
fn random_group_keeps_the_unready_pick_without_retrying() {
    let mut b = captured_battle(237, RANDOM_GROUP);
    super::skill_tests::run_to(&mut b, 537);
    let id = b
        .operators()
        .find(|&(id, _)| b.instance_uid(id) == 245)
        .unwrap()
        .0;
    let group = b
        .channel(id, crate::engine::ability::Channel::Attack)
        .unwrap();
    let second = b.ability(&group).children[1].0.clone();
    b.reset_cooldown(&second, true);
    let before = b.random_imp().drawn;
    assert!(!b.cast_direct(&group, None, true));
    assert_eq!(b.random_imp().drawn, before);
    // The failed attempt selected B, leaving both A entries for the next pick.
    b.cast_direct(&group, None, true);
    assert_eq!(b.random_imp().drawn, before + 1);
}

#[test]
fn arrow_tracks_the_recycled_graphic_holder() {
    // 41-p51-b.2: UID 504 tracks the recycled wteeth 485.
    let mut battle = captured_battle(274, MAIN_01_01);
    advance_until(&mut battle, |b| b.fixed_frame_cnt() == 4594);
    let arrow = battle.trace().unwrap().iter().find_map(|r| match r.event {
        Event::Fly {
            uid: 504, position, ..
        } if r.frame == 4594 => Some(position),
        _ => None,
    });
    assert_eq!(arrow, Some((0x40ae6738, 0x4016c3ca)));
}

#[test]
fn a_shooter_selects_an_operator_only_once_located() {
    // 50-refs.1: UID 305 is born in range at F2580 and located at F2611, after UID 298 has ticked.
    let mut battle = captured_battle(
        261,
        "stage main_04-02
run seed=78182649
member 2147483695 char_284_spot 0 1 4 0 0 1
member 2147483784 char_381_bubble 0 40 8 0 0 1
member 2147483652 char_503_rang 0 1 0 0 -1 0
member 2147483667 char_501_durin 0 1 19 0 -1 0
op 411ffff6 0 2147483784 4 7 3
op 4192aaa2 0 2147483667 4 5 1
op 42abfff5 0 2147483652 2 8 0
op 42acaaa0 0 2147483695 1 8 0
",
    );
    advance_until(&mut battle, |b| b.fixed_frame_cnt() == 2612);
    let casts: Vec<_> = battle
        .trace()
        .unwrap()
        .iter()
        .filter_map(|r| match r.event {
            Event::Cast {
                uid, target: 305, ..
            } => Some((r.frame, uid)),
            _ => None,
        })
        .collect();
    assert_eq!(casts, [(2612, 298)]);
}

#[test]
fn a_shared_ability_counts_down_once_per_frame() {
    let mut run = load("main_01-01", &[(RANG, 30, (2, 6), 3)]);
    run.stage.max_life_point = 1000;
    let mut battle = start(run);
    let ability = |b: &BattleController, id: InstanceId| {
        let [ability] = &b.unit(id).parts[..] else {
            panic!("mocock has one ability");
        };
        let ability = b.ability(ability);
        (
            ability.cooldown.remaining,
            ability.cast.active.then_some(ability.cast.frame),
        )
    };
    let casting = |b: &BattleController| {
        find(b, MOCOCK).filter(|&id| ability(b, id).1 == Some(b.fixed_frame_cnt()))
    };
    advance_until(&mut battle, |b| casting(b).is_some());
    let id = casting(&battle).unwrap();
    // The cast frame itself does not count.
    let period = battle.part(id, 0).cooldown.period;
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
    let operator = battle.blocker(id).unwrap();
    battle.finish_me(operator, Reason::Withdraw);
    assert!(battle.blocker(id).is_none());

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

#[test]
fn a_strike_turns_the_enemy_like_a_shot() {
    // The slime has walked left past the tile when Spot appears on it.
    let mut battle = start(load("main_00-01", &[(SPOT, 605, (2, 2), 1)]));
    advance_until(&mut battle, |b| b.fixed_frame_cnt() == 605);
    let id = find(&battle, SLIME).unwrap();
    assert!(battle.enemy(id).map_position().0 < 2. && battle.unit(id).left);
    advance_until(&mut battle, |b| b.part(id, 0).cast.active);
    assert!(!battle.unit(id).left);
}

#[test]
fn a_stunned_operator_that_loses_its_target_goes_idle_and_leaves_its_trigger_alone() {
    let mut battle = start(mixed(BattleSide::Enemy));
    // At its first cast both enemies are in range of the ranged operator.
    let casting = |b: &BattleController| {
        let (id, _) = b.operators().last()?;
        let cast = &b.part(id, 0).cast;
        cast.active.then_some(())?;
        (cast.frame == b.fixed_frame_cnt()).then_some(id)
    };
    advance_until(&mut battle, |b| casting(b).is_some());
    let id = casting(&battle).unwrap();
    let uid = battle.instance_uid(id);
    let target = targets(&battle, uid).pop().unwrap();
    let is_target = |&id: &InstanceId| battle.instance_uid(id) == target;
    let target = battle.enemies().map(|(id, _)| id).find(is_target).unwrap();
    battle.finish_me(target, Reason::HpZero);
    advance_until(&mut battle, |b| b.part(id, 0).cast.attack_events != 0);
    let lost = battle.fixed_frame_cnt() + 1;
    // The spell of the next P7 finds no target. The flag is set after the state poll of that tick
    // and cleared before the next.
    let play = |stunned| {
        let mut b = battle.clone();
        b.on_tick(|b, event| {
            if event == TickEvent::Phase(Phase::CoroutineSimulateTick) && stunned {
                b.add_buff(id, None, stunning()).unwrap();
            }
        });
        assert_eq!(b.remove_buff_by_key(id, "stun"), stunned);
        b.on_tick(|_, _| {});
        let records = b.trace().unwrap().iter().filter(|r| r.frame >= lost);
        let words = records.filter_map(|r| match r.event {
            Event::Cast { uid: u, .. } if u == uid => Some((r.frame - lost, "cast")),
            Event::CastEnd {
                uid: u, reason: 3, ..
            } if u == uid => Some((r.frame - lost, "end")),
            Event::UnitState { uid: u, to, .. } if u == uid => {
                Some((r.frame - lost, if to == 1 { "IDLE" } else { "ATTACK" }))
            }
            _ => None,
        });
        words.collect::<Vec<_>>()
    };
    assert_eq!(play(false), [(0, "cast"), (0, "end")]);
    let expected = [(0, "IDLE"), (0, "end"), (1, "cast"), (1, "ATTACK")];
    assert_eq!(play(true), expected);
}

#[test]
fn only_the_abilities_of_the_current_mode_count_down() {
    let mut run = load("main_00-01", &[(SPOT, 160, (2, 2), 1)]);
    let slime = template(&run, SLIME);
    let modes = &mut run.enemies[slime].combat.modes;
    // The second mode has nothing, the third the same ability as the first.
    modes.extend([
        modes[0].empty(1),
        ModeSpec {
            path_id: 2,
            ..modes[0].clone()
        },
    ]);
    let mut battle = start(run);
    let casting = |b: &BattleController| {
        let mut ids = b.enemies().map(|(id, _)| id);
        ids.find(|&id| b.part(id, 0).cast.active)
    };
    advance_until(&mut battle, |b| casting(b).is_some());
    let id = casting(&battle).unwrap();
    battle.on_tick(|_, _| {});
    let left = |b: &BattleController| b.part(id, 0).cooldown.remaining;

    let mut idle = battle.clone();
    assert!(idle.switch_mode(id, 1).unwrap());
    let before = left(&idle);
    assert!(before > Fp::EN5);
    for _ in 0..10 {
        idle.on_tick(|_, _| {});
        assert_eq!(left(&idle), before);
    }
    assert!(idle.switch_mode(id, 0).unwrap());
    assert_eq!(left(&idle), Fp::from(0));

    // Also one that both modes have: its cast is gone and it strikes again.
    assert!(battle.switch_mode(id, 2).unwrap());
    assert!(casting(&battle) != Some(id) && battle.ready(&battle.unit(id).parts[0]));
    battle.on_tick(|_, _| {});
    let ability = battle.part(id, 0);
    let frame = battle.fixed_frame_cnt();
    assert_eq!(
        ability
            .cast
            .active
            .then_some((ability.cast.frame, ability.cast.first)),
        Some((frame, false))
    );
    let period = ability.cooldown.period;
    battle.on_tick(|_, _| {});
    assert_eq!(left(&battle), period - FIXED_DELTA_TIME_FP);
}

#[test]
fn a_switch_shows_the_front_of_an_operator_that_last_looked_sideways() {
    let mut run = load("main_04-02", &[(RANG, 400, (2, 2), 0)]);
    let modes = &mut run.squad[0].combat.modes;
    modes.push(ModeSpec {
        path_id: 1,
        ..modes[0].clone()
    });
    let mut battle = start(run);
    let operator = |b: &BattleController| b.operators().next().map(|(id, _)| id);
    advance_until(&mut battle, |b| operator(b).is_some());
    let id = operator(&battle).unwrap();
    let back = |b: &BattleController| b.unit(id).back;
    // Deployed upwards, it shows its back, and a switch leaves that.
    assert!(back(&battle) && battle.switch_mode(id, 1).unwrap() && back(&battle));
    // The added mode has the parts of the first, whose object is on only in that one.
    assert!(battle.switch_mode(id, 0).unwrap());

    // A cast at a target beside it turns it left or right only.
    let sideways = |b: &BattleController| {
        let (x, y) = b.unit(id).face_to;
        b.part(id, 0).cast.active && y.abs() < x.abs()
    };
    advance_until(&mut battle, sideways);
    assert!(back(&battle));
    let left = battle.unit(id).left;
    assert!(battle.switch_mode(id, 1).unwrap());
    assert!(!back(&battle) && battle.unit(id).left == left);

    // IDLE turns it back up.
    advance_until(&mut battle, |b| b.character(id).state() == Character::IDLE);
    assert!(back(&battle));
}

#[test]
fn placeholder_routes_do_not_turn_an_operator() {
    // 60-p53 battle 0, F1235, UID 28 (#68281, #68283): the enemies of main_00-01 start in column 8
    // and its placeholder routes in column 0.
    let mut battle = start(load("main_00-01", &[(DURIN, 1235, (1, 3), 0)]));
    advance_until(&mut battle, |b| b.operators().next().is_some());
    let (id, _) = battle.operators().next().unwrap();
    let (x, y) = battle.unit(id).face_to;
    assert_eq!([x, y].map(f32::to_bits), [0x3ee4_f92e, 0x3f64_f92e]);
    assert!(!battle.unit(id).left);
}

#[test]
fn an_operator_goes_idle_the_way_it_was_deployed_unless_it_blocks() {
    // Deployed to the left, with the slime held on its right.
    let mut run = load("main_00-01", &[(SPOT, 160, (2, 2), 3)]);
    let modes = &mut run.squad[0].combat.modes;
    modes.push(ModeSpec {
        path_id: 1,
        ..modes[0].clone()
    });
    let mut battle = start(run);
    let spot = |b: &BattleController| b.operators().next().map(|(id, _)| id);
    let casting = |b: &BattleController| {
        let id = spot(b)?;
        b.part(id, 0).cast.active.then_some(id)
    };
    advance_until(&mut battle, |b| casting(b).is_some());
    let id = casting(&battle).unwrap();
    assert!(!battle.unit(id).left && !battle.blocked_by(id).is_empty());

    // The trigger is not due after the switch, so it goes idle and looks on at what it holds.
    let mut held = battle.clone();
    let first = held.blocked_by(id)[0];
    assert!(held.switch_mode(id, 2).unwrap());
    held.on_tick(|_, _| {});
    assert!(held.character(id).state() == Character::IDLE && !held.unit(id).left);
    assert_eq!(held.blocked_by(id)[0], first);

    // Once its cast ends with nothing left to hold it turns back.
    for enemy in battle.blocked_by(id) {
        battle.finish_me(enemy, Reason::HpZero);
    }
    assert!(!battle.unit(id).left);
    advance_until(&mut battle, |b| b.character(id).state() == Character::IDLE);
    assert!(battle.blocked_by(id).is_empty() && battle.unit(id).left);
    // Without force (2B67C78), so the right still shows.
    assert!(!battle.unit(id).pose().left);
}

#[test]
fn a_cast_that_has_waited_in_vain_no_longer_listens() {
    let mut run = load("main_00-01", &[(SPOT, 160, (2, 2), 1)]);
    let slime = template(&run, SLIME);
    let combat = &mut run.enemies[slime].combat;
    let attack = combat.abilities[0]
        .class
        .concrete()
        .downcast_ref::<MeleeAttack>()
        .unwrap();
    let clip = Arc::make_mut(combat.clips.0.get_mut(&attack.base.base.keys[0]).unwrap());
    for face in clip.faces.iter_mut().flatten() {
        let t = Arc::make_mut(face);
        t.markers = vec![(t.duration, Marker::Attack)].into();
    }
    let mut battle = start(run);
    let count = |b: &BattleController| {
        let slimes =
            |uid: u32| events(b).any(|e| matches!(e, Event::Create { uid: u, .. } if *u == uid));
        let effects = events(b).filter(|e| matches!(e, Event::Effect { uid, .. } if slimes(*uid)));
        let received =
            events(b).filter(|e| matches!(e, Event::AnimEvent { uid, .. } if slimes(*uid)));
        (effects.count(), received.count())
    };
    advance_until(&mut battle, |b| count(b).0 > 0);
    for _ in 0..5 {
        battle.on_tick(|_, _| {});
    }
    assert_eq!(count(&battle), (1, 0));
}

#[test]
fn a_cut_cast_plays_its_end_animation_unless_it_could_be_followed_at_once() {
    // The slime strikes at F with a clip of `duration` ticks, whose event is due in phase 9 of the
    // tick `cut` later; a switch to an empty mode ends the cast in phase 5 of that tick.
    let events = |end_anim: bool, stunned: bool, period: f32, duration: f32, cut: u32| {
        let mut run = load("main_00-01", &[(SPOT, 160, (2, 2), 1)]);
        let slime = template(&run, SLIME);
        let spec = &mut run.enemies[slime];
        spec.panel
            .set(Attribute::BaseAttackTime, Fp::from_float(period / 30.));
        spec.panel.set(Attribute::AttackSpeed, Fp::from(100));
        let combat = &mut spec.combat;
        let data = &mut combat.abilities[0];
        Arc::make_mut(&mut data.meta).interrupt_on_detach = true;
        let mut attack = data
            .class
            .concrete()
            .downcast_ref::<MeleeAttack>()
            .unwrap()
            .clone();
        let anim = &mut attack.base.base;
        anim.ends[0] = if end_anim { "Idle" } else { "" }.into();
        anim.cap = 1.;
        let scale = (period / duration).clamp(0.1, 1.);
        let clip = Arc::make_mut(combat.clips.0.get_mut(&anim.keys[0]).unwrap());
        for face in clip.faces.iter_mut().flatten() {
            let t = Arc::make_mut(face);
            t.duration = duration / 30.;
            t.markers = vec![((cut as f32 + 0.2) / 30. / scale, Marker::Attack)].into();
        }
        data.class = Arc::new(attack);
        combat.modes.push(combat.modes[0].empty(1));
        let mut battle = start(run);
        let casting = |b: &BattleController| {
            let mut ids = b.enemies().map(|(id, _)| id);
            ids.find(|&id| b.part(id, 0).cast.active)
        };
        advance_until(&mut battle, |b| casting(b).is_some());
        let id = casting(&battle).unwrap();
        for _ in 1..cut {
            battle.on_tick(|_, _| {});
        }
        battle.on_tick(|b, event| {
            if event == TickEvent::Phase(Phase::ALL[4]) {
                if stunned {
                    b.add_buff(id, None, stunning()).unwrap();
                }
                assert!(b.switch_mode(id, 1).unwrap());
            }
        });
        let uid = battle.instance_uid(id);
        let received = |e: &&Event| matches!(e, Event::AnimEvent { uid: u, .. } if *u == uid);
        super::side_tests::events(&battle).filter(received).count()
    };
    assert_eq!(events(true, false, 60., 30., 10), 0);
    // Without the key, and for a unit that cannot use abilities, the clip runs on.
    assert_eq!(events(false, false, 60., 30., 10), 1);
    assert_eq!(events(true, true, 60., 30., 10), 1);
    // The cooldown has run out before a cast that lasts longer.
    assert_eq!(events(true, false, 1.5, 30., 2), 1);
}

#[test]
fn an_enemy_does_not_turn_to_a_target_that_is_almost_where_it_stands() {
    // The slime walks left through the tile on which Spot appears, and strikes from just behind its
    // centre. Only from more than 0.2 away does it turn back (Entity.FaceToTarget 27B67C4).
    for (deployed, x, left) in [(595, 1.8286, true), (600, 1.7590, false)] {
        let mut battle = start(load("main_00-01", &[(SPOT, deployed, (2, 2), 1)]));
        advance_until(&mut battle, |b| b.fixed_frame_cnt() == deployed);
        let id = find(&battle, SLIME).unwrap();
        advance_until(&mut battle, |b| b.part(id, 0).cast.active);
        assert!((battle.enemy(id).map_position().0 - x).abs() < 1e-4);
        assert_eq!(battle.unit(id).left, left, "{deployed}");
    }
}

#[test]
fn an_enemy_does_not_turn_in_the_last_quarter_tile_before_its_target() {
    // The slime walks left through (3,3). Something turns it round, as a cast does.
    let turned = |from: u32, x: f32| {
        let mut battle = start(load("main_00-01", &[(SPOT, 3000, (2, 2), 1)]));
        advance_until(&mut battle, |b| b.fixed_frame_cnt() == from);
        let id = find(&battle, SLIME).unwrap();
        assert!((battle.enemy(id).map_position().0 - x).abs() < 1e-4 && battle.unit(id).left);
        battle.face_to(id, (1., 0.), false, false);
        advance_until(&mut battle, |b| b.unit(id).left);
        battle.enemy(id).map_position().0
    };
    // Before that its next step turns it back (2B897BC-D8), from there on only the way after it.
    assert!(turned(454, 3.2524) > 3.23);
    assert!(turned(455, 3.2357) < 3.05);
}

#[test]
fn an_operator_turns_left_or_right_as_the_direction_to_its_target_says() {
    let mut battle = start(load("main_00-01", &[(SPOT, 160, (2, 2), 1)]));
    advance_until(&mut battle, |b| b.operators().next().is_some());
    let (id, _) = battle.operators().next().unwrap();
    let mut left_after = |to| {
        battle.unit_mut(id).left = false;
        battle.face_to(id, to, false, false);
        battle.unit(id).left
    };
    // More sideways than not, it turns however near the target is (MapUtil.ParseDirection 2BFEB54).
    assert!(left_after((-0.15, 0.14)));
    // Otherwise it turns beyond 0.2 and the tolerance (26A6100).
    assert!(!left_after((-0.200005, 0.5)));
    assert!(left_after((-0.20002, 0.5)));
    // Straight down to the right is right, and up to the left is up, which turns by the distance.
    assert!(!left_after((-0.1, 0.1)));
}

#[test]
fn a_unit_with_no_more_than_the_tolerance_left_is_no_target() {
    use super::{modifier::HpSwitches, push_tests::held, search_tests::Finder};
    let (b, spot, id) = held();
    let selector = Finder::circle(2., serde_json::json!({}));
    // 27BDA70 accepts equality but 27AEF5C uses strict GT for targeting.
    for (raw, written, dead, target) in [
        (42_949, 0, true, false),
        (42_950, 42_950, false, false),
        (42_951, 42_951, false, true),
    ] {
        let mut b = b.clone();
        let from = b.trace().unwrap().len();
        b.set_hp(id, Fp::from_raw(raw), HpSwitches::default());
        assert_eq!(b.unit(id).hp.raw_value(), written);
        let changes: Vec<_> = b.trace().unwrap()[from..]
            .iter()
            .filter_map(|row| match row.event {
                crate::trace::Event::UnitState { uid, to, .. } if uid == b.instance_uid(id) => {
                    Some(to)
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            changes,
            if dead {
                vec![EnemyState::Dead as i32, -1]
            } else {
                vec![]
            }
        );
        assert_eq!(b.unfinished(id), !dead);
        assert_eq!(selector.found(&b, spot).contains(&id), target);
    }
}

/// The Ranger beside the way of an enemy without a defence, with this in the content of his arrows.
fn shooting(base: Option<bool>) -> (BattleController, InstanceId) {
    let mut run = load("main_00-01", &[(RANG, 1, (1, 6), 0)]);
    run.initial = run.cap;
    run.squad[0].panel.set(Attribute::HpRecovery, Fp::from(2));
    for spec in &mut run.enemies {
        spec.panel.set(Attribute::Def, Fp::from(0));
        spec.panel.set(Attribute::MaxHp, Fp::from(100_000));
    }
    let class = &mut run.squad[0].combat.abilities[0].class;
    let shooter = class.concrete().downcast_ref::<Ranged<Plain>>().unwrap();
    let mut shooter = Ranged {
        base: shooter.base.clone(),
        own: shooter.own.clone(),
        kind: Plain,
    };
    shooter.own.cached = base;
    *class = Arc::new(shooter);
    let mut b = start(run);
    advance_until(&mut b, |b| {
        b.operators().count() == 1 && b.enemies().count() == 1
    });
    let (id, _) = b.operators().next().unwrap();
    (b, id)
}

#[test]
fn a_shooter_that_lies_dead_is_still_an_object() {
    // The bonus goes with him. Without a source in the hit it is nobody's.
    for (base, bonus, sourced) in [
        (None, 0, true),
        (Some(false), 5, false),
        (Some(true), 5, true),
    ] {
        let (mut b, id) = shooting(base);
        let (uid, atk) = (b.instance_uid(id), b.unit(id).atk());
        let more = buff("more", &[(Attribute::Atk, Op::Addition, 5.)]);
        b.add_buff(id, None, more).unwrap();
        advance_until(&mut b, |b| {
            events(b).any(|e| matches!(e, Event::Launch { .. }))
        });
        b.unit_mut(id).hp = Fp::from(0);
        b.finish_me(id, Reason::HpZero);
        run_for(&mut b, 20);
        assert_eq!((b.instance_uid(id), b.alive_or_reborn(id)), (uid, false));
        let hits = events(&b).filter_map(|e| match *e {
            Event::Modify {
                target_type: 0,
                source,
                amount,
                ..
            } => Some((source, amount)),
            _ => None,
        });
        let expected = (atk + Fp::from(bonus)).raw_value();
        let source = if sourced { uid } else { 0 };
        assert_eq!(hits.collect::<Vec<_>>(), [(source, expected)]);
    }
}

/// OnCalculateDamage and OnCalculateCachedProjectileDamage both finish the buffs of the shooter that
/// have ended (2764230, 27640A4), also if the hit then has no source.
#[test]
fn a_hit_finishes_the_ended_buffs_of_its_shooter_first() {
    for base in [None, Some(false), Some(true)] {
        let (mut b, id) = shooting(base);
        let (enemy, _) = b.enemies().next().unwrap();
        b.unit_mut(id).hp = Fp::from(10);
        // Its end makes a point due, which the finish pays.
        let slow = buff("slow", &[(Attribute::HpRecovery, Op::Addition, -1.)]);
        let slow = b.add_buff(id, None, slow).unwrap().unwrap();
        run_for(&mut b, 23);
        assert!(b.remove_buff(slow));
        assert_eq!(b.unit(id).hp, Fp::from(10));
        let count = b.trace().unwrap().len();
        let mut hit = b.test_damage(
            Some(id),
            enemy,
            DamageType::Physical,
            base,
            Fp::from(100),
            Fp::from(1),
        );
        b.apply_modifier(enemy, &mut hit, false);
        assert_eq!(b.unit(id).hp, Fp::from(11));
        let rows = b.trace().unwrap()[count..].iter().map(|r| &r.event);
        let own = b.instance_uid(id);
        let rows = rows.map(|e| matches!(e, Event::Hp { uid, .. } if *uid == own));
        assert_eq!(rows.collect::<Vec<_>>(), [true, false, false]);
    }
}

/// `log 9` has recorded those of the modes and of the skill. A trait has none (2B6D824).
#[test]
fn an_ability_has_the_signal_of_its_mode_skill_or_talent() {
    let mut input = input(&[("char_222_bpipe", 1, (3, 5), 0)]);
    let member = &mut input.squad[0];
    (member.phase, member.skill, member.skill_level) = (2, 1, 1);
    let (data, prefabs) = &*DATA;
    let mut b = start(Run::load(data, "main_00-01", prefabs, &input).unwrap());
    advance_until(&mut b, |b| b.operators().next().is_some());
    let unit = b.unit(b.operators().next().unwrap().0);
    let signals: Vec<_> = unit
        .parts
        .iter()
        .map(|a| b.ability(a).signal.as_deref())
        .collect();
    let expected = [
        "char_222_bpipe.attack",
        "char_222_bpipe.attack.1",
        "skchr_bpipe_2",
        "char_222_bpipe.T.1",
        "char_222_bpipe.T.2",
    ];
    assert_eq!(signals.split_last(), Some((&None, &expected.map(Some)[..])));
}

/// Enemy.Init assigns the abilities (2B865EC) before it resets the attributes (2B86694). A parallel group takes
/// its period then (3063984): zero in a new object, and in one of the pool what its last unit has left.
#[test]
fn the_group_of_an_enemy_takes_the_attributes_of_the_last_unit() {
    let mut b = start(load("act37side_ex08", &[]));
    let periods = |b: &BattleController, id| {
        let parts = b.unit(id).parts.iter();
        let mut groups = parts.filter(|a| b.ability(a).name == "AbilityParallelGroup");
        let group = groups.next().unwrap();
        (b.cooldown(group), b.unit(id).attack_time())
    };
    let find = |b: &BattleController| find(b, "enemy_10027_vtsk");
    advance_until(&mut b, |b| find(b).is_some());
    let first = find(&b).unwrap();
    let (period, attack) = periods(&b, first);
    assert!(period == Fp::from(0) && attack > Fp::from(0));
    let mut spare = 0;
    while let Some(id) = find(&b) {
        b.recycle_unit(id);
        spare += 1;
    }
    assert!(spare > 0);
    advance_until(&mut b, |b| find(b).is_some());
    let (period, attack) = periods(&b, find(&b).unwrap());
    assert_eq!(period, attack);

    // The abilities of a mode get their data after that reset (2BCA488).
    let mut run = load("act37side_ex08", &[]);
    for own in &mut run.enemies {
        let combat = &mut own.combat;
        let group = combat
            .abilities
            .iter()
            .position(|a| a.name == "AbilityParallelGroup");
        let Some(group) = group.map(ComponentKey) else {
            continue;
        };
        combat.assigned.retain(|(key, _)| *key != group);
        combat.enemy_skills.retain(|own| own.ability != group);
        combat.modes[0].combat = Some(group);
    }
    let mut b = start(run);
    advance_until(&mut b, |b| find(b).is_some());
    let (period, attack) = periods(&b, find(&b).unwrap());
    assert!(period == attack && attack > Fp::from(0));
}
