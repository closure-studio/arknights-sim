//! Witnesses for the inputs before the first frame and the effects after it.
use super::{side_tests::DATA, *};
use crate::stage::{BattleInput, Blackboard, BlackboardValue as Value, Input, StoryState};
const STAGE: &str = "main_00-01";
mod signals;
const KEY: &str = "obt/tutorial/level/main_00-01";
fn open(input: BattleInput<'_>) -> Result<Run, crate::stage::LoadError> {
    Run::load_with(&DATA.0, STAGE, &DATA.1, input)
}

fn shipped_env(key: &str) -> crate::parts::env::Env {
    crate::read::Log::load(|log| {
        crate::parts::env::Env::read(
            (
                &DATA.0,
                &DATA.1,
                &mut crate::stage::effects::Effects::default(),
            ),
            log,
            key,
            Blackboard::default(),
        )
    })
    .unwrap()
}
