//! DurbusAbility: carry validated passengers, then release them along the host's route.
use super::{Abilities, Class, Data, Row, passive::Passive};
use crate::engine::ability::{AbilityClass, BuffList};
use crate::engine::{
    BattleController as B, EnemyState, Flag, Fp, InstanceId, ObjectPtr, Reason, Routine, Validator,
    wait_for_fixed_seconds,
};
use crate::entity::cursor::{At, Slot};
use crate::entity::{AbilityRef, Assignment, States, TargetSource};
use crate::read::{Result, Unused};
use std::sync::Arc;

type Effect = (Arc<crate::parts::effect::Index>, Arc<str>);

#[derive(Debug)]
struct Bus {
    validator: Validator,
    modes: Vec<i32>,
    carry: BuffList,
    board_effect: Option<Effect>,
    release_effect: Option<Effect>,
    center_before_route: bool,
    center: bool,
    bound: f32,
    delay: f32,
}

#[derive(Clone, Default)]
struct Passengers {
    limit: usize,
    aboard: Vec<ObjectPtr>,
}

pub(in crate::parts) fn read(r: &mut Row<'_>) -> Result<Class> {
    r.flags(
        Abilities,
        &[
            ("_ignoreHost", 0),
            ("_useHostRoute", 1),
            ("_killPassengersOnDetach", 0),
            ("_passengerToNearestEndPoint", 0),
            ("_passengerUseBranchRoute", 0),
            ("_assignPassengerCountToBb", 0),
            ("_passengerAsCarryBuffSource", 0),
            ("_excludeBossEnemy", 0),
        ],
    );
    r.ignore(Unused::Native, &["_finishPassengersWithNoReasonOnDetach"]);
    r.ignore(Unused::Battle, &["_disablePassengerAppearColor"]);
    // 3086EC0: an empty effect list skips even _noPassengerEffect and the first-tick refresh.
    if !r.words("_passengerEffects")?.is_empty() {
        return Err(r.reject(
            "_passengerEffects",
            Abilities("require no passenger count effects"),
        ));
    }
    r.ignore(Unused::Native, &["_noPassengerEffect"]);
    if !r.buffs("_buffsToReleasedPassenger")?.is_empty() {
        return Err(r.reject(
            "_buffsToReleasedPassenger",
            Abilities("require no release buffs"),
        ));
    }
    let modes = if r.truth("_onlySearchPassengerInSpecifiedMode")? {
        let extra = r.numbers("_extraModeIndex")?;
        if extra.is_empty() {
            vec![r.whole("_modeIndex")?]
        } else {
            r.ignore(Unused::Native, &["_modeIndex"]);
            extra
        }
    } else {
        r.ignore(Unused::Native, &["_modeIndex", "_extraModeIndex"]);
        vec![]
    };
    let validator = r
        .validator("_targetValidator")?
        .ok_or_else(|| r.reject("_targetValidator", Data("require a passenger validator")))?;
    let passive = r.buffs("_passiveBuffs")?;
    r.passive(passive);
    let carry = r.buffs("_buffsWhenCarryPassenger")?;
    let mut effect = |name| -> Result<Option<Effect>> {
        let Some(key) = r.word(name)? else {
            return Ok(None);
        };
        Ok(Some((r.unit_effect(name, &key)?, key.into())))
    };
    let board_effect = effect("_effectWhenAddPassenger");
    let release_effect = effect("_effectOnPassengerWhenRelease");
    Ok(Arc::new(Bus {
        validator,
        modes,
        carry,
        board_effect: board_effect?,
        release_effect: release_effect?,
        center_before_route: r.truth("_setToHostPosBeforeReassignRoute")?,
        center: r.truth("_appearOnTileCenter")?,
        bound: r.real("_randomOffsetBound")?,
        delay: r.real("_delayToReleasePassengers")?,
    }))
}

fn passengers<'a>(b: &'a B, a: &AbilityRef) -> &'a Passengers {
    b.ability(a).own.get()
}
fn aboard<'a>(b: &'a mut B, a: &AbilityRef) -> &'a mut Vec<ObjectPtr> {
    &mut b.ability_mut(a).own.get_mut::<Passengers>().aboard
}

impl AbilityClass for Bus {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn init_state(&self, own: &mut States) {
        own.add(Passengers::default());
    }
    fn target_source(&self, _: &B, _: &AbilityRef) -> TargetSource {
        TargetSource::Owner
    }
    // 308A308 / 308A3F4: one fixed update each.
    fn wait_predelay(&self, _: &mut B, _: &AbilityRef) -> Routine {
        wait_for_fixed_seconds(0.)
    }
    fn wait_postdelay(&self, _: &mut B, _: &AbilityRef) -> Routine {
        wait_for_fixed_seconds(0.)
    }
    fn set_data(&self, b: &mut B, a: &AbilityRef, id: InstanceId, data: &Assignment) {
        b.common_set_ability_data(a, id, data);
        let n = b
            .board(Some(&b.ability(a).board))
            .int("max_cnt")
            .unwrap_or(0);
        b.ability_mut(a).own.get_mut::<Passengers>().limit = n.max(0) as usize;
    }
    // 3088290–8430: before even the passive grants of DoAttach.
    fn attach(&self, b: &mut B, a: &AbilityRef, id: InstanceId, dummy: bool) {
        aboard(b, a).clear();
        b.set_validator(a, &self.validator);
        b.common_attach(a, id, dummy);
    }
    fn detached(&self, b: &mut B, a: &AbilityRef) {
        self.release(b, a, false);
        b.standard_detached(a);
    }
    fn tick_ability(&self, b: &mut B, a: &AbilityRef, dt: Fp) {
        b.standard_tick(a, dt);
        let Some(host) = b.ability(a).owner.lock(b).filter(|&id| b.alive(id)) else {
            return;
        };
        let u = b.unit(host);
        // 3089FCC–A064. A disappeared host bypasses the six abnormal-state gates.
        if !u.disappeared
            && (u.machine.current() == EnemyState::Unbalance as i32
                || u.stunned()
                || u.has(Flag::Frozen)
                || u.has(Flag::Levitate)
                || u.attributes.flags.combo(1, false)
                || u.attributes.flags.combo(4, false))
        {
            return;
        }
        // 30871EC / 3087430: mode gating precedes even removal of dead passengers.
        if !self.modes.is_empty() && !self.modes.contains(&(u.mode_index() as i32)) {
            return;
        }
        let limit = passengers(b, a).limit;
        for i in (0..passengers(b, a).aboard.len()).rev() {
            if !passengers(b, a).aboard[i]
                .lock(b)
                .is_some_and(|id| b.alive(id))
            {
                aboard(b, a).remove(i);
            }
        }
        if passengers(b, a).aboard.len() >= limit || !b.standard_targets(a, false) {
            return;
        }
        for ptr in b.ability(a).cast.targets.clone() {
            if passengers(b, a).aboard.len() >= limit {
                break;
            }
            let Some(id) = ptr.lock(b) else { continue };
            // 3087548–759C, 27C0628: check switching out before changing either unit.
            if !b.validator_takes(&self.validator, a, id, false)
                || passengers(b, a).aboard.contains(&ptr)
                || b.unit(id).disappeared
                || !b.lets_out(
                    id,
                    b.unit(id).machine.current(),
                    EnemyState::Disappear as i32,
                )
            {
                continue;
            }
            aboard(b, a).push(ptr);
            b.set_disappeared(id, true);
            if let Some((index, key)) = &self.board_effect {
                index.create(b, key, Some(id), None, false);
            }
            for buff in self.carry.iter() {
                b.give_ability_buff(a, host, buff);
            }
        }
        if !b.alive(host) {
            self.release(b, a, true);
        }
    }
}

impl Bus {
    // 3087C50–7F60: capture the route once, reassign in reverse order before the delay.
    fn release(&self, b: &mut B, a: &AbilityRef, immediately: bool) {
        let Some(host) = b.ability(a).owner.lock(b).filter(|&id| b.is_enemy(id)) else {
            return;
        };
        if passengers(b, a).aboard.is_empty() {
            return;
        }
        let cursor = b.cursor(b.main_cursor(host));
        let (route, index) = (cursor.route.clone(), cursor.index);
        for ptr in passengers(b, a).aboard.clone().into_iter().rev() {
            let Some(id) = ptr
                .lock(b)
                .filter(|&id| b.is_enemy(id) && b.unit(id).disappeared)
            else {
                continue;
            };
            let center = b.root_tile(host).map(|g| g.center());
            if let Some(at) = center.filter(|_| self.center_before_route) {
                b.set_position(id, at);
            }
            b.reassign_route(id, route.clone(), index);
            let mut pos = b.ability_position(host);
            if self.center {
                pos = center.unwrap_or(pos);
            } else {
                // 3088978 / 3088A50: even a zero bound consumes both draws.
                pos.0 += b.random_imp().range_float(-self.bound, self.bound);
                pos.1 += b.random_imp().range_float(-self.bound, self.bound);
            }
            let a = a.clone();
            let effect = self.release_effect.clone();
            let finish = move |b: &mut B| {
                let Some(id) = ptr.lock(b) else { return };
                // 308998C / 2B835E8: ClearTraceIfExist must not allocate a cursor.
                let trace = At {
                    id,
                    slot: Slot::Trace,
                };
                if b.has_cursor(trace) {
                    b.cursor_mut(trace).marked = true;
                }
                b.set_position(id, pos);
                b.set_disappeared(id, false);
                aboard(b, &a).retain(|p| *p != ptr);
                if let Some((index, key)) = effect {
                    index.create(b, &key, Some(id), None, false);
                }
            };
            if self.delay <= 0.
                || immediately
                || b.unit(host).finish_reason == Some(Reason::ReachExit)
            {
                finish(b);
            } else {
                // 3088B78: the callback outlives the host.
                b.invoke_async_fixed_seconds(None, finish, self.delay);
            }
        }
    }
}
