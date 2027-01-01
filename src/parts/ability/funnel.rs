//! The drones of a funnel caster, which hit the same target harder with each shot.
use super::group::children;
use super::passive::Passive;
use super::ranged::{Plain, Ranged};
use crate::engine::ability::AbilityClass;
use crate::engine::{BattleController, Fp, InstanceId, ObjectPtr};
use crate::entity::{AbilityRef, Assignment, Effects, States};

pub(in crate::parts) mod extra;
pub(in crate::parts) mod remote;
pub(in crate::parts) mod whitw2;

/// CammouTrait and MultiFunnelTrait share the scale formula.
#[derive(Debug)]
pub(crate) struct FunnelTrait {
    pub first: f32,
    pub delta: f32,
    pub most: f32,
    pub stacks: i32,
    pub drones: Drones,
}
#[derive(Debug)]
pub(crate) enum Drones {
    Single,
    Multi { volley: bool, by_name: bool },
}
#[derive(Clone, Copy, Default)]
struct Combo {
    count: i32,
    last: Option<ObjectPtr>,
}
/// What the board says and m_mainFunnelData, with m_normalFirstFunnel.
#[derive(Clone, Default)]
struct Streak {
    first: f32,
    delta: f32,
    most: f32,
    multiplier: f32,
    stacks: i32,
    normal: Combo,
    leader: Option<AbilityRef>,
    volley: bool,
}
impl AbilityClass for FunnelTrait {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn init_state(&self, own: &mut States) {
        own.add(Streak::default());
        if matches!(self.drones, Drones::Multi { .. }) {
            own.add(remote::Flights::default());
        }
    }
    /// 30E6C08 clears the single streak; 30F7308 cancels restoration of remote drones.
    fn reset(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.reset(b, a);
        let Drones::Multi { by_name, .. } = self.drones else {
            b.ability_mut(a).own.get_mut::<Streak>().normal = Combo::default();
            return;
        };
        b.stop_all_battle_coroutines(b.ability(a).host);
        let flights = b.ability_mut(a).own.get_mut::<remote::Flights>();
        *flights = remote::Flights::default();
        flights.by_name = by_name;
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
            multiplier: 1.,
            stacks: board.int("max_stack_cnt").unwrap_or(self.stacks),
            volley: matches!(self.drones, Drones::Multi { volley: true, .. }),
            ..Streak::default()
        };
        let own = b.ability_mut(a).own.get_mut::<Streak>();
        let last = own.normal.last;
        let leader = own.leader.take();
        *own = Streak { leader, ..read };
        if matches!(self.drones, Drones::Single) {
            // 30E6890: SetData resets the count, not the last target.
            own.normal.last = last;
        }
    }
}
impl Combo {
    fn advance(
        &mut self,
        b: &BattleController,
        talent: &AbilityRef,
        target: Option<InstanceId>,
        count: bool,
    ) -> f32 {
        let own = b.ability(talent).own.get::<Streak>();
        if self.last.and_then(|last| last.lock(b)) != target {
            self.last = target.map(|id| ObjectPtr::new(b, id));
            self.count = 0;
        } else if self.count >= own.stacks {
            self.count = own.stacks;
        } else if count {
            self.count += 1;
        }
        own.at(self.count)
    }
}
impl Streak {
    fn at(&self, count: i32) -> f32 {
        (self.first + self.delta * count as f32).min(self.most * self.multiplier)
    }
}

/// 30F71C4 / 30F5D58: the new ceiling applies to both streaks at their next hit.
pub(in crate::parts) fn update_max(b: &mut BattleController, a: &AbilityRef, scale: f32) {
    let own = b.ability_mut(a).own.get_mut::<Streak>();
    own.multiplier = scale;
    let count = Fp::from_float((own.most * scale - own.first) / own.delta);
    // MathUtil.CeilToInt 99E9C30 converts to FP before rounding up.
    own.stacks = count
        .as_int()
        .wrapping_add(i32::from(count.raw_value() as u32 != 0));
}

pub(in crate::parts) fn cammou(b: &BattleController, source: InstanceId) -> Option<AbilityRef> {
    b.own_trait_ability(source).filter(|a| {
        let own = &b.ability(a).own;
        own.find::<Streak>().is_some() && own.find::<remote::Flights>().is_none()
    })
}

/// 30E6A70: the same counter follows the target between the normal and remote attacks.
pub(in crate::parts) fn single_scale(
    b: &mut BattleController,
    talent: &AbilityRef,
    target: Option<InstanceId>,
) -> f32 {
    let last = b
        .ability(talent)
        .own
        .get::<Streak>()
        .normal
        .last
        .and_then(|p| p.lock(b));
    let ptr = target.map(|t| ObjectPtr::new(b, t));
    let own = b.ability_mut(talent).own.get_mut::<Streak>();
    if last != target {
        own.normal = Combo {
            last: ptr,
            count: 0,
        };
    } else if (own.normal.count as f32) < own.stacks as f32 {
        own.normal.count += 1;
    }
    own.at(own.normal.count)
}

#[derive(Debug)]
pub(crate) struct Single(pub Ranged<Plain>);
#[derive(Clone, Default)]
struct TraitRef(Option<AbilityRef>);
impl AbilityClass for Single {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.0)
    }
    fn init_state(&self, own: &mut States) {
        self.0.init_state(own);
        own.add(TraitRef::default());
    }
    // 3026C6C
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        id: InstanceId,
        data: &Assignment,
    ) {
        self.0.set_data(b, a, id, data);
        b.ability_mut(a).own.get_mut::<TraitRef>().0 = cammou(b, id);
    }
    // 3026EE8: unlike MultiFunnelNormalAttack, this also outputs an attack.
    fn cast_on_target(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        target: Option<InstanceId>,
        effects: &Effects,
    ) {
        if let Some(talent) = b.ability(a).own.get::<TraitRef>().0.clone() {
            let scale = single_scale(b, &talent, target);
            b.scale_attack(a, Fp::from_float(scale), true);
        }
        self.0.cast_on_target(b, a, target, effects);
    }
}
/// SetNormalAtkScale 30F6504. None without a MultiFunnelTrait.
fn next_scale(
    b: &mut BattleController,
    funnel: &AbilityRef,
    target: Option<InstanceId>,
) -> Option<f32> {
    let a = remote::talent(b, b.ability_owner(funnel))?;
    let own = b.ability_mut(&a).own.get_mut::<Streak>();
    let leads = own.leader.get_or_insert_with(|| funnel.clone()) == funnel;
    let count = leads || !own.volley;
    let mut combo = own.normal;
    let value = combo.advance(b, &a, target, count);
    b.ability_mut(&a).own.get_mut::<Streak>().normal = combo;
    Some(value)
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
            b.scale_attack(a, Fp::from_float(scale), true);
        }
        self.0.cast_on_target(b, a, target, effects);
    }
    /// 302DC10: it is no attack of its own.
    fn gave_damage_or_heal(&self, _: &mut BattleController, _: &AbilityRef) {}
}

/// MultiFunnelsNormalAttack: an attack that sends its funnels at its input target.
#[derive(Debug)]
pub(crate) struct Funnels {
    pub base: super::read::Class,
    /// `_useExtraActiveCntAbility`
    pub extra: bool,
}
#[derive(Clone, Default)]
struct Active {
    /// m_activeCnt: how many of them take part.
    count: usize,
    /// `cnt` + 1 of the assignment.
    given: i32,
    storage: Option<AbilityRef>,
    /// Of a MultiFunnelRemoteAttack.
    remote: bool,
}
fn active(b: &BattleController, a: &AbilityRef) -> Vec<AbilityRef> {
    let mut own = children(b, a);
    own.truncate(b.ability(a).own.get::<Active>().count);
    own
}
/// UpdateActiveCntIfAdded 302F484 and 302E878: only those that are new are attached.
fn update(b: &mut BattleController, a: &AbilityRef) {
    let (own, funnels) = (b.ability(a).own.get::<Active>(), children(b, a));
    let (before, more) = (own.count, extra::count(b, own.storage.as_ref(), a));
    let count = own.given.wrapping_add(more).max(0) as usize;
    let count = count.min(funnels.len());
    b.ability_mut(a).own.get_mut::<Active>().count = count;
    let owner = b.ability_owner(a);
    for funnel in funnels.get(before..count).unwrap_or_default() {
        b.attach_ability(funnel, owner, b.unit(owner).dummy);
    }
}
impl Funnels {
    /// RuntimeAddActiveCnt 302F928.
    fn join(b: &mut BattleController, a: &AbilityRef, more: i32) {
        let owner = b.ability_owner(a);
        for _ in 0..more {
            let next = b.ability(a).own.get::<Active>().count;
            let Some(funnel) = children(b, a).get(next).cloned() else {
                return;
            };
            b.attach_ability(&funnel, owner, b.unit(owner).dummy);
            b.ability_mut(a).own.get_mut::<Active>().count += 1;
        }
    }
}
impl AbilityClass for Funnels {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(self.base.as_ref())
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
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
        self.base.set_data(b, a, owner, data);
        let funnels = children(b, a);
        let given = data.board.int("cnt").unwrap_or(0).saturating_add(1);
        let own = b.ability_mut(a).own.get_mut::<Active>();
        own.given = given;
        own.count = (given.max(0) as usize).min(funnels.len());
        for funnel in &funnels {
            b.give_ability(funnel, owner, data);
        }
    }
    /// 302F108 and 302E3D4
    fn attach(&self, b: &mut BattleController, a: &AbilityRef, owner: InstanceId, dummy: bool) {
        self.base.attach(b, a, owner, dummy);
        for funnel in active(b, a) {
            b.attach_ability(&funnel, owner, dummy);
        }
        if self.extra && b.is_character(owner) && !b.unit(owner).talents.is_empty() {
            let storage = extra::storage(b, owner, true);
            let own = b.ability_mut(a).own.get_mut::<Active>();
            if own.storage.is_none() {
                own.storage = storage;
                update(b, a);
            }
        }
    }
    /// 302F660 and 302EA54
    fn detach(&self, b: &mut BattleController, a: &AbilityRef) {
        self.base.detach(b, a);
        for funnel in active(b, a) {
            if b.ability(&funnel).cast.active {
                b.interrupt_ability(&funnel);
            }
            b.detach_ability(&funnel);
        }
        b.ability_mut(a).own.get_mut::<Active>().storage = None;
    }
    /// 302EF78
    fn cast_on_targets(&self, b: &mut BattleController, a: &AbilityRef, effects: &Effects) -> bool {
        if !self.base.cast_on_targets(b, a, effects) {
            return false;
        }
        for funnel in active(b, a) {
            let target = b.input_target(a);
            b.cast_on(&funnel, target, None, true);
        }
        true
    }
}
