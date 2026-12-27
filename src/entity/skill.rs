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
    fn affecting(&self, b: &BattleController, id: InstanceId) -> bool {
        b.affecting(&b.main_skill(id))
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
    fn begin_key(&self, b: &BattleController, id: InstanceId) -> Option<String> {
        let fields = &b.skill(id).fields;
        fields
            .begin_down
            .as_ref()
            .filter(|_| b.skill_faces_down(id))
            .or(fields.begin.as_ref())
            .cloned()
    }
    fn can_trigger(&self, b: &BattleController, id: InstanceId, remote: bool) -> bool {
        !remote || !b.skill(id).state.manual_only
    }
    fn cast_finish(
        &self,
        b: &mut BattleController,
        id: InstanceId,
        a: &AbilityRef,
        r: FinishReason,
        _reset: bool,
    ) {
        b.skill_cast_end(id, a, r);
    }
    fn clickable(&self, _: &BattleController, _: InstanceId) -> bool {
        true
    }
    fn can_cast_check(&self, b: &BattleController, id: InstanceId) -> bool {
        !b.skill(id).state.chanting()
    }
    fn before_begin(&self, _: &mut BattleController, _: InstanceId) {}
    fn entered(&self, _: &mut BattleController, _: InstanceId) {}
    fn interrupted(&self, _: &mut BattleController, _: InstanceId) {}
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
    fn ended(&self, _: &mut BattleController, _: InstanceId) {}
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
    pub remote: Option<bool>,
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
    Dummy(crate::engine::CardRef),
    Tick(Fp),
    BeforeAnimation,
    ChantStart,
    ChantFinish,
    ChantInterrupt,
    AfterAttack,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum ProgressAction {
    Lock,
    Unlock,
    Restore,
}

pub(crate) trait SkillBehaviour: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
    fn environment(&self) -> Option<&'static str> {
        None
    }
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
    fn chant(&self) -> Option<&Chant> {
        None
    }
}

#[derive(Debug)]
pub(crate) struct ChantShot {
    pub key: Option<String>,
    pub mount: super::MountKind,
    pub gate: bool,
    pub after: Option<String>,
    pub interrupt: bool,
}
#[derive(Debug)]
pub(crate) struct Chant {
    pub shot: Option<ChantShot>,
    pub clips: [Option<String>; 3],
    pub suspend: [bool; 2],
    pub finish: bool,
    pub ends: [usize; 3],
}

#[derive(Default, Clone)]
pub(crate) struct BehaviourData {
    pub tiles: Option<super::SelectorId>,
    pub own: super::States,
    pub buffs: Vec<Arc<BuffData>>,
    pub armed: bool,
    pub given: Vec<BuffId>,
    pub sub: Vec<ComponentKey>,
    pub saved: Option<Recovery>,
}

#[derive(Clone, Default)]
pub(crate) struct Ammunition {
    // First is the latched main source. The rest are looked up by mode for individual adjustments.
    pub sources: Vec<(usize, AbilityRef, usize)>,
    pub changes: Vec<(BuffId, i32, f32)>,
    pub group: Option<AbilityRef>,
    pub bursting: bool,
    pub discards: i32,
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
    pub chant_flow: bool,
    pub chant: [Option<crate::engine::PeriodicTimer>; 2],
    pub toggled: bool,
    pub beginning: bool,
    pub remaining: Fp,
    pub progress_timer: Option<crate::engine::PeriodicTimer>,
    pub locked_progress: Option<Fp>,
    pub ammo: Option<Box<Ammunition>>,
    pub retriggers: i32,
    pub retrigger_pending: bool,
    pub retrigger_left: Fp,
}

impl SkillState {
    pub fn chanting(&self) -> bool {
        self.chant_flow || self.chant.iter().any(Option::is_some)
    }
}

/// Character.GetModeRangeId (2B61D00). The index can be switched without rewriting assigned abilities.
#[derive(Clone, Default)]
pub(crate) struct ModeRanges {
    pub index: i32,
    pub extra: Vec<i32>,
    pub usage: u8,
    pub skill: Option<String>,
    pub fallback: Vec<Option<String>>,
}
impl ModeRanges {
    pub fn get(&self, mode: usize, usage: u8) -> Option<&str> {
        let i = mode as i32;
        self.skill
            .as_deref()
            .filter(|s| {
                !s.is_empty()
                    && self.usage & usage == usage
                    && (self.index == i || self.extra.contains(&i))
            })
            .or_else(|| self.fallback.get(mode)?.as_deref())
    }
}

#[derive(Clone)]
pub(crate) struct Skill {
    pub ranges: ModeRanges,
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
