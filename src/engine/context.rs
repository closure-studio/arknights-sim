use super::{BattleController, BuffId, Fp, InstanceId, ObjectPtr};
use crate::entity::{AbilityId, Cancel, DamageType};
use crate::stage::GridPosition;

/// What belongs to the calls that run just now, and not to the battle. A clone of the battle that one of
/// them makes is in none of them.
#[derive(Default)]
pub(crate) struct Call<T>(pub T);

impl<T: Default> Clone for Call<T> {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// An ability of a unit, which stays the same one after its unit has left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AbilityRef {
    /// m_owner, which is no one once the unit is gone (268845C).
    pub owner: ObjectPtr,
    pub ability: AbilityId,
}

/// BattleFormula.AttackInfo (cs 273414). Without an attack its values are zero (2782024).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct AttackInfo {
    pub atk: Fp,
    pub atk_scale: Fp,
}

/// Modifier: a change of a unit that is not written yet.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Modification {
    /// All zero, as without any change (2781F7C): of no one, of the DamageType NONE and of no value, so
    /// cancelled.
    #[default]
    Empty,
    Hp(HpChange),
    ZeroHp(Attempt),
}

impl Modification {
    /// The change of the HP of a unit, if it is one.
    pub fn hit(&self) -> Option<&HpChange> {
        match self {
            Self::Hp(hit) => Some(hit),
            Self::Empty | Self::ZeroHp(_) => None,
        }
    }
    /// `None` is the DamageType NONE, that of an attempt as well (29D258C).
    pub fn damage(&self) -> Option<DamageType> {
        self.hit().map(|hit| hit.damage)
    }
    pub fn is_cancelled(&self) -> bool {
        match self {
            Self::Empty => true,
            Self::Hp(hit) => hit.is_cancelled(),
            Self::ZeroHp(attempt) => attempt.is_cancelled(),
        }
    }
    pub fn value(&self) -> Fp {
        match self {
            Self::Empty => Fp::from(0),
            Self::Hp(hit) => hit.value(),
            Self::ZeroHp(attempt) => attempt.value,
        }
    }
    /// A new `value`, which nodes only make by multiplying the one before: that of [`Self::Empty`] stays
    /// zero.
    pub fn set_value(&mut self, value: Fp) {
        match self {
            Self::Empty => {}
            Self::Hp(hit) => hit.set_value(value),
            Self::ZeroHp(attempt) => attempt.value = value,
        }
    }
}

/// A change of the HP of a unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct HpChange {
    /// `None` is a unit that is no object any more.
    pub source: Option<InstanceId>,
    pub target: InstanceId,
    pub damage: DamageType,
    pub change: Fp,
    pub cancelled: Option<Cancel>,
}

impl HpChange {
    /// Modifier.isCancelled 29CEE7C, which holds for a value of zero as well.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.is_some() || self.change.near(Fp::from(0))
    }
    /// Modifier.value, which is positive for damage too.
    pub fn value(&self) -> Fp {
        match self.damage {
            DamageType::Heal => self.change,
            DamageType::Physical | DamageType::Arts => -self.change,
        }
    }
    pub fn set_value(&mut self, value: Fp) {
        self.change = match self.damage {
            DamageType::Heal => value,
            DamageType::Physical | DamageType::Arts => -value,
        };
    }
}

/// Modifier.NewTrySetHpZero 29D258C: an attempt to leave a unit no HP.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Attempt {
    pub target: InstanceId,
    pub value: Fp,
    /// Whether its deltaType is ADD, which a change that has wrapped brings.
    pub adds: bool,
    /// Whether a node has cancelled it.
    pub cancelled: bool,
    /// realDelta: what it changes the HP by if it is cancelled. Only a node sets it (32799F0).
    pub delta: Fp,
}

impl Attempt {
    pub fn new(target: InstanceId, change: Fp) -> Self {
        let adds = change >= Fp::from(0);
        Self {
            target,
            value: if adds { change } else { -change },
            adds,
            cancelled: false,
            delta: Fp::from(0),
        }
    }
    /// isCancelled 29CEE7C, which holds from the start for a change within the tolerance.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled || self.value.near(Fp::from(0))
    }
    /// finalDelta 29D0010: what it would change the HP by.
    pub fn change(&self) -> Fp {
        let value = self.value.max(Fp::from(0));
        if self.adds { value } else { -value }
    }
}

/// The tops of the ten stacks of Context (cs 388446). Those with a UID there are empty once their object
/// is gone; the ability and the main target are plain references.
#[derive(Clone, Copy, Default)]
pub(crate) struct Layer {
    pub source: Option<ObjectPtr>,
    pub target: Option<ObjectPtr>,
    pub buff: Option<BuffId>,
    pub ability: Option<AbilityRef>,
    pub modifier: Modification,
    pub projectile: Option<ObjectPtr>,
    pub tile: Option<GridPosition>,
    pub main_target: Option<InstanceId>,
    pub atk_info: AttackInfo,
    pub main_buff: Option<BuffId>,
}

/// Context (cs 388446). The values below the tops are with the calls that will restore them.
#[derive(Default)]
pub(crate) struct Context {
    pub top: Layer,
    depth: usize,
    /// Units that were recycled within a layer, whose plain references still find them.
    left: Vec<InstanceId>,
}

/// Context.Snapshot: what the tops of the stacks referred to when a list began. Its nodes change it for
/// each other and never the stacks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Snapshot {
    pub source: Option<InstanceId>,
    pub target: Option<InstanceId>,
    pub buff: Option<BuffId>,
    pub ability: Option<AbilityRef>,
    pub modifier: Modification,
    pub projectile: Option<InstanceId>,
    pub tile: Option<GridPosition>,
    pub main_target: Option<InstanceId>,
    pub atk_info: AttackInfo,
    pub main_buff: Option<BuffId>,
}

/// ActionTargetType (cs 706245): whom a node means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ActionTargetType {
    Target,
    Source,
    BuffSource,
    BuffOwner,
    ModifierTarget,
    ModifierSource,
    MainTarget,
    MainBuffSource,
    ProjectileSource,
    ProjectileTraceTarget,
    AbilityOwner,
}

impl BattleController {
    /// Runs `run` and then `undo`, also if `run` panics.
    pub(crate) fn scoped<R>(
        &mut self,
        run: impl FnOnce(&mut Self) -> R,
        undo: impl FnOnce(&mut Self),
    ) -> R {
        struct Guard<'a, F: FnOnce(&mut BattleController)>(&'a mut BattleController, Option<F>);
        impl<F: FnOnce(&mut BattleController)> Drop for Guard<'_, F> {
            fn drop(&mut self) {
                if let Some(undo) = self.1.take() {
                    undo(self.0);
                }
            }
        }
        let guard = Guard(self, Some(undo));
        run(&mut *guard.0)
    }

    /// Context.BeginChangeGard 27820BC and ChangeGuard.Dispose 2783370: `run` finds every top as it was
    /// but for what `change` sets.
    pub(crate) fn within<R>(
        &mut self,
        change: impl FnOnce(&mut Layer),
        run: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let context = &mut self.context.0;
        let outer = context.top;
        change(&mut context.top);
        context.depth += 1;
        self.scoped(run, move |battle| {
            let context = &mut battle.context.0;
            context.top = outer;
            context.depth -= 1;
            if context.depth == 0 {
                for id in std::mem::take(&mut context.left) {
                    battle.empty_slot(id);
                }
            }
        })
    }

    /// Empties the slot of a unit that is no object any more, once no layer can refer to it.
    pub(super) fn leave_slot(&mut self, id: InstanceId) {
        let context = &mut self.context.0;
        if context.depth > 0 {
            context.left.push(id);
        } else {
            self.empty_slot(id);
        }
    }

    /// Nodes.GetActionTarget 315CB7C. The source of a buff is asked for only now, and can be gone.
    pub(crate) fn action_target(
        &self,
        snapshot: &Snapshot,
        target: ActionTargetType,
    ) -> Option<InstanceId> {
        use ActionTargetType::*;
        let source = |buff: Option<BuffId>| {
            let BuffId { target, uid } = buff?;
            self.any_unit(target)?.buffs.source(uid)?.lock(self)
        };
        match target {
            Target => snapshot.target,
            Source => snapshot.source,
            BuffSource => source(snapshot.buff),
            BuffOwner => Some(snapshot.buff?.target),
            ModifierTarget => match snapshot.modifier {
                Modification::Empty => None,
                Modification::Hp(hit) => Some(hit.target),
                Modification::ZeroHp(attempt) => Some(attempt.target),
            },
            ModifierSource => snapshot.modifier.hit()?.source,
            MainTarget => snapshot.main_target,
            MainBuffSource => source(snapshot.main_buff),
            ProjectileSource => self.shot_ends(snapshot.projectile?).0.lock(self),
            ProjectileTraceTarget => self.shot_ends(snapshot.projectile?).1.lock(self),
            AbilityOwner => snapshot.ability?.owner.lock(self),
        }
    }

    /// [`Self::action_target`] as a Character.
    pub(crate) fn operator(
        &self,
        snapshot: &Snapshot,
        target: ActionTargetType,
    ) -> Option<InstanceId> {
        let id = self.action_target(snapshot, target)?;
        (!self.is_enemy(id)).then_some(id)
    }

    /// Context.TakeSnapshot 2781E24.
    pub(crate) fn snapshot(&self) -> Snapshot {
        let top = &self.context.0.top;
        let lock = |ptr: Option<ObjectPtr>| ptr.and_then(|ptr| ptr.lock(self));
        let buff = |buff: Option<BuffId>| buff.filter(|&buff| self.has_buff(buff));
        Snapshot {
            source: lock(top.source),
            target: lock(top.target),
            buff: buff(top.buff),
            ability: top.ability,
            modifier: top.modifier,
            projectile: lock(top.projectile),
            tile: top.tile,
            main_target: top.main_target,
            atk_info: top.atk_info,
            main_buff: buff(top.main_buff),
        }
    }
}
