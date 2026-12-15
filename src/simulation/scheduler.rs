use crate::{
    Scenario,
    stage::{Admission, WaveDef},
};
use std::collections::BTreeSet;

// Deterministic passes (RVA). Resumed children return to their parent in the
// same pass (25BC384–418). No implicit tick between phases.
// Wave pre/post, positive queue gap   N >= 1   28CB354/410, 28CB64C, 25BAF74
// Timed gate, early exit on false    1..N     28CCFE4, 25BB280–338
// Spawn callback then yield          1        28CE858–88C
// Timing-only dispatch, equal gap    0        scripts omitted
// Fragment/wave/final first poll     1        28CDC2C, 28CD034, 28CBAE0, 25BB800
// Default.FinalSchedule first touch  1        28CBE68, 2BBFB90, 25BC384–388
pub(crate) const FIRST_POLL: usize = 1;
pub(crate) const FINAL_SCHEDULE: usize = 1;
pub(crate) const SPAWN_YIELD: usize = 1;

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
    final_members: BTreeSet<usize>,
}

impl Scheduler {
    pub(super) fn new(stage: &Scenario) -> Self {
        Self {
            wave: 0,
            phase: Phase::PreWait {
                resume: stage.waves[0].pre_delay,
            },
            wave_members: BTreeSet::new(),
            final_members: BTreeSet::new(),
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
                    if let Some(group) = wave.fragments[fragment][cursor].group {
                        self.phase = Phase::queue(wave, fragment, cursor + 1, frame + SPAWN_YIELD);
                        return Some(group);
                    }
                    Phase::queue(wave, fragment, cursor + 1, frame)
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
        self.final_members.insert(id);
    }

    pub(super) fn remove(&mut self, id: usize) {
        self.wave_members.remove(&id);
        self.final_members.remove(&id);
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
            Phase::FinalGate { poll } if frame >= poll && self.final_members.is_empty() => {
                self.phase = Phase::Finished;
            }
            _ => {}
        }
        matches!(self.phase, Phase::Finished)
    }
}
