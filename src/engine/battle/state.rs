//! The states of operators and enemies (Character.States, Enemy.States): what each does as it is entered, in
//! each update and as it is left. OnStateChanged 462C8E0 tells nobody in a battle.
use super::BattleController;
use crate::engine::context::Layer;
use crate::engine::{BattleEvent, BuffEvent, EnemyState, Fp, InstanceId, UnitEvent};
use crate::entity::{Character, Flag, Provider, StateMachine};
use crate::trace::Event;

impl BattleController {
    /// StateMachine.SwitchState 462C734.
    pub(super) fn request_state(&mut self, id: InstanceId, next: i32) {
        self.switch_state(id, next, false);
    }
    /// StateMachine.Stop 462C6D0, which no state refuses.
    pub(super) fn stop_state(&mut self, id: InstanceId) {
        self.switch_state(id, StateMachine::STOPPED, true);
    }
    /// Unit.OnSwitchMode 2BCEE24 with `restartFSM`: the state of the unit `id` starts again.
    pub(crate) fn restart_state(&mut self, id: InstanceId) {
        let state = self.unit(id).machine.current();
        self.stop_state(id);
        // Start 462C190.
        self.unit_mut(id).machine.forget();
        self.switch_state(id, state, true);
    }
    /// _SwitchStateInternal 462C364.
    fn switch_state(&mut self, id: InstanceId, next: i32, force: bool) {
        if !self.unit_mut(id).machine.begin(next, force) {
            return;
        }
        let mut request = Some((next, force));
        while let Some((next, force)) = request {
            self.change_state(id, next, force);
            request = self.unit_mut(id).machine.end();
        }
    }
    fn change_state(&mut self, id: InstanceId, next: i32, force: bool) {
        let last = self.unit(id).machine.current();
        let runs = last != StateMachine::STOPPED;
        if next == last || !(force || runs && self.lets_out(id, last, next)) {
            return;
        }
        let enemy = self.is_enemy(id);
        match enemy {
            _ if !runs => {}
            true => self.leave_enemy_state(id),
            false => self.leave_character_state(id, next),
        }
        self.unit_mut(id).machine.enter(next);
        let uid = self.instance_uid(id);
        let event = if enemy {
            Event::enemy_state(uid, last, next)
        } else {
            Some(Event::CharState {
                uid,
                from: last,
                to: next,
            })
        };
        if let Some(event) = event {
            self.record(event);
        }
        // What the state plays takes the place of the clip of an attack by one without events, which loading
        // checks (`FighterData::check_replacements`). ATTACK plays nothing before its cast, and SKILL nothing
        // at all (2B74160), so there the clip of a cast that plays no end animation goes on.
        if enemy || next != Character::SKILL {
            self.unit_mut(id).playing = None;
        }
        match enemy {
            _ if next == StateMachine::STOPPED => {}
            true => self.enter_enemy_state(id, last),
            false => self.enter_character_state(id, last),
        }
    }
    /// CheckSwitchOut of the state `last`, for a request that is not forced. The states that it lets in are
    /// by number, also those that nothing enters yet.
    fn lets_out(&self, id: InstanceId, last: i32, next: i32) -> bool {
        let unit = self.unit(id);
        if self.is_enemy(id) {
            return match self.enemy(id).state() {
                // 2B93848, 2B94674.
                Some(EnemyState::Dead | EnemyState::ReachExit) => false,
                // 2B957B8.
                Some(EnemyState::Stun) => !unit.stunned() || [5, 8, 9, 10, 14].contains(&next),
                // 2B967FC.
                Some(EnemyState::Frozen) => {
                    !unit.has(Flag::Frozen) || [4, 5, 8, 9, 10, 14].contains(&next)
                }
                _ => true,
            };
        }
        match last {
            // 2B72A24.
            Character::DEAD => false,
            // 2B74DE8.
            Character::STUN => !unit.stunned() || [6, 10, 11, 13].contains(&next),
            // 2B75E08.
            Character::FROZEN => !unit.has(Flag::Frozen) || [5, 6, 10, 11, 13].contains(&next),
            // 2B75564.
            Character::DOZE => !unit.has(Flag::Doze) || [6, 10, 11].contains(&next),
            _ => true,
        }
    }

    fn enter_character_state(&mut self, id: InstanceId, last: i32) {
        let c = self.character(id);
        match c.state() {
            // 2B70D78.
            Character::BORN => {
                let card = c.card;
                let born = self.running_game().run.squad[card].born;
                self.character_mut(id).born_remaining = born;
            }
            // 2B712A4.
            Character::IDLE if c.blocked.is_empty() => {
                // 2B71340, 2B67C44.
                let to = c.deployment();
                self.face_to(id, to, false, true);
            }
            // 2B733B8.
            Character::ATTACK => self.enter_attack(id, last),
            // 2B74160.
            Character::SKILL => self.start_skill(id),
            // 2B74A40. Only the front has the clip, which loading checks.
            Character::STUN => self.show_front(id),
            // 2B7597C, 2B751EC.
            Character::FROZEN | Character::DOZE => self.give_state_flags(id, true),
            // 2B7209C.
            Character::DEAD => {
                self.face_front(id);
                self.release_all(id);
                let uid = self.instance_uid(id);
                self.record(Event::Die { uid });
            }
            _ => {}
        }
    }
    fn leave_character_state(&mut self, id: InstanceId, next: i32) {
        match self.character(id).state() {
            // 2B711B0, whatever comes next, but its buffs do not hear of the end of the unit.
            Character::BORN => {
                self.character_mut(id).located = true;
                if ![StateMachine::STOPPED, Character::DEAD, 11].contains(&next) {
                    self.raise(BuffEvent::OwnerBornExit, id, Layer::default());
                }
            }
            // 2B73C34.
            Character::ATTACK => self.interrupt(id),
            // 2B74540.
            Character::SKILL => self.stop_skill(id),
            // 2B75C8C, 2B7547C.
            Character::FROZEN | Character::DOZE => self.give_state_flags(id, false),
            _ => {}
        }
    }
    /// The OnTick of the state that the operator is in at first.
    pub(super) fn tick_character_state(&mut self, id: InstanceId, dt: Fp) {
        let c = self.character_mut(id);
        let abnormal = c.abnormal_state();
        match c.state() {
            // 2B70F14, _OnLocate 2B71094.
            Character::BORN => {
                c.born_remaining = c.born_remaining - dt;
                if c.born_remaining > Fp::from(0) {
                    return;
                }
                // Character.OnLocate 2B6A19C. The operator is located only as it leaves the state.
                self.emit(UnitEvent::Locate, id, Layer::default());
                self.raise(BuffEvent::OwnerLocate, id, Layer::default());
                self.emit(BattleEvent::CharacterLocate, id, Layer::default());
                let abnormal = self.character(id).abnormal_state();
                self.request_state(id, abnormal.unwrap_or(StateMachine::DEFAULT));
            }
            // 2B713B0, 2B737E8.
            Character::IDLE | Character::ATTACK if abnormal.is_some() => {
                self.request_state(id, abnormal.unwrap_or(StateMachine::DEFAULT));
            }
            Character::IDLE => {
                self.seek(id);
            }
            Character::ATTACK if !c.unit.can_attack() => {
                self.request_state(id, StateMachine::DEFAULT);
            }
            Character::ATTACK => self.act(id, false),
            // 2B742E8. Any flag that stops it comes with the next update.
            Character::SKILL if !c.unit.can_use_ability() => {
                self.request_state(id, StateMachine::DEFAULT);
            }
            // 2B74C04, 2B75B88, 2B75378. What holds the state asks for the same one, which changes nothing.
            Character::STUN | Character::FROZEN | Character::DOZE => {
                self.request_state(id, abnormal.unwrap_or(StateMachine::DEFAULT));
            }
            // 2B74EB8.
            Character::DISAPPEAR if !c.unit.disappeared => {
                self.request_state(id, StateMachine::DEFAULT);
            }
            _ => {}
        }
    }

    fn enter_enemy_state(&mut self, id: InstanceId, last: i32) {
        match self.enemy(id).state() {
            // 2B9260C.
            Some(EnemyState::Attack) => self.enter_attack(id, last),
            // 2B94B38.
            Some(EnemyState::Combat) => self.act(id, true),
            // 2B96310, 2B99970. Its coroutine only fades the graphic.
            Some(EnemyState::Frozen | EnemyState::Disappear) => self.give_state_flags(id, true),
            // 2B9783C. Its event 276DF94 finishes some for an action only.
            Some(EnemyState::Unbalance) => {
                self.release(id);
                self.give_state_flags(id, true);
                self.object_manager.physic_objects.push(id);
            }
            // 2B92F24.
            Some(EnemyState::Dead) => {
                self.release(id);
                // 2B93104.
                let e = self.enemy_mut(id);
                e.unit.recycle_delay = e.die.unwrap_or(e.unit.recycle_delay);
                let uid = self.instance_uid(id);
                self.record(Event::Die { uid });
            }
            // 2B93B18, 2B93DD0.
            Some(EnemyState::ReachExit) => {
                self.release(id);
                let (stage, enemy) = self.stage_and_enemy(id);
                enemy.pass_exit(stage);
            }
            _ => {}
        }
    }
    fn leave_enemy_state(&mut self, id: InstanceId) {
        match self.enemy(id).state() {
            // 2B92D10, 2B953A4.
            Some(EnemyState::Attack | EnemyState::Combat) => self.interrupt(id),
            // 2B96670, 2B99B5C.
            Some(EnemyState::Frozen | EnemyState::Disappear) => self.give_state_flags(id, false),
            // 2B97BEC.
            Some(EnemyState::Unbalance) => {
                self.touch_highland(id);
                self.enemy_mut(id).stand();
                self.give_state_flags(id, false);
                self.raise(BuffEvent::BeforeExitUnbalancedState, id, Layer::default());
                let registered = &mut self.object_manager.physic_objects;
                registered.retain(|&other| other != id);
            }
            _ => {}
        }
    }
    /// The OnTick of the state that the enemy is in at first, then that of its machine (2B9081C).
    pub(super) fn tick_enemy_state(&mut self, id: InstanceId, dt: Fp) {
        let e = self.enemy_mut(id);
        let abnormal = e.abnormal_state().map(|state| state as i32);
        let next = abnormal.unwrap_or(StateMachine::DEFAULT);
        match e.state() {
            // 2B912B8, which asks for no flag.
            Some(EnemyState::Born) => {
                e.born_remaining = e.born_remaining - dt;
                if e.born_remaining <= Fp::from(0) {
                    self.request_state(id, StateMachine::DEFAULT);
                }
            }
            // 2B91BD0, 2B92B88, 2B95094.
            Some(EnemyState::Move | EnemyState::Attack | EnemyState::Combat)
                if abnormal.is_some() =>
            {
                self.request_state(id, next);
            }
            Some(EnemyState::Move) if e.blocker.is_some() => {
                self.request_state(id, EnemyState::Combat as i32);
            }
            Some(EnemyState::Move) => {
                if !self.seek(id) {
                    let (stage, enemy) = self.stage_and_enemy(id);
                    if let Some(to) = enemy.move_by_cursor(stage, dt.as_float()) {
                        self.face_to(id, to, false, false);
                    }
                }
            }
            Some(EnemyState::Attack) if !e.casts() => self.request_state(id, StateMachine::DEFAULT),
            Some(EnemyState::Combat) if !e.casts() => match e.blocker {
                Some(_) => self.act(id, false),
                None => self.request_state(id, StateMachine::DEFAULT),
            },
            // 2B95664, 2B9651C. What holds the state asks for the same one, which changes nothing.
            Some(EnemyState::Stun | EnemyState::Frozen) => self.request_state(id, next),
            // 2B981B8.
            Some(EnemyState::Unbalance) => {
                let now = self.fixed_play_time();
                let immune = self.unit(id).has(Flag::UnbalanceImmune);
                if !immune && self.enemy_mut(id).slows_down(now, dt) {
                    self.touch_highland(id);
                } else {
                    self.request_state(id, next);
                }
            }
            // 2B9A13C.
            Some(EnemyState::Disappear) if !e.unit.disappeared => {
                self.request_state(id, StateMachine::DEFAULT);
            }
            _ => {}
        }
        self.enemy_mut(id).truncate();
    }
    /// 2B98348, 2B97C88: the buffs of an enemy that slides beside a highland tile hear of it (276D82C).
    fn touch_highland(&mut self, id: InstanceId) {
        let (stage, enemy) = self.stage_and_enemy(id);
        if enemy.beside_highland(&stage.map) {
            self.raise(BuffEvent::CollideWithHighland, id, Layer::default());
        }
    }

    /// The state itself is a modifier of the unit, by its abnormalFlagMask: 2B75784 and 2B74FF4 of an
    /// operator, 2B96024, 2B97550 and 2B99684 of an enemy.
    fn give_state_flags(&mut self, id: InstanceId, on: bool) {
        let flags: &[Flag] = if self.is_enemy(id) {
            match self.enemy(id).state() {
                Some(EnemyState::Unbalance) => &[Flag::BlockFree],
                Some(EnemyState::Disappear) => {
                    &[Flag::BlockFree, Flag::Invincible, Flag::UnbalanceImmune]
                }
                _ => &[Flag::Disarmed],
            }
        } else {
            match self.character(id).state() {
                Character::DOZE => &[Flag::BlockFree, Flag::Invincible, Flag::Disarmed],
                _ => &[Flag::Disarmed],
            }
        };
        self.give_flags(id, Provider::State, flags, on);
    }
    /// The first cast of ATTACK, on what the state before it has found. One that starts again searches by
    /// itself (2B7351C, 2B926E4), and without any target the state ends at once.
    fn enter_attack(&mut self, id: InstanceId, last: i32) {
        let found = if last == StateMachine::STOPPED {
            self.find_attack(id)
        } else {
            self.unit_mut(id).found.take()
        };
        match found.filter(|(_, targets)| !targets.is_empty()) {
            Some((ability, targets)) => self.cast(id, ability, targets, true),
            None => self.request_state(id, StateMachine::DEFAULT),
        }
    }
}
