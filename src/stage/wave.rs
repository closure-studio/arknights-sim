use super::{Admission, Gate, Group, Scenario};
use crate::{
    Result,
    data::{
        database::Stats,
        schema::{Action, Stage},
    },
    simulation::scheduler::{
        EXECUTOR_YIELD, FINAL_SCHEDULE, FIRST_POLL, fixed_wait, recycle_visibility_delay,
    },
};

pub(crate) struct WaveDef {
    pub pre_delay: usize,
    pub post_delay: usize,
    pub timeout: Option<usize>,
    pub fragments: Vec<Vec<QueuedAction>>,
}

pub(crate) struct QueuedAction {
    pub wait: usize,
    pub group: Option<usize>,
}

fn delay(seconds: f64, field: &str) -> Result<f32> {
    if seconds < 0.0 {
        return Err(format!("{field} must be nonnegative").into());
    }
    Ok(seconds as f32)
}

// LegacySort (RVA 0x6496FCC) swaps ties, including timing items. j−1 is the inclusive right cursor.
// Keep the native partition for its permutation. Worst-case O(n²) is acceptable for trusted local level JSON within the schedule budget.
fn legacy_sort(mut queue: &mut [(f32, Option<usize>)]) {
    while queue.len() > 1 {
        let pivot = queue[(queue.len() - 1) / 2].0;
        let (mut i, mut j) = (0, queue.len());
        while i < j {
            while queue[i].0 < pivot {
                i += 1;
            }
            while queue[j - 1].0 > pivot {
                j -= 1;
            }
            if i < j {
                j -= 1;
                queue.swap(i, j);
                i += 1;
            }
        }
        // Recurse only into the smaller partition to bound stack depth.
        if j < queue.len() - i {
            legacy_sort(&mut queue[..j]);
            queue = &mut queue[i..];
        } else {
            legacy_sort(&mut queue[i..]);
            queue = &mut queue[..j];
        }
    }
}

const MAX_SCHEDULE: usize = 1_000_000;
const MAX_SPAWNS: usize = 100_000;

struct Budget {
    frames: usize,
    route_frames: usize,
    spawns: usize,
}

impl Budget {
    fn spend(&mut self, frames: usize) -> Result<()> {
        self.frames = self
            .frames
            .checked_sub(frames)
            .ok_or_else(|| format!("waves schedule too long: maximum {MAX_SCHEDULE} frames"))?;
        Ok(())
    }
}

impl Group {
    fn compile(stage: &Stage, stats: &Stats, a: &Action) -> Result<Self> {
        let enemy = stats.get(&a.key).ok_or("missing stats")?;
        if enemy.hp <= 0 {
            return Err(format!("enemy {} maxHp must be positive at spawn", a.key).into());
        }
        let route = stage.routes.get(a.route_index).ok_or("missing route")?;
        let track = stage
            .map_data
            .trajectory(route, enemy.speed * stage.options.move_multiplier)?;
        let end = route.end_position;
        let exit_damage = stage
            .map_data
            .tile(end.row as usize, end.col as usize)
            .filter(|t| t.gate() == Some(Gate::Blue))
            .map(|_| enemy.life_point_reduce);
        let admission = if !a.managed_by_scheduler.unwrap_or(true)
            || a.not_count_in_total
            || enemy.not_count_in_total
        {
            Admission::Unmanaged
        } else if a.dont_block_wave {
            Admission::FinalOnly
        } else {
            Admission::WaveAndFinal
        };
        Ok(Self {
            admission,
            exit_damage,
            key: a.key.clone(),
            route: a.route_index,
            hp: enemy.hp,
            defense: enemy.defense,
            track,
        })
    }
}

impl WaveDef {
    fn compile(
        stage: &Stage,
        index: usize,
        stats: &Stats,
        groups: &mut Vec<Group>,
        budget: &mut Budget,
    ) -> Result<Self> {
        let wave = &stage.waves[index];
        let pre_delay = fixed_wait(delay(wave.pre_delay, "waves[].preDelay")?);
        let post_delay = fixed_wait(delay(wave.post_delay, "waves[].postDelay")?);
        budget.spend(pre_delay)?;
        budget.spend(post_delay)?;
        let timeout = if index + 1 == stage.waves.len() {
            None
        } else {
            let seconds = wave.max_time_waiting_for_next_wave.ok_or_else(|| {
                format!("waves[{index}].maxTimeWaitingForNextWave is required before the last wave (seconds, below -0.00001 for no limit)")
            })?;
            // MathUtil.GE(value, 0) compares in float32 at 0x950DAF8.
            (seconds >= -1e-5_f32).then(|| fixed_wait(seconds))
        };
        budget.spend(timeout.unwrap_or(FIRST_POLL))?;
        let mut fragments = Vec::with_capacity(wave.fragments.len());
        for fragment in &wave.fragments {
            let fragment_delay = delay(fragment.pre_delay, "waves[].fragments[].preDelay")?;
            budget.spend(FIRST_POLL)?;
            let mut queue = vec![];
            for a in &fragment.actions {
                let interval = delay(a.interval, "waves[].fragments[].actions[].interval")?;
                // The shared data lacks the prefab's delayToBorn, so its adjustment is zero.
                let offset =
                    fragment_delay + delay(a.pre_delay, "waves[].fragments[].actions[].preDelay")?;
                let (count, preview, single) = match a.action_type {
                    0 => (
                        a.count,
                        a.auto_preview_route.then_some(offset - 3.0),
                        a.auto_display_enemy_info,
                    ),
                    1 => (0, Some(offset), false),
                    2 | 5 => (0, None, true),
                    kind => {
                        return Err(format!(
                            "unsupported actionType {kind}: expected 0, 1, 2 or 5"
                        )
                        .into());
                    }
                };
                if count > 0 {
                    budget.spawns = budget
                        .spawns
                        .checked_sub(count)
                        .ok_or_else(|| format!("waves spawn count exceeds {MAX_SPAWNS}"))?;
                    budget.spend(count * EXECUTOR_YIELD)?;
                    let group = groups.len();
                    let compiled = Group::compile(stage, stats, a)?;
                    // All members leave within one track length of the group's last spawn.
                    budget.route_frames = budget
                        .route_frames
                        .checked_sub(compiled.track.len())
                        .ok_or("waves and routes exceed the platform frame range")?;
                    groups.push(compiled);
                    // Avoid 0 × infinity if an unused interval exceeds f32 range.
                    queue.push((offset, Some(group)));
                    for i in 1..count {
                        queue.push((offset + i as f32 * interval, Some(group)));
                    }
                }
                if let Some(preview) = preview {
                    budget.spend(2 * EXECUTOR_YIELD)?;
                    queue.extend([(preview, None), (preview + 0.3, None)]);
                }
                if single {
                    budget.spend(EXECUTOR_YIELD)?;
                    queue.push((offset, None));
                }
            }
            legacy_sort(&mut queue);
            let mut previous = 0.0;
            let mut actions = Vec::with_capacity(queue.len());
            for (offset, group) in queue {
                let wait = if offset > previous {
                    fixed_wait(offset - previous)
                } else {
                    0
                };
                budget.spend(wait)?;
                actions.push(QueuedAction { wait, group });
                previous = offset;
            }
            fragments.push(actions);
        }
        Ok(Self {
            pre_delay,
            post_delay,
            timeout,
            fragments,
        })
    }
}

impl Scenario {
    pub(crate) fn compile(stage: Stage, stats: &Stats) -> Result<Self> {
        let mut budget = Budget {
            frames: MAX_SCHEDULE,
            route_frames: usize::MAX - MAX_SCHEDULE - recycle_visibility_delay(),
            spawns: MAX_SPAWNS,
        };
        budget.spend(FINAL_SCHEDULE + FIRST_POLL)?;
        let mut groups = vec![];
        let mut waves = Vec::with_capacity(stage.waves.len());
        for index in 0..stage.waves.len() {
            waves.push(WaveDef::compile(
                &stage,
                index,
                stats,
                &mut groups,
                &mut budget,
            )?);
        }
        Ok(Self {
            waves,
            is_campaign: false,
            options: stage.options,
            board: stage.map_data,
            groups,
        })
    }
}
