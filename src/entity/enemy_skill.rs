//! Torappu.Battle.EnemySkill (cs 489000), a component below the enemy or one of its modes beside the ability that
//! it casts.
use super::{AbilityRef, ComponentKey, FinishReason, Finished, TriggerId};
use crate::engine::{
    BattleController, Blackboard, Fp, InstanceId, ObjectPtr, PeriodicTimer, TriggerRef,
};
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

/// One class per component; what changes is in [`EnemySkill`].
pub(crate) trait EnemySkillClass: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
    /// ResetSkillCooldownIfNeeded 27AC364, once a cast has begun and before it counts: the period from now on, in
    /// seconds, if that changes. The first one has the period of its initial cooldown.
    fn next_cooldown(&self, own: &mut EnemySkill) -> Option<f32> {
        (own.used == 0).then_some(own.spec.cooldown)
    }
}

/// EnemySkill.Behaviour, a component beside it.
pub(crate) trait EnemySkillBehaviour:
    Debug + Send + Sync + UnwindSafe + RefUnwindSafe
{
    /// OnAttach, once the skill `i` is on and before its ability is there.
    fn attached(&self, _: &mut BattleController, _: InstanceId, _i: usize) {}
    /// OnDetach, once the skill is off.
    fn detached(&self, _: &mut BattleController, _: InstanceId, _i: usize) {}
    /// OnTick while the skill is on, whether it is cast or not.
    fn tick(&self, _: &mut BattleController, _: InstanceId, _i: usize, _dt: Fp) {}
    /// OnCastStart, as its ability begins and before that counts.
    fn cast_start(&self, _: &mut BattleController, _: InstanceId, _i: usize) {}
    /// OnCastFinish, after everything else has ended.
    fn cast_finish(
        &self,
        _: &mut BattleController,
        _: InstanceId,
        _i: usize,
        _reason: FinishReason,
    ) {
    }
}

/// A skill that the data of its enemy have a row for, which joins the two. A component without one is off.
#[derive(Debug)]
pub(crate) struct EnemySkillSpec {
    pub path: i64,
    pub class: Arc<dyn EnemySkillClass>,
    pub behaviours: Vec<Arc<dyn EnemySkillBehaviour>>,
    /// skillKey 27AA5F8: the name of its object.
    pub key: Arc<str>,
    pub ability: ComponentKey,
    pub trigger: Option<TriggerId>,
    /// UnitMode above it.
    pub mode: Option<usize>,
    /// `_familyMask`: whether it stands in for the attack and for the combat of its enemy.
    pub ranged: bool,
    pub melee: bool,
    /// `_checkParentActive`.
    pub asks_parents: bool,
    /// `_maxTriggerTime`, if that is a limit.
    pub limit: Option<i32>,
    /// `_resetMainAbilityCdWhenCastEnd` and `_resetCdWaitFirstPeriod`.
    pub resets_main: bool,
    pub waits_first: bool,
    /// `_overwriteInitCooldown`, unless that is negative, or initCooldown.
    pub initial: f32,
    pub ignores_silence: bool,
    pub immune_stun: bool,
    pub priority: i32,
    pub cooldown: f32,
    pub cost: i32,
    /// ESkillData.blackboard.
    pub board: Arc<Blackboard>,
}

#[derive(Clone)]
pub(crate) struct EnemySkill {
    pub spec: Arc<EnemySkillSpec>,
    pub ability: AbilityRef,
    pub trigger: Option<TriggerRef>,
    /// activeSelf of its object.
    pub on: bool,
    pub timer: PeriodicTimer,
    /// m_triggerCnt.
    pub used: i32,
    /// How many periods of its own its class has given out.
    pub step: usize,
    /// m_mainAbility and m_finishCb of the running cast.
    pub main: Option<AbilityRef>,
    pub done: Option<Finished>,
}

impl EnemySkill {
    pub fn new(
        spec: Arc<EnemySkillSpec>,
        ability: AbilityRef,
        trigger: Option<TriggerRef>,
    ) -> Self {
        Self {
            spec,
            ability,
            trigger,
            on: true,
            timer: PeriodicTimer::new(Fp::from(0)),
            used: 0,
            step: 0,
            main: None,
            done: None,
        }
    }
}

/// What an enemy casts next and on whom: m_curAbility, m_curTarget and m_curSkill of its wrappers.
#[derive(Clone)]
pub(crate) struct Pick {
    pub ability: AbilityRef,
    pub target: Option<ObjectPtr>,
    /// Its place among those of the enemy.
    pub skill: Option<usize>,
}
