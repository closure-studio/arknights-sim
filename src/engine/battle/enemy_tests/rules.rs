//! On which tile an enemy is, what stops it, who blocks it, how it is born and how it leaves.
use super::super::ability::Channel;
use super::*;
use crate::engine::event_pool::{AnimBundle, Arg};
use crate::engine::scheduler::{
    MAIN,
    summon::{Npc, RouteSpawn},
};
use crate::engine::{Buff, Listener};
use crate::entity::{EnemySkillBehaviour, FinishReason, Frame, Solid};
use crate::parts::ability::trace::TraceTarget;
use crate::parts::controller::{MoveController, MoveControllerClass};
use crate::parts::tile::TileClass;
use crate::parts::unit::enemy::EnemyClass;
use crate::parts::unit::ristar::Hits;
use crate::stage::route::RouteRef;

/// Gives the tile `to` the class.
fn pave(b: &mut BattleController, to: GridPosition, class: Arc<dyn TileClass>) {
    b.running_game().stage.map.tile_mut(to).class = class;
}
fn uids(b: &BattleController, ids: &[InstanceId]) -> Vec<u32> {
    ids.iter().map(|&id| b.instance_uid(id)).collect()
}
fn give(b: &mut BattleController, id: InstanceId, key: &str, flags: &[Flag]) -> Option<BuffId> {
    let own = Buff {
        flags: flags.to_vec(),
        ..buff(key, &[])
    };
    b.add_buff(id, None, own).unwrap()
}

/// A rough tile that says who comes and goes, and sends whoever comes to a place.
#[derive(Debug)]
struct Rough(Log, Option<Vec2>);
impl TileClass for Rough {
    fn friction(&self) -> f32 {
        1.
    }
    fn entered(&self, b: &mut BattleController, at: GridPosition, enemy: InstanceId) {
        self.0.say(format!("+{}", at.col));
        if let Some(to) = self.1 {
            b.set_position(enemy, to);
            b.update_current_tile(enemy, false);
        }
    }
    fn left(&self, b: &mut BattleController, at: GridPosition, enemy: InstanceId) {
        assert!(!b.enemies_on(at).contains(&enemy));
        self.0.say(format!("-{}", at.col));
    }
}

/// 2B7ECF0, 2998D5C, 2998E68: it leaves each tile that it has come onto once, also from within the news of that, and
/// the friction is that of where it is in the end.
#[test]
fn an_enemy_leaves_each_tile_that_it_has_come_onto_once() {
    let log = Log::default();
    let (mut b, id) = hound();
    run_for(&mut b, 1);
    for (col, to) in [(1, None), (2, None), (3, Some((1., 3.)))] {
        pave(&mut b, at(3, col), Arc::new(Rough(log.clone(), to)));
    }
    for x in [1., 2., 2.4, 3.] {
        b.set_position(id, (x, 3.));
        b.update_current_tile(id, false);
    }
    assert_eq!(log.take(), "+1 -1 +2 -2 +3 -3 +1");
    assert_eq!(b.root_tile(id), Some(at(3, 1)));
    assert_eq!(
        (b.enemies_on(at(3, 1)), b.enemies_on(at(3, 3))),
        (&[id][..], &[][..])
    );
    assert_eq!(b.enemy(id).tile_friction, 1.);
    // Off the map it has a place and no tile.
    let mut off = b.clone();
    off.set_position(id, (-4., 3.));
    off.update_current_tile(id, false);
    assert_eq!((off.root_tile(id), off.grid(id)), (None, at(3, -4)));
    assert_eq!(log.take(), "-1");
    b.finish_me(id, Reason::HpZero);
    assert_eq!((log.take(), b.root_tile(id)), ("-1".into(), None));
}

/// 2B98500, 2B7DC7C: the friction of the tile is a part of the factor, which is never below nothing.
#[test]
fn the_friction_of_a_tile_stops_who_slides_over_it() {
    let (b, id) = hound();
    let speed = |tile: f32| {
        let mut b = b.clone();
        let enemy = b.enemy_mut(id);
        (enemy.body.mass, enemy.tile_friction) = (1., tile);
        enemy.forced.velocity = (5., 0.);
        b.slow_down(id, Fp::from(1));
        round4(b.enemy(id).forced.velocity.0)
    };
    assert_eq!([0., 1., -2.].map(speed), [0.095, 0., 5.]);
}

/// 2B8D834 before 2B8D840, 29D517C: the step from a tile with a belt to one without has the belt still.
#[test]
fn a_belt_carries_over_the_edge_of_its_tile() {
    let (mut b, id) = hound();
    run_for(&mut b, 1);
    b.set_position(id, (0.49, 3.));
    b.update_current_tile(id, false);
    let belt: Arc<dyn TileHandler> = Arc::new(Flow((0.6, 0.)));
    b.tile_handler(at(3, 0), &belt, true);
    let mut bare = b.clone();
    bare.tile_handler(at(3, 0), &belt, false);
    let ends = |mut b: BattleController| {
        [0; 2].map(|_| {
            run_for(&mut b, 1);
            b.enemy(id).map_position().0
        })
    };
    let ([first, second], [carried, further]) = (ends(bare), ends(b));
    assert!((carried - first - 0.02).abs() < 0.0001, "{first} {carried}");
    assert!(
        (further - second - 0.02).abs() < 0.0001,
        "{second} {further}"
    );
}

/// 2BB03DC and 2BB051C, 2B8E5EC and 2B8E688: whoever is over a hole falls once it is bound to the ground, and a new
/// way to move lets go of who blocks it.
#[test]
fn a_flier_that_is_bound_to_the_ground_over_a_hole_falls() {
    let (mut b, id) = hound();
    let hole = DATA
        .1
        .tile(&crate::read::Log::default(), "tile_hole")
        .unwrap()
        .unwrap()
        .as_ref()
        .unwrap();
    pave(&mut b, at(3, 2), Arc::clone(&hole.class));
    b.change_path(id, MotionMode::Fly);
    advance_until(&mut b, |b| b.root_tile(id) == Some(at(3, 2)));
    run_for(&mut b, 2);
    assert_eq!(state(&b, id), EnemyState::Move);
    give(&mut b, id, "down", &[Flag::GroundBound]);
    run_for(&mut b, 1);
    assert_eq!(b.unit(id).finish_reason, Some(Reason::Falldown));

    let (mut b, spot, id) = fight(|_, _| {});
    b.change_motion(id, Some(MotionMode::Fly));
    assert_eq!(
        (b.blocker(id), b.enemy(id).motion()),
        (None, MotionMode::Fly)
    );
    b.change_motion(id, None);
    assert_eq!(b.enemy(id).motion(), MotionMode::Walk);
    b.search_blockee_at_once(spot);
    assert_eq!(b.blocker(id), Some(spot));
}

/// 2B7BA98, 2B7BB4C: DISABLE_COMBAT stops the combat with its skills, and DISARMED_COMBAT the strike alone. 2B8E7B4:
/// one that has left the map is still in the list, but nobody to strike.
#[test]
fn two_flags_stop_the_combat_and_the_strike_alone() {
    let (b, spot, id) = fight(|run, own| teach(run, own, idle(0.), |_| {}));
    let picks = |flag: Option<Flag>| {
        [0, 1].map(|used| {
            let mut b = b.clone();
            let main = b.raw_channel(id, Channel::Combat).unwrap();
            b.ability_mut(&main).cooldown.remaining = Fp::from(0);
            let skill = &mut b.enemy_mut(id).skills[0];
            // The second time it still cools down.
            skill.timer.remaining = Fp::from(100 * used);
            give(&mut b, id, "held", flag.as_slice());
            b.pick_combat(id).map(|pick| pick.skill)
        })
    };
    assert_eq!(picks(None), [Some(Some(0)), Some(None)]);
    assert_eq!(picks(Some(Flag::DisarmedCombat)), [Some(Some(0)), None]);
    assert_eq!(picks(Some(Flag::DisableCombat)), [None, None]);

    let mut b = b;
    advance_until(&mut b, |b| b.enemies().count() > 1);
    let other = b.enemies().find(|(own, _)| *own != id).unwrap().0;
    // An enemy that blocks has its opponents in its own list.
    b.unit_mut(id).block.sides = 2;
    b.hold(
        id,
        &[other, spot].map(|own| if own == spot { id } else { own }),
    );
    assert_eq!(b.first_blockee(id), Some(other));
    b.unit_mut(other).disappeared = true;
    assert_eq!(b.first_blockee(id), Some(id));
    b.unit_mut(id).block.sides = 0;
    assert_eq!(b.first_blockee(id), None);
}

/// 274DFA0, 27B135C, 27B1368: a buff asks how the enemy moves by itself, not where it is, and a lift stops every
/// ability although it is bound to the ground.
#[test]
fn a_walker_in_the_air_can_be_forced_up() {
    let (mut b, id) = hound();
    run_for(&mut b, 1);
    assert!(give(&mut b, id, "up", &[Flag::Levitate]).is_some());
    run_for(&mut b, 1);
    assert!(b.enemy(id).motion() == MotionMode::Fly && b.enemy(id).motion == MotionMode::Walk);
    assert!(give(&mut b, id, "forced", &[Flag::ForceLevitate, Flag::Levitate]).is_some());
    assert!(give(&mut b, id, "down", &[Flag::GroundBound]).is_some());
    assert_eq!(b.enemy(id).motion(), MotionMode::Walk);
    assert!(!b.unit(id).can_use_ability());
    let (mut b, id) = hound();
    assert!(b.unit(id).can_use_ability());
    give(&mut b, id, "palsy", &[Flag::Palsying]);
    assert!(!b.unit(id).can_use_ability());
}

/// 2B96E30, 2B9737C, 27C3E00: the state tells of a lift, before its buff event, and the flag of itself alone.
#[test]
fn a_lift_is_told_as_its_state_begins_and_ends() {
    let (mut b, id) = hound();
    run_for(&mut b, 1);
    let log = Log::default();
    let events = [
        BuffEvent::EnterLevitateState,
        BuffEvent::BeforeExitLevitateState,
    ];
    watch(&mut b, id, &log, &events);
    for on in [true, false] {
        let own = log.clone();
        let hears: Listener = Arc::new(move |_, _| own.say(format!("{on}")));
        let events = &mut b.unit_mut(id).events;
        events.listen(UnitEvent::Levitate(on), false, &hears);
    }
    b.play_state_clip(id, "Attack", false).unwrap();
    let up = give(&mut b, id, "up", &[Flag::Levitate]).unwrap();
    // Neither the flag nor a second one of it says anything.
    let more = give(&mut b, id, "more", &[Flag::ForceLevitate, Flag::Levitate]).unwrap();
    assert_eq!(log.take(), "");
    assert!(plays(&b, id, "Attack"));
    run_for(&mut b, 1);
    assert_eq!(log.take(), "true EnterLevitateState");
    // 2B96DD0: the events of the clip that it breaks off do not come.
    assert!(plays(&b, id, "Idle"));
    b.end_buff(id, up.uid);
    run_for(&mut b, 1);
    assert_eq!(log.take(), "");
    b.end_buff(id, more.uid);
    run_for(&mut b, 1);
    assert_eq!(log.take(), "false BeforeExitLevitateState");
}

/// 2B9DC18: a dialog shows a clip, for whose time the enemy stands and looks where it is told to.
#[test]
fn an_enemy_stands_for_the_clip_of_its_dialog() {
    let (mut b, id) = hound();
    run_for(&mut b, 2);
    let key = "Attack";
    let (time, _) = b.clip_time(id, key).unwrap();
    let play = |b: &mut BattleController, key: &str, direction| {
        let bundle = AnimBundle {
            key: key.into(),
            loop_idle: Arc::default(),
            no_idle: true,
            speed: 2.,
            direction,
        };
        b.emit(UnitEvent::DialogAnim, id, Arg::Bundle(Arc::new(bundle)));
    };
    // Nobody hears it but in its state.
    play(&mut b, key, 3);
    b.enemy_mut(id).dialog = true;
    run_for(&mut b, 2);
    assert_eq!(state(&b, id), EnemyState::Dialog);
    assert!(!b.unit(id).left);
    play(&mut b, key, 3);
    assert!(b.unit(id).left);
    let from = place(&b, id);
    let mut left = Fp::from_float(time / 2.);
    while left > Fp::from(0) {
        run_for(&mut b, 1);
        assert_eq!(place(&b, id), from);
        left = left - FIXED_DELTA_TIME_FP;
    }
    // 2B9DA08–14: the clip is back one step before movement resumes.
    assert!(plays(&b, id, "Move"));
    run_for(&mut b, 1);
    assert_ne!(place(&b, id), from);
    // A clip that it does not have takes no time.
    play(&mut b, "Nothing", 1);
    let from = place(&b, id);
    run_for(&mut b, 1);
    assert_ne!(place(&b, id), from);
    b.enemy_mut(id).dialog = false;
    run_for(&mut b, 1);
    play(&mut b, key, 3);
    assert!(b.unit(id).dialog_left <= Fp::from(0));
}

/// 2B99970, 2B9A998, 2B99B5C, 27AA49C: after .3 seconds its object is off with all that asks for that.
#[test]
fn an_enemy_that_is_gone_switches_its_skills_off_after_its_clip() {
    let (mut b, id) = hound_as(|run, own| {
        for asks in [true, false] {
            teach(run, own, idle(0.), |skill| {
                (skill.asks_parents, skill.initial) = (asks, 1000.);
            });
        }
    });
    run_for(&mut b, 2);
    let left = |b: &BattleController| {
        let skills = &b.enemy(id).skills;
        [&skills[0], &skills[1]].map(|own| own.timer.remaining)
    };
    b.set_disappeared(id, true);
    run_for(&mut b, 8);
    assert_eq!(state(&b, id), EnemyState::Disappear);
    assert!(!b.enemy(id).hidden);
    // One that is back before that never goes off.
    let mut early = b.clone();
    early.set_disappeared(id, false);
    run_for(&mut early, 20);
    assert!(!early.enemy(id).hidden);
    run_for(&mut b, 4);
    assert!(b.enemy(id).hidden);
    let [asks, other] = left(&b);
    run_for(&mut b, 5);
    let now = left(&b);
    assert!(now[0] == asks && now[1] < other);
    b.set_disappeared(id, false);
    run_for(&mut b, 2);
    assert!(!b.enemy(id).hidden && left(&b)[0] < asks);
}

/// 2BB16F0-2BB1994 and 2BB1BD8: a blocker finds the same enemies by the tree and by the list, as they come.
#[test]
fn a_blocker_finds_the_same_with_and_without_the_tree() {
    let run = |tree: bool| {
        let mut run = load("main_00-01", &[(SPOT, 160, (2, 6), 1)]);
        let own = template(&run, SLIME);
        run.enemies[own]
            .panel
            .set(Attribute::MaxHp, Fp::from(100_000));
        run.squad[0].panel.set(Attribute::BlockCnt, Fp::from(3));
        learn(&mut run);
        let mut b = BattleController::new(0);
        b.set_remote(Remote {
            dynamic_tree: tree,
            ..Remote::default()
        });
        b.record_trace();
        b.start_game(Arc::new(run));
        advance_until(&mut b, |b| b.operators().next().is_some());
        let spot = b.operators().next().unwrap().0;
        let mut seen = Vec::new();
        while b.blocked_by(spot).len() < 3 {
            run_for(&mut b, 1);
            let held = b.blocked_by(spot);
            seen.push(uids(&b, &held));
        }
        // One just out of the circle is in no tree cell of it.
        let [x, y, _] = b.root_position(spot);
        let id = b.blocked_by(spot)[0];
        let reach = [0.70, 0.72].map(|away| {
            let mut b = b.clone();
            b.hold(spot, &[]);
            b.release_block(id);
            b.set_position(id, (x - away, y));
            b.search_blockee_at_once(spot);
            b.blocked_by(spot).contains(&id)
        });
        (seen, reach)
    };
    let (list, tree) = (run(false), run(true));
    assert!(list == tree);
    assert_eq!(list.1, [true, false]);
}

/// 2B7B5F4, 2BB117C: one that takes more room pushes out who came last, at once.
#[test]
fn an_enemy_that_grows_pushes_the_last_one_out() {
    let (mut b, spot, id) = fight(|run, _| {
        run.squad[0].panel.set(Attribute::BlockCnt, Fp::from(2));
    });
    advance_until(&mut b, |b| b.blocked_by(spot).len() == 2);
    let last = b.blocked_by(spot)[1];
    b.set_volume_addition(id, 1);
    assert_eq!((b.blocked_by(spot), b.blocker(last)), (vec![id], None));
    assert_eq!(b.enemy(id).block_volume(), 2);
    assert!(!b.has_block_room(spot, last));
    b.set_volume_addition(id, 0);
    assert!(b.has_block_room(spot, last));
}

/// 2994AA8: the board of the tile of a blocker says whether that blocks there, else whether it is highland.
#[test]
fn a_tile_can_say_that_nobody_is_blocked_on_it() {
    let (mut b, spot, id) = fight(|_, _| {});
    let tile = b.root_tile(spot).unwrap();
    b.release_block(id);
    let blocks = |highland, blockable| {
        let mut b = b.clone();
        let run = Arc::make_mut(&mut b.running_game().run);
        run.stage.map.tile_mut(tile).highland = highland;
        let own = b.tile_mut(tile);
        (own.highland, own.blockable) = (!highland, blockable);
        b.search_blockee_at_once(spot);
        b.blocker(id) == Some(spot)
    };
    let all = [
        (false, None),
        (false, Some(false)),
        (true, None),
        (true, Some(true)),
    ];
    assert_eq!(
        all.map(|(high, own)| blocks(high, own)),
        [true, false, false, true]
    );
}

/// 2BB0E38, 2BB0F28, 2B80E4C: a list of blockees has objects. One that dies while it is there and comes back out of
/// its pool as another enemy is the same entry, and a blocker that has left is nobody.
#[test]
fn a_blockee_that_comes_back_as_another_enemy_is_the_same_object() {
    let (mut b, ids) = slimes(|_, _| {});
    let spot = ids[1];
    let object = b.unit(ids[0]).object;
    b.hold(spot, &[ids[0], ids[0]]);
    b.suicide(ids[0], false, true);
    let again = |b: &BattleController| {
        let mut enemies = b.enemies();
        let own = enemies.find(|&(id, _)| id != ids[0] && b.unit(id).object == object);
        own.map(|(id, _)| id)
    };
    // While the object waits in its pool nobody is there.
    advance_until(&mut b, |b| b.any_unit(ids[0]).is_none());
    assert_eq!(b.blocked_by(spot), []);
    advance_until(&mut b, |b| again(b).is_some());
    let next = again(&b).unwrap();
    assert_eq!(b.blocked_by(spot), [next; 2]);
    // It is there twice, and leaves once.
    b.remove_blockee(spot, next);
    assert_eq!(b.blocked_by(spot), [next]);

    let (mut b, spot, id) = fight(|_, _| {});
    let pointer = b.enemy(id).blocker;
    b.enemy_mut(id).slide = None;
    b.suicide(spot, false, true);
    assert_eq!(b.blocker(id), None);
    assert_ne!(b.enemy(id).blocker, pointer);
}

/// 2B78268, 2B7835C: a way to look at the map lasts until nobody asks for it any more, and each cursor has it.
#[test]
fn a_profile_lasts_as_long_as_somebody_asks_for_it() {
    let (mut b, id) = hound();
    run_for(&mut b, 1);
    let mut profiles = |steps: &[(u8, bool)]| {
        let all = steps.iter().map(|&(profile, on)| {
            b.ask_path_profile(id, profile, on);
            assert_eq!(b.cursor(main_of(id)).profile, b.enemy(id).profile);
            b.enemy(id).profile
        });
        all.collect::<Vec<_>>()
    };
    assert_eq!(profiles(&[(0, true), (1, true), (1, true)]), [0, 1, 1]);
    assert_eq!(profiles(&[(1, false), (1, false), (1, false)]), [1, 0, 0]);
    // 296E58C and 29697C8: what a trench costs, and whether one gets through it.
    let tile = b.running_game().stage.map.tile_mut(at(3, 2));
    (tile.trench, tile.cost) = (true, 1000);
    let far = |profile| {
        b.stage()
            .path_distance(MotionMode::Walk, at(3, 8), at(3, 0), profile)
    };
    assert_eq!([0, 1].map(far), [Some(1007), Some(8)]);
    let through = |to, avoid| b.stage().reachable(MotionMode::Walk, at(3, 0), to, avoid);
    assert!(through(at(3, 8), false) && !through(at(3, 8), true));
    // The trench itself can be reached.
    assert!(through(at(3, 2), true));
    assert!(
        !b.stage()
            .reachable(MotionMode::Walk, at(3, 0), at(0, 0), false)
    );
}

/// 2B9B168, 2B82EFC: the end of a blink forgets only that it runs. A blink to a tile takes the time of the last one.
#[test]
fn a_blink_to_a_tile_takes_the_time_of_the_last_blink() {
    let (mut b, id) = hound();
    run_for(&mut b, 2);
    let time = BlinkTime {
        hidden: 0.5,
        whole_clips: true,
    };
    assert!(b.blink(id, 1., Some(time), false));
    advance_until(&mut b, |b| state(b, id) == EnemyState::Move);
    let blink = b.enemy(id).blink;
    assert_eq!((blink.time.hidden, blink.distance), (0.5, 1.));
    assert!(blink.running == crate::engine::CoroutineId::NULL);
    assert!(b.blink_to_tile(id, at(3, 4), false));
    let mut ticks = 0;
    while state(&b, id) == EnemyState::Blink {
        run_for(&mut b, 1);
        ticks += 1;
    }
    assert_eq!(ticks, 15);
}

/// 2B8141C, 2B818B0, 2B81C74: whoever pulls twice is one source, but each time with its force.
#[test]
fn a_source_that_begins_twice_pulls_once_and_ends_once() {
    let (mut b, id) = hound();
    run_for(&mut b, 1);
    let source = ObjectPtr::new(&b, id);
    for _ in 0..2 {
        assert!(b.begin_pull(id, source, RIGHT, 10.));
    }
    assert_eq!(b.enemy(id).forced.force, (-20., 0.));
    b.enemy_mut(id).forced.velocity = (1., 0.);
    assert!(b.stop_pull_early(id, source));
    assert_eq!(b.enemy(id).forced.velocity, (0., 0.));
    b.enemy_mut(id).forced.until = Fp::from(0);
    b.end_pull(id, source);
    assert_eq!(state(&b, id), EnemyState::Move);
}

/// 2B87588-2B875F8: the way of an enemy begins where it is born, not where it has waited.
#[test]
fn the_way_of_an_enemy_begins_with_its_birth() {
    let (mut b, id) = hound_as(|run, own| {
        turn_into(run, own, "enemy_1521_dslily");
        let data = Arc::make_mut(&mut run.stage.enemies.0[own].data);
        let board = &mut data.parameters.talent.blackboard;
        board.put("delay_to_appear", BlackboardValue::Number(0.3));
    });
    let sp = b.unit(id).sp.clone();
    b.set_position(id, (2., 3.));
    advance_until(&mut b, |b| b.enemy(id).state().is_some());
    assert_eq!(b.enemy(id).travel.distance, 0.);
    run_for(&mut b, 8);
    let distance = b.enemy(id).travel.distance;
    assert!(distance < 0.5, "{distance}");
    assert!(b.unit(id).sp.value() >= sp.value());
}

/// What a skill hears.
#[derive(Debug)]
struct Hears(Log);
impl EnemySkillBehaviour for Hears {
    fn attached(&self, _: &mut BattleController, _: InstanceId, i: usize) {
        self.0.say(format!("on{i}"));
    }
    fn detached(&self, _: &mut BattleController, _: InstanceId, i: usize) {
        self.0.say(format!("off{i}"));
    }
    fn tick(&self, _: &mut BattleController, _: InstanceId, _: usize, _: Fp) {
        self.0.say("tick".into());
    }
    fn cast_start(&self, _: &mut BattleController, _: InstanceId, i: usize) {
        self.0.say(format!("cast{i}"));
    }
    fn cast_finish(&self, _: &mut BattleController, _: InstanceId, i: usize, _: FinishReason) {
        self.0.say(format!("end{i}"));
    }
}

/// 27ADC38, 27ADEE8, 27ABE3C, 27ABCE0 and 2B8D1C4: what is beside a skill hears of all that becomes of it, also while
/// it is cast, and that it is off once its enemy has left. That it is on at first is no news (27AB8D4).
#[test]
fn what_is_beside_a_skill_hears_of_its_whole_life() {
    let log = Log::default();
    let (mut b, _, id) = fight(|run, own| {
        teach(run, own, idle(0.), |skill| {
            skill.behaviours = vec![Arc::new(Hears(log.clone()))];
            (skill.limit, skill.mode) = (Some(1), Some(0));
        });
    });
    while b.enemy(id).skills[0].used == 0 {
        run_for(&mut b, 1);
    }
    let heard = log.take();
    let words: Vec<_> = heard.split(' ').filter(|own| *own != "tick").collect();
    assert_eq!(words, ["cast0"]);
    run_for(&mut b, 3);
    assert_eq!(log.take(), "tick tick tick");
    let mut again = b.clone();
    again.detach_enemy_skills(id);
    again.switch_enemy_skills(id, None);
    again.switch_enemy_skills(id, None);
    assert_eq!(log.take(), "off0 on0");
    b.suicide(id, false, true);
    assert_eq!(log.take(), "end0 off0");
    assert!(!b.enemy(id).skills[0].on);
    run_for(&mut b, 1);
    assert_eq!(log.take(), "");
}

/// 2B8C2E4 and 2B9EC1C: the first of a name, and the first of those that are on.
#[test]
fn a_skill_is_found_by_its_name_among_those_that_are_on() {
    let (mut b, _, id) = fight(|run, own| {
        for key in ["other", "own", "own"] {
            teach(run, own, idle(0.), |skill| skill.key = key.into());
        }
    });
    let found = |b: &BattleController| [false, true].map(|on| b.find_enemy_skill(id, "own", on));
    assert_eq!(found(&b), [Some(1), Some(1)]);
    b.enemy_mut(id).skills[1].on = false;
    assert_eq!(found(&b), [Some(1), Some(2)]);
    assert_eq!(b.find_enemy_skill(id, "none", false), None);
}

/// A controller that goes a quarter of a tile, whatever leads it.
#[derive(Debug)]
struct Strides(MoveController);
impl MoveControllerClass for Strides {
    fn base(&self) -> &MoveController {
        &self.0
    }
    fn delta(&self, _: &mut BattleController, _: InstanceId, way: Vec2, _: f32) -> Vec2 {
        (way.0 * 0.25, way.1 * 0.25)
    }
}
/// The same, but for what turns it.
#[derive(Debug)]
struct Straight(MoveController);
impl MoveControllerClass for Straight {
    fn base(&self) -> &MoveController {
        &self.0
    }
    fn steer(&self, _: &mut BattleController, _: InstanceId, _: Vec2, to: Vec2) -> Vec2 {
        (to.0 * 7., to.1 * 7.)
    }
}

/// 29D3C70, 29D4180.
#[test]
fn a_controller_replaces_the_step_and_what_turns_it() {
    let with = |of: fn(MoveController) -> Arc<dyn MoveControllerClass>| {
        let (mut b, id) = hound_as(|run, own| {
            let prefab = Arc::make_mut(&mut run.stage.enemies.0[own].prefab);
            prefab.controller = of(*prefab.controller.base());
        });
        run_for(&mut b, 1);
        b.unit_mut(id).overwrite(Attribute::MoveSpeed, Fp::from(1));
        let from = b.enemy(id).map_position().0;
        run_for(&mut b, 1);
        round4(b.enemy(id).map_position().0 - from)
    };
    assert_eq!(with(|own| Arc::new(Strides(own))), 0.25);
    let plain = with(|own| Arc::new(own));
    let straight = with(|own| Arc::new(Straight(own)));
    assert!(plain > 0. && straight > plain, "{plain} {straight}");
}

/// Says when its steps are asked for, and is on the side of the operators.
#[derive(Debug)]
struct Early(Log);
impl UnitClass for Early {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }
    fn side_type(&self, _: &BattleController, _: InstanceId) -> BattleSide {
        BattleSide::Ally
    }
    fn init_enemy(&self, b: &mut BattleController, id: InstanceId, route: RouteRef) {
        self.0.say("init".into());
        EnemyClass.init_enemy(b, id, route);
        assert!(!b.unit(id).located);
    }
    fn init_unit(&self, b: &mut BattleController, id: InstanceId, dummy: bool) {
        self.0.say("unit".into());
        EnemyClass.init_unit(b, id, dummy);
    }
    fn bear_enemy(&self, b: &mut BattleController, id: InstanceId) {
        self.0.say("born".into());
        EnemyClass.bear_enemy(b, id);
    }
    fn bear_unit(&self, b: &mut BattleController, id: InstanceId) {
        assert_eq!(b.unit(id).side, BattleSide::Ally);
        self.0.say("bear".into());
        EnemyClass.bear_unit(b, id);
    }
}

/// 2B7E9B4 with the slots 222, 232 and 237, the same for one that the level spawns, one that somebody summons and one
/// that is in no list of the level.
#[test]
fn a_class_replaces_how_its_enemy_is_made_and_born() {
    let log = Log::default();
    let (mut b, id) = hound_as(|run, own| run.enemies[own].class = Arc::new(Early(log.clone())));
    assert_eq!(log.take(), "init unit born bear");
    assert_eq!(b.unit(id).side, BattleSide::Ally);
    let route = b.cursor(main_of(id)).route.clone();
    let summoned = b.spawn_with_route(MAIN, HOUND, route, &RouteSpawn::default());
    assert_eq!(log.take(), "init unit born bear");
    let item = b.scheduler(MAIN).enemy(HOUND).unwrap().clone();
    let guest = Npc {
        alias: Some("guest"),
        start: at(3, 0),
        end: at(3, 8),
        mode: MotionMode::Walk,
        harmless: false,
        always_killed: false,
        random_offset: false,
    };
    let found = |_: &str, _| Some((item.entry, (*item.spec).clone()));
    let guest = b.spawn_npc(MAIN, HOUND, guest, found);
    assert_eq!(log.take(), "init unit born bear");
    for id in [summoned.unwrap(), guest.unwrap()] {
        assert_eq!(b.unit(id).side, BattleSide::Ally);
        assert!(b.root_tile(id).is_some());
    }
}

/// 2AFF4F4, 2B004DC, 2B0069C.
#[test]
fn an_enemy_finds_its_host_and_a_host_first_those_on_its_side() {
    let mut run = load("main_00-01", &[]);
    let own = template(&run, SLIME);
    run.enemies[own]
        .panel
        .set(Attribute::MoveSpeed, Fp::from_float(0.01));
    let mut b = start(run);
    advance_until(&mut b, |b| b.enemies().count() == 4);
    let ids: Vec<_> = b.enemies().map(|(id, _)| id).collect();
    let host = b.instance_uid(ids[0]);
    for &id in &ids[1..] {
        b.enemy_mut(id).host_uid = host;
    }
    b.switch_side(ids[1], BattleSide::Ally);
    b.suicide(ids[3], false, true);
    assert_eq!(b.enemies_of(ids[0]), [ids[2], ids[1]]);
    assert_eq!(b.hosts_of(ids[1]), [ids[0]]);
    assert_eq!((b.hosts_of(ids[0]), b.enemies_of(ids[2])), (vec![], vec![]));
    // A host among the operators is not looked for.
    b.switch_side(ids[0], BattleSide::Ally);
    assert_eq!(b.hosts_of(ids[1]), []);
}

/// 3259E88: the aura writes the counter, but only an enemy hit resets the executing board.
#[test]
fn ristar_records_the_aura_the_attacker_or_the_flight() {
    use super::super::node_tests::shipped_act;
    use super::super::projectile_tests::arrow;
    use crate::engine::projectile::{Launch, Origin};
    use crate::entity::Aim;

    let mut run = load("main_01-01", &[(SPOT, 1, (3, 5), 1)]);
    let own = template(&run, HOUND);
    turn_into(&mut run, own, "enemy_1334_ristar");
    let mut b = start(run);
    advance_until(&mut b, |b| b.enemies().count() >= 2);
    run_for(&mut b, 2);
    let spot = b.operators().next().unwrap().0;
    let (id, other) = {
        let mut enemies = b.enemies().map(|(id, _)| id);
        (enemies.next().unwrap(), enemies.next().unwrap())
    };
    b.set_position(id, (4., 3.));
    b.set_position(other, (4., 4.));
    let aura = shipped_act("enemy_cbsisy_move_ristar", "RistarRecordDirection");
    let mut s = Snapshot {
        source: Some(spot),
        target: Some(id),
        ..b.snapshot()
    };
    assert!(!run_as(&mut b, &[aura.clone()], BUFF, &mut s));
    let key = "enemy_ristar_hit_counter";
    let hit = shipped_act(key, "RistarRecordDirection").with("hit_count", 3.);
    let event = BuffEvent::BuffTrigger;
    let counter = with(buff(key, &[]), &[(event, vec![hit])]);
    let f = b.bring(id, None, counter).unwrap();
    let check = |b: &BattleController| {
        let board = b.board(b.unit(id).buffs.board(f.uid));
        (board.int("ally_source_direction"), board.int("hit_count"))
    };
    assert!(run_as(&mut b, &[aura], BUFF, &mut s));
    assert_eq!(check(&b), (Some(3), Some(3)));
    let record = |b: &mut BattleController, source, shot: Option<InstanceId>| {
        let from = ObjectPtr::new(b, source);
        let projectile = shot.map(|p| ObjectPtr::new(b, p));
        b.within(
            |top| {
                top.modifier.source = Some(from);
                top.projectile = projectile;
            },
            |b| b.run_buff(event, f),
        );
        check(b)
    };
    b.unit_mut(spot).direction = 1;
    assert_eq!(record(&mut b, spot, None), (Some(1), Some(3)));
    b.unit_mut(id).own.get_mut::<Hits>().count = 3;
    assert_eq!(record(&mut b, other, None), (Some(2), Some(0)));
    assert_eq!(b.unit(id).own.get::<Hits>().count, 0);
    let shot = b
        .launch(Launch {
            data: &arrow("test", 1., 5.),
            from: Origin::Unit(other, b.channel(spot, Channel::Attack).unwrap()),
            start: Aim::Fixed([5., 2., 0.]),
            target: Aim::Fixed([5., 5., 0.]),
        })
        .unwrap();
    b.shot_mut(shot).position = [5., 3., 0.];
    assert_eq!(record(&mut b, other, Some(shot)), (Some(0), Some(0)));
}

/// 2BA4828, 2BA4730, 2BA4714: damage only reads the count of the hits, and only in the modes for that. The first
/// reading finds the buff that a later push fills.
#[test]
fn damage_reads_the_count_of_a_ristar_in_its_modes() {
    let (mut b, id) = hound_as(|run, own| turn_into(run, own, "enemy_1334_ristar"));
    run_for(&mut b, 2);
    let mut counter = with(buff("enemy_ristar_hit_counter", &[]), &[]);
    let board = Arc::make_mut(&mut counter.board);
    for (key, value) in [("hit_count", 3.), ("max_hit_count", 20.)] {
        board.put(key, BlackboardValue::Number(value));
    }
    let uid = b.put(id, None, counter);
    let count = |b: &BattleController| b.unit(id).own.get::<Hits>().count;
    let hits = |b: &BattleController| {
        let board = b.unit(id).buffs.board(uid).cloned();
        b.board(board.as_ref()).int("hit_count")
    };
    let hurt = |b: &mut BattleController| {
        struck(b, None, id, Fp::from(1), DamageType::Pure);
        (count(b), hits(b))
    };
    let mode = b.unit(id).mode;
    let class = Arc::clone(&b.unit(id).class);
    let mut other = b.clone();
    other.unit_mut(id).mode = 1;
    assert_eq!(hurt(&mut other), (0, Some(3)));
    assert_eq!(mode, 0);
    assert_eq!(hurt(&mut b), (3, Some(3)));
    b.knock_back(id, RIGHT, 1., true);
    assert_eq!((count(&b), hits(&b)), (3, Some(20)));
    assert_eq!(hurt(&mut b), (20, Some(20)));
    class.mode_changed(&mut b, id, Some(0));
    assert_eq!(count(&b), 0);
}

/// 2BCA530, 2BD3A90, 2BA4638, 2BA4428: RangeIdHitRangeProvider is registered on every unit and reads `hitRangeId`
/// on each check, so switching a ristar between limited (`[0, 3]`) and unlimited modes changes who can hit it.
#[test]
fn ristar_hit_range_follows_its_mode() {
    use super::super::search_tests::Finder;
    use serde_json::json;

    let finder = Finder::circle(100., json!({ "_maxNum": 9 }));
    let hits = |b: &BattleController, op, id| finder.found(b, op).contains(&id);

    let mut run = load(
        "act25side_08",
        &[(SPOT, 1, (3, 3), 1), ("char_503_rang", 1, (4, 4), 1)],
    );
    run.initial = run.cap;
    let mut b = start(run);
    advance_until(&mut b, |b| {
        find(b, "enemy_1334_ristar").is_some()
            && b.bottom(at(3, 3)).is_some()
            && b.bottom(at(4, 4)).is_some()
    });
    let id = find(&b, "enemy_1334_ristar").unwrap();
    let inside = b.bottom(at(3, 3)).unwrap();
    let outside = b.bottom(at(4, 4)).unwrap();
    b.set_position(id, (3., 3.));

    // Default mode 0 is in _modeIndexToUseHitRange ([0, 3]) with _hitRangeId "x-5".
    assert_eq!(b.unit(id).mode, 0);
    assert!(hits(&b, inside, id));
    assert!(!hits(&b, outside, id));

    // Mode 1 is outside _modeIndexToUseHitRange: both operators can hit it.
    assert!(b.switch_ability_mode(id, 1, true, false, false));
    assert!(hits(&b, inside, id));
    assert!(hits(&b, outside, id));

    // Switching back to a limited mode restores the range check.
    assert!(b.switch_ability_mode(id, 3, true, false, false));
    assert!(hits(&b, inside, id));
    assert!(!hits(&b, outside, id));

    // Counterexample: a unit without a hitRangeId is still hit from everywhere.
    let mut run = load(
        "main_01-01",
        &[(SPOT, 1, (3, 5), 1), ("char_503_rang", 1, (4, 5), 1)],
    );
    run.initial = run.cap;
    let mut plain = start(run);
    advance_until(&mut plain, |b| {
        find(b, HOUND).is_some() && b.bottom(at(3, 5)).is_some() && b.bottom(at(4, 5)).is_some()
    });
    let hound_id = find(&plain, HOUND).unwrap();
    let inside = plain.bottom(at(3, 5)).unwrap();
    let outside = plain.bottom(at(4, 5)).unwrap();
    plain.set_position(hound_id, (4., 3.));
    assert!(hits(&plain, inside, hound_id));
    assert!(hits(&plain, outside, hound_id));
}

/// 2BA34B4, 2BA3C18 with the root of enemy_1526_sfsui: as it appears, a token comes onto each tile beneath it but
/// those that have one already, and its SP begin anew.
#[test]
fn a_giant_boss_blocks_the_tiles_beneath_it() {
    const BOSS: &str = "enemy_1526_sfsui";
    let place = (5., 3.);
    let begin = |delay: f32| {
        let mut run = load("main_01-01", &[(SPOT, 1, (3, 5), 1)]);
        let own = template(&run, HOUND);
        turn_into(&mut run, own, BOSS);
        let token = run.enemies[own].class.token().unwrap().clone();
        assert_eq!(
            (&*token.character, token.level, token.skill),
            ("trap_055_tileblock", 0, -1)
        );
        // Isolate placement from the token's combat graph (2BA3C18).
        let mut data = run.squad[0].clone();
        data.member = token;
        run.squad.push(data);
        run.initial = run.cap;
        let entry = &mut run.stage.enemies.0[own];
        let board = &mut Arc::make_mut(&mut entry.data).parameters.talent.blackboard;
        board.put("delay_to_appear", BlackboardValue::Number(delay));
        run.enemies[own].sp = Some(crate::entity::Recovery {
            cost: 30,
            initial: 4,
            charges: 1,
            kinds: 0,
            increments: [Fp::from(0); 4],
            recovers_during_effect: false,
        });
        let mut b = start(run);
        advance_until(&mut b, |b| {
            find(b, HOUND).is_some() && b.operators().next().is_some()
        });
        let id = find(&b, HOUND).unwrap();
        (b, id)
    };
    let (mut b, id) = begin(1.);
    b.set_position(id, place);
    let tiles = b.located_tiles(id);
    assert!(tiles.contains(&at(3, 5)) && tiles.len() > 1, "{tiles:?}");
    let spot = b.operators().next().unwrap().0;
    advance_until(&mut b, |b| b.enemy(id).state().is_some());
    assert!(!b.alive(spot));
    let blocks: Vec<_> = {
        let ids = b.operators().map(|(id, _)| id);
        ids.filter(|&id| b.character(id).data == 1).collect()
    };
    let there: Vec<_> = blocks.iter().map(|&own| b.grid(own)).collect();
    let free = tiles.iter().filter(|&&tile| there.contains(&tile)).count();
    assert!(free > 0 && there.len() == free, "{there:?}");
    assert!(
        blocks
            .iter()
            .all(|&own| b.unit(own).side == b.unit(id).side)
    );
    assert_eq!(b.unit(id).sp.value(), Fp::from(4));
}

/// 2B8B920-BA20: the object keeps its components, each with its own identity, whatever its data name now.
#[test]
fn a_pooled_object_finds_its_abilities_by_their_path() {
    let mut run = load("main_00-01", &[]);
    let own = template(&run, SLIME);
    let bare = run.enemies[own].combat.clone();
    let mut with = |paths: &[i64]| {
        run.enemies[own].combat = bare.clone();
        for &path in paths {
            let ability = AbilitySpec {
                path,
                ..idle(path as f32)
            };
            teach(&mut run, own, ability, |skill| {
                skill.key = path.to_string().into()
            });
        }
        Arc::new(run.enemies[own].combat.clone())
    };
    // act50side_sub-1-1 sends 10130_pycpok_2_b, which has no skill, before 10130_pycpok_2.
    let kinds = [&[][..], &[-1, -2], &[-2, -1], &[-2], &[], &[-3, -1, -2]]
        .map(|paths| (paths, with(paths)));
    let mut b = start(run);
    advance_until(&mut b, |b| b.enemies().next().is_some());
    let id = b.enemies().next().unwrap().0;
    let mut known = std::collections::BTreeMap::new();
    for (paths, combat) in kinds {
        b.unit_mut(id).combat = combat;
        b.init_abilities(id, false);
        let skills = b.enemy(id).skills.clone();
        let found: Vec<_> = skills
            .iter()
            .map(|own| b.ability(&own.ability).path)
            .collect();
        assert_eq!(found, paths);
        for (own, path) in skills.iter().zip(paths) {
            assert_eq!(*own.spec.key, path.to_string());
            let first = known.entry(*path).or_insert_with(|| own.ability.clone());
            assert!(*first == own.ability, "{path} of {paths:?}");
        }
    }
    assert_eq!(known.len(), 3);
}

/// 2BA6F1C with 2B78F20, 2B89FE8 and 2B97988: only a pushed enemy has a collider, so whom it has walked through is
/// news in the step of the push, once for as long as it lasts. No two shipped enemies have such layers.
#[test]
fn a_contact_begins_with_the_push_and_not_before() {
    let log = Log::default();
    let told = log.clone();
    let list = acts(move |b, given| {
        let [one, other] = [given.source, given.target].map(|id| b.instance_uid(id.unwrap()));
        told.say(format!("{one}>{other}"));
    });
    let (mut b, [ball, other]) = slimes(|run, own| {
        turn_into(run, own, "enemy_4015_musucr");
        run.enemies[own].combat.actions = list;
    });
    for (id, layer, dynamic) in [(ball, 9, true), (other, 12, false)] {
        let smooth = Material {
            friction: 0.,
            bounce: 0.,
        };
        let body = &mut b.enemy_mut(id).body;
        body.dynamic = dynamic;
        body.solid = Some(Solid::circle(&Frame::BODY, (0., 0.), 0.1, smooth, layer));
    }
    let (_, y) = b.enemy(ball).map_position();
    for (id, x) in [(ball, 3.), (other, 3.1)] {
        b.set_position(id, (x, y));
        b.update_current_tile(id, false);
    }
    run_for(&mut b, 2);
    assert_eq!(log.take(), "");
    b.protect_unbalance(other);
    b.request_state(other, EnemyState::Unbalance as i32);
    b.common_knock_back(ball, RIGHT, 200., false);
    run_for(&mut b, 1);
    let [one, two] = [ball, other].map(|id| b.instance_uid(id));
    assert_eq!(log.take(), format!("{one}>{two} {two}>{one}"));
    run_for(&mut b, 1);
    assert_eq!(log.take(), "");
}

fn separate_controller(period: i32) -> Arc<dyn MoveControllerClass> {
    let fields = json!({"_steeringFactor": 8., "_maxSteeringForce": 10., "_halfBodyWidth": 0.25,
        "_separationForceFactor": 3., "_separationRadius": 0.5, "_minSeparationSumDelta": 0.1,
        "_separationTickPeriod": period});
    let read =
        crate::parts::find(crate::parts::MOVE_CONTROLLERS, "SeparateMoveController").unwrap();
    super::super::search_tests::part(&fields, read)
}

#[test]
fn separation_uses_the_full_signed_period() {
    let searches = |period| {
        let controller = separate_controller(period);
        let mut run = load("main_00-01", &[]);
        let own = template(&run, SLIME);
        Arc::make_mut(&mut run.stage.enemies.0[own].prefab).controller = controller.clone();
        let mut b = start(run);
        run_for(&mut b, 1);
        let route = b.stage().routes.level[2].clone();
        let id = b
            .spawn_enemy(MAIN, SLIME, route, false, Default::default())
            .unwrap();
        b.enemy_mut(id).steering.velocity = RIGHT;
        (1..=257)
            .filter(|_| {
                // With no neighbours, only a new search clears a cached force.
                b.enemy_mut(id).steering.separation = RIGHT;
                controller.force(&mut b, id, 1.).0 == 0.
            })
            .take(3)
            .collect::<Vec<_>>()
    };
    assert_eq!(searches(256), [1, 257]);
    assert_eq!(searches(0), [1, 2, 3]);
    assert_eq!(searches(i32::MIN), [1]);
}

/// 2A4D02C, 2A4D1C0: two that walk side by side push each other away, by the share of the distance on each axis.
#[test]
fn an_enemy_keeps_away_from_who_walks_beside_it() {
    let controller = separate_controller(2);
    for dynamic_tree in [false, true] {
        let mut run = load("main_00-01", &[]);
        let own = template(&run, SLIME);
        Arc::make_mut(&mut run.stage.enemies.0[own].prefab).controller = Arc::clone(&controller);
        learn(&mut run);
        let mut b = BattleController::new(0);
        b.set_remote(Remote {
            dynamic_tree,
            ..Remote::default()
        });
        b.start_game(Arc::new(run));
        advance_until(&mut b, |b| b.enemies().count() == 2);
        let ids: Vec<_> = b.enemies().map(|(id, _)| id).collect();
        let ids = [ids[0], ids[1]];
        // One that is not born yet moves nowhere.
        run_for(&mut b, 3);
        let (_, y) = b.enemy(ids[0]).map_position();
        let set = |b: &mut BattleController, away: f32| {
            for (id, x) in ids.into_iter().zip([3. + away, 3.]) {
                b.set_position(id, (x, y));
                b.update_current_tile(id, false);
                b.enemy_mut(id).steering.velocity = (0.5, 0.);
            }
        };
        let force = |b: &mut BattleController| {
            let own = Arc::clone(&controller);
            ids.map(|id| own.force(b, id, 1.))
        };
        // Each asks in every second step only: what it was holds until then.
        set(&mut b, 0.2);
        let near = [force(&mut b), force(&mut b)];
        assert_eq!(near[1], [(1.5, -0.), (-1.5, -0.)], "{dynamic_tree}");
        set(&mut b, 0.6);
        let far = [force(&mut b), force(&mut b)];
        assert_eq!(far[1].map(|own| own.0.abs()), [0.; 2]);
        for i in [0, 1] {
            let asks_first = near[0][i] == near[1][i];
            assert_eq!(far[0][i].0 == 0., asks_first, "{near:?} {far:?}");
        }
    }
}

fn tracing_run(targets: bool) -> Run {
    let mut run = load("main_01-01", &[(SPOT, 160, (5, 4), 1)]);
    let own = template(&run, HOUND);
    run.squad[0].panel.set(Attribute::MaxHp, Fp::from(100_000));
    run.enemies[own]
        .panel
        .set(Attribute::MoveSpeed, Fp::from_float(0.01));
    let combat = &mut run.enemies[own].combat;
    let searches = Arc::make_mut(&mut combat.searches);
    let (selector, _) = Finder::circle(20., json!({})).add(searches);
    let key = ComponentKey(combat.abilities.len());
    combat.abilities.push(AbilitySpec {
        path: -1,
        selector: Some(selector),
        ..spec(TraceTarget {
            period: Fp::from_float(0.1),
            targets,
            tiles: false,
            random: (0., 0.),
            forced: false,
            prior: None,
            places: None,
            by_host: false,
            least_target: 20.,
            least_tile: 0.,
            enemies: false,
            twice: false,
            reached: Arc::default(),
        })
    });
    combat.commons.push(key);
    run
}

// 2B8757C sees the initial face; 2B8762C runs the script after picking the tracer.
#[test]
fn a_boss_faces_before_its_notice_and_recovers_its_tracer() {
    use crate::engine::BattleEvent;
    for (level, order) in [(1, "born"), (2, "born boss")] {
        let mut run = tracing_run(true);
        run.operations.clear();
        let index = template(&run, HOUND);
        let entry = &mut run.stage.enemies.0[index];
        Arc::make_mut(&mut entry.data).level_type = level;
        Arc::make_mut(&mut entry.prefab).born_facing = true;
        let mut b = start(run);
        let log = Log::default();
        for event in [BattleEvent::UnitBorn, BattleEvent::BossEnter] {
            let trace = log.clone();
            let listener: Listener = Arc::new(move |b, (who, _)| {
                let id = who.unwrap();
                if !b.is_enemy(id) {
                    return;
                }
                if event == BattleEvent::BossEnter {
                    assert!(b.enemy(id).tracer.is_none());
                    assert_eq!(b.unit(id).face_to, RIGHT);
                    trace.say("boss".into());
                } else {
                    // 2B87610 reselects from attachments even if the cached tracer was lost.
                    assert!(b.enemy_mut(id).tracer.take().is_some());
                    b.unit_mut(id).face_to = (0., -1.);
                    trace.say("born".into());
                }
            });
            b.events.listen(event, false, &listener);
        }
        advance_until(&mut b, |b| find(b, HOUND).is_some());
        assert_eq!(log.take(), order);
        assert!(b.enemy(find(&b, HOUND).unwrap()).tracer.is_some());
        let sc = b.scheduler(MAIN);
        assert_eq!(sc.serial, 1);
        assert_eq!(sc.wave_enemies.len(), 1);
        assert_eq!(sc.final_enemies, sc.wave_enemies);
    }
}

/// 2B7DA1C, 3103BE4, 310444C: it leaves its route for the tile of whoever can block it, and goes back to it when
/// nobody is there any more.
#[test]
fn an_enemy_leaves_its_route_for_whom_it_traces() {
    let meet = |targets| {
        let mut b = start(tracing_run(targets));
        advance_until(&mut b, |b| {
            find(b, HOUND).is_some() && b.operators().next().is_some()
        });
        let (id, spot) = (find(&b, HOUND).unwrap(), b.operators().next().unwrap().0);
        // Who is still being deployed is a target of nobody.
        advance_until(&mut b, |b| b.unit(spot).located);
        run_for(&mut b, 10);
        assert_eq!(b.uses_trace_cursor(id), targets);
        b.unit_mut(id).overwrite(Attribute::MoveSpeed, Fp::from(2));
        (b, id, spot)
    };
    let (mut b, id, spot) = meet(true);
    advance_until(&mut b, |b| b.blocker(id).is_some());
    // Beside its route, which stays in row 3, and as near as a blocker reaches.
    assert_eq!(
        (b.blocker(id), b.root_tile(id)),
        (Some(spot), Some(at(4, 4)))
    );
    b.suicide(spot, false, true);
    run_for(&mut b, 10);
    assert!(!b.uses_trace_cursor(id));
    advance_until(&mut b, |b| !b.alive(id));
    assert_eq!(b.unit(id).finish_reason, Some(Reason::ReachExit));

    let (mut b, id, _) = meet(false);
    advance_until(&mut b, |b| {
        assert!(b.root_tile(id).is_none_or(|tile| tile.row == 3));
        !b.alive(id)
    });
}

#[test]
fn a_fixed_trace_offset_clears_the_mark_without_drawing() {
    let (mut b, id) = hound();
    let at = b.trace_cursor_of(id);
    b.cursor_mut(at).marked = true;
    let mut stream = b.map_random().clone();
    let offset = (-0.25, 0.125);
    b.set_reached_offset(at, offset);
    assert!(!b.cursor(at).marked);
    assert_eq!(b.cursor(at).reached_offset, offset);
    assert_eq!(b.map_random().next(), stream.next());
}

#[test]
fn ignoring_waits_does_not_begin_the_move_or_draw_its_offset() {
    let (mut b, id) = hound();
    let mut next = point(0, at(3, 2), 0.);
    (next.random_offset, next.reach_offset) = (true, (0.25, 0.25));
    let route = b.generate_route(along(vec![point(1, at(3, 0), 5.), next]));
    b.reassign_route(id, route, 0);
    let mut stream = b.map_random().clone();
    let at = main_of(id);
    b.cursor_mut(at).set_moves_only(true);
    assert_eq!(b.cursor(at).index, 1);
    b.cursor_mut(at).set_moves_only(false);
    assert_eq!(b.cursor(at).index, 1);
    assert_eq!(b.map_random().next(), stream.next());
}

#[test]
fn a_checkpoint_wait_changes_the_clip_without_leaving_move() {
    let mut b = start(load("main_01-01", &[]));
    let route = b.stage().routes.level[14].clone();
    let id = b
        .spawn_enemy(MAIN, "enemy_1030_wteeth", route, false, Default::default())
        .unwrap();
    advance_until(&mut b, |b| {
        b.enemy(id).cursor_index() == 1 && b.enemy(id).hanging
    });
    assert_eq!(state(&b, id), EnemyState::Move);
    assert!(plays(&b, id, "Idle"));
    advance_until(&mut b, |b| !b.enemy(id).hanging);
    assert_eq!(state(&b, id), EnemyState::Move);
    assert!(plays(&b, id, "Move"));
}

/// 2978940: a wait can be the first point, and without a time it is over as it begins.
#[test]
fn a_wait_can_be_the_first_point_of_a_route() {
    let (mut b, id) = hound();
    run_for(&mut b, 1);
    let waits = |time| {
        let mut b = b.clone();
        let route = b.generate_route(along(vec![
            point(1, at(3, 0), time),
            point(0, at(3, 2), 0.),
        ]));
        b.reassign_route(id, route, 0);
        let from = place(&b, id);
        let mut steps = 0;
        while b.enemy(id).cursor_index() == 0 {
            assert_eq!(place(&b, id), from);
            run_for(&mut b, 1);
            steps += 1;
        }
        steps
    };
    let kinds = [waits(0.), waits(0.5)];
    assert_eq!(kinds[1] - kinds[0], 15, "{kinds:?}");
}

/// 2B8649C, 2978698: the birth takes two numbers of the stream of the map within the range of its route, on both sides
/// of it, and so does each point that asks for it, as it begins.
#[test]
fn a_route_scatters_the_birth_and_its_points() {
    let (mut b, id) = hound();
    let mut route = along(vec![point(0, at(3, 1), 0.), point(0, at(3, 2), 0.)]);
    route.spawn_offset = (0., 1.);
    route.spawn_random_range = (-0.75, 0.5);
    for own in &mut route.checkpoints {
        (own.random_offset, own.reach_offset) = (true, (0.3, 0.2));
    }
    route.checkpoints[1].random_offset = false;
    let mut stream = b.map_random().clone();
    let (dx, dy) = stream.vector2((-0.75, 0.5));
    assert!(dx.abs() <= 0.75 && dy.abs() <= 0.5);
    let route = b.generate_route(route);
    let class = Arc::clone(&b.unit(id).class);
    class.init_enemy(&mut b, id, route);
    assert_eq!(place(&b, id), (round4(dx), round4(4. + dy)));
    let target = |b: &BattleController, i: usize| {
        let own = &b.cursor(main_of(id)).points[i];
        own.class.target(own)
    };
    advance_until(&mut b, |b| target(b, 0) != (1., 3.));
    let (dx, dy) = stream.vector2((0.3, 0.2));
    assert_eq!(target(&b, 0), (1. + dx, 3. + dy));
    advance_until(&mut b, |b| b.enemy(id).cursor_index() == 1);
    assert_eq!(target(&b, 1), (2.3, 3.2));
    assert_eq!(b.map_random().next(), stream.next());
}

/// 2B8A3A8, 297808C, 2B93BC4: what a prefab can ask for on the way and at its end.
#[test]
fn a_prefab_can_keep_its_enemy_from_leaving() {
    let run = |edit: fn(&mut EnemyPrefab)| {
        hound_as(|run, own| edit(Arc::make_mut(&mut run.stage.enemies.0[own].prefab)))
    };
    // 2B8A3A8.
    for stays in [false, true] {
        let (mut b, id) = match stays {
            true => run(|own| own.cannot_exit = true),
            false => run(|_| {}),
        };
        b.set_position(id, (7.5, 3.));
        b.update_current_tile(id, false);
        let end = b.generate_route(along(Vec::new()));
        b.reassign_route(id, end, 0);
        run_for(&mut b, 150);
        assert_eq!(b.alive(id), stays);
    }
    // 297808C: where no way leads to the point.
    for checks in [false, true] {
        let (mut b, id) = match checks {
            true => run(|own| own.always_check = true),
            false => run(|_| {}),
        };
        let route = b.generate_route(along(vec![point(0, at(3, 4), 0.)]));
        b.reassign_route(id, route, 0);
        b.set_position(id, (4., 0.));
        b.update_current_tile(id, false);
        run_for(&mut b, 1);
        assert_eq!(b.enemy(id).cursor_index(), i32::from(!checks));
    }
    // 2B919B4: it stands in the step in which it is born.
    let stands = |edit| {
        let (mut b, id) = run(edit);
        advance_until(&mut b, |b| b.enemy(id).state() == Some(EnemyState::Move));
        b.enemy(id).hanging
    };
    assert_eq!(
        [stands(|_| {}), stands(|own| own.idle_born = true)],
        [false, true]
    );
}
