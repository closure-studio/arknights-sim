//! Torappu.Battle.Enemy, which most of the other classes of enemies extend.
mod state;

use crate::engine::context::Layer;
use crate::engine::{
    Arg, BattleController, BattleEvent, BuffEvent, EnemyState, Fp, InstanceId, Reason, UnitClass,
    UnitEvent,
};
use crate::entity::cursor::{At, Slot};
use crate::entity::{Attribute, Flag};
use crate::math::{Vec2, is_zero};
use crate::stage::GridPosition;
use crate::trace::Event;

#[derive(Debug)]
pub(crate) struct EnemyClass;

impl BattleController {
    /// Unit.FetchHost, whose override for an enemy 2B7FE50 searches both sides, also units without HP.
    pub(in crate::parts) fn host_of(&self, id: InstanceId) -> Option<InstanceId> {
        if !self.is_enemy(id) {
            return self.fetch_host(id);
        }
        let own = self.enemy(id);
        let mut units = self.tables().all().iter().copied();
        units.find(|&unit| own.options.summon && self.instance_uid(unit) == own.host_uid)
    }

    /// InitFaceTo 2B87800, also repeated after moving a summoned enemy.
    pub(crate) fn init_enemy_face(&mut self, id: InstanceId) {
        if self.enemy(id).prefab.born_facing {
            let to = self.next_direction(self.move_cursor(id));
            self.face_to(id, to, true, false);
        }
    }

    /// OnEnemyReachedExit 26E7B90 from `tile`.
    fn enemy_reached_exit(&mut self, id: InstanceId, tile: Option<GridPosition>) {
        let mode = self.mode.clone();
        mode.on_enemy_reach_exit(self, id, tile);
        self.emit(BattleEvent::EnemyReachedExit, id, Arg::Nothing);
        if !mode.hook_exit_audio(self, id) {
            mode.exit_audio(self, id);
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

    fn reborn_state(&self, _: &BattleController, _: InstanceId) -> i32 {
        EnemyState::Reborn as i32
    }
    fn lets_out(&self, battle: &BattleController, id: InstanceId, _: i32, next: i32) -> bool {
        state::lets_out(battle, id, next)
    }

    /// 2B88624.
    fn attribute_changed(
        &self,
        battle: &mut BattleController,
        id: InstanceId,
        attribute: Attribute,
        old: Fp,
    ) {
        battle.common_attribute_changed(id, attribute, old);
        // 2B88744: update the current MoveState without entering it again.
        if matches!(attribute, Attribute::MoveSpeed | Attribute::SlowDown)
            && battle.enemy(id).state() == Some(EnemyState::Move)
        {
            state::update_move_animation(battle, id, EnemyState::Move);
        }
        if attribute == Attribute::BlockCnt {
            // 2B88758-70.
            battle.limit_blockees(id);
            battle.raise(BuffEvent::BlockCntChange, id, Layer::default());
            // 2B887A0-C4.
            if battle.block_cnt(id) == 0 {
                battle.release_block(id);
            }
        }
    }

    /// 2B8CA9C.
    fn init_unit(&self, battle: &mut BattleController, id: InstanceId, dummy: bool) {
        battle.init_enemy_skills(id);
        battle.assign_talents(id, dummy, None);
    }

    /// 2B882B0.
    fn mode_changed(&self, battle: &mut BattleController, id: InstanceId, last: Option<usize>) {
        battle.switch_enemy_skills(id, last);
    }

    /// Born 2B7EB94, then OnBorn 2B87424. No tile of a level is hidden.
    fn bear_unit(&self, battle: &mut BattleController, id: InstanceId) {
        battle.common_born(id);
        battle.locate_unit(id);
        battle.start_enemy_movement(id);
        battle.init_enemy_face(id);
        if battle.enemy(id).level_type == 2 {
            battle.emit(BattleEvent::BossEnter, id, Arg::Nothing);
        }
        // 2B87610: the first one of all that it has.
        let mut attached = battle.unit(id).attached.iter();
        let tracer = attached.find(|a| battle.trace_cursor(a).is_some()).cloned();
        battle.enemy_mut(id).tracer = tracer;
        battle.level_event("EnemyPtrTest", id, None);
    }

    /// 2B8D4C0.
    fn tick_unit(&self, battle: &mut BattleController, id: InstanceId, dt: Fp) {
        battle.common_tick(id, dt);
        battle.update_height(id);
        // 2B8D5D8.
        if battle.alive(id) {
            tick_alive(battle, id, dt);
        } else {
            // OnTickAfterDead 2B8DA5C: it walks on over the edge.
            let enemy = battle.enemy(id);
            let exits = enemy.unit.finish_reason == Some(Reason::ReachExit);
            let direction = enemy.cont_dir;
            if exits && !is_zero(direction) {
                battle.move_along(id, direction, dt);
            }
        }
    }

    fn enter_state(&self, battle: &mut BattleController, id: InstanceId, last: i32) {
        state::enter(battle, id, last);
    }

    fn leave_state(&self, battle: &mut BattleController, id: InstanceId, _: i32) {
        state::leave(battle, id);
    }

    /// The OnTick of the state that the enemy is in at first, then that of its machine (2B9081C).
    fn tick_state(&self, battle: &mut BattleController, id: InstanceId, dt: Fp) {
        state::tick(battle, id, dt);
        battle.set_position(id, battle.enemy(id).map_position());
    }

    /// 2B88870.
    fn finish_me(&self, battle: &mut BattleController, id: InstanceId, reason: Reason) {
        if !battle.unfinished(id) {
            return;
        }
        if reason.is_hp_zero() {
            battle.request_state(id, EnemyState::Dead as i32);
        }
        battle.common_finish_me(id, reason);
        battle.mode.clone().on_enemy_finished(battle, id, reason);
    }

    /// 2B8CE8C. A state that has let it neither die nor reach the exit has not released it.
    fn on_finish(&self, battle: &mut BattleController, id: InstanceId, reason: Reason) {
        battle.leave(id, reason);
        battle.level_event("ON_ANY_ENEMY_DIE", id, None);
        battle.mode.clone().on_any_enemy_die(battle, id);
        let tile = battle.root_tile(id);
        battle.leave_tiles(id);
        battle.release_block(id);
        if reason == Reason::ReachExit && !battle.enemy(id).unharmful {
            battle.enemy_reached_exit(id, tile);
        }
        battle.detach_enemy_skills(id);
        battle.enemy_mut(id).registered = None;
    }

    /// 2B8D364.
    fn on_recycle(&self, battle: &mut BattleController, id: InstanceId) {
        let uid = battle.instance_uid(id);
        battle.record(Event::Recycle { uid });
        battle.common_recycle(id);
        battle.emit(BattleEvent::EnemyRecycled, id, Arg::Nothing);
        let mut kept = battle.unit(id).kept(battle.ability_position(id));
        kept.extra_spine = battle.enemy(id).height.spine;
        let prefab_key = battle.enemy(id).prefab_key().to_owned();
        battle.pool_enemy(&prefab_key, kept);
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
            let direction = battle.next_direction(battle.move_cursor(id));
            let to = battle.route_facing(id, direction);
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

fn tick_alive(battle: &mut BattleController, id: InstanceId, dt: Fp) {
    let block_free = battle.unit(id).block_free();
    if block_free {
        battle.release_from_blocker(id);
    }
    if battle.can_block(id) {
        let unit = battle.unit(id);
        let lets_go = unit.blocks_none()
            || battle.enemy(id).state() == Some(EnemyState::Unbalance)
            || unit.has(Flag::Levitate);
        if lets_go {
            battle.clear_blockees(id);
        }
    }
    if battle.can_block(id) {
        battle.tick_block(id);
    }
    let main = battle.main_cursor(id);
    let own = battle.move_cursor(id);
    battle.tick_cursor(own, dt, battle.checks_reached(id, own.slot));
    if battle.is_at_exit(main) && battle.can_exit(id) {
        // 2B8D74C-90.
        battle.reach_exit(id, true);
        return;
    }
    for slot in [Slot::Fear, Slot::Attract] {
        let at = At { id, slot };
        if battle.has_cursor(at) {
            battle.tick_cursor(at, dt, battle.checks_reached(id, slot));
        }
    }
    battle.ride_belt(id, dt);
    battle.update_current_tile(id, false);
    battle.enemy_mut(id).sample_travel(dt);
    battle.tick_enemy_skills(id, dt);
}

/// What an enemy tells the pool of its events as such a state begins or ends (2B964DC, 2B96E30).
fn tell(battle: &mut BattleController, id: InstanceId, event: UnitEvent) {
    battle.emit(event, id, Arg::Nothing);
}
