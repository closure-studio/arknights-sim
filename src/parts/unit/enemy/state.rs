//! Enemy.States (cs 476800): what each state of an enemy lets in, begins, does and ends. No class has a machine
//! of its own.
use super::tell;
use crate::engine::ability::Channel;
use crate::engine::context::Layer;
use crate::engine::{
    Arg, BattleController, BuffEvent, CoroutineId, EnemyState, Fp, InstanceId, ObjectPtr, Routine,
    Step, UnitEvent, wait_for_fixed_seconds,
};
use crate::entity::cursor::{At, Slot};
use crate::entity::{Flag, Provider, StateMachine};
use crate::math::EPS;

/// The abnormalFlagMask of a state, which is itself a modifier of the unit (2B96024, 2B969B4, 2B97550, 2B99684,
/// 2B9ACEC).
fn flags(state: EnemyState) -> &'static [Flag] {
    match state {
        EnemyState::Unbalance => &[Flag::BlockFree],
        EnemyState::Disappear => &[Flag::BlockFree, Flag::Invincible, Flag::UnbalanceImmune],
        EnemyState::Levitate => &[Flag::BlockFree, Flag::UnbalanceImmune, Flag::Disarmed],
        EnemyState::Blink => &[Flag::BlockFree, Flag::Invincible, Flag::UnbalanceImmune],
        _ => &[],
    }
}

/// CheckSwitchOut, for a request that is not forced.
pub(super) fn lets_out(battle: &BattleController, id: InstanceId, next: i32) -> bool {
    use EnemyState::*;
    let unit = battle.unit(id);
    let among = |states: &[EnemyState]| states.iter().any(|&own| own as i32 == next);
    let Some(state) = battle.enemy(id).state() else {
        return true;
    };
    match state {
        // 2B93848, 2B94674, 2B9923C, 2B9CC28.
        Dead | ReachExit | FallDown | Reborn => false,
        // 2B957B8.
        Stun => !unit.stunned() || among(&[Dead, Reborn, Unbalance, FallDown, Levitate]),
        // 2B967FC.
        Frozen => {
            let own = &[Stun, Dead, Reborn, Unbalance, FallDown, Levitate];
            !unit.has(Flag::Frozen) || among(own)
        }
        // 2B95E7C.
        Palsy => {
            let own = &[Stun, Dead, Reborn, Unbalance, FallDown, Frozen, Levitate];
            !unit.has(Flag::Palsying) || among(own)
        }
        // 2B973B8.
        Levitate => !unit.attributes.flags.levitates() || among(&[Dead, Reborn]),
        // 2B9B320.
        Blink => !among(&[Attack, Combat, Stun]),
        _ => true,
    }
}

// 2B91854 / 2B9D474: only Move also treats a ground bind as a wait.
pub(super) fn update_move_animation(b: &mut BattleController, id: InstanceId, state: EnemyState) {
    let enemy = b.enemy(id);
    if enemy.hanging || (state == EnemyState::Move && enemy.unit.attributes.flags.is_ground_bound())
    {
        let speed = if state == EnemyState::Dialog {
            1.
        } else {
            crate::engine::ability::anim_slow_down(b, id)
        };
        b.play_at_speed(id, "Idle", speed);
    } else {
        play_move(b, id);
    }
}

// PlayMoveAnim 2B82258; get_moveSpdTotalScale divides the current value by the raw one (2B7D5C4).
fn play_move(b: &mut BattleController, id: InstanceId) {
    let slow = crate::engine::ability::anim_slow_down(b, id);
    if !b.has_clip(id, "Move") {
        b.play_at_speed(id, "Idle", slow);
        return;
    }
    let enemy = b.enemy(id);
    let mut speed = slow;
    if !enemy.prefab.keep_move_scale {
        let attr = crate::entity::Attribute::MoveSpeed;
        speed *= if enemy.prefab.scale_by_speed {
            enemy.speed(b.stage())
        } else {
            (enemy.unit.get(attr) / enemy.unit.attributes.raw.get(attr)).as_float()
        };
        let [min, max] = enemy.prefab.move_scale;
        if !crate::math::is_zero((min, max)) {
            speed = speed.max(min).min(max);
        }
    }
    b.play_at_speed(id, "Move", speed);
}

pub(super) fn enter(battle: &mut BattleController, id: InstanceId, last: i32) {
    let Some(state) = battle.enemy(id).state() else {
        return;
    };
    let born = last == EnemyState::Born as i32;
    match state {
        // 2B90998.
        EnemyState::Born => {
            // get_delayToBorn 2B7CA2C.
            let at = battle.grid(id);
            let starts = battle.on_map(at) && battle.tile(at).starts;
            let delay = battle.enemy(id).prefab.birth_delay(starts);
            let delay = if delay <= EPS { 0. } else { delay };
            battle.enemy_mut(id).born_remaining = Fp::from_float(delay);
            // _PlayAnimation 2B90B00: a clip of its own takes exactly that long.
            if delay > 0. {
                let seconds = battle.clip_time(id, "Born").map_or(delay, |t| t.0);
                battle.play_at_speed(id, "Born", seconds / delay);
            }
        }
        // 2B919B4.
        EnemyState::Move | EnemyState::Dialog => {
            if state == EnemyState::Dialog {
                battle.enter_dialog_state(id);
            }
            // 2B91AEC / 2B9D808: directly from Born, only _idleWhenBorn decides.
            if born {
                let enemy = battle.enemy_mut(id);
                enemy.hanging = enemy.prefab.idle_born;
                if !enemy.hanging {
                    play_move(battle, id);
                    return;
                }
            }
            update_move_animation(battle, id, state);
        }
        // 2B9260C.
        EnemyState::Attack => {
            let begins = !battle.enemy(id).dialog
                // 2B926CC: one that starts again looks for a target by itself.
                && (last > 0 || battle.pick_attack(id))
                && battle.cast_attack(id, true);
            if !begins {
                battle.request_state(id, StateMachine::DEFAULT);
            }
        }
        // 2B94B38: without anyone to strike it is over at once.
        EnemyState::Combat => {
            if battle.opponent(id).is_none() {
                battle.request_state(id, StateMachine::DEFAULT);
            } else {
                battle.play_state_clip(id, "Idle", false);
                if let Some(pick) = battle.pick_combat(id) {
                    battle.next_combat(id, &pick, true);
                } else {
                    battle.enemy_mut(id).casted[1] = None;
                }
            }
        }
        // 2B95590: no Stun clip means Stop.
        EnemyState::Stun => {
            if battle.play_state_clip(id, "Stun", false).is_none() {
                battle.unit_mut(id).stop_animation();
            }
        }
        // 2B95894.
        EnemyState::Palsy => {
            if battle.unit(id).has(Flag::Palsying) {
                // Stop 2B959B0.
                battle.unit_mut(id).stop_animation();
                battle.raise(BuffEvent::TriggerPalsy, id, Layer::default());
            } else {
                battle.request_state(id, StateMachine::DEFAULT);
            }
        }
        EnemyState::Frozen => battle.frozen_state(id, true),
        // 2B96C94. The shaking of its graphic is for the eye.
        EnemyState::Levitate => {
            battle.release_block(id);
            battle.give_flags(id, Provider::State, flags(state), true);
            // 2B96DD0: no event of an attack that it breaks off comes any more.
            battle.play_state_clip(id, "Idle", false);
            let up = battle.unit(id).attributes.flags.has(Flag::Levitate);
            tell(battle, id, UnitEvent::Levitate(up));
            battle.raise(BuffEvent::EnterLevitateState, id, Layer::default());
            // RAISE_HEIGHT_OFFSET 2B97490.
            battle.raise_height(id, 0.65);
        }
        // 2B9783C.
        EnemyState::Unbalance => {
            battle.release_block(id);
            battle.give_flags(id, Provider::State, flags(state), true);
            battle.register_physics(id);
            // 2B979D0 → 2B8B0D8 / 2BA5A98: replace the interrupted attack before notifying buffs.
            let key = if battle.unit(id).class.is_football() {
                if battle.enemy(id).forced.velocity.0 < 0. {
                    "MoveLeft"
                } else {
                    "MoveRight"
                }
            } else {
                "Default"
            };
            battle.play_at_speed(id, key, 1.);
            battle.protect_unbalance(id);
            battle.raise(BuffEvent::EnterUnbalancedState, id, Layer::default());
        }
        // 2B92F24.
        EnemyState::Dead => {
            battle.release_block(id);
            // 2B93020–104: the selected face and active hook determine the recycle delay.
            if let Some((time, _)) = battle.clip_time(id, "Die") {
                let specific = battle.enemy(id).prefab.specific_dead;
                let speed = if specific {
                    1.
                } else {
                    time / battle.unit(id).recycle_delay
                };
                battle.play_at_speed(id, "Die", speed);
                if specific {
                    battle.unit_mut(id).recycle_delay = time;
                }
            } else if battle.has_clip(id, "Die") {
                // An unexported legacy clip can still leave the pooled skin displaced.
                battle.play_state_clip(id, "Die", false);
            }
        }
        // 2B93B18, 2B93BC4.
        EnemyState::ReachExit => {
            battle.release_block(id);
            let main = battle.main_cursor(id);
            let to = battle.cursor(main).direction_after_exit(battle.stage());
            let enemy = battle.enemy_mut(id);
            enemy.cont_dir = to;
            // 2B93E44–3EBC: the delay uses the unscaled clip, not its playback time.
            let clip = enemy
                .prefab
                .specific_exit
                .then(|| battle.clip_time(id, "ReachExit"))
                .flatten();
            if let Some((time, _)) = clip {
                battle.play_at_speed(id, "ReachExit", 1.1);
                battle.unit_mut(id).recycle_delay = time * 1.8;
            } else if crate::math::is_zero(to) {
                battle.play_state_clip(id, "Idle", false);
            } else {
                play_move(battle, id);
            }
        }
        // 2B98A14.
        EnemyState::FallDown => {
            battle.reset_physics(id);
            battle.release_block(id);
            // Stop 2B98B28.
            battle.unit_mut(id).stop_animation();
        }
        // 2B99970. Its object is off once the graphic has faded.
        EnemyState::Disappear => {
            battle.give_flags(id, Provider::State, flags(state), true);
            let own = ObjectPtr::new(battle, id);
            let off = move |battle: &mut BattleController| {
                if let Some(id) = own.lock(battle) {
                    battle.show_object(id, false);
                }
            };
            let hiding = battle.invoke_async_fixed_seconds(None, off, 0.3);
            battle.enemy_mut(id).hiding = hiding;
        }
        // 2B9AF7C.
        EnemyState::Blink => {
            battle.give_flags(id, Provider::State, flags(state), true);
            let running = battle.start_battle_coroutine(None, blink(ObjectPtr::new(battle, id)));
            battle.enemy_mut(id).blink.running = running;
        }
        EnemyState::Reborn => battle.enter_reborn(id),
    }
}

pub(super) fn leave(battle: &mut BattleController, id: InstanceId) {
    let Some(state) = battle.enemy(id).state() else {
        return;
    };
    match state {
        // 2B91114.
        EnemyState::Born => {
            if battle.remote().delay_tile_update && battle.alive(id) {
                battle.update_current_tile(id, true);
            }
        }
        // 2B92D10, 2B953A4.
        EnemyState::Attack | EnemyState::Combat => {
            let casted = &battle.enemy(id).casted[usize::from(state == EnemyState::Combat)];
            if let Some(ability) = casted.clone() {
                battle.interrupt_ability(&ability);
            }
        }
        EnemyState::Frozen => battle.frozen_state(id, false),
        // 2B99B5C.
        EnemyState::Disappear => {
            let hiding = std::mem::replace(&mut battle.enemy_mut(id).hiding, CoroutineId::NULL);
            battle.stop_battle_coroutine(hiding);
            battle.give_flags(id, Provider::State, flags(state), false);
            battle.show_object(id, true);
        }
        EnemyState::Dialog => battle.leave_dialog_state(id),
        // 2B971E8.
        EnemyState::Levitate => {
            battle.give_flags(id, Provider::State, flags(state), false);
            let up = battle.unit(id).attributes.flags.has(Flag::Levitate);
            tell(battle, id, UnitEvent::Levitate(up));
            battle.raise(BuffEvent::BeforeExitLevitateState, id, Layer::default());
        }
        // 2B97BEC.
        EnemyState::Unbalance => {
            touch_highland(battle, id);
            battle.reset_physics(id);
            battle.give_flags(id, Provider::State, flags(state), false);
            battle.raise(BuffEvent::BeforeExitUnbalancedState, id, Layer::default());
            battle.unregister_physics(id);
        }
        // 2B9B168.
        EnemyState::Blink => {
            // What it was asked for stays, and the next one can do without some of it.
            let blink = &mut battle.enemy_mut(id).blink;
            let running = std::mem::replace(&mut blink.running, CoroutineId::NULL);
            battle.stop_battle_coroutine(running);
            battle.give_flags(id, Provider::State, flags(state), false);
        }
        EnemyState::Reborn => battle.exit_reborn(id),
        _ => {}
    }
}

/// 2B98348, 2B97C88: the buffs of an enemy that slides beside a highland tile hear of it (276D82C).
fn touch_highland(battle: &mut BattleController, id: InstanceId) {
    let enemy = battle.enemy(id);
    if enemy.beside_highland(battle.map(), f32::from_bits(0x3ba3_d70a)) {
        battle.raise(BuffEvent::CollideWithHighland, id, Layer::default());
    }
}

/// Whether what it has cast last in the state of attack (0) or of combat (1) still runs.
fn casts(battle: &BattleController, id: InstanceId, state: usize) -> bool {
    let casted = &battle.enemy(id).casted[state];
    casted
        .as_ref()
        .is_some_and(|own| battle.ability(own).cast.active)
}

pub(super) fn tick(battle: &mut BattleController, id: InstanceId, dt: Fp) {
    let enemy = battle.enemy_mut(id);
    let Some(state) = enemy.state() else {
        return;
    };
    let default = StateMachine::DEFAULT;
    let hanging = enemy.hanging;
    // Which states ask for the flags, and in which order.
    let abnormal = enemy.abnormal_state().map(|state| state as i32);
    match state {
        // 2B912B8, which asks for no flag.
        EnemyState::Born => {
            enemy.born_remaining = enemy.born_remaining - dt;
            if enemy.born_remaining <= Fp::from(0) {
                battle.request_state(id, default);
            }
        }
        // 2B91BD0.
        EnemyState::Move => {
            let dialog = enemy.dialog.then_some(EnemyState::Dialog as i32);
            if let Some(next) = dialog.or(abnormal) {
                battle.request_state(id, next);
            } else if battle.opponent(id).is_some() {
                battle.request_state(id, EnemyState::Combat as i32);
            } else if battle.pick_attack(id) {
                battle.request_state(id, EnemyState::Attack as i32);
            } else {
                walk(battle, id, dt.as_float());
                // 2B91F7C → 2B9184C: only a change of the blackboard bit restarts the clip.
                if battle.enemy(id).hanging != hanging {
                    update_move_animation(battle, id, state);
                }
            }
        }
        // 2B92B88, 2B95094.
        EnemyState::Attack | EnemyState::Combat if abnormal.is_some() => {
            battle.request_state(id, abnormal.unwrap_or(default));
        }
        EnemyState::Attack => {
            if !casts(battle, id, 0) {
                battle.request_state(id, default);
            }
        }
        EnemyState::Combat => {
            if casts(battle, id, 1) {
                return;
            }
            let over = battle.fixed_play_time() >= battle.unit(id).escape[Channel::Combat as usize];
            if over && battle.opponent(id).is_none() {
                battle.request_state(id, default);
            } else if let Some(pick) = battle.pick_combat(id) {
                battle.next_combat(id, &pick, false);
            }
        }
        // 2B95664, 2B9651C, 2B95D14. What holds the state asks for the same one, which changes nothing.
        EnemyState::Stun | EnemyState::Frozen | EnemyState::Palsy => {
            battle.request_state(id, abnormal.unwrap_or(default));
        }
        // 2B970AC. It asks for one that is palsied by nothing.
        EnemyState::Levitate => {
            if !enemy.unit.attributes.flags.levitates() {
                let held = enemy.held_state().map(|state| state as i32);
                battle.request_state(id, held.unwrap_or(default));
            }
        }
        EnemyState::Unbalance => slide(battle, id, dt),
        // 2B9A13C.
        EnemyState::Disappear => {
            if !enemy.unit.disappeared {
                battle.request_state(id, default);
            }
        }
        // 2B9D8B4: one that has asked to leave takes its step all the same.
        EnemyState::Dialog => {
            if !enemy.dialog {
                battle.request_state(id, default);
            }
            let left = battle.unit(id).dialog_left;
            let refresh = if left > Fp::from(0) {
                battle.unit_mut(id).dialog_left = left - dt;
                left <= dt // 2B9DA10: restore the clip one step before moving.
            } else {
                battle.move_by_route(id, dt.as_float());
                battle.enemy(id).hanging != hanging
            };
            if refresh {
                if battle.enemy(id).hanging {
                    battle.play_dialog_idle(id);
                } else {
                    play_move(battle, id);
                }
            }
        }
        EnemyState::Reborn => battle.tick_reborn(id, dt),
        EnemyState::Dead | EnemyState::ReachExit | EnemyState::FallDown | EnemyState::Blink => {}
    }
}

/// 2B91E08-1F80: away from what it is afraid of, then towards what attracts it, then along its route.
fn walk(battle: &mut BattleController, id: InstanceId, dt: f32) {
    let feared = battle.enemy(id).feared();
    let slot = if feared {
        battle.update_fear(id, false);
        Slot::Fear
    } else if battle.unit(id).has(Flag::Attracted) {
        battle.update_attraction(id, false);
        Slot::Attract
    } else {
        battle.move_by_route(id, dt);
        return;
    };
    // _MoveInFearArea 2B89838 and _MoveInAttractArea 2B89924.
    let at = At { id, slot };
    let at = if battle.has_cursor(at) {
        at
    } else {
        battle.move_cursor(id)
    };
    battle.move_by_cursor(at, dt);
}

/// UnbalanceState.OnTick 2B981B8.
fn slide(battle: &mut BattleController, id: InstanceId, dt: Fp) {
    let levitates = |battle: &BattleController| battle.unit(id).attributes.flags.levitates();
    let held = |battle: &BattleController| {
        let held = battle.enemy(id).held_state().map(|state| state as i32);
        held.unwrap_or(StateMachine::DEFAULT)
    };
    if levitates(battle) {
        battle.request_state(id, EnemyState::Levitate as i32);
    }
    if battle.unit(id).has(Flag::UnbalanceImmune) {
        battle.request_state(id, held(battle));
        return;
    }
    // 2B98308-24.
    if !battle.slow_down(id, dt) && !battle.is_pulled(id) {
        let next = match levitates(battle) {
            true => EnemyState::Levitate as i32,
            false => held(battle),
        };
        battle.request_state(id, next);
        return;
    }
    touch_highland(battle, id);
    let enemy = battle.enemy(id);
    if enemy.beside_highland(battle.map(), 0.01) {
        battle.emit(UnitEvent::BesideHighland, id, Arg::Nothing);
    }
    // 2B983D8: a mode that plays on a part of the map only stops it at the edge of that.
    if !battle.is_place_valid(id) {
        battle.request_state(id, StateMachine::DEFAULT);
    }
}

/// BlinkState._PlayAnimation 2B9B3E0. Where it lands is known only once it is hidden.
fn blink(owner: ObjectPtr) -> Routine {
    let mut stage = 0;
    Routine::new(move |battle| {
        let Some(id) = owner.lock(battle) else {
            return Step::Done;
        };
        loop {
            stage += 1;
            let plan = battle.enemy(id).blink.time;
            let shown = |battle: &BattleController, key| {
                // PlayAnimationInFixedTime 2BC81A0 stretches a clip, and one that is not there takes no time.
                let time = battle.clip_time(id, key).map_or(0., |(time, _)| time);
                if plan.whole_clips || time <= 0. {
                    time
                } else {
                    0.25
                }
            };
            let time = match stage {
                1 => shown(battle, "Disappear"),
                2 => {
                    battle.land(id);
                    plan.hidden
                }
                3 => shown(battle, "Appear"),
                _ => {
                    battle.request_state(id, StateMachine::DEFAULT);
                    return Step::Done;
                }
            };
            if time > EPS {
                return Step::Child(wait_for_fixed_seconds(time));
            }
        }
    })
}
