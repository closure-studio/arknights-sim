use super::{Gate, Group, Scenario};
use crate::{
    Result,
    content::enemies::Stats as EnemyStats,
    data::{database::Stats, schema::Stage},
    simulation::{clock::ticks, event::Spawn},
};
impl Scenario {
    pub(crate) fn compile(stage: Stage, stats: &Stats) -> Result<Self> {
        let wave = &stage.waves[0];
        if wave.pre_delay < 0.0 || wave.post_delay < 0.0 {
            return Err("negative wave delay".into());
        }
        let mut time = wave.pre_delay;
        let mut actions_end = ticks(time);
        let mut groups = vec![];
        let mut spawns = vec![];
        for fragment in &wave.fragments {
            if fragment.pre_delay < 0.0 {
                return Err("negative fragment delay".into());
            }
            time += fragment.pre_delay;
            actions_end = actions_end.max(ticks(time));
            for a in &fragment.actions {
                if a.interval < 0.0 || a.pre_delay < 0.0 {
                    return Err("invalid action schedule".into());
                }
                if a.count > 0 {
                    actions_end = actions_end.max(ticks(
                        time + a.pre_delay + (a.count - 1) as f64 * a.interval,
                    ));
                }
                if matches!(a.action_type, 2 | 5) {
                    continue;
                }
                if a.action_type != 0 || a.block_fragment {
                    return Err("unsupported action".into());
                }
                let &EnemyStats {
                    hp,
                    defense,
                    speed,
                    life_point_reduce,
                    not_count_in_total,
                } = stats.get(&a.key).ok_or("missing stats")?;
                let route = stage.routes.get(a.route_index).ok_or("missing route")?;
                let track = stage
                    .map_data
                    .trajectory(route, speed * stage.options.move_multiplier)?;
                if spawns.len().saturating_add(a.count) > 100_000 {
                    return Err("invalid spawn schedule".into());
                }
                for i in 0..a.count {
                    spawns.push(Spawn {
                        frame: ticks(time + a.pre_delay + i as f64 * a.interval),
                        group: groups.len(),
                    });
                }
                let end = route.end_position;
                let exit_damage = stage
                    .map_data
                    .tile(end.row as usize, end.col as usize)
                    .filter(|t| t.gate() == Some(Gate::Blue))
                    .map(|_| life_point_reduce);
                let blocks_finish = a.managed_by_scheduler.unwrap_or(true)
                    && !a.not_count_in_total
                    && !not_count_in_total;
                groups.push(Group {
                    blocks_finish,
                    blocks_wave: blocks_finish && !a.dont_block_wave,
                    exit_damage,
                    key: a.key.clone(),
                    route: a.route_index,
                    hp,
                    defense,
                    track,
                });
            }
        }
        let post_delay = ticks(wave.post_delay);
        if actions_end.saturating_add(post_delay) > 1_000_000 {
            return Err("spawn schedule too long".into());
        }
        spawns.sort_by_key(|s| s.frame);
        Ok(Self {
            actions_end,
            post_delay,
            options: stage.options,
            board: stage.map_data,
            groups,
            spawns,
        })
    }
}
