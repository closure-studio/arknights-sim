//! Torappu.Battle.Character, the class of an operator.
use crate::engine::ability::Channel;
use crate::engine::context::Layer;
use crate::engine::{
    Arg, BattleController, BattleEvent, BuffEvent, BuffId, Fp, InstanceId, Reason, UnitClass,
    UnitEvent,
};
use crate::entity::{Attribute, Character, Flag, Provider, StateMachine};
use crate::math::Vec2;
use crate::read::{Fields, Result};
use crate::trace::Event;
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct CharacterClass {
    /// `_disableRotateWhenDead`: it does not turn to the front as it dies.
    fixed_dead: bool,
}

impl CharacterClass {
    pub fn read(d: &mut dyn Fields) -> Result<Arc<dyn UnitClass>> {
        let fixed_dead = d.truth("_disableRotateWhenDead")?;
        Ok(Arc::new(Self { fixed_dead }))
    }

    fn located(battle: &mut BattleController, id: InstanceId) {
        battle.locate_unit(id);
        let next = battle
            .character(id)
            .abnormal_state()
            .unwrap_or(StateMachine::DEFAULT);
        battle.request_state(id, next);
    }

    /// The abnormalFlagMask of a state, which is itself a modifier of the unit (2B75784, 2B74FF4).
    fn flags(state: i32) -> &'static [Flag] {
        match state {
            Character::DOZE => &[Flag::BlockFree, Flag::Invincible, Flag::Disarmed],
            _ => &[Flag::Disarmed],
        }
    }
}

impl UnitClass for CharacterClass {
    /// 2B5AC84.
    fn max_es(&self, battle: &BattleController, id: InstanceId) -> Fp {
        let unit = battle.unit(id);
        unit.max_hp() * unit.max_es_ratio.max(Fp::from(0))
    }

    fn reborn_state(&self, _: &BattleController, _: InstanceId) -> i32 {
        Character::REBORN
    }

    /// 2B5D1D8.
    fn first_state(&self, _: &BattleController, _: InstanceId) -> i32 {
        Character::BORN
    }

    /// The states that each lets in are by number, also those that nothing enters yet.
    fn lets_out(&self, battle: &BattleController, id: InstanceId, last: i32, next: i32) -> bool {
        let unit = battle.unit(id);
        match last {
            // 2B72A24.
            Character::DEAD | Character::REBORN => false,
            // 2B74DE8.
            Character::STUN => !unit.stunned() || [6, 10, 11, 13].contains(&next),
            // 2B75E08.
            Character::FROZEN => !unit.has(Flag::Frozen) || [5, 6, 10, 11, 13].contains(&next),
            // 2B75564.
            Character::DOZE => !unit.has(Flag::Doze) || [6, 10, 11].contains(&next),
            _ => true,
        }
    }

    /// 2B6A588.
    fn attribute_changed(
        &self,
        battle: &mut BattleController,
        id: InstanceId,
        attribute: Attribute,
        old: Fp,
        by: Option<BuffId>,
    ) {
        battle.common_attribute_changed(id, attribute, old, by);
        match attribute {
            // Whatever the new level is (2B6A628, 2B6A6BC).
            Attribute::TauntLevel => battle.update_hatred(id),
            Attribute::BlockCnt => {
                battle.limit_blockees(id);
                // 2B6A6F4.
                battle.raise(BuffEvent::BlockCntChange, id, Layer::default());
            }
            Attribute::BlockRadiusScale => battle.recheck_blockees(id),
            _ => {}
        }
    }

    /// 2B6926C.
    fn init_unit(&self, battle: &mut BattleController, id: InstanceId, dummy: bool) {
        battle.assign_talents(id, dummy, None);
        if !dummy {
            battle.grant_deck_buffs(id, false);
        }
    }

    /// 2B697B4.
    fn bear_unit(&self, battle: &mut BattleController, id: InstanceId) {
        let character = battle.character(id);
        let to = character.born_facing(battle.stage().starts_beside(character.tile.col));
        battle.face_to(id, to, true, false);
        battle.common_born(id);
        battle.attach_trait(id);
        battle.skill_born(id);
    }

    /// 2B6A19C.
    fn locate_unit(&self, battle: &mut BattleController, id: InstanceId) {
        battle.common_locate(id);
        battle.raise(BuffEvent::OwnerLocate, id, Layer::default());
        battle.emit(BattleEvent::CharacterLocate, id, Arg::Nothing);
        battle.skill_located(id);
    }

    /// 2B68BAC.
    fn tick_unit(&self, battle: &mut BattleController, id: InstanceId, dt: Fp) {
        battle.common_tick(id, dt);
        // 2B68C7C.
        if !battle.alive(id) {
            return;
        }
        // 2B68DA4-CC follow the flags, not the state.
        if battle.unit(id).blocks_none() {
            battle.clear_blockees(id);
        }
        battle.tick_block(id);
        battle.tick_skill(id, dt);
    }

    fn enter_state(&self, battle: &mut BattleController, id: InstanceId, last: i32) {
        let state = battle.character(id).state();
        // What the state plays takes the place of the clip of an attack by one without events, which loading
        // checks (`FighterData::check_replacements`). ATTACK plays nothing before its cast, and SKILL nothing
        // at all (2B74160), so there the clip of a cast that plays no end animation goes on.
        if state != Character::SKILL {
            battle.unit_mut(id).playback = None;
        }
        match state {
            // 2B70D78. Missing Born calls the continuation synchronously, unlike a short clip.
            Character::BORN => {
                if battle.character(id).predefined && !battle.is_playing() {
                    battle.request_state(id, StateMachine::DEFAULT);
                    return;
                }
                let real = battle.character_data(id).deployment.real_born;
                if let Some(duration) = battle.play_state_clip(id, "Born", !real) {
                    battle.character_mut(id).born_remaining = Fp::from_float(duration);
                } else {
                    Self::located(battle, id);
                }
            }
            // 2B712A4.
            Character::IDLE => battle.try_face_idle(id),
            // 2B733B8.
            Character::ATTACK => battle.enter_attack(id, last),
            // 2B71710: combat takes the blockee directly, even without an attack trigger.
            Character::COMBAT => {
                if battle.can_start_channel(id, Channel::Combat)
                    && battle.combat_target(id).is_some()
                {
                    battle.start_channel(id, Channel::Combat, true);
                }
            }
            // 2B74160.
            Character::SKILL => battle.start_skill(id),
            Character::REBORN => battle.enter_reborn(id),
            // 2B74A40. Only the front has the clip, which loading checks.
            Character::STUN => {
                battle.show_front(id);
                battle.emit(
                    UnitEvent::Stunned(battle.unit(id).stunned()),
                    id,
                    Arg::Nothing,
                );
            }
            // 2B7597C, 2B751EC.
            Character::FROZEN | Character::DOZE => {
                let event = match state {
                    Character::FROZEN => UnitEvent::Frozen(battle.unit(id).has(Flag::Frozen)),
                    _ => UnitEvent::DozeChanged,
                };
                battle.emit(event, id, Arg::Nothing);
                battle.give_flags(id, Provider::State, Self::flags(state), true);
            }
            // 2B7209C.
            Character::DEAD => {
                battle.clear_blockees(id);
                // 2B72174.
                if !self.fixed_dead {
                    battle.face_front(id, true);
                }
                if battle.character_data(id).deployment.specific_die {
                    if let Some(seconds) = battle.play_state_clip(id, "Die", false) {
                        battle.unit_mut(id).recycle_delay = seconds;
                    }
                }
                let uid = battle.instance_uid(id);
                battle.record(Event::Die { uid });
            }
            _ => {}
        }
    }

    fn leave_state(&self, battle: &mut BattleController, id: InstanceId, next: i32) {
        let state = battle.character(id).state();
        match state {
            // 2B711B0, whatever comes next, but its buffs do not hear of the end of the unit.
            Character::BORN => {
                battle.unit_mut(id).located = true;
                if ![StateMachine::STOPPED, Character::DEAD, 11].contains(&next) {
                    battle.raise(BuffEvent::OwnerBornExit, id, Layer::default());
                }
            }
            // 2B73C34.
            Character::ATTACK => battle.interrupt_channel(id, Channel::Attack),
            Character::COMBAT => battle.interrupt_channel(id, Channel::Combat),
            // 2B74540.
            Character::SKILL => battle.stop_skill(id),
            Character::REBORN => battle.exit_reborn(id),
            // 2B74CEC.
            Character::STUN => battle.emit(
                UnitEvent::Stunned(battle.unit(id).stunned()),
                id,
                Arg::Nothing,
            ),
            // 2B75C8C, 2B7547C.
            Character::FROZEN | Character::DOZE => {
                let event = match state {
                    Character::FROZEN => UnitEvent::Frozen(battle.unit(id).has(Flag::Frozen)),
                    _ => UnitEvent::DozeChanged,
                };
                battle.emit(event, id, Arg::Nothing);
                battle.give_flags(id, Provider::State, Self::flags(state), false);
            }
            _ => {}
        }
    }

    fn tick_state(&self, battle: &mut BattleController, id: InstanceId, dt: Fp) {
        if battle.dialog_target(id)
            && battle.character(id).state() != Character::BORN
            && battle.alive(id)
        {
            return;
        }
        let c = battle.character_mut(id);
        let abnormal = c.abnormal_state();
        let next = abnormal.unwrap_or(StateMachine::DEFAULT);
        match c.state() {
            // 2B70F14, _OnLocate 2B71094.
            Character::BORN => {
                if c.born_override > Fp::default() {
                    c.born_remaining = std::mem::replace(&mut c.born_override, Fp::from(-1));
                }
                c.born_remaining = c.born_remaining - dt;
                if c.born_remaining > Fp::from(0) {
                    return;
                }
                Self::located(battle, id);
            }
            // 2B713B0, 2B737E8.
            Character::IDLE | Character::ATTACK | Character::COMBAT if abnormal.is_some() => {
                battle.request_state(id, next);
            }
            Character::ATTACK if !c.unit.can_attack() => {
                battle.request_state(id, StateMachine::DEFAULT);
            }
            Character::IDLE | Character::ATTACK => {
                let idle = c.state() == Character::IDLE;
                // 2B7390C: an active replacement finishes before the transition to COMBAT.
                if battle.raw_channel(id, Channel::Combat).is_some()
                    && battle.combat_target(id).is_some()
                    && (idle
                        || battle
                            .unit(id)
                            .replacement
                            .as_ref()
                            .is_none_or(|r| !battle.ability(&r.ability).cast.active))
                {
                    battle.request_state(id, Character::COMBAT);
                } else if idle {
                    battle.seek(id);
                } else {
                    battle.next_channel(id, Channel::Attack);
                }
            }
            Character::COMBAT => {
                if battle.casting_channel(id, Channel::Combat) {
                    return;
                }
                if battle.combat_target(id).is_none() {
                    battle.request_state(id, StateMachine::DEFAULT);
                } else {
                    battle.next_channel(id, Channel::Combat);
                }
            }
            Character::SKILL => battle.tick_skill_state(id, dt),
            Character::REBORN => battle.tick_reborn(id, dt),
            // 2B74C04, 2B75B88, 2B75378. What holds the state asks for the same one, which changes nothing.
            Character::STUN | Character::FROZEN | Character::DOZE => {
                battle.ensure_abnormal_skill(id);
                let c = battle.character(id);
                let mut next = c.abnormal_state().unwrap_or(StateMachine::DEFAULT);
                if next == c.state() {
                    if next != Character::STUN {
                        return;
                    }
                    next = StateMachine::DEFAULT;
                }
                battle.request_state(id, next);
            }
            // 2B74EB8.
            Character::DISAPPEAR if !c.unit.disappeared => {
                battle.request_state(id, StateMachine::DEFAULT);
            }
            _ => {}
        }
    }

    /// 2B649EC.
    fn finish_me(&self, battle: &mut BattleController, id: InstanceId, reason: Reason) {
        // The capture has each request.
        battle.record(Event::CharFinish {
            uid: battle.instance_uid(id),
            reason: reason as i32,
            hp: battle.unit(id).hp.raw_value(),
        });
        if reason.is_death() {
            battle.note_death(id);
            // A mode that goes back here drops its cast (275DE8C).
            if reason.is_hp_zero() {
                battle.raise(BuffEvent::OwnerDying, id, Layer::default());
                if battle.character(id).state() == 11 {
                    return;
                }
            }
            battle.request_state(id, Character::DEAD);
        }
        battle.common_finish_me(id, reason);
    }

    /// 2B6A2D0. Its skill leaves before its buffs do (2A511D4).
    fn on_finish(&self, battle: &mut BattleController, id: InstanceId, reason: Reason) {
        battle.character_finished(id, reason);
        battle.finish_skill(id);
        battle.leave(id, reason);
        battle.leave_character_tiles(id);
        battle.clear_blockees(id);
        battle.return_character_card(id, reason);
    }

    /// 2B686B0.
    fn recycle_unit(&self, battle: &mut BattleController, id: InstanceId) {
        let uid = battle.instance_uid(id);
        battle.common_recycle(id);
        battle.pool_character(id);
        battle.record(Event::CharRecycle { uid });
    }

    /// 2B6A700.
    fn disappear_changed(&self, battle: &mut BattleController, id: InstanceId, on: bool) {
        battle.common_disappear_changed(id, on);
        if on {
            battle.request_state(id, Character::DISAPPEAR);
        }
    }

    fn direction_changed(&self, battle: &mut BattleController, id: InstanceId) {
        battle.emit(
            crate::engine::BattleEvent::CharacterDirectionChanged,
            id,
            Arg::Nothing,
        );
    }
    /// Its graphic has a front and a back (CharacterAnimator.OnFaceChanged 26A5E8C).
    fn face_changed(
        &self,
        battle: &mut BattleController,
        id: InstanceId,
        to: Vec2,
        forced: bool,
        idle: bool,
    ) {
        let (character, mut tweens) = battle.character_and_tweens(id);
        character.look(to, forced, idle, &mut tweens);
    }
}
