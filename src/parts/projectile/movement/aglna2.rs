//! GroupedMovement driven by MovementSwitchControllerAglna2 2EE4474: to a tile that an ability of the source finds, or
//! to the tile of the source, whichever is there while it flies.
use super::grouped::Group;
use super::*;
use crate::engine::{BlackboardValue, PrecisePeriodicTimer};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum State {
    Primary,
    Fallback,
    Alternate,
    #[default]
    Stop,
}
/// MovementSwitchAnimation: `to` plays when the group switches to `index` while the source plays one of `from`.
#[derive(Clone, Debug)]
pub(crate) struct SwitchAnimation {
    pub index: i32,
    pub from: Vec<String>,
    pub to: String,
}
#[derive(Debug)]
pub(crate) struct Aglna2 {
    /// Without a time and a distance to switch at.
    pub group: Group,
    /// Its children once more, by their class.
    pub moves: Vec<Arc<Movement<Advanced>>>,
    pub ability: String,
    pub interval: f32,
    pub animations: Vec<SwitchAnimation>,
    pub enable: String,
    pub row: String,
    pub col: String,
    pub target_row: String,
    pub target_col: String,
}
/// What the controller has in a battle. It is in the state of the group, which goes with the switched child.
#[derive(Clone, Default)]
pub(super) struct Control {
    state: State,
    tile: Option<GridPosition>,
    timer: Option<PrecisePeriodicTimer>,
    stop: Option<CoroutineId>,
}

impl Aglna2 {
    fn own(b: &mut BattleController, me: PartRef) -> &mut Control {
        Group::control(b, me)
    }
    /// _TryStopIfOwnerInvalid 2EE4768, whose owner may be an enemy.
    fn owner(&self, b: &mut BattleController, me: PartRef) -> Option<InstanceId> {
        let owner = b.shot_source(me.projectile).filter(|&id| b.alive(id));
        if owner.is_none() {
            self.stop_soon(b, me);
        }
        owner
    }
    /// _TryFindSelectorTiles 2EE5294.
    fn tiles(&self, b: &mut BattleController, owner: InstanceId) -> Vec<GridPosition> {
        let ability = b
            .named_ability(owner, &self.ability)
            .filter(|_| !self.ability.is_empty());
        let selector = ability.and_then(|a| b.ability_selector(&a));
        selector.map_or_else(Vec::new, |selector| b.find_tiles(&selector))
    }
    /// _GetRootTile 2EE5894.
    fn root(&self, b: &mut BattleController, owner: InstanceId) -> Option<GridPosition> {
        let board = b.shared_data(owner);
        let enabled = self.enable.is_empty() || board.truth(&self.enable).unwrap_or(false);
        let place = board.int(&self.row).zip(board.int(&self.col));
        let place = place.map(|(row, col)| GridPosition { row, col });
        place
            .filter(|&at| enabled && b.on_map(at))
            .or_else(|| b.root_tile(owner))
    }
    /// _SwitchToFallback 2EE4C5C.
    fn fall_back(&self, b: &mut BattleController, me: PartRef, owner: InstanceId, inherit: bool) {
        let Some(root) = self.root(b, owner) else {
            return self.stop_soon(b, me);
        };
        let own = Self::own(b, me);
        if (own.state, own.tile) != (State::Fallback, Some(root)) {
            self.switch(b, me, State::Fallback, root, inherit);
        }
    }
    /// _SwitchToState 2EE49CC.
    fn switch(
        &self,
        b: &mut BattleController,
        me: PartRef,
        to: State,
        tile: GridPosition,
        inherit: bool,
    ) {
        let own = Self::own(b, me);
        let before = std::mem::replace(&mut own.state, to);
        let moved = own.tile.replace(tile) != Some(tile);
        b.trace_target(me.projectile, &Aim::Tile(tile));
        if moved {
            self.tell(b, me, tile);
        }
        if before == to {
            if moved {
                self.aim(b, me, tile);
            }
            return;
        }
        // _SwitchMovementIndexAndRefreshTarget 2EE5DBC.
        let direction = b.shot_part::<Motion>(me).direction;
        Advanced::unreach(b, me);
        self.group.select(b, me, to as usize);
        if inherit {
            b.shot_part_mut::<Motion>(me).direction = direction;
        }
        self.aim(b, me, tile);
        self.animate(b, me, to);
    }
    /// _RefreshCurrentMovementTarget 2EE5F24, GroupedMovement.SwitchTraceTarget 29DDE20 to a tile.
    fn aim(&self, b: &mut BattleController, me: PartRef, tile: GridPosition) {
        if b.shot(me.projectile).stopped {
            return;
        }
        let target = b.tile_point(tile);
        let motion = b.shot_part_mut::<Motion>(me);
        (motion.target, motion.mount, motion.place) = (target, None, None);
        Advanced::unreach(b, me);
        // OnMovementSwitched 2ED2768.
        let moves = &self.moves[Group::index(b, me).min(self.moves.len() - 1)];
        let from = b.shot(me.projectile).position;
        moves.kind.plot(b, moves.call(me), from);
    }
    /// _TryPlaySwitchAnimation 2EE6104.
    fn animate(&self, b: &mut BattleController, me: PartRef, to: State) {
        let Some(source) = b.shot_source(me.projectile) else {
            return;
        };
        let Some((now, _)) = b.unit(source).animator_state.clone() else {
            return;
        };
        let switch = self.animations.iter().find(|switch| {
            switch.index == to as i32
                && !switch.to.is_empty()
                && switch.from.iter().any(|key| **key == *now)
        });
        if let Some(switch) = switch {
            b.play_animation(source, &switch.to, false);
        }
    }
    /// _AssignRespawnTargetTile 2EE5C10.
    fn tell(&self, b: &mut BattleController, me: PartRef, tile: GridPosition) {
        let source = b.shot_source(me.projectile);
        let Some(source) = source.filter(|&id| b.is_character(id)) else {
            return;
        };
        let board = b.shared_data(source);
        for (key, at) in [(&self.target_row, tile.row), (&self.target_col, tile.col)] {
            if !key.is_empty() {
                board.put(key, BlackboardValue::Number(at as f32));
            }
        }
    }
    /// _StopIfReachedValidTile 2EE4F24.
    fn arrived(&self, b: &mut BattleController, me: PartRef, owner: InstanceId) -> bool {
        let Some(tile) = Self::own(b, me).tile else {
            return false;
        };
        if self.root(b, owner) != Some(tile) && !self.tiles(b, owner).contains(&tile) {
            return false;
        }
        self.tell(b, me, tile);
        self.stop_soon(b, me);
        true
    }
    /// _UpdateMovementTarget 2EE5094.
    fn choose(&self, b: &mut BattleController, me: PartRef, owner: InstanceId) {
        let tiles = self.tiles(b, owner);
        let own = Self::own(b, me);
        match own.tile.filter(|tile| tiles.contains(tile)) {
            Some(tile) => {
                if matches!(own.state, State::Fallback | State::Alternate) {
                    self.switch(b, me, State::Primary, tile, true);
                }
            }
            None => match tiles.first() {
                Some(&tile) => self.switch(b, me, State::Alternate, tile, true),
                None => self.fall_back(b, me, owner, true),
            },
        }
    }
    /// _ScheduleStopProjectile 2EE5A98.
    fn stop_soon(&self, b: &mut BattleController, me: PartRef) {
        let own = Self::own(b, me);
        own.state = State::Stop;
        if own.stop.is_some() {
            return;
        }
        let (ptr, host) = (ObjectPtr::new(b, me.projectile), b.shot(me.projectile).host);
        let stop = b.invoke_next_fixed_frame(Some(host), move |b| {
            if ptr.lock(b).is_some() {
                Self::own(b, me).stop = None;
                b.stop_shot(me.projectile);
            }
        });
        Self::own(b, me).stop = Some(stop);
    }
    /// _CancelPendingStopCoroutine 2EE465C and the timer, which Reset(false) makes ready.
    fn reset(&self, b: &mut BattleController, me: PartRef) {
        let mut timer = PrecisePeriodicTimer::new(Fp::from_float(self.interval));
        timer.make_ready();
        let control = Control {
            timer: Some(timer),
            ..Control::default()
        };
        if let Some(stop) = std::mem::replace(Self::own(b, me), control).stop {
            b.stop_battle_coroutine(stop);
        }
    }
}

impl ProjectilePart for Aglna2 {
    fn base(&self) -> Option<&dyn ProjectilePart> {
        Some(&self.group)
    }
    fn init(&self, b: &mut BattleController, me: PartRef, start: &Aim, target: &Aim) {
        self.group.init(b, me, start, target);
        self.reset(b, me);
        let Some(owner) = self.owner(b, me) else {
            return;
        };
        match self.tiles(b, owner).first() {
            Some(&tile) => self.switch(b, me, State::Primary, tile, false),
            None => self.fall_back(b, me, owner, false),
        }
    }
    /// 2EE4DB0, before the movement of the child.
    fn tick(&self, b: &mut BattleController, me: PartRef, dt: Fp) {
        let owner = Some(()).filter(|()| Self::own(b, me).state != State::Stop);
        if let Some(owner) = owner.and_then(|()| self.owner(b, me)) {
            let chooses = if b.shot(me.projectile).reached {
                !self.arrived(b, me, owner)
            } else {
                Self::own(b, me).timer.as_mut().is_some_and(|timer| {
                    timer.update(dt);
                    timer.next()
                })
            };
            if chooses {
                self.choose(b, me, owner);
            }
        }
        self.group.tick(b, me, dt);
    }
    // 2EE51A8.
    fn stopped(&self, b: &mut BattleController, me: PartRef) {
        self.group.stopped(b, me);
        self.reset(b, me);
    }
}
