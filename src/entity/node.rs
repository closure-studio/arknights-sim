use super::ability::{AbilityId, Content, Selector};
use super::buff::{Buff, Group};
use crate::engine::Fp;
use std::collections::BTreeMap;
use std::sync::Arc;

/// An event of a buff (Buff.Event) whose nodes a run executes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum BuffEvent {
    /// This one and the next concern the buff itself, the others whichever buffs of a unit act.
    Start,
    Finish,
    TakeDamage,
    CalculateDamage,
    OutputDamage,
    TargetKilled,
    BeforeTrySetHpZero,
    PostTrySetHpZero,
}

impl BuffEvent {
    /// How deep a buff runs its nodes for this event within themselves (2741C84-88, the limits of
    /// 274B2E8).
    pub fn depth(self) -> usize {
        match self {
            // Native has no limit for these two (2741C68), and each comes once.
            Self::Start | Self::Finish => usize::MAX,
            Self::TargetKilled => 10,
            Self::TakeDamage
            | Self::CalculateDamage
            | Self::OutputDamage
            | Self::BeforeTrySetHpZero
            | Self::PostTrySetHpZero => 2,
        }
    }
}

/// A buff with what its template does.
#[derive(Clone, Debug)]
pub(crate) struct Passive {
    pub buff: Buff,
    pub lists: Lists,
    /// `None` acts beside any other.
    pub group: Option<Group>,
}

/// `eventToActions` of a template: the nodes of each event in their order.
pub(crate) type Lists = Arc<BTreeMap<BuffEvent, Vec<Node>>>;

/// ActionNode.SourceType (cs 152553): what runs a list, as bits.
pub(crate) type SourceType = u32;
/// A buff.
pub(crate) const BUFF: SourceType = 1;
/// Everything that can run a list.
const ANY: SourceType = 63;

/// Whom a CreateBuff gives its buff (ActionTargetType).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Receiver {
    BuffOwner,
    /// MODIFIER_SOURCE: whoever the hit comes from.
    HitSource,
}

/// One ActionNode with its parameters, for which loading has read the board of the buff: no node
/// changes it. Loading admits each in the events whose operand it works on.
#[derive(Clone, Debug)]
pub(crate) enum Node {
    /// Nodes.AlwaysNext 32E2C0C.
    AlwaysNext,
    /// Nodes.IfNot 32E3D50.
    IfNot,
    /// Nodes.Evade 31D8BF4: this share of the damage of these types misses.
    Evade {
        physical: bool,
        arts: bool,
        probability: Fp,
    },
    /// Nodes.VertifyTarget 32F6DDC: whether the unit that is hit could aim at whoever the hit comes
    /// from.
    VerifyTarget,
    /// Nodes.CreateBuff 31B13F0.
    CreateBuff(Receiver, Passive),
    /// Nodes.IfTarget 32E4734 with FLY_ONLY.
    IfFlies,
    /// Nodes.CheckBlocked 32EFBF8: by whomever.
    IfBlocked,
    /// Nodes.AtkScaleUp 32285D8.
    AtkScaleUp(Fp),
    /// Nodes.DamageScale 322C0B4.
    DamageScale(Fp),
    /// Nodes.ModifyCost 31D48D8.
    ModifyCost(i32),
    /// Nodes.SwitchMode 31D7184: to this mode, or to the default one. With `_restartFSM` the state
    /// starts again.
    SwitchMode { mode: Option<usize>, restart: bool },
    /// Nodes.Knockback 327A3D8 with this level of force.
    Knockback(i32),
    /// Nodes.HealViaMaxHpRatio 3260210 with `_skipModifierEvent`: this share of the maximum.
    HealViaMaxHpRatio(Fp),
    /// Nodes.ConsumeTrySetHpZeroModifier 3279838 with `_dontConsumeWhenUndeadable`.
    ConsumeTrySetHpZeroModifier,
    /// Nodes.IsConsumerOfTrySetHpZeroModifier 32796BC.
    IsConsumerOfTrySetHpZeroModifier,
    /// Nodes.FinishBuff 31AF574: the buff that runs it ends.
    FinishBuff,
    /// Nodes.IfElse 32E3520 with CheckUnitCurrentMode 32F3D04: whether the unit is in this mode.
    IfMode {
        mode: usize,
        then: Vec<Node>,
        otherwise: Vec<Node>,
    },
    /// [`Self::CreateBuff`] for the owner with `_isDerivedBuff`: the new one ends with the buff that
    /// runs it.
    CreateDerivedBuff(Passive),
    /// Nodes.FinishDerivedBuff 31B0C64.
    FinishDerivedBuff,
    /// Nodes.TriggerAbility 3302554: the ability of the owner that has the name.
    TriggerAbility {
        ability: AbilityId,
        /// `_castDirectly`. Without it the cast is one on the owner as its target.
        directly: bool,
    },
    /// Nodes.ClearAllBuffs 31BFEF8 of all buffs but those with these keys.
    ClearAllBuffs(Arc<[String]>),
    /// Nodes.InterruptCharacterSkill 31D7F24.
    InterruptCharacterSkill,
    /// Nodes.OnRallyPointLikeReborn 3341D80.
    OnRallyPointLikeReborn,
    /// Nodes.ClearCharacterSp 3330C8C.
    ClearCharacterSp,
    /// Nodes.SpShowBuff 31C03B4 chooses what the interface shows, and nothing in a run asks for that.
    SpShowBuff,
    /// Nodes.AOEDamage 322E594: a hit on whomever this finds around the owner.
    AoeDamage(Box<(Selector, Content)>),
}

impl Node {
    /// Its `allowedSource`: 31B1320 for CreateBuff.
    pub fn allowed_source(&self) -> SourceType {
        match self {
            Self::CreateBuff(..)
            | Self::CreateDerivedBuff(_)
            | Self::FinishDerivedBuff
            | Self::ConsumeTrySetHpZeroModifier
            | Self::IsConsumerOfTrySetHpZeroModifier
            | Self::FinishBuff => BUFF,
            _ => ANY,
        }
    }

    /// ActionUtil.CheckExecute 33771BC: whether it may run after a node that has returned `previous`,
    /// by the `executeCondition` of its class (315C9FC, 32E2BA8, 32E3CE8).
    pub fn runs_after(&self, previous: bool) -> bool {
        match self {
            Self::AlwaysNext => true,
            Self::IfNot => !previous,
            _ => previous,
        }
    }
}
