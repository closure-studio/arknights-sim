//! The scheduler looks up a class or an action number. No special mode in the queue.
use crate::engine::scheduler::{self, ActionRef, Done, Sid, WaveHandler, WavePlugin, WaveRef};
use crate::engine::{
    Arg, BattleController as B, BattleEvent, Routine, Step, wait_for_fixed_seconds,
};
use crate::stage::schedule::Wave;
use crate::trace::Event;

pub(crate) const DEFAULT_PARTS: (&str, &str, &[&str]) = (
    "DefaultSchedulerPreprocessor",
    "DefaultWaveHandler",
    &["DialogController"],
);

pub(super) struct BossRush;
#[derive(Clone, Default)]
struct BossWaves {
    starts: Vec<i32>,
    current: i32,
    bonus: bool,
    boss: bool,
    pending: i32,
    recycle: std::collections::BTreeMap<i32, Vec<crate::engine::ObjectPtr>>,
    area: [i32; 3],
    finished: bool,
}
impl BossWaves {
    fn next_bonus(b: &B) -> bool {
        let s = b.scheduler(scheduler::MAIN);
        s.waves
            .get(s.wave + 1)
            .is_some_and(|w| b.wave_data(w).advanced_wave_tag.as_deref() == Some("bonuswave"))
    }
}
// 273C898 stores wave indices, not ordinal numbers among boss waves.
pub(super) fn boss_groups(b: &mut B, waves: &[Wave]) {
    let starts = waves
        .iter()
        .enumerate()
        .filter(|(_, w)| w.advanced_wave_tag.as_deref() == Some("bosswave"))
        .map(|(i, _)| i as i32)
        .collect();
    let h = b.global_board(2);
    let area = ["tile_col_begin", "tile_col_end", "tile_col_end_2"]
        .map(|k| b.board(Some(&h)).int(k).unwrap_or_default());
    b.mode_state.add(BossWaves {
        starts,
        current: 1,
        boss: true,
        area,
        ..Default::default()
    });
}
impl crate::engine::GameMode for BossRush {
    fn kind(&self) -> i32 {
        5
    }
    fn schedule_parts(&self) -> (&'static str, &'static str, &'static [&'static str]) {
        (
            "BossRushSchedulerPreprocessor",
            "BossrushGameModeWaveHandler",
            &["DialogController"],
        )
    }
    fn boss_waves<'a>(&'a self, b: &'a B) -> Option<(i32, &'a [i32])> {
        let state = b.mode_state.find::<BossWaves>()?;
        (!state.starts.is_empty()).then_some((state.current, &state.starts))
    }
    fn track_boss_recycle(&self, b: &mut B, id: crate::engine::InstanceId, wave: i32) {
        let ptr = crate::engine::ObjectPtr::new(b, id);
        b.mode_state
            .get_mut::<BossWaves>()
            .recycle
            .entry(wave)
            .or_default()
            .push(ptr);
    }
    fn on_spawn_summoned_enemy(&self, b: &mut B) {
        b.mode_state.get_mut::<BossWaves>().pending += 1;
    }
    fn on_spawn_summoned_enemy_finished(&self, b: &mut B) {
        b.mode_state.get_mut::<BossWaves>().pending -= 1;
    }
    fn extra_buildable(
        &self,
        b: &B,
        g: crate::stage::GridPosition,
        _: Option<(crate::engine::PlayerSide, usize)>,
    ) -> bool {
        let s = b.mode_state.get::<BossWaves>();
        let [begin, danger, end] = s.area;
        b.bottom(g).is_some()
            || g.col <= end
                && (if s.finished {
                    g.col > danger
                } else {
                    g.col >= begin
                })
    }
    fn wave_not_finished(&self, b: &mut B, busy: bool) -> Option<bool> {
        if !BossWaves::next_bonus(b) {
            return Some(false);
        }
        Some(
            busy || b.mode_state.get::<BossWaves>().pending > 0
                || b.scheduler(scheduler::MAIN)
                    .final_enemies
                    .iter()
                    .any(|&id| {
                        let at = b.common_move_cursor(id);
                        if !b.has_cursor(at) {
                            return true;
                        }
                        let c = b.cursor(at);
                        c.points.get(c.index).is_none_or(|p| p.data.kind != 9)
                    }),
        )
    }
    fn on_wave_will_finish(&self, b: &mut B, _: &WaveRef) {
        b.mode_state.get_mut::<BossWaves>().bonus = BossWaves::next_bonus(b);
    }
    fn on_wave_will_start(&self, b: &mut B, w: &WaveRef) {
        let tag = b.wave_data(w).advanced_wave_tag.clone();
        let wave = b.scheduler(scheduler::MAIN).completed_waves;
        let state = b.mode_state.get_mut::<BossWaves>();
        if tag.as_deref() == Some("bosswave") {
            state.current = state.starts.partition_point(|&start| start <= wave) as i32;
            state.boss = true;
            state.finished = false;
            state.bonus = false;
            let units = b.tables().all().to_vec();
            for id in units {
                b.raise(
                    crate::engine::BuffEvent::BossWaveWillStart,
                    id,
                    Default::default(),
                );
            }
        } else if tag.as_deref() == Some("bonuswave") {
            state.boss = false;
        }
        // 2D32D84: an allocation may have finished or the slot may have changed owner.
        if let Some(rows) = b.mode_state.get_mut::<BossWaves>().recycle.remove(&wave) {
            for ptr in rows {
                if let Some(id) = ptr.lock(b).filter(|&id| b.unit(id).machine.is_running()) {
                    b.scheduler_mut(scheduler::MAIN).wave_enemies.push(id);
                }
            }
        }
    }
}
impl WaveHandler for BossRush {
    fn skipping(&self, b: &B, s: Sid) -> bool {
        let state = b.mode_state.get::<BossWaves>();
        !state.boss || state.bonus || b.scheduler(s).skipping
    }
    fn before(&self, b: &mut B, s: Sid, w: &WaveRef) -> Routine {
        DefaultWaves.before(b, s, w)
    }
    fn after(&self, b: &mut B, s: Sid, w: &WaveRef) -> Routine {
        DefaultWaves.after(b, s, w)
    }
    fn execute(&self, b: &mut B, s: Sid) -> Routine {
        DefaultWaves.execute(b, s)
    }
}

pub(super) struct DefaultWaves;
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
pub(super) fn random_groups(b: &mut B, waves: &mut [Wave]) {
    let mut removals = Vec::new();
    for f in waves.iter().flat_map(|w| &w.fragments) {
        let mut drop = Vec::new();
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
            // An empty winner stays among the deletions and takes its pack with it.
            for (i, a) in rows {
                if Some(i) != winner || a.key.as_deref().is_none_or(str::is_empty) {
                    drop.push(i);
                }
            }
        }
        removals.push(drop);
    }
    for (f, mut drop) in waves
        .iter_mut()
        .flat_map(|w| &mut w.fragments)
        .zip(removals)
    {
        drop.sort_unstable();
        let packs = drop
            .into_iter()
            .rev()
            .filter_map(|i| f.actions.remove(i).random_pack)
            .filter(|p| !p.is_empty())
            .collect::<std::collections::BTreeSet<_>>();
        f.actions
            .retain(|a| a.random_pack.as_ref().is_none_or(|p| !packs.contains(p)));
        f.actions
            .retain(|a| a.key.as_deref().is_some_and(|k| !k.is_empty()));
    }
}

/// The playback owner supplies the commands and clocks; only scheduling belongs here.
pub(super) struct Dialog;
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
pub(crate) use super::registry::EXECUTORS;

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
pub(super) fn spawn(s: Sid, a: ActionRef, done: Option<Done>) -> Routine {
    once(move |b| {
        b.spawn_action(s, &a);
        complete(b, &a, &done);
        let counts = b.game().unwrap().counts();
        b.record(Event::Spawn3 { counts });
    })
}
pub(super) fn preview(s: Sid, a: ActionRef, done: Option<Done>) -> Routine {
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
pub(super) fn story(_: Sid, a: ActionRef, done: Option<Done>) -> Routine {
    once(move |b| {
        if !b.start_story(&a, done.clone()) {
            complete(b, &a, &done);
        }
    })
}
pub(super) fn music(_: Sid, a: ActionRef, done: Option<Done>) -> Routine {
    once(move |b| {
        b.mode
            .clone()
            .custom_music(b, b.action_data(&a).key.clone());
        complete(b, &a, &done);
    })
}
pub(super) fn info(s: Sid, a: ActionRef, done: Option<Done>) -> Routine {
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
pub(super) fn activate(_: Sid, a: ActionRef, done: Option<Done>) -> Routine {
    once(move |b| {
        let key = b.action_data(&a).key.clone().expect("preset alias");
        b.activate_predefined(&key, "deck_default_hidden");
        complete(b, &a, &done);
    })
}
pub(super) fn withdraw(_: Sid, a: ActionRef, done: Option<Done>) -> Routine {
    once(move |b| {
        let key = b.action_data(&a).key.clone().expect("preset alias");
        b.predefined(Some(&key), false);
        complete(b, &a, &done);
    })
}
pub(super) fn show(_: Sid, a: ActionRef, done: Option<Done>) -> Routine {
    once(move |b| {
        b.reveal_cards(None, "deck_default_hidden");
        complete(b, &a, &done);
    })
}
pub(super) fn parse(_: Sid, a: ActionRef, done: Option<Done>) -> Routine {
    once(move |b| b.mode.clone().parse_battle_events(b, &a, done.clone()))
}
pub(super) fn opera(_: Sid, a: ActionRef, done: Option<Done>) -> Routine {
    once(move |b| {
        b.play_opera(&a);
        complete(b, &a, &done);
    })
}
/// 2A3F668: wait for the global flag, not for this particular signal's completion.
pub(super) fn dialog(_: Sid, a: ActionRef, done: Option<Done>) -> Routine {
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
pub(super) fn trigger(_: Sid, a: ActionRef, done: Option<Done>) -> Routine {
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
