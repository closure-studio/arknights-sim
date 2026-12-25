use super::{BattleController, Game, GameResult, PlayerSide, SchedulerCounts};
use crate::engine::{
    BattleEvent, Enemy, EnemyState, InstanceId, Listener, Routine, Step, UnitTweens,
    wait_for_fixed_seconds, wait_while_fixed,
};
use crate::entity::StateMachine;
use crate::sort::legacy_sort;
use crate::stage::Stage;
use crate::stage::level::{ActionKind, Fragment};
use crate::trace::Event;
use std::sync::Arc;

const PREVIEW_LEAD: f32 = -3.0;
const PREVIEW_INTERVAL: f32 = f32::from_bits(0x3e99_999a);

#[derive(Clone, Default)]
pub(super) struct Scheduler {
    wave_enemies: Vec<InstanceId>,
    final_enemies: Vec<InstanceId>,
    spawned_enemies_cnt: u32,
    spawned_waves_cnt: u32,
    finished_enemies_cnt: u32,
}

impl Game {
    pub fn counts(&self) -> SchedulerCounts {
        let s = &self.scheduler;
        SchedulerCounts {
            wave_enemies: s.wave_enemies.len(),
            final_enemies: s.final_enemies.len(),
            spawned_enemies_cnt: s.spawned_enemies_cnt,
            spawned_waves_cnt: s.spawned_waves_cnt,
            finished_enemies_cnt: s.finished_enemies_cnt,
        }
    }
}

impl BattleController {
    /// Scheduler.InitOrNot 2A2ED6C.
    pub(super) fn init_scheduler(&mut self) {
        let destroyed: Listener =
            Arc::new(|battle, (id, _)| battle.on_unit_destroyed(id.expect("it has a unit")));
        let recycled: Listener =
            Arc::new(|battle, (id, _)| battle.on_enemy_recycled(id.expect("it has a unit")));
        self.events
            .listen(BattleEvent::UnitFinish, false, &destroyed);
        self.events
            .listen(BattleEvent::EnemyRecycled, false, &recycled);
    }

    /// Scheduler._OnUnitDestroyed (0x2A36038). Every admitted enemy counts as finished.
    fn on_unit_destroyed(&mut self, id: InstanceId) {
        if !self.is_enemy(id) {
            return;
        }
        let scheduler = &mut self.running_game().scheduler;
        scheduler.wave_enemies.retain(|&enemy| enemy != id);
        scheduler.finished_enemies_cnt += 1;
    }

    /// Scheduler._OnEnemyRecycled (0x2A36DDC).
    fn on_enemy_recycled(&mut self, id: InstanceId) {
        let scheduler = &mut self.running_game().scheduler;
        scheduler.final_enemies.retain(|&enemy| enemy != id);
    }
}

/// Scheduler._DoSchedule (0x2A39AB8). Both lists start empty in the new game.
pub(super) fn do_schedule() -> Routine {
    #[derive(Clone, Copy)]
    enum State {
        Wave(usize),
        FinalPoll,
        Finish,
    }
    let mut state = State::Wave(0);
    Routine::new(move |battle| match state {
        State::Wave(i) if i < battle.running_game().stage().waves.len() => {
            state = State::Wave(i + 1);
            Step::Child(deal_wave(i))
        }
        State::Wave(_) => {
            state = State::FinalPoll;
            // That of the default mode completes on first touch, deferring its parent.
            Step::Child(battle.mode.final_schedule())
        }
        State::FinalPoll => {
            state = State::Finish;
            // No blockers are registered.
            // SB8: an already empty final list wins at the first poll, two resumes after post-delay.
            Step::Child(wait_while_fixed(|battle| {
                !battle.running_game().scheduler.final_enemies.is_empty()
                    || battle.mode.game_not_finish_condition(battle)
            }))
        }
        State::Finish => {
            battle.finish_game(GameResult::Win);
            Step::Done
        }
    })
}

/// Scheduler._DealWave (0x2A3B09C). The loader admits only zero delays and untimed polls.
fn deal_wave(wave: usize) -> Routine {
    #[derive(Clone, Copy)]
    enum State {
        Start,
        Fragment(usize),
        Release,
        Done,
    }
    let mut state = State::Start;
    Routine::new(move |battle| match state {
        State::Start => {
            battle.record(Event::Wave {
                index: wave,
                start: true,
            });
            state = State::Fragment(0);
            Step::Child(wait_for_fixed_seconds(0.0))
        }
        State::Fragment(i) if i < battle.running_game().stage().waves[wave].len() => {
            state = State::Fragment(i + 1);
            Step::Child(deal_fragment(wave, i))
        }
        State::Fragment(_) => {
            // SB7: even an empty list waits for the first wave poll, three resumes after the last dispatch.
            state = State::Release;
            Step::Child(wait_while_fixed(|battle| {
                !battle.running_game().scheduler.wave_enemies.is_empty()
            }))
        }
        State::Release => {
            battle.running_game().scheduler.wave_enemies.clear();
            battle.record(Event::Wave {
                index: wave,
                start: false,
            });
            state = State::Done;
            Step::Child(wait_for_fixed_seconds(0.0))
        }
        State::Done => {
            battle.running_game().scheduler.spawned_waves_cnt += 1;
            Step::Done
        }
    })
}

/// Scheduler._DealFragment (0x2A3BC80).
fn deal_fragment(wave: usize, fragment: usize) -> Routine {
    #[derive(Clone, Copy)]
    enum State {
        Build,
        Poll,
        Done,
    }
    let mut state = State::Build;
    Routine::new(move |battle| match state {
        State::Build => {
            let stage = battle.running_game().stage();
            let queue = action_queue(stage, &stage.waves[wave][fragment]);
            state = State::Poll;
            // The loader requires non-empty actions and SPAWN count >= 1, so Count >= 1.
            Step::Child(execute_action_queue(wave, fragment, queue))
        }
        State::Poll => {
            state = State::Done;
            // blockFragment is excluded, but even a false predicate costs a resume.
            Step::Child(wait_while_fixed(|_| false))
        }
        State::Done => Step::Done,
    })
}

#[derive(Clone, Copy)]
enum Item {
    Spawn { template: usize, route_index: usize },
    PreviewCursor,
    Story,
    DisplayEnemyInfo,
}

#[derive(Clone, Copy)]
struct Entry {
    time: f32,
    item: Item,
}

/// Scheduler._DealAction (0x2A31558). SPAWN delayToBorn is +0 for every admitted prefab.
fn action_queue(stage: &Stage, fragment: &Fragment) -> Vec<Entry> {
    let mut queue = Vec::new();
    for action in &fragment.actions {
        let base = action.pre_delay + fragment.pre_delay;
        match &action.kind {
            ActionKind::Spawn {
                count,
                interval,
                auto_preview_route,
                key,
                route_index,
            } => {
                let Some(template) = stage.enemies.keys().position(|k| k == key) else {
                    unreachable!("Stage::load requires a resolved template for each SPAWN")
                };
                for i in 0..*count {
                    queue.push(Entry {
                        time: base + interval * i as f32,
                        item: Item::Spawn {
                            template,
                            route_index: *route_index,
                        },
                    });
                }
                if *auto_preview_route {
                    for i in 0..2 {
                        queue.push(Entry {
                            time: (base + PREVIEW_LEAD) + PREVIEW_INTERVAL * i as f32,
                            item: Item::PreviewCursor,
                        });
                    }
                }
            }
            ActionKind::Story => queue.push(Entry {
                time: base,
                item: Item::Story,
            }),
            ActionKind::DisplayEnemyInfo => queue.push(Entry {
                time: base,
                item: Item::DisplayEnemyInfo,
            }),
        }
    }
    // Swaps of equal times determine spawn and Map draw order.
    legacy_sort(&mut queue, |a, b| {
        a.time
            .partial_cmp(&b.time)
            .expect("loading rejects non-finite times")
    });
    queue
}

/// ExecuteActionQueue (0x2A39768). A wait is relative to the preceding item's offset.
fn execute_action_queue(wave: usize, fragment: usize, queue: Vec<Entry>) -> Routine {
    let mut queue = queue.into_iter().enumerate();
    let mut previous = 0.0;
    let mut waiting = None;
    Routine::new(move |battle| {
        let (queue_index, entry) = match waiting.take() {
            Some(pair) => pair,
            None => {
                let Some((index, entry)) = queue.next() else {
                    return Step::Done;
                };
                if entry.time > previous {
                    waiting = Some((index, entry));
                    return Step::Child(wait_for_fixed_seconds(entry.time - previous));
                }
                (index, entry)
            }
        };
        let action_type = match entry.item {
            Item::Spawn { .. } => 0,
            Item::PreviewCursor => 1,
            Item::Story => 2,
            Item::DisplayEnemyInfo => 5,
        };
        battle.record(Event::Action {
            wave,
            fragment,
            queue_index,
            action_type,
        });
        previous = entry.time;
        Step::Child(executor(entry.item))
    })
}

fn executor(item: Item) -> Routine {
    let mut pending = Some(item);
    Routine::new(move |battle| {
        let Some(item) = pending.take() else {
            return Step::Done;
        };
        match item {
            Item::Spawn {
                template,
                route_index,
            } => spawn(battle, template, route_index),
            Item::PreviewCursor => {
                // Only its allocation is observable: the preview never blocks a fragment.
                let id = battle.allocate(PlayerSide::Default, None);
                battle.record(Event::Allocate {
                    uid: battle.instance_uid(id),
                });
                battle.recycle(id);
            }
            Item::Story | Item::DisplayEnemyInfo => {}
        }
        Step::Yield
    })
}

/// Scheduler._DoSpawn (0x2A3C8AC). Every admitted SPAWN blocks the wave and counts in the total.
fn spawn(battle: &mut BattleController, template: usize, route_index: usize) {
    battle.running_game().scheduler.spawned_enemies_cnt += 1;
    let id = battle.allocate(PlayerSide::Default, None);
    let spec = &battle.running_game().run.enemies[template];
    let (panel, side, combat) = (spec.panel, spec.side, spec.combat.clone());
    let mut unit = battle.new_unit(id, panel, side, combat);
    let BattleController { game, tweens, .. } = &mut *battle;
    let game = game
        .as_mut()
        .expect("game routines run only after start_game");
    // SB11: the scheduler runs before the pool, so this frame's recycles are not available yet.
    let pooled = game.pooled[template].pop();
    unit.hp = pooled.unwrap_or(unit.hp);
    let enemy = Enemy::spawn(
        &game.run,
        template,
        route_index,
        &mut game.map_random,
        pooled.is_some(),
        unit,
        &mut UnitTweens {
            table: tweens,
            unit: id,
        },
    );
    let ((x, y), foot) = (enemy.map_position(), enemy.foot_offset());
    let prefab_key = battle.trace().map(|_| enemy.prefab_key().to_owned());
    battle.place_enemy(id, enemy);
    battle.finish_init(id, None);
    battle.record(Event::Foot {
        uid: battle.instance_uid(id),
        offset: (foot.0.to_bits(), foot.1.to_bits()),
    });
    battle.born(id, |battle, id| {
        battle.unit_mut(id).machine = StateMachine::new(EnemyState::Born as i32);
        battle.raise_born(id, &[]);
    });
    let scheduler = &mut battle.running_game().scheduler;
    scheduler.wave_enemies.push(id);
    scheduler.final_enemies.push(id);
    if let Some(prefab_key) = prefab_key {
        let counts = battle.running_game().counts();
        battle.record(Event::Spawn {
            uid: battle.instance_uid(id),
            prefab_key,
            route_index,
            position: (x.to_bits(), y.to_bits()),
            counts,
        });
    }
}
