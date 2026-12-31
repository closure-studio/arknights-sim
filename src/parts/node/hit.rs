//! Actions created by ability components, not by the buff node reader.
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{AttackInfo, Snapshot};
use crate::engine::{BattleController, BuffEvent, Fp, InstanceId, Modifier, ObjectPtr};
use crate::entity::{DamageType, Element, HitRef, NORMAL, SPLASH};

/// Ordinary attacks require a type; an attack with separate tile actions may also carry NONE.
pub(crate) trait DamageKind:
    Copy
    + Into<Option<DamageType>>
    + std::fmt::Debug
    + Send
    + Sync
    + std::panic::RefUnwindSafe
    + std::panic::UnwindSafe
    + 'static
{
}
impl DamageKind for DamageType {}
impl DamageKind for Option<DamageType> {}

#[derive(Clone, Debug)]
pub(crate) struct Damage<D = Option<DamageType>> {
    pub state: HitRef,
    pub kind: D,
    pub way: u8,
    pub attack: u8,
    pub dynamic: bool,
    /// ApplyCacheAtkDamageFromProjectile alone has `_transferSource` (30355EC).
    pub cached: Option<bool>,
}
#[derive(Clone, Debug)]
pub(crate) struct Heal {
    pub state: HitRef,
    pub hp_ratio: bool,
    pub continuous: bool,
    pub force_cached: bool,
    pub ignore_free: bool,
}
#[derive(Clone, Debug)]
pub(crate) struct ElementHit {
    pub state: HitRef,
    /// A heal reduces the buildup of all elements.
    pub kind: Option<Element>,
    pub continuous: bool,
}
macro_rules! hit {
    () => {
        fn allowed_source(&self) -> SourceType {
            ALL
        }
        fn prepare_shot(&self, b: &mut BattleController, id: Option<InstanceId>) {
            b.cache_attack(&self.state, id);
        }
    };
}
impl<D: DamageKind> ActionNode for Damage<D> {
    hit!();
    fn damage_hit(&self) -> Option<&HitRef> {
        Some(&self.state)
    }
    /// ApplyDamage 322211C. A live ordinary source wins over the cache. With `_transferSource`
    /// off, the source still hears CalculateCachedProjectileDamage (2BF8A2C).
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(target) = s.target else {
            return false;
        };
        let Some(mut hit) = self.calculate(b, s.source, target, s.main_target) else {
            return false;
        };
        let key = b.hit_state(&self.state).key;
        super::modifier::add_keys(&mut hit, key, b, board);
        b.apply_modifier(target, &mut hit, false)
    }
}
/// CalculateDamageBySource 2BF8654 also calculates an unscaled, sourceless reference hit.
pub(super) fn by_source(
    b: &mut BattleController,
    source: InstanceId,
    target: InstanceId,
    info: AttackInfo,
) -> Modifier {
    let mut bare = AttackInfo {
        atk_scale: Fp::from(1),
        ..info
    };
    let hit = b.damage_by_atk(Some(source), target, info, true);
    b.raise_attack(BuffEvent::BeingCalculateDamage, target, target, &mut bare);
    hit
}

impl<D: DamageKind> Damage<D> {
    pub(crate) fn calculate(
        &self,
        b: &mut BattleController,
        source: Option<InstanceId>,
        target: InstanceId,
        main_target: Option<InstanceId>,
    ) -> Option<Modifier> {
        let state = b.hit_state(&self.state);
        let current = source
            .filter(|_| self.cached.is_none())
            .map(|id| b.unit(id).atk());
        let atk = state.attack(current)?;
        // 32227B8: NONE is not zero damage. A live hit still goes through the formula (2735474).
        let mut info = AttackInfo {
            damage: self.kind.into(),
            origin_atk: atk,
            atk,
            atk_scale: state.scale,
            ..Default::default()
        };
        let mut source = source;
        if let Some(transfer) = self.cached {
            if let Some(id) = source {
                b.raise_attack(
                    BuffEvent::CalculateCachedProjectileDamage,
                    id,
                    target,
                    &mut info,
                );
            }
            if !transfer {
                source = None;
            }
        }
        let mut hit = match (self.cached, source) {
            (None, Some(id)) => by_source(b, id, target, info),
            _ => b.damage_by_atk(source, target, info, false),
        };
        hit.apply_way = self.way;
        hit.flags |= state.flags;
        hit.attack_type = if !self.dynamic {
            self.attack
        } else if main_target == Some(target) {
            NORMAL
        } else {
            SPLASH
        };
        Some(hit)
    }
}
impl ActionNode for Heal {
    hit!();
    /// CalculateHeal 2735C0C has no calculation notifications. `_ignoreHealFree` is force (325DBE4).
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(target) = s.target else {
            return false;
        };
        let state = b.hit_state(&self.state);
        let atk = if self.hp_ratio {
            b.unit(target).max_hp()
        } else {
            let current = s
                .source
                .filter(|_| !self.force_cached)
                .map(|id| b.unit(id).atk());
            let Some(atk) = state.attack(current) else {
                return false;
            };
            atk
        };
        let info = AttackInfo::new(atk, DamageType::Heal, state.scale);
        let value = b.unit(target).calculate(&info, None);
        let mut hit = Modifier::heal(
            value,
            s.source.map(|id| ObjectPtr::new(b, id)),
            ObjectPtr::new(b, target),
        );
        if self.continuous {
            hit.flags |= Modifier::IS_CONTINUOUS;
        }
        b.apply_modifier(target, &mut hit, self.ignore_free)
    }
}
impl ActionNode for ElementHit {
    hit!();
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = s.target else {
            return false;
        };
        let mut state = b.hit_state(&self.state);
        let Some(atk) = state.attack(s.source.map(|id| b.unit(id).atk())) else {
            return false;
        };
        // 32616DC: the entry of the board that runs a heal becomes its scale.
        let ratio = board.filter(|_| self.kind.is_none());
        let ratio = ratio.and_then(|_| b.board(board).number("ep_heal_ratio"));
        if let Some(ratio) = ratio {
            state.scale = Fp::from_float(ratio);
            b.hit_states.get_mut(&self.state).scale = state.scale;
        }
        let value = atk * state.scale;
        let mut hit = match self.kind {
            Some(kind) => b.element_damage(b.unit(id).resisted_element(value), kind, s.source, id),
            None => Modifier::element_heal(
                value,
                s.source.map(|id| ObjectPtr::new(b, id)),
                ObjectPtr::new(b, id),
            ),
        };
        if self.continuous {
            hit.flags |= Modifier::IS_CONTINUOUS;
        }
        b.apply_modifier(id, &mut hit, false)
    }
}
