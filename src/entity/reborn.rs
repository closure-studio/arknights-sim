use super::{AbilityPtr, BuffData};
use crate::engine::{Blackboard, Fp, TweenId};
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub(crate) struct RebornData {
    pub mode: i32,
    pub keep_alive: bool,
    pub duration: Fp,
    pub after_waves: Option<i32>,
    pub ratio: Fp,
    pub recharge: Fp,
    pub retained: Vec<String>,
    pub buffs: Vec<Arc<BuffData>>,
    pub board: Arc<Blackboard>,
    pub grant: Option<usize>,
    pub handle: Option<String>,
    pub detach: bool,
    pub finish_handle: bool,
}

/// The latest request and the snapshot of the state that actually entered are distinct (2B9BE64).
#[derive(Default, Clone)]
pub(crate) struct Rebirth {
    pub count: i32,
    pub request: Option<RebornData>,
    pub current: Option<RebornData>,
    pub remaining: Fp,
    pub entered_wave: i32,
    pub start: Fp,
    pub tween: Option<TweenId>,
    pub handler: Option<AbilityPtr>,
}
