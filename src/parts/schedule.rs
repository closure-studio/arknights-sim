//! The scheduler looks up a class or an action number. No special mode in the queue.
use crate::engine::scheduler::{
    self, ActionRef, Done, Execute, Preprocess, Sid, WaveHandler, WavePlugin, WaveRef,
};
use crate::engine::{
    Arg, BattleController as B, BattleEvent, DefaultGameMode, GameMode, Routine, Step,
    wait_for_fixed_seconds,
};
use crate::stage::schedule::Wave;
use std::sync::Arc;

type Factory<T> = fn() -> Arc<T>;

pub(crate) fn game_mode(number: i32) -> Option<Arc<dyn GameMode>> {
    const MODES: &[(i32, Factory<dyn GameMode>)] = &[(0, || Arc::new(DefaultGameMode))];
    MODES.iter().find(|r| r.0 == number).map(|r| r.1())
}
const PREPROCESSORS: &[(&str, Preprocess)] = &[
    ("SchedulerPreprocessor", |_, _, _| {}),
    ("RandomGroupSchedulerPreprocessor", |b, waves, _| {
        random_groups(b, waves)
    }),
];
pub(crate) fn preprocessor(key: &str) -> Option<Preprocess> {
    super::registry::find(PREPROCESSORS, key)
}
const HANDLERS: &[(&str, &dyn WaveHandler)] = &[("DefaultWaveHandler", &DefaultWaves)];
pub(crate) fn handler(key: &str) -> Option<&'static dyn WaveHandler> {
    super::registry::find(HANDLERS, key)
}
pub(crate) fn default_preprocessor() -> Preprocess {
    preprocessor("SchedulerPreprocessor").unwrap()
}
pub(crate) fn default_handler() -> &'static dyn WaveHandler {
    handler("DefaultWaveHandler").unwrap()
}
pub(crate) fn default_plugins() -> Vec<Arc<dyn WavePlugin>> {
    vec![plugin("DialogController").unwrap()]
}
struct DefaultWaves;
impl WaveHandler for DefaultWaves {
    fn skipping(&self, b: &B, s: Sid) -> bool {
        b.scheduler(s).skipping
    }
    fn before(&self, b: &mut B, _: Sid, w: &WaveRef) -> Routine {
        wait_for_fixed_seconds(b.wave_data(w).pre_delay)
    }
    fn after(&self, b: &mut B, _: Sid, w: &WaveRef) -> Routine {
        wait_for_fixed_seconds(b.wave_data(w).post_delay)
    }
    fn execute(&self, _: &mut B, s: Sid) -> Routine {
        scheduler::execute_queue(s)
    }
}

/// 2A498D8. Only preprocessing uses the battle's weighted draw. A branch does not run this pass.
fn random_groups(b: &mut B, waves: &mut [Wave]) {
    for f in waves.iter_mut().flat_map(|w| &mut w.fragments) {
        let eligible = |t| matches!(t, 0 | 6 | 13);
        let mut groups = Vec::new();
        for a in &f.actions {
            if let Some(g) = a
                .random_group
                .as_ref()
                .filter(|g| eligible(a.action_type) && !g.is_empty())
            {
                if !groups.contains(g) {
                    groups.push(g.clone());
                }
            }
        }
        for group in groups {
            let rows = f
                .actions
                .iter()
                .enumerate()
                .filter(|(_, a)| eligible(a.action_type) && a.random_group.as_ref() == Some(&group))
                .collect::<Vec<_>>();
            let weights = rows
                .iter()
                .map(|(_, a)| a.weight as f32)
                .collect::<Vec<_>>();
            let winner = b
                .random_imp()
                .uniform_with_weight(&weights)
                .map(|i| rows[i].0);
            let losers = rows
                .into_iter()
                .filter(|(i, _)| Some(*i) != winner)
                .collect::<Vec<_>>();
            let mut drop = losers.iter().map(|(i, _)| *i).collect::<Vec<_>>();
            for (_, a) in losers {
                if let Some(pack) = a.random_pack.as_ref().filter(|p| !p.is_empty()) {
                    drop.extend(f.actions.iter().enumerate().filter_map(|(i, other)| {
                        (Some(i) != winner && other.random_pack.as_ref() == Some(pack)).then_some(i)
                    }));
                }
            }
            drop.sort_unstable();
            drop.dedup();
            for i in drop.into_iter().rev() {
                f.actions.remove(i);
            }
        }
        f.actions.retain(|a| {
            !eligible(a.action_type) || a.key.as_deref().is_some_and(|k| !k.is_empty())
        });
    }
}

/// The playback owner supplies the commands and clocks; only scheduling belongs here.
struct Dialog;
impl WavePlugin for Dialog {
    fn has_before(&self, b: &mut B, s: Sid) -> bool {
        b.mode.clone().has_dialog(b, s, true)
    }
    fn has_after(&self, b: &mut B, s: Sid) -> bool {
        b.mode.clone().has_dialog(b, s, false)
    }
    fn before(&self, _: &mut B, s: Sid) -> Routine {
        plugin_dialog(s, true)
    }
    fn after(&self, _: &mut B, s: Sid) -> Routine {
        plugin_dialog(s, false)
    }
}
fn plugin_dialog(s: Sid, before: bool) -> Routine {
    let mut started = false;
    Routine::new(move |b| {
        let mode = b.mode.clone();
        if b.is_replay() {
            return Step::Done;
        }
        if b.dialog_playing() {
            return Step::Yield;
        }
        if !started && mode.start_wave_dialog(b, s, before) {
            started = true;
            if b.dialog_playing() {
                return Step::Yield;
            }
        }
        Step::Done
    })
}
pub(crate) fn plugin(key: &str) -> Option<Arc<dyn WavePlugin>> {
    const PLUGINS: &[(&str, Factory<dyn WavePlugin>)] =
        &[("DialogController", || Arc::new(Dialog))];
    super::registry::find(PLUGINS, key).map(|p| p())
}

/// Scheduler._InitActionExecutors 2A2E364. EMPTY has no entry.
const EXECUTORS: &[(i32, Execute)] = &[
    (0, spawn),
    (1, preview),
    (2, story),
    (3, story),
    (4, music),
    (5, info),
    (6, activate),
    (7, opera),
    (8, trigger),
    (9, parse),
    (10, withdraw),
    (11, dialog),
    (12, show),
];
pub(crate) fn executor(kind: i32) -> Option<Execute> {
    EXECUTORS.iter().find(|r| r.0 == kind).map(|r| r.1)
}

fn once(
    effect: impl Fn(&mut B)
    + Clone
    + Send
    + Sync
    + std::panic::UnwindSafe
    + std::panic::RefUnwindSafe
    + 'static,
) -> Routine {
    let mut first = true;
    Routine::new(move |b| {
        if !std::mem::take(&mut first) {
            return Step::Done;
        }
        effect(b);
        Step::Yield
    })
}
fn complete(b: &mut B, a: &ActionRef, done: &Option<Done>) {
    if let Some(done) = done {
        done(b, a.clone());
    }
}
fn spawn(s: Sid, a: ActionRef, done: Option<Done>) -> Routine {
    once(move |b| {
        b.spawn_action(s, &a);
        complete(b, &a, &done);
    })
}
fn preview(s: Sid, a: ActionRef, done: Option<Done>) -> Routine {
    once(move |b| {
        if !b.create_preview(s, &a, done.clone()) {
            eprintln!(
                "Cannot create preview for route {}",
                b.action_data(&a).route_index
            );
            complete(b, &a, &done);
        }
    })
}
fn story(_: Sid, a: ActionRef, done: Option<Done>) -> Routine {
    once(move |b| {
        if !b.start_story(&a, done.clone()) {
            complete(b, &a, &done);
        }
    })
}
fn music(_: Sid, a: ActionRef, done: Option<Done>) -> Routine {
    once(move |b| {
        b.mode
            .clone()
            .custom_music(b, b.action_data(&a).key.clone());
        complete(b, &a, &done);
    })
}
fn info(s: Sid, a: ActionRef, done: Option<Done>) -> Routine {
    once(move |b| {
        let key = b
            .action_data(&a)
            .key
            .as_deref()
            .expect("DISPLAY_ENEMY_INFO requires a non-null key");
        if let Some(item) = b.scheduler(s).enemy(key) {
            b.emit(
                BattleEvent::EnemyInfo,
                None,
                Arg::EnemyInfo(s, item.template),
            );
        } else {
            eprintln!("Missing enemy info {key}");
        }
        complete(b, &a, &done);
    })
}
fn activate(_: Sid, a: ActionRef, done: Option<Done>) -> Routine {
    once(move |b| {
        let key = b.action_data(&a).key.clone().expect("preset alias");
        b.activate_predefined(&key);
        complete(b, &a, &done);
    })
}
fn withdraw(_: Sid, a: ActionRef, done: Option<Done>) -> Routine {
    once(move |b| {
        let key = b.action_data(&a).key.clone().expect("preset alias");
        b.predefined(Some(&key), false);
        complete(b, &a, &done);
    })
}
fn show(_: Sid, a: ActionRef, done: Option<Done>) -> Routine {
    once(move |b| {
        b.reveal_cards(None);
        complete(b, &a, &done);
    })
}
fn parse(_: Sid, a: ActionRef, done: Option<Done>) -> Routine {
    once(move |b| b.mode.clone().parse_battle_events(b, &a, done.clone()))
}
fn opera(_: Sid, a: ActionRef, done: Option<Done>) -> Routine {
    once(move |b| {
        b.play_opera(&a);
        complete(b, &a, &done);
    })
}
/// 2A3F668: wait for the global flag, not for this particular signal's completion.
fn dialog(_: Sid, a: ActionRef, done: Option<Done>) -> Routine {
    let mut phase = 0;
    Routine::new(move |b| {
        if phase == 0 {
            if b.is_replay() {
                phase = 3;
                return Step::Yield;
            }
            if let Some(key) = b.action_data(&a).key.clone() {
                b.queue_dialog(key, None, 0.);
            }
            phase = 1;
        }
        if phase == 1 {
            if !b.dialog_playing() {
                return Step::Yield;
            }
            phase = 2;
        }
        if phase == 2 {
            if b.dialog_playing() {
                return Step::Yield;
            }
            phase = 3;
            return Step::Yield;
        }
        complete(b, &a, &done);
        Step::Done
    })
}
/// 2A406F0. A malformed choice resumes after logging; a missing ability is not a missing instance.
fn trigger(_: Sid, a: ActionRef, done: Option<Done>) -> Routine {
    #[derive(Clone)]
    enum Next {
        Begin,
        Empty,
        Malformed(String),
        Missing,
        End,
    }
    let mut next = Next::Begin;
    Routine::new(move |b| {
        let (alias, ability) = match std::mem::replace(&mut next, Next::End) {
            Next::End => return Step::Done,
            Next::Empty => panic!("Empty preset trigger selection"),
            Next::Missing => panic!("Missing preset character"),
            Next::Malformed(k) => (k, "DefaultTrigger".to_owned()),
            Next::Begin => {
                let key = b.action_data(&a).key.clone().expect("preset trigger key");
                let candidates = key.split('|').filter(|v| !v.is_empty()).collect::<Vec<_>>();
                if candidates.is_empty() {
                    eprintln!("No trigger in {key}");
                    next = Next::Empty;
                    return Step::Yield;
                }
                let choice =
                    candidates[b.random_imp().range_int(0, candidates.len() as i32) as usize];
                let parts = choice
                    .split(':')
                    .filter(|v| !v.is_empty())
                    .collect::<Vec<_>>();
                match parts.as_slice() {
                    [k] => ((*k).into(), "DefaultTrigger".into()),
                    [k, n] => ((*k).into(), (*n).into()),
                    _ => {
                        eprintln!("Malformed preset trigger {choice}");
                        next = Next::Malformed(choice.to_owned());
                        return Step::Yield;
                    }
                }
            }
        };
        let Some(id) = b.predefined_character(&alias) else {
            eprintln!("Missing preset {alias}");
            next = Next::Missing;
            return Step::Yield;
        };
        if let Some(ability) = b.named_ability(id, &ability) {
            b.cast_direct(&ability, None, true);
        } else {
            eprintln!("Missing {ability} on {alias}");
        }
        complete(b, &a, &done);
        Step::Yield
    })
}
