use super::{BattleController, BuffId, Fp, InstanceId, Modifier, ObjectPtr};
use crate::entity::{AbilityId, DamageType};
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

/// BattleFormula.AttackInfo (cs 273414). Without an attack its values are zero (2782024), and `None` is the
/// DamageType NONE.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct AttackInfo {
    pub damage: Option<DamageType>,
    /// originAtk: the attack before any list has changed it, which only originValue of the hit of a
    /// projectile repeats (2BF8C0C).
    pub origin_atk: Fp,
    pub atk: Fp,
    pub atk_scale: Fp,
    /// atkAddition, which counts only with a scale above zero.
    pub addition: Fp,
}

impl AttackInfo {
    pub fn new(atk: Fp, damage: DamageType, atk_scale: Fp) -> Self {
        Self {
            damage: Some(damage),
            origin_atk: atk,
            atk,
            atk_scale,
            addition: Fp::from(0),
        }
    }
    /// GetFinalAtk 27354B4.
    pub fn final_atk(&self) -> Fp {
        let zero = Fp::from(0);
        let addition = if self.atk_scale.above(zero) {
            self.addition
        } else {
            zero
        };
        (self.atk * self.atk_scale + addition).max(zero)
    }
}

/// The tops of the ten stacks of Context (cs 388446). Those with a UID there are empty once their object
/// is gone; the ability and the main target are plain references.
#[derive(Clone, Default)]
pub(crate) struct Layer {
    pub source: Option<ObjectPtr>,
    pub target: Option<ObjectPtr>,
    pub buff: Option<BuffId>,
    pub ability: Option<AbilityRef>,
    pub modifier: Modifier,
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
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Snapshot {
    pub source: Option<InstanceId>,
    pub target: Option<InstanceId>,
    pub buff: Option<BuffId>,
    pub ability: Option<AbilityRef>,
    pub modifier: Modifier,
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
    ModifierOriginalSource,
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
        let outer = context.top.clone();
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
            ModifierTarget => snapshot.modifier.target?.lock(self),
            ModifierSource => snapshot.modifier.source(self),
            ModifierOriginalSource => snapshot.modifier.original_source?.lock(self),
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
            modifier: top.modifier.clone(),
            projectile: lock(top.projectile),
            tile: top.tile,
            main_target: top.main_target,
            atk_info: top.atk_info,
            main_buff: buff(top.main_buff),
        }
    }
}
