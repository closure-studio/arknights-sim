//! Remote funnel attacks and the per-trait data of the projectiles they send out.
use super::super::ranged::{Plain, Ranged};
use super::{Active, Combo, Funnels, Streak, active};
use crate::engine::ability::AbilityClass;
use crate::engine::{BattleController as Battle, Fp, InstanceId, Listener, UnitEvent};
use crate::entity::{AbilityRef, Assignment, Effects, States};
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct Single(pub Ranged<Plain>);
#[derive(Clone, Default)]
struct Drone {
    fired: bool,
    listener: Option<Listener>,
}
fn drone<'a>(b: &'a mut Battle, a: &AbilityRef) -> &'a mut Drone {
    b.ability_mut(a).own.get_mut()
}
fn child(b: &Battle, a: &AbilityRef) -> AbilityRef {
    b.ability(a).children[0].0.clone()
}
impl AbilityClass for Single {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.0)
    }
    fn init_state(&self, own: &mut States) {
        self.0.init_state(own);
        own.add(Drone::default());
    }
    // 3027530, 30270E0
    fn set_data(&self, b: &mut Battle, a: &AbilityRef, id: InstanceId, data: &Assignment) {
        self.0.set_data(b, a, id, data);
        b.give_ability(&child(b, a), id, data);
    }
    fn reset(&self, b: &mut Battle, a: &AbilityRef) {
        self.0.reset(b, a);
        drone(b, a).fired = false;
    }
    // 30272AC, 30275FC: the listener outlives individual casts.
    fn attach(&self, b: &mut Battle, a: &AbilityRef, id: InstanceId, dummy: bool) {
        self.0.attach(b, a, id, dummy);
        b.attach_ability(&child(b, a), id, dummy);
        let me = a.clone();
        let cb: Listener = Arc::new(move |b, _| drone(b, &me).fired = false);
        b.unit_mut(id)
            .events
            .listen(UnitEvent::AttackCheckpoint, false, &cb);
        drone(b, a).listener = Some(cb);
    }
    // 30273D4
    fn detach(&self, b: &mut Battle, a: &AbilityRef) {
        self.0.detach(b, a);
        let child = child(b, a);
        if b.ability(&child).cast.active {
            b.interrupt_ability(&child);
        }
        b.detach_ability(&child);
        if let Some(cb) = drone(b, a).listener.take() {
            let id = b.ability_owner(a);
            b.unit_mut(id)
                .events
                .forget(UnitEvent::AttackCheckpoint, &cb);
        }
    }
    // 3027154
    fn cast_on_targets(&self, b: &mut Battle, a: &AbilityRef, effects: &Effects) -> bool {
        let ok = self.0.cast_on_targets(b, a, effects);
        if ok && !drone(b, a).fired {
            drone(b, a).fired = b.cast_on(&child(b, a), b.input_target(a), None, true);
        }
        ok
    }
    // 3027678
    fn tick_ability(&self, b: &mut Battle, a: &AbilityRef, dt: Fp) {
        self.0.tick_ability(b, a, dt);
        if ready_without_attack(b, a) && !drone(b, a).fired {
            drone(b, a).fired = b.cast_direct(&child(b, a), None, true);
        }
    }
}
fn ready_without_attack(b: &Battle, a: &AbilityRef) -> bool {
    let timer = &b.ability(a).cooldown;
    !b.unit(b.ability_owner(a)).can_attack() && timer.period.above(Fp::from(0)) && timer.ready()
}

#[derive(Clone, Default)]
pub(super) struct Flights {
    pub by_name: bool,
    data: Vec<(AbilityRef, Combo)>,
    first: Option<usize>,
    main: Option<usize>,
    active: Vec<AbilityRef>,
    restoring: Vec<AbilityRef>,
}

pub(in crate::parts) fn talent(b: &Battle, source: InstanceId) -> Option<AbilityRef> {
    b.own_trait_ability(source)
        .filter(|t| b.ability(t).own.find::<Flights>().is_some())
}

fn flights<'a>(b: &'a mut Battle, talent: &AbilityRef) -> &'a mut Flights {
    b.ability_mut(talent).own.get_mut()
}

// 30F6BEC: a name aliases attack data only. Flights and restoration still use the actual launcher.
fn data_key(b: &mut Battle, talent: &AbilityRef, launcher: &AbilityRef) -> usize {
    let state = b.ability(talent).own.get::<Flights>();
    let name = &b.ability(launcher).meta.name;
    if let Some(i) = state.data.iter().position(|(a, _)| {
        a == launcher || state.by_name && !name.is_empty() && b.ability(a).meta.name == *name
    }) {
        return i;
    }
    let entries = &mut flights(b, talent).data;
    entries.push((launcher.clone(), Combo::default()));
    entries.len() - 1
}

/// 30F6748: the first remote funnel takes over the normal streak and gives it back on stop.
pub(in crate::parts) fn scale(
    b: &mut Battle,
    talent: &AbilityRef,
    launcher: &AbilityRef,
    target: InstanceId,
) -> f32 {
    let key = data_key(b, talent, launcher);
    let normal = b.ability(talent).own.get::<Streak>().normal;
    let state = flights(b, talent);
    let first = *state.first.get_or_insert(key);
    if state.main.is_none() {
        state.main = Some(first);
        if key == first {
            state.data[key].1 = normal;
        }
    }
    let mut combo = state.data[key].1;
    let value = combo.advance(b, talent, Some(target), true);
    flights(b, talent).data[key].1 = combo;
    value
}

/// 30F6D5C / 30F6F18 / 30F76CC.
pub(in crate::parts) fn stopped(
    b: &mut Battle,
    talent: &AbilityRef,
    launcher: &AbilityRef,
    remaining: Fp,
) {
    let key = data_key(b, talent, launcher);
    let state = flights(b, talent);
    if state.main == Some(key) {
        state.main = None;
        let combo = state.data[key].1;
        b.ability_mut(talent).own.get_mut::<Streak>().normal = combo;
    }
    if remaining <= -Fp::EN5 {
        flights(b, talent).active.retain(|a| a != launcher);
        return;
    }
    let restoring = &mut flights(b, talent).restoring;
    if !restoring.contains(launcher) {
        restoring.push(launcher.clone());
    }
    let host = b.ability(talent).host;
    let (talent, launcher) = (talent.clone(), launcher.clone());
    b.invoke_async_fixed_seconds(
        Some(host),
        move |b| {
            let state = flights(b, &talent);
            state.active.retain(|a| a != &launcher);
            state.restoring.retain(|a| a != &launcher);
        },
        remaining.as_float(),
    );
}

/// 30F6080: a parent cast may cancel restoration, a selector tick may not.
fn busy(b: &mut Battle, talent: &AbilityRef, launcher: &AbilityRef, casting: bool) -> bool {
    let mut active = std::mem::take(&mut flights(b, talent).active);
    let state = b.ability(talent).own.get::<Flights>();
    active.retain(|a| state.restoring.contains(a) || b.ability(a).cast.active);
    if casting && state.restoring.contains(launcher) {
        b.stop_all_battle_coroutines(b.ability(talent).host);
        flights(b, talent).restoring.retain(|a| a != launcher);
        active.retain(|a| a != launcher);
    }
    let busy = active.contains(launcher);
    flights(b, talent).active = active;
    busy
}

#[derive(Debug)]
pub(crate) struct Remote {
    pub base: Funnels,
    /// `_alwaysUseFunnelSelector`: its funnels look for targets of their own in every tick, and never follow its cast.
    pub alone: bool,
}

fn send(b: &mut Battle, a: &AbilityRef, casting: bool) {
    let Some(talent) = talent(b, b.ability_owner(a)) else {
        return;
    };
    for child in active(b, a) {
        if busy(b, &talent, &child, casting) {
            continue;
        }
        let sent = if casting {
            b.cast_on(&child, b.input_target(a), None, true)
        } else {
            b.cast_direct(&child, None, true)
        };
        if sent && !flights(b, &talent).active.contains(&child) {
            flights(b, &talent).active.push(child);
        }
    }
}

impl AbilityClass for Remote {
    // 302E3D4 / 302EA54 / 302EBA0 share attachment, detachment and cnt+1 with normal volleys.
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&self.base)
    }
    fn init_state(&self, own: &mut States) {
        self.base.init_state(own);
        own.get_mut::<Active>().remote = true;
    }
    /// 302DD14, 302DDEC
    fn cast_on_targets(&self, b: &mut Battle, a: &AbilityRef, effects: &Effects) -> bool {
        let ok = self.base.base.cast_on_targets(b, a, effects);
        if ok && !self.alone {
            send(b, a, true);
        }
        ok
    }
    /// 302ECF4 / 3E6E8EC, 302ED78
    fn tick_ability(&self, b: &mut Battle, a: &AbilityRef, dt: Fp) {
        self.base.tick_ability(b, a, dt);
        if self.alone || ready_without_attack(b, a) {
            send(b, a, false);
        }
    }
}
