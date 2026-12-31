//! Torappu.Battle.Character, the class of an operator.
use crate::engine::ability::Channel;
use crate::engine::context::Layer;
use crate::engine::{
    Arg, BattleController, BattleEvent, BuffEvent, Fp, InstanceId, Reason, UnitClass, UnitEvent,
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

    /// 2B70F0C, 2B711A8: birth can enter the dialog directly.
    fn ready_state(battle: &BattleController, id: InstanceId) -> i32 {
        if battle.dialog_target(id) {
            Character::DIALOG
        } else {
            Character::IDLE
        }
    }

    /// 2B68CAC–D68: sample after the common tick, not when a tile option changes.
    fn update_tile_height(b: &mut BattleController, id: InstanceId) {
        let c = b.character(id);
        let mut height = b.tile(c.tile).locate_height();
        let token = c.unit.class.token_data();
        // 2BC08A4: the token subtracts its own mode's rewrite, not the current overlap.
        if let Some(own) = token.and_then(|_| c.unit.combat.modes[c.unit.mode].tile?.height) {
            height -= own;
        }
        let last = c.last_tile_height;
        if last == height {
            return;
        }
        // 2BC3274–B4: tagged traps ignore SetHeight after initialization, not the sample.
        let locked = token.is_some_and(|t| {
            t.trap
                && t.filter_tags
                    .iter()
                    .any(|tag| tag == "is_height_unchangeable_trap")
        });
        let c = b.character_mut(id);
        if !locked || (last + 1.).abs() <= crate::math::EPS {
            c.height = height;
        }
        c.last_tile_height = height;
    }

    fn located(battle: &mut BattleController, id: InstanceId) {
        battle.locate_unit(id);
        let next = battle
            .character(id)
            .abnormal_state()
            .unwrap_or_else(|| Self::ready_state(battle, id));
        battle.request_state(id, next);
    }

    // 2B75304, 2B75528: only entry changes the animation, before the event.
    fn doze(battle: &mut BattleController, id: InstanceId, entering: bool) {
        if entering {
            let (key, speed) = battle.stage().doze.clone();
            battle.play_at_speed(id, &key, speed);
        }
        battle.emit(UnitEvent::DozeChanged, id, Arg::Nothing);
        let flags = &[Flag::BlockFree, Flag::Invincible, Flag::Disarmed];
        battle.give_flags(id, Provider::State, flags, entering);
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
    ) {
        battle.common_attribute_changed(id, attribute, old);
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
        // 2B698C4: a unit with a fixed rotation does not lean to the side of the routes.
        let to = if character.unit.fixed {
            character.deployment()
        } else {
            character.born_facing(battle.stage().starts_beside(character.tile.col))
        };
        battle.face_to(id, to, true, false);
        battle.common_born(id);
        // 2B69A00: registration consumed the card flag; traits and skills can set it anew.
        battle.character_mut(id).dont_occupy = false;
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
        Self::update_tile_height(battle, id);
        // 2B68D94–E30: only regular block updates skip always-free traps.
        if !battle.always_block_free(id) {
            if battle.unit(id).blocks_none() {
                battle.clear_blockees(id);
            }
            battle.tick_block(id);
        }
        battle.tick_skill(id, dt);
    }

    fn enter_state(&self, battle: &mut BattleController, id: InstanceId, last: i32) {
        let state = battle.character(id).state();
        match state {
            // 2B70D78. Missing Born calls the continuation synchronously, unlike a short clip.
            Character::BORN => {
                if battle.character(id).predefined && !battle.is_playing() {
                    battle.request_state(id, Self::ready_state(battle, id));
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
            Character::IDLE => {
                battle.try_face_idle(id);
                battle.play_state_clip(id, "Idle", false);
            }
            // 2B733B8.
            Character::ATTACK => battle.enter_attack(id, last),
            // 2B71528: even a restart can queue READY before OnEnter returns.
            Character::COMBAT => {
                if battle.combat_target(id).is_none() || !battle.unit(id).can_attack() {
                    battle.request_state(id, StateMachine::DEFAULT);
                } else {
                    battle.next_channel(id, Channel::Combat, true);
                }
            }
            // 2B74160.
            Character::DIALOG => battle.enter_dialog_state(id),
            Character::SKILL => battle.start_skill(id),
            Character::REBORN => battle.enter_reborn(id),
            // 2B74B28–B88: a missing Stun key selects Die.
            Character::STUN => {
                if battle.play_state_clip(id, "Stun", false).is_none() {
                    battle.play_state_clip(id, "Die", false);
                }
                battle.emit(
                    UnitEvent::Stunned(battle.unit(id).stunned()),
                    id,
                    Arg::Nothing,
                );
            }
            Character::FROZEN => battle.frozen_state(id, true),
            Character::DOZE => Self::doze(battle, id, true),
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
            Character::DIALOG => battle.leave_dialog_state(id),
            Character::SKILL => battle.stop_skill(id),
            Character::REBORN => battle.exit_reborn(id),
            // 2B74CEC.
            Character::STUN => battle.emit(
                UnitEvent::Stunned(battle.unit(id).stunned()),
                id,
                Arg::Nothing,
            ),
            Character::FROZEN => battle.frozen_state(id, false),
            Character::DOZE => Self::doze(battle, id, false),
            _ => {}
        }
    }

    fn tick_state(&self, battle: &mut BattleController, id: InstanceId, dt: Fp) {
        let c = battle.character(id);
        let abnormal = c.abnormal_state();
        let next = abnormal.unwrap_or(StateMachine::DEFAULT);
        match c.state() {
            // 2B70F14, _OnLocate 2B71094.
            Character::BORN => {
                let c = battle.character_mut(id);
                if c.born_override > Fp::default() {
                    c.born_remaining = std::mem::replace(&mut c.born_override, Fp::from(-1));
                }
                c.born_remaining = c.born_remaining - dt;
                if c.born_remaining > Fp::from(0) {
                    return;
                }
                Self::located(battle, id);
            }
            // 2B71464 checks dialog before abnormal states. ATTACK reverses that order.
            Character::IDLE if battle.dialog_target(id) => {
                battle.request_state(id, Character::DIALOG)
            }
            Character::DIALOG => {
                if !battle.dialog_target(id) {
                    battle.request_state(id, Character::IDLE);
                }
                // 2B77A30: the last tick still counts down after requesting Idle.
                let left = battle.unit(id).dialog_left;
                if left > Fp::from(0) {
                    battle.unit_mut(id).dialog_left = left - dt;
                    if left <= dt {
                        battle.play_dialog_idle(id);
                    }
                }
            }
            Character::IDLE | Character::ATTACK | Character::COMBAT if abnormal.is_some() => {
                battle.request_state(id, next);
            }
            Character::ATTACK | Character::COMBAT if !c.unit.can_attack() => {
                battle.request_state(id, StateMachine::DEFAULT);
            }
            // 2B738B0–E4: COMBAT has neither gate.
            Character::ATTACK
                if !battle.has_channel(id, Channel::Attack) || battle.dialog_target(id) =>
            {
                battle.request_state(id, StateMachine::DEFAULT);
            }
            Character::IDLE | Character::ATTACK => {
                let idle = c.state() == Character::IDLE;
                // 2B7390C: an active replacement finishes before the transition to COMBAT.
                if battle.combat_target(id).is_some()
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
                    battle.next_channel(id, Channel::Attack, false);
                }
            }
            // 2B718D4: losing the target, unlike disarm, lets the cast finish.
            Character::COMBAT => {
                if battle.combat_target(id).is_some() {
                    battle.next_channel(id, Channel::Combat, false);
                } else if !battle.casting_channel(id, Channel::Combat) {
                    battle.request_state(id, StateMachine::DEFAULT);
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
        crate::parts::skill::leaving(battle, id, reason);
        battle.finish_skill(id);
        battle.leave(id, reason);
        battle.leave_character_tiles(id);
        battle.clear_blockees(id);
        battle.return_character_card(id, reason);
    }

    /// 2B686B0.
    fn recycle_unit(&self, battle: &mut BattleController, id: InstanceId) {
        let uid = battle.instance_uid(id);
        battle.record(Event::CharRecycle { uid });
        battle.common_recycle(id);
        battle.pool_character(id);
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
