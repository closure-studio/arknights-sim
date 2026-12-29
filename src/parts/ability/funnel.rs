//! The drones of a funnel caster, which hit the same target harder with each shot.
use super::group::children;
use super::passive::Passive;
use super::ranged::{Plain, Ranged};
use crate::engine::ability::AbilityClass;
use crate::engine::projectile::Scaling;
use crate::engine::{BattleController, Fp, InstanceId, ObjectPtr};
use crate::entity::{AbilityRef, Assignment, Effects, States};

/// MultiFunnelTrait: how hard the funnels of its owner hit.
#[derive(Debug)]
pub(crate) struct FunnelTrait {
    pub first: f32,
    pub delta: f32,
    pub most: f32,
    pub stacks: i32,
    /// `_normalAttackMultiFunnelsButSingleAbility`: only the first funnel counts the volleys.
    pub volley: bool,
}
/// What the board says and m_mainFunnelData, with m_normalFirstFunnel.
#[derive(Clone, Default)]
struct Streak {
    first: f32,
    delta: f32,
    most: f32,
    stacks: i32,
    count: i32,
    last: Option<ObjectPtr>,
    leader: Option<AbilityRef>,
    volley: bool,
}
impl AbilityClass for FunnelTrait {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn init_state(&self, own: &mut States) {
        own.add(Streak::default());
    }
    /// 30F5DD8. Neither this nor Reset 30F7308 forgets who the first funnel is.
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        Passive.set_data(b, a, owner, data);
        let board = b.board(Some(&b.ability(a).board));
        let number = |key, default| board.number(key).unwrap_or(default);
        let read = Streak {
            first: number("init_atk_scale", self.first),
            delta: number("delta_atk_scale", self.delta),
            most: number("max_atk_scale", self.most),
            stacks: board.int("max_stack_cnt").unwrap_or(self.stacks),
            volley: self.volley,
            ..Streak::default()
        };
        let own = b.ability_mut(a).own.get_mut::<Streak>();
        let leader = own.leader.take();
        *own = Streak { leader, ..read };
    }
}
/// SetNormalAtkScale 30F6504. None without a MultiFunnelTrait.
fn next_scale(
    b: &mut BattleController,
    funnel: &AbilityRef,
    target: Option<InstanceId>,
) -> Option<f32> {
    let a = b.own_trait_ability(b.ability_owner(funnel))?;
    let last = b.ability(&a).own.find::<Streak>()?.last;
    let same = last.and_then(|last| last.lock(b)) == target;
    let next = target.map(|id| ObjectPtr::new(b, id));
    let own = b.ability_mut(&a).own.get_mut::<Streak>();
    let leads = own.leader.get_or_insert_with(|| funnel.clone()) == funnel;
    if !same {
        (own.last, own.count) = (next, 0);
    } else if own.count >= own.stacks {
        own.count = own.stacks;
    } else if leads || !own.volley {
        own.count += 1;
    }
    Some((own.first + own.delta * own.count as f32).min(own.most))
}

/// MultiFunnelNormalAttack
#[derive(Debug)]
pub(crate) struct Funnel(pub Ranged<Plain>);
impl AbilityClass for Funnel {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.0)
    }
    /// 302DAB0
    fn cast_on_target(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        target: Option<InstanceId>,
        effects: &Effects,
    ) {
        if let Some(scale) = next_scale(b, a, target) {
            let how = Scaling {
                overwrite: true,
                ..Scaling::default()
            };
            b.scale_shot(a, Fp::from_float(scale), how);
        }
        self.0.cast_on_target(b, a, target, effects);
    }
    /// 302DC10: it is no attack of its own.
    fn gave_damage_or_heal(&self, _: &mut BattleController, _: &AbilityRef) {}
}

/// MultiFunnelsNormalAttack: an attack that sends its funnels at its input target.
#[derive(Debug)]
pub(crate) struct Funnels(pub Ranged<Plain>);
/// m_activeCnt: how many of them take part.
#[derive(Clone, Copy, Default)]
struct Active(usize);
fn active(b: &BattleController, a: &AbilityRef) -> Vec<AbilityRef> {
    let mut own = children(b, a);
    own.truncate(b.ability(a).own.get::<Active>().0);
    own
}
impl AbilityClass for Funnels {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.0)
    }
    fn init_state(&self, own: &mut States) {
        self.0.init_state(own);
        own.add(Active::default());
    }
    /// 302F7AC asks the board of the assignment, not the one of the ability.
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        self.0.set_data(b, a, owner, data);
        let own = children(b, a);
        let count = data.board.int("cnt").unwrap_or(0).saturating_add(1);
        let count = (count.max(0) as usize).min(own.len());
        *b.ability_mut(a).own.get_mut() = Active(count);
        for funnel in &own {
            b.give_ability(funnel, owner, data);
        }
    }
    /// 302F108
    fn attach(&self, b: &mut BattleController, a: &AbilityRef, owner: InstanceId, dummy: bool) {
        self.0.attach(b, a, owner, dummy);
        for funnel in active(b, a) {
            b.attach_ability(&funnel, owner, dummy);
        }
    }
    /// 302F660
    fn detach(&self, b: &mut BattleController, a: &AbilityRef) {
        self.0.detach(b, a);
        for funnel in active(b, a) {
            if b.ability(&funnel).cast.active {
                b.interrupt_ability(&funnel);
            }
            b.detach_ability(&funnel);
        }
    }
    /// 302EF78
    fn cast_on_targets(&self, b: &mut BattleController, a: &AbilityRef, effects: &Effects) -> bool {
        if !self.0.cast_on_targets(b, a, effects) {
            return false;
        }
        for funnel in active(b, a) {
            let target = b.input_target(a);
            b.cast_on(&funnel, target, None, true);
        }
        true
    }
}
