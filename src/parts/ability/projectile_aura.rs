//! Abilities whose targets are projectiles: ProjectileAuraAbility (cs 795371) with its behaviours, and
//! EliminateProjectileAbility (cs 473522).
use super::passive::Passive;
use crate::engine::ability::{AbilityClass, Animated, BehaviourClass, BuffList};
use crate::engine::action::ActionList;
use crate::engine::{BattleController, BuffId, Fp, InstanceId, ObjectPtr};
use crate::entity::{
    AbilityEvent, AbilityRef, Assignment, Effects, PartState, States, TargetSource,
};

/// ProjectileValidator (2B52058).
#[derive(Clone, Debug)]
pub(crate) struct Check {
    pub graphic_exclude: bool,
    pub side: u8,
    pub kind: Option<u8>,
    pub keys: Vec<String>,
    pub own_only: bool,
}
#[derive(Debug)]
pub(crate) struct ProjectileAura(pub Check);
#[derive(Clone, Default)]
struct Within {
    /// m_targetSideMask, from the side that the owner had then.
    sides: u8,
    shots: Vec<ObjectPtr>,
}
fn within<'a>(b: &'a mut BattleController, a: &AbilityRef) -> &'a mut Within {
    b.ability_mut(a).own.get_mut()
}
impl ProjectileAura {
    /// VerifyTarget 2B51F5C.
    fn takes(&self, b: &BattleController, a: &AbilityRef, id: InstanceId) -> bool {
        let (check, shot) = (&self.0, b.shot(id));
        let (side, sides) = (shot.side.bit(), b.ability(a).own.get::<Within>().sides);
        !(check.graphic_exclude && shot.only_graphic)
            && check.kind.is_none_or(|kind| kind == shot.data.base.kind)
            && side & sides == side
            && (check.keys.is_empty() || check.keys.iter().any(|key| **key == *shot.data.key))
            && (!check.own_only || shot.source == b.ability(a).owner)
    }
    fn tell(b: &mut BattleController, a: &AbilityRef, id: InstanceId, entered: bool) {
        b.behaviours(a, |b, class, i| class.projectile(b, a, i, id, entered));
    }
}
impl AbilityClass for ProjectileAura {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn init_state(&self, own: &mut States) {
        own.add(Within::default());
    }
    /// 308AB20.
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        Passive.set_data(b, a, owner, data);
        let range = b.ability(a).collider.clone().expect("an aura has a range");
        b.reset_range(&range, &data.range, &b.targeting(a).board);
        let sides = b.unit(owner).side.convert(self.0.side);
        *within(b, a) = Within {
            sides,
            shots: Vec::new(),
        };
    }
    fn reset(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.reset(b, a);
        within(b, a).shots.clear();
    }
    /// 308B648: it asks every projectile each time, and forgets those that are gone.
    fn tick_ability(&self, b: &mut BattleController, a: &AbilityRef, dt: Fp) {
        Passive.tick_ability(b, a, dt);
        let range = b.ability(a).collider.clone().expect("an aura has a range");
        for ptr in b.enumerate_shots() {
            let Some(id) = ptr.lock(b).filter(|&id| self.takes(b, a, id)) else {
                continue;
            };
            let [x, y, _] = b.shot(id).position;
            let (enters, known) = (
                b.range_holds(&range, (x, y)),
                within(b, a).shots.contains(&ptr),
            );
            if enters == known {
                continue;
            }
            Self::tell(b, a, id, enters);
            match enters {
                true => within(b, a).shots.push(ptr),
                false => within(b, a).shots.retain(|own| *own != ptr),
            }
        }
        let mut shots = std::mem::take(&mut within(b, a).shots);
        shots.retain(|ptr| ptr.lock(b).is_some());
        within(b, a).shots = shots;
        b.behaviours(a, |battle, _, index| {
            let state = battle.ability(a).behaviours[index].own.as_ref().read();
            let (grants, exits) = (state.is::<AuraGrants>(), state.is::<Exits>());
            if grants {
                AuraGrants::tick(battle, a, index);
            }
            if exits {
                Exits::tick(battle, a, index);
            }
        });
    }
    /// 308B110.
    fn detach(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.detach(b, a);
        for ptr in std::mem::take(&mut within(b, a).shots) {
            if let Some(id) = ptr.lock(b) {
                Self::tell(b, a, id, false);
            }
        }
    }
}

#[derive(Debug)]
pub(super) struct AuraBuff(pub BuffList);

#[derive(Clone)]
struct AuraGrants {
    buffs: BuffList,
    ids: Vec<BuffId>,
}

impl BehaviourClass for AuraBuff {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(AuraGrants {
            buffs: self.0.clone(),
            ids: Vec::new(),
        })
    }
}

impl AuraGrants {
    /// 308B7F4 invokes 313CB04 (slot 16), not the earlier standard tick (slot 13).
    fn tick(battle: &mut BattleController, ability: &AbilityRef, index: usize) {
        let grants = battle.behaviour::<Self>(ability, index);
        if !battle.ability(ability).own.get::<Within>().shots.is_empty() && grants.ids.is_empty() {
            let Some(owner) = battle.ability(ability).owner.lock(battle) else {
                return;
            };
            for data in grants.buffs.clone().iter() {
                if let Some(id) = battle.give_ability_buff(ability, owner, data) {
                    battle.behaviour_mut::<Self>(ability, index).ids.push(id);
                }
            }
        }
        if within(battle, ability).shots.is_empty()
            && battle.ability(ability).owner.lock(battle).is_some()
        {
            for slot in 0..battle.behaviour::<Self>(ability, index).ids.len() {
                let id = battle.behaviour::<Self>(ability, index).ids[slot];
                battle.remove_buff(id);
            }
            battle.behaviour_mut::<Self>(ability, index).ids.clear();
        }
    }
}

/// ProjectileMoveScaleBehaviour (cs 795706).
#[derive(Debug)]
pub(crate) struct MoveScale(pub f32);
#[derive(Clone, Copy, Default)]
struct Factor(Fp);
impl BehaviourClass for MoveScale {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Factor::default())
    }
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        let factor = b.fp(Some(&b.ability(a).board), "projectile_move_scale", self.0);
        b.behaviour_mut::<Factor>(a, i).0 = factor;
    }
    fn projectile(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        i: usize,
        id: InstanceId,
        entered: bool,
    ) {
        let factor = b.behaviour::<Factor>(a, i).0;
        if factor.near(Fp::from(1)) {
            return;
        }
        if entered {
            b.add_move_scale(id, factor);
        } else {
            b.remove_move_scale(id, factor);
        }
    }
}

/// ProjectileProbElimateBehaviour (cs 795729).
#[derive(Debug)]
pub(crate) struct ProbEliminate {
    pub on_enter: bool,
}
impl BehaviourClass for ProbEliminate {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Factor::default())
    }
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        let chance = b.fp(Some(&b.ability(a).board), "prob", 1.);
        b.behaviour_mut::<Factor>(a, i).0 = chance;
    }
    /// 31475DC, 3147978: one that nothing can eliminate draws nothing.
    fn projectile(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        i: usize,
        id: InstanceId,
        entered: bool,
    ) {
        let chance = b.behaviour::<Factor>(a, i).0.as_float();
        if entered == self.on_enter && b.shot(id).eliminatable && b.dice(chance) {
            b.eliminate(id);
        }
    }
}

/// ElimateProjectileByExitRangeTime (cs 473490).
#[derive(Debug)]
pub(crate) struct ExitEliminate {
    /// `_keepAliveIfContainsTraceTarget`.
    pub keeps_tracing: bool,
}
#[derive(Clone, Default)]
struct Exits {
    keeps_tracing: bool,
    delay: Fp,
    /// m_projectileExitTime: a Dictionary fills the slot that was freed last, and goes by its slots.
    times: Vec<Option<(ObjectPtr, Fp)>>,
    free: Vec<usize>,
}
impl Exits {
    fn clear(&mut self) {
        self.times.clear();
        self.free.clear();
    }
    fn remove(&mut self, shot: ObjectPtr) {
        let known = |slot: &Option<(ObjectPtr, Fp)>| slot.is_some_and(|(own, _)| own == shot);
        if let Some(i) = self.times.iter().position(known) {
            self.times[i] = None;
            self.free.push(i);
        }
    }
    fn add(&mut self, shot: ObjectPtr, time: Fp) {
        match self.free.pop() {
            Some(i) => self.times[i] = Some((shot, time)),
            None => self.times.push(Some((shot, time))),
        }
    }
    /// 3140B80 is the tick of an aura (slot 16), after it has looked for its projectiles.
    fn tick(b: &mut BattleController, a: &AbilityRef, i: usize) {
        let now = b.user_fixed_play_time().0;
        let own = b.behaviour::<Self>(a, i);
        let (keeps, delay) = (own.keeps_tracing, own.delay);
        let mut late = Vec::new();
        for slot in 0..own.times.len() {
            let Some((ptr, time)) = b.behaviour::<Self>(a, i).times[slot] else {
                continue;
            };
            let Some(id) = ptr.lock(b) else {
                continue;
            };
            let kept = keeps && b.shot_target(id).is_some_and(|target| b.alive(target));
            if kept {
                b.behaviour_mut::<Self>(a, i).times[slot] = Some((ptr, now));
            }
            let time = if kept { now } else { time };
            if !b.shot(id).stopped && (now - time).above(delay) {
                late.push((ptr, id));
            }
        }
        for &(_, id) in &late {
            b.eliminate(id);
        }
        for (ptr, _) in late {
            b.behaviour_mut::<Self>(a, i).remove(ptr);
        }
    }
}
impl BehaviourClass for ExitEliminate {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Exits {
            keeps_tracing: self.keeps_tracing,
            ..Exits::default()
        })
    }
    /// 3140A30.
    fn set_data(&self, b: &mut BattleController, a: &AbilityRef, i: usize) {
        let delay = b.fp(Some(&b.ability(a).board), "delay", 1.);
        let own = b.behaviour_mut::<Exits>(a, i);
        own.clear();
        own.delay = delay;
    }
    /// 3141A5C.
    fn event(&self, b: &mut BattleController, a: &AbilityRef, i: usize, event: AbilityEvent) {
        if matches!(event, AbilityEvent::Attached | AbilityEvent::Detached) {
            b.behaviour_mut::<Exits>(a, i).clear();
        }
    }
    /// 3141740, 3141878.
    fn projectile(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        i: usize,
        id: InstanceId,
        entered: bool,
    ) {
        let (shot, now) = (ObjectPtr::new(b, id), b.user_fixed_play_time().0);
        let own = b.behaviour_mut::<Exits>(a, i);
        own.remove(shot);
        if !entered {
            own.add(shot, now);
        }
    }
}

/// EliminateProjectileAbility on CastOnProjectileAbility (cs 333063), which has no other class.
#[derive(Debug)]
pub(crate) struct Eliminate(pub Animated);
#[derive(Clone, Default)]
struct Caught(Vec<ObjectPtr>);
impl AbilityClass for Eliminate {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.0)
    }
    fn init_state(&self, own: &mut States) {
        self.0.init_state(own);
        own.add(Caught::default());
    }
    fn event_actions(
        &self,
        _: &BattleController,
        _: &AbilityRef,
        _: AbilityEvent,
    ) -> Option<ActionList> {
        None
    }
    /// 303F834. The place that it searches around says nothing to the one selector that finds projectiles.
    fn update_targets(&self, b: &mut BattleController, a: &AbilityRef, refresh: bool) -> bool {
        let input = b.input_target(a);
        if let Some(input) = input.filter(|_| refresh) {
            let [x, y, _] = b.root_position(input);
            b.ability_mut(a).cast.point = (x, y);
        }
        let source = b.target_source(a);
        if source == TargetSource::None {
            b.ability_mut(a).own.get_mut::<Caught>().0.clear();
            return true;
        }
        let searches = source != TargetSource::Input || input.is_some();
        let selector = b.ability_selector(a).filter(|_| searches);
        let found = selector.map(|selector| b.find_projectiles(&selector));
        let found = found.unwrap_or_default();
        let any = !found.is_empty();
        b.ability_mut(a).own.get_mut::<Caught>().0 = found;
        any || b.allows_no_target(a)
    }
    /// 303F5C0.
    fn cast_on_targets(&self, b: &mut BattleController, a: &AbilityRef, _: &Effects) -> bool {
        let (mut any, mut at) = (false, 0);
        while let Some(&ptr) = b.ability(a).own.get::<Caught>().0.get(at) {
            at += 1;
            if let Some(id) = ptr.lock(b) {
                b.eliminate(id);
                any = true;
                if !b.ability(a).cast.active {
                    break;
                }
            }
        }
        any
    }
    fn clean(&self, b: &mut BattleController, a: &AbilityRef) {
        self.0.clean(b, a);
        b.ability_mut(a).own.get_mut::<Caught>().0.clear();
    }
}
