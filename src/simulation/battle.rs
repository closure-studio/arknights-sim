use super::{Deploy, Enemy, Outcome, Replay, State, clock::ticks};
use crate::{Result, Scenario, combat::attack, content::registry};
use std::collections::BTreeMap;
/// An in-memory checkpoint borrows immutable stage data, including trajectories.
#[derive(Clone)]
pub struct Battle<'a> {
    stage: &'a Scenario,
    input: std::sync::Arc<Replay>,
    cursor: usize,
    next: usize,
    post_delay_end: Option<usize>,
    rng: u64,
    state: State<'a>,
}

impl<'a> Battle<'a> {
    pub fn new(stage: &'a Scenario, mut input: Replay) -> Result<Self> {
        registry::validate(&input.squad)?;
        input.timeline.sort_by_key(|o| o.frame);
        if input
            .timeline
            .iter()
            .any(|o| o.deploy.slot >= input.squad.len())
        {
            return Err("unknown squad slot".into());
        }
        let opt = &stage.options;
        let state = State {
            frame: 0,
            life: opt.max_life_point,
            cost: opt.initial_cost,
            spawned: 0,
            killed: 0,
            leaked: 0,
            result: Outcome::Running,
            towers: vec![],
            enemies: BTreeMap::new(),
            slots: vec![],
        };
        Ok(Self {
            stage,
            rng: input.seed,
            input: input.into(),
            cursor: 0,
            next: 0,
            post_delay_end: None,
            state,
        })
    }
    pub fn next_frame(&self) -> usize {
        self.next
    }
    pub fn observe(&self) -> &State<'a> {
        &self.state
    }
    pub fn snapshot(&self) -> Self {
        self.clone()
    }
    pub fn restore(&mut self, snapshot: &Self) {
        self.clone_from(snapshot)
    }

    /// Process queued orders first, then interactive deployments. Validation is atomic.
    pub fn step(&mut self, extra: &[Deploy]) -> Result<&State<'a>> {
        let s = &mut self.state;
        if s.result != Outcome::Running {
            return Err("battle already finished".into());
        }
        let frame = self.next;
        let opt = &self.stage.options;
        let mut cost = s.cost;
        if frame != 0 && frame % ticks(opt.cost_increase_time) == 0 {
            cost = cost.saturating_add(1).min(opt.max_cost)
        }
        let queued = &self.input.timeline[self.cursor..];
        let count = queued.partition_point(|o| o.frame == frame);
        let actions = queued[..count].iter().map(|o| &o.deploy).chain(extra);
        for (i, d) in actions.clone().enumerate() {
            let op = self.input.squad.get(d.slot).ok_or("unknown squad slot")?;
            if !self
                .stage
                .tile(d.row, d.col)
                .is_some_and(|t| t.can_deploy_ranged())
                || cost < op.cost
                || s.towers.len() + i >= opt.character_limit
                || s.slots.contains(&d.slot)
                || s.towers.iter().any(|t| t[..2] == [d.row, d.col])
                || actions
                    .clone()
                    .take(i)
                    .any(|p| p.slot == d.slot || (p.row, p.col) == (d.row, d.col))
            {
                return Err(format!(
                    "cannot deploy {} at ({}, {}) on frame {frame}",
                    op.id, d.row, d.col
                )
                .into());
            }
            cost -= op.cost;
        }
        for d in actions {
            s.slots.push(d.slot);
            s.towers.push([d.row, d.col, frame]);
        }
        self.cursor += count;
        s.frame = frame;
        s.cost = cost;
        while let Some(spawn) = self.stage.spawns.get(s.spawned) {
            let group = spawn.group;
            if spawn.frame != frame {
                break;
            }
            let g = &self.stage.groups[group];
            s.spawned += 1;
            s.enemies.insert(
                s.spawned,
                Enemy {
                    group,
                    key: &g.key,
                    route: g.route,
                    hp: g.hp,
                    born: frame,
                    pos: g.track[0],
                },
            );
        }
        s.enemies.retain(|_, e| {
            if s.life == 0 {
                return true;
            }
            let group = &self.stage.groups[e.group];
            let track = &group.track;
            let age = frame - e.born;
            if age >= track.len() - 1 {
                if let Some(damage) = group.exit_damage {
                    s.life = s.life.saturating_sub(damage).max(0);
                    s.leaked += 1;
                }
                false
            } else {
                e.pos = track[age];
                true
            }
        });
        if s.life == 0 {
            s.result = Outcome::Loss;
        } else {
            attack::resolve(s, self.stage, &self.input.squad, &mut self.rng);
            if frame >= self.stage.actions_end {
                let mut active = s.enemies.values().map(|e| &self.stage.groups[e.group]);
                if !active.clone().any(|g| g.blocks_wave) {
                    let end = self
                        .post_delay_end
                        .get_or_insert(frame + self.stage.post_delay);
                    if frame >= *end && !active.any(|g| g.blocks_finish) {
                        s.result = Outcome::Win;
                    }
                }
            }
        }
        self.next += 1;
        Ok(s)
    }
    pub fn run(mut self) -> Result<State<'a>> {
        while self.state.result == Outcome::Running {
            self.step(&[])?;
        }
        Ok(self.state)
    }
}

/// Each job has isolated state. Results are yielded in input order.
pub fn batch(
    stage: &Scenario,
    jobs: impl IntoIterator<Item = Replay>,
) -> impl Iterator<Item = Result<State<'_>>> {
    jobs.into_iter()
        .map(move |job| Battle::new(stage, job)?.run())
}
