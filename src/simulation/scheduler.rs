use crate::{Scenario, State, stage::WaveDef};

// Deterministic passes (RVA). Resumed children return to their parent in the
// same pass (25BC384–418). No implicit tick between phases.
// Wave pre/post, positive queue gap   N >= 1   28CB354/410, 28CB64C, 25BAF74
// Spawn callback then yield          1        28CE858–88C
// Timing-only dispatch, equal gap    0        scripts omitted
// Fragment/wave/final first poll     1        28CDC2C, 28CD034, 28CBAE0, 25BB800
// Default.FinalSchedule first touch  1        28CBE68, 2BBFB90, 25BC384–388
const FIRST_POLL: usize = 1;
const FINAL_SCHEDULE: usize = 1;
const SPAWN_YIELD: usize = 1;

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
    phase: Phase,
}

impl Scheduler {
    pub(super) fn new(stage: &Scenario) -> Self {
        Self {
            phase: Phase::PreWait {
                resume: stage.wave.pre_delay,
            },
        }
    }

    pub(super) fn spawn(&mut self, stage: &Scenario, frame: usize) -> Option<usize> {
        let wave = &stage.wave;
        loop {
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
                Phase::PostWait { resume } if frame >= resume => Phase::FinalGate {
                    poll: frame + FINAL_SCHEDULE + FIRST_POLL,
                },
                _ => return None,
            };
        }
    }

    pub(super) fn settle(&mut self, stage: &Scenario, state: &State) -> bool {
        let frame = state.frame;
        let mut active = state.enemies.values().map(|e| &stage.groups[e.group]);
        match self.phase {
            Phase::WaveGate { poll } if frame >= poll && !active.any(|g| g.blocks_wave) => {
                self.phase = Phase::PostWait {
                    resume: frame + stage.wave.post_delay,
                };
            }
            Phase::FinalGate { poll } if frame >= poll && !active.any(|g| g.blocks_finish) => {
                self.phase = Phase::Finished;
            }
            _ => {}
        }
        matches!(self.phase, Phase::Finished)
    }
}
