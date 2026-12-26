//! Torappu.Battle.Enemy, which most of the other classes of enemies extend.
use crate::engine::context::Layer;
use crate::engine::{
    Arg, BattleController, BattleEvent, BuffEvent, BuffId, EnemyState, Fp, InstanceId, Reason,
    UnitClass, UnitEvent,
};
use crate::entity::{Attribute, Flag, Provider, StateMachine};
use crate::math::Vec2;
use crate::trace::Event;

#[derive(Debug)]
pub(crate) struct EnemyClass;

impl EnemyClass {
    /// The abnormalFlagMask of a state, which is itself a modifier of the unit (2B96024, 2B97550, 2B99684).
    fn flags(state: Option<EnemyState>) -> &'static [Flag] {
        match state {
            Some(EnemyState::Unbalance) => &[Flag::BlockFree],
            Some(EnemyState::Disappear) => {
                &[Flag::BlockFree, Flag::Invincible, Flag::UnbalanceImmune]
            }
            _ => &[Flag::Disarmed],
        }
    }

    /// 2B98348, 2B97C88: the buffs of an enemy that slides beside a highland tile hear of it (276D82C).
    fn touch_highland(battle: &mut BattleController, id: InstanceId) {
        let (stage, enemy) = battle.stage_and_enemy(id);
        if enemy.beside_highland(&stage.map) {
            battle.raise(BuffEvent::CollideWithHighland, id, Layer::default());
        }
    }
}

impl UnitClass for EnemyClass {
    /// 2B7A9E4: with what its level adds (2B7AADC).
    fn max_ep(&self, battle: &BattleController, id: InstanceId) -> Fp {
        battle.unit(id).get(Attribute::MaxEp) + battle.enemy(id).extra_ep
    }

    /// 2B7C8C4.
    fn first_state(&self, _: &BattleController, _: InstanceId) -> i32 {
        EnemyState::Born as i32
    }

    /// The states that each lets in are by number, also those that nothing enters yet.
    fn reborn_state(&self, _: &BattleController, _: InstanceId) -> i32 {
        8
    }
    fn lets_out(&self, battle: &BattleController, id: InstanceId, _: i32, next: i32) -> bool {
        if battle.is_reborning(id) {
            return false;
        }
        let unit = battle.unit(id);
        match battle.enemy(id).state() {
            // 2B93848, 2B94674.
            Some(EnemyState::Dead | EnemyState::ReachExit) => false,
            // 2B957B8.
            Some(EnemyState::Stun) => !unit.stunned() || [5, 8, 9, 10, 14].contains(&next),
            // 2B967FC.
            Some(EnemyState::Frozen) => {
                !unit.has(Flag::Frozen) || [4, 5, 8, 9, 10, 14].contains(&next)
            }
            _ => true,
        }
    }

    /// 2B88624.
    fn attribute_changed(
        &self,
        battle: &mut BattleController,
        id: InstanceId,
        attribute: Attribute,
        old: Fp,
        by: Option<BuffId>,
    ) {
        battle.common_attribute_changed(id, attribute, old, by);
        if attribute == Attribute::BlockCnt {
            // 2B88770.
            battle.raise(BuffEvent::BlockCntChange, id, Layer::default());
            // 2B887A0-C4.
            if battle.block_cnt(id) == 0 {
                battle.release(id);
            }
        }
    }

    /// 2B87424.
    fn bear_unit(&self, battle: &mut BattleController, id: InstanceId) {
        battle.common_born(id);
        battle.locate_unit(id);
        battle.update_current_tile(id, false);
        // InitFaceTo 2B87800.
        let (stage, enemy) = battle.stage_and_enemy(id);
        let to = enemy.next_direction(stage);
        battle.face_to(id, to, true, false);
    }

    /// 2B8D4C0.
    fn tick_unit(&self, battle: &mut BattleController, id: InstanceId, dt: Fp) {
        let uid = battle.instance_uid(id);
        battle.common_tick(id, dt);
        // 2B8D5D8.
        if battle.alive(id) {
            if battle.unit(id).block_free() {
                battle.release(id);
            }
            let (stage, enemy) = battle.stage_and_enemy(id);
            if enemy.tick_cursor(stage, dt) {
                // Enemy.ReachExit 2B8B394.
                battle.reach_exit(id, true);
            } else {
                battle.update_current_tile(id, false);
                battle.enemy_mut(id).sample_travel(dt);
            }
        } else {
            let (stage, enemy) = battle.stage_and_enemy(id);
            enemy.tick_after_dead(stage, dt);
        }
        let enemy = battle.enemy(id);
        let (position, velocity) = (enemy.map_position(), enemy.velocity());
        let cursor_index = enemy.cursor_index();
        battle.record(Event::Tick {
            uid,
            // FinishMe stops the native state machine, which then reads -1.
            state: battle.unit(id).machine.current(),
            cursor_index,
            position: (position.0.to_bits(), position.1.to_bits()),
            velocity: (velocity.0.to_bits(), velocity.1.to_bits()),
        });
    }

    fn enter_state(&self, battle: &mut BattleController, id: InstanceId, last: i32) {
        // What the state plays takes the place of the clip of an attack by one without events, which loading
        // checks (`FighterData::check_replacements`).
        battle.unit_mut(id).playback = None;
        if battle.is_reborning(id) {
            battle.enter_reborn(id);
            return;
        }
        let state = battle.enemy(id).state();
        match state {
            // 2B9260C.
            Some(EnemyState::Attack) => battle.enter_attack(id, last),
            // 2B94B38.
            Some(EnemyState::Combat) => {
                if battle.can_start_channel(id, crate::engine::ability::Channel::Combat) {
                    battle.start_channel(id, crate::engine::ability::Channel::Combat, true);
                }
            }
            // 2B96310, 2B99970. Its coroutine only fades the graphic.
            Some(EnemyState::Frozen | EnemyState::Disappear) => {
                if state == Some(EnemyState::Frozen) {
                    battle.emit(UnitEvent::Frozen(true), id, Arg::Nothing);
                }
                battle.give_flags(id, Provider::State, Self::flags(state), true);
            }
            // 2B9783C. Its event 276DF94 finishes some for an action only.
            Some(EnemyState::Unbalance) => {
                battle.release(id);
                battle.give_flags(id, Provider::State, Self::flags(state), true);
                battle.register_physics(id);
            }
            // 2B92F24.
            Some(EnemyState::Dead) => {
                battle.release(id);
                // 2B93104.
                let e = battle.enemy_mut(id);
                e.unit.recycle_delay = e.die.unwrap_or(e.unit.recycle_delay);
                let uid = battle.instance_uid(id);
                battle.record(Event::Die { uid });
            }
            // 2B93B18, 2B93DD0.
            Some(EnemyState::ReachExit) => {
                battle.release(id);
                let (stage, enemy) = battle.stage_and_enemy(id);
                enemy.pass_exit(stage);
            }
            _ => {}
        }
    }

    fn leave_state(&self, battle: &mut BattleController, id: InstanceId, _: i32) {
        if battle.is_reborning(id) {
            battle.exit_reborn(id);
            return;
        }
        let state = battle.enemy(id).state();
        match state {
            // 2B92D10, 2B953A4.
            Some(EnemyState::Attack) => {
                battle.interrupt_channel(id, crate::engine::ability::Channel::Attack)
            }
            Some(EnemyState::Combat) => {
                battle.interrupt_channel(id, crate::engine::ability::Channel::Combat)
            }
            // 2B96670, 2B99B5C.
            Some(EnemyState::Frozen | EnemyState::Disappear) => {
                if state == Some(EnemyState::Frozen) {
                    battle.emit(UnitEvent::Frozen(false), id, Arg::Nothing);
                }
                battle.give_flags(id, Provider::State, Self::flags(state), false);
            }
            // 2B97BEC.
            Some(EnemyState::Unbalance) => {
                Self::touch_highland(battle, id);
                battle.enemy_mut(id).stand();
                battle.give_flags(id, Provider::State, Self::flags(state), false);
                battle.raise(BuffEvent::BeforeExitUnbalancedState, id, Layer::default());
                battle.unregister_physics(id);
            }
            _ => {}
        }
    }

    /// The OnTick of the state that the enemy is in at first, then that of its machine (2B9081C).
    fn tick_state(&self, battle: &mut BattleController, id: InstanceId, dt: Fp) {
        if battle.is_reborning(id) {
            battle.tick_reborn(id, dt);
            return;
        }
        let attack = battle.casting_channel(id, crate::engine::ability::Channel::Attack);
        let combat = battle.casting_channel(id, crate::engine::ability::Channel::Combat);
        let e = battle.enemy_mut(id);
        let abnormal = e.abnormal_state().map(|state| state as i32);
        let next = abnormal.unwrap_or(StateMachine::DEFAULT);
        match e.state() {
            // 2B912B8, which asks for no flag.
            Some(EnemyState::Born) => {
                e.born_remaining = e.born_remaining - dt;
                if e.born_remaining <= Fp::from(0) {
                    battle.request_state(id, StateMachine::DEFAULT);
                }
            }
            // 2B91BD0, 2B92B88, 2B95094.
            Some(EnemyState::Move | EnemyState::Attack | EnemyState::Combat)
                if abnormal.is_some() =>
            {
                battle.request_state(id, next);
            }
            Some(EnemyState::Move) if e.blocker.is_some() => {
                battle.request_state(id, EnemyState::Combat as i32);
            }
            Some(EnemyState::Move) => {
                if !battle.seek(id) {
                    let (stage, enemy) = battle.stage_and_enemy(id);
                    if let Some(to) = enemy.move_by_cursor(stage, dt.as_float()) {
                        battle.face_to(id, to, false, false);
                    }
                }
            }
            Some(EnemyState::Attack) if !attack => {
                battle.request_state(id, StateMachine::DEFAULT);
            }
            Some(EnemyState::Combat) if !combat => match e.blocker {
                Some(_) => battle.next_channel(id, crate::engine::ability::Channel::Combat),
                None => battle.request_state(id, StateMachine::DEFAULT),
            },
            // 2B95664, 2B9651C. What holds the state asks for the same one, which changes nothing.
            Some(EnemyState::Stun | EnemyState::Frozen) => battle.request_state(id, next),
            // 2B981B8.
            Some(EnemyState::Unbalance) => {
                let now = battle.fixed_play_time();
                let immune = battle.unit(id).has(Flag::UnbalanceImmune);
                if !immune && battle.enemy_mut(id).slows_down(now, dt) {
                    Self::touch_highland(battle, id);
                } else {
                    battle.request_state(id, next);
                }
            }
            // 2B9A13C.
            Some(EnemyState::Disappear) if !e.unit.disappeared => {
                battle.request_state(id, StateMachine::DEFAULT);
            }
            _ => {}
        }
        battle.enemy_mut(id).truncate();
    }

    /// 2B88870.
    fn finish_me(&self, battle: &mut BattleController, id: InstanceId, reason: Reason) {
        // The capture has one end.
        if reason.is_death() && battle.unfinished(id) {
            let (x, y) = battle.enemy(id).map_position();
            let counts = battle.running_game().counts();
            battle.record(Event::Death {
                uid: battle.instance_uid(id),
                position: (x.to_bits(), y.to_bits()),
                counts,
            });
        }
        if reason.is_hp_zero() {
            battle.request_state(id, EnemyState::Dead as i32);
        }
        battle.common_finish_me(id, reason);
    }

    /// 2B8CE8C. A state that has let it neither die nor reach the exit has not released it.
    fn on_finish(&self, battle: &mut BattleController, id: InstanceId, reason: Reason) {
        battle.leave(id, reason);
        battle.release(id);
        battle.leave_tile(id);
        if reason != Reason::ReachExit {
            return;
        }
        let enemy = battle.enemy(id);
        let (x, y) = enemy.map_position();
        // OnEnemyReachExit 2D930A4.
        battle.modify_life_point(Some(id), -enemy.life_reduction);
        // 26E7B90.
        battle.emit(BattleEvent::EnemyReachedExit, id, Arg::Nothing);
        let uid = battle.instance_uid(id);
        let g = battle.running_game();
        let event = Event::Finish {
            uid,
            position: (x.to_bits(), y.to_bits()),
            counts: g.counts(),
            life: g.life_point(),
        };
        battle.record(event);
    }

    /// 2B8D364.
    fn recycle_unit(&self, battle: &mut BattleController, id: InstanceId) {
        let uid = battle.instance_uid(id);
        battle.common_recycle(id);
        battle.emit(BattleEvent::EnemyRecycled, id, Arg::Nothing);
        let kept = battle.unit(id).kept(battle.ability_position(id));
        let template = battle.enemy(id).template();
        let counts = battle.pool_enemy(template, kept);
        battle.record(Event::Recycle { uid, counts });
    }

    /// 2B8B464. Only an enemy whose state changes moves on.
    fn reach_exit(&self, battle: &mut BattleController, id: InstanceId, switches: bool) {
        if switches {
            battle.request_state(id, EnemyState::ReachExit as i32);
        }
        battle.common_reach_exit(id, switches);
    }

    /// 2B87EFC.
    fn disappear_changed(&self, battle: &mut BattleController, id: InstanceId, on: bool) {
        if on {
            battle.request_state(id, EnemyState::Disappear as i32);
        } else {
            let (stage, enemy) = battle.stage_and_enemy(id);
            let direction = enemy.next_direction(stage);
            let to = enemy.route_facing(stage, direction);
            battle.face_to(id, to, true, false);
        }
        battle.common_disappear_changed(id, on);
    }

    /// 2B87DD4: its body turns with the graphic.
    fn face_changed(
        &self,
        battle: &mut BattleController,
        id: InstanceId,
        to: Vec2,
        forced: bool,
        idle: bool,
    ) {
        if battle.unit(id).stunned() {
            return;
        }
        battle.common_face_changed(id, to, forced, idle);
        battle.set_direction(id, battle.enemy(id).body_direction(to));
    }
}
