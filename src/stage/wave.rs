use super::{Gate, Group, Scenario};
use crate::{
    FPS, Result,
    data::{
        database::Stats,
        schema::{Action, Stage},
    },
};

pub(crate) struct WaveDef {
    pub pre_delay: usize,
    pub post_delay: usize,
    pub fragments: Vec<Vec<QueuedAction>>,
}

pub(crate) struct QueuedAction {
    pub wait: usize,
    pub group: Option<usize>,
}

fn delay(seconds: f64, field: &str) -> Result<()> {
    if seconds < 0.0 {
        return Err(format!("{field} must be nonnegative").into());
    }
    Ok(())
}

fn fixed_wait(seconds: f64) -> usize {
    ((seconds as f32 * FPS as f32).round_ties_even() as usize).max(1)
}

// Bound scheduled waits, excluding time spent waiting for live enemies.
struct Budget {
    frames: usize,
    spawns: usize,
}

impl Budget {
    fn spend(&mut self, frames: usize) -> Result<()> {
        self.frames = self
            .frames
            .checked_sub(frames)
            .ok_or("waves schedule too long: maximum 1000000 frames")?;
        Ok(())
    }
}

impl Group {
    fn compile(stage: &Stage, stats: &Stats, a: &Action) -> Result<Self> {
        let enemy = stats.get(&a.key).ok_or("missing stats")?;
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
        let blocks_finish = a.managed_by_scheduler.unwrap_or(true)
            && !a.not_count_in_total
            && !enemy.not_count_in_total;
        Ok(Self {
            blocks_finish,
            blocks_wave: blocks_finish && !a.dont_block_wave,
            exit_damage,
            key: a.key.clone(),
            route: a.route_index,
            hp: enemy.hp,
            defense: enemy.defense,
            track,
        })
    }
}

impl Scenario {
    pub(crate) fn compile(stage: Stage, stats: &Stats) -> Result<Self> {
        let mut budget = Budget {
            frames: 1_000_000,
            spawns: 100_000,
        };
        let mut groups = vec![];
        let wave = &stage.waves[0];
        delay(wave.pre_delay, "waves[].preDelay")?;
        delay(wave.post_delay, "waves[].postDelay")?;
        let pre_delay = fixed_wait(wave.pre_delay);
        let post_delay = fixed_wait(wave.post_delay);
        budget.spend(pre_delay)?;
        budget.spend(post_delay)?;
        let mut fragments = Vec::with_capacity(wave.fragments.len());
        for fragment in &wave.fragments {
            delay(fragment.pre_delay, "waves[].fragments[].preDelay")?;
            let mut queue = vec![];
            for a in &fragment.actions {
                delay(a.interval, "waves[].fragments[].actions[].interval")?;
                delay(a.pre_delay, "waves[].fragments[].actions[].preDelay")?;
                let offset = fragment.pre_delay + a.pre_delay;
                match a.action_type {
                    2 | 5 => queue.push((offset, None)),
                    0 => {
                        budget.spawns = budget
                            .spawns
                            .checked_sub(a.count)
                            .ok_or("waves spawn count exceeds 100000")?;
                        let group = groups.len();
                        groups.push(Group::compile(&stage, stats, a)?);
                        for i in 0..a.count {
                            queue.push((offset + i as f64 * a.interval, Some(group)));
                        }
                    }
                    kind => {
                        return Err(
                            format!("unsupported actionType {kind}: expected 0, 2 or 5").into()
                        );
                    }
                }
            }
            queue.sort_by(|a, b| a.0.total_cmp(&b.0));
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
            wave: WaveDef {
                pre_delay,
                post_delay,
                fragments,
            },
            options: stage.options,
            board: stage.map_data,
            groups,
        })
    }
}
