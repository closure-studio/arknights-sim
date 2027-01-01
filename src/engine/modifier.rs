use std::sync::{Arc, Mutex};

use super::context::AttackInfo;
use super::{BattleController, Fp, InstanceId, ObjectPtr};
use crate::entity::{DamageType, ELEMENTS, Element};

/// Modifier.TargetType (cs 682692): what a modifier changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TargetType {
    #[default]
    Hp = 0,
    Sp = 1,
    Cost = 2,
    CharacterLimit = 3,
    LifePoint = 4,
    /// The elements, which recover from a break.
    Ep = 5,
    MaxCost = 6,
    /// Only the argument of ON_BEFORE_TRY_SET_HP_ZERO.
    TrySetHpZero = 8,
}

/// Modifier.DeltaType (cs 682675).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DeltaType {
    #[default]
    Cancelled,
    Add,
    Minus,
}

/// Modifier.CancelReason (cs 682705).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CancelReason {
    #[default]
    None = 0,
    Unhurtable = 1,
    Miss = 2,
    Blocked = 3,
    BlockedWithDamageNumber = 4,
    Interrupt = 5,
    HitFailed = 6,
    MinusHealth = 7,
}

/// Modifier.customKeys, a list by reference.
#[derive(Clone, Debug, Default)]
struct CustomKeys(Option<Arc<Mutex<Vec<String>>>>);

/// Whether they are the same list.
impl PartialEq for CustomKeys {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Some(own), Some(other)) => Arc::ptr_eq(own, other),
            (own, other) => own.is_none() && other.is_none(),
        }
    }
}

/// Modifier (cs 682524): a change of a value that is not written yet. All zero, as without any (2781F7C),
/// it is one of the HP, of no one and cancelled.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Modifier {
    target_type: TargetType,
    delta: DeltaType,
    /// `None` is the DamageType NONE.
    pub(crate) attack_type: u8,
    pub(crate) apply_way: u8,
    pub(crate) damage: Option<DamageType>,
    /// `None` is the ElementType NONE.
    pub(crate) element: Option<Element>,
    pub(crate) source: Option<ObjectPtr>,
    pub(crate) target: Option<ObjectPtr>,
    pub(crate) original_source: Option<ObjectPtr>,
    value: Fp,
    origin_atk: Fp,
    /// What it has changed, or what an attempt to leave no HP is to change once it is cancelled (32799F0).
    pub(crate) player_side: super::PlayerSide,
    pub(crate) real_delta: Fp,
    /// sharedFlagMask.
    pub(crate) flags: u32,
    /// ignoreCancelReasonMask, by the [`CancelReason`].
    pub(crate) ignore_cancel: u32,
    /// ignoreMissFlag, by the [`DamageType`].
    pub(crate) ignore_miss: u32,
    /// Whether it brings no SP for being hit.
    pub(crate) ignore_for_sp: bool,
    reason: CancelReason,
    keys: CustomKeys,
}

impl Modifier {
    pub(crate) const IS_CONTINUOUS: u32 = 1;
    pub(crate) const FORCE_NOT_TO_DISPLAY_SP: u32 = 1 << 2;
    pub(crate) const DAMAGE_IS_UNDEADABLE_THIS_TIME: u32 = 1 << 3;
    pub(crate) const SKIP_MODIFIER_EVENT: u32 = 1 << 7;
    pub(crate) const DAMAGE_CAN_HURT_SLEEPING_ENTITY: u32 = 1 << 8;
    pub(crate) const REACH_EXIT: u32 = 1 << 9;
    pub(crate) const HEAL_CAN_GENERAL_SHIELD: u32 = 1 << 10;
    pub(crate) const ALLOW_ADD_TEMP_LIFE_POINT: u32 = 1 << 12;
    pub(crate) const IS_ENVIRONMENT_ELEMENT_DAMAGE: u32 = 1 << 14;
    pub(crate) const SKIP_MODIFIER_CONSIDER_UNHURTABLE: u32 = 1 << 15;
    pub(crate) const IS_NOT_CHANGEABLE_VALUE_MODIFIER: u32 = 1 << 16;

    /// The constructor 29D1414.
    fn new(
        target_type: TargetType,
        delta: DeltaType,
        value: Fp,
        source: Option<ObjectPtr>,
        target: Option<ObjectPtr>,
    ) -> Self {
        Self {
            target_type,
            delta,
            value,
            source,
            target,
            origin_atk: value,
            ..Self::default()
        }
    }
    /// The same with the sign of `change` as its direction, as NewHp 29D1B54 does it.
    fn signed(
        target_type: TargetType,
        change: Fp,
        source: Option<ObjectPtr>,
        target: Option<ObjectPtr>,
    ) -> Self {
        let (delta, value) = if change >= Fp::from(0) {
            (DeltaType::Add, change)
        } else {
            (DeltaType::Minus, -change)
        };
        Self::new(target_type, delta, value, source, target)
    }
    /// NewDamageModifierAfterCalculate 29D1508: the `value` that the attack of `info` comes to.
    pub(crate) fn damage(
        value: Fp,
        info: &AttackInfo,
        source: Option<ObjectPtr>,
        target: ObjectPtr,
    ) -> Self {
        Self {
            damage: info.damage,
            origin_atk: info.final_atk(),
            ..Self::new(
                TargetType::Hp,
                DeltaType::Minus,
                value,
                source,
                Some(target),
            )
        }
    }
    /// NewHeal 29D18F4.
    pub(crate) fn heal(value: Fp, source: Option<ObjectPtr>, target: ObjectPtr) -> Self {
        Self {
            damage: Some(DamageType::Heal),
            ..Self::new(TargetType::Hp, DeltaType::Add, value, source, Some(target))
        }
    }
    /// NewElementDamageModifierAfterCalculate 29D17B8, but for its last question.
    pub(crate) fn element_damage(
        value: Fp,
        element: Element,
        source: Option<ObjectPtr>,
        target: ObjectPtr,
    ) -> Self {
        let (kind, minus) = (TargetType::Ep, DeltaType::Minus);
        Self {
            element: Some(element),
            ..Self::new(kind, minus, value, source, Some(target))
        }
    }
    /// NewElementHeal 29D1A24.
    pub(crate) fn element_heal(value: Fp, source: Option<ObjectPtr>, target: ObjectPtr) -> Self {
        let (kind, add) = (TargetType::Ep, DeltaType::Add);
        Self::new(kind, add, value, source, Some(target))
    }
    pub(crate) fn hp(change: Fp, unit: ObjectPtr) -> Self {
        Self::signed(TargetType::Hp, change, Some(unit), Some(unit))
    }
    /// NewSp 29D1CC8.
    pub(crate) fn sp(change: Fp, source: Option<ObjectPtr>, target: ObjectPtr) -> Self {
        Self::signed(TargetType::Sp, change, source, Some(target))
    }
    /// NewCost 29D1E3C, NewMaxCost 29D1FB0, NewCharacterLimitDelta 29D2298 and NewLifePointDelta 29D2404, of what
    /// has no unit.
    pub(crate) fn global(target: TargetType, change: i32, source: Option<ObjectPtr>) -> Self {
        Self::signed(target, Fp::from(change), source, None)
    }
    /// NewTrySetHpZero 29D258C: an attempt of `unit` to leave itself no HP, which has no target (29D26FC).
    pub(crate) fn zero_hp(change: Fp, unit: ObjectPtr) -> Self {
        Self::signed(TargetType::TrySetHpZero, change, Some(unit), None)
    }

    pub fn target_type(&self) -> TargetType {
        self.target_type
    }
    /// isCancelled 29CEE7C, which holds for a value of zero as well.
    pub fn is_cancelled(&self) -> bool {
        self.delta == DeltaType::Cancelled || self.value.near(Fp::from(0))
    }
    pub(crate) fn effective_delta(&self) -> DeltaType {
        if self.is_cancelled() {
            DeltaType::Cancelled
        } else {
            self.delta
        }
    }
    /// The reason of the first [`Self::cancel`], which a value of zero has not.
    pub fn cancel_reason(&self) -> CancelReason {
        self.reason
    }
    /// isDamage 29CF1B4.
    pub fn is_damage(&self) -> bool {
        self.target_type == TargetType::Hp
            && self.damage.is_some_and(|damage| damage != DamageType::Heal)
    }
    /// isHeal 29CF334.
    pub fn is_heal(&self) -> bool {
        self.damage == Some(DamageType::Heal)
    }
    /// isElementDamage 29CF3E0.
    pub(crate) fn is_element_damage(&self) -> bool {
        self.target_type == TargetType::Ep && self.delta == DeltaType::Minus
    }
    /// isElementHeal 29CF4B4: ADD counts even when the value is zero.
    pub(crate) fn is_element_heal(&self) -> bool {
        self.target_type == TargetType::Ep && self.delta == DeltaType::Add
    }
    /// The elements that it changes: each, if it adds (27C26A8, 27C28D8-8FC).
    pub(crate) fn elements(&self) -> Vec<Element> {
        if self.is_element_heal() {
            ELEMENTS.into()
        } else {
            self.element.into_iter().collect()
        }
    }
    /// The amount, without its direction.
    pub fn value(&self) -> Fp {
        self.value
    }
    /// set_value 29D0068.
    pub fn set_value(&mut self, value: Fp) {
        if !self.has(Self::IS_NOT_CHANGEABLE_VALUE_MODIFIER) {
            self.value = value;
        }
    }
    /// originAtk: the final attack behind a damage, and for anything else the value that it began with.
    pub fn origin_atk(&self) -> Fp {
        self.origin_atk
    }
    /// finalDelta 29CFED4: what it is to change. A value that has wrapped below zero changes nothing.
    pub fn final_delta(&self) -> Fp {
        let value = self.value.max(Fp::from(0));
        match self.delta {
            DeltaType::Cancelled => Fp::from(0),
            DeltaType::Add => value,
            DeltaType::Minus => -value,
        }
    }
    /// CheckIgnoreCancel 29D040C.
    pub(crate) fn ignores(&self, reason: CancelReason) -> bool {
        let miss =
            reason == CancelReason::Miss && self.ignore_miss & DamageType::mask(self.damage) != 0;
        miss || self.ignore_cancel & (1 << reason as u32) != 0
    }
    /// Cancel 29D0300. Returns whether this has cancelled it: neither one that is so already nor one that
    /// ignores the `reason` takes it.
    pub fn cancel(&mut self, reason: CancelReason) -> bool {
        if self.is_cancelled() || self.ignores(reason) {
            return false;
        }
        (self.delta, self.reason) = (DeltaType::Cancelled, reason);
        true
    }
    /// CheckSharedFlag 29D0124.
    pub(crate) fn has(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }
    /// AddCustomKey 29D0B88. Every copy of the modifier finds the key, unless it had no list before.
    pub(crate) fn add_key(&mut self, key: &str) {
        let keys = self.keys.0.get_or_insert_default();
        let mut keys = keys.lock().expect("nobody panics with the list");
        if !keys.iter().any(|own| own == key) {
            keys.push(key.to_owned());
        }
    }
    /// CheckCustomKey 29D0F90.
    pub(crate) fn has_key(&self, key: &str) -> bool {
        let keys = self.keys.0.as_ref();
        let keys = keys.map(|keys| keys.lock().expect("nobody panics with the list"));
        keys.is_some_and(|keys| keys.iter().any(|own| own == key))
    }
    /// get_source 29CF588.
    pub(crate) fn source(&self, battle: &BattleController) -> Option<InstanceId> {
        self.source?.lock(battle)
    }
}
