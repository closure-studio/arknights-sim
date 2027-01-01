//! Ability components belong to the pooled object. A cast does not own its component.
use crate::engine::ability::{AbilityClass, BehaviourClass, HitState};
use crate::engine::action::ActionList;
use crate::engine::heap::Handle;
use crate::engine::{
    BattleController, Blackboard, BoardRef, BuffId, CoroutineHost, Fp, InstanceId, Listener,
    ObjectPtr, PeriodicTimer, UnitEvent,
};
use crate::engine::{RangeOptions, RangeRef, SelectorRef, TriggerRef};
use crate::entity::{BuffData, RangeId, SelectorId, TriggerId};
use crate::math::Vec2;
use std::any::Any;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

/// DamageType (cs 426126) but for NONE, which an `Option` tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageType {
    Physical = 1,
    Arts = 2,
    Pure = 3,
    Heal = 4,
    Element = 5,
}

impl DamageType {
    pub(crate) fn mask(own: Option<Self>) -> u32 {
        1 << own.map_or(0, |own| own as u32)
    }
}

/// Modifier.SourceAttackType (cs 682700) and SourceApplyWay (cs 1043188).
pub(crate) const NORMAL: u8 = 1;
pub(crate) const SPLASH: u8 = 2;
pub(crate) const BUFF_ATTACK: u8 = 4;
pub(crate) const ADDITION: u8 = 8;
pub(crate) const MELEE: u8 = 1;
pub(crate) const RANGED: u8 = 2;

pub(crate) type AbilityRef = Handle<Ability>;
pub(crate) type HitRef = Handle<HitState>;

/// 29E4D4C, 2688590: compares the saved owner, not its liveness or abilityUniqueId.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AbilityPtr {
    pub ability: AbilityRef,
    owner: ObjectPtr,
}
impl AbilityPtr {
    pub fn new(b: &BattleController, ability: &AbilityRef) -> Self {
        Self {
            ability: ability.clone(),
            owner: b.ability(ability).owner,
        }
    }
    pub fn lock(&self, b: &BattleController) -> Option<&AbilityRef> {
        (b.ability(&self.ability).owner == self.owner).then_some(&self.ability)
    }
}

pub(crate) trait PartState: Any + Send + Sync + UnwindSafe + RefUnwindSafe {
    fn clone_state(&self) -> Box<dyn PartState>;
    fn read(&self) -> &dyn Any;
    fn write(&mut self) -> &mut dyn Any;
}
impl<T: Any + Clone + Send + Sync + UnwindSafe + RefUnwindSafe> PartState for T {
    fn clone_state(&self) -> Box<dyn PartState> {
        Box::new(self.clone())
    }
    fn read(&self) -> &dyn Any {
        self
    }
    fn write(&mut self) -> &mut dyn Any {
        self
    }
}
impl Clone for Box<dyn PartState> {
    fn clone(&self) -> Self {
        (**self).clone_state()
    }
}

#[derive(Clone, Default)]
pub(crate) struct States(Vec<Box<dyn PartState>>);
impl States {
    pub fn add<T: PartState>(&mut self, value: T) {
        self.0.push(Box::new(value));
    }
    pub fn find<T: 'static>(&self) -> Option<&T> {
        self.0.iter().find_map(|s| (**s).read().downcast_ref())
    }
    pub fn get<T: 'static>(&self) -> &T {
        self.find().expect("class owns this state")
    }
    pub fn find_mut<T: 'static>(&mut self) -> Option<&mut T> {
        let mut all = self.0.iter_mut();
        all.find_map(|s| (**s).write().downcast_mut())
    }
    pub fn get_mut<T: 'static>(&mut self) -> &mut T {
        self.find_mut().expect("class owns this state")
    }
}

/// cs 20448. Event 7 can be selected by a counter even without an automatic emitter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AbilityEvent {
    Attached,
    Detached,
    CastStart,
    CastEnd,
    SpellOn,
    SpellEnd,
    AttackFinish,
    CheckPoint,
    Overload,
}
impl AbilityEvent {
    pub const ALL: [Self; 9] = [
        Self::Attached,
        Self::Detached,
        Self::CastStart,
        Self::CastEnd,
        Self::SpellOn,
        Self::SpellEnd,
        Self::AttackFinish,
        Self::CheckPoint,
        Self::Overload,
    ];
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FinishReason {
    Normal,
    Interrupted,
    OwnerDead,
    TargetDead,
    Palsy,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TargetSource {
    None,
    Owner,
    Input,
    Point,
    Grid,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TargetTiming {
    Start,
    Each,
    Lost,
    First,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SpeedTiming {
    Force,
    Start,
    Recover,
}

#[derive(Clone, Debug)]
pub(crate) struct Metadata {
    pub name: Arc<str>,
    pub object_name: Arc<str>,
    pub signal: Option<Arc<str>>,
    pub prefix: Arc<str>,
    pub interrupt_on_detach: bool,
    /// AbilityStandard is the declaring class of _ignoreIfOwnerDead (cs 20337).
    pub standard: bool,
    pub ignore_dead: bool,
    pub passive_on_dummy: bool,
    pub force_harm: bool,
    pub passive: Arc<[Arc<BuffData>]>,
}

/// Keys are local to the prefab graph, not ability instance numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ComponentKey(pub usize);
#[derive(Clone, Debug)]
pub(crate) struct AbilitySpec {
    /// Its path ID, by which an object of the pool knows its component again.
    pub path: i64,
    pub name: &'static str,
    pub class: Arc<dyn AbilityClass>,
    pub meta: Arc<Metadata>,
    pub behaviours: Vec<Arc<dyn BehaviourClass>>,
    pub selector: Option<SelectorId>,
    pub range: Option<RangeId>,
    pub children: Vec<(ComponentKey, Option<TriggerId>)>,
    pub active: bool,
}

#[derive(Clone)]
pub(crate) struct Behaviour {
    pub class: Arc<dyn BehaviourClass>,
    pub own: Box<dyn PartState>,
    pub host: CoroutineHost,
}

/// Ability.FamilyGroup (cs 18870) is assigned by the slot, not the class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Family {
    Attack,
    Combat,
    Skill,
    Talent,
    General,
}

#[derive(Clone)]
pub(crate) struct Assignment {
    pub family: Family,
    pub signal: Option<Arc<str>>,
    pub board: Arc<Blackboard>,
    pub range: RangeOptions,
}
#[derive(Clone)]
pub(crate) struct Dynamic {
    pub name: Arc<str>,
    pub alias: Option<Arc<str>>,
    pub data: Assignment,
    pub ability: AbilityRef,
}
#[derive(Clone)]
pub(crate) struct Mode {
    pub general_range: RangeOptions,
    pub combat: Option<AbilityRef>,
    pub attack: Option<AbilityRef>,
    pub trigger: Option<TriggerRef>,
    pub generals: Vec<AbilityRef>,
    pub dynamics: Vec<Dynamic>,
    pub animations: Arc<[super::AnimationHook]>,
}
impl Mode {
    /// UnitMode.Active 2BCBDC4. A single component in two slots is attached only once.
    pub fn ordered(&self) -> impl Iterator<Item = &AbilityRef> {
        self.generals
            .iter()
            .chain(&self.combat)
            .chain(&self.attack)
            .chain(self.dynamics.iter().map(|d| &d.ability))
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Registrant {
    Skill,
    Talent(usize),
}

#[derive(Clone)]
pub(crate) struct Replaced {
    pub by: Registrant,
    pub cancel_on_miss: bool,
    pub ability: AbilityRef,
    pub trigger: Option<TriggerRef>,
}

pub(crate) type Started =
    Arc<dyn Fn(&mut BattleController, &AbilityRef) + Send + Sync + UnwindSafe + RefUnwindSafe>;
pub(crate) type Finished = Arc<
    dyn Fn(&mut BattleController, &AbilityRef, FinishReason, bool)
        + Send
        + Sync
        + UnwindSafe
        + RefUnwindSafe,
>;

#[derive(Clone, Default)]
pub(crate) struct Cast {
    pub active: bool,
    pub frame: u32,
    pub first: bool,
    pub input: Option<ObjectPtr>,
    pub point: Vec2,
    pub targets: Vec<ObjectPtr>,
    pub tiles: Vec<crate::stage::GridPosition>,
    pub spells: i32,
    pub predelay: bool,
    pub attack_finished: bool,
    pub reason: Option<FinishReason>,
    pub once: Option<Finished>,
    pub started: Fp,
    pub duration: Fp,
    pub attack_events: u32,
    pub attack_listener: Option<Listener>,
}

#[derive(Clone)]
pub(crate) struct Ability {
    pub path: i64,
    pub name: &'static str,
    pub class: Arc<dyn AbilityClass>,
    pub own: States,
    pub meta: Arc<Metadata>,
    pub validators: crate::engine::Checks,
    pub behaviours: Vec<Behaviour>,
    pub owner: ObjectPtr,
    pub serial: u32,
    pub prd_key: Option<crate::engine::PrdKey>,
    pub family: Family,
    pub signal: Option<Arc<str>>,
    pub speed: f32,
    pub board: BoardRef,
    pub range: RangeOptions,
    pub selector: Option<SelectorRef>,
    pub collider: Option<RangeRef>,
    pub children: Vec<(AbilityRef, Option<TriggerRef>)>,
    pub host: CoroutineHost,
    pub attached: bool,
    pub cooldown: PeriodicTimer,
    pub cast: Cast,
    pub missed: bool,
    pub harms: bool,
    pub purpose: u8,
    pub passives: Vec<BuffId>,
    pub subscriptions: Vec<(UnitEvent, Listener)>,
    pub on_start: Option<Started>,
    pub on_finish: Option<Finished>,
}

impl Ability {
    /// 3255744: a standard ability can have an empty list; never reacquire or deduplicate it.
    pub(crate) fn locked_targets(&self) -> Option<&[ObjectPtr]> {
        self.meta.standard.then_some(&self.cast.targets)
    }
}

pub(crate) type ApplyAttachment = Arc<
    dyn Fn(
            &mut BattleController,
            &AbilityRef,
            InstanceId,
            Option<InstanceId>,
            Option<&AbilityPtr>,
            &BoardRef,
        ) + Send
        + Sync
        + UnwindSafe
        + RefUnwindSafe,
>;

#[derive(Clone)]
pub(crate) struct Attachment {
    pub families: u32,
    pub by: AbilityRef,
    pub behaviour: Option<usize>,
    pub apply: ApplyAttachment,
}

/// 27BBBE8, 29E459C: the spell or shot retains the family list, not a copy of its entries.
pub(crate) type Attachments = Option<(ObjectPtr, Family)>;

#[derive(Clone, Default)]
pub(crate) struct Effects {
    pub buffs: Arc<[Arc<BuffData>]>,
    pub attachments: Attachments,
    pub actions: Option<ActionList>,
}
