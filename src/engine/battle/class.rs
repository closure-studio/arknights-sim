//! The class of a unit: the steps of the common flow that a class of the game replaces, or extends with its own
//! before or after them (K033, K074 and K077 of P5_BATTLE_FRAMEWORK.md). `crate::parts::unit` has the classes.
use super::BattleController;
use super::Reason;
use super::modifier::HpSwitches;
use crate::engine::{Fp, InstanceId, Modifier, ObjectPtr};
use crate::entity::cursor::{At, Slot};
use crate::entity::{Attribute, BattleSide};
use crate::math::Vec2;
use crate::stage::GridPosition;
use crate::stage::map::MotionMode;
use crate::stage::route::RouteRef;
use crate::stage::squad::Member;
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

/// Each step has one line: what it is natively, its name, and the common step. The macro makes of it the
/// method of the class, which is that of the class that it extends, or else the common step, and the only
/// way in, which asks the class of the unit. A class calls the common step itself or that of its base to
/// extend it, and nothing else does.
macro_rules! steps {
    (
        asks { $($(#[$ask_doc:meta])* $ask:ident($($ask_arg:ident: $ask_ty:ty),*) -> $answer:ty = $ask_common:expr;)+ }
        does { $($(#[$do_doc:meta])* $step:ident($($arg:ident: $ty:ty),*) $(-> $result:ty)? = $common:expr;)+ }
    ) => {
        pub(crate) trait UnitClass: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
            /// The class that it extends, unless that is Unit.
            fn base(&self) -> Option<&dyn UnitClass> {
                None
            }
            /// The fields of its prefab that refer to an ability of one of its talents or skills, by which it
            /// finds others ([`crate::entity::Combat::refers`]).
            fn refers(&self) -> &'static [&'static str] {
                &[]
            }
            /// The token that it puts on tiles itself.
            fn token(&self) -> Option<&Member> {
                None
            }
            /// The ActionArray of its prefab that it runs itself ([`crate::entity::Combat::actions`]).
            fn actions(&self) -> Option<&'static str> {
                None
            }
            fn only_unbalanced(&self)->bool { self.base().is_none_or(|b|b.only_unbalanced()) }
            fn mode_radius(&self, mode:usize, board:&crate::engine::Blackboard, default:f32)->f32 {
                self.base().map_or(default,|base|base.mode_radius(mode,board,default))
            }
            fn follows_object(&self) -> bool { false }
            /// Whether it is a FootballEnemy.
            fn is_football(&self) -> bool {
                false
            }
            fn is_prop_like(&self, mode: usize, check_state: bool) -> bool {
                self.base().is_some_and(|b| b.is_prop_like(mode, check_state))
            }
            /// Token card data belong to the concrete class, not its profession mask.
            fn token_data(&self)->Option<&crate::entity::card::TokenData>{self.base().and_then(|b|b.token_data())}
            /// Entity.alive 27AEE6C.
            fn alive(&self, battle: &BattleController, id: InstanceId) -> bool {
                match self.base() {
                    Some(base) => base.alive(battle, id),
                    None => battle.common_alive(id),
                }
            }
            $($(#[$ask_doc])*
            fn $ask(&self, battle: &BattleController, id: InstanceId, $($ask_arg: $ask_ty),*) -> $answer {
                match self.base() {
                    Some(base) => base.$ask(battle, id, $($ask_arg),*),
                    None => ($ask_common)(battle, id, $($ask_arg),*),
                }
            })+
            $($(#[$do_doc])*
            fn $step(&self, battle: &mut BattleController, id: InstanceId, $($arg: $ty),*) $(-> $result)? {
                match self.base() {
                    Some(base) => base.$step(battle, id, $($arg),*),
                    None => ($common)(battle, id, $($arg),*),
                }
            })+
        }

        impl BattleController {
            /// Entity.alive 27AEE6C: what blocking (2B80204), effects and damage (27AA010) ask of a target, which
            /// may be no unit any more.
            pub(crate) fn alive(&self, id: InstanceId) -> bool {
                let unit = self.any_unit(id);
                unit.is_some_and(|unit| unit.class.alive(self, id))
            }
            $(pub(crate) fn $ask(&self, id: InstanceId, $($ask_arg: $ask_ty),*) -> $answer {
                self.unit(id).class.$ask(self, id, $($ask_arg),*)
            })+
            $(pub(crate) fn $step(&mut self, id: InstanceId, $($arg: $ty),*) $(-> $result)? {
                let class = Arc::clone(&self.unit(id).class);
                class.$step(self, id, $($arg),*)
            })+
        }
    };
}

steps! {
    asks {
        /// maxEs 27B3C58: how much shield it can have.
        max_es() -> Fp = |_: &BattleController, _| Fp::from(0);
        /// maxEp 27B39F4: the most that there can be of each element.
        max_ep() -> Fp = |battle: &BattleController, id| battle.unit(id).get(Attribute::MaxEp);
        /// Character.alwaysBlockFree (slot 230).
        always_block_free() -> bool = |_: &BattleController, _| false;
        /// blockRadiusSquare (2B5CAD8, 2B8E9EC).
        block_radius_square() -> f32 = BattleController::common_block_radius_square;
        /// minBlockDistToTarget 2B5CD88: how near to it an enemy stands that it blocks.
        block_least() -> f32 = |_: &BattleController, _| 0.5;
        /// CheckInBlockRange (2B67D6C, 2B8EBD0), with a radius square that is `shrink` less.
        within_block_range(target: InstanceId, shrink: f32) -> bool = BattleController::common_within_block_range;
        /// blockCnt 27B43A4.
        block_cnt() -> i32 = |battle: &BattleController, id| battle.unit(id).int(Attribute::BlockCnt);
        /// initHp 27B54B8.
        init_hp() -> Fp = |battle: &BattleController, id| battle.unit(id).max_hp();
        /// How long it stays an object after it has left, in seconds (slot 68).
        recycle_delay() -> f32 = |battle: &BattleController, id| battle.unit(id).recycle_delay;
        /// The range from where alone it can be hit, if it has one (Unit.RangeIdHitRangeProvider 2BD3A90).
        hit_range_id() -> Option<Arc<str>> = |_: &BattleController, _| None;
        reborn_state() -> i32 = |_: &BattleController, _| -1;
        /// isGiantBoss of an enemy (slot 220).
        is_giant_boss() -> bool = |_: &BattleController, _| false;
        /// canNotExit of an enemy (slot 215).
        cannot_exit() -> bool = |battle: &BattleController, id| battle.enemy(id).cannot_exit;
        /// hasTargetInRange of an enemy that follows others (IUseEnemyTrace), which nobody then keeps away from.
        follows_in_range() -> bool = |_: &BattleController, _| false;
        hatred() -> Fp = BattleController::common_hatred;
        /// velocity of an enemy (slot 223), which is that of its body (2B7CDB0).
        velocity() -> Vec2 = |battle: &BattleController, id| battle.enemy(id).forced.velocity;
        /// _sideTypeIndex of an enemy (slot 222): on which side it comes.
        side_type() -> BattleSide = |battle: &BattleController, id| battle.enemy(id).spec.side;
        /// cursor of an enemy (slot 225), along its route.
        main_cursor() -> At = |_: &BattleController, id| At { id, slot: Slot::Main };
        /// moveCursor of an enemy (slot 226).
        move_cursor() -> At = BattleController::common_move_cursor;
        /// usingTraceCursor of an enemy (slot 227).
        uses_trace_cursor() -> bool = BattleController::common_uses_trace_cursor;
        /// Character.withdrawable (2B5C2A8) is independent of the menu-only flag 27.
        withdrawable() -> bool = |b:&BattleController,id|!b.is_enemy(id) && !b.character(id).predefined;
        /// initState 27B1A4C.
        first_state() -> i32 = |_: &BattleController, _| 0;
        /// CheckSwitchOut of the state `last`, for a request that is not forced.
        lets_out(last: i32, next: i32) -> bool = |_: &BattleController, _, _, _| true;
    }
    does {
        /// _SearchBlockee 2B67E88, in each tick, or at once with `force`.
        search_blockee(force: bool) = BattleController::common_search_blockee;
        /// BlockeeOffsetPosSet 2B6BA30: what it makes of the place beside it where an enemy is to stand.
        block_offset(offset: Vec2, enemy: InstanceId) -> Vec2 = |_: &mut BattleController, _, offset, _| offset;
        /// DoApplyModifier 27C2260. Returns whether it is one for a unit that takes it.
        write_modifier(modifier: &mut Modifier, force: bool) -> bool = BattleController::common_write_modifier;
        /// OnTakeDamage 27C4568.
        take_damage(modifier: &mut Modifier, force: bool) = BattleController::common_take_damage;
        on_reborn(data:crate::entity::RebornData) = BattleController::common_reborn;
        /// SetHpInternal 27BD378.
        set_hp(hp: Fp, switches: HpSwitches) = BattleController::common_set_hp;
        /// SetSpInternal 27BDC7C.
        set_sp(sp: Fp) = BattleController::common_set_sp;
        /// OnAttributeDirty 27C383C, though `attribute` can still have the same value. `old` is the one that was
        /// read last before that.
        attribute_changed(attribute: Attribute, old: Fp) = BattleController::common_attribute_changed;
        /// OnInit 27C0854, of a `dummy` too.
        init_unit(dummy: bool) = |_: &mut BattleController, _, _| ();
        /// OnBorn 2BCF9F0.
        bear_unit() = BattleController::common_born;
        switch_category(category:i32) = BattleController::change_token_category;
        direction_changed() = |_:&mut BattleController,_|();
        /// Character.Withdraw and LocateOnTile (slots 233, 234), not OnLocate.
        withdraw(dead:bool,force:bool,manual:bool) -> bool = BattleController::ordinary_withdraw;
        locate_on_tile(manual:bool,free:bool) -> bool = BattleController::common_locate_on_tile;
        /// OnLocate 27BFF04: from now on others find it.
        locate_unit() = BattleController::common_locate;
        /// OnTick 27C3530.
        tick_unit(dt: Fp) = BattleController::common_tick;
        /// The current state, which has just been entered from `last` (slot 116).
        enter_state(last: i32) = |_: &mut BattleController, _, _| ();
        /// The current state, which is left for `next`.
        leave_state(next: i32) = |_: &mut BattleController, _, _| ();
        /// The OnTick of the current state.
        tick_state(dt: Fp) = |_: &mut BattleController, _, _| ();
        /// FinishMe 27BE374.
        finish_me(reason: Reason) = BattleController::common_finish_me;
        /// OnFinish 27C0148.
        on_finish(reason: Reason) = BattleController::leave;
        /// OnRecycle 2BCFB74.
        on_recycle() = BattleController::common_recycle;
        /// FinishWithReachExit 27B955C. `switches` is whether the state changes too.
        reach_exit(switches: bool) = BattleController::common_reach_exit;
        /// OnDisappearChanged 27C0758.
        disappear_changed(on: bool) = BattleController::common_disappear_changed;
        /// Spawn v232 dispatches before Init v237, including on a pooled allocation.
        start_enemy(route:RouteRef, options:crate::engine::scheduler::Options) = BattleController::common_start_enemy;
        assign_dynamic(rows:&[crate::entity::card::DynamicAbility]) = BattleController::common_assign_dynamic;
        init_enemy(route: RouteRef) = BattleController::common_init_enemy;
        /// BObject.OnBorn (slot 32) runs through bear_unit.
        bear_enemy() = |battle: &mut BattleController, id| battle.born(id, BattleController::bear_unit);
        /// KnockBack of an enemy (slot 233).
        knock_back(direction: Vec2, force: f32, turns: bool) = BattleController::common_knock_back;
        /// BeginPull of an enemy (slot 234). Whether `source` pulls it now.
        begin_pull(source: ObjectPtr, direction: Vec2, force: f32) -> bool = BattleController::common_begin_pull;
        /// EndPull of an enemy (slot 235).
        end_pull(source: ObjectPtr) = BattleController::common_end_pull;
        /// FallDown of an enemy (slot 236) into the hole at `tile`. Whether it does.
        fall_down(tile: GridPosition, mode: MotionMode) -> bool = BattleController::common_fall_down;
        /// SetFixedMoveDirection (2BA4D14); false if the class does not accept a direction.
        set_fixed_direction(direction:Vec2) -> bool = |_:&mut BattleController,_,_|false;
        /// _MoveByRoute of an enemy (slot 238).
        move_by_route(dt: f32) = BattleController::common_move_by_route;
        /// OnRootTileChanged of an enemy (slot 241), which stands on `tile` now.
        root_tile_changed(tile: GridPosition) = BattleController::common_root_tile_changed;
        /// OnSwitchMode 2BCF230: it is in another mode than in `last`, or in its first one.
        mode_changed(last: Option<usize>) = |_: &mut BattleController, _, _| ();
        /// OnCollisionEnter2D: its solid collider has begun to touch that of `other`.
        collision_enter(other: InstanceId) = |_: &mut BattleController, _, _| ();
        /// OnFaceChanged 2BCEF3C. Only the graphic of an operator differs for `idle`.
        face_changed(to: Vec2, forced: bool, idle: bool) = BattleController::common_face_changed;
    }
}
