use crate::{
    Scenario,
    stage::{Admission, WaveDef},
};
use std::collections::BTreeSet;

// Deterministic passes (2.7.81 RVAs). Resumed children return to their parent
// in the same pass (25BC384–418). R3A/R3A-2 on 2.8.01 support 810 dispatches:
// 242/242 indexed spawns and 16/16 fragment ends match (free non-spawns: 8/242).
// Wave pre/post, positive queue gap   N >= 1   28CB354/410, 28CB64C, 25BAF74
// Timed gate, early exit on false    1..N     28CCFE4, 25BB280–338
// Spawn / preview dispatch           1 each   28CE858–88C / 28D0D30–DDC
// Story / enemy info dispatch        1 each   28D0F80–1054 / 28D1AB8–BB4
// Fragment/wave/final first poll     1        28CDC2C, 28CD034, 28CBAE0, 25BB800
// Default.FinalSchedule first touch  1        28CBE68, 2BBFB90, 25BC384–388
pub(crate) const FIRST_POLL: usize = 1;
pub(crate) const FINAL_SCHEDULE: usize = 1;
pub(crate) const EXECUTOR_YIELD: usize = 1;

// R3A measured deltaPlayTime = 0.03333330154418945 s.
const DELTA_PLAY_TIME: f32 = 0.0333333;

pub(crate) fn fixed_wait(seconds: f32) -> usize {
    ((seconds / DELTA_PLAY_TIME).round_ties_even() as usize).max(1)
}

// Combat precedes the coroutine snapshot here. Recycle at N−1 (410/593),
// visible to the final poll at N (12/12). We cannot identify the 183 late finishes.
pub(crate) fn recycle_visibility_delay() -> usize {
    fixed_wait(1.0)
}

#[derive(Clone, Copy)]
enum Phase {
    PreWait {
        resume: usize,
    },
    Queue {
        fragment: usize,
        cursor: usize,
        resume: usize,
    },
    FragmentPoll {
        fragment: usize,
        poll: usize,
    },
    WaveGate {
        poll: usize,
        deadline: Option<usize>,
    },
    PostWait {
        resume: usize,
    },
    FinalGate {
        poll: usize,
    },
    Finished,
}

impl Phase {
    fn queue(wave: &WaveDef, fragment: usize, cursor: usize, frame: usize) -> Self {
        let Some(actions) = wave.fragments.get(fragment) else {
            return Self::WaveGate {
                poll: frame + FIRST_POLL,
                deadline: wave.timeout.map(|limit| frame + limit),
            };
        };
        match actions.get(cursor) {
            Some(action) => Self::Queue {
                fragment,
                cursor,
                resume: frame + action.wait,
            },
            None => Self::FragmentPoll {
                fragment,
                poll: frame + FIRST_POLL,
            },
        }
    }
}

#[derive(Clone)]
pub(super) struct Scheduler {
    wave: usize,
    phase: Phase,
    wave_members: BTreeSet<usize>,
    final_alive: BTreeSet<usize>,
    final_clear_at: usize,
}

impl Scheduler {
    pub(super) fn new(stage: &Scenario) -> Self {
        Self {
            wave: 0,
            phase: Phase::PreWait {
                resume: stage.waves[0].pre_delay,
            },
            wave_members: BTreeSet::new(),
            final_alive: BTreeSet::new(),
            final_clear_at: 0,
        }
    }

    pub(super) fn spawn(&mut self, stage: &Scenario, frame: usize) -> Option<usize> {
        loop {
            let wave = &stage.waves[self.wave];
            self.phase = match self.phase {
                Phase::PreWait { resume } if frame >= resume => Phase::queue(wave, 0, 0, frame),
                Phase::FragmentPoll { fragment, poll } if frame >= poll => {
                    Phase::queue(wave, fragment + 1, 0, frame)
                }
                Phase::Queue {
                    fragment,
                    cursor,
                    resume,
                } if frame >= resume => {
                    self.phase = Phase::queue(wave, fragment, cursor + 1, frame + EXECUTOR_YIELD);
                    return wave.fragments[fragment][cursor].group;
                }
                Phase::PostWait { resume } if frame >= resume => {
                    if let Some(next) = stage.waves.get(self.wave + 1) {
                        self.wave += 1;
                        Phase::PreWait {
                            resume: frame + next.pre_delay,
                        }
                    } else {
                        Phase::FinalGate {
                            poll: frame + FINAL_SCHEDULE + FIRST_POLL,
                        }
                    }
                }
                _ => return None,
            };
        }
    }

    pub(super) fn admit(&mut self, id: usize, admission: &Admission) {
        match admission {
            Admission::Unmanaged => return,
            Admission::WaveAndFinal => {
                self.wave_members.insert(id);
            }
            Admission::FinalOnly => {}
        }
        self.final_alive.insert(id);
    }

    pub(super) fn remove(&mut self, id: usize, frame: usize) {
        self.wave_members.remove(&id);
        // Equal delays make the latest managed finish the only pending deadline needed.
        if self.final_alive.remove(&id) {
            self.final_clear_at = frame + recycle_visibility_delay();
        }
    }

    pub(super) fn settle(&mut self, stage: &Scenario, frame: usize) -> bool {
        match self.phase {
            Phase::WaveGate { poll, deadline }
                if frame >= poll
                    && (self.wave_members.is_empty()
                        || deadline.is_some_and(|end| frame >= end)) =>
            {
                self.wave_members.clear();
                self.phase = Phase::PostWait {
                    resume: frame + stage.waves[self.wave].post_delay,
                };
            }
            Phase::FinalGate { poll }
                if frame >= poll && self.final_alive.is_empty() && frame >= self.final_clear_at =>
            {
                self.phase = Phase::Finished;
            }
            _ => {}
        }
        matches!(self.phase, Phase::Finished)
    }
}
