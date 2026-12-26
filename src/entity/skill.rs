use crate::engine::{
    BattleController, Blackboard, BuffId, Fp, InstanceId, Listener, ObjectPtr, Validator,
    ability::Channel,
};
use crate::entity::{AbilityRef, BuffData, ComponentKey, FinishReason, Recovery, TriggerId};
use crate::stage::SkillType;
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

/// One class per component; mutable data lives on the deployment, never in the definition.
pub(crate) trait SkillClass: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
    fn progress(&self, _: &BattleController, _: InstanceId) -> Option<Fp> {
        None
    }
    fn stop_for_stock(&self, _: &BattleController, _: InstanceId) -> bool {
        false
    }
    fn next_attack(&self) -> bool {
        false
    }
    fn init(&self, b: &mut BattleController, id: InstanceId) {
        b.attach_main_skill(id);
    }
    fn born(&self, _: &mut BattleController, _: InstanceId) {}
    fn locate(&self, _: &mut BattleController, _: InstanceId) {}
    fn available(&self, b: &mut BattleController, id: InstanceId) -> bool {
        b.basic_available(id)
    }
    fn use_skill(&self, b: &mut BattleController, id: InstanceId) -> bool {
        b.begin_skill(id)
    }
    fn do_cast(&self, b: &mut BattleController, id: InstanceId, state: bool) -> bool;
    fn tick(&self, _: &mut BattleController, _: InstanceId, _: Fp) {}
    fn before(&self, _: &mut BattleController, _: InstanceId, _: Channel, _: &AbilityRef) -> bool {
        true
    }
    fn after(
        &self,
        _: &mut BattleController,
        _: InstanceId,
        _: Channel,
        _: &AbilityRef,
        _: FinishReason,
    ) {
    }
    fn finish(&self, _: &mut BattleController, _: InstanceId) {}
    fn protected(&self, b: &BattleController, id: InstanceId) -> bool {
        b.skill(id).fields.protect && b.ability(&b.main_skill(id)).cast.predelay
    }
    fn discardable(&self, _: &BattleController, _: InstanceId) -> bool {
        false
    }
    fn retrigger(&self, _: &mut BattleController, _: InstanceId) -> bool {
        false
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct SkillFields {
    pub requires_token: bool,
    pub recover: bool,
    pub global: bool,
    pub maximum: i32,
    pub free: bool,
    pub abnormal: bool,
    pub silenced: bool,
    pub hidden: bool,
    pub early_end: bool,
    pub early_voice: bool,
    pub stop_on_interrupt: bool,
    pub switch: bool,
    pub during_born: bool,
    pub precheck: bool,
    pub force_search: bool,
    pub no_target: bool,
    pub like_attack: bool,
    pub remote: bool,
    pub skip_sp: bool,
    pub protect: bool,
    pub reset: bool,
    pub refund: bool,
    pub counter: bool,
    pub counter_modes: Vec<i32>,
    pub progress_sp: bool,
    pub overload: bool,
    pub escape: bool,
    pub force_front: bool,
    pub begin: Option<String>,
    pub begin_down: Option<String>,
    pub begin_validator: Option<Validator>,
    pub validator: Option<Validator>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SkillEvent {
    Init,
    Assign,
    Succeed,
    Failed,
    Postprocess,
    Start,
    End,
    OnInit,
    Leave,
    Born,
    Dummy,
    Tick(Fp),
    BeforeAnimation,
    AfterAttack,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum ProgressAction {
    Lock,
    Unlock,
    Restore,
}

pub(crate) trait SkillBehaviour: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
    fn owns_subtalents(&self) -> bool {
        false
    }
    fn progress(
        &self,
        _: &mut BattleController,
        _: InstanceId,
        _: usize,
        _: ProgressAction,
    ) -> Option<bool> {
        None
    }
    fn event(&self, b: &mut BattleController, id: InstanceId, index: usize, event: SkillEvent);
    fn chant(&self, _: &Blackboard) -> Option<(Fp, bool)> {
        None
    }
}

#[derive(Default, Clone)]
pub(crate) struct BehaviourData {
    pub buffs: Vec<Arc<BuffData>>,
    pub given: Vec<BuffId>,
    pub sub: Vec<ComponentKey>,
    pub saved: Option<Recovery>,
}

#[derive(Clone, Default)]
pub(crate) struct SkillState {
    pub count: i32,
    pub minimum: i32,
    pub maximum: i32,
    pub pending: Option<Option<ObjectPtr>>,
    pub free: bool,
    pub manual_only: bool,
    pub waiting_end: bool,
    pub early: Option<Listener>,
    pub overloaded: bool,
    pub pre_registered: bool,
    pub pending_appear: bool,
    pub appeared: bool,
    pub escape: Option<Fp>,
    pub wait: Option<crate::engine::CoroutineId>,
    pub reported: bool,
    pub chanting: bool,
    pub attached: bool,
    pub remaining: Fp,
    pub range_mode: i32,
    pub progress_timer: Option<crate::engine::PeriodicTimer>,
    pub locked_progress: Option<Fp>,
    pub discards: i32,
    pub retriggers: i32,
    pub retrigger_pending: bool,
    pub retrigger_left: Fp,
}

#[derive(Clone)]
pub(crate) struct Skill {
    pub class: Arc<dyn SkillClass>,
    pub fields: Arc<SkillFields>,
    pub kind: SkillType,
    pub duration_type: i32,
    pub config: Recovery,
    pub board: Arc<Blackboard>,
    pub trigger: Option<TriggerId>,
    pub extra: Vec<ComponentKey>,
    pub retrigger: Option<ComponentKey>,
    pub discard: Vec<Arc<BuffData>>,
    pub behaviours: Vec<(Arc<dyn SkillBehaviour>, BehaviourData)>,
    pub state: SkillState,
}

impl Skill {
    pub fn ability(&self, unit: &super::Unit) -> AbilityRef {
        unit.parts[unit.combat.strike.expect("assigned main ability").0].clone()
    }
}
