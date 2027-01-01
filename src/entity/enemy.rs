use super::contact::{BodySpec, Bounds, Contacts, Motion, Solid};
use super::cursor::{Cursor, Slot};
use super::flags::Flags;
use super::height::Height;
use super::steering::Steering;
use super::unit::parse_direction;
use super::{AbilityRef, EnemySkill, Pick};
use crate::engine::{
    Attribute, BlinkTime, BuffId, CoroutineId, Flag, Fp, ObjectPtr, PeriodicTicker, RangeRef,
    TweenId,
};
use crate::math::{Vec2, store};
use crate::stage::enemy::EnemyData;
use crate::stage::map::{EIGHT, MotionMode, TileMap};
use crate::stage::prefab::{BlockCondition, EnemyPrefab};
use crate::stage::route::RouteData;
use crate::stage::{GridPosition, Stage};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnemyState {
    Move = 1,
    Attack = 2,
    Combat = 3,
    Stun = 4,
    Dead = 5,
    Born = 6,
    /// It has reached its exit, until its state machine stops in the same update.
    ReachExit = 7,
    Reborn = 8,
    /// Pushed or pulled: it slides, moves by nothing else and is not blocked. The first update that finds it
    /// slow enough only leaves the state, to `Stun` or `Frozen` if it is that and else to `Move`.
    Unbalance = 9,
    /// It falls into a hole and is gone.
    FallDown = 10,
    /// It is not to be found until it appears again. It does not move, but the times of its route run on.
    Disappear = 11,
    Blink = 12,
    Frozen = 13,
    Levitate = 14,
    Dialog = 15,
    Palsy = 16,
}

impl EnemyState {
    const ALL: [Self; 16] = [
        Self::Move,
        Self::Attack,
        Self::Combat,
        Self::Stun,
        Self::Dead,
        Self::Born,
        Self::ReachExit,
        Self::Reborn,
        Self::Unbalance,
        Self::FallDown,
        Self::Disappear,
        Self::Blink,
        Self::Frozen,
        Self::Levitate,
        Self::Dialog,
        Self::Palsy,
    ];
}

/// m_totalMoveDist and its samples.
#[derive(Clone, Copy, Default)]
pub(crate) struct Travel {
    pub distance: f32,
    pub sampled: Fp,
    pub invalid: i32,
    elapsed: Fp,
}

/// What a force has made of its body, which is nothing outside `Unbalance`.
#[derive(Clone)]
pub(crate) struct Forced {
    /// The velocity of the body, until when it keeps that state however slow it is
    /// (m_unbalanceProtectDueTime), and what it touches there.
    pub velocity: Vec2,
    pub until: Fp,
    pub contacts: Contacts,
    /// What pulls it in the next step.
    pub force: Vec2,
    /// m_pullSources and m_disabledPullSources.
    pub pulls: Vec<ObjectPtr>,
    pub disabled: Vec<ObjectPtr>,
    /// m_frictionFactor.
    pub friction: f32,
}

impl Default for Forced {
    fn default() -> Self {
        Self {
            velocity: (0., 0.),
            until: Fp::from(0),
            contacts: Contacts::default(),
            force: (0., 0.),
            pulls: Vec::new(),
            disabled: Vec::new(),
            friction: 1.,
        }
    }
}

/// What the blackboard of its states has of a blink.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Blink {
    pub distance: f32,
    pub place: Vec2,
    /// m_blinkPosDirectly, and where it is then.
    pub direct: bool,
    pub tile: GridPosition,
    pub time: BlinkTime,
    pub running: CoroutineId,
}

impl Default for Blink {
    fn default() -> Self {
        Self {
            distance: 0.,
            place: (0., 0.),
            direct: false,
            tile: GridPosition { row: 0, col: 0 },
            time: BlinkTime::default(),
            running: CoroutineId::NULL,
        }
    }
}

#[derive(Clone)]
pub struct Enemy {
    pub(crate) unit: super::Unit,
    prefab_key: Arc<str>,
    pub(crate) level_key: Arc<str>,
    /// What it was made from, which a mode can have changed.
    pub(crate) spec: Arc<crate::stage::squad::EnemySpec>,
    pub(crate) data: Arc<EnemyData>,
    pub(crate) prefab: Arc<EnemyPrefab>,
    position: Vec2,
    last_sample: Vec2,
    sample: PeriodicTicker,
    pub(crate) travel: Travel,
    pub(crate) holder: Vec2,
    /// BornState.m_remainingTime.
    pub(crate) born_remaining: Fp,
    pub(crate) forced: Forced,
    /// Where it walks on after its exit.
    pub(crate) cont_dir: Vec2,
    /// m_traceTargetAbility.
    pub(crate) tracer: Option<AbilityRef>,
    /// By [`Slot`].
    pub(crate) cursors: [Option<Cursor>; 6],
    pub(crate) original_end: GridPosition,
    pub(crate) cached_route: Option<crate::stage::route::RouteRef>,
    pub(crate) cached_index: Option<usize>,
    pub(crate) combat_interrupted: bool,
    pub(crate) hatred_offset: Fp,
    pub(crate) steering: Steering,
    pub(crate) height: Height,
    /// How high it is, which is z of its place.
    pub(crate) high: f32,
    /// What forces move, with the material that its collider has now.
    pub(crate) body: BodySpec,
    pub(crate) options: crate::engine::scheduler::Options,
    pub(crate) snapshot: crate::engine::scheduler::Snapshot,
    pub(crate) unharmful: bool,
    /// m_hostUid: whom it belongs to, if it is not 0.
    pub(crate) host_uid: u32,
    /// m_disableSwitchFaceByMove: it looks no other way as it goes.
    pub(crate) keeps_facing: bool,
    /// Blackboard.isHanging, and m_lastMoveDirVec.
    pub(crate) hanging: bool,
    pub(crate) last_direction: Vec2,
    /// pathMotionMode, by which it finds its way, and m_changeableMotionMode.
    pub(crate) path: MotionMode,
    pub(crate) motion: MotionMode,
    /// GroundBoundController.m_isActive.
    pub(crate) bound: bool,
    /// m_frictionFactorAdditional, which its tile gives.
    pub(crate) tile_friction: f32,
    /// m_pathCostProfile and m_pathCostProfileRefCounts: who asks for each part of it.
    pub(crate) profile: u8,
    pub(crate) profiles: BTreeMap<u8, u32>,
    /// m_blocker, which `BattleController::blocker` asks.
    pub(crate) blocker: ObjectPtr,
    /// specialBlockCondition 2B78524.
    pub(crate) block_condition: BlockCondition,
    /// m_skills.
    pub(crate) skills: Vec<EnemySkill>,
    /// What its attack is to be, and what it has cast in the states of attack and of combat last
    /// (m_attackAbilityCasted, m_combatAbilityCasted).
    pub(crate) pick: Option<Pick>,
    pub(crate) casted: [Option<AbilityRef>; 2],
    /// AttackWrapper and CombatWrapper keep successful casts until reset (2B9E2C0, 2B9F204).
    pub(crate) last_abilities: [Option<AbilityRef>; 2],
    /// `_locateRange` in this battle.
    pub(crate) locate: Option<RangeRef>,
    /// m_currentTile, whose enemies it is one of, and m_currentSubTiles.
    pub(crate) registered: Option<GridPosition>,
    pub(crate) old_tile: Option<GridPosition>,
    pub(crate) sub_tiles: Vec<GridPosition>,
    pub(crate) level_type: i32,
    /// SourceApplyWay (2B788D0).
    pub(crate) way: u8,
    /// Enemy.enemyTags 2B7ABC4.
    pub(crate) tags: Arc<[String]>,
    /// m_originBlockVolume and m_blockVolumeAddition.
    pub(crate) volume: i32,
    pub(crate) volume_addition: i32,
    /// Its way to the place where it is blocked, and that place (m_blockTween).
    pub(crate) slide: Option<(TweenId, Vec2)>,
    pub(crate) blink: Blink,
    /// m_canNotExit.
    pub(crate) cannot_exit: bool,
    /// isDialogTarget, and m_remainingEscapeTime of that state.
    pub(crate) dialog: bool,
    /// Whether its object is off, which is what hides it in the end (m_coroutine of `Disappear`).
    pub(crate) hidden: bool,
    pub(crate) hiding: CoroutineId,
    /// m_fearBuffDict and m_attractBuffDict: who leads it away, the last one first, and where to.
    pub(crate) fears: Vec<(BuffId, Vec<GridPosition>)>,
    pub(crate) attractions: Vec<(BuffId, GridPosition)>,
    /// Consts.ENEMY_EXTRA_EP by its level, which its attribute does not have (2B7AADC).
    pub(crate) extra_ep: Fp,
}

impl Enemy {
    /// The object with its data (_AssignData 2B86780). It is nowhere before [`Self::set_out`].
    pub(crate) fn new(
        spec: &Arc<crate::stage::squad::EnemySpec>,
        entry: &crate::stage::enemy::EnemyEntry,
        pooled: bool,
        unit: super::Unit,
    ) -> Self {
        let (data, prefab) = (Arc::clone(&entry.data), Arc::clone(&entry.prefab));
        let holder = if pooled {
            store(prefab.holder)
        } else {
            prefab.holder
        };
        let (position, mode) = ((0., 0.), MotionMode::Walk);
        let mut enemy = Self {
            unit,
            prefab_key: Arc::clone(&entry.prefab_key),
            level_key: Arc::clone(&entry.level_key),
            spec: Arc::clone(spec),
            position,
            last_sample: position,
            sample: PeriodicTicker::waiting(5), // 2B8F288, 2B875F8
            travel: Travel::default(),
            holder,
            born_remaining: Fp::from(0),
            forced: Forced::default(),
            cont_dir: (0., 0.),
            tracer: None,
            cursors: Default::default(),
            original_end: GridPosition { row: 0, col: 0 },
            cached_route: None,
            cached_index: None,
            combat_interrupted: false,
            hatred_offset: Fp::default(),
            steering: Steering::new(&prefab.controller),
            height: Height::new(prefab.height, prefab.spine.is_some()),
            high: prefab.height,
            body: prefab.body,
            options: Default::default(),
            snapshot: Default::default(),
            unharmful: false,
            host_uid: 0,
            keeps_facing: false,
            hanging: false,
            last_direction: (0., 0.),
            path: mode,
            motion: mode,
            bound: false,
            tile_friction: 0.,
            profile: 0,
            profiles: BTreeMap::new(),
            blocker: ObjectPtr::NULL,
            block_condition: prefab.block.clone(),
            skills: Vec::new(),
            pick: None,
            casted: [None, None],
            last_abilities: [None, None],
            locate: None,
            registered: None,
            old_tile: None,
            sub_tiles: Vec::new(),
            level_type: data.level_type,
            way: data.way,
            tags: data.tags.clone(),
            volume: spec.volume,
            volume_addition: 0,
            slide: None,
            blink: Blink::default(),
            cannot_exit: prefab.cannot_exit,
            dialog: false,
            hidden: false,
            hiding: CoroutineId::NULL,
            fears: Vec::new(),
            attractions: Vec::new(),
            extra_ep: Fp::from(data.extra_ep),
            data,
            prefab,
        };
        enemy.unit.attributes.flags = Flags::new(&enemy.data.immunities);
        enemy.unit.fixed = enemy.prefab.fixed;
        enemy
    }

    /// The part of Enemy.Init 2B8649C that puts it where its `route` begins. Returns GetSpawnOffset 29829DC: what is
    /// drawn, then what the route always adds.
    pub(crate) fn set_out(&mut self, route: &RouteData, drawn: Vec2) -> Vec2 {
        let offset = (
            drawn.0 + route.spawn_offset.0,
            drawn.1 + route.spawn_offset.1,
        );
        let start = route.start.center();
        self.place((start.0 + offset.0, start.1 + offset.1));
        self.original_end = route.end;
        (self.path, self.motion) = (route.mode, route.mode);
        offset
    }
    /// From where it is now: MoveController.OnStart 29D3A34 and the mileage (2B87588-5F8).
    pub(crate) fn begin_moving(&mut self, anchor: Vec2, (u, v): Vec2) {
        let (x, y) = self.holder;
        let [dx, dy, _] = self.height.spine;
        self.steering.foot_offset = Steering::foot(self.position, (x + u + dx, y + v + dy), anchor);
        (self.travel, self.last_sample) = (Travel::default(), self.position);
        self.sample.restart();
    }

    /// 2B8D86C: sample the chord, not the sum of the steps since the last sample.
    pub(crate) fn sample_travel(&mut self, dt: Fp) {
        self.travel.elapsed = self.travel.elapsed + dt;
        if self.sample.due() {
            let (x, y) = self.map_position();
            let dx = x - self.last_sample.0;
            let dy = y - self.last_sample.1;
            let distance = (dx * dx + dy * dy).sqrt();
            self.travel.distance += distance;
            self.travel.sampled = self.travel.sampled + self.travel.elapsed;
            self.travel.elapsed = Fp::from(0);
            self.travel.invalid += i32::from(distance > 4.);
            self.last_sample = (x, y);
        }
    }
    /// blockVolume 2B7B4FC.
    pub(crate) fn block_volume(&self) -> i32 {
        self.volume + self.volume_addition
    }
    /// SetPosition.
    pub(crate) fn place(&mut self, position: Vec2) {
        self.position = store(position);
    }
    /// The state that its flags ask for, in this order in each of its states that asks (2B91CC4, 2B92C40,
    /// 2B95178, 2B95664, 2B95D14, 2B9651C). It is the same one while it holds.
    pub(crate) fn abnormal_state(&self) -> Option<EnemyState> {
        if self.unit.attributes.flags.levitates() {
            Some(EnemyState::Levitate)
        } else {
            let held = self.held_state();
            held.or_else(|| self.unit.has(Flag::Palsying).then_some(EnemyState::Palsy))
        }
    }
    /// Without the two that one that is in the air does not ask for (2B97158-E0, 2B98498).
    pub(crate) fn held_state(&self) -> Option<EnemyState> {
        if self.unit.stunned() {
            Some(EnemyState::Stun)
        } else {
            self.unit.has(Flag::Frozen).then_some(EnemyState::Frozen)
        }
    }
    /// MoveState.isHanging 2B91738–70, unlike DialogState and isMovingBySelf.
    pub(crate) fn move_hanging(&self) -> bool {
        self.hanging || self.unit.attributes.flags.is_ground_bound()
    }
    /// changeableMotionMode 27AFDEC.
    pub(crate) fn motion(&self) -> MotionMode {
        let flags = &self.unit.attributes.flags;
        if flags.is_ground_bound() {
            MotionMode::Walk
        } else if flags.levitates() {
            MotionMode::Fly
        } else {
            self.motion
        }
    }
    /// isFeared and isAttracted.
    pub(crate) fn feared(&self) -> bool {
        self.unit.has(Flag::Feared) || self.unit.has(Flag::FearedPrivate)
    }
    /// SetBodyDirectionWithPolicy 2B87B48, once its graphic looks `to` there.
    pub(crate) fn body_direction(&self, to: Vec2) -> u8 {
        match (self.prefab.sideways, self.unit.left) {
            (false, _) => parse_direction(to, 0.),
            // Unit.faceLOrR 2BC3D18.
            (true, false) => 1,
            (true, true) => 3,
        }
    }

    /// Entity.moveSpeed 27B4430, read anew for each step.
    pub(crate) fn speed(&self, stage: &Stage) -> f32 {
        (self.unit.get(Attribute::MoveSpeed) * stage.move_multiplier).as_float()
    }

    /// 2B89FD4: only the default policy disables the solid outside UNBALANCE.
    pub(crate) fn solid(&self) -> Option<&Solid> {
        self.body
            .solid
            .as_ref()
            .filter(|_| self.body_active() && self.solid_enabled())
    }

    fn body_active(&self) -> bool {
        self.body.simulated && !self.hidden && !self.unit.dummy
    }

    fn solid_enabled(&self) -> bool {
        !self.unit.class.only_unbalanced() || self.state() == Some(EnemyState::Unbalance)
    }

    pub(crate) fn physics_motion(&mut self, uid: u32, anchor: Vec2) -> Option<Motion<'_>> {
        if uid == 0 || !self.body_active() {
            return None;
        }
        // Unity 561E20: a sleeping root gets no write. A changed pose wakes it (57DFE4);
        // without a change the round trip of the last write is already idempotent.
        self.position.0 += anchor.0;
        self.position.1 += anchor.1;
        if !self.body.dynamic || !self.solid_enabled() {
            self.position.0 -= anchor.0;
            self.position.1 -= anchor.1;
            return None;
        }
        Some(Motion {
            uid,
            body: self.body,
            position: &mut self.position,
            velocity: &mut self.forced.velocity,
            force: std::mem::take(&mut self.forced.force),
            contacts: &mut self.forced.contacts,
        })
    }

    /// Whether it slides beside a highland tile by less than `scope`: _CheckCollideWithHighLand 2B97D2C. It
    /// compares boxes and does not ask the physics.
    pub(crate) fn beside_highland(&self, map: &TileMap, scope: f32) -> bool {
        let (Some(solid), MotionMode::Walk) = (&self.body.solid, self.path) else {
            return false;
        };
        let (x, y) = self.position;
        let anchor = map.anchor();
        let Bounds { lower, upper } = solid.bounds((x + anchor.0, y + anchor.1));
        let reach = |low: f32, high: f32| (high - low) * 0.5 + scope;
        let reach = (reach(lower.0, upper.0), reach(lower.1, upper.1));
        let own = GridPosition::from_vector_position(x, y);
        EIGHT.iter().any(|&(row, col)| {
            let near = |step: i32, tile: i32, centre: f32, reach: f32| {
                step == 0 || ((tile as f32 - centre).abs() - reach) - 0.5 < 0.
            };
            let tile = GridPosition {
                row: own.row + row,
                col: own.col + col,
            };
            map.highland(tile)
                && near(col, tile.col, solid.offset.0 + x, reach.0)
                && near(row, tile.row, solid.offset.1 + y, reach.1)
        })
    }

    /// Enemy.States.Blackboard.OnReset 2B9066C, which leaves m_blinkPosDirectly and its tile.
    pub(crate) fn reset_states(&mut self) {
        self.forced.until = Fp::from(0);
        self.hanging = false;
        self.blink = Blink {
            direct: self.blink.direct,
            tile: self.blink.tile,
            running: self.blink.running,
            ..Default::default()
        };
    }

    pub(crate) fn foot_offset(&self) -> (f32, f32) {
        self.steering.foot_offset
    }

    pub fn prefab_key(&self) -> &str {
        &self.prefab_key
    }

    pub fn map_position(&self) -> (f32, f32) {
        self.position
    }

    pub fn state(&self) -> Option<EnemyState> {
        let current = self.unit.machine.current();
        let mut states = EnemyState::ALL.into_iter();
        states.find(|&state| state as i32 == current)
    }

    pub fn cursor_index(&self) -> i32 {
        let main = self.cursors[Slot::Main as usize].as_ref();
        main.map_or(-1, |cursor| cursor.index as i32)
    }
}
