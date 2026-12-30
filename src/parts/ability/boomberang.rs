//! BoomberangTrait counts all outstanding projectiles, not the remaining capacity of a volley.
use super::passive::Passive;
use crate::engine::ability::{AbilityClass, BehaviourClass, BuffList};
use crate::engine::{Arg, BattleController as Battle, InstanceId, Listener, UnitEvent};
use crate::entity::{AbilityRef, Assignment, PartState, States};
use std::sync::Arc;

#[derive(Debug)]
pub(super) struct Boomberang {
    pub skin: Arc<str>,
    pub buffs: BuffList,
}

#[derive(Clone, Default)]
struct Volley {
    skin: Arc<str>,
    default: i32,
    max: i32,
    current: i32,
    emitted: i32,
    cached: i32,
    // 30BE780: membership is by projectile object, not by launch UID, and survives return.
    projectiles: Vec<InstanceId>,
}

pub(in crate::parts) fn component(b: &Battle, id: InstanceId) -> Option<AbilityRef> {
    b.own_trait_ability(id)
        .filter(|a| b.ability(a).own.find::<Volley>().is_some())
}

/// 30BDBDC.
pub(in crate::parts) fn ready(b: &Battle, a: &AbilityRef) -> bool {
    b.ability(a).own.get::<Volley>().current == 0
}

/// 30BDACC clears both counts at 30BDB48; ResetMaxProjectileCnt 30BE914 changes only max.
pub(in crate::parts) fn change_limit(b: &mut Battle, a: &AbilityRef, limit: Option<i32>) {
    let v = b.ability_mut(a).own.get_mut::<Volley>();
    if let Some(n) = limit {
        v.max = n;
        v.cached = n;
        v.current = 0;
        v.emitted = 0;
        v.projectiles.clear();
    } else {
        v.max = v.default;
    }
}

impl AbilityClass for Boomberang {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn init_state(&self, own: &mut States) {
        own.add(Volley {
            skin: self.skin.clone(),
            max: 1,
            ..Default::default()
        }); // 30BEA04
    }
    // 30BDC4C.
    fn set_data(&self, b: &mut Battle, a: &AbilityRef, owner: InstanceId, data: &Assignment) {
        Passive.set_data(b, a, owner, data);
        let count = b.board(Some(&b.ability(a).board)).int("cnt").unwrap_or(1);
        let v = b.ability_mut(a).own.get_mut::<Volley>();
        v.max = count;
        v.default = count;
        v.current = 0;
        v.projectiles.clear();
        b.unit_mut(owner).set_spine_skin(&self.skin, false);
    }
    // 30BDE40 / 30BDFC0: standard_detached forgets the passive's subscriptions.
    fn attach(&self, b: &mut Battle, a: &AbilityRef, owner: InstanceId, dummy: bool) {
        Passive.attach(b, a, owner, dummy);
        for event in [UnitEvent::ProjectileCreated, UnitEvent::ProjectileReached] {
            let me = a.clone();
            let buffs = self.buffs.clone();
            let listener: Listener = Arc::new(move |b, (_, arg)| {
                let Arg::Projectile(ptr) = arg else { return };
                let Some(id) = ptr.lock(b).filter(|&id| b.is_projectile(id)) else {
                    return;
                };
                if event == UnitEvent::ProjectileCreated {
                    // 30BE36C: the paired increment at 30BE4D4 counts even a repeated object.
                    let v = b.ability_mut(&me).own.get_mut::<Volley>();
                    if !v.projectiles.contains(&id) {
                        v.projectiles.push(id);
                    }
                    v.current += 1;
                    v.emitted += 1;
                    v.cached = v.cached.wrapping_sub(1);
                    if v.emitted == 1 {
                        b.unit_mut(owner).set_spine_skin("Default", false); // 30BE568
                    }
                } else if b.shot(id).reached {
                    // 30BE580 / 30BE6CC: the outward touch has not reached yet.
                    let v = b.ability_mut(&me).own.get_mut::<Volley>();
                    if !v.projectiles.contains(&id) {
                        return;
                    }
                    v.current -= 1;
                    v.cached = v.cached.wrapping_add(1);
                    if v.cached == v.max && v.emitted == v.cached {
                        let skin = v.skin.clone();
                        b.unit_mut(owner).set_spine_skin(&skin, false);
                    }
                    if ready(b, &me) {
                        for buff in buffs.iter() {
                            b.give_ability_buff(&me, owner, buff);
                        }
                    }
                }
            });
            b.unit_mut(owner).events.listen(event, false, &listener);
            b.ability_mut(a).subscriptions.push((event, listener));
        }
    }
}

#[derive(Debug)]
pub(super) struct OnCast;
impl BehaviourClass for OnCast {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(None::<AbilityRef>)
    }
    // 313F9A8.
    fn set_data(&self, b: &mut Battle, a: &AbilityRef, i: usize) {
        *b.behaviour_mut::<Option<AbilityRef>>(a, i) = component(b, b.ability_owner(a));
    }
    // 313FBD4 / 30BE224.
    fn cast_start(&self, b: &mut Battle, a: &AbilityRef, i: usize) {
        let Some(t) = b.behaviour::<Option<AbilityRef>>(a, i).clone() else {
            return;
        };
        let id = b.ability_owner(&t);
        let v = b.ability_mut(&t).own.get_mut::<Volley>();
        v.emitted = 0;
        v.cached = v.max;
        let skin = v.skin.clone();
        b.unit_mut(id).set_spine_skin(&skin, false);
    }
}
