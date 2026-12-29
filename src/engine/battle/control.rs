//! What holds an enemy or leads it away: fear, attraction, palsy, the ground and the air (chapter 18 of
//! P5_BATTLE_FRAMEWORK.md).
use super::{BattleController, BuffEvent, BuffId};
use crate::engine::context::Layer;
use crate::engine::{Arg, EnemyState, Flag, Fp, InstanceId, Listener, UnitEvent};
use crate::entity::cursor::{At, CursorOptions, Slot};
use crate::entity::{FinishReason, Provider};
use crate::stage::GridPosition;
use crate::stage::map::EIGHT;
use crate::stage::route::{CheckpointData, RouteData, RouteRef};

const PALSY: &str = "palsy[stack]";

impl BattleController {
    /// FearController.AddFearTargetTiles 2BA02BC: `buff` makes the enemy `id` run to one of `tiles`. More tiles of
    /// the same buff do not change where it goes now.
    pub fn add_fear(&mut self, id: InstanceId, buff: BuffId, tiles: &[GridPosition]) {
        let fears = &mut self.enemy_mut(id).fears;
        if let Some((_, own)) = fears.iter_mut().find(|(by, _)| *by == buff) {
            own.extend_from_slice(tiles);
            return;
        }
        fears.push((buff, tiles.to_vec()));
        self.update_fear(id, true);
    }
    /// RemoveFearTargetTiles 2BA03B4.
    pub fn remove_fear(&mut self, id: InstanceId, buff: BuffId) {
        let fears = &mut self.enemy_mut(id).fears;
        let last = fears.last().is_some_and(|(by, _)| *by == buff);
        fears.retain(|(by, _)| *by != buff);
        if last {
            self.update_fear(id, true);
        }
    }
    /// AttractController.AddTileAttract 2BA0C6C.
    pub fn attract(&mut self, id: InstanceId, buff: BuffId, tile: GridPosition) {
        self.enemy_mut(id).attractions.push((buff, tile));
        self.update_attraction(id, true);
    }

    /// UpdateFearCursor 2B91F88. Only the last buff that is still there counts, and without `force` only once
    /// the enemy has come to the end of its way.
    pub(crate) fn update_fear(&mut self, id: InstanceId, force: bool) {
        let grid = self.grid(id);
        if !self.on_map(grid) {
            return;
        }
        let buff = loop {
            let Some((buff, _)) = self.enemy(id).fears.last() else {
                return;
            };
            if self.has_buff(*buff) {
                break *buff;
            }
            self.enemy_mut(id).fears.pop();
        };
        let at = At {
            id,
            slot: Slot::Fear,
        };
        if !force && self.is_under_way(at) {
            return;
        }
        // _InitializeFearRouteData 2BA048C.
        let offset = self.map_random().vector2((0.25, 0.25));
        // _TryGetFearRouteReachable 2BA07A0: one that is too far, or not to be reached, is out for good.
        let route = loop {
            let own = self.enemy(id).fears.iter().position(|(by, _)| *by == buff);
            let own = own.expect("it is the last one");
            let count = self.enemy(id).fears[own].1.len();
            if count == 0 {
                break self.way_to(id, grid, offset);
            }
            let pick = self.random_imp.range_int(0, count as i32) as usize;
            let to = self.enemy(id).fears[own].1[pick];
            let route = self.way_to(id, to, offset);
            let stage = self.stage();
            let way = stage.routes.get(&route);
            if way.reachable(&stage.map, true, stage.ignore_start) && way.distance(&stage.map) <= 5.
            {
                break route;
            }
            self.enemy_mut(id).fears[own].1.remove(pick);
        };
        self.lead(at, route);
    }

    /// UpdateAttractCursor 2B92280. The end of a buff counts as a force.
    pub(crate) fn update_attraction(&mut self, id: InstanceId, mut force: bool) {
        let grid = self.grid(id);
        if !self.on_map(grid) {
            return;
        }
        let tile = loop {
            let Some(&(buff, tile)) = self.enemy(id).attractions.last() else {
                return;
            };
            if self.has_buff(buff) {
                break tile;
            }
            self.enemy_mut(id).attractions.pop();
            force = true;
        };
        let at = At {
            id,
            slot: Slot::Attract,
        };
        if !force && self.is_under_way(at) {
            return;
        }
        let mut route = self.way_to(id, tile, (0., 0.));
        let stage = self.stage();
        if !stage.routes.get(&route).reachable(&stage.map, true, true) {
            route = self.way_to(id, grid, (0., 0.));
        }
        self.lead(at, route);
    }

    fn is_under_way(&self, at: At) -> bool {
        self.has_cursor(at) && self.cursor(at).index < self.cursor(at).points.len()
    }
    /// A route of one point from where the enemy is.
    fn way_to(&mut self, id: InstanceId, to: GridPosition, offset: (f32, f32)) -> RouteRef {
        let main = At {
            id,
            slot: Slot::Main,
        };
        let mode = self.cursor(main).data.mode;
        let point = CheckpointData {
            kind: CheckpointData::MOVE,
            time: 0.,
            position: to,
            reach_offset: offset,
            random_offset: false,
            reach_distance: 0.,
        };
        self.generate_route(RouteData {
            every_checkpoint: true,
            checkpoints: vec![point],
            ..RouteData::new(mode, self.grid(id), to)
        })
    }
    fn lead(&mut self, at: At, route: RouteRef) {
        if self.has_cursor(at) {
            self.change_route(at, route);
        } else {
            let options = CursorOptions::default();
            self.start_cursor(at, Self::direction_cursor(), route, (0., 0.), options);
        }
    }

    /// GroundBoundController._OnAbnormalFlagDirty 2BB02A4, which hears of the flag after everybody else.
    pub(super) fn bind_to_ground(&mut self, id: InstanceId, flag: Flag) {
        if !matches!(flag, Flag::GroundBound | Flag::Levitate) {
            return;
        }
        let bound = self.unit(id).attributes.flags.is_ground_bound();
        if std::mem::replace(&mut self.enemy_mut(id).bound, bound) == bound {
            return;
        }
        self.release_from_blocker(id);
        let event = match bound {
            true => BuffEvent::EnterGroundBoundState,
            false => BuffEvent::BeforeExitGroundBoundState,
        };
        self.raise(event, id, Layer::default());
        // 2BB051C, 2BB0674: a hole takes one that has come down over it.
        self.tell_tile_of_motion(id);
    }

    /// SetActive of the object of an enemy: what is below it runs only with it.
    pub(crate) fn show_object(&mut self, id: InstanceId, on: bool) {
        self.enemy_mut(id).hidden = !on;
        self.places.show(id, on);
        self.dispatch_contacts();
        for a in self.unit(id).parts.clone() {
            self.activate_ability_owner(&a, on);
        }
    }

    /// DialogState 2B77758 / 2B9D5D8: the state owns both the flags and the listener.
    pub(crate) fn enter_dialog_state(&mut self, id: InstanceId) {
        self.give_flags(
            id,
            Provider::State,
            &[Flag::BlockFree, Flag::Invincible],
            true,
        );
        self.play_state_clip(id, "Idle", false);
        // _PlayAnim 2B77EBC / 2B9DC18.
        let ear: Listener = std::sync::Arc::new(|b, (id, arg)| {
            if let (Some(id), Arg::Bundle(bundle)) = (id, arg) {
                b.unit_mut(id).dialog_bundle = Some(bundle.clone());
                let time = b.play_at_speed(id, &bundle.key, bundle.speed);
                b.unit_mut(id).dialog_left = Fp::from_float(time.unwrap_or(0.));
                let (row, col) = EIGHT[2 * usize::from(bundle.direction)];
                b.face_to(id, (col as f32, row as f32), false, false);
            }
        });
        let unit = self.unit_mut(id);
        unit.dialog_left = Fp::from(-1);
        unit.events.listen(UnitEvent::DialogAnim, false, &ear);
        unit.dialog_ear = Some(ear);
        self.remove_resistable_buffs(id);
    }
    /// 2B77AB4 / 2B9D4FC: only an empty key falls back to Idle, not an unavailable clip.
    pub(crate) fn play_dialog_idle(&mut self, id: InstanceId) {
        let last = self.unit(id).dialog_bundle.clone();
        let key = match last.as_deref() {
            Some(bundle) if bundle.no_idle => return,
            Some(bundle) if !bundle.loop_idle.is_empty() => &*bundle.loop_idle,
            _ => "Idle",
        };
        self.play_at_speed(id, key, 1.);
    }
    /// 2B77B78 / 2B9DAAC.
    pub(crate) fn leave_dialog_state(&mut self, id: InstanceId) {
        self.give_flags(
            id,
            Provider::State,
            &[Flag::BlockFree, Flag::Invincible],
            false,
        );
        let unit = self.unit_mut(id);
        if let Some(ear) = unit.dialog_ear.take() {
            unit.events.forget(UnitEvent::DialogAnim, &ear);
        }
    }

    /// Enemy.OnTriggerPalsy 2B8E020: at once it stops what it does and shakes.
    pub fn trigger_palsy(&mut self, id: InstanceId) {
        if !self.unit(id).has(Flag::Palsying) {
            return;
        }
        if let Some(ability) = self.enemy(id).casted[1].clone() {
            self.finish_cast(&ability, FinishReason::Palsy, false);
        }
        self.request_state(id, EnemyState::Palsy as i32);
    }

    /// PalsyController.AddPalsyLimit 2BD31B0 and RemovePalsyLimit 2BD3618: as long as there is such a `buff` a
    /// unit is palsied by fewer stacks.
    pub fn limit_palsy(&mut self, id: InstanceId, buff: BuffId, on: bool) {
        let most = self.most_palsy(id);
        let limits = &mut self.unit_mut(id).palsy_limits;
        match on {
            true => limits.push(buff),
            false => limits.retain(|&own| own != buff),
        }
        // _UpdateMaxStackCntChanges 2BD338C.
        let mut limits = self.unit(id).palsy_limits.clone();
        limits.retain(|&own| self.has_buff(own));
        self.unit_mut(id).palsy_limits = limits;
        if self.most_palsy(id) != most {
            self.overflow_palsy(id, 0);
        }
    }
    /// currentPalsyMaxStackCnt 2BD30E0.
    fn most_palsy(&self, id: InstanceId) -> i32 {
        let (most, limited) = self.stage().palsy;
        match self.unit(id).palsy_limits.is_empty() {
            true => most,
            false => limited,
        }
    }
    /// _TryOverflow 2BD3888, before `added` more come. Its effect is for the eye.
    pub fn overflow_palsy(&mut self, id: InstanceId, added: i32) -> bool {
        let count = self.unit(id).buffs.group_stack(PALSY);
        let mut heard = false;
        for _ in self.most_palsy(id)..count + added {
            // 2BD396C combines replies without skipping any later overflow.
            heard |= self
                .raise(BuffEvent::PalsyOverflow, id, Layer::default())
                .heard;
        }
        let most = self.most_palsy(id);
        self.unit_mut(id).buffs.set_most(PALSY, most, true);
        heard
    }
}
